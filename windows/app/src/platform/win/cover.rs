//! The break screen's windows: laid over whole displays, with the keyboard for as long as the break lasts.

use super::{DwmSetWindowAttribute, Hwnd, window_named};
use eframe::egui::Rect;
use std::{cell::Cell, ptr};

#[link(name = "user32")]
unsafe extern "system" {
    fn GetWindowRect(hwnd: Hwnd, rect: *mut [i32; 4]) -> i32;
    fn SetWindowPos(hwnd: Hwnd, after: Hwnd, x: i32, y: i32, width: i32, height: i32, flags: u32) -> i32;
    fn IsWindowVisible(hwnd: Hwnd) -> i32;
    fn IsHungAppWindow(hwnd: Hwnd) -> i32;
    fn GetForegroundWindow() -> Hwnd;
    fn SetForegroundWindow(hwnd: Hwnd) -> i32;
    fn SetFocus(hwnd: Hwnd) -> Hwnd;
    fn GetWindowThreadProcessId(hwnd: Hwnd, process: *mut u32) -> u32;
    fn AttachThreadInput(from: u32, to: u32, attach: i32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadId() -> u32;
}

const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWCP_DONOTROUND: u32 = 1;
const DWMWA_BORDER_COLOR: u32 = 34;
const NO_BORDER: u32 = 0xffff_fffe; // DWMWA_COLOR_NONE

thread_local! {
    /// The window that had the keyboard before the break, and how often it was asked for.
    static LENDER: Cell<(Hwnd, u8)> = const { Cell::new((ptr::null_mut(), 0)) };
}

/// Lays this window over `display` (pixels), above everything. In pixels, because the window may lie on a display with
/// another scale than the one its size was worked out with.
pub fn cover(title: &str, display: Rect) {
    let Some(hwnd) = window_named(title) else { return };
    // winit leaves a window without a title bar one pixel at the top that shows what's behind it: kept off the display.
    let wanted = [display.left(), display.top() - 1.0, display.right(), display.bottom()].map(|v| v.round() as i32);
    let mut now = [0; 4];
    unsafe {
        // Windows 11 rounds a window's corners and draws a line around it, which would show the desktop at the edge.
        for (attribute, value) in [(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND), (DWMWA_BORDER_COLOR, NO_BORDER)]
        {
            DwmSetWindowAttribute(hwnd, attribute, (&raw const value).cast(), 4);
        }
        if GetWindowRect(hwnd, &raw mut now) != 0 && now != wanted {
            let [left, top, right, bottom] = wanted;
            // HWND_TOPMOST, without activating
            SetWindowPos(hwnd, ptr::without_provenance_mut(usize::MAX), left, top, right - left, bottom - top, 0x10);
        }
    }
}

/// Moves the keyboard to this window, so what is typed doesn't reach the app under the break. Asked on each frame, it
/// tries until it has it, then never again: the user may go elsewhere.
pub fn hold_keyboard(title: &str) {
    let (lender, tries) = LENDER.get();
    let Some(hwnd) = window_named(title) else { return };
    unsafe {
        // a window opens hidden, and a hidden one can't have the keyboard
        if tries >= 20 || IsWindowVisible(hwnd) == 0 {
            return;
        }
        let front = GetForegroundWindow();
        if front == hwnd {
            LENDER.set((lender, u8::MAX));
            return;
        }
        LENDER.set((if lender.is_null() { front } else { lender }, tries + 1));
        // Windows lets only the app with the last input come forward. A break comes on its own, so this thread shares
        // the front window's input for the moment it takes; never a window that hangs, which would hang this one too.
        let (own, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(front, ptr::null_mut()));
        let shares = other != 0 && other != own && IsHungAppWindow(front) == 0 && AttachThreadInput(own, other, 1) != 0;
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        if shares {
            AttachThreadInput(own, other, 0);
        }
    }
}

/// Gives the keyboard back as the break ends, unless the user has already moved to another window.
pub fn release_keyboard(title: &str) {
    let (lender, _) = LENDER.replace((ptr::null_mut(), 0));
    if !lender.is_null() && window_named(title) == Some(unsafe { GetForegroundWindow() }) {
        unsafe { SetForegroundWindow(lender) };
    }
}
