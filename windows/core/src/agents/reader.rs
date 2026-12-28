//! Keeps up with the agents in Rex, on this PC and on the hosts Rex connects to. Ported from `RexAgents` in
//! `Sources/Pulse/RexAgents.swift`.
//!
//! Each server has an event stream, read on a thread of its own: a server with nothing to say never holds up another's
//! events. A full read (a snapshot) runs as a stream starts, 3 s later, and every 10 minutes, since a stream can miss
//! something. Everything a thread learns is put into `State` under one lock, and counts only while the reading it was
//! started for goes on (`generation`) and its host is still followed.

use super::Agent;
use super::rex::{self, Own, Places, Rex};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, ChildStdout};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

type Finder = Box<dyn Fn() -> Option<PathBuf> + Send + Sync>;
type Changed = Arc<dyn Fn() + Send + Sync>;

/// The agents Rex reports, read while anyone wants them. One for the whole app.
pub struct RexAgents {
    shared: Arc<Shared>,
}

impl RexAgents {
    pub fn new() -> RexAgents {
        RexAgents::with(Box::new(rex::executable))
    }

    /// `find`: where the `rex` command is.
    fn with(find: Finder) -> RexAgents {
        let shared = Shared {
            state: Mutex::default(),
            stopped: Condvar::new(),
            changed: Mutex::new(None),
            find,
            starts: Mutex::new(()),
        };
        RexAgents { shared: Arc::new(shared) }
    }

    /// Called on whichever thread saw the agents change: wake the window and return.
    pub fn on_change(&self, changed: impl Fn() + Send + Sync + 'static) {
        *guard(&self.shared.changed) = Some(Arc::new(changed));
    }

    pub fn agents(&self) -> Vec<Agent> {
        self.shared.lock().agents.clone()
    }

    /// Reads while anyone wants it, and stops with the last one.
    pub fn want(&self, on: bool, user: &'static str) {
        let _one = guard(&self.shared.starts);
        let (was, wanted) = {
            let mut state = self.shared.lock();
            let was = !state.users.is_empty();
            if on {
                state.users.insert(user);
            } else {
                state.users.remove(user);
            }
            (was, !state.users.is_empty())
        };
        if was != wanted {
            self.shared.restart();
        }
    }

    /// Stand-in agents in place of Rex's (`rex::simulated`), for trying the ring without Rex; `None` for the real ones.
    pub fn simulate(&self, text: Option<String>) {
        let _one = guard(&self.shared.starts);
        let mut state = self.shared.lock();
        if state.simulated == text {
            return;
        }
        state.simulated = text;
        let wanted = !state.users.is_empty();
        drop(state);
        if wanted {
            self.shared.restart();
        }
    }
}

impl Default for RexAgents {
    fn default() -> Self {
        RexAgents::new()
    }
}

impl Drop for RexAgents {
    fn drop(&mut self) {
        self.shared.lock().users.clear();
        self.shared.restart();
    }
}

fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The servers whose events are followed, each with the start it's followed under. A retry that was already waiting when
/// a host was let go counts for nothing once the host is followed again.
#[derive(Default)]
struct WatchedServers {
    starts: BTreeMap<String, u64>,
    latest: u64,
}

impl WatchedServers {
    fn watch(&mut self, server: &str) -> u64 {
        self.latest += 1;
        self.starts.insert(server.to_owned(), self.latest);
        self.latest
    }

    fn is_current(&self, server: &str, start: u64) -> bool {
        self.starts.get(server) == Some(&start)
    }
}

/// A session on a server, for refreshing where its panes are.
type SessionKey = (String, String);

/// What an agent's change leaves to be read.
#[derive(Default)]
struct Unread {
    /// Its pane isn't in the snapshot.
    unplaced: bool,
    /// The agent, when it's another process than before: what it says of itself.
    own: Option<Agent>,
}

#[derive(Default)]
struct State {
    users: HashSet<&'static str>,
    simulated: Option<String>,
    /// Goes up at each start and stop: a thread from an earlier one changes nothing.
    generation: u64,
    /// What `RexAgents::agents` gives.
    agents: Vec<Agent>,
    /// Each server's agents, by its `-S` value ("" is this PC's).
    found: BTreeMap<String, Vec<Agent>>,
    watching: WatchedServers,
    /// Each server's running stream, with the start it belongs to.
    streams: HashMap<String, (u64, Child)>,
    /// Each server's panes, as its latest snapshot had them.
    places: HashMap<String, Places>,
    /// What each agent says of itself, by block id.
    own: HashMap<String, Own>,
    /// Events that arrive while a server's snapshot runs, applied after it.
    pending: HashMap<String, Vec<(String, Option<Agent>)>>,
    /// Sessions whose layout changed while a snapshot ran, refreshed after it.
    pending_views: HashSet<SessionKey>,
    /// Each server's latest snapshot: an older one still running is dropped when it ends.
    reading: HashMap<String, u64>,
    /// Panes the snapshot didn't have, each read for once.
    asked: HashSet<String>,
    /// Servers with that read already on its way.
    reading_soon: HashSet<String>,
    /// The one refresh under way for a session, by its number.
    refreshing: HashMap<SessionKey, u64>,
    refreshes: u64,
    /// Sessions that need one more refresh after the one under way.
    dirty: HashSet<SessionKey>,
}

impl State {
    /// Ends every stream and forgets what was read.
    fn stop(&mut self) {
        for (_, (_, mut child)) in self.streams.drain() {
            rex::end(&mut child);
        }
        *self = State {
            users: std::mem::take(&mut self.users),
            simulated: self.simulated.take(),
            generation: self.generation + 1,
            agents: std::mem::take(&mut self.agents),
            // the numbers go on, so one from before never matches a later one
            watching: WatchedServers { latest: self.watching.latest, ..WatchedServers::default() },
            reading: std::mem::take(&mut self.reading),
            refreshes: self.refreshes,
            ..State::default()
        };
    }

