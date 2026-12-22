//! What the pet asks of Windows: the Documents folder, the microphone's switch, and opening what a reply links to.

use std::path::{Path, PathBuf};

pub const MICROPHONE_SETTINGS: &str = "ms-settings:privacy-microphone";

/// The user's real Documents folder, which OneDrive or the user may have moved.
pub fn documents(home: &Path) -> PathBuf {
    known_documents().unwrap_or_else(|| home.join("Documents"))
}

/// Windows' switches for desktop apps: off is `Deny`, and one never touched has no value.
pub fn microphone_allowed() -> bool {
    switches_allow(consent)
}

fn switches_allow(value: impl Fn(&str) -> Option<String>) -> bool {
    ["", r"\NonPackaged"].iter().all(|key| value(key).is_none_or(|v| !v.eq_ignore_ascii_case("Deny")))
}

/// Windows' own programs take a path without the `\\?\` that `canonicalize` puts before it.
fn ordinary(path: &Path) -> String {
    let path = path.to_string_lossy();
    path.strip_prefix(r"\\?\").filter(|p| p.as_bytes().get(1) == Some(&b':')).unwrap_or(&path).to_owned()
}

pub fn open(path: &Path) {
    start(&ordinary(path));
}

pub fn open_link(link: &str) {
    start(link);
}

pub fn show_in_explorer(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Explorer reads its own command line: the quotes go around the path only. A path never holds one.
        let explorer = std::env::var_os("WINDIR").map(|dir| PathBuf::from(dir).join("explorer.exe"));
        if let Some(explorer) = explorer {
            let _ = std::process::Command::new(explorer).raw_arg(format!("/select,\"{}\"", ordinary(path))).spawn();
        }
    }
    #[cfg(not(windows))]
    let _ = ordinary(path); // a development build elsewhere opens nothing
}

#[cfg(not(windows))]
fn known_documents() -> Option<PathBuf> {
    None
}

#[cfg(not(windows))]
fn consent(_key: &str) -> Option<String> {
    None
}

#[cfg(not(windows))]
fn start(_what: &str) {}

#[cfg(windows)]
use win::{consent, known_documents, start};

#[cfg(windows)]
mod win {
    use std::{
        ffi::{OsString, c_void},
        os::windows::ffi::OsStringExt,
        path::PathBuf,
        ptr,
    };

    type Handle = *mut c_void;

    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    const DOCUMENTS: Guid = Guid(0xfdd3_9ad0, 0x238f, 0x46af, [0xad, 0xb4, 0x6c, 0x85, 0x48, 0x03, 0x69, 0xc7]);

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: Handle, path: *mut *mut u16) -> i32;
        fn ShellExecuteW(
            hwnd: Handle,
            verb: *const u16,
            file: *const u16,
            parameters: *const u16,
            folder: *const u16,
            show: i32,
        ) -> Handle;
    }
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoTaskMemFree(memory: *mut c_void);
    }
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(
            key: Handle,
            sub: *const u16,
            value: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut c_void,
            bytes: *mut u32,
        ) -> i32;
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    pub fn known_documents() -> Option<PathBuf> {
        let mut path = ptr::null_mut();
        unsafe {
            let found = SHGetKnownFolderPath(&DOCUMENTS, 0, ptr::null_mut(), &raw mut path) == 0;
            let folder = (found && !path.is_null()).then(|| {
                let length = (0..).take_while(|i| *path.add(*i) != 0).count();
                PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(path, length)))
            });
            CoTaskMemFree(path.cast()); // to be freed even after a failure
            folder
        }
    }

    pub fn consent(key: &str) -> Option<String> {
        const MICROPHONE: &str =
            r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
        let mut value = [0u16; 32];
        let mut bytes = size_of_val(&value) as u32;
        let read = unsafe {
            RegGetValueW(
                -2147483647isize as Handle, // HKEY_CURRENT_USER
                wide(&format!("{MICROPHONE}{key}")).as_ptr(),
                wide("Value").as_ptr(),
                0x2, // RRF_RT_REG_SZ
                ptr::null_mut(),
                value.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        (read == 0).then(|| String::from_utf16_lossy(&value).trim_end_matches('\0').to_owned())
    }

    pub fn start(what: &str) {
        // Without a verb Windows uses the kind's own default, as a double-click does.
        unsafe { ShellExecuteW(ptr::null_mut(), ptr::null(), wide(what).as_ptr(), ptr::null(), ptr::null(), 1) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn either_microphone_switch_blocks_a_call() {
        let set = |all: Option<&'static str>, desktop: Option<&'static str>| {
            switches_allow(|key| if key.is_empty() { all } else { desktop }.map(str::to_owned))
        };
        assert!(set(None, None));
        assert!(set(Some("Allow"), Some("Allow")));
        assert!(!set(Some("Deny"), Some("Allow")));
        assert!(!set(Some("Allow"), Some("deny")));
    }

    #[test]
    fn explorer_gets_an_ordinary_path() {
        assert_eq!(ordinary(Path::new(r"\\?\C:\Users\me\a b.md")), r"C:\Users\me\a b.md");
        assert_eq!(ordinary(Path::new(r"\\?\UNC\server\share")), r"\\?\UNC\server\share");
        assert_eq!(ordinary(Path::new(r"C:\a.md")), r"C:\a.md");
    }
}
