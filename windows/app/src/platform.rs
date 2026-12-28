use std::{io, process::Command};

#[cfg(any(windows, test))]
mod reentry;

/// What a message to the rings or the notification icon's hidden window asks of Pulse. Nobody can click those closed,
/// so a close there is a program asking politely: Setup, or `taskkill` without `/F`, which reaches only windows that
/// show. (Usage's own close hides it.)
#[cfg(any(windows, test))]
#[derive(Debug, PartialEq)]
enum Parting {
    Close,
    /// Windows ends the process as soon as every window has answered.
    SessionEnd,
}

#[cfg(any(windows, test))]
fn parting(msg: u32, wparam: usize) -> Option<Parting> {
    match msg {
        0x0010 => Some(Parting::Close),                     // WM_CLOSE
        0x0016 if wparam != 0 => Some(Parting::SessionEnd), // WM_ENDSESSION; 0 is a shutdown called off
        _ => None,
    }
}

/// Quits as the menu's Quit Pulse does.
#[cfg(windows)]
fn request_quit(ctx: &eframe::egui::Context) {
    crate::relaunch::quit();
    ctx.send_viewport_cmd_to(eframe::egui::ViewportId::ROOT, eframe::egui::ViewportCommand::Close);
    crate::wake_root(ctx);
}

#[cfg(test)]
#[test]
fn a_polite_close_or_the_end_of_the_session_is_told_from_everything_else() {
    assert_eq!(parting(0x0010, 0), Some(Parting::Close));
    assert_eq!(parting(0x0016, 1), Some(Parting::SessionEnd));
    assert_eq!(parting(0x0016, 0), None, "the shutdown was called off");
    assert_eq!(parting(0x0011, 0), None, "WM_QUERYENDSESSION only asks");
    assert_eq!(parting(0x001a, 0), None);
}

#[cfg(any(windows, test))]
#[derive(Clone, Copy, PartialEq, Eq)]
struct TitleBarAppearance {
    theme: eframe::egui::SystemTheme,
    caption: u32,
    active_text: u32,
    inactive_text: u32,
}

#[cfg(any(windows, test))]
impl TitleBarAppearance {
    fn colors(self, active: bool) -> [u32; 2] {
        [self.caption, if active { self.active_text } else { self.inactive_text }]
    }

    fn activation_text(self, wparam: usize) -> Option<u32> {
        let [_, text] = self.colors(wparam != 0);
        (text != u32::MAX).then_some(text)
    }
}

#[cfg(any(windows, test))]
impl From<crate::dock::Dock> for TitleBarAppearance {
    fn from(dock: crate::dock::Dock) -> Self {
        use eframe::egui::{Color32, SystemTheme, ThemePreference};
        match dock.effective_theme() {
            ThemePreference::System => Self {
                theme: SystemTheme::SystemDefault,
                caption: u32::MAX,
                active_text: u32::MAX,
                inactive_text: u32::MAX,
            },
            theme => {
                let palette = crate::palette::Palette::of(dock.look, theme == ThemePreference::Dark);
                let dark = !palette.light(); // a mode's theme may be dark in light mode
                let colorref = |c: Color32| u32::from_le_bytes([c.r(), c.g(), c.b(), 0]);
                Self {
                    theme: if dark { SystemTheme::Dark } else { SystemTheme::Light },
                    caption: colorref(palette.surface),
                    active_text: colorref(palette.primary),
                    inactive_text: colorref(palette.inactive_caption_text(dark)),
                }
            }
        }
    }
}

#[test]
fn title_bar_dims_the_text_only_in_inactive_windows() {
    use crate::dock::{Dock, Look};
    use eframe::egui::{SystemTheme, ThemePreference};
    for (look, preference, theme, caption, active, inactive) in [
        (Look::Windows, ThemePreference::Light, SystemTheme::Light, 0xf3f3f3, 0x1a1a1a, 0x929292),
        (Look::Windows, ThemePreference::Dark, SystemTheme::Dark, 0x202020, 0xffffff, 0x797979),
        (Look::Windows, ThemePreference::System, SystemTheme::SystemDefault, u32::MAX, u32::MAX, u32::MAX),
        (Look::Classic, ThemePreference::System, SystemTheme::Dark, 0x080606, 0xdadada, 0x6b6a6a),
        (Look::Classic, ThemePreference::Light, SystemTheme::Dark, 0x080606, 0xdadada, 0x6b6a6a),
        (Look::Classic, ThemePreference::Dark, SystemTheme::Dark, 0x080606, 0xdadada, 0x6b6a6a),
    ] {
        let appearance = TitleBarAppearance::from(Dock { look, theme: preference, ..Default::default() });
        assert_eq!(appearance.theme, theme, "{look:?} {preference:?}");
        assert_eq!(appearance.colors(true), [caption, active], "{look:?} {preference:?} active COLORREFs");
        assert_eq!(appearance.colors(false), [caption, inactive], "{look:?} {preference:?} inactive COLORREFs");
        if theme == SystemTheme::SystemDefault {
            assert_eq!(appearance.activation_text(0), None);
            assert_eq!(appearance.activation_text(1), None);
        } else {
            assert_eq!(appearance.activation_text(0), Some(inactive));
            assert_eq!(appearance.activation_text(1), Some(active));
        }
    }
}