    /// A host that is no longer in Rex's list: its stream ends and its agents go.
    fn unwatch(&mut self, server: &str) {
        self.watching.starts.remove(server);
        if let Some((_, mut child)) = self.streams.remove(server) {
            rex::end(&mut child);
        }
        self.refreshing.retain(|key, _| key.0 != server);
        self.dirty.retain(|key| key.0 != server);
        self.pending_views.retain(|key| key.0 != server);
        self.pending.remove(server);
        self.places.remove(server);
        self.found.remove(server);
    }

    /// Puts an agent's change in the list, and says what is still to be read for it.
    fn apply(&mut self, server: &str, block: String, agent: Option<Agent>) -> Unread {
        if let Some(pending) = self.pending.get_mut(server) {
            pending.push((block, agent));
            return Unread::default();
        }
        let list = self.found.entry(server.to_owned()).or_default();
        let old = list.iter().position(|a| a.id == block).map(|at| list.remove(at));
        let Some(agent) = agent else {
            self.own.remove(&block);
            return Unread::default();
        };
        let place = self.places.get(server).and_then(|places| places.get(&block));
        let unplaced = place.is_none();
        let known = place.cloned().unwrap_or_default();
        let session = if agent.session.is_empty() { known.session } else { agent.session.clone() };
        let placed = Agent { host: server.to_owned(), session, window: known.window, ..agent };
        let agent = self.named(placed.keeping_wait(old.as_ref()));
        let own = old.is_none_or(|old| old.pid != agent.pid).then(|| agent.clone());
        self.found.entry(server.to_owned()).or_default().push(agent);
        Unread { unplaced, own }
    }

    /// The agent with its name and folder: the name its pane was given, else the one its session goes by.
    fn named(&self, agent: Agent) -> Agent {
        // not what the last agent in the same pane said
        let own = self.own.get(&agent.id).filter(|own| own.pid == agent.pid).cloned().unwrap_or_default();
        let place = self.places.get(&agent.host).and_then(|places| places.get(&agent.id));
        let label = match place {
            Some(place) if !place.label.is_empty() => place.label.clone(),
            _ => rex::name_from_title(&own.title, &own.folder),
        };
        Agent { label, folder: own.folder, ..agent }
    }

    fn rename(&mut self, server: &str, block: &str) {
        let at = |list: &Vec<Agent>| list.iter().position(|a| a.id == block);
        let Some(at) = self.found.get(server).and_then(at) else { return };
        let new = self.named(self.found[server][at].clone());
        self.found.get_mut(server).unwrap()[at] = new;
    }

    /// Whether this process is the agent in that pane.
    fn runs(&self, server: &str, block: &str, pid: Option<u32>) -> bool {
        self.found.get(server).is_some_and(|list| list.iter().any(|a| a.id == block && a.pid == pid))
    }

    /// An agent's title changed: `/rename` in Claude Code, or the name it gives a new session itself. A title that
    /// another program in the pane set isn't the agent's.
    fn retitle(&mut self, server: &str, block: &str, title: String, pid: Option<u32>) {
        if !self.runs(server, block, pid) {
            return;
        }
        let own = self.own.entry(block.to_owned()).or_default();
        if own.pid != pid {
            *own = Own { pid, ..Own::default() };
        }
        own.title = title;
        self.rename(server, block);
    }

    fn all_agents(&self) -> Vec<Agent> {
        let mut seen = HashSet::new(); // a host that is this PC under another name reports the same panes
        self.found.values().flatten().filter(|a| seen.insert(&a.id)).cloned().collect()
    }
}

