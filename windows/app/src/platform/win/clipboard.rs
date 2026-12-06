use super::{Hwnd, clipboard_input, open_clipboard_with_retry, window_named};
use std::{io, mem, ptr};

const CF_UNICODETEXT: u32 = 13;

#[link(name = "user32")]
unsafe extern "system" {
    fn OpenClipboard(owner: Hwnd) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(format: u32, memory: Hwnd) -> Hwnd;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalAlloc(flags: u32, bytes: usize) -> Hwnd;
    fn GlobalLock(memory: Hwnd) -> *mut u16;
    fn GlobalUnlock(memory: Hwnd) -> i32;
    fn GlobalFree(memory: Hwnd) -> Hwnd;
}

struct Clipboard;
impl Clipboard {
    fn open(owner: Hwnd) -> io::Result<Self> {
        open_clipboard_with_retry(|| {
            if unsafe { OpenClipboard(owner) } == 0 { Err(io::Error::last_os_error()) } else { Ok(Self) }
        })
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

struct GlobalMemory(Hwnd);
impl Drop for GlobalMemory {
    fn drop(&mut self) {
        unsafe { GlobalFree(self.0) };
    }
}

pub fn copy_text(text: &str) -> io::Result<()> {
    let owner = window_named("Pulse Settings").ok_or_else(|| io::Error::other("Settings window unavailable"))?;
    let units = clipboard_input(text);
    unsafe {
        let handle = GlobalAlloc(2, mem::size_of_val(units.as_slice())); // GMEM_MOVEABLE
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let memory = GlobalMemory(handle);
        let data = GlobalLock(handle);
        if data.is_null() {
            return Err(io::Error::last_os_error());
        }
        ptr::copy_nonoverlapping(units.as_ptr(), data, units.len());
        GlobalUnlock(handle);
        let _open = Clipboard::open(owner)?;
        if EmptyClipboard() == 0 || SetClipboardData(CF_UNICODETEXT, handle).is_null() {
            return Err(io::Error::last_os_error());
        }
        mem::forget(memory); // Windows owns the movable block after SetClipboardData succeeds.
    }
    Ok(())
}

#[test]
#[ignore = "read-only Windows fixture check; copy the test version from Settings first"]
fn version_on_the_native_clipboard_matches_exactly() {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetClipboardData(format: u32) -> Hwnd;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalSize(memory: Hwnd) -> usize;
    }
    let expected = clipboard_input(concat!("Pulse ", env!("CARGO_PKG_VERSION")));
    let _open = Clipboard::open(ptr::null_mut()).unwrap();
    unsafe {
        let memory = GetClipboardData(CF_UNICODETEXT);
        assert!(!memory.is_null() && GlobalSize(memory) >= mem::size_of_val(expected.as_slice()));
        let units = GlobalLock(memory);
        assert!(!units.is_null());
        let matches = std::slice::from_raw_parts(units, expected.len()) == expected;
        GlobalUnlock(memory);
        assert!(matches, "copied version must match through the terminating NUL");
    }
}
