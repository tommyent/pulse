//! Follows the running Plannotator Inbox while its ring is on, and opens it. Ported from `InboxMonitor` in
//! `Sources/Pulse/InboxRing.swift`.
//!
//! The list is read again as soon as the Inbox's live feed reports a change, and every two minutes in case the feed is
//! down. Both are plain HTTP to 127.0.0.1, the one address the Inbox listens on, at the port its record names.

use super::{InboxBoard, is_thread_id, port, refreshes, turned_on};
use crate::agents::Arrivals;
use crate::agents::rex::allowed_env;
use crate::signals::{Change, Signals};
use std::collections::HashSet;
use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How often the list is read without any event.
const POLL: Duration = Duration::from_secs(120);
/// How long after an event it's read, so a burst is one read.
const SOON: Duration = Duration::from_millis(500);
/// The list is about 0.5 MB; a much larger answer isn't one.
const MAX_LIST: u64 = 32 << 20;

/// Where Plannotator is on this PC.
#[derive(Clone, Debug)]
struct Plannotator {
    /// The Inbox's folder: its running Inbox's record and its turned-on mark.
    folder: PathBuf,
    /// Where its program may be, in order.
    programs: Vec<PathBuf>,
}

impl Plannotator {
    /// From this PC's settings. The Mac and Linux builds are for development and never look at a real Inbox.
    fn from_system() -> Option<Plannotator> {
        if !cfg!(windows) {
            return None;
        }
        Some(Self::find(&std::env::home_dir()?, |name| std::env::var_os(name)))
    }

    /// Its installer puts the program in `%LOCALAPPDATA%\plannotator`; older ones used `~/.local/bin`.
    fn find(home: &Path, env: impl Fn(&str) -> Option<OsString>) -> Plannotator {
        let mut folders: Vec<PathBuf> =
            env("LOCALAPPDATA").map(|local| Path::new(&local).join("plannotator")).into_iter().collect();
        folders.push(home.join(".local/bin"));
        folders.extend(env("PATH").iter().flat_map(std::env::split_paths).filter(|p| p.is_absolute()));
        Plannotator {
            folder: data_folder(home, env).join("inbox"),
            programs: folders.into_iter().map(|folder| folder.join("plannotator.exe")).collect(),
        }
    }

    fn program(&self) -> Option<&PathBuf> {
        self.programs.iter().find(|p| p.is_file())
    }

    fn turned_on(&self) -> bool {
        let mark = self.folder.join("turned-on");
        // a mark that is there but can't be read counts as on, as Plannotator reads it
        let mark = mark.exists().then(|| std::fs::read(&mark).unwrap_or_default());
        turned_on(mark.as_deref(), self.folder.join("inbox.json").exists())
    }

    fn found(&self) -> bool {
        self.program().is_some() && self.turned_on()
    }

    fn port(&self) -> Option<u16> {
        port(&std::fs::read(self.folder.join("inbox.json")).ok()?)
    }

    /// Runs Plannotator without a window, and waits. Whether it exited well.
    fn run(&self, args: &[&str]) -> bool {
        let Some(program) = self.program() else { return false };
        let mut cmd = Command::new(program);
        cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).env_clear();
        cmd.envs(allowed_env(&["PLANNOTATOR_DATA_DIR", "XDG_DATA_HOME"]));
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // CREATE_NO_WINDOW
        cmd.status().is_ok_and(|status| status.success())
    }

    /// Shows a thread, or the Inbox as it is: also when the thread isn't this Inbox's to show, as a linked computer's
    /// (`--open` fails then).
    fn open(&self, thread: Option<&str>) {
        let shown = thread.filter(|id| is_thread_id(id)).is_some_and(|id| self.run(&["inbox", "--open", id]));
        if !shown {
            self.run(&["inbox", "--open"]);
        }
    }
}

