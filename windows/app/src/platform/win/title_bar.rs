use super::{
    DefSubclassProc, DwmSetWindowAttribute, GetForegroundWindow, GetWindowSubclass, Hwnd, RemoveWindowSubclass,
    SetWindowSubclass,
};
use super::{TitleBarAppearance, WM_DPICHANGED, rescale_overlays, watch_reentry, window_named};
use crate::dock::Dock;
use eframe::egui::{Context, ViewportCommand, ViewportId};

const WM_SETTINGCHANGE: u32 = 0x001a;
const WM_SHOWWINDOW: u32 = 0x0018;
const WM_NCACTIVATE: u32 = 0x0086;
const WM_NCDESTROY: u32 = 0x0082;
const DWMWA_CAPTION_COLOR: u32 = 35;
const DWMWA_TEXT_COLOR: u32 = 36;

#[derive(Clone)]
struct TitleBar {
    ctx: Context,
    id: ViewportId,
    appearance: TitleBarAppearance,
}

impl TitleBar {
    fn apply(&self, hwnd: Hwnd) {
        // Explicit caption and text colors are available on Windows 11. The native theme also controls the buttons.
        let active = hwnd == unsafe { GetForegroundWindow() };
        let [caption, text] = self.appearance.colors(active);
        set_color(hwnd, DWMWA_CAPTION_COLOR, caption);
        set_color(hwnd, DWMWA_TEXT_COLOR, text);
        self.ctx.send_viewport_cmd_to(self.id, ViewportCommand::SetTheme(self.appearance.theme));
    }
}

fn set_color(hwnd: Hwnd, attribute: u32, color: u32) {
    unsafe { DwmSetWindowAttribute(hwnd, attribute, (&raw const color).cast(), 4) };
}

unsafe extern "system" fn title_bar(hwnd: Hwnd, msg: u32, w: usize, l: isize, id: usize, data: usize) -> isize {
    if msg == WM_NCDESTROY {
        unsafe {
            RemoveWindowSubclass(hwnd, title_bar, id);
            drop(Box::from_raw(data as *mut TitleBar));
        }
    }
    if msg == WM_NCACTIVATE {
        // Set only the text before Windows draws the caption and its buttons for the new state.
        let appearance = unsafe { (*(data as *const TitleBar)).appearance };
        if let Some(text) = appearance.activation_text(w) {
            set_color(hwnd, DWMWA_TEXT_COLOR, text);
        }
    }
    let result = unsafe { DefSubclassProc(hwnd, msg, w, l) };
    if msg == WM_DPICHANGED {
        rescale_overlays(); // Usage and Settings hear of a scaling change at once, the resting rail doesn't
    }
    if matches!(msg, WM_SETTINGCHANGE | WM_DPICHANGED) || (msg == WM_SHOWWINDOW && w != 0) {
        // winit can reapply the system theme downstream. Read the state again in case it destroyed the window.
        let mut current = 0;
        if unsafe { GetWindowSubclass(hwnd, title_bar, id, &mut current) } != 0 {
            let state = unsafe { (*(current as *const TitleBar)).clone() };
            state.apply(hwnd);
        }
    }
    result
}

pub fn sync_title_bar(ctx: &Context, title: &str, dock: Dock) {
    let Some(hwnd) = window_named(title) else { return };
    watch_reentry(hwnd);
    let mut dock = dock;
    if matches!(dock.look, crate::dock::Look::Themes(_)) {
        dock.theme = ctx.theme().into(); // a theme names its colours in Auto too
    }
    let appearance = dock.into();
    let mut data = 0;
    if unsafe { GetWindowSubclass(hwnd, title_bar, 1, &mut data) } != 0 {
        let state = unsafe { &mut *(data as *mut TitleBar) };
        if state.appearance != appearance {
            state.appearance = appearance;
            state.clone().apply(hwnd);
        }
    } else {
        let state = TitleBar { ctx: ctx.clone(), id: ctx.viewport_id(), appearance };
        let owned = Box::into_raw(Box::new(state.clone()));
        if unsafe { SetWindowSubclass(hwnd, title_bar, 1, owned as usize) } == 0 {
            unsafe { drop(Box::from_raw(owned)) };
        }
        state.apply(hwnd);
    }
}
