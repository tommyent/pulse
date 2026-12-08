//! Starting Pulse again after it stopped on its own. Windows can take the graphics device away (a virtual machine
//! waking, for one), the renderer then panics, and eframe has no way back within the process. So the process that is
//! going down starts a new one, which waits a little and comes up as any start does.

use std::ffi::OsString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

/// Seconds relaunch 1, 2 and 3 wait before they start. Graphics can stay away for some seconds (ten, when a virtual
/// machine woke), so the first can come too early and the later ones are there for that. After the third, Pulse
/// stays closed.
const WAITS: [u64; 3] = [3, 10, 30];
/// A copy that ran this long counts its next crash as the first again.
const SETTLED: Duration = Duration::from_secs(60);
const FLAG: &str = "--relaunch=";

/// How the app stopped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// The user quit, or another Pulse was already running.
    Quit,
    /// It could not start.
    Failed,
    Panicked,
}

static QUIT: AtomicBool = AtomicBool::new(false);

/// The user quit. From here on nothing starts Pulse again, whatever the last frame or the cleanup after it does.
pub fn quit() {
    QUIT.store(true, Ordering::Relaxed);
}

pub fn has_quit() -> bool {
    QUIT.load(Ordering::Relaxed)
}

/// How the app stopped, from what running it gave back: an error when it could not start, a caught panic when it
/// crashed. After the user quit it is a quit, whichever of those came back.
pub fn end<E>(result: &std::thread::Result<Result<(), E>>, quit: bool) -> End {
    match result {
        _ if quit => End::Quit,
        Ok(Ok(())) => End::Quit,
        Ok(Err(_)) => End::Failed,
        Err(_) => End::Panicked,
    }
}

/// Which relaunch this process is, from its arguments: 0 when the user started it.
pub fn attempt(args: impl IntoIterator<Item = OsString>) -> u32 {
    let number = args.into_iter().find_map(|arg| arg.to_str()?.strip_prefix(FLAG)?.parse::<u32>().ok());
    number.map_or(0, |n| n.min(WAITS.len() as u32))
}

/// How long relaunch `attempt` waits before it starts.
pub fn wait(attempt: u32) -> Duration {
    let seconds = attempt.checked_sub(1).and_then(|i| WAITS.get(i as usize)).copied().unwrap_or(0);
    Duration::from_secs(seconds)
}

/// The relaunch to start now that the app has stopped after `alive`, or `None` to stay closed. A quit never starts
/// one. An app that could not start gets one only when it was a relaunch itself: the device may still be away. It
/// spends its try however long the failing took, or a start that fails slowly would be tried for ever.
pub fn after(end: End, attempt: u32, alive: Duration) -> Option<u32> {
    let attempt = match end {
        End::Quit => return None,
        End::Failed if attempt == 0 => return None,
        End::Panicked if alive >= SETTLED => 0,
        End::Failed | End::Panicked => attempt,
    };
    (attempt < WAITS.len() as u32).then_some(attempt + 1)
}

/// Starts this program again as relaunch `attempt`. It inherits the environment, so a test copy stays a test copy.
/// On Windows only: elsewhere the app is a development copy, and a panic there should stay one failure.
pub fn start(attempt: u32) {
    if !cfg!(windows) {
        return;
    }
    let started =
        std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg(format!("{FLAG}{attempt}")).spawn());
    if let Err(error) = started {
        eprintln!("Pulse could not start itself again: {error}");
    }
}

static PANIC: Mutex<Option<String>> = Mutex::new(None);

/// Keeps the main thread's panic message and where it happened. A `catch_unwind` gets the message alone and only a
/// hook sees the place. The hook that was there runs afterwards, so the usual line still goes to stderr.
pub fn keep_panic_message() {
    let main = std::thread::current().id();
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().id() == main {
            let message = info.payload_as_str().unwrap_or("no message");
            let text = info.location().map_or_else(|| message.to_owned(), |place| format!("{place}: {message}"));
            *PANIC.lock().unwrap_or_else(PoisonError::into_inner) = Some(text);
        }
        usual(info);
    }));
}

/// Writes `last-crash.txt` to Pulse's data folder, over the one before. Nobody sees a panic of a program without a
/// console, and Windows logs nothing for it. A failure to write it is not worth stopping the relaunch for.
pub fn leave_note(attempt: u32) {
    let panic = PANIC.lock().unwrap_or_else(PoisonError::into_inner).take().unwrap_or_default();
    if let Some(dir) = pulse_core::storage::data_dir() {
        let text = note(SystemTime::now(), attempt, &panic);
        let _ = pulse_core::storage::write_atomic(&dir.join("last-crash.txt"), text.as_bytes());
    }
}