#[cfg(any(windows, test))]
fn clipboard_input(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

#[cfg(any(windows, test))]
fn open_clipboard_with_retry<T>(mut open: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 0..5 {
        match open() {
            // OpenClipboard reports ERROR_ACCESS_DENIED when another process has it open.
            Err(e) if e.raw_os_error() == Some(5) => std::thread::sleep(std::time::Duration::from_millis(10)),
            result => return result,
        }
    }
    open()
}

#[cfg(test)]
#[test]
fn clipboard_retries_contention_but_bounds_the_wait_and_preserves_other_errors() {
    for (code, busy_attempts, expected_calls) in [(5, 0, 1), (5, 2, 3), (5, 9, 6), (6, 9, 1)] {
        let mut calls = 0;
        let result = open_clipboard_with_retry(|| {
            calls += 1;
            if calls <= busy_attempts { Err(io::Error::from_raw_os_error(code)) } else { Ok(()) }
        });
        assert_eq!(calls, expected_calls);
        assert_eq!(result.err().and_then(|e| e.raw_os_error()), (calls <= busy_attempts).then_some(code));
    }
}

#[cfg(test)]
#[test]
fn clipboard_contains_exactly_the_requested_utf16_text() {
    for text in ["Pulse 0.1.0", "- Pulse reports…\n& 'C:\\ツール\\pulse.exe' usage 🟢", ""] {
        let units = clipboard_input(text);
        assert_eq!(units.last(), Some(&0));
        assert_eq!(String::from_utf16(&units[..units.len() - 1]).unwrap(), text);
    }
}

#[cfg(not(windows))]
pub fn os_version() -> String {
    "not on Windows".into()
}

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

#[cfg(not(windows))]
pub fn register_shortcut(_number: usize, _combo: Option<crate::shortcut::Combo>) -> bool {
    true
}

#[cfg(any(windows, test))]
fn overlay_style(style: i32) -> i32 {
    const WS_EX_NOACTIVATE: i32 = 0x08000000;
    const WS_EX_TOOLWINDOW: i32 = 0x80;
    const WS_EX_APPWINDOW: i32 = 0x40000;
    (style | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) & !WS_EX_APPWINDOW
}

#[cfg(any(windows, test))]
fn rail_popup_styles(style: i32, extended: i32) -> (i32, i32) {
    const WS_POPUP: i32 = 0x80000000u32 as i32;
    const WS_OVERLAPPEDWINDOW: i32 = 0x00cf0000;
    const EXTENDED_EDGES: i32 = 0x100 | 0x200 | 0x20000; // WINDOWEDGE, CLIENTEDGE, STATICEDGE
    ((style & !WS_OVERLAPPEDWINDOW) | WS_POPUP, overlay_style(extended) & !EXTENDED_EDGES)
}

#[cfg(test)]
#[test]
fn rail_is_a_popup_without_client_or_nonclient_borders() {
    let styles = rail_popup_styles(0x14cf0000, 0x00040310);
    assert_eq!(styles, (0x94000000u32 as i32, 0x08000090));
    assert_eq!(rail_popup_styles(styles.0, styles.1), styles);
}

#[cfg(any(windows, test))]
fn overlay_default_proc(msg: u32, lparam: isize, next: impl FnOnce(isize) -> isize) -> isize {
    match msg {
        0x0021 => 3,        // WM_MOUSEACTIVATE: MA_NOACTIVATE delivers the button press without taking focus.
        0x0085 => 0,        // WM_NCPAINT: the overlay has no native frame.
        0x0086 => next(-1), // WM_NCACTIVATE: let winit track activation, but skip the default caption repaint.
        _ => next(lparam),
    }
}

#[cfg(test)]
#[test]
fn overlay_clicks_keep_focus_and_activation_reaches_winit_without_frame_paint() {
    assert_eq!(overlay_default_proc(0x0021, 0, |_| panic!("default mouse activation")), 3);
    assert_eq!(overlay_default_proc(0x0085, 0, |_| panic!("native frame paint")), 0);
    assert_eq!(
        overlay_default_proc(0x0086, 0, |lparam| {
            assert_eq!(lparam, -1);
            17
        }),
        17
    );
    // The click, focus notifications and UI Automation queries still reach the next procedure intact.
    for msg in [0x0201, 0x0202, 0x0007, 0x0008, 0x003d] {
        assert_eq!(overlay_default_proc(msg, 23, |lparam| lparam), 23);
    }
}

#[cfg(test)]
#[test]
fn overlay_styles_converge_and_preserve_the_creation_time_bitmap_setting() {
    for bitmap in [0, 0x00200000] {
        let updated = overlay_style(bitmap | 0x40000);
        assert_eq!(updated, bitmap | 0x08000080);
        assert_eq!(overlay_style(updated), updated);
    }
}

#[cfg(not(windows))]
pub fn copy_text(text: &str) -> io::Result<()> {
    use std::{io::Write, process::Stdio};
    let mut child = Command::new("/usr/bin/pbcopy").stdin(Stdio::piped()).spawn()?;
    let written = child.stdin.take().expect("piped stdin").write_all(text.as_bytes());
    let status = child.wait()?;
    written?;
    if status.success() { Ok(()) } else { Err(io::Error::other(format!("Clipboard command exited with {status}"))) }
}

/// Only Windows reports the lock, sleep, input and microphone: a development build elsewhere hears nothing.
#[cfg(not(windows))]
pub fn start_signals(_: &pulse_core::signals::Signals) {}

#[cfg(not(windows))]
pub fn signed_in_at() -> Option<std::time::SystemTime> {
    None
}

#[cfg(not(windows))]
pub fn debug_line(_: &str) {}

#[cfg(windows)]
pub use win::*;

#[cfg(windows)]
mod win {
    mod accessibility;
    mod clipboard;
    mod cover;
    mod files;
    pub mod film;
    mod picture;
    mod player;
    mod signals;
    mod title_bar;
    use super::*;
    pub use accessibility::WindowAccessibility;
    pub use accessibility::trace::{start as start_alert_trace, usage_tree as trace_usage_tree};
    pub use clipboard::copy_text;
    pub use cover::{cover, hold_keyboard, release_keyboard};
    pub use files::{explore, pick_files, recycle, reveal, save_file, watch_folder};
    pub use picture::decode_picture;
    pub use player::Player;
    pub use signals::{debug_line, signed_in_at, start_signals};
    use std::{
        ffi::c_void,
        os::windows::{ffi::OsStrExt, process::CommandExt},
        ptr,
    };
    pub use title_bar::sync_title_bar;
    type Hwnd = *mut c_void;
    type Subclass = unsafe extern "system" fn(Hwnd, u32, usize, isize, usize, usize) -> isize;
    #[link(name = "comctl32")]
    unsafe extern "system" {
        fn SetWindowSubclass(hwnd: Hwnd, proc: Subclass, id: usize, data: usize) -> i32;
        fn GetWindowSubclass(hwnd: Hwnd, proc: Subclass, id: usize, data: *mut usize) -> i32;
        fn RemoveWindowSubclass(hwnd: Hwnd, proc: Subclass, id: usize) -> i32;
        fn DefSubclassProc(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> isize;
    }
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
        fn EnableMenuItem(menu: *mut c_void, position: u32, flags: u32) -> i32;
        fn EnumThreadWindows(thread: u32, callback: unsafe extern "system" fn(Hwnd, isize) -> i32, param: isize)
        -> i32;
        fn GetWindowTextW(hwnd: Hwnd, text: *mut u16, len: i32) -> i32;
        fn GetClientRect(hwnd: Hwnd, rect: *mut [i32; 4]) -> i32;
        fn GetDC(hwnd: Hwnd) -> *mut c_void;
        fn ReleaseDC(hwnd: Hwnd, dc: *mut c_void) -> i32;
        fn SetWindowRgn(hwnd: Hwnd, region: *mut c_void, redraw: i32) -> i32;
        fn GetWindowLongW(hwnd: Hwnd, index: i32) -> i32;
        fn SetWindowLongW(hwnd: Hwnd, index: i32, value: i32) -> i32;
        fn SetWindowPos(hwnd: Hwnd, after: Hwnd, x: i32, y: i32, width: i32, height: i32, flags: u32) -> i32;
        fn GetCursorPos(point: *mut [i32; 2]) -> i32;
        fn GetAsyncKeyState(key: i32) -> i16;
        fn GetForegroundWindow() -> Hwnd;
        fn SetForegroundWindow(hwnd: Hwnd) -> i32;
        fn GetFocus() -> Hwnd;
        fn SetFocus(hwnd: Hwnd) -> Hwnd;
        fn ShowWindow(hwnd: Hwnd, command: i32) -> i32;
        fn IsIconic(hwnd: Hwnd) -> i32;
        fn IsWindowVisible(hwnd: Hwnd) -> i32;
        fn RegisterHotKey(hwnd: Hwnd, id: i32, modifiers: u32, key: u32) -> i32;
        fn UnregisterHotKey(hwnd: Hwnd, id: i32) -> i32;
        fn SetTimer(hwnd: Hwnd, id: usize, ms: u32, proc: *const c_void) -> usize;
        fn KillTimer(hwnd: Hwnd, id: usize) -> i32;
        fn GetWindowRect(hwnd: Hwnd, rect: *mut [i32; 4]) -> i32;
        fn MonitorFromWindow(hwnd: Hwnd, flags: u32) -> Hwnd;
        fn ScreenToClient(hwnd: Hwnd, point: *mut [i32; 2]) -> i32;
        fn SendMessageW(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> isize;
    }
    #[link(name = "shcore")]
    unsafe extern "system" {
        fn GetDpiForMonitor(monitor: Hwnd, kind: i32, x: *mut u32, y: *mut u32) -> i32;
    }
    // What `overlay_frame` is told about its window.
    const RAIL: usize = 1;
    const TYPES: usize = 2;
    // The first shortcut's number with Windows. Its timer has the same one, clear of the tray icon's own.
    const SHORTCUT: usize = 0x5000;
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn PatBlt(dc: *mut c_void, x: i32, y: i32, w: i32, h: i32, op: u32) -> i32;
        fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> *mut c_void;
        fn DeleteObject(object: *mut c_void) -> i32;
    }
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmFlush() -> i32;
        fn DwmSetWindowAttribute(hwnd: Hwnd, attribute: u32, value: *const c_void, size: u32) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
    }

    fn personalization_light(name: &str) -> Option<bool> {
        let mut value = 0u32;
        let mut bytes = 4;
        unsafe {
            RegGetValueW(
                HKCU,
                wide(PERSONALIZE).as_ptr(),
                wide(name).as_ptr(),
                0x10,
                ptr::null_mut(),
                (&raw mut value).cast(),
                &mut bytes,
            ) == 0
        }
        .then_some(value != 0)
    }

    pub fn taskbar_light() -> bool {
        personalization_light("SystemUsesLightTheme").unwrap_or(false)
    }

    pub fn app_theme() -> Option<eframe::egui::Theme> {
        use eframe::egui::Theme;
        personalization_light("AppsUseLightTheme")
            .map(|light| if light || high_contrast() { Theme::Light } else { Theme::Dark })
    }

    fn high_contrast() -> bool {
        #[repr(C)]
        struct HighContrast {
            size: u32,
            flags: u32,
            default_scheme: *mut u16,
        }
        let mut contrast = HighContrast {
            size: std::mem::size_of::<HighContrast>() as u32,
            flags: 0,
            default_scheme: ptr::null_mut(),
        };
        // Match winit's Auto fallback for contrast themes.
        let ok = unsafe { SystemParametersInfoW(0x0042, contrast.size, (&raw mut contrast).cast(), 0) }; // SPI_GETHIGHCONTRAST
        ok != 0 && contrast.flags & 1 != 0 // HCF_HIGHCONTRASTON
    }

    const WM_SETTINGCHANGE: u32 = 0x001a;
    const WM_DISPLAYCHANGE: u32 = 0x007e;
    pub(super) const WM_DPICHANGED: u32 = 0x02e0;

    /// Tells the overlays their display's scaling. After a scaling change the resting rail kept its old size until the
    /// pointer next entered it, as if its own WM_DPICHANGED came only then. winit does nothing when it already has the
    /// scaling, so sending it again is harmless.
    pub(super) fn rescale_overlays() {
        unsafe extern "system" fn collect(hwnd: Hwnd, found: isize) -> i32 {
            if unsafe { GetWindowSubclass(hwnd, overlay_frame, 1, ptr::null_mut()) } != 0 {
                unsafe { (*(found as *mut Vec<Hwnd>)).push(hwnd) };
            }
            1
        }
        let mut overlays: Vec<Hwnd> = Vec::new();
        unsafe { EnumThreadWindows(GetCurrentThreadId(), collect, (&raw mut overlays) as isize) };
        for hwnd in overlays {
            let (mut x, mut y, mut rect) = (0u32, 0u32, [0i32; 4]);
            unsafe {
                // MONITOR_DEFAULTTONEAREST, MDT_EFFECTIVE_DPI
                if GetDpiForMonitor(MonitorFromWindow(hwnd, 2), 0, &mut x, &mut y) == 0
                    && GetWindowRect(hwnd, &mut rect) != 0
                {
                    // winit takes the corner from the rectangle and works out the size itself.
                    SendMessageW(hwnd, WM_DPICHANGED, ((y << 16) | x) as usize, (&raw const rect) as isize);
                }
            }
        }
    }

    /// Lets a pointer that comes back to the pixel it left on be seen again: see `reentry`.
    fn watch_reentry(hwnd: Hwnd) {
        const ID: usize = 3;
        unsafe extern "system" fn pointer(hwnd: Hwnd, msg: u32, w: usize, l: isize, id: usize, left: usize) -> isize {
            if msg == 0x0082 {
                unsafe { RemoveWindowSubclass(hwnd, pointer, id) }; // WM_NCDESTROY
            }
            let mut out = left != 0;
            let position = || {
                let mut at = [(l as i16) as i32, ((l >> 16) as i16) as i32];
                if matches!(msg, 0x020a | 0x020e) {
                    unsafe { ScreenToClient(hwnd, &mut at) }; // the wheel messages carry screen coordinates
                }
                at.map(|v| v as i16)
            };
            let mut moves = Vec::new();
            super::reentry::deliver(msg, &mut out, position, |msg, l| moves.push((msg, l)));
            if out != (left != 0) {
                unsafe { SetWindowSubclass(hwnd, pointer, id, usize::from(out)) };
            }
            for (msg, l) in moves {
                unsafe { DefSubclassProc(hwnd, msg, 0, l) };
            }
            unsafe { DefSubclassProc(hwnd, msg, w, l) }
        }
        unsafe {
            if GetWindowSubclass(hwnd, pointer, ID, ptr::null_mut()) == 0 {
                SetWindowSubclass(hwnd, pointer, ID, 0);
            }
        }
    }

    /// "Transparency effects" and the contrast themes, as they are now.
    pub fn comfort() -> crate::themes::Comfort {
        crate::themes::Comfort {
            transparency: personalization_light("EnableTransparency").unwrap_or(true),
            contrast: high_contrast(),
        }
    }

    /// The desktop picture's file.
    pub fn desktop_picture() -> Option<String> {
        let mut path = [0u16; 1024];
        // SPI_GETDESKWALLPAPER
        let ok = unsafe { SystemParametersInfoW(0x0073, path.len() as u32, path.as_mut_ptr().cast(), 0) };
        let end = path.iter().position(|c| *c == 0)?;
        (ok != 0 && end > 0).then(|| String::from_utf16_lossy(&path[..end]))
    }

    thread_local! { static CONTEXT: std::cell::RefCell<Option<eframe::egui::Context>> = const { std::cell::RefCell::new(None) }; }

    /// A clone, so the caller doesn't hold the borrow while Windows calls back in here.
    fn context() -> Option<eframe::egui::Context> {
        CONTEXT.with_borrow(Clone::clone)
    }

    /// Answers a close. The default would destroy the window: the notification icon with it, or only the rings.
    fn close_politely() -> isize {
        if let Some(ctx) = context() {
            super::request_quit(&ctx);
        }
        0
    }

    pub fn watch_theme_changes(hwnd: Hwnd, ctx: &eframe::egui::Context) {
        unsafe extern "system" fn changed(hwnd: Hwnd, msg: u32, w: usize, l: isize, _: usize, _: usize) -> isize {
            match super::parting(msg, w) {
                Some(Parting::Close) => return close_politely(),
                Some(Parting::SessionEnd) => {
                    crate::relaunch::quit(); // graphics going away now is no crash
                    // Windows gives a program about five seconds here.
                    pulse_core::providers::grok::finish_refresh(std::time::Duration::from_secs(3));
                }
                None => {}
            }
            if matches!(msg, WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED) {
                rescale_overlays();
                if let Some(ctx) = context() {
                    crate::wake_root(&ctx);
                    ctx.request_repaint_of(crate::rail::id());
                }
            } else if msg == 0x0082 {
                unsafe {
                    RemoveWindowSubclass(hwnd, changed, 1);
                }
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

    /// "Windows 10.0.26100", which is a Windows 11.
    pub fn os_version() -> String {
        #[repr(C)]
        struct Version {
            size: u32,
            major: u32,
            minor: u32,
            build: u32,
            platform: u32,
            service_pack: [u16; 128],
        }
        #[link(name = "ntdll")]
        unsafe extern "system" {
            fn RtlGetVersion(version: *mut Version) -> i32;
        }
        let size = size_of::<Version>() as u32;
        let mut v = Version { size, major: 0, minor: 0, build: 0, platform: 0, service_pack: [0; 128] };
        // It fills in the struct whose size is in its first field, and always succeeds.
        unsafe { RtlGetVersion(&mut v) };
        format!("Windows {}.{}.{}", v.major, v.minor, v.build)
    }

    pub fn cursor() -> Option<eframe::egui::Pos2> {
        let mut point = [0; 2];
        (unsafe { GetCursorPos(&raw mut point) } != 0).then(|| eframe::egui::pos2(point[0] as f32, point[1] as f32))
    }

    // A no-activate card doesn't receive keyboard or outside button events.
    pub fn card_buttons_down() -> (bool, bool) {
        unsafe { (GetAsyncKeyState(0x1b) < 0, GetAsyncKeyState(1) < 0 || GetAsyncKeyState(2) < 0) }
    }

    fn clear_background(hwnd: Hwnd, dc: *mut c_void) -> bool {
        let mut rect = [0; 4];
        // BLACKNESS clears the GDI backing pixels to transparent black under winit's blur-behind surface.
        unsafe { GetClientRect(hwnd, &raw mut rect) != 0 && PatBlt(dc, 0, 0, rect[2], rect[3], 0x42) != 0 }
    }

    /// Applies an overlay's new styles without moving or activating it, and keeps what Windows paints behind it
    /// see-through: the frame change paints white there.
    fn apply_frame(hwnd: Hwnd, see_through: bool) {
        unsafe {
            if see_through {
                // Windows 11 24H2 can directly honor the cleared backing bitmap's alpha.
                // Earlier builds keep the transparent blur-behind surface established by winit.
                let alpha = 1i32;
                DwmSetWindowAttribute(hwnd, 39, (&raw const alpha).cast(), 4); // DWMWA_REDIRECTIONBITMAP_ALPHA
            }
            SetWindowPos(hwnd, ptr::null_mut(), 0, 0, 0, 0, 0x37); // FRAMECHANGED without moving or activating
            let dc = if see_through { GetDC(hwnd) } else { ptr::null_mut() };
            if !dc.is_null() {
                clear_background(hwnd, dc);
                ReleaseDC(hwnd, dc);
            }
        }
    }

    unsafe extern "system" fn overlay_frame(hwnd: Hwnd, msg: u32, w: usize, l: isize, id: usize, kind: usize) -> isize {
        match msg {
            0x0021 if kind == TYPES => return unsafe { DefSubclassProc(hwnd, msg, w, l) }, // a click may activate it
            // winit writes both styles again when it shows the window or changes its topmost flag.
            0x007c if kind == RAIL && l != 0 => {
                // WM_STYLECHANGING, STYLESTRUCT { styleOld, styleNew }
                let next = unsafe { &mut (*(l as *mut [i32; 2]))[1] };
                match w as i32 {
                    -16 => *next = super::rail_popup_styles(*next, 0).0,
                    -20 => *next = super::rail_popup_styles(0, *next).1,
                    _ => {}
                }
            }
            _ if kind == RAIL && super::parting(msg, w) == Some(Parting::Close) => return close_politely(),
            0x0014 if clear_background(hwnd, w as *mut c_void) => return 1, // WM_ERASEBKGND
            0x0083 if w != 0 => return 0, // WM_NCCALCSIZE: the whole borderless window is client area.
            0x0082 => unsafe {
                RemoveWindowSubclass(hwnd, overlay_frame, id);
            },
            _ => {}
        }
        super::overlay_default_proc(msg, l, |param| unsafe { DefSubclassProc(hwnd, msg, w, param) })
    }

    fn window_named(title: &str) -> Option<Hwnd> {
        let mut search: (Vec<u16>, Hwnd) = (title.encode_utf16().collect(), ptr::null_mut());
        unsafe extern "system" fn visit(hwnd: Hwnd, data: isize) -> i32 {
            let (title, found) = unsafe { &mut *(data as *mut (Vec<u16>, Hwnd)) };
            let mut name = [0u16; 64];
            let n = unsafe { GetWindowTextW(hwnd, name.as_mut_ptr(), name.len() as i32) };
            if &name[..n as usize] != title.as_slice() {
                return 1;
            }
            *found = hwnd;
            0
        }
        unsafe { EnumThreadWindows(GetCurrentThreadId(), visit, (&raw mut search) as isize) };
        (!search.1.is_null()).then_some(search.1)
    }

    // Keep the unused part of the resting rail window click-through to other applications.
    #[derive(Default)]
    pub struct RailRegion {
        window: usize,
        applied: Option<[i32; 4]>,
    }

    impl RailRegion {
        pub fn apply(&mut self, rect: Option<[i32; 4]>) {
            let Some(hwnd) = window_named("Pulse rings") else { return };
            if self.window != hwnd as usize {
                self.window = hwnd as usize;
                self.applied = None;
            }
            if self.applied == rect {
                return;
            }
            let Some([left, top, right, bottom]) = rect else {
                if unsafe { SetWindowRgn(hwnd, ptr::null_mut(), 1) } != 0 {
                    self.applied = None;
                }
                return;
            };
            unsafe {
                let region = CreateRectRgn(left, top, right, bottom);
                if !region.is_null() {
                    // The compact frame was submitted on the previous paint. Let DWM present it before cropping.
                    DwmFlush();
                    if SetWindowRgn(hwnd, region, 1) == 0 {
                        DeleteObject(region);
                    } else {
                        self.applied = rect; // Windows owns the region on success.
                    }
                }
            }
        }
    }

    pub fn usage_foreground() -> bool {
        let usage = window_named("Pulse usage");
        let foreground = usage.map(|_| unsafe { GetForegroundWindow() });
        let in_usage = usage.is_some() && usage == foreground;
        accessibility::trace::record(|| {
            let hwnd = foreground.unwrap_or_else(|| unsafe { GetForegroundWindow() });
            let source = if in_usage { "usage" } else { "alert" };
            format!("alert_route source={source} foreground={hwnd:p} usage={:p}", usage.unwrap_or(ptr::null_mut()))
        });
        in_usage
    }

    /// Disables a menu's item and dims it. muda's own `set_enabled` disables one without a sign of it.
    pub fn dim_menu_item(menu: isize, position: usize) {
        unsafe { EnableMenuItem(menu as *mut c_void, position as u32, 0x400 | 0x1) }; // MF_BYPOSITION | MF_GRAYED
    }

    // Run in the notification icon or menu callback while the shell is dispatching the user's input.
    pub fn activate_usage() -> bool {
        let Some(hwnd) = window_named("Pulse usage") else { return false };
        unsafe {
            ShowWindow(hwnd, if IsIconic(hwnd) != 0 { 9 } else { 5 }); // SW_RESTORE or SW_SHOW
            if GetForegroundWindow() != hwnd {
                SetForegroundWindow(hwnd);
            }
            if GetForegroundWindow() == hwnd {
                SetFocus(hwnd);
                return GetFocus() == hwnd;
            }
        }
        false
    }

    // winit's active flag affects the initial show. Keep clicks on an overlay from activating it later.
    pub fn nonactivating(title: &str) {
        let Some(hwnd) = window_named(title) else { return };
        watch_reentry(hwnd);
        let rail = title == "Pulse rings";
        let style = unsafe { GetWindowLongW(hwnd, -20) };
        let normal = unsafe { GetWindowLongW(hwnd, -16) };
        let (popup, updated) =
            if rail { super::rail_popup_styles(normal, style) } else { (normal, super::overlay_style(style)) };
        let mut data = 0;
        let framed = unsafe { GetWindowSubclass(hwnd, overlay_frame, 1, &raw mut data) } != 0;
        // A card that was typed in is an ordinary overlay again.
        let new_frame =
            (!framed || data == TYPES) && unsafe { SetWindowSubclass(hwnd, overlay_frame, 1, usize::from(rail)) } != 0;
        if popup != normal {
            unsafe { SetWindowLongW(hwnd, -16, popup) };
        }
        let style_changed = updated != style && {
            unsafe {
                SetWindowLongW(hwnd, -20, updated);
                GetWindowLongW(hwnd, -20) == updated
            }
        };
        if new_frame || style_changed || normal != popup {
            if rail && new_frame {
                let no_border = 0xfffffffeu32; // DWMWA_COLOR_NONE
                unsafe { DwmSetWindowAttribute(hwnd, 34, (&raw const no_border).cast(), 4) }; // DWMWA_BORDER_COLOR
            }
            apply_frame(hwnd, rail);
        }
    }

    thread_local! {
        /// The window that had the keyboard before an overlay took it.
        static LENDER: std::cell::Cell<Hwnd> = const { std::cell::Cell::new(ptr::null_mut()) };
        static SHORTCUTS: std::cell::RefCell<Option<Shortcuts>> = const { std::cell::RefCell::new(None) };
    }

    /// Lets this overlay be typed in, and moves the keyboard to it the first time it's asked.
    pub fn take_keyboard(title: &str) {
        let Some(hwnd) = window_named(title) else { return };
        let mut data = 0;
        unsafe {
            // A card opens hidden, and a hidden window can't take the keyboard. Its next frame asks again.
            let taken = GetWindowSubclass(hwnd, overlay_frame, 1, &raw mut data) != 0 && data == TYPES;
            if taken || IsWindowVisible(hwnd) == 0 {
                return;
            }
            SetWindowSubclass(hwnd, overlay_frame, 1, TYPES);
            let style = super::overlay_style(GetWindowLongW(hwnd, -20)) & !0x08000000; // WS_EX_NOACTIVATE
            SetWindowLongW(hwnd, -20, style);
            apply_frame(hwnd, true);
            LENDER.set(GetForegroundWindow());
            // Allowed: the click on the ring, or the shortcut, was this app's input.
            SetForegroundWindow(hwnd);
            SetFocus(hwnd);
        }
    }

    /// Gives the keyboard back, unless the user has already moved to another window.
    pub fn return_keyboard(title: &str) {
        let lender = LENDER.replace(ptr::null_mut());
        if !lender.is_null() && window_named(title) == Some(unsafe { GetForegroundWindow() }) {
            unsafe { SetForegroundWindow(lender) };
        }
    }

    #[cfg_attr(test, allow(dead_code))]
    pub fn ctrl_down() -> bool {
        unsafe { GetAsyncKeyState(0x11) < 0 }
    }

    struct Shortcuts {
        window: Hwnd,
        pressed: Box<dyn Fn(usize, bool)>,
        keys: Vec<u32>,
    }

    /// Reports each registered shortcut's number as it goes down (true) and comes up. `hwnd` is the tray icon's window.
    pub fn watch_shortcuts(hwnd: Hwnd, pressed: impl Fn(usize, bool) + 'static) {
        unsafe extern "system" fn proc(hwnd: Hwnd, msg: u32, w: usize, l: isize, _: usize, _: usize) -> isize {
            let report = |down| {
                SHORTCUTS.with_borrow(|s| {
                    if let Some(s) = s {
                        (s.pressed)(w - SHORTCUT, down);
                    }
                });
            };
            let ours =
                w >= SHORTCUT && SHORTCUTS.with_borrow(|s| s.as_ref().is_some_and(|s| w - SHORTCUT < s.keys.len()));
            match msg {
                0x0312 if ours => {
                    // WM_HOTKEY says nothing about the release, so a timer looks for it while the key is down.
                    unsafe { SetTimer(hwnd, w, 15, ptr::null()) };
                    report(true);
                    return 0;
                }
                0x0113 if ours => {
                    let key = SHORTCUTS.with_borrow(|s| s.as_ref().map_or(0, |s| s.keys[w - SHORTCUT]));
                    if unsafe { GetAsyncKeyState(key as i32) } >= 0 {
                        unsafe { KillTimer(hwnd, w) };
                        report(false);
                    }
                    return 0;
                }
                0x0082 => {
                    unsafe { RemoveWindowSubclass(hwnd, proc, 2) };
                    SHORTCUTS.with_borrow_mut(|s| *s = None);
                }
                _ => {}
            }
            unsafe { DefSubclassProc(hwnd, msg, w, l) }
        }
        SHORTCUTS
            .with_borrow_mut(|s| *s = Some(Shortcuts { window: hwnd, pressed: Box::new(pressed), keys: Vec::new() }));
        unsafe {
            SetWindowSubclass(hwnd, proc, 2, 0);
        }
    }

    /// Registers a shortcut under its number, or gives it up. False when another app has the keys.
    pub fn register_shortcut(number: usize, combo: Option<crate::shortcut::Combo>) -> bool {
        SHORTCUTS.with_borrow_mut(|s| {
            let Some(s) = s else { return false };
            let id = (SHORTCUT + number) as i32;
            let Some(combo) = combo else { return unsafe { UnregisterHotKey(s.window, id) != 0 } };
            let Some(key) = combo.virtual_key() else { return false };
            // MOD_ALT, MOD_CONTROL, MOD_SHIFT and MOD_NOREPEAT
            let held = [(combo.alt, 1), (combo.ctrl, 2), (combo.shift, 4), (true, 0x4000)];
            let modifiers = held.iter().filter(|(on, _)| *on).map(|(_, bit)| bit).sum();
            s.keys.resize(s.keys.len().max(number + 1), 0);
            s.keys[number] = key;
            unsafe { RegisterHotKey(s.window, id, modifiers, key) != 0 }
        })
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

#[cfg(not(windows))]
mod elsewhere;
#[cfg(not(windows))]
pub use elsewhere::*;
