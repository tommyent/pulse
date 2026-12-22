//! What Windows says about an agent's process: when it started, and which of some files it has open. Neither needs
//! administrator rights for the user's own processes.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// A test hands in its own.
pub struct Processes<'a> {
    /// When a process started; `None` when it's gone.
    pub started: &'a dyn Fn(u32) -> Option<SystemTime>,
    /// Which of these files a process has open.
    pub open_files: &'a dyn Fn(u32, &[PathBuf]) -> Vec<PathBuf>,
}

impl Processes<'static> {
    /// This PC's. The development builds for the Mac and Linux know of none.
    pub fn live() -> Processes<'static> {
        Processes { started: &sys::started, open_files: &|pid, files| open_files(pid, files) }
    }
}

fn open_files(pid: u32, files: &[PathBuf]) -> Vec<PathBuf> {
    files.iter().filter(|f| sys::users_of(f.as_path()).contains(&pid)).cloned().collect()
}

#[cfg(not(windows))]
mod sys {
    use super::*;

    pub fn started(_: u32) -> Option<SystemTime> {
        None
    }

    pub fn users_of(_: &Path) -> Vec<u32> {
        Vec::new()
    }
}

#[cfg(windows)]
mod sys {
    use super::*;
    use crate::time::{MIN_UNIX_SECS, try_from_unix};
    use std::ffi::c_void;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;

    type Handle = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[repr(C)]
    struct IoStatusBlock {
        status: usize,
        information: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn CloseHandle(handle: Handle) -> i32;
        fn GetExitCodeProcess(process: Handle, code: *mut u32) -> i32;
        fn GetProcessTimes(
            process: Handle,
            created: *mut FileTime,
            exited: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryInformationFile(
            file: Handle,
            status: *mut IoStatusBlock,
            information: *mut c_void,
            length: u32,
            class: u32,
        ) -> i32;
    }

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    /// FILE_INFORMATION_CLASS's FileProcessIdsUsingFileInformation.
    const PROCESS_IDS_USING_FILE: u32 = 47;

    pub fn started(pid: u32) -> Option<SystemTime> {
        // SAFETY: plain values; a null handle is checked, and a good one is closed below.
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if process.is_null() {
            return None;
        }
        let (mut created, mut other, mut code) = (FileTime::default(), [FileTime::default(); 3], 0);
        // SAFETY: `process` is open and every pointer is to a live local of the right layout.
        let known = unsafe {
            let [exited, kernel, user] = &mut other;
            let times = GetProcessTimes(process, &mut created, exited, kernel, user);
            let running = GetExitCodeProcess(process, &mut code);
            CloseHandle(process);
            times != 0 && running != 0 && code == STILL_ACTIVE
        };
        // in 100 ns steps since 1601
        let ticks = (u64::from(created.high) << 32) | u64::from(created.low);
        try_from_unix(ticks as f64 / 1e7 + MIN_UNIX_SECS).filter(|_| known)
    }

    /// The processes that have a file open. Asking takes only the right to see the file's attributes, so it works while
    /// another program is writing to it and never gets in that program's way.
    pub fn users_of(path: &Path) -> Vec<u32> {
        let Ok(file) = std::fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES).open(path) else {
            return Vec::new();
        };
        // a count, then the process ids, each as wide as a pointer
        let mut answer = [0usize; 65];
        let mut status = IoStatusBlock { status: 0, information: 0 };
        // SAFETY: the handle outlives the call, and the buffer is aligned and its size in bytes is passed.
        let result = unsafe {
            NtQueryInformationFile(
                file.as_raw_handle(),
                &mut status,
                answer.as_mut_ptr().cast(),
                size_of_val(&answer) as u32,
                PROCESS_IDS_USING_FILE,
            )
        };
        if result != 0 {
            return Vec::new();
        }
        let count = (answer[0] as u32 as usize).min(answer.len() - 1);
        answer[1..=count].iter().map(|pid| *pid as u32).collect()
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::storage::tests::TempDir;

    #[test]
    fn this_process_and_the_file_it_holds_open() {
        let dir = TempDir::new("open-files");
        let (held, other) = (dir.0.join("held.txt"), dir.0.join("other.txt"));
        std::fs::write(&other, "x").unwrap();
        let _file = std::fs::File::create(&held).unwrap();
        let (me, live) = (std::process::id(), Processes::live());
        let started = (live.started)(me).unwrap();
        assert!(started <= SystemTime::now() && started.elapsed().unwrap().as_secs() < 600);
        assert_eq!((live.open_files)(me, &[other, held.clone()]), [held]);
        assert_eq!((live.started)(u32::MAX), None);
    }
}
