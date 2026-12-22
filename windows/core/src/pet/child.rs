//! A program that runs beside Pulse on two pipes: Codex's app-server, and its voice helper. It never outlives Pulse.

use std::io::{self, Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

pub enum Out {
    Started(Child),
    Failed(io::Error),
    Bytes(Vec<u8>),
    /// It ended, or stopped reading or writing. Said once or twice.
    Closed,
}

/// A running program. Dropping it closes its input and ends it.
pub struct Child {
    input: Option<Sender<Vec<u8>>>,
    process: Option<Process>,
    grace: Duration,
}

struct Process {
    child: std::process::Child,
    #[cfg(windows)]
    _job: job::Job,
}

/// Starts `command` on a thread of its own, since a virus scan can hold up a start, and reports from there. Dropped, the
/// program has `grace` to leave by itself once its input closes.
pub fn launch(mut command: Command, grace: Duration, say: impl Fn(Out) + Clone + Send + 'static) {
    thread::spawn(move || {
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut process = match start(&mut command) {
            Ok(process) => process,
            Err(why) => return say(Out::Failed(why)),
        };
        let (mut stdin, mut stdout) = match (process.child.stdin.take(), process.child.stdout.take()) {
            (Some(stdin), Some(stdout)) => (stdin, stdout),
            _ => return say(Out::Failed(io::ErrorKind::BrokenPipe.into())),
        };
        let (input, frames) = channel::<Vec<u8>>();
        let failed = say.clone();
        // One writer, so a frame larger than the pipe never interleaves with another, and a program that stops reading
        // never holds up the window.
        thread::spawn(move || {
            for frame in frames {
                if stdin.write_all(&frame).and_then(|()| stdin.flush()).is_err() {
                    return failed(Out::Closed);
                }
            }
        });
        say(Out::Started(Child { input: Some(input), process: Some(process), grace }));
        let mut chunk = vec![0; 64 * 1024];
        loop {
            match stdout.read(&mut chunk) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Ok(0) | Err(_) => return say(Out::Closed),
                Ok(n) => say(Out::Bytes(chunk[..n].to_vec())),
            }
        }
    });
}

impl Child {
    /// Queues whole frames, in order.
    pub fn write(&self, frame: Vec<u8>) {
        if let Some(input) = &self.input {
            let _ = input.send(frame); // a writer that has gone has said Closed
        }
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        self.input = None;
        let Some(mut process) = self.process.take() else { return };
        let until = Instant::now() + self.grace;
        if self.grace.is_zero() {
            let _ = process.child.kill();
        }
        thread::spawn(move || {
            while Instant::now() < until && matches!(process.child.try_wait(), Ok(None)) {
                thread::sleep(Duration::from_millis(50));
            }
            let _ = process.child.kill();
            let _ = process.child.wait();
        });
    }
}

#[cfg(not(windows))]
fn start(command: &mut Command) -> io::Result<Process> {
    Ok(Process { child: command.spawn()? })
}

/// Windows ends the program with the last handle to its job, which is Pulse's: also when Pulse crashes.
#[cfg(windows)]
fn start(command: &mut Command) -> io::Result<Process> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let job = job::Job::new()?;
    let mut child = command.creation_flags(CREATE_NO_WINDOW).spawn()?;
    if let Err(why) = job.hold(&child) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(why);
    }
    Ok(Process { child, _job: job })
}

#[cfg(windows)]
mod job {
    //! Hand-declared kernel32 calls, as in `providers/antigravity.rs`.
    use std::ffi::c_void;
    use std::io;
    use std::os::windows::io::AsRawHandle;

    #[repr(C)]
    #[derive(Default)]
    struct Limits {
        process_time: i64,
        job_time: i64,
        flags: u32,
        minimum_working_set: usize,
        maximum_working_set: usize,
        active_processes: u32,
        affinity: usize,
        priority: u32,
        scheduling: u32,
        io_counters: [u64; 6],
        process_memory: usize,
        job_memory: usize,
        peak_process_memory: usize,
        peak_job_memory: usize,
    }