fn note(time: SystemTime, attempt: u32, panic: &str) -> String {
    let (time, version) = (pulse_core::time::iso8601(time), env!("CARGO_PKG_VERSION"));
    format!("time: {time}\nversion: {version}\nattempt: {attempt}\npanic: {panic}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORT: Duration = Duration::from_secs(2);
    const LONG: Duration = Duration::from_secs(3600);

    #[test]
    fn a_crash_gets_three_relaunches_then_pulse_stays_closed() {
        assert_eq!(after(End::Panicked, 0, SHORT), Some(1));
        assert_eq!(after(End::Panicked, 1, SHORT), Some(2));
        assert_eq!(after(End::Panicked, 2, SHORT), Some(3));
        assert_eq!(after(End::Panicked, 3, SHORT), None);
    }

    #[test]
    fn a_copy_that_ran_a_minute_counts_its_crash_as_the_first() {
        assert_eq!(after(End::Panicked, 3, Duration::from_secs(59)), None);
        assert_eq!(after(End::Panicked, 3, Duration::from_secs(60)), Some(1));
        assert_eq!(after(End::Panicked, 2, LONG), Some(1));
    }

    #[test]
    fn a_quit_never_relaunches_and_a_failed_start_only_when_it_was_a_relaunch() {
        for attempt in 0..=3 {
            assert_eq!(after(End::Quit, attempt, SHORT), None);
            assert_eq!(after(End::Quit, attempt, LONG), None);
        }
        assert_eq!(after(End::Failed, 0, SHORT), None);
        assert_eq!(after(End::Failed, 0, LONG), None);
        assert_eq!(after(End::Failed, 1, SHORT), Some(2));
        assert_eq!(after(End::Failed, 3, SHORT), None);
    }

    #[test]
    fn after_the_user_quit_nothing_starts_pulse_again() {
        type Ran = std::thread::Result<Result<(), ()>>;
        let (clean, failed, panicked): (Ran, Ran, Ran) = (Ok(Ok(())), Ok(Err(())), Err(Box::new("the last frame")));
        for attempt in 0..=3 {
            assert_eq!(after(end(&panicked, true), attempt, SHORT), None);
            assert_eq!(after(end(&panicked, true), attempt, LONG), None);
            assert_eq!(after(end(&failed, true), attempt, SHORT), None);
        }
        assert_eq!([end(&clean, true), end(&failed, true), end(&panicked, true)], [End::Quit; 3]);
        let without = [end(&clean, false), end(&failed, false), end(&panicked, false)];
        assert_eq!(without, [End::Quit, End::Failed, End::Panicked]);
    }

    #[test]
    fn a_start_that_fails_spends_its_try_however_long_it_took() {
        assert_eq!([after(End::Failed, 3, LONG), after(End::Failed, 1, LONG)], [None, Some(2)]);
        assert_eq!(after(End::Failed, 2, Duration::from_secs(60)), Some(3));
    }

    #[test]
    fn relaunches_wait_three_ten_and_thirty_seconds() {
        let seconds = |attempt| wait(attempt).as_secs();
        assert_eq!([seconds(0), seconds(1), seconds(2), seconds(3), seconds(4)], [0, 3, 10, 30, 0]);
    }

    #[test]
    fn the_attempt_comes_from_the_argument_and_never_exceeds_three() {
        let of = |args: &[&str]| attempt(args.iter().map(OsString::from));
        assert_eq!(of(&[]), 0);
        assert_eq!(of(&["--relaunch=2"]), 2);
        assert_eq!(of(&["--other", "--relaunch=1"]), 1);
        assert_eq!(of(&["--relaunch=99"]), 3);
        assert_eq!(of(&["--relaunch="]), 0);
        assert_eq!(of(&["--relaunch=-1"]), 0);
        assert_eq!(of(&["--relaunch=two"]), 0);
        assert_eq!(of(&["relaunch=2"]), 0);
    }

    #[test]
    fn the_hook_keeps_the_message_and_the_place_of_a_panic_on_its_thread() {
        let earlier = std::panic::take_hook();
        keep_panic_message();
        let line = line!() + 1;
        let caught = std::panic::catch_unwind(|| panic!("graphics went {}", "away"));
        drop(std::panic::take_hook());
        std::panic::set_hook(earlier);
        assert!(caught.is_err());
        let kept = PANIC.lock().unwrap_or_else(PoisonError::into_inner).take().unwrap_or_default();
        let place = format!("{}:{line}:", file!());
        assert!(kept.starts_with(&place) && kept.ends_with(": graphics went away"), "{kept}");
    }

    #[test]
    fn the_note_holds_the_time_the_version_the_attempt_and_the_panic() {
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        assert_eq!(
            note(at, 2, "src/renderer.rs:1095:17: Failed to create staging buffer"),
            concat!(
                "time: 2027-01-15T08:00:00Z\nversion: ",
                env!("CARGO_PKG_VERSION"),
                "\nattempt: 2\npanic: src/renderer.rs:1095:17: Failed to create staging buffer\n"
            )
        );
    }
}