struct Shared {
    state: Mutex<State>,
    /// Told when the reading stops or starts over, so waiting threads end at once.
    stopped: Condvar,
    changed: Mutex<Option<Changed>>,
    find: Finder,
    /// Held while the reading starts or stops: one at a time.
    starts: Mutex<()>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        guard(&self.state)
    }

    /// Changes the state if the reading `mine` still goes on, and tells the listener if the agents changed.
    fn change<T>(&self, mine: u64, f: impl FnOnce(&mut State) -> T) -> Option<T> {
        let mut state = self.lock();
        if state.generation != mine {
            return None;
        }
        let result = f(&mut state);
        let agents = state.all_agents();
        let changed = agents != state.agents;
        state.agents = agents;
        drop(state);
        if changed {
            self.tell();
        }
        Some(result)
    }

    fn tell(&self) {
        let changed = guard(&self.changed).clone();
        if let Some(changed) = changed {
            changed();
        }
    }

    /// Waits, unless the reading ends first. Whether it still goes on.
    fn pause(&self, mine: u64, seconds: f64) -> bool {
        let wait = Duration::from_secs_f64(seconds);
        let (state, _) = self
            .stopped
            .wait_timeout_while(self.lock(), wait, |state| state.generation == mine)
            .unwrap_or_else(PoisonError::into_inner);
        state.generation == mine
    }

    /// Stops the reading, and starts it again if anyone wants it.
    fn restart(self: &Arc<Self>) {
        let mut state = self.lock();
        state.stop();
        let mine = state.generation;
        let before = std::mem::take(&mut state.agents);
        let mut found = None;
        if !state.users.is_empty() {
            match &state.simulated {
                Some(text) => state.agents = rex::simulated(text, SystemTime::now()),
                None => found = (self.find)().map(Rex::new),
            }
        }
        let changed = before != state.agents;
        drop(state);
        self.stopped.notify_all();
        if changed {
            self.tell();
        }
        let Some(rex) = found else { return };
        self.watch(&rex, "", mine);
        // shortcut: a full read every 10 minutes picks up a renamed pane and anything the stream missed, and the list of
        // hosts is read again with it; follow Rex's layout events instead if that ever proves too slow
        let shared = self.clone();
        std::thread::spawn(move || {
            while shared.pause(mine, 600.0) {
                let servers: Vec<String> = shared.lock().watching.starts.keys().cloned().collect();
                for server in servers {
                    shared.read(&rex, &server, mine, false);
                }
                shared.watch_hosts(&rex, mine);
            }
        });
    }

    /// The hosts Rex connects to. Read at the start, when Rex says its list changed, whenever this PC's stream starts
    /// over and with every 10-minute read: a host added since is followed too, and one removed is let go. A listed host
    /// that can't be reached yet is followed all the same; its stream keeps trying.
    fn watch_hosts(self: &Arc<Self>, rex: &Rex, mine: u64) {
        let (shared, rex) = (self.clone(), rex.clone());
        std::thread::spawn(move || {
            let Some(listed) = rex.hosts() else { return }; // a list that couldn't be read changes nothing
            let added = shared.change(mine, |state| {
                let watched: Vec<String> = state.watching.starts.keys().cloned().collect();
                for gone in watched.iter().filter(|s| !s.is_empty() && !listed.contains(s)) {
                    state.unwatch(gone);
                }
                listed.into_iter().filter(|h| !watched.contains(h)).collect::<Vec<_>>()
            });
            for host in added.unwrap_or_default() {
                shared.watch(&rex, &host, mine);
            }
        });
    }

    /// Follows a server's events, unless it already is followed.
    ///
    /// A stream that ends on its own while it's wanted, or can't be started, starts again: after 2 s, twice as long each
    /// time up to a minute, and from 2 s again once one has run for a minute. With Rex not running that's one short
    /// `rex` call a minute.
    fn watch(self: &Arc<Self>, rex: &Rex, server: &str, mine: u64) {
        let start = self
            .change(mine, |state| (!state.watching.starts.contains_key(server)).then(|| state.watching.watch(server)));
        let Some(Some(start)) = start else { return };
        let (shared, rex, server) = (self.clone(), rex.clone(), server.to_owned());
        std::thread::spawn(move || {
            let mut retry = 2.0;
            loop {
                let began = Instant::now();
                let stream = shared.open(&rex, &server, start, mine);
                // the stream starts first, so a change during the snapshot isn't lost
                shared.read(&rex, &server, mine, true);
                if server.is_empty() {
                    shared.watch_hosts(&rex, mine);
                }
                let mut lived = 0.0;
                if let Some(out) = stream {
                    for line in BufReader::new(out).split(b'\n').map_while(Result::ok) {
                        shared.heard(&rex, &server, start, mine, &String::from_utf8_lossy(&line));
                    }
                    shared.closed(&server, start);
                    lived = began.elapsed().as_secs_f64();
                }
                // not if the host was let go meanwhile, even if it's followed again: that start has its own stream
                if !shared.pause(mine, retry) || !shared.lock().watching.is_current(&server, start) {
                    return;
                }
                retry = next_retry(retry, lived);
            }
        });
    }

    fn open(&self, rex: &Rex, server: &str, start: u64, mine: u64) -> Option<ChildStdout> {
        let mut child = rex.events(server)?;
        let out = child.stdout.take();
        let mut state = self.lock();
        if state.generation != mine || !state.watching.is_current(server, start) {
            drop(state);
            rex::end(&mut child);
            return None;
        }
        state.streams.insert(server.to_owned(), (start, child));
        out
    }

    /// The stream's pipe closed: collects its process.
    fn closed(&self, server: &str, start: u64) {
        let mut state = self.lock();
        if state.streams.get(server).is_some_and(|(s, _)| *s == start) {
            let ended = state.streams.remove(server);
            drop(state);
            if let Some((_, mut child)) = ended {
                rex::end(&mut child);
            }
        }
    }

    /// A line of a server's stream. It carries every event of the server: only the few Pulse acts on are parsed.
    fn heard(self: &Arc<Self>, rex: &Rex, server: &str, start: u64, mine: u64, line: &str) {
        if server.is_empty() && line.contains("\"hosts_changed\"") {
            self.watch_hosts(rex, mine);
            return;
        }
        if line.contains("\"session_view_changed\"")
            && let Some(session) = rex::view_changed_session(line)
        {
            if self.lock().watching.is_current(server, start) {
                self.refresh_places_soon(rex, server, &session, mine);
            }
            return;
        }
        if line.contains("\"title_changed\"")
            && let Some((block, title, pid)) = rex::retitled(line)
        {
            self.change(mine, |state| {
                if state.watching.is_current(server, start) {
                    state.retitle(server, &block, title, pid);
                }
            });
            return;
        }
        if !line.contains("program_status") && !line.contains("block_closed") {
            return;
        }
        let Some((block, agent)) = rex::update(line, SystemTime::now()) else { return };
        let unread = self.change(mine, |state| {
            // not from a stream whose host was let go: a line it still had on the way would put the host's agent back,
            // or land on the snapshot of a host that is being followed again
            let current = state.watching.is_current(server, start);
            if current { state.apply(server, block.clone(), agent) } else { Unread::default() }
        });
        let Some(unread) = unread else { return };
        if unread.unplaced {
            self.read_soon(rex, server, block, mine);
        }
        self.read_own(rex, server, unread.own.into_iter().collect(), mine);
    }

    /// Reads what each of these agents says of itself, one after another. A title that arrives meanwhile is the newer one.
    fn read_own(self: &Arc<Self>, rex: &Rex, server: &str, agents: Vec<Agent>, mine: u64) {
        if agents.is_empty() {
            return;
        }
        let before = self.lock().own.clone();
        let (shared, rex, server) = (self.clone(), rex.clone(), server.to_owned());
        std::thread::spawn(move || {
            for agent in agents {
                let none = || Own { pid: agent.pid, ..Own::default() };
                let old = before.get(&agent.id).filter(|own| own.pid == agent.pid).cloned().unwrap_or_else(none);
                let mut read = rex.own(&agent, old.clone());
                let kept = shared.change(mine, |state| {
                    if !state.runs(&server, &agent.id, agent.pid) {
                        return;
                    }
                    if let Some(now) = state.own.get(&agent.id)
                        && now.pid == agent.pid
                        && now.title != old.title
                    {
                        read.title = now.title.clone();
                    }
                    state.own.insert(agent.id.clone(), read);
                    state.rename(&server, &agent.id);
                });
                if kept.is_none() {
                    return; // the reading stopped
                }
            }
        });
    }

    /// A pane opened since the snapshot has no label yet: one more read 2 s on. Panes that appear together share that
    /// one read, and each pane asks for it once.
    fn read_soon(self: &Arc<Self>, rex: &Rex, server: &str, block: String, mine: u64) {
        let mut state = self.lock();
        if state.generation != mine || !state.asked.insert(block) || !state.reading_soon.insert(server.to_owned()) {
            return;
        }
        drop(state);
        let (shared, rex, server) = (self.clone(), rex.clone(), server.to_owned());
        std::thread::spawn(move || {
            if shared.pause(mine, 2.0) {
                shared.lock().reading_soon.remove(&server);
                shared.read(&rex, &server, mine, false);
            }
        });
    }

    /// A snapshot, with the events that arrive while it runs applied after it. The stream may not have subscribed yet
    /// during the first one, so with `again` a second read 3 s later catches a change that fell in between.
    fn read(self: &Arc<Self>, rex: &Rex, server: &str, mine: u64, again: bool) {
        let read = {
            let mut state = self.lock();
            if state.generation != mine || !state.watching.starts.contains_key(server) {
                return;
            }
            state.pending.insert(server.to_owned(), Vec::new()); // what an older snapshot had buffered is in this one
            // this snapshot makes a refresh under way out of date: it runs again after it
            let active: Vec<SessionKey> = state.refreshing.keys().filter(|key| key.0 == server).cloned().collect();
            state.pending_views.extend(active);
            let read = state.reading.entry(server.to_owned()).or_default();
            *read += 1;
            *read
        };
        let (shared, rex, server) = (self.clone(), rex.clone(), server.to_owned());
        std::thread::spawn(move || {
            let snapshot = rex.snapshot(&server);
            let after = shared.change(mine, |state| {
                if state.reading.get(&server) != Some(&read) || !state.watching.starts.contains_key(&server) {
                    return None;
                }
                if let Some((agents, places)) = snapshot {
                    // replaced, not added to: closed panes go, renamed ones are renamed
                    state.places.insert(server.clone(), places);
                    let before = state.found.remove(&server).unwrap_or_default();
                    let kept = |agent: Agent| {
                        let old = before.iter().find(|b| b.id == agent.id);
                        state.named(agent.keeping_wait(old))
                    };
                    let agents = agents.into_iter().map(kept).collect();
                    state.found.insert(server.clone(), agents);
                } else if !state.streams.contains_key(&server) {
                    state.found.remove(&server); // the server is gone; with its stream up, one failed read is nothing
                }
                let later = state.pending.remove(&server).unwrap_or_default();
                let unplaced: Vec<String> = later
                    .into_iter()
                    .filter_map(|(block, agent)| state.apply(&server, block.clone(), agent).unplaced.then_some(block))
                    .collect();
                let moved: Vec<SessionKey> =
                    state.pending_views.iter().filter(|key| key.0 == server).cloned().collect();
                state.pending_views.retain(|key| key.0 != server);
                Some((unplaced, moved, state.found.get(&server).cloned().unwrap_or_default()))
            });
            let Some(Some((unplaced, moved, agents))) = after else { return };
            shared.read_own(&rex, &server, agents, mine);
            for block in unplaced {
                shared.read_soon(&rex, &server, block, mine);
            }
            for (_, session) in moved {
                shared.refresh_places_soon(&rex, &server, &session, mine);
            }
            if again && shared.pause(mine, 3.0) {
                shared.read(&rex, &server, mine, false);
            }
        });
    }

    /// Rex sends `session_view_changed` when a pane moves, swaps or is renamed (and on focus changes). At most one lookup
    /// runs for a session, half a second after the event; events that arrive during it bring one more after it, so the
    /// final change is applied without overlapping remote reads.
    fn refresh_places_soon(self: &Arc<Self>, rex: &Rex, server: &str, session: &str, mine: u64) {
        let key = (server.to_owned(), session.to_owned());
        let mut state = self.lock();
        if state.generation != mine {
            return;
        }
        if state.pending.contains_key(server) {
            state.pending_views.insert(key);
            return;
        }
        if state.refreshing.contains_key(&key) {
            state.dirty.insert(key);
            return;
        }
        state.refreshes += 1;
        let number = state.refreshes;
        state.refreshing.insert(key.clone(), number);
        drop(state);
        let (shared, rex) = (self.clone(), rex.clone());
        std::thread::spawn(move || while shared.pause(mine, 0.5) && shared.refresh_places(&rex, &key, number, mine) {});
    }

    /// One lookup of where a session's panes are. Whether another is needed.
    fn refresh_places(&self, rex: &Rex, key: &SessionKey, number: u64, mine: u64) -> bool {
        let (server, session) = key;
        let read = {
            let mut state = self.lock();
            // no longer this refresh's: the reading stopped, or the host was let go
            if state.generation != mine || state.refreshing.get(key) != Some(&number) {
                return false;
            }
            state.dirty.remove(key);
            if state.pending.contains_key(server) {
                state.pending_views.insert(key.clone());
                state.refreshing.remove(key);
                return false;
            }
            state.reading.get(server).copied()
        };
        let fresh = rex.session_places(session, server);
        let again = self.change(mine, |state| {
            if state.refreshing.get(key) != Some(&number) {
                return false;
            }
            // a snapshot that started during this lookup queued the session, to be looked up again after it
            if let Some(fresh) = fresh
                && state.reading.get(server).copied() == read
                && !state.pending.contains_key(server)
            {
                for agent in state.found.get_mut(server).into_iter().flatten() {
                    if let Some(place) = fresh.get(&agent.id).cloned() {
                        (agent.session, agent.window) = (place.session, place.window);
                    }
                }
                let panes: Vec<String> = fresh.keys().cloned().collect();
                let places = state.places.entry(server.clone()).or_default();
                places.retain(|_, place| place.session != *session);
                places.extend(fresh);
                for block in panes {
                    state.rename(server, &block);
                }
            }
            let again = state.dirty.remove(key);
            if !again {
                state.refreshing.remove(key);
            }
            again
        });
        again == Some(true)
    }
}

