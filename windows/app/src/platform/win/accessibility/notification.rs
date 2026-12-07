use super::{Hwnd, trace};
use std::{ffi::c_void, ptr};

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

const IID_IACCESSIBLE: Guid = Guid(0x618736e0, 0x3c3d, 0x11cf, [0x81, 0x0c, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71]);

#[link(name = "uiautomationcore")]
unsafe extern "system" {
    fn UiaClientsAreListening() -> i32;
}
#[link(name = "oleacc")]
unsafe extern "system" {
    fn AccessibleObjectFromWindow(hwnd: Hwnd, object: u32, iid: *const Guid, accessible: *mut *mut c_void) -> i32;
}
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *const c_void, flags: u32) -> i32;
    fn CoUninitialize();
}
#[link(name = "shlwapi")]
unsafe extern "system" {
    fn IUnknown_AtomicRelease(object: *mut *mut c_void);
}

struct Interface(*mut c_void);
impl Drop for Interface {
    fn drop(&mut self) {
        unsafe { IUnknown_AtomicRelease(&raw mut self.0) };
    }
}

pub(super) fn connect(hwnd: Hwnd) {
    if unsafe { UiaClientsAreListening() } == 0 {
        trace::record(|| format!("alert_existing_msaa_lookup_skipped hwnd={hwnd:p} listeners=0"));
        return;
    }
    // Looking up our provider sends WM_GETOBJECT to our UI thread. Keep that thread pumping messages.
    let hwnd = hwnd as usize;
    let result = std::thread::Builder::new().name("Pulse alert accessibility".into()).spawn(move || {
        let hr = unsafe { CoInitializeEx(ptr::null(), 0) }; // COINIT_MULTITHREADED
        if hr < 0 {
            eprintln!("Pulse alert: CoInitializeEx returned {hr:#010x}");
            return;
        }
        let mut accessible = Interface(ptr::null_mut());
        trace::record(|| format!("alert_existing_msaa_lookup_begin hwnd={hwnd:#x} object_id=-4"));
        let hr = unsafe {
            AccessibleObjectFromWindow(hwnd as Hwnd, (-4_i32) as u32, &IID_IACCESSIBLE, &raw mut accessible.0)
        };
        trace::record(|| format!("alert_existing_msaa_lookup_returned hwnd={hwnd:#x} hresult={hr:#010x}"));
        drop(accessible);
        unsafe { CoUninitialize() };
        if hr < 0 {
            eprintln!("Pulse alert: AccessibleObjectFromWindow returned {hr:#010x}");
        }
    });
    if let Err(error) = result {
        eprintln!("Pulse alert: could not connect the accessibility provider: {error}");
    }
}
