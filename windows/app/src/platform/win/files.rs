//! Explorer, the Recycle Bin, the file dialogs and a watch on a folder.

use super::{GetForegroundWindow, Hwnd, wide};
use std::ffi::OsStr;
use std::os::windows::{ffi::OsStrExt, process::CommandExt};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOF_NO_UI, FOFX_RECYCLEONDELETE, FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FileOpenDialog,
    FileOperation, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileOperation, IFileSaveDialog, IShellItem,
    SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};
use windows::core::{Interface, PCWSTR, Result};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn FindFirstChangeNotificationW(path: *const u16, subtree: i32, filter: u32) -> Hwnd;
    fn FindNextChangeNotification(handle: Hwnd) -> i32;
    fn FindCloseChangeNotification(handle: Hwnd) -> i32;
    fn WaitForSingleObject(handle: Hwnd, ms: u32) -> u32;
}

/// Opens a folder in Explorer, or a web address in the browser.
pub fn explore(what: impl AsRef<OsStr>) {
    let _ = std::process::Command::new("explorer.exe").arg(what).spawn();
}

/// Shows a file selected in its folder.
pub fn reveal(file: &Path) {
    let mut select = std::ffi::OsString::from("/select,\"");
    select.push(file);
    select.push("\"");
    let _ = std::process::Command::new("explorer.exe").raw_arg(select).spawn();
}

fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

/// Runs shell calls on this thread, which must not be the window's own.
fn with_shell<T>(run: impl FnOnce() -> Result<T>) -> Result<T> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
    let result = run();
    unsafe { CoUninitialize() };
    result
}

/// Moves a file to the Recycle Bin, and nowhere else: it stays where there is none.
pub fn recycle(file: &Path) -> std::result::Result<(), String> {
    let path = wide_path(file);
    let done = with_shell(|| unsafe {
        let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
        operation.SetOperationFlags(FOF_NO_UI | FOFX_RECYCLEONDELETE)?;
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None)?;
        operation.DeleteItem(&item, None)?;
        operation.PerformOperations()?;
        Ok(!operation.GetAnyOperationsAborted()?.as_bool())
    });
    match done {
        Ok(true) if !file.exists() => Ok(()),
        Ok(_) => Err("Windows didn’t move it to the Recycle Bin.".into()),
        Err(e) => Err(e.message()),
    }
}

fn show(dialog: &IFileDialog, title: &str, filter: (&str, &str), owner: isize) -> Result<()> {
    let (name, pattern, title) = (wide(filter.0), wide(filter.1), wide(title));
    let types = [COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(pattern.as_ptr()) }];
    unsafe {
        dialog.SetTitle(PCWSTR(title.as_ptr()))?;
        dialog.SetFileTypes(&types)?;
        dialog.Show(Some(HWND(owner as _)))
    }
}

fn path_of(item: &IShellItem) -> Result<PathBuf> {
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = PathBuf::from(std::ffi::OsString::from_wide_ptr(name));
        CoTaskMemFree(Some(name.0 as *const _));
        Ok(path)
    }
}

trait FromWidePointer {
    unsafe fn from_wide_ptr(text: windows::core::PWSTR) -> Self;
}

impl FromWidePointer for std::ffi::OsString {
    unsafe fn from_wide_ptr(text: windows::core::PWSTR) -> Self {
        std::os::windows::ffi::OsStringExt::from_wide(unsafe { text.as_wide() })
    }
}

/// Asks for files over the window in front, and hands them on from a thread of its own. Nothing when it's cancelled.
pub fn pick_files(
    title: &'static str,
    filter: (&'static str, &'static str),
    several: bool,
    picked: impl FnOnce(Vec<PathBuf>) + Send + 'static,
) {
    let owner = unsafe { GetForegroundWindow() } as isize;
    std::thread::spawn(move || {
        let files = with_shell(|| unsafe {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST;
            dialog.SetOptions(if several { options | FOS_ALLOWMULTISELECT } else { options })?;
            show(&dialog.cast()?, title, filter, owner)?;
            let items = dialog.GetResults()?;
            (0..items.GetCount()?).map(|i| path_of(&items.GetItemAt(i)?)).collect::<Result<Vec<_>>>()
        });
        if let Ok(files) = files {
            picked(files);
        }
    });
}

/// Asks where to save a file, as `pick_files` does.
pub fn save_file(
    title: &'static str,
    filter: (&'static str, &'static str),
    name: String,
    picked: impl FnOnce(PathBuf) + Send + 'static,
) {
    let owner = unsafe { GetForegroundWindow() } as isize;
    std::thread::spawn(move || {
        let file = with_shell(|| unsafe {
            let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM)?;
            let (name, extension) = (wide(&name), wide(filter.1.trim_start_matches("*.")));
            dialog.SetFileName(PCWSTR(name.as_ptr()))?;
            dialog.SetDefaultExtension(PCWSTR(extension.as_ptr()))?;
            show(&dialog.cast()?, title, filter, owner)?;
            path_of(&dialog.GetResult()?)
        });
        if let Ok(file) = file {
            picked(file);
        }
    });
}

/// Calls `changed` when a file in the folder is added, removed, renamed or written, for as long as the app runs. The
/// folder may be made, or made again, later.
pub fn watch_folder(folder: PathBuf, changed: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let path = wide_path(&folder);
        loop {
            // Names, sizes and last writes.
            let watch = unsafe { FindFirstChangeNotificationW(path.as_ptr(), 0, 0x1 | 0x8 | 0x10) };
            if watch as isize == -1 {
                std::thread::sleep(std::time::Duration::from_secs(5));
                continue;
            }
            changed(); // what happened before the watch began
            while unsafe { WaitForSingleObject(watch, u32::MAX) } == 0 {
                changed();
                if unsafe { FindNextChangeNotification(watch) } == 0 || !folder.is_dir() {
                    break;
                }
            }
            unsafe { FindCloseChangeNotification(watch) };
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    });
}