/// How long to wait before the start after next: 2 s once a stream has run for a minute, else twice as long as last time,
/// up to a minute.
fn next_retry(retry: f64, lived: f64) -> f64 {
    if lived > 60.0 { 2.0 } else { (retry * 2.0).min(60.0) }
}

#[cfg(test)]
mod tests {
    use super::super::App;
    use super::*;

    #[test]
    fn a_start_from_before_a_host_was_let_go_no_longer_counts() {
        let mut watching = WatchedServers::default();
        let (local, first) = (watching.watch(""), watching.watch("studio"));
        assert!(watching.is_current("studio", first) && watching.is_current("", local));
        watching.starts.remove("studio");
        assert!(!watching.is_current("studio", first));
        let second = watching.watch("studio");
        assert!(second != first && !watching.is_current("studio", first) && watching.is_current("studio", second));
        assert!(watching.is_current("", local), "the other servers' starts stay as they were");
        let mut state = State { watching, ..State::default() };
        state.stop();
        assert!(state.watching.starts.is_empty() && state.watching.watch("studio") > second);
    }

    #[test]
    fn a_stream_that_keeps_ending_starts_again_more_slowly() {
        assert_eq!([next_retry(2.0, 0.0), next_retry(32.0, 5.0), next_retry(60.0, 59.0)], [4.0, 60.0, 60.0]);
        assert_eq!(next_retry(60.0, 61.0), 2.0);
    }