/// Plannotator's data folder, by its own rule (its `data-dir.ts`): `PLANNOTATOR_DATA_DIR`, else `~/.plannotator`, else
/// `XDG_DATA_HOME`'s when only that one holds its data.
fn data_folder(home: &Path, env: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    let set = |name: &str| env(name).map(|v| v.to_string_lossy().trim().to_owned()).filter(|v| !v.is_empty());
    if let Some(folder) = set("PLANNOTATOR_DATA_DIR") {
        return match folder.strip_prefix('~') {
            Some("") => home.to_path_buf(),
            Some(rest) if rest.starts_with(['/', '\\']) => home.join(&rest[1..]),
            _ => PathBuf::from(folder),
        };
    }
    let usual = home.join(".plannotator");
    let Some(xdg) = set("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()) else { return usual };
    let xdg = xdg.join("plannotator");
    let markers = ["history", "sessions", "drafts", "inbox", "claude-code-mod", "install-flags.json"];
    let used = |folder: &Path| markers.iter().any(|m| folder.join(m).exists());
    if !usual.exists() || (used(&xdg) && !used(&usual)) { xdg } else { usual }
}

type Changed = Arc<dyn Fn() + Send + Sync>;

/// The Inbox ring's state. One for the whole app.
pub struct InboxMonitor {
    shared: Arc<Shared>,
}

impl InboxMonitor {
    pub fn new() -> InboxMonitor {
        InboxMonitor::with(Plannotator::from_system())
    }

    fn with(plannotator: Option<Plannotator>) -> InboxMonitor {
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_recv_response(Some(Duration::from_secs(5)))
            .user_agent("Pulse for Windows")
            .build()
            .into();
        let shared =
            Shared { plannotator, agent, state: Mutex::default(), woken: Condvar::new(), changed: Mutex::new(None) };
        let monitor = InboxMonitor { shared: Arc::new(shared) };
        monitor.find();
        monitor
    }

    /// Called on whichever thread saw the board change: wake the window and return.
    pub fn on_change(&self, changed: impl Fn() + Send + Sync + 'static) {
        *guard(&self.shared.changed) = Some(Arc::new(changed));
    }

    /// `None` while the ring is off, before the first read, and while the Inbox isn't running or its list can't be read.
    pub fn board(&self) -> Option<InboxBoard> {
        self.shared.lock().board.clone()
    }

    /// Whether Plannotator is on this PC with its Inbox turned on: the switch is offered only then.
    pub fn found(&self) -> bool {
        self.shared.lock().found
    }

    /// When a thread last joined the ones waiting on you, while any still waits: the ring pulses from then.
    pub fn arrived(&self) -> Option<Instant> {
        self.shared.lock().arrived
    }

    /// The card was opened: the pulse stops.
    pub fn seen(&self) {
        self.shared.lock().arrived = None;
    }

    /// Looks for the Inbox again: at launch, and when Settings opens, where one turned on since should show.
    pub fn find(&self) {
        let found = self.shared.plannotator.as_ref().is_some_and(Plannotator::found);
        self.shared.set(|state| state.found = found);
    }

    /// Whether the ring is on the rail.
    pub fn want(&self, on: bool) {
        self.shared.set(|state| state.wanted = on);
    }

    /// Reads the list now, as when the PC wakes.
    pub fn read(&self) {
        self.shared.read_by(Instant::now());
    }

    pub fn refresh_on_wake(&self, signals: &Signals) {
        let inbox = Arc::downgrade(&self.shared);
        signals.subscribe(move |change, _| {
            if change == Change::Awake
                && let Some(shared) = inbox.upgrade()
            {
                shared.read_by(Instant::now());
            }
        });
    }

    /// The card's "Open the Inbox" (`None`), or a click on one of its threads. Never the run that turns the Inbox on,
    /// which connects agents: turned off since Pulse looked, the ring goes.
    pub fn open(&self, thread: Option<String>) {
        self.find();
        let Some(plannotator) = self.shared.plannotator.clone().filter(|_| self.found()) else { return };
        std::thread::spawn(move || plannotator.open(thread.as_deref()));
    }
}

impl Default for InboxMonitor {
    fn default() -> Self {
        InboxMonitor::new()
    }
}

impl Drop for InboxMonitor {
    fn drop(&mut self) {
        self.want(false);
    }
}

fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct State {
    wanted: bool,
    found: bool,
    /// Goes up whenever the reading starts or stops: a thread from an earlier one changes nothing.
    generation: u64,
    board: Option<InboxBoard>,
    /// When the next read is due, if before the poll.
    due: Option<Instant>,
    arrivals: Arrivals<String>,
    arrived: Option<Instant>,
}

struct Shared {
    plannotator: Option<Plannotator>,
    agent: ureq::Agent,
    state: Mutex<State>,
    woken: Condvar,
    changed: Mutex<Option<Changed>>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        guard(&self.state)
    }

    fn tell(&self) {
        let changed = guard(&self.changed).clone();
        if let Some(changed) = changed {
            changed();
        }
    }

    /// Changes whether the ring is wanted or can be shown, and starts or stops the reading to match.
    fn set(self: &Arc<Self>, change: impl FnOnce(&mut State)) {
        let mut state = self.lock();
        let on = |state: &State| state.wanted && state.found;
        let (was, had) = (on(&state), state.found);
        change(&mut state);
        let (now, found) = (on(&state), state.found);
        if was == now {
            drop(state);
            if had != found {
                self.tell(); // Settings shows the switch, or no longer
            }
            return;
        }
        state.generation += 1;
        (state.board, state.due, state.arrived) = (None, None, None);
        let mine = state.generation;
        drop(state);
        self.woken.notify_all();
        self.tell();
        if now {
            let (reader, listener) = (self.clone(), self.clone());
            std::thread::spawn(move || while reader.read(mine) {});
            std::thread::spawn(move || listener.listen(mine));
        }
    }

    fn read_by(&self, due: Instant) {
        let mut state = self.lock();
        state.due = Some(state.due.map_or(due, |already| already.min(due)));
        drop(state);
        self.woken.notify_all();
    }

    /// Waits until `until`, or until a read is due when `reads`. Whether the reading `mine` still goes on.
    fn wait(&self, mine: u64, until: Instant, reads: bool) -> bool {
        let mut state = self.lock();
        while state.generation == mine {
            let due = state.due.filter(|_| reads).map_or(until, |due| due.min(until));
            let left = due.saturating_duration_since(Instant::now());
            if left.is_zero() {
                if reads {
                    state.due = None;
                }
                return true;
            }
            state = self.woken.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        false
    }

    /// One read of the list, then the wait for the next. A change that comes in during a read may not be in that read's
    /// list: it's due after it.
    fn read(&self, mine: u64) -> bool {
        let fresh = self.fetch();
        let mut state = self.lock();
        if state.generation != mine {
            return false;
        }
        let waiting = fresh.as_ref().map(|b| b.threads.iter().map(|t| t.id.clone()).collect::<HashSet<_>>());
        let new = state.arrivals.update(waiting);
        if new {
            state.arrived = Some(Instant::now());
        } else if fresh.as_ref().is_none_or(|b| b.threads.is_empty()) {
            state.arrived = None;
        }
        let changed = new || state.board != fresh;
        state.board = fresh;
        drop(state);
        if changed {
            self.tell();
        }
        self.wait(mine, Instant::now() + POLL, true)
    }

    // shortcut: the whole list (about 0.5 MB) each time; the window's `since=` delta would cut that if it ever matters
    fn fetch(&self) -> Option<InboxBoard> {
        let port = self.plannotator.as_ref()?.port()?;
        let url = format!("http://127.0.0.1:{port}/api/inbox/threads?archived=exclude&snoozed=exclude&machines=1");
        let request = self.agent.get(url).config().timeout_global(Some(Duration::from_secs(5))).build();
        let mut response = request.header("Accept", "application/json").call().ok()?;
        if response.status() != 200 {
            return None;
        }
        InboxBoard::from_list(&response.body_mut().with_config().limit(MAX_LIST).read_to_vec().ok()?)
    }

    /// The Inbox's live feed while the ring is on. When it ends (the Inbox stopped, or restarted on a port the record
    /// names again), it's opened again after 2 s, then up to 30 s between tries.
    fn listen(&self, mine: u64) {
        let mut pause = 2;
        loop {
            if self.follow(mine) {
                pause = 2;
            }
            if !self.wait(mine, Instant::now() + Duration::from_secs(pause), false) {
                return;
            }
            pause = (pause * 2).min(30);
        }
    }

    /// One connection to the feed, until it ends. True when it answered. The Inbox pings every 15 s, so a feed that is
    /// no longer wanted is let go within that.
    fn follow(&self, mine: u64) -> bool {
        // no `window`: the Inbox counts only a stream that names one as an open window
        let Some(port) = self.plannotator.as_ref().and_then(Plannotator::port) else { return false };
        let url = format!("http://127.0.0.1:{port}/api/inbox/events?machines=1&snoozes=1");
        let Ok(response) = self.agent.get(url).header("Accept", "text/event-stream").call() else { return false };
        if response.status() != 200 {
            return false;
        }
        for line in BufReader::new(response.into_body().into_reader()).split(b'\n').map_while(Result::ok) {
            if self.lock().generation != mine {
                break;
            }
            let event = line.strip_prefix(b"event:").map(<[u8]>::trim_ascii);
            if event.and_then(|e| std::str::from_utf8(e).ok()).is_some_and(refreshes) {
                self.read_by(Instant::now() + SOON);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::TempDir;
    use std::io::Write;
    use std::net::{TcpListener, TcpStream};

    fn put(dir: &Path, path: &str, text: &str) -> PathBuf {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn where_plannotator_is() {
        let dir = TempDir::new("plannotator");
        let home = &dir.0;
        let find = || {
            Plannotator::find(home, |name| match name {
                "LOCALAPPDATA" => Some(home.join("local").into()),
                "PATH" => Some(home.join("on-path").into()),
                _ => None,
            })
        };
        assert!(find().program().is_none() && !find().found());
        for path in ["on-path/plannotator.exe", ".local/bin/plannotator.exe", "local/plannotator/plannotator.exe"] {
            let program = put(home, path, "x");
            assert_eq!(find().program(), Some(&program));
        }
        assert!(!find().found(), "never turned on");
        put(home, ".plannotator/inbox/inbox.json", r#"{"port":64846}"#);
        assert!(find().found());
        assert_eq!(find().port(), Some(64846));
        put(home, ".plannotator/inbox/turned-on", r#"{"on":false}"#);
        assert!(!find().found(), "turned off");
    }

    #[test]
    fn the_data_folder_by_plannotators_rule() {
        let dir = TempDir::new("plannotator-data");
        let (home, xdg) = (&dir.0, dir.0.join("xdg"));
        let with = |name: &'static str, value: &str| {
            let value = OsString::from(value);
            data_folder(home, move |n| (n == name).then(|| value.clone()))
        };
        let usual = home.join(".plannotator");
        assert_eq!(data_folder(home, |_| None), usual);
        assert_eq!(with("PLANNOTATOR_DATA_DIR", " ~/moved "), home.join("moved"));
        assert_eq!(with("PLANNOTATOR_DATA_DIR", r"~\moved"), home.join("moved"));
        assert_eq!(with("PLANNOTATOR_DATA_DIR", "~"), *home);
        assert_eq!(with("PLANNOTATOR_DATA_DIR", "/elsewhere"), Path::new("/elsewhere"));
        assert_eq!(with("PLANNOTATOR_DATA_DIR", " "), usual);
        let by_xdg = || with("XDG_DATA_HOME", xdg.to_str().unwrap());
        assert_eq!(by_xdg(), xdg.join("plannotator"));
        put(home, ".plannotator/config.json", "{}");
        assert_eq!(by_xdg(), usual, "the usual folder, once it's there");
        put(home, "xdg/plannotator/history/a", "");
        assert_eq!(by_xdg(), xdg.join("plannotator"), "a stray folder without data hides nothing");
        put(home, ".plannotator/history/a", "");
        assert_eq!(by_xdg(), usual);
        assert_eq!(with("XDG_DATA_HOME", "relative"), usual);
    }

    /// A made-up Inbox on 127.0.0.1. Its feed stays open; `say` sends an event on it.
    struct Server {
        dir: TempDir,
        list: Arc<Mutex<String>>,
        asked: Arc<Mutex<Vec<String>>>,
        feeds: Arc<Mutex<Vec<TcpStream>>>,
    }

    impl Server {
        fn new(tag: &str) -> Server {
            let dir = TempDir::new(tag);
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            put(&dir.0, "inbox/inbox.json", &format!(r#"{{"port":{port},"token":"secret"}}"#));
            put(&dir.0, "plannotator.exe", "");
            let server = Server { dir, list: Default::default(), asked: Default::default(), feeds: Default::default() };
            let (list, asked, feeds) = (server.list.clone(), server.asked.clone(), server.feeds.clone());
            std::thread::spawn(move || {
                for stream in listener.incoming().map_while(Result::ok) {
                    let mut stream = stream;
                    let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
                    let request = lines.next().unwrap_or_default();
                    lines.take_while(|line| !line.is_empty()).for_each(drop);
                    guard(&asked).push(request.clone());
                    if request.contains("/api/inbox/events") {
                        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n");
                        guard(&feeds).push(stream);
                    } else {
                        let body = guard(&list).clone();
                        let head =
                            format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                        let _ = stream.write_all((head + &body).as_bytes());
                    }
                }
            });
            server
        }

        fn waiting(&self, ids: &[&str]) {
            let rows: Vec<String> = ids.iter().map(|id| format!(r#"{{"thread_id":"{id}"}}"#)).collect();
            *guard(&self.list) = format!(r#"{{"sections":[{{"id":"waiting","threads":[{}]}}]}}"#, rows.join(","));
        }

        fn say(&self, event: &str) {
            for feed in guard(&self.feeds).iter_mut() {
                let _ = write!(feed, "event: {event}\ndata: {{}}\n\n");
            }
        }

        fn reads(&self) -> usize {
            guard(&self.asked).iter().filter(|r| r.contains("/api/inbox/threads")).count()
        }

        fn monitor(&self) -> InboxMonitor {
            let programs = vec![self.dir.0.join("plannotator.exe")];
            InboxMonitor::with(Some(Plannotator { folder: self.dir.0.join("inbox"), programs }))
        }
    }

    fn wait(done: impl Fn() -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end && !done() {
            std::thread::sleep(Duration::from_millis(10));
        }
        done()
    }

    #[test]
    fn waking_reads_the_inbox_without_waiting_for_a_feed_event() {
        let server = Server::new("inbox-wake");
        server.waiting(&[]);
        let monitor = server.monitor();
        let signals = Signals::new();
        monitor.refresh_on_wake(&signals);
        monitor.want(true);
        assert!(wait(|| monitor.board().is_some()));
        signals.set_asleep(true);
        server.waiting(&["a"]);
        signals.set_asleep(false);
        assert!(wait(|| monitor.board().is_some_and(|b| b.number() == 1)));
    }

    #[test]
    fn the_list_is_read_again_as_the_feed_says_it_changed() {
        let server = Server::new("inbox-feed");
        server.waiting(&["a"]);
        let monitor = server.monitor();
        let number = || monitor.board().map(|b| b.number());
        assert!(monitor.found() && monitor.board().is_none(), "nothing is read while the ring is off");
        assert!(guard(&server.asked).is_empty());
        monitor.want(true);
        assert!(wait(|| number() == Some(1)) && monitor.arrived().is_some());
        assert!(wait(|| !guard(&server.feeds).is_empty()));
        monitor.seen();

        let before = server.reads();
        server.waiting(&["a", "b"]);
        server.say("status");
        std::thread::sleep(SOON + Duration::from_millis(300));
        assert_eq!((server.reads(), number()), (before, Some(1)), "not for an event that moves no thread");
        for _ in 0..5 {
            server.say("record");
        }
        assert!(wait(|| number() == Some(2)) && monitor.arrived().is_some(), "a thread joined");
        std::thread::sleep(SOON + Duration::from_millis(300));
        assert_eq!(server.reads(), before + 1, "a burst is one read");

        server.waiting(&[]);
        server.say("record");
        assert!(wait(|| number() == Some(0)) && monitor.arrived().is_none(), "answered: the pulse ends");
        *guard(&server.list) = "{}".into();
        monitor.read();
        assert!(wait(|| number().is_none()), "a format Pulse doesn't know is no quiet 0");

        let asked = guard(&server.asked).clone();
        assert!(
            asked.contains(&"GET /api/inbox/threads?archived=exclude&snoozed=exclude&machines=1 HTTP/1.1".to_owned())
        );
        assert!(asked.contains(&"GET /api/inbox/events?machines=1&snoozes=1 HTTP/1.1".to_owned()));
        monitor.want(false);
        let after = server.reads();
        server.say("record");
        std::thread::sleep(SOON + Duration::from_millis(300));
        assert_eq!((server.reads(), monitor.board()), (after, None), "off: nothing is read");
    }

    #[cfg(unix)]
    #[test]
    fn a_click_opens_its_thread_or_the_inbox_as_it_is() {
        use std::os::unix::fs::PermissionsExt;
        let server = Server::new("inbox-open");
        let program = put(
            &server.dir.0,
            "plannotator.exe",
            "#!/bin/sh\necho \"$*\" >> \"$(dirname \"$0\")/calls.log\"\ncase \"$*\" in *linked*) exit 1 ;; esac\n",
        );
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let monitor = server.monitor();
        let log = server.dir.0.join("calls.log");
        let calls = || std::fs::read_to_string(&log).unwrap_or_default();
        for (thread, expected) in [
            (Some("thr_1"), "inbox --open thr_1\n"),
            (Some("linked_1"), "inbox --open linked_1\ninbox --open\n"),
            (Some("--serve"), "inbox --open\n"),
            (None, "inbox --open\n"),
        ] {
            monitor.open(thread.map(str::to_owned));
            assert!(wait(|| calls() == expected), "{thread:?}: {}", calls());
            std::fs::remove_file(&log).unwrap();
        }
        put(&server.dir.0, "inbox/turned-on", r#"{"on":false}"#);
        monitor.open(None);
        std::thread::sleep(Duration::from_millis(300));
        assert!(!monitor.found() && calls().is_empty(), "never the run that turns the Inbox on");
    }
}
