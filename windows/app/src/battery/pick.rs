//! Windows' own dialog for choosing sound files, and whether it can play one. Both block, so not on the window thread.

use pulse_core::battery::sounds::EXTENSIONS;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::HWND;
use windows::Win32::Media::MediaFoundation::{
    MF_SOURCE_READER_FIRST_AUDIO_STREAM, MF_VERSION, MFCreateSourceReaderFromURL, MFSTARTUP_LITE, MFShutdown, MFStartup,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows::core::{HSTRING, Result, w};

/// The window just clicked in, for the dialog to stay above. As a number, since a window handle can't change threads.
pub fn owner() -> isize {
    // SAFETY: takes nothing and can't fail.
    unsafe { GetForegroundWindow() }.0 as isize
}

/// `None` when it was cancelled.
pub fn sounds(owner: isize) -> Option<Vec<PathBuf>> {
    // SAFETY: this thread is the caller's own, and what was started here is ended here.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        let files = ask(HWND(owner as *mut _)).ok();
        CoUninitialize();
        files
    }
}

/// # Safety
/// COM must be initialized on this thread.
unsafe fn ask(owner: HWND) -> Result<Vec<PathBuf>> {
    let pattern = HSTRING::from(EXTENSIONS.map(|e| format!("*.{e}")).join(";"));
    // SAFETY: the caller's; the filter outlives the dialog, and each name is freed once after it was copied.
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM)?;
        let filter = COMDLG_FILTERSPEC { pszName: w!("Sounds"), pszSpec: windows::core::PCWSTR(pattern.as_ptr()) };
        dialog.SetFileTypes(&[filter])?;
        dialog.Show(Some(owner))?;
        let chosen = dialog.GetResults()?;
        let mut files = Vec::new();
        for i in 0..chosen.GetCount()? {
            let name = chosen.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            files.push(PathBuf::from(OsString::from_wide(name.as_wide())));
            CoTaskMemFree(Some(name.0 as _));
        }
        Ok(files)
    }
}

/// Whether Windows finds sound in the file.
pub fn playable(file: &Path) -> bool {
    // SAFETY: Media Foundation is started and ended around its use, and the reader is gone before it ends.
    unsafe {
        if MFStartup(MF_VERSION, MFSTARTUP_LITE).is_err() {
            return false;
        }
        let found = MFCreateSourceReaderFromURL(&HSTRING::from(file.as_os_str()), None)
            .and_then(|reader| reader.GetNativeMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32, 0))
            .is_ok();
        let _ = MFShutdown();
        found
    }
}