    #[test]
    fn the_same_pane_under_two_names_is_listed_once() {
        let mut state = State::default();
        for server in ["studio", ""] {
            state.apply(server, "b1".into(), Some(Agent::new("b1", App::Codex)));
        }
        let agents = state.all_agents();
        assert_eq!((agents.len(), agents[0].host.as_str()), (1, ""), "this PC's own is kept");
    }

    #[test]
    fn a_title_counts_only_for_the_process_that_set_it() {
        let mut state = State::default();
        let agent = |pid| Some(Agent { pid: Some(pid), ..Agent::new("b1", App::Claude) });
        let name = |state: &State| state.all_agents()[0].label.clone();
        assert!(state.apply("", "b1".into(), agent(7)).own.is_some(), "a new agent's own words are to be read");
        state.retitle("", "b1", "✳ fix-tests".into(), Some(7));
        assert_eq!(name(&state), "fix-tests");
        assert!(state.apply("", "b1".into(), agent(7)).own.is_none(), "the same agent, read before");
        assert_eq!(name(&state), "fix-tests", "a new report keeps the name");
        for other in [Some(8), None] {
            state.retitle("", "b1", "someone@desk:~".into(), other);
            assert_eq!(name(&state), "fix-tests", "another program's");
        }

        assert!(state.apply("", "b1".into(), agent(9)).own.is_some(), "another agent in the same pane");
        assert_eq!(name(&state), "", "the last one's name isn't this one's");
        state.retitle("", "b1", "late".into(), Some(7));
        assert_eq!(name(&state), "");
        state.retitle("", "b1", "water-plants".into(), Some(9));
        assert_eq!(name(&state), "water-plants");

        state.apply("", "b1".into(), None);
        assert!(state.own.is_empty(), "gone with its agent");
        state.retitle("", "b1", "late".into(), Some(9));
        assert!(state.own.is_empty() && state.all_agents().is_empty());
    }

