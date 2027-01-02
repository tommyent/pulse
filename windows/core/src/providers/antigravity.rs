//! Antigravity: the agy CLI's own usage report (`agy -p /usage`). agy asks Google as itself, so Pulse never reads the
//! Google token. agy may open a browser sign-in on any run that can't authenticate, so Pulse runs it sparingly
//! (`AgyPause`), in a private temp folder, and ends the whole process tree when it overstays.

use super::ProviderEnv;
use crate::http::Request;
use crate::json::Json;
use crate::model::{Health, ProviderId};
use crate::snapshot::{AccountSnapshot, Source, UsageWindow};
use crate::storage::AgyHold;
use crate::time::{parse_iso8601, unix_secs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

/// A run Pulse had to end, or couldn't start safely: agy may wait there for a browser sign-in it opened itself.
pub const STALLED: &str = "Antigravity CLI stalled, maybe waiting for sign-in. Pulse checks again once agy has run";
pub const NETWORK_TIMEOUT: &str = "Antigravity CLI timed out (network); Pulse tries again in a while";
pub const NETWORK_ERROR: &str = "Antigravity CLI hit a network error; Pulse tries again in a while";
pub const NO_USAGE: &str = "Antigravity CLI returned no usage. Pulse checks again once agy has run";
pub const SIGN_IN: &str = "Antigravity looks signed out. Run agy to sign in, then check again";
pub const OFFLINE: &str = "Offline, Antigravity check skipped";
pub const TOO_OLD: &str = "Update the Antigravity CLI (Pulse is tested with agy 1.5.11)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Report,
    SignedOut,
    Network,
    Failed,
    /// Never got as far as a usage run: offline, agy missing or too old.
    NoAttempt,
}

/// What a fetch's snapshot means for `AgyPause`. Any reason not named here, `no_answer` included, holds agy back.
pub fn outcome(snap: &AccountSnapshot) -> Outcome {
    match (snap.health, snap.detail.as_deref()) {
        (Health::Ok, _) => Outcome::Report,
        (Health::NeedsAuth, _) => Outcome::SignedOut,
        (Health::MissingClient, _) | (_, Some(OFFLINE | TOO_OLD)) => Outcome::NoAttempt,
        (_, Some(NETWORK_TIMEOUT | NETWORK_ERROR)) => Outcome::Network,
        _ => Outcome::Failed,
    }
}

/// When Pulse runs agy by itself, ported from the Mac's `AgyPause`:
/// - A usable report, or a Refresh, clears everything.
/// - A sign-out is never retried by the clock, only after new activity (below): an outage while agy renews its token
///   reads as one too. Other programs start agy too, so until a report or a Refresh it gets three such runs in all.
/// - Any other attempt without a report is a failure. Until a report or a Refresh, Pulse allows itself at most three runs
///   without new activity: 15, 30 and 60 minutes after the latest failure when it was the network, and only one, half
///   an hour on, after any other failure.
/// - Fetches that never got to a usage run change nothing.
/// - A change in agy's activity marker (the owner's own agy use) allows a run at once: two successful reads that differ.
/// - A Refresh clicked during a run drops that run's result.
#[derive(Clone, Debug, Default)]
pub struct AgyPause {
    pub paused: bool,
    retry: bool,
    /// Since a report or Refresh: `failure` is set too, and gets no timed runs.
    signed_out: bool,
    /// The latest failure since a report or Refresh: when, whether it was the network, the marker then.
    failure: Option<(Instant, bool, Option<SystemTime>)>,
    spent: u32,
    timed: bool,
    last_read: Option<SystemTime>,
}

impl AgyPause {
    /// What survives a relaunch; its waits start again from the launch.
    pub fn hold(&self) -> Option<AgyHold> {
        if self.signed_out {
            return Some(AgyHold { signed_out: true, network: false, spent: self.spent });
        }
        self.failure.map(|(_, network, _)| AgyHold { signed_out: false, network, spent: self.spent })
    }

    pub fn restoring(hold: Option<AgyHold>, now: Instant, marker: Option<SystemTime>) -> AgyPause {
        let mut p = AgyPause { last_read: marker, ..Default::default() };
        if let Some(hold) = hold {
            p.signed_out = hold.signed_out;
            p.failure = Some((now, hold.network, marker));
            p.spent = hold.spent;
            p.paused = true;
        }
        p
    }

    pub fn manual_refresh(&mut self, while_refreshing: bool) {
        self.paused = false;
        self.signed_out = false;
        self.failure = None;
        self.spent = 0;
        if while_refreshing {
            self.retry = true;
        }
    }

