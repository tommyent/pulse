//! What the PC and Pulse are doing right now, for the parts that hold back: breaks, agents and the Codex pet.
//!
//! One `Signals` is made at launch and cloned to whoever needs it. The Windows side (`platform/win/signals.rs`) reports
//! into it; readers take a `now()` when they decide something, and `subscribe` to hear when to decide again.
//!
//! ```
//! use pulse_core::signals::{Change, Signals};
//! let signals = Signals::new();
//! signals.subscribe(|change, _at| {
//!     if change == Change::Unlocked { /* wake the UI, look again */ }
//! });
//! signals.set_voice_call(true); // the pet, as a call starts and ends
//! let now = signals.now();
//! assert!(now.voice_call && !now.away() && !now.call_active());
//! ```

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

/// An app has to use the microphone this long without a pause before it counts as a call.
pub const CALL_AFTER: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Locked,
    Unlocked,
    Asleep,
    Awake,
    /// An app started or stopped using the microphone. Nothing is sent as the 10 seconds pass: look again then.
    Microphone,
    VoiceCall,
    Break,
}

/// An app using the microphone, and for how long without a pause.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub pid: u32,
    /// The program's file name, such as `Teams.exe`.
    pub app: String,
    pub lasted: Duration,
}

/// Everything at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now {
    pub locked: bool,
    pub asleep: bool,
    /// Since the last keyboard or pointer input anywhere in this Windows session.
    pub idle: Duration,
    /// Other apps using the microphone. Pulse, Codex's voice program and Windows' own services never appear.
    pub recording: Vec<Recording>,
    /// A Pulse voice call is on.
    pub voice_call: bool,
    pub break_on_screen: bool,
    /// When the last break left the screen. `None`: none has since Pulse started.
    pub break_ended: Option<SystemTime>,
}

impl Now {
    /// Nobody is looking.
    pub fn away(&self) -> bool {
        self.locked || self.asleep
    }

    /// Another app has used the microphone for 10 seconds straight.
    pub fn call_active(&self) -> bool {
        self.recording.iter().any(|r| r.lasted >= CALL_AFTER)
    }

    /// Another app is using the microphone, however briefly.
    pub fn app_recording(&self) -> bool {
        !self.recording.is_empty()
    }
}

type Listener = Arc<dyn Fn(Change, SystemTime) + Send + Sync>;

#[derive(Default)]
struct State {
    now: Now,
    microphone: MicrophoneTracker,
    idle: Option<fn() -> Duration>,
    listeners: Vec<Listener>,
}

#[derive(Clone, Default)]
pub struct Signals(Arc<Mutex<State>>);

impl Signals {
    pub fn new() -> Signals {
        Signals::default()
    }

    pub fn now(&self) -> Now {
        let state = self.state();
        let mut now = state.now.clone();
        now.idle = state.idle.map_or(now.idle, |idle| idle());
        now.recording = state.microphone.recording(Instant::now());
        now
    }

    /// `listener` runs on whichever thread saw the change, after it can be read from `now()`: wake the UI and return.
    pub fn subscribe(&self, listener: impl Fn(Change, SystemTime) + Send + Sync + 'static) {
        self.state().listeners.push(Arc::new(listener));
    }

    /// For the Codex pet: true from the moment a call starts connecting until it is over.
    pub fn set_voice_call(&self, on: bool) {
        self.set(Change::VoiceCall, |s| std::mem::replace(&mut s.now.voice_call, on) != on);
    }

    /// For breaks: true while a break covers the screen.
    pub fn set_break_on_screen(&self, on: bool) {
        self.set(Change::Break, |s| {
            let changed = std::mem::replace(&mut s.now.break_on_screen, on) != on;
            if changed && !on {
                s.now.break_ended = Some(SystemTime::now());
            }
            changed
        });
    }

    /// For the platform.
    pub fn set_locked(&self, on: bool) {
        let change = if on { Change::Locked } else { Change::Unlocked };
        self.set(change, |s| std::mem::replace(&mut s.now.locked, on) != on);
    }

    /// For the platform.
    pub fn set_asleep(&self, on: bool) {
        let change = if on { Change::Asleep } else { Change::Awake };
        self.set(change, |s| std::mem::replace(&mut s.now.asleep, on) != on);
    }

    /// For the platform: where the idle time is read, each time someone asks.
    pub fn read_idle_with(&self, idle: fn() -> Duration) {
        self.state().idle = Some(idle);
    }

    /// For tests and stand-ins.
    pub fn set_idle(&self, idle: Duration) {
        self.state().now.idle = idle;
    }

