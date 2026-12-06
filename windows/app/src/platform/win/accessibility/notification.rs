use super::Hwnd;
use std::{ffi::c_void, ptr};

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

const IID_IACCESSIBLE: Guid = Guid(0x618736e0, 0x3c3d, 0x11cf, [0x81, 0x0c, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71]);

#[link(name = "uiautomationcore")]
unsafe extern "system" {
    fn UiaClientsAreListening() -> i32;
    fn UiaProviderFromIAccessible(accessible: *mut c_void, child: i32, flags: u32, provider: *mut *mut c_void) -> i32;
    fn UiaRaiseNotificationEvent(
        provider: *mut c_void,
        kind: i32,
        processing: i32,
        text: *const u16,
        activity: *const u16,
    ) -> i32;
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
#[link(name = "oleaut32")]
unsafe extern "system" {
    fn SysAllocStringLen(text: *const u16, len: u32) -> *mut u16;
    fn SysFreeString(text: *mut u16);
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

struct Bstr(*mut u16);
impl Bstr {
    fn new(text: &str) -> Option<Self> {
        let wide: Vec<_> = text.encode_utf16().collect();
        let value = unsafe { SysAllocStringLen(wide.as_ptr(), wide.len().try_into().ok()?) };
        (!value.is_null()).then_some(Self(value))
    }
}
impl Drop for Bstr {
    fn drop(&mut self) {
        unsafe { SysFreeString(self.0) };
    }
}

pub(super) fn announce(hwnd: Hwnd, message: String) {
    if unsafe { UiaClientsAreListening() } == 0 {
        return;
    }
    // Looking up our provider sends WM_GETOBJECT to our UI thread. Keep that thread pumping messages.
    let hwnd = hwnd as usize;
    let result = std::thread::Builder::new().name("Pulse UIA notification".into()).spawn(move || {
        let hr = unsafe { CoInitializeEx(ptr::null(), 0) }; // COINIT_MULTITHREADED
        if hr < 0 {
            eprintln!("Pulse alert: CoInitializeEx returned {hr:#010x}");
            return;
        }
        let result = notify(hwnd as Hwnd, &message);
        unsafe { CoUninitialize() };
        if let Err((api, hr)) = result {
            eprintln!("Pulse alert: {api} returned {hr:#010x}");
        }
    });
    if let Err(error) = result {
        eprintln!("Pulse alert: could not start UI Automation notification: {error}");
    }
}

fn notify(hwnd: Hwnd, message: &str) -> Result<(), (&'static str, i32)> {
    let mut accessible = Interface(ptr::null_mut());
    let hr = unsafe { AccessibleObjectFromWindow(hwnd, (-4_i32) as u32, &IID_IACCESSIBLE, &raw mut accessible.0) }; // OBJID_CLIENT
    if hr < 0 || accessible.0.is_null() {
        return Err(("AccessibleObjectFromWindow", hr));
    }
    let provider = alert_provider(&accessible)?;
    let alloc_error = ("SysAllocStringLen", 0x8007000e_u32 as i32);
    let text = Bstr::new(message).ok_or(alloc_error)?;
    let activity = Bstr::new("Pulse.UsageLimit").ok_or(alloc_error)?;
    let hr = unsafe { UiaRaiseNotificationEvent(provider.0, 4, 0, text.0, activity.0) }; // Other, ImportantAll
    if hr < 0 { Err(("UiaRaiseNotificationEvent", hr)) } else { Ok(()) }
}

fn alert_provider(accessible: &Interface) -> Result<Interface, (&'static str, i32)> {
    // Prefer the original AccessKit provider. Windows can also expose a standard MSAA client object.
    let get = |flags| {
        let mut provider = Interface(ptr::null_mut());
        let hr = unsafe { UiaProviderFromIAccessible(accessible.0, 0, flags, &raw mut provider.0) };
        if hr >= 0 && !provider.0.is_null() { Ok(provider) } else { Err(("UiaProviderFromIAccessible", hr)) }
    };
    get(1).or_else(|_| get(0)) // UIA_PFIA_UNWRAP_BRIDGE, UIA_PFIA_DEFAULT
}