    pub fn pass_started(&mut self, now: Instant, marker: Option<SystemTime>) {
        self.retry = false;
        self.timed = false;
        if marker.is_some() {
            self.last_read = marker;
        }
        let Some((at, network, mut base)) = self.failure else {
            self.paused = false;
            return;
        };
        if base.is_none() {
            base = self.last_read; // the first read since is the baseline
            self.failure = Some((at, network, base));
        }
        if let (Some(m), Some(b)) = (marker, base)
            && m != b
        {
            self.paused = self.signed_out && self.spent >= 3;
            return;
        }
        let wait = match (network, self.spent) {
            _ if self.signed_out => None,
            (true, s) if s < 3 => Some(Duration::from_secs(15 * 60) * (1 << s)),
            (false, 0) => Some(Duration::from_secs(30 * 60)),
            _ => None,
        };
        self.timed = wait.is_some_and(|w| now.duration_since(at) >= w);
        self.paused = !self.timed;
    }

    pub fn update(&mut self, snap: &AccountSnapshot, now: Instant, marker: Option<SystemTime>) {
        if marker.is_some() {
            self.last_read = marker;
        }
        if self.retry {
            return;
        }
        let outcome = outcome(snap);
        if (self.timed || self.signed_out) && outcome != Outcome::NoAttempt {
            self.spent += 1;
        }
        self.timed = false;
        match outcome {
            Outcome::Report => {
                self.signed_out = false;
                self.failure = None;
                self.spent = 0;
            }
            Outcome::SignedOut => {
                if !self.signed_out {
                    self.spent = 0; // what the network used before it doesn't count
                }
                self.signed_out = true;
                self.failure = Some((now, false, self.last_read));
            }
            Outcome::Network | Outcome::Failed => {
                self.failure = Some((now, outcome == Outcome::Network, self.last_read))
            }
            Outcome::NoAttempt => {}
        }
        self.paused = self.failure.is_some();
    }
}

/// agy's activity marker: the modification time of its own log folder, which each session that logs there changes.
/// Pulse's runs pass `--log-file`, so they never do. Only a change means anything.
pub fn session_marker(env: &ProviderEnv) -> Option<SystemTime> {
    std::fs::metadata(&env.agy_log_dir).and_then(|m| m.modified()).ok()
}

pub fn fetch(env: &ProviderEnv, now: SystemTime) -> AccountSnapshot {
    let mut snap =
        AccountSnapshot::new(ProviderId::Antigravity, "Google", Health::MissingClient, now, Source::CliStatus);
    let Some(agy) = env.locate("agy") else { return snap };
    snap.health = Health::ProviderError;
    // A version run that couldn't start or had to be ended fails closed, like a usage run.
    let Some(version) = run(&agy, &["--version"], Duration::from_secs(10)).filter(|v| !v.killed) else {
        snap.detail = Some(STALLED.into());
        return snap;
    };
    if !supports_usage_report(&String::from_utf8_lossy(&version.out)) {
        snap.detail = Some(TOO_OLD.into());
        return snap;
    }
    // agy takes a network error during its token refresh for a sign-out and opens a browser sign-in, so it runs only
    // when Google's token endpoint answers (any HTTP status).
    let probe =
        Request { method: "HEAD", timeout: Duration::from_secs(5), ..Request::get("https://oauth2.googleapis.com/") };
    if env.http.send(&probe).is_err() {
        snap.detail = Some(OFFLINE.into());
        return snap;
    }
    usage(&agy, snap)
}

/// The usage run. Its log goes to `agy.log` in the run's own folder, never agy's log folder, so Pulse's runs never move
/// the activity marker.
pub fn usage(agy: &Path, mut snap: AccountSnapshot) -> AccountSnapshot {
    let args = ["-p", "/usage", "--output-format", "json", "--print-timeout", "45s", "--log-file", "agy.log"];
    let Some(report) = run(agy, &args, Duration::from_secs(60)) else {
        snap.detail = Some(STALLED.into()); // couldn't be started safely: fail closed
        return snap;
    };
    if !report.killed
        && let Ok(json) = Json::parse_bytes(&report.out)
    {
        snap.windows = windows(&json);
    }
    if !snap.windows.is_empty() {
        snap.health = Health::Ok;
        return snap;
    }
    match cause(&report) {
        Cause::SignedOut => {
            snap.health = Health::NeedsAuth;
            snap.detail = Some(SIGN_IN.into());
        }
        Cause::Network => snap.detail = Some(if report.killed { NETWORK_TIMEOUT } else { NETWORK_ERROR }.into()),
        Cause::Stalled => snap.detail = Some(if report.killed { STALLED } else { NO_USAGE }.into()),
    }
    snap
}

/// Print mode before agy 1.1.11 sent unknown slash commands to the model as a prompt, so older or unrecognised versions
/// are never asked for `/usage`.
pub fn supports_usage_report(version: &str) -> bool {
    let found = version.split(|c: char| !c.is_ascii_digit() && c != '.').find_map(|word| {
        let parts: Vec<u32> = word.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
        (parts.len() >= 3).then(|| [parts[0], parts[1], parts[2]])
    });
    found.is_some_and(|v| v >= [1, 1, 11])
}