    /// For the platform: what the microphone's audio sessions show now. See `MicrophoneTracker`.
    pub fn microphone(&self, update: impl FnOnce(&mut MicrophoneTracker)) {
        self.set(Change::Microphone, |s| {
            let before = s.microphone.pids();
            update(&mut s.microphone);
            s.microphone.pids() != before
        });
    }

    fn set(&self, change: Change, apply: impl FnOnce(&mut State) -> bool) {
        let mut state = self.state();
        if !apply(&mut state) {
            return;
        }
        let listeners = state.listeners.clone();
        drop(state); // a listener may read `now()`
        let at = SystemTime::now();
        for listener in listeners {
            listener(change, at);
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One audio session on a microphone, while it records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    /// Windows' instance identifier: one per session, never used again.
    pub id: String,
    pub pid: u32,
    pub path: String,
}

/// How long each audio session has recorded without a pause.
#[derive(Debug, Default)]
pub struct MicrophoneTracker {
    started: Vec<(Session, Instant)>,
    sampled: Option<Instant>,
}

impl MicrophoneTracker {
    /// Every session recording now. `heard`: Windows reports each stop to Pulse, so one that is still recording has
    /// been all along. Otherwise two samples a whole threshold apart could be two unrelated bursts.
    pub fn sample(&mut self, recording: Vec<Session>, heard: bool, now: Instant) {
        let continuous = heard || self.sampled.is_some_and(|at| now.duration_since(at) < CALL_AFTER);
        let before = std::mem::take(&mut self.started);
        self.started = recording
            .into_iter()
            .map(|session| {
                let since = before.iter().find(|(s, _)| continuous && s.id == session.id).map_or(now, |(_, at)| *at);
                (session, since)
            })
            .collect();
        self.sampled = Some(now);
    }

    /// Windows says this session stopped, which a sample taken later could miss if it has started again.
    pub fn stopped(&mut self, id: &str) {
        self.started.retain(|(s, _)| s.id != id);
    }

    /// One entry for each app, with its longest session.
    pub fn recording(&self, now: Instant) -> Vec<Recording> {
        let mut apps: Vec<Recording> = Vec::new();
        for (session, since) in &self.started {
            let lasted = now.duration_since(*since);
            match apps.iter_mut().find(|r| r.pid == session.pid) {
                Some(app) => app.lasted = app.lasted.max(lasted),
                None => apps.push(Recording { pid: session.pid, app: file_name(&session.path).to_owned(), lasted }),
            }
        }
        apps
    }

    fn pids(&self) -> Vec<u32> {
        let mut pids: Vec<u32> = self.started.iter().map(|(s, _)| s.pid).collect();
        pids.sort_unstable();
        pids.dedup();
        pids
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// Whether a program using the microphone can be a call: not Codex's voice program, which `voice_call` covers, and
/// nothing of Windows' own, such as its speech services, as the Mac leaves out macOS's. A program whose path can't be
/// read doesn't count.
pub fn can_be_call(path: &str, windows_dir: &str) -> bool {
    let (path, dir) = (path.to_ascii_lowercase(), windows_dir.trim_end_matches('\\').to_ascii_lowercase());
    let of_windows = !dir.is_empty() && path.strip_prefix(&dir).is_some_and(|rest| rest.starts_with('\\'));
    !path.is_empty() && !of_windows && file_name(&path) != "codex-voice-host.exe"
}

/// The time between two of Windows' 32-bit millisecond ticks, which start over every 49.7 days. The last input can be
/// a little ahead of the clock, which is no idle time, not 49 days of it.
pub fn idle_from_ticks(now: u32, last_input: u32) -> Duration {
    let elapsed = now.wrapping_sub(last_input);
    if elapsed > u32::MAX / 2 { Duration::ZERO } else { Duration::from_millis(elapsed.into()) }
}

/// A Windows time: 100-nanosecond steps since 1601. Zero, "not known", is none.
pub fn filetime(ticks: i64) -> Option<SystemTime> {
    (ticks > 0).then(|| crate::time::try_from_unix(ticks as f64 / 1e7 + crate::time::MIN_UNIX_SECS)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str, pid: u32) -> Session {
        Session { id: id.into(), pid, path: format!(r"C:\Program Files\Call\app{pid}.exe") }
    }

    #[test]
    fn a_call_is_ten_seconds_of_microphone_without_a_pause() {
        let t = Instant::now();
        let at = |s: f64| t + Duration::from_secs_f64(s);
        let lasted = |m: &MicrophoneTracker, s: f64| {
            m.recording(at(s)).iter().map(|r| r.lasted.as_secs_f64()).collect::<Vec<_>>()
        };
        let mut m = MicrophoneTracker::default();
        m.sample(vec![session("a", 1)], true, at(0.0));
        assert_eq!(lasted(&m, 9.0), [9.0]);
        // another app's session leaves the first one's start alone, however late the next sample comes
        m.sample(vec![session("a", 1), session("b", 2)], true, at(30.0));
        assert_eq!(lasted(&m, 31.0), [31.0, 1.0]);
        // stopped and started again between two samples: from the start
        m.stopped("a");
        m.sample(vec![session("a", 1), session("b", 2)], true, at(32.0));
        assert_eq!(lasted(&m, 33.0), [1.0, 3.0]);
        // two sessions of one app are one entry, the longer one
        m.sample(vec![session("b", 2), session("c", 2)], true, at(40.0));
        assert_eq!(
            m.recording(at(41.0)),
            [Recording { pid: 2, app: "app2.exe".into(), lasted: Duration::from_secs(11) }]
        );
        m.sample(vec![], true, at(42.0));
        assert!(m.recording(at(43.0)).is_empty());
    }

    #[test]
    fn unheard_samples_count_only_when_close_together() {
        let t = Instant::now();
        let mut m = MicrophoneTracker::default();
        for s in [0, 5, 10] {
            m.sample(vec![session("a", 1)], false, t + Duration::from_secs(s));
        }
        assert_eq!(m.recording(t + Duration::from_secs(10))[0].lasted, CALL_AFTER);
        m.sample(vec![session("a", 1)], false, t + Duration::from_secs(20));
        assert_eq!(m.recording(t + Duration::from_secs(20))[0].lasted, Duration::ZERO);
    }

    #[test]
    fn now_tells_a_call_from_a_moment_of_recording() {
        let with = |secs| Now {
            recording: vec![Recording { pid: 1, app: "a.exe".into(), lasted: Duration::from_secs_f64(secs) }],
            ..Now::default()
        };
        assert!(with(9.9).app_recording() && !with(9.9).call_active());
        assert!(with(10.0).call_active());
        assert!(!Now::default().app_recording());
    }

    #[test]
    fn windows_own_programs_and_the_voice_host_are_no_call() {
        assert!(can_be_call(r"C:\Program Files\WindowsApps\MSTeams_1\ms-teams.exe", r"C:\WINDOWS"));
        assert!(can_be_call(r"C:\WindowsTools\call.exe", r"C:\Windows"));
        assert!(!can_be_call(r"c:\windows\System32\Speech_OneCore\common\SpeechRuntime.exe", r"C:\Windows\"));
        assert!(!can_be_call(r"C:\Users\a\codex\voice\bin\Codex-Voice-Host.exe", r"C:\Windows"));
        assert!(!can_be_call("", r"C:\Windows"));
    }

    #[test]
    fn idle_ticks_survive_the_wrap_and_an_input_from_the_future() {
        assert_eq!(idle_from_ticks(5_000, 2_000), Duration::from_secs(3));
        assert_eq!(idle_from_ticks(1_000, u32::MAX - 999), Duration::from_secs(2));
        assert_eq!(idle_from_ticks(2_000, 2_016), Duration::ZERO);
    }

    #[test]
    fn windows_times() {
        let unix = |t| crate::time::unix_secs(filetime(t).unwrap());
        assert_eq!(unix(116_444_736_000_000_000), 0.0); // 1970-01-01, as Microsoft gives it
        assert_eq!(unix(116_444_736_000_000_000 + 15_000_000), 1.5);
        assert_eq!(filetime(0), None);
        assert_eq!(filetime(i64::MAX), None);
    }

    #[test]
    fn listeners_hear_each_change_once_and_can_read_it() {
        let signals = Signals::new();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let (log, reader) = (heard.clone(), signals.clone());
        signals.subscribe(move |change, _| log.lock().unwrap().push((change, reader.now().away())));
        signals.set_locked(true);
        signals.set_locked(true);
        signals.set_asleep(true);
        signals.set_locked(false);
        signals.set_asleep(false);
        signals.set_voice_call(false);
        signals.microphone(|m| m.sample(vec![session("a", 1)], true, Instant::now()));
        signals.microphone(|m| m.sample(vec![session("a", 1)], true, Instant::now()));
        assert!(signals.now().app_recording());
        assert_eq!(
            *heard.lock().unwrap(),
            [
                (Change::Locked, true),
                (Change::Asleep, true),
                (Change::Unlocked, true),
                (Change::Awake, false),
                (Change::Microphone, false)
            ]
        );
    }

    #[test]
    fn the_end_of_a_break_is_remembered() {
        let signals = Signals::new();
        signals.set_break_on_screen(false);
        assert_eq!(signals.now().break_ended, None);
        signals.set_break_on_screen(true);
        assert!(signals.now().break_on_screen && signals.now().break_ended.is_none());
        signals.set_break_on_screen(false);
        assert!(!signals.now().break_on_screen && signals.now().break_ended.is_some());
    }
}