    const EXTENDED_LIMITS: i32 = 9;
    const KILL_ON_JOB_CLOSE: u32 = 0x2000;
    /// What Codex starts isn't in the job: a browser or an editor it opened for the person stays open when it stops, as
    /// on the Mac. Its own helpers leave when their input closes.
    const SILENT_BREAKAWAY_OK: u32 = 0x1000;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> *mut c_void;
        fn SetInformationJobObject(job: *mut c_void, class: i32, limits: *const Limits, size: u32) -> i32;
        fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    pub struct Job(*mut c_void);

    // SAFETY: a job handle may be used from any thread.
    unsafe impl Send for Job {}

    impl Job {
        pub fn new() -> io::Result<Job> {
            // SAFETY: null attributes and name are documented defaults.
            let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = Job(handle);
            let limits = Limits { flags: KILL_ON_JOB_CLOSE | SILENT_BREAKAWAY_OK, ..Limits::default() };
            // SAFETY: the handle is open, and `limits` has the layout and size of the class named.
            let set = unsafe { SetInformationJobObject(handle, EXTENDED_LIMITS, &limits, size_of::<Limits>() as u32) };
            if set == 0 { Err(io::Error::last_os_error()) } else { Ok(job) }
        }

        pub fn hold(&self, child: &std::process::Child) -> io::Result<()> {
            // SAFETY: both handles are open for the duration of the call.
            let held = unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle()) };
            if held == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: closed once, here.
            unsafe { CloseHandle(self.0) };
        }
    }

    /// The size Windows expects, on both 64-bit targets.
    const _: () = assert!(size_of::<Limits>() == 144);
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::sync::mpsc::Receiver;

    const LONG: Duration = Duration::from_secs(10);

    fn sh(script: &str, grace: Duration) -> (Receiver<Out>, Child) {
        let (tx, rx) = channel();
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        launch(command, grace, move |out| {
            let _ = tx.send(out);
        });
        let Ok(Out::Started(child)) = rx.recv_timeout(LONG) else { panic!("it starts") };
        (rx, child)
    }

    fn until_closed(rx: &Receiver<Out>) -> Vec<u8> {
        let mut all = Vec::new();
        loop {
            match rx.recv_timeout(LONG).expect("it says when it ends") {
                Out::Bytes(b) => all.extend(b),
                Out::Closed => return all,
                _ => panic!("started once"),
            }
        }
    }

    #[test]
    fn large_frames_arrive_whole_and_in_order() {
        let (rx, child) = sh("exec cat", LONG);
        let mut sent = Vec::new();
        for n in 0..12u8 {
            let mut frame = vec![b'A' + n; 200_000];
            frame.push(b'\n');
            sent.extend(&frame);
            child.write(frame);
        }
        drop(child); // what was queued is still written
        assert!(until_closed(&rx) == sent);
    }

    #[test]
    fn a_program_that_stops_reading_or_ends_is_said_to_be_closed() {
        let (rx, child) = sh("exec 0<&-; sleep 20", Duration::ZERO);
        thread::sleep(Duration::from_millis(200));
        let written = Instant::now();
        child.write(vec![b'x'; 100_000]);
        until_closed(&rx);
        assert!(written.elapsed() < Duration::from_secs(5), "the write fails, before the program ends");

        let (rx, _child) = sh("echo last words", LONG);
        assert_eq!(until_closed(&rx), b"last words\n");
    }

    #[test]
    fn a_dropped_program_ends() {
        let (rx, child) = sh("exec sleep 60", Duration::ZERO);
        drop(child);
        until_closed(&rx);
        // One that ignores its input closing gets its grace, then ends too.
        let (rx, child) = sh("exec sleep 60", Duration::from_millis(100));
        drop(child);
        until_closed(&rx);
    }

    #[test]
    fn a_program_that_cannot_start_says_so() {
        let (tx, rx) = channel();
        launch(Command::new("/nowhere/codex"), LONG, move |out| {
            let _ = tx.send(out);
        });
        assert!(matches!(rx.recv_timeout(LONG), Ok(Out::Failed(_))));
    }
}