/// `command.data.groups[]` are pools ("Gemini Models", "Claude and GPT models"), each with a 5-hour and a weekly
/// bucket, plus groups named for one model ("Gemini 4 Argon") that cap only that model. Pools keep the reported order;
/// a model's group joins the pool its first word names, else the first pool.
pub fn windows(json: &Json) -> Vec<UsageWindow> {
    let command = json.get("command");
    if json.get("status").as_str() != Some("SUCCESS") || command.get("name").as_str() != Some("usage") {
        return Vec::new();
    }
    let mut pools: Vec<(String, Vec<UsageWindow>)> = Vec::new();
    let mut caps: Vec<(String, UsageWindow)> = Vec::new();
    for group in command.get("data").get("groups").items() {
        let name = group.get("name").as_str().unwrap_or("Quota").to_owned();
        let is_pool = name.to_lowercase().contains("models");
        let pool = remove_models_word(&name);
        let windows: Vec<UsageWindow> = group
            .get("buckets")
            .items()
            .iter()
            .filter_map(|b| {
                let id = b.get("id").as_str()?;
                if b.get("disabled").as_bool() == Some(true) {
                    return None;
                }
                let label = match b.get("window").as_str() {
                    Some("5h") => "5-hour",
                    Some("weekly") => "weekly",
                    _ => b.get("name").as_str().unwrap_or(id),
                };
                // 1 - 0.8 lands just under 20, which would show as 19.
                let used =
                    b.get("remaining_fraction").as_f64().map(|f| (((1.0 - f) * 100.0) * 10_000.0).round() / 10_000.0);
                // agy uses a date near the Unix epoch when a bucket has no reset time; the Mac drops anything before 2001.
                let reset =
                    b.get("reset_time").as_str().and_then(parse_iso8601).filter(|t| unix_secs(*t) >= 978_307_200.0);
                Some(UsageWindow {
                    pool: is_pool.then(|| pool.clone()),
                    ..UsageWindow::new(
                        if is_pool { id.to_owned() } else { format!("weekly_model_{id}") },
                        format!("{pool} · {label}"),
                        used,
                        reset,
                    )
                })
            })
            .collect();
        if !is_pool {
            caps.extend(windows.into_iter().map(|w| (name.clone(), w)));
        } else if !windows.is_empty() {
            let mut sorted = windows;
            sorted.sort_by_key(|w| !w.label.ends_with("5-hour")); // session first, like Codex
            pools.push((pool, sorted));
        }
    }
    if pools.is_empty() {
        return caps.into_iter().map(|(_, w)| w).collect();
    }
    for (group, mut cap) in caps {
        let word = group.split(|c: char| !c.is_alphabetic()).find(|w| !w.is_empty()).unwrap_or_default().to_lowercase();
        let home = pools.iter().position(|(name, _)| name.to_lowercase().contains(&word)).unwrap_or(0);
        cap.pool = Some(pools[home].0.clone());
        pools[home].1.push(cap);
    }
    pools.into_iter().flat_map(|(_, w)| w).collect()
}

/// "Gemini Models" → "Gemini", case-insensitively, as the Mac's `replacingOccurrences(of: " models")`. ASCII case
/// folding only, so byte offsets in the lowered copy are the original's (full Unicode lowering can change lengths).
fn remove_models_word(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let mut out = String::new();
    let mut i = 0;
    while let Some(found) = lower[i..].find(" models") {
        out.push_str(&name[i..i + found]);
        i += found + " models".len();
    }
    out.push_str(&name[i..]);
    out
}

/// Only consulted when a run gave no usage: agy also prints "not signed in" briefly while it refreshes a working login.
pub fn signed_out(text: &str) -> bool {
    let text = text.to_lowercase();
    [
        "not logged in",
        "not signed in",
        "login method",
        "unauthenticated",
        "authentication required",
        "login required",
        "please log in",
        "please sign in",
    ]
    .iter()
    .any(|w| text.contains(w))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    SignedOut,
    Network,
    Stalled,
}

/// Why a run gave no usable report; when in doubt a sign-in or a stall, never the network. Any sign of a sign-in makes it
/// a sign-out (once the two lines agy logs at the start of every session are taken out). The network needs network
/// errors, a log read whole, and agy gone.
pub fn cause(run: &Run) -> Cause {
    let mut all = run.out.clone();
    all.extend_from_slice(&run.err);
    all.extend_from_slice(&run.log);
    let text = String::from_utf8_lossy(&all)
        .to_lowercase()
        .replace("you are not logged into antigravity", "")
        .replace("skipped (not logged in)", "");
    let browser = [
        "waiting for authentication",
        "opening browser",
        "open browser",
        "authorize the application",
        "local browser",
        "accounts.google.com/o/oauth2",
        "oauth callback",
        "oauth2 flow",
    ];
    if browser.iter().any(|w| text.contains(w)) || signed_out(&text) {
        return Cause::SignedOut;
    }
    let network = [
        "i/o timeout",
        "context deadline exceeded",
        "dial tcp",
        "no such host",
        "operation timed out",
        "network is unreachable",
        "network is down",
        "connection refused",
        "connection reset",
        "tls handshake timeout",
    ];
    if run.survived || !run.log_complete || run.log.is_empty() || !network.iter().any(|w| text.contains(w)) {
        return Cause::Stalled;
    }
    Cause::Network
}

