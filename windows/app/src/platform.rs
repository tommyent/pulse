use std::io::{self, Write};
use std::process::{Command, Stdio};

#[cfg(not(windows))]
pub fn beep() {
    #[cfg(target_os = "macos")]
    {
        #[link(name = "AppKit", kind = "framework")]
        unsafe extern "C" {
            fn NSBeep();
        }
        unsafe {
            NSBeep();
        }
    }
}

pub fn copy_text(text: &str) -> io::Result<()> {
    #[cfg(windows)]
    let (mut command, bytes) = {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new("clip.exe");
        command.creation_flags(0x08000000);
        (command, text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>())
    };
    #[cfg(not(windows))]
    let (mut command, bytes) = (Command::new("/usr/bin/pbcopy"), text.as_bytes().to_vec());
    let mut child = command.stdin(Stdio::piped()).spawn()?;
    let written = child.stdin.take().expect("piped stdin").write_all(&bytes);
    let status = child.wait()?;
    written?;
    if status.success() { Ok(()) } else { Err(io::Error::other(format!("Clipboard command exited with {status}"))) }
}

#[cfg(windows)]
pub use win::*;

#[cfg(windows)]
mod win {
    use super::*;
    use std::{
        ffi::c_void,
        os::windows::{ffi::OsStrExt, process::CommandExt},
        ptr,
    };
    type Hwnd = *mut c_void;
    const HKCU: Hwnd = -2147483647isize as Hwnd;
    const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(
            key: Hwnd,
            sub: *const u16,
            value: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut c_void,
            bytes: *mut u32,
        ) -> i32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, data: *mut c_void, flags: u32) -> i32;
        fn MessageBeep(kind: u32) -> i32;
        fn EnumThreadWindows(thread: u32, callback: unsafe extern "system" fn(Hwnd, isize) -> i32, param: isize)
        -> i32;
        fn GetWindowTextW(hwnd: Hwnd, text: *mut u16, len: i32) -> i32;
        fn GetWindowLongW(hwnd: Hwnd, index: i32) -> i32;
        fn SetWindowLongW(hwnd: Hwnd, index: i32, value: i32) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
    }

    pub fn taskbar_light() -> bool {
        let mut value = 0u32;
        let mut bytes = 4;
        unsafe {
            RegGetValueW(
                HKCU,
                wide(PERSONALIZE).as_ptr(),
                wide("SystemUsesLightTheme").as_ptr(),
                0x10,
                ptr::null_mut(),
                (&raw mut value).cast(),
                &mut bytes,
            ) == 0
                && value != 0
        }
    }

    pub fn watch_taskbar_theme(hwnd: Hwnd, ctx: &eframe::egui::Context) {
        type Proc = unsafe extern "system" fn(Hwnd, u32, usize, isize, usize, usize) -> isize;
        #[link(name = "comctl32")]
        unsafe extern "system" {
            fn SetWindowSubclass(hwnd: Hwnd, proc: Proc, id: usize, data: usize) -> i32;
            fn DefSubclassProc(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> isize;
        }
        thread_local! { static CONTEXT: std::cell::RefCell<Option<eframe::egui::Context>> = const { std::cell::RefCell::new(None) }; }
        unsafe extern "system" fn changed(hwnd: Hwnd, msg: u32, w: usize, l: isize, _: usize, _: usize) -> isize {
            if msg == 0x001a {
                CONTEXT.with_borrow(|ctx| {
                    if let Some(ctx) = ctx {
                        ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
                    }
                });
            } else if msg == 0x0082 {
                CONTEXT.with_borrow_mut(|ctx| *ctx = None);
            }
            unsafe { DefSubclassProc(hwnd, msg, w, l) }
        }
        CONTEXT.with_borrow_mut(|c| *c = Some(ctx.clone()));
        unsafe {
            SetWindowSubclass(hwnd, changed, 1, 0);
        }
    }

    pub fn reduced_motion() -> bool {
        let mut enabled = 1i32;
        unsafe { SystemParametersInfoW(0x1042, 0, (&raw mut enabled).cast(), 0) != 0 && enabled == 0 }
    }

    pub fn beep() {
        unsafe {
            MessageBeep(0x30);
        }
    }

    // winit's active flag affects the initial show. Keep clicks on an overlay from activating it later.
    pub fn nonactivating(title: &str) {
        unsafe extern "system" fn visit(hwnd: Hwnd, data: isize) -> i32 {
            let title = unsafe { &*(data as *const Vec<u16>) };
            let mut name = [0u16; 64];
            let n = unsafe { GetWindowTextW(hwnd, name.as_mut_ptr(), name.len() as i32) };
            if &name[..n as usize] != title.as_slice() {
                return 1;
            }
            let style = unsafe { GetWindowLongW(hwnd, -20) };
            let updated = (style | 0x08000000 | 0x80) & !0x40000;
            if updated != style {
                unsafe {
                    SetWindowLongW(hwnd, -20, updated);
                }
            }
            0
        }
        let title: Vec<u16> = title.encode_utf16().collect();
        unsafe {
            EnumThreadWindows(GetCurrentThreadId(), visit, (&raw const title) as isize);
        }
    }

    pub fn launch_enabled() -> bool {
        let mut value = vec![0u16; 32768];
        let mut bytes = (value.len() * 2) as u32;
        let result = unsafe {
            RegGetValueW(
                HKCU,
                wide(RUN).as_ptr(),
                wide("Pulse").as_ptr(),
                2,
                ptr::null_mut(),
                value.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        let Ok(exe) = std::env::current_exe() else { return false };
        let command: Vec<u16> = Some(34).into_iter().chain(exe.as_os_str().encode_wide()).chain([34, 0]).collect();
        result == 0 && value.get(..bytes as usize / 2) == Some(command.as_slice())
    }

    pub fn launch_at_login(enable: bool) -> io::Result<()> {
        let mut cmd = Command::new("reg.exe");
        let key = format!(r"HKCU\{RUN}");
        if enable {
            let mut quoted = std::ffi::OsString::from("\"");
            quoted.push(std::env::current_exe()?);
            quoted.push("\"");
            cmd.args(["add", &key, "/v", "Pulse", "/t", "REG_SZ", "/d"]).arg(quoted);
        } else {
            cmd.args(["delete", &key, "/v", "Pulse"]);
        }
        let result = cmd.arg("/f").creation_flags(0x08000000).output()?;
        if result.status.success() {
            Ok(())
        } else {
            Err(io::Error::other(String::from_utf8_lossy(&result.stderr).trim().to_owned()))
        }
    }
}
