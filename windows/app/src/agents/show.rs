//! What a click on an agent's row does: Rex comes to the front, then goes to that pane.

use pulse_core::agents::{Agent, rex::Rex};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicU64, Ordering},
};

/// Clicks are answered one at a time and only the latest counts: one still waiting its turn is dropped, and one under way
/// is told to stop asking.
#[derive(Default)]
pub struct Clicks {
    latest: Arc<AtomicU64>,
    turn: Arc<Mutex<()>>,
}

impl Clicks {
    fn answer(&self, work: impl FnOnce(&dyn Fn() -> bool) + Send + 'static) {
        let click = self.latest.fetch_add(1, Ordering::AcqRel) + 1;
        let (latest, turn) = (self.latest.clone(), self.turn.clone());
        std::thread::spawn(move || {
            let _turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
            let current = || latest.load(Ordering::Acquire) == click;
            if current() {
                work(&current);
            }
        });
    }

    pub fn show(&self, agent: Agent, rex: Option<PathBuf>) {
        self.answer(move |current| {
            #[cfg(windows)]
            win::bring_rex_forward();
            let Some(rex) = rex.filter(|_| current()) else { return };
            let this_pc = std::env::var("COMPUTERNAME").unwrap_or_default();
            Rex::new(rex).show(&agent, &this_pc, current);
        });
    }
}

/// Opens a web page in the user's browser. Only for addresses written in Pulse.
pub fn open_page(address: &'static str) {
    #[cfg(windows)]
    win::open(address);
    #[cfg(not(windows))]
    let _ = address;
}

/// The Rex app's window, not the `rex` command's console.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_rex_app(program: &str) -> bool {
    program.rsplit(['\\', '/']).next().is_some_and(|name| name.eq_ignore_ascii_case("rexapp.exe"))
}

/// Where the Rex app installs: for one user, or for everyone.
#[cfg_attr(not(windows), allow(dead_code))]
fn rex_apps(local: Option<PathBuf>, programs: Option<PathBuf>) -> Vec<PathBuf> {
    let app = |folder: PathBuf, rest: &str| folder.join(Path::new(rest)).join("rexapp.exe");
    [local.map(|f| app(f, "Superlogical/Rex")), programs.map(|f| app(f, "Rex"))].into_iter().flatten().collect()
}

#[cfg(windows)]
mod win {
    use super::{is_rex_app, rex_apps};
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::ptr;
    use std::time::Duration;

    type Handle = *mut c_void;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(callback: unsafe extern "system" fn(Handle, isize) -> i32, param: isize) -> i32;
        fn GetWindowThreadProcessId(window: Handle, process: *mut u32) -> u32;
        fn IsWindowVisible(window: Handle) -> i32;
        fn GetWindow(window: Handle, relation: u32) -> Handle;
        fn IsIconic(window: Handle) -> i32;
        fn ShowWindow(window: Handle, command: i32) -> i32;
        fn GetForegroundWindow() -> Handle;
        fn SetForegroundWindow(window: Handle) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, process: u32) -> Handle;
        fn QueryFullProcessImageNameW(process: Handle, flags: u32, name: *mut u16, length: *mut u32) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            owner: Handle,
            verb: *const u16,
            file: *const u16,
            parameters: *const u16,
            folder: *const u16,
            show: i32,
        ) -> Handle;
    }

    fn is_rex(window: Handle) -> bool {
        let mut process = 0;
        let mut name = [0u16; 1024];
        let mut length = name.len() as u32;
        unsafe {
            GetWindowThreadProcessId(window, &raw mut process);
            let handle = OpenProcess(0x1000, 0, process); // PROCESS_QUERY_LIMITED_INFORMATION
            if handle.is_null() {
                return false;
            }
            let read = QueryFullProcessImageNameW(handle, 0, name.as_mut_ptr(), &raw mut length) != 0;
            CloseHandle(handle);
            read && is_rex_app(&String::from_utf16_lossy(&name[..length as usize]))
        }
    }

    /// The Rex app's window nearest the front.
    fn rex_window() -> Option<Handle> {
        unsafe extern "system" fn visit(window: Handle, found: isize) -> i32 {
            unsafe {
                let main = IsWindowVisible(window) != 0 && GetWindow(window, 4).is_null(); // GW_OWNER
                if main && is_rex(window) {
                    *(found as *mut Handle) = window;
                    return 0;
                }
            }
            1
        }
        let mut found: Handle = ptr::null_mut();
        unsafe { EnumWindows(visit, &raw mut found as isize) };
        (!found.is_null()).then_some(found)
    }

    /// Up to 3 seconds, until Rex is in front. Windows allows it because the click was this app's input.
    pub fn bring_rex_forward() {
        let folder = |name: &str| std::env::var_os(name).map(PathBuf::from);
        match rex_window() {
            Some(window) => unsafe {
                if IsIconic(window) != 0 {
                    ShowWindow(window, 9); // SW_RESTORE
                }
                SetForegroundWindow(window);
            },
            None => {
                let apps = rex_apps(folder("LOCALAPPDATA"), folder("ProgramFiles"));
                let Some(app) = apps.into_iter().find(|app| app.is_file()) else { return };
                if std::process::Command::new(app).spawn().is_err() {
                    return;
                }
            }
        }
        for _ in 0..30 {
            if is_rex(unsafe { GetForegroundWindow() }) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    pub fn open(address: &str) {
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let (verb, file) = (wide("open"), wide(address));
        unsafe { ShellExecuteW(ptr::null_mut(), verb.as_ptr(), file.as_ptr(), ptr::null(), ptr::null(), 1) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn only_the_latest_click_counts() {
        let clicks = Clicks::default();
        let (said, heard) = mpsc::channel();
        let (go, wait) = mpsc::channel::<()>();
        let say = said.clone();
        clicks.answer(move |current| {
            say.send(("first", current())).unwrap();
            wait.recv().unwrap();
            say.send(("first, later", current())).unwrap();
        });
        let next = || heard.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(next(), ("first", true));
        for name in ["second", "third"] {
            let say = said.clone();
            clicks.answer(move |current| say.send((name, current())).unwrap());
        }
        go.send(()).unwrap();
        assert_eq!(next(), ("first, later", false), "a click under way goes on asking after a newer one");
        assert_eq!(next(), ("third", true), "the second never had its turn");
        drop(said);
        assert!(heard.recv_timeout(Duration::from_secs(10)).is_err());
    }

    #[test]
    fn the_rex_app_is_told_from_the_rex_command() {
        assert!(is_rex_app(r"C:\Program Files\Rex\RexApp.exe"));
        assert!(!is_rex_app(r"C:\Program Files\Rex\bin\rex.exe"));
        assert!(!is_rex_app(r"C:\rexapp.exe\other.exe"));
        let apps = rex_apps(Some("local".into()), Some("programs".into()));
        assert_eq!(apps, [Path::new("local/Superlogical/Rex/rexapp.exe"), Path::new("programs/Rex/rexapp.exe")]);
    }
}