/// One agy run. `killed`: it passed its timeout and Pulse ended it. `survived`: something of it was still there after
/// the kill, so nothing it left behind can be trusted. `log_complete`: all of `log` was read.
#[derive(Clone, Debug, Default)]
pub struct Run {
    pub out: Vec<u8>,
    pub err: Vec<u8>,
    pub log: Vec<u8>,
    pub killed: bool,
    pub survived: bool,
    pub log_complete: bool,
}

/// Runs agy in a private temp folder with no stdin and an allowlisted environment, output to files (a full pipe can
/// never stall it). Past `timeout` the whole tree is ended. `None` when it couldn't be started safely.
pub fn run(agy: &Path, args: &[&str], timeout: Duration) -> Option<Run> {
    if !tree::survivors_gone() {
        return None; // nothing starts while an earlier run's leftovers may still be there
    }
    let dir = private_dir()?;
    let result = run_in(agy, args, timeout, &dir);
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn private_dir() -> Option<PathBuf> {
    let nanos = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).ok()?.as_nanos();
    let dir = std::env::temp_dir().join(format!("pulse-agy-{}-{nanos}", std::process::id()));
    #[cfg(unix)]
    let builder = {
        let mut b = std::fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
        b
    };
    // On Windows a folder under %TEMP% takes the user's own access from its parent.
    #[cfg(not(unix))]
    let builder = std::fs::DirBuilder::new();
    builder.create(&dir).ok()?; // fails if it exists: never someone else's folder
    Some(dir)
}

const ALLOWED_ENV: [&str; 19] = [
    "HOME",
    "PATH",
    "TMPDIR",
    "LANG",
    "USER",
    "LOGNAME",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "REQUESTS_CA_BUNDLE",
    "CURL_CA_BUNDLE",
    "NODE_EXTRA_CA_CERTS",
];
/// What a Windows program needs to start and find the user's folders.
const ALLOWED_ENV_WINDOWS: [&str; 15] = [
    "SystemRoot",
    "SystemDrive",
    "windir",
    "ComSpec",
    "PATHEXT",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "USERNAME",
    "APPDATA",
    "LOCALAPPDATA",
    "ProgramData",
    "ProgramFiles",
    "HOMEDRIVE",
    "HOMEPATH",
];

/// Whether agy gets the variable `name`. Windows names are case-insensitive (its PATH is spelled `Path`), so there
/// every comparison ignores case; on Unix they're exact.
pub(crate) fn env_allowed(name: &str, windows: bool) -> bool {
    let same = |a: &str| if windows { a.eq_ignore_ascii_case(name) } else { a == name };
    let prefix = name.as_bytes().get(..3);
    let lc = if windows { prefix.is_some_and(|p| p.eq_ignore_ascii_case(b"LC_")) } else { prefix == Some(b"LC_") };
    lc || ALLOWED_ENV.iter().any(|a| same(a)) || (windows && ALLOWED_ENV_WINDOWS.iter().any(|a| same(a)))
}

fn run_in(agy: &Path, args: &[&str], timeout: Duration, dir: &Path) -> Option<Run> {
    let (out_path, err_path) = (dir.join("out"), dir.join("err"));
    let mut cmd = Command::new(agy);
    cmd.args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(&out_path).ok()?)
        .stderr(std::fs::File::create(&err_path).ok()?)
        .env_clear();
    for (key, value) in std::env::vars_os() {
        if env_allowed(&key.to_string_lossy(), cfg!(windows)) {
            cmd.env(&key, &value);
        }
    }
    let mut child = tree::spawn(&mut cmd)?;
    let deadline = Instant::now() + timeout;
    let mut result = Run { log_complete: true, ..Run::default() };
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break, // exited by itself: anything it left running (an updater) may finish
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(100)),
            Ok(None) | Err(_) => {
                result.killed = true;
                result.survived = child.end_tree();
                break;
            }
        }
    }
    (result.log, result.log_complete) = read_log(&dir.join("agy.log"), 4 << 20);
    result.out = std::fs::read(&out_path).unwrap_or_default();
    result.err = std::fs::read(&err_path).unwrap_or_default();
    Some(result)
}

/// All of a log up to `limit`, else its first and last halves of that, not complete: a sign-in line near the start
/// can't be lost to the tail, and a log too big to read whole is never taken for the network.
pub fn read_log(path: &Path, limit: usize) -> (Vec<u8>, bool) {
    let Ok(data) = std::fs::read(path) else { return (Vec::new(), true) };
    if data.len() <= limit {
        return (data, true);
    }
    let mut kept = data[..limit / 2].to_vec();
    kept.extend_from_slice(&data[data.len() - limit / 2..]);
    (kept, false)
}