    #[test]
    fn stand_ins_come_and_go_with_who_wants_them() {
        let told = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let rex = RexAgents::with(Box::new(|| None));
        let count = told.clone();
        rex.on_change(move || {
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
        rex.simulate(Some("codex blocked question 3, grok".into()));
        assert!(rex.agents().is_empty(), "nobody wants them yet");
        rex.want(true, "rail");
        rex.want(true, "break");
        rex.want(false, "rail");
        assert_eq!(rex.agents().len(), 2, "the break still wants them");
        rex.simulate(Some("codex".into()));
        assert_eq!(rex.agents().len(), 1);
        rex.want(false, "break");
        assert!(rex.agents().is_empty());
        assert_eq!(told.load(std::sync::atomic::Ordering::Relaxed), 3);
    }

    /// The whole reader against a stand-in for the `rex` command. Pulse ends a stream without warning, so no stand-in
    /// leaves a long sleep behind.
    #[cfg(unix)]
    mod with_a_script {
        use super::*;
        use crate::agents::rex::tests::script;
        use crate::storage::tests::TempDir;

        struct Stage {
            dir: TempDir,
            rex: RexAgents,
        }

        const VIEW_CHANGED: &str = r#"echo '{"type":"session_event","payload":{"session_id":"session:s1","event":{"type":"session_view_changed","payload":{"revision":6}}}}'"#;
        const STATUS: &str =
            r#"echo '{"records":[{"app":"claude-code","state":"blocked","kind":"question","msg":"Ready?"}]}'"#;

        impl Stage {
            /// `cases`: the script's answers, each a pattern of the arguments and what is run for it. `$here` is the
            /// folder and `hold FILE` waits until a file is there.
            fn new(tag: &str, cases: &[(&str, &str)]) -> Stage {
                let dir = TempDir::new(tag);
                let mut text = "#!/bin/sh\nhere=\"$(dirname \"$0\")\"\n\
                                hold() { while [ ! -e \"$here/$1\" ]; do sleep 0.05; done; }\n\
                                stay() { while :; do sleep 0.2; done; }\ncase \"$*\" in\n"
                    .to_owned();
                for (pattern, run) in cases {
                    text += &format!("*\"{pattern}\"*)\n{run}\n;;\n");
                }
                text += "*\"hosts list\"*) echo '{\"hosts\":[]}' ;;\n\
                         *\"session.list\"*) echo '{\"sessions\":[{\"session_id\":\"session:s1\"}]}' ;;\nesac\n";
                let path = dir.0.join("rex");
                script(&dir, &text);
                let rex = RexAgents::with(Box::new(move || Some(path.clone())));
                Stage { dir, rex }
            }

            fn write(&self, name: &str, text: &str) {
                std::fs::write(self.dir.0.join(name), text).unwrap();
            }

            fn pane(&self, name: &str, label: &str, window: &str) {
                self.write(
                    name,
                    &format!(
                        r#"{{"blocks":[{{"block_id":"block:b1","label":"{label}","flavor":"com.superlogical.terminal.shell","window_id":"{window}"}}]}}"#
                    ),
                );
            }

            fn is(&self, name: &str) -> bool {
                self.dir.0.join(name).exists()
            }

            fn lines(&self, name: &str) -> Vec<String> {
                let text = std::fs::read_to_string(self.dir.0.join(name)).unwrap_or_default();
                text.lines().map(str::to_owned).collect()
            }

            fn placed(&self, label: &str, window: &str) -> bool {
                self.rex.agents().first().is_some_and(|a| a.label == label && a.window == window)
            }
        }

        fn wait(seconds: f64, done: impl Fn() -> bool) -> bool {
            let end = Instant::now() + Duration::from_secs_f64(seconds);
            while Instant::now() < end && !done() {
                std::thread::sleep(Duration::from_millis(20));
            }
            done()
        }

        fn sleep(seconds: f64) {
            std::thread::sleep(Duration::from_secs_f64(seconds));
        }

        fn working(block: &str) -> String {
            format!(
                r#"{{"type":"session_event","payload":{{"session_id":"session:s9","event":{{"type":"block_event","payload":{{"block_id":"{block}","name":"program_status_changed","payload":{{"id":"","record":{{"state":"working","app":"codex"}}}}}}}}}}}}"#
            )
        }

        fn names(rex: &RexAgents) -> Vec<String> {
            rex.agents().into_iter().map(|a| a.id).collect()
        }

        #[test]
        fn a_quiet_server_does_not_hold_up_anothers_events() {
            // this PC's stream says nothing at all; the host's lines come together, and one in two parts
            let stage = Stage::new(
                "reader-quiet",
                &[
                    (
                        "-S studio events",
                        "cat \"$here/one\"\nhold more\nprintf '%s' \"$(cat \"$here/two-a\")\"\nsleep 0.3\ncat \"$here/two-b\"\nstay",
                    ),
                    ("events", "stay"),
                    ("hosts list", "echo '{\"hosts\":[{\"host\":{\"label\":\"studio\"}}]}'"),
                    ("session.list", "echo '{\"sessions\":[]}'"),
                ],
            );
            stage.write("one", &format!("{}\n{}\n", working("block:a"), working("block:b")));
            let line = working("block:c");
            stage.write("two-a", &line[..40]);
            stage.write("two-b", &format!("{}\n", &line[40..]));
            stage.rex.want(true, "check");
            assert!(wait(10.0, || names(&stage.rex) == ["block:a", "block:b"]), "{:?}", names(&stage.rex));
            sleep(3.5); // past the second read, which finds no panes: these came from the stream alone
            stage.write("more", "");
            assert!(wait(5.0, || names(&stage.rex).contains(&"block:c".to_owned())), "{:?}", names(&stage.rex));
            stage.rex.want(false, "check");
            assert!(stage.rex.agents().is_empty());
        }

        #[test]
        fn a_host_removed_from_the_list_takes_its_agents_with_it() {
            let stage = Stage::new(
                "reader-hosts",
                &[
                    ("-S studio events", "cat \"$here/first-line\"\nstay"),
                    ("events", "hold changed\necho '{\"type\":\"hosts_changed\"}'\nstay"),
                    ("hosts list", "cat \"$here/hosts.json\""),
                    ("session.list", "echo '{\"sessions\":[]}'"),
                ],
            );
            stage.write("hosts.json", r#"{"hosts":[{"host":{"label":"studio"}}]}"#);
            stage.write("first-line", &format!("{}\n", working("block:early")));
            stage.rex.want(true, "check");
            assert!(wait(10.0, || names(&stage.rex) == ["block:early"]), "a followed host's line is applied");
            let shared = &stage.rex.shared;
            let (mine, start) = {
                let state = shared.lock();
                (state.generation, state.watching.starts["studio"])
            };
            stage.write("hosts.json", r#"{"hosts":[]}"#);
            stage.write("changed", "");
            assert!(wait(10.0, || !shared.lock().watching.starts.contains_key("studio")), "the host is let go");
            assert!(!shared.lock().streams.contains_key("studio") && names(&stage.rex).is_empty());
            // a line its stream still had on the way
            let rex = Rex::new(stage.dir.0.join("rex"));
            shared.heard(&rex, "studio", start, mine, &working("block:late"));
            assert!(names(&stage.rex).is_empty(), "a line from a removed host put its agent back");
        }

        #[test]
        fn a_stream_that_ends_starts_again() {
            let stage = Stage::new("reader-again", &[("events", "echo x >> \"$here/starts\"")]);
            stage.rex.want(true, "check");
            assert!(wait(6.0, || stage.lines("starts").len() >= 2), "{:?}", stage.lines("starts"));
        }

        /// The answers for one pane whose status is counted in `status.log`.
        fn counted() -> String {
            format!("echo status >> \"$here/status.log\"\n{STATUS}")
        }

        #[test]
        fn a_moved_pane_gets_its_new_tab_without_another_snapshot() {
            let (events, status) = (format!("hold moved\n{VIEW_CHANGED}\nstay"), counted());
            let blocks = "cat \"$here/blocks.json\"";
            let stage = Stage::new(
                "reader-moved",
                &[("events", &events), ("block ls -s session:s1", blocks), ("program_status", &status)],
            );
            stage.pane("blocks.json", "old", "window:w1");
            stage.rex.want(true, "check");
            let both = || stage.lines("status.log").len() >= 2 && stage.placed("old", "window:w1");
            assert!(wait(10.0, both), "both startup snapshots: {:?}", stage.rex.agents());
            stage.pane("blocks.json", "moved", "window:w2");
            stage.write("moved", "");
            assert!(wait(5.0, || stage.placed("moved", "window:w2")), "{:?}", stage.rex.agents());
            assert_eq!(stage.lines("status.log").len(), 2, "no other snapshot");
        }

        /// A `title_changed` line, printed for the process `pid`.
        fn title_changed(title: &str, pid: u32) -> String {
            format!(
                r#"echo '{{"type":"session_event","payload":{{"session_id":"session:s1","event":{{"type":"block_event","payload":{{"block_id":"block:b1","name":"title_changed","payload":{{"title":"{title}","owner":{{"pid":{pid}}}}}}}}}}}}}'"#
            )
        }

        #[test]
        fn an_agent_goes_by_its_sessions_name_and_folder_until_its_pane_has_a_name() {
            let (second, other) = (title_changed("second name", 7), title_changed("someone@desk:~", 8));
            let events = format!("hold renamed\n{second}\n{other}\nhold labelled\n{VIEW_CHANGED}\nstay");
            let status = r#"echo '{"records":[{"app":"claude-code","state":"working","owner":{"pid":7}}]}'"#;
            let process = "echo read >> \"$here/process.log\"\n\
                           echo '{\"home\":\"/home/sam\",\"foreground\":{\"pid\":9,\"cwd\":\"/tmp\"},\"child\":null,\
                           \"ancestors\":[{\"pid\":7,\"cwd\":\"/home/sam/work/site\"}]}'";
            let stage = Stage::new(
                "reader-names",
                &[
                    ("events", &events),
                    ("block ls -s session:s1", "cat \"$here/blocks.json\""),
                    ("program_status", status),
                    ("block:b1 title", r#"echo '{"title":"first name","owner":{"pid":7}}'"#),
                    ("block:b1 process", process),
                ],
            );
            stage.pane("blocks.json", "shell", "window:w1");
            let named = |label: &str| {
                stage.rex.agents().first().is_some_and(|a| a.label == label && a.folder == "site" && a.pid == Some(7))
            };
            stage.rex.want(true, "check");
            // both startup reads done, so only the event can bring the second name
            let both = || stage.lines("process.log").len() >= 2 && named("first name");
            assert!(wait(10.0, both), "the session's own name and folder, not \"shell\": {:?}", stage.rex.agents());
            sleep(0.5);
            stage.write("renamed", "");
            assert!(wait(3.0, || named("second name")), "from Rex's event: {:?}", stage.rex.agents());
            sleep(0.5);
            assert!(named("second name"), "another program's title isn't the agent's: {:?}", stage.rex.agents());
            assert_eq!(stage.lines("process.log").len(), 2, "no other read");
            stage.pane("blocks.json", "mine", "window:w1");
            stage.write("labelled", "");
            assert!(wait(5.0, || named("mine")), "the pane's own name wins: {:?}", stage.rex.agents());
        }

        #[test]
        fn what_an_agent_says_of_itself_is_read_from_its_own_process() {
            let title = r#"echo '{"title":"✳ fix-tests","owner":{"pid":'"$(cat "$here/owner")"'}}'"#;
            let process = "cat \"$here/process.json\"";
            let stage = Stage::new("reader-own", &[("block:b1 title", title), ("block:b1 process", process)]);
            let rex = Rex::new(stage.dir.0.join("rex"));
            let agent = Agent { pid: Some(7), session: "session:s1".into(), ..Agent::new("block:b1", App::Claude) };
            let old = Own { title: "before".into(), folder: "garden".into(), pid: Some(7) };
            let read = |owner: &str, process: &str| {
                stage.write("owner", owner);
                stage.write("process.json", process);
                let own = rex.own(&agent, old.clone());
                (own.title, own.folder)
            };
            let own = |title: &str, folder: &str| (title.to_owned(), folder.to_owned());
            let at = |cwd: &str| format!(r#"{{"home":"C:\\Users\\sam","child":{{"pid":7,"cwd":"{cwd}"}}}}"#);
            assert_eq!(read("7", &at(r"C:\\Users\\sam\\work\\site\\")), own("✳ fix-tests", "site"));
            assert_eq!(read("7", &at(r"C:\\Users\\sam")), own("✳ fix-tests", "~"));
            assert_eq!(read("7", &at("/")), own("✳ fix-tests", "/"));
            assert_eq!(read("8", r#"{"foreground":{"pid":8,"cwd":"/tmp"}}"#), own("before", "garden"), "another's");
            assert_eq!(read("7", "not json"), own("✳ fix-tests", "garden"), "what can't be read stays");
        }

        #[test]
        fn a_layout_change_during_a_snapshot_is_read_after_it() {
            let events = format!("hold moved\n{VIEW_CHANGED}\nstay");
            let status = format!("echo status >> \"$here/status.log\"\nhold release-status\n{STATUS}");
            let blocks = "if [ -e \"$here/release-status\" ]; then echo after; else echo before; fi >> \"$here/ls.log\"\n\
                          cat \"$here/blocks.json\"\ntouch \"$here/ls-done\"";
            let stage = Stage::new(
                "reader-race",
                &[("events", &events), ("block ls -s session:s1", blocks), ("program_status", &status)],
            );
            stage.pane("blocks.json", "old", "window:w1");
            stage.rex.want(true, "check");
            assert!(wait(10.0, || stage.is("ls-done") && stage.lines("status.log").len() == 1));
            stage.pane("blocks.json", "moved", "window:w2");
            stage.write("moved", "");
            sleep(0.9);
            assert_eq!(stage.lines("ls.log"), ["before"], "the lookup waits for the snapshot");
            stage.write("release-status", "");
            assert!(wait(2.5, || stage.placed("moved", "window:w2")), "{:?}", stage.rex.agents());
            assert_eq!(stage.lines("ls.log"), ["before", "after"]);
            assert_eq!(stage.lines("status.log").len(), 1, "not from the second snapshot");
        }

        #[test]
        fn a_layout_change_survives_a_snapshot_that_fails() {
            let (events, status) = (format!("hold moved\n{VIEW_CHANGED}\nstay"), counted());
            let sessions = "if [ -e \"$here/fail-session-list\" ]; then touch \"$here/failed\"; exit 1; fi\n\
                            echo '{\"sessions\":[{\"session_id\":\"session:s1\"}]}'";
            let blocks = "if [ -e \"$here/hold-ls\" ] && [ ! -e \"$here/hold-used\" ]; then\n\
                          touch \"$here/hold-used\" \"$here/ls-started\"\nhold release-ls\nfi\ncat \"$here/blocks.json\"";
            let stage = Stage::new(
                "reader-failed",
                &[
                    ("events", &events),
                    ("session.list", sessions),
                    ("block ls -s session:s1", blocks),
                    ("program_status", &status),
                ],
            );
            stage.pane("blocks.json", "old", "window:w1");
            stage.rex.want(true, "check");
            assert!(wait(10.0, || stage.lines("status.log").len() == 1 && stage.placed("old", "window:w1")));
            stage.pane("blocks.json", "moved", "window:w2");
            for name in ["hold-ls", "fail-session-list", "moved"] {
                stage.write(name, "");
            }
            assert!(wait(5.0, || stage.is("ls-started")), "the lookup started and is held");
            assert!(wait(6.0, || stage.is("failed")), "the second snapshot failed");
            sleep(0.2);
            stage.write("release-ls", "");
            assert!(wait(5.0, || stage.placed("moved", "window:w2")), "{:?}", stage.rex.agents());
            assert_eq!(stage.lines("status.log").len(), 1);
        }

        #[test]
        fn layout_events_during_a_slow_lookup_bring_one_more() {
            let status = counted();
            let events = format!("hold ev1\n{VIEW_CHANGED}\nhold ev2\n{VIEW_CHANGED}\nsleep 0.6\n{VIEW_CHANGED}\nstay");
            let blocks = "mkdir \"$here/ls.active\" 2>/dev/null || echo overlap >> \"$here/overlap.log\"\n\
                          if [ -e \"$here/slow-once\" ] && [ ! -e \"$here/slow-used\" ]; then\n\
                          touch \"$here/slow-used\" \"$here/ls1-started\"\nhold release-ls1\ncat \"$here/mid.json\"\n\
                          else cat \"$here/blocks.json\"; fi\nrmdir \"$here/ls.active\" 2>/dev/null || true";
            let stage = Stage::new(
                "reader-coalesce",
                &[("events", &events), ("block ls -s session:s1", blocks), ("program_status", &status)],
            );
            stage.pane("blocks.json", "old", "window:w1");
            stage.pane("mid.json", "mid", "window:w2");
            stage.rex.want(true, "check");
            assert!(wait(10.0, || stage.lines("status.log").len() >= 2 && stage.placed("old", "window:w1")));
            stage.write("slow-once", "");
            stage.write("ev1", "");
            assert!(wait(5.0, || stage.is("ls1-started")), "the first lookup is under way");
            stage.pane("blocks.json", "final", "window:w3");
            stage.write("ev2", "");
            sleep(0.9);
            stage.write("release-ls1", "");
            assert!(wait(5.0, || stage.placed("final", "window:w3")), "{:?}", stage.rex.agents());
            assert!(!stage.is("overlap.log"), "lookups for one session never overlap");
            assert_eq!(stage.lines("status.log").len(), 2);
        }
    }
}