/// Starting agy so its whole process tree can be ended: a process group on Unix, a job object on Windows.
mod tree {
    use std::process::{Child, Command};

    pub struct Tree {
        child: Child,
        #[cfg(windows)]
        job: windows::Job,
    }

    impl Tree {
        pub fn try_wait(&mut self) -> std::io::Result<Option<std::process::ExitStatus>> {
            self.child.try_wait()
        }
    }

    #[cfg(unix)]
    mod sys {
        unsafe extern "C" {
            pub fn kill(pid: i32, sig: i32) -> i32;
        }
        pub const SIGTERM: i32 = 15;
        pub const SIGKILL: i32 = 9;
        pub const ESRCH: i32 = 3;

        /// Nobody is left in the group. Only ESRCH says so; any other error counts as someone still there.
        pub fn group_gone(pgid: i32) -> bool {
            // SAFETY: signal 0 only checks; a negative pid names the group.
            let failed = unsafe { kill(-pgid, 0) } == -1;
            failed && std::io::Error::last_os_error().raw_os_error() == Some(ESRCH)
        }
    }

    /// Groups of runs that came back `survived`.
    #[cfg(unix)]
    static SURVIVORS: std::sync::Mutex<Vec<i32>> = std::sync::Mutex::new(Vec::new());

    #[cfg(unix)]
    pub fn survivors_gone() -> bool {
        let mut groups = SURVIVORS.lock().unwrap_or_else(|e| e.into_inner());
        groups.retain(|g| !sys::group_gone(*g));
        groups.is_empty()
    }

    #[cfg(unix)]
    pub fn spawn(cmd: &mut Command) -> Option<Tree> {
        std::os::unix::process::CommandExt::process_group(cmd, 0);
        cmd.spawn().ok().map(|child| Tree { child })
    }

    #[cfg(unix)]
    impl Tree {
        /// SIGTERM to the group (agy flushes its log), a second, SIGKILL, then reap. Until reaped the leader keeps the
        /// group's id reserved, so the signals can't reach anyone else. Returns whether anything survived.
        pub fn end_tree(&mut self) -> bool {
            let pgid = self.child.id() as i32;
            // SAFETY: plain signals to a group whose id this unreaped child still holds.
            unsafe { sys::kill(-pgid, sys::SIGTERM) };
            std::thread::sleep(std::time::Duration::from_secs(1));
            unsafe { sys::kill(-pgid, sys::SIGKILL) };
            let _ = self.child.wait();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while !sys::group_gone(pgid) {
                if std::time::Instant::now() >= deadline {
                    SURVIVORS.lock().unwrap_or_else(|e| e.into_inner()).push(pgid);
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            false
        }
    }

    #[cfg(windows)]
    pub fn survivors_gone() -> bool {
        true // a job's processes are ended together by TerminateJobObject
    }

    #[cfg(windows)]
    pub fn spawn(cmd: &mut Command) -> Option<Tree> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000; // a GUI app's child must not flash a console
        cmd.creation_flags(CREATE_NO_WINDOW);
        let job = windows::Job::new()?;
        let mut child = cmd.spawn().ok()?;
        // Assigned right after the start: a child agy spawns in that instant would escape the job. Without a way to
        // start it suspended through std, this is the narrow gap left.
        if !job.assign(&child) {
            // A quick command (`agy --version`) can be done before the assignment, which Windows then refuses: that
            // run is fine and its output is there. Only one still running outside the job is ended.
            if !matches!(child.try_wait(), Ok(Some(_))) {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
        Some(Tree { child, job })
    }

    #[cfg(windows)]
    impl Tree {
        /// Ends every process in the job at once (Windows has no SIGTERM), then reaps agy. Returns whether anything
        /// survived, which a terminated job can't.
        pub fn end_tree(&mut self) -> bool {
            let ended = self.job.terminate();
            let _ = self.child.wait();
            !ended
        }
    }

    #[cfg(windows)]
    mod windows {
        //! Hand-declared kernel32 calls. Not compiled on the Mac: checked once the x86_64-pc-windows-msvc target is
        //! installed.
        use std::ffi::c_void;
        use std::os::windows::io::AsRawHandle;

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> *mut c_void;
            fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
            fn TerminateJobObject(job: *mut c_void, exit_code: u32) -> i32;
            fn CloseHandle(handle: *mut c_void) -> i32;
        }

        /// Closing it leaves its processes running (no kill-on-close): an agy that exits by itself may leave an
        /// updater to finish, as on the Mac.
        pub struct Job(*mut c_void);

        // SAFETY: a job handle may be used from any thread.
        unsafe impl Send for Job {}

        impl Job {
            pub fn new() -> Option<Job> {
                // SAFETY: null attributes and name are documented defaults.
                let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
                (!handle.is_null()).then_some(Job(handle))
            }

            pub fn assign(&self, child: &std::process::Child) -> bool {
                // SAFETY: both handles are open for the duration of the call.
                unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle()) != 0 }
            }

            pub fn terminate(&self) -> bool {
                // SAFETY: the job handle is open.
                unsafe { TerminateJobObject(self.0, 1) != 0 }
            }
        }

        impl Drop for Job {
            fn drop(&mut self) {
                // SAFETY: closed once, here.
                unsafe { CloseHandle(self.0) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::from_unix;

    const REPORT: &str = r#"{"status": "SUCCESS", "command": {"name": "usage", "data": {"groups": [
        {"name": "Gemini Models", "buckets": [
            {"id": "gemini-weekly", "window": "weekly", "remaining_fraction": 0.55, "reset_time": "2026-12-03T00:00:00Z"},
            {"id": "gemini-5h", "window": "5h", "remaining_fraction": 0.8, "reset_time": "1970-01-01T00:00:00Z"}]},
        {"name": "Claude and GPT models", "buckets": [
            {"id": "3p-5h", "window": "5h", "remaining_fraction": 1.0},
            {"id": "3p-off", "window": "weekly", "disabled": true}]},
        {"name": "Gemini 4 Argon", "buckets": [{"id": "argon", "window": "weekly", "remaining_fraction": 0.4}]},
        {"name": "Mystery 9", "buckets": [{"id": "m9", "name": "Daily", "remaining_fraction": 0.9}]}]}}}"#;

    #[test]
    fn pools_caps_and_order() {
        let w = windows(&Json::parse(REPORT).unwrap());
        let ids: Vec<(&str, &str, Option<&str>)> =
            w.iter().map(|w| (w.id.as_str(), w.label.as_str(), w.pool.as_deref())).collect();
        assert_eq!(
            ids,
            [
                ("gemini-5h", "Gemini · 5-hour", Some("Gemini")),
                ("gemini-weekly", "Gemini · weekly", Some("Gemini")),
                ("weekly_model_argon", "Gemini 4 Argon · weekly", Some("Gemini")),
                ("weekly_model_m9", "Mystery 9 · Daily", Some("Gemini")),
                ("3p-5h", "Claude and GPT · 5-hour", Some("Claude and GPT")),
            ]
        );
        assert_eq!(w[0].percent_used, Some(20.0), "1 - 0.8 must not read 19");
        assert_eq!(w[0].resets_at, None, "agy's no-reset date");
        assert!(w[1].resets_at.is_some());
        assert!(windows(&Json::parse(r#"{"status": "ERROR"}"#).unwrap()).is_empty());
    }

    #[test]
    fn windows_env_names_match_whatever_their_case() {
        for name in ["Path", "PATH", "https_proxy", "HTTPS_PROXY", "SystemRoot", "SYSTEMROOT", "lc_all", "UserProfile"]
        {
            assert!(env_allowed(name, true), "{name} on Windows");
        }
        for name in ["GOOGLE_TOKEN", "AWS_SECRET_ACCESS_KEY", "ÉPATH", ""] {
            assert!(!env_allowed(name, true), "{name} on Windows");
        }
        assert!(env_allowed("PATH", false) && env_allowed("LC_ALL", false));
        assert!(!env_allowed("Path", false) && !env_allowed("SystemRoot", false), "exact on Unix");
    }

    #[test]
    fn pool_names_with_any_letters() {
        assert_eq!(remove_models_word("İstanbul Models"), "İstanbul", "a capital whose lowercase is longer");
        assert_eq!(remove_models_word("Claude and GPT models"), "Claude and GPT");
        assert_eq!(remove_models_word("Quota"), "Quota");
    }

    #[test]
    fn go_zero_reset_time_is_no_reset_time() {
        let report = r#"{"status": "SUCCESS", "command": {"name": "usage", "data": {"groups": [{"name": "Gemini Models",
            "buckets": [{"id": "g", "window": "5h", "remaining_fraction": 1, "reset_time": "0001-01-01T00:00:00Z"}]}]}}}"#;
        assert_eq!(windows(&Json::parse(report).unwrap())[0].resets_at, None);
    }

    #[test]
    fn version_gate() {
        assert!(supports_usage_report("agy 1.5.11\n"));
        assert!(supports_usage_report("1.1.11"));
        assert!(!supports_usage_report("agy version 1.1.10"));
        assert!(!supports_usage_report("agy dev build"));
        assert!(supports_usage_report("antigravity-cli v2.0.0 (abc)"));
    }

    fn run_with(out: &str, log: &str, killed: bool) -> Run {
        Run { out: out.into(), log: log.into(), killed, log_complete: true, ..Run::default() }
    }

    #[test]
    fn causes() {
        assert_eq!(cause(&run_with("Opening browser to sign in", "", false)), Cause::SignedOut);
        assert_eq!(cause(&run_with("", "skipped (not logged in)\ndial tcp: i/o timeout", true)), Cause::Network);
        assert_eq!(
            cause(&run_with("", "dial tcp: i/o timeout\nPlease sign in", true)),
            Cause::SignedOut,
            "a sign-in beats the network"
        );
        assert_eq!(cause(&run_with("dial tcp: i/o timeout", "", true)), Cause::Stalled, "the network needs a log");
        let mut partial = run_with("", "connection refused", true);
        partial.log_complete = false;
        assert_eq!(cause(&partial), Cause::Stalled);
        assert_eq!(cause(&run_with("", "nothing useful", false)), Cause::Stalled);
    }

    #[test]
    fn outcomes() {
        let snap = |health, detail: Option<&str>| AccountSnapshot {
            detail: detail.map(Into::into),
            ..AccountSnapshot::new(ProviderId::Antigravity, "", health, from_unix(0.0), Source::CliStatus)
        };
        assert_eq!(outcome(&snap(Health::Ok, None)), Outcome::Report);
        assert_eq!(outcome(&snap(Health::NeedsAuth, Some(SIGN_IN))), Outcome::SignedOut);
        assert_eq!(outcome(&snap(Health::ProviderError, Some(OFFLINE))), Outcome::NoAttempt);
        assert_eq!(outcome(&snap(Health::ProviderError, Some(NETWORK_TIMEOUT))), Outcome::Network);
        assert_eq!(outcome(&snap(Health::ProviderError, Some("Antigravity didn't answer"))), Outcome::Failed);
    }

    fn agy_snap(health: Health, detail: &str) -> AccountSnapshot {
        AccountSnapshot {
            detail: Some(detail.into()),
            ..AccountSnapshot::new(ProviderId::Antigravity, "", health, from_unix(0.0), Source::CliStatus)
        }
    }

    #[test]
    fn network_failures_allow_three_spaced_runs() {
        let t0 = Instant::now();
        let min = |m: u64| t0 + Duration::from_secs(m * 60);
        let marker = Some(from_unix(100.0));
        let mut p = AgyPause::default();
        p.pass_started(t0, marker);
        assert!(!p.paused);
        p.update(&agy_snap(Health::ProviderError, NETWORK_ERROR), t0, marker);
        assert!(p.paused);
        p.pass_started(min(14), marker);
        assert!(p.paused, "under 15 minutes");
        p.pass_started(min(15), marker);
        assert!(!p.paused, "15 minutes on");
        p.update(&agy_snap(Health::ProviderError, NETWORK_ERROR), min(15), marker);
        p.pass_started(min(15 + 29), marker);
        assert!(p.paused);
        p.pass_started(min(15 + 30), marker);
        assert!(!p.paused, "then 30");
        p.update(&agy_snap(Health::ProviderError, NETWORK_ERROR), min(45), marker);
        p.pass_started(min(45 + 60), marker);
        assert!(!p.paused, "then 60");
        p.update(&agy_snap(Health::ProviderError, NETWORK_ERROR), min(105), marker);
        p.pass_started(min(10_000), marker);
        assert!(p.paused, "no fourth run without activity");
        p.pass_started(min(10_001), Some(from_unix(200.0)));
        assert!(!p.paused, "the owner's own agy use allows one");
        assert_eq!(p.hold(), Some(AgyHold { signed_out: false, network: true, spent: 3 }));
    }

    #[test]
    fn other_failures_allow_one_run_and_sign_outs_wait_for_activity_or_refresh() {
        let t0 = Instant::now();
        let mut p = AgyPause::default();
        p.update(&agy_snap(Health::ProviderError, STALLED), t0, None);
        p.pass_started(t0 + Duration::from_secs(30 * 60), None);
        assert!(!p.paused);
        p.update(&agy_snap(Health::ProviderError, STALLED), t0, None);
        p.pass_started(t0 + Duration::from_secs(100 * 3600), None);
        assert!(p.paused);

        let mut s = AgyPause::default();
        s.update(&agy_snap(Health::NeedsAuth, SIGN_IN), t0, None);
        s.pass_started(t0 + Duration::from_secs(100 * 3600), Some(from_unix(5.0)));
        assert!(s.paused, "no run by the clock, and a first read is only the baseline");
        s.pass_started(t0, Some(from_unix(6.0)));
        assert!(!s.paused, "the owner's own agy use allows one");
        s.update(&agy_snap(Health::ProviderError, NETWORK_ERROR), t0, Some(from_unix(6.0)));
        s.pass_started(t0 + Duration::from_secs(100 * 3600), Some(from_unix(6.0)));
        assert!(s.paused, "a network failure after a sign-out doesn't hand it timed runs");
        assert_eq!(s.hold(), Some(AgyHold { signed_out: true, network: false, spent: 1 }));
        // other programs start agy too: a sign-out gets three more runs in all, however often that happens
        for (marker, runs) in [(7.0, true), (8.0, true), (9.0, false), (10.0, false)] {
            s.pass_started(t0, Some(from_unix(marker)));
            assert_eq!(!s.paused, runs, "start {marker}");
            if runs {
                s.update(&agy_snap(Health::NeedsAuth, SIGN_IN), t0, Some(from_unix(marker)));
            }
        }
        let mut relaunched = AgyPause::restoring(s.hold(), t0, Some(from_unix(10.0)));
        relaunched.pass_started(t0, Some(from_unix(11.0)));
        assert!(relaunched.paused, "a relaunch doesn't give them back");
        s.manual_refresh(false);
        s.pass_started(t0, None);
        assert!(!s.paused);
        let mut restored = AgyPause::restoring(s.hold(), t0, Some(from_unix(6.0)));
        assert!(!restored.paused, "a Refresh leaves nothing to restore");
        let out = Some(AgyHold { signed_out: true, network: false, spent: 0 });
        restored = AgyPause::restoring(out, t0, Some(from_unix(6.0)));
        restored.pass_started(t0 + Duration::from_secs(100 * 3600), Some(from_unix(6.0)));
        assert!(restored.paused, "a saved sign-out still holds after a relaunch");
        restored.pass_started(t0, Some(from_unix(7.0)));
        assert!(!restored.paused, "until the owner's own agy use");
    }

    #[test]
    fn a_refresh_during_a_run_drops_its_result() {
        let t0 = Instant::now();
        let mut p = AgyPause::default();
        p.pass_started(t0, None);
        p.manual_refresh(true);
        p.update(&agy_snap(Health::NeedsAuth, SIGN_IN), t0, None);
        assert!(!p.paused);
    }

    #[test]
    fn long_logs_keep_both_ends() {
        let dir = crate::storage::tests::TempDir::new("agy-log");
        let path = dir.0.join("agy.log");
        std::fs::write(&path, b"HEAD-middle-middle-TAIL").unwrap();
        assert_eq!(read_log(&path, 8), (b"HEADTAIL".to_vec(), false));
        assert!(read_log(&path, 100).1);
        assert_eq!(read_log(&dir.0.join("none"), 8), (Vec::new(), true));
    }

    #[cfg(unix)]
    #[test]
    fn runs_a_fake_agy_and_ends_one_that_overstays() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::storage::tests::TempDir::new("agy-run");
        let script = |name: &str, body: &str| {
            let path = dir.0.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        // cargo sets CARGO_PKG_NAME for the test process; it isn't on the allowlist, so agy mustn't see it.
        assert!(std::env::var_os("CARGO_PKG_NAME").is_some());
        let ok = script(
            "agy-ok",
            r#"echo '{"status":"SUCCESS"}'; echo "log line" > agy.log; [ -z "$CARGO_PKG_NAME" ] || echo leaked"#,
        );
        let r = run(&ok, &[], Duration::from_secs(5)).unwrap();
        assert_eq!(
            (r.out.as_slice(), r.log.as_slice(), r.killed),
            (&b"{\"status\":\"SUCCESS\"}\n"[..], &b"log line\n"[..], false)
        );

        let slow = script("agy-slow", "sleep 30 & sleep 30");
        let started = Instant::now();
        let r = run(&slow, &[], Duration::from_millis(300)).unwrap();
        assert!(r.killed && !r.survived, "{r:?}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    /// The same on Windows, with .cmd stand-ins: output and log read back, the allowlisted environment (Path in
    /// Windows' spelling) passed and nothing else, and an overstaying run's whole tree (cmd.exe and the ping.exe it
    /// started) ended by the job object.
    #[cfg(windows)]
    #[test]
    fn runs_a_fake_agy_cmd_and_ends_its_whole_tree() {
        let dir = crate::storage::tests::TempDir::new("agy-run-win");
        let script = |name: &str, body: &str| {
            let path = dir.0.join(name);
            std::fs::write(&path, format!("@echo off\r\n{body}\r\n")).unwrap();
            path
        };
        assert!(std::env::var_os("CARGO_PKG_NAME").is_some());
        let ok = script(
            "agy-ok.cmd",
            "echo {\"status\":\"SUCCESS\"}\r\necho log line> agy.log\r\nif defined CARGO_PKG_NAME echo leaked\r\nif not defined PATH echo nopath",
        );
        let r = run(&ok, &[], Duration::from_secs(20)).unwrap();
        assert_eq!(String::from_utf8_lossy(&r.out), "{\"status\":\"SUCCESS\"}\r\n", "{r:?}");
        assert_eq!((String::from_utf8_lossy(&r.log).trim_end(), r.killed), ("log line", false));

        let marker = dir.0.join("ping.out");
        let slow = script("agy-slow.cmd", &format!("ping -n 60 127.0.0.1 > \"{}\"", marker.display()));
        let started = Instant::now();
        let r = run(&slow, &[], Duration::from_secs(2)).unwrap();
        assert!(r.killed && !r.survived, "{r:?}");
        assert!(started.elapsed() < Duration::from_secs(15));
        // ping.exe holds its output open while it runs: the file can go only once the job ended it too.
        let deadline = Instant::now() + Duration::from_secs(5);
        while std::fs::remove_file(&marker).is_err() {
            assert!(Instant::now() < deadline, "ping.exe outlived the job");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
