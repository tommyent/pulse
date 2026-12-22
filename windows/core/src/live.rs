//! The real `UsageService`: refresh passes over the readers, saved readings and settings, near-limit alerts. Ported from
//! `AppState.refreshAll` and `ProviderFetches` on the Mac.

use crate::http::HttpClient;
use crate::model::{AccountPrefs, Health, ProviderId, UsageReport};
use crate::providers::{self, ProviderEnv, antigravity::AgyPause, web::WebSession};
use crate::report::{self, ReportOptions};
use crate::service::{Event, Listener, REFRESH_INTERVAL_SECS, UsageService};
use crate::snapshot::AccountSnapshot;
use crate::storage::{self, RunningGuard, SnapshotsLoad, State};
use crate::time::{LocalClock, SystemClock};
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

/// Past this a provider's fetch counts as failed and the pass goes on. The slowest honest failure on the Mac, Grok's CLI
/// path timing out at every step, takes about 109 s.
pub const PROVIDER_LIMIT: Duration = Duration::from_secs(120);

pub type FetchFn = Arc<dyn Fn(ProviderId, SystemTime) -> AccountSnapshot + Send + Sync>;
pub type MarkerFn = Arc<dyn Fn() -> Option<SystemTime> + Send + Sync>;

#[derive(Debug)]
pub enum OpenError {
    /// No `%LOCALAPPDATA%` (or home folder on a development build).
    NoDataDir,
    /// No home folder on Windows, or no `PULSE_PROVIDER_HOME` on a development build (see `ProviderEnv::from_system`).
    NoProviderHome,
    /// Another Pulse already runs for this user.
    AlreadyRunning,
    Io(std::io::Error),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoDataDir => write!(f, "Pulse can't find its data folder (%LOCALAPPDATA%)"),
            Self::AlreadyRunning => write!(f, "Pulse is already running"),
            Self::NoProviderHome if cfg!(windows) => write!(f, "Pulse can't find your user folder (%USERPROFILE%)"),
            Self::NoProviderHome => {
                write!(
                    f,
                    "A development build reads made-up sign-ins only: set PULSE_PROVIDER_HOME to a fixture folder"
                )
            }
            Self::Io(e) => write!(f, "Pulse can't use its data folder: {e}"),
        }
    }
}

impl std::error::Error for OpenError {}

pub struct LiveService {
    inner: Arc<Core>,
}

struct Core {
    dir: PathBuf,
    fetch: FetchFn,
    marker: MarkerFn,
    clock: Box<dyn LocalClock>,
    limit: Duration,
    /// False when state.json couldn't be read or kept aside: settings then stay in memory only.
    can_save: bool,
    state: Mutex<CoreState>,
    listener: Mutex<Option<Arc<Listener>>>,
    _running: RunningGuard,
}

struct CoreState {
    snapshots: [Option<AccountSnapshot>; 4],
    saved: State,
    agy: AgyPause,
    /// A fetch that hasn't ended, even after its pass gave up on it: not started again until it does.
    fetching: [bool; 4],
    /// A disconnect during this pass invalidates even a successful reply still on its way.
    forgotten: [bool; 4],
    refreshing: bool,
    again: bool,
    started: bool,
}

impl LiveService {
    /// The app's service: this machine's providers through `http` and the Connect sign-ins in `web`, files in
    /// `storage::data_dir()`. Holds the "Pulse is running" lock for its life.
    pub fn open(http: Arc<dyn HttpClient>, web: Arc<dyn WebSession>) -> Result<LiveService, OpenError> {
        let dir = storage::data_dir().ok_or(OpenError::NoDataDir)?;
        let env = ProviderEnv::from_system(http).ok_or(OpenError::NoProviderHome)?;
        let env = Arc::new(ProviderEnv { web, ..env });
        let fetch_env = env.clone();
        let fetch: FetchFn = Arc::new(move |id, now| match id {
            ProviderId::Claude => providers::claude::fetch(&fetch_env, now),
            ProviderId::Codex => providers::codex::fetch(&fetch_env, now),
            ProviderId::Grok => providers::grok::fetch(&fetch_env, now),
            ProviderId::Antigravity => providers::antigravity::fetch(&fetch_env, now),
        });
        let marker: MarkerFn = Arc::new(move || providers::antigravity::session_marker(&env));
        Self::with_parts(dir, fetch, marker, Box::new(SystemClock), PROVIDER_LIMIT)
    }

    /// Everything injected, for tests.
    pub fn with_parts(
        dir: PathBuf,
        fetch: FetchFn,
        marker: MarkerFn,
        clock: Box<dyn LocalClock>,
        limit: Duration,
    ) -> Result<LiveService, OpenError> {
        let running =
            RunningGuard::acquire(&dir, SystemTime::now()).map_err(OpenError::Io)?.ok_or(OpenError::AlreadyRunning)?;
        let (saved, can_save) = State::load_guarded(&dir.join("state.json"));
        let mut snapshots = match storage::load_snapshots(&dir.join("snapshots.json")) {
            SnapshotsLoad::Loaded(all) => *all,
            SnapshotsLoad::Missing | SnapshotsLoad::Unreadable(_) => Default::default(),
        };
        // The last run's readings show as stale until this run's first fetch lands, as on the Mac.
        for snap in snapshots.iter_mut().flatten().filter(|s| s.health == Health::Ok) {
            snap.health = Health::Stale;
        }
        let agy = AgyPause::restoring(saved.agy_hold, Instant::now(), marker());
        let state = CoreState {
            snapshots,
            saved,
            agy,
            fetching: [false; 4],
            forgotten: [false; 4],
            refreshing: false,
            again: false,
            started: false,
        };
        let inner = Core {
            dir,
            fetch,
            marker,
            clock,
            limit,
            can_save,
            state: Mutex::new(state),
            listener: Mutex::new(None),
            _running: running,
        };
        Ok(LiveService { inner: Arc::new(inner) })
    }
}

impl UsageService for LiveService {
    fn start(&self) {
        {
            let mut s = self.inner.lock();
            if s.started {
                return;
            }
            s.started = true;
        }
        let weak = Arc::downgrade(&self.inner);
        thread::spawn(move || {
            while let Some(core) = weak.upgrade() {
                Core::begin(&core, false);
                drop(core);
                thread::sleep(Duration::from_secs(REFRESH_INTERVAL_SECS));
            }
        });
    }

    fn report(&self, now: SystemTime) -> UsageReport {
        self.inner.report(now, false)
    }

    fn report_all(&self, now: SystemTime) -> UsageReport {
        self.inner.report(now, true)
    }

    fn refresh(&self) {
        Core::begin(&self.inner, true);
    }

    fn recheck(&self) {
        Core::begin(&self.inner, false);
    }

    fn forget(&self, id: ProviderId) {
        {
            let mut s = self.inner.lock();
            s.snapshots[id as usize] = None;
            s.forgotten[id as usize] = true;
            let _ = storage::save_snapshots(&self.inner.dir.join("snapshots.json"), &s.snapshots);
        }
        self.inner.emit(Event::ProviderUpdated(id));
    }

    fn prefs(&self) -> AccountPrefs {
        self.inner.lock().saved.prefs.clone()
    }

    fn set_prefs(&self, prefs: AccountPrefs) {
        let newly_enabled = {
            let mut s = self.inner.lock();
            let newly = prefs.enabled.iter().any(|id| !s.saved.prefs.enabled.contains(id));
            s.saved.prefs = prefs;
            self.inner.save_state(&s);
            newly
        };
        if newly_enabled {
            Core::begin(&self.inner, false); // an ordinary pass: a paused Antigravity stays paused
        }
    }

    fn set_listener(&self, listener: Listener) {
        *self.inner.listener.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(listener));
    }
}

impl Core {
    fn lock(&self) -> std::sync::MutexGuard<'_, CoreState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn emit(&self, event: Event) {
        let listener = self.listener.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(listener) = listener {
            listener(event);
        }
    }

    fn save_state(&self, s: &CoreState) {
        if self.can_save {
            let _ = s.saved.save(&self.dir.join("state.json"));
        }
    }

    fn report(&self, now: SystemTime, include_disabled: bool) -> UsageReport {
        let s = self.lock();
        let options = ReportOptions {
            prefs: &s.saved.prefs,
            pulse_running: true,
            launched_at: None,
            now,
            include_disabled,
            filter: None,
            clock: self.clock.as_ref(),
        };
        let mut report = report::build(Some(&s.snapshots), &options);
        // Before the first reading lands, each provider shows its empty ring, as the stub's FirstLaunch does.
        if s.snapshots.iter().all(Option::is_none) {
            let prefs = &s.saved.prefs;
            report.providers = prefs
                .order
                .iter()
                .filter(|id| include_disabled || prefs.is_enabled(**id))
                .map(|id| report::no_data(*id, prefs.is_enabled(*id)))
                .collect();
            report.notice = Some("Checking usage…".into());
        }
        report.refreshing = s.refreshing;
        report
    }

    /// Starts a pass on a worker thread, or queues one more after the pass running. A manual Refresh also clears
    /// Antigravity's pause.
    fn begin(core: &Arc<Core>, manual: bool) {
        {
            let mut s = core.lock();
            if manual {
                let refreshing = s.refreshing;
                s.agy.manual_refresh(refreshing);
                s.saved.agy_hold = s.agy.hold();
            }
            if s.refreshing {
                s.again = true;
                return;
            }
            s.refreshing = true;
        }
        let weak: Weak<Core> = Arc::downgrade(core);
        thread::spawn(move || {
            while let Some(core) = weak.upgrade() {
                core.pass();
                let mut s = core.lock();
                let again = std::mem::take(&mut s.again);
                s.refreshing = again;
                drop(s);
                core.emit(Event::RefreshFinished);
                if !again {
                    return;
                }
            }
        });
    }

    fn pass(self: &Arc<Self>) {
        let marker = (self.marker)();
        let ids: Vec<ProviderId> = {
            let mut s = self.lock();
            s.agy.pass_started(Instant::now(), marker);
            s.forgotten.fill(false);
            let paused = s.agy.paused;
            let wanted: Vec<ProviderId> = s
                .saved
                .prefs
                .order
                .iter()
                .copied()
                .filter(|id| s.saved.prefs.is_enabled(*id) && !(*id == ProviderId::Antigravity && paused))
                .collect();
            // A provider whose last fetch hasn't ended has nothing new: its snapshot already says it didn't answer.
            wanted.into_iter().filter(|id| !std::mem::replace(&mut s.fetching[*id as usize], true)).collect()
        };
        self.emit(Event::RefreshStarted);
        let (tx, rx) = mpsc::channel();
        for &id in &ids {
            let (core, tx) = (Arc::downgrade(self), tx.clone());
            let fetch = self.fetch.clone();
            thread::spawn(move || {
                let snap = fetch(id, SystemTime::now());
                if let Some(core) = core.upgrade() {
                    core.lock().fetching[id as usize] = false; // before the answer, so the next pass can fetch again
                }
                let _ = tx.send(snap); // a late answer goes nowhere
            });
        }
        drop(tx);
        let deadline = Instant::now() + self.limit;
        let mut waiting = ids;
        while !waiting.is_empty() {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(snap) => {
                    waiting.retain(|id| *id != snap.id);
                    self.apply(snap);
                }
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                    for id in std::mem::take(&mut waiting) {
                        self.apply(AccountSnapshot::no_answer(id, SystemTime::now()));
                    }
                }
            }
        }
    }

    /// One provider's result: kept with its history, or as stale numbers when it failed; saved at once so `pulse usage`
    /// matches the cards mid-refresh; near-limit steps announced.
    fn apply(&self, snap: AccountSnapshot) {
        let id = snap.id;
        let crossed = {
            let mut s = self.lock();
            if s.forgotten[id as usize] {
                return;
            }
            if id == ProviderId::Antigravity {
                s.agy.update(&snap, Instant::now(), (self.marker)());
                s.saved.agy_hold = s.agy.hold();
            }
            let old = s.snapshots[id as usize].take();
            let keep_stale = snap.windows.is_empty()
                && snap.health == Health::ProviderError
                && old.as_ref().is_some_and(|o| !o.windows.is_empty());
            let kept = match old {
                Some(old) if keep_stale => snap.stale_keeping(&old),
                old => snap.clone().keeping_history(old.as_ref()),
            };
            s.snapshots[id as usize] = Some(kept);
            let _ = storage::save_snapshots(&self.dir.join("snapshots.json"), &s.snapshots);
            let crossed = snap.newly_near_limit(&mut s.saved.limit_alerts, SystemTime::now());
            self.save_state(&s);
            crossed
        };
        self.emit(Event::ProviderUpdated(id));
        if !crossed.is_empty() {
            // The windows as the alert should name them, finished labels and all, at this moment.
            let ids: Vec<String> = crossed.into_iter().map(|w| w.id).collect();
            let all = self.report(SystemTime::now(), true);
            let windows = all
                .providers
                .into_iter()
                .filter(|p| p.id == id)
                .flat_map(|p| p.windows)
                .filter(|w| ids.contains(&w.id))
                .collect();
            self.emit(Event::NearLimit { provider: id, windows });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::{Source, UsageWindow};
    use crate::storage::tests::TempDir;
    use crate::time::{FixedClock, add_secs};
    use std::sync::atomic::{AtomicU32, Ordering};

    fn clock() -> Box<dyn LocalClock> {
        Box::new(FixedClock { offset_secs: 0, hour24: false })
    }

    fn reading(id: ProviderId, used: f64, now: SystemTime) -> AccountSnapshot {
        let mut s = AccountSnapshot::new(id, "Plan", Health::Ok, now, Source::Mock);
        s.windows = vec![UsageWindow::new("weekly_all", "Weekly", Some(used), Some(add_secs(now, 86_400.0)))];
        s
    }

    fn collect(service: &LiveService) -> mpsc::Receiver<Event> {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        service.set_listener(Box::new(move |e| {
            let _ = tx.lock().unwrap().send(e);
        }));
        rx
    }

    fn until_finished(rx: &mpsc::Receiver<Event>) -> Vec<Event> {
        let mut events = Vec::new();
        loop {
            let e = rx.recv_timeout(Duration::from_secs(10)).expect("a pass that finishes");
            if e == Event::RefreshFinished {
                return events;
            }
            events.push(e);
        }
    }

    fn no_marker() -> MarkerFn {
        Arc::new(|| None)
    }

    #[test]
    fn a_pass_saves_each_reading_and_announces_near_limits() {
        let dir = TempDir::new("live-pass");
        let fetch: FetchFn = Arc::new(|id, now| reading(id, if id == ProviderId::Codex { 99.0 } else { 40.0 }, now));
        let service = LiveService::with_parts(dir.0.clone(), fetch, no_marker(), clock(), PROVIDER_LIMIT).unwrap();
        let rx = collect(&service);
        service.refresh();
        let events = until_finished(&rx);
        assert_eq!(events.iter().filter(|e| matches!(e, Event::ProviderUpdated(_))).count(), 4);
        let near = events.iter().find_map(|e| match e {
            Event::NearLimit { provider: ProviderId::Codex, windows } => Some(windows.clone()),
            _ => None,
        });
        let near = near.expect("a near-limit event for Codex");
        assert_eq!((near.len(), near[0].id.as_str(), near[0].percent_used), (1, "weekly_all", Some(99.0)));
        assert!(
            near[0].reset_label.as_deref().is_some_and(|l| l.starts_with("Resets")),
            "the alert's text comes with it"
        );
        let report = service.report(SystemTime::now());
        assert!(report.providers.iter().all(|p| p.health == Health::Ok) && !report.refreshing);
        let state = State::load(&dir.0.join("state.json"));
        assert!(state.limit_alerts.contains_key("codex.weekly_all@99"), "remembered across launches");
        assert!(
            matches!(storage::load_snapshots(&dir.0.join("snapshots.json")), SnapshotsLoad::Loaded(all) if all.iter().all(Option::is_some))
        );
        assert!(matches!(storage::running_state(&dir.0), (true, Some(_))));
        service.refresh();
        let again = until_finished(&rx);
        assert!(!again.iter().any(|e| matches!(e, Event::NearLimit { .. })), "once per period");
    }

    #[test]
    fn a_failed_fetch_keeps_the_last_numbers_as_stale() {
        let dir = TempDir::new("live-stale");
        let fail = Arc::new(AtomicU32::new(0));
        let f = fail.clone();
        let fetch: FetchFn = Arc::new(move |id, now| {
            if f.load(Ordering::SeqCst) == 0 {
                reading(id, 30.0, now)
            } else {
                AccountSnapshot {
                    detail: Some("offline".into()),
                    ..AccountSnapshot::new(id, "", Health::ProviderError, now, Source::Mock)
                }
            }
        });
        let prefs = AccountPrefs { enabled: vec![ProviderId::Claude], ..AccountPrefs::default() };
        let service = LiveService::with_parts(dir.0.clone(), fetch, no_marker(), clock(), PROVIDER_LIMIT).unwrap();
        service.set_prefs(prefs);
        let rx = collect(&service);
        service.refresh();
        until_finished(&rx);
        fail.store(1, Ordering::SeqCst);
        service.refresh();
        until_finished(&rx);
        let p = &service.report(SystemTime::now()).providers[0];
        assert_eq!((p.health, p.windows[0].percent_used), (Health::Stale, Some(30.0)));
        assert!(p.health_message.as_deref().is_some_and(|m| m.ends_with(". offline")));
    }

    #[test]
    fn a_disconnected_accounts_numbers_dont_come_back_as_stale() {
        let dir = TempDir::new("live-forget");
        let calls = AtomicU32::new(0);
        let fetch: FetchFn = Arc::new(move |id, now| {
            if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                return AccountSnapshot { source: Source::OfficialUsagePage, ..reading(id, 30.0, now) };
            }
            AccountSnapshot::new(id, "", Health::ProviderError, now, Source::OfficialProtocol)
        });
        let service = LiveService::with_parts(dir.0.clone(), fetch, no_marker(), clock(), PROVIDER_LIMIT).unwrap();
        service.set_prefs(AccountPrefs { enabled: vec![ProviderId::Claude], ..AccountPrefs::default() });
        let rx = collect(&service);
        service.refresh();
        until_finished(&rx);
        assert!(service.report(SystemTime::now()).providers[0].web_session);
        service.forget(ProviderId::Claude);
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)), Ok(Event::ProviderUpdated(ProviderId::Claude)));
        assert!(
            matches!(storage::load_snapshots(&dir.0.join("snapshots.json")), SnapshotsLoad::Loaded(all) if all[0].is_none())
        );
        service.recheck();
        until_finished(&rx);
        let p = &service.report(SystemTime::now()).providers[0];
        assert_eq!((p.health, p.windows.len(), p.web_session), (Health::ProviderError, 0, false));
    }

    #[test]
    fn disconnect_discards_a_reading_already_under_way() {
        let dir = TempDir::new("live-disconnect");
        let gate = Arc::new(std::sync::Barrier::new(2));
        let release = gate.clone();
        let fetch: FetchFn = Arc::new(move |id, now| {
            release.wait();
            AccountSnapshot { source: Source::OfficialUsagePage, ..reading(id, 99.0, now) }
        });
        let service = LiveService::with_parts(dir.0.clone(), fetch, no_marker(), clock(), PROVIDER_LIMIT).unwrap();
        service.set_prefs(AccountPrefs { enabled: vec![ProviderId::Claude], ..AccountPrefs::default() });
        let rx = collect(&service);
        service.refresh();
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)), Ok(Event::RefreshStarted));
        service.forget(ProviderId::Claude);
        gate.wait();
        assert_eq!(until_finished(&rx), [Event::ProviderUpdated(ProviderId::Claude)]);
        assert!(service.report(SystemTime::now()).providers[0].windows.is_empty());
    }

    #[test]
    fn a_sign_in_elsewhere_doesnt_wake_a_paused_antigravity() {
        let dir = TempDir::new("live-recheck");
        let fetch: FetchFn =
            Arc::new(|id, now| AccountSnapshot::new(id, "", Health::NeedsAuth, now, Source::CliStatus));
        let service = LiveService::with_parts(dir.0.clone(), fetch, no_marker(), clock(), PROVIDER_LIMIT).unwrap();
        let rx = collect(&service);
        service.refresh();
        until_finished(&rx);
        service.recheck();
        let events = until_finished(&rx);
        assert!(events.contains(&Event::ProviderUpdated(ProviderId::Claude)));
        assert!(!events.contains(&Event::ProviderUpdated(ProviderId::Antigravity)), "it was signed out");
        service.refresh();
        assert!(until_finished(&rx).contains(&Event::ProviderUpdated(ProviderId::Antigravity)));
    }

    #[test]
    fn a_provider_that_overstays_counts_as_not_answering_and_isnt_started_twice() {
        let dir = TempDir::new("live-slow");
        let (started, first_fetch) = mpsc::channel();
        let (release, held) = mpsc::channel::<()>();
        let held = Mutex::new(held);
        let fetch: FetchFn = Arc::new(move |id, now| {
            let _ = started.send(());
            let _ = held.lock().unwrap().recv();
            reading(id, 10.0, now)
        });
        let service = LiveService::with_parts(dir.0.clone(), fetch, no_marker(), clock(), Duration::ZERO).unwrap();
        let prefs = AccountPrefs { enabled: vec![ProviderId::Grok], ..AccountPrefs::default() };
        service.set_prefs(prefs);
        let rx = collect(&service);
        service.refresh();
        first_fetch.recv_timeout(Duration::from_secs(10)).expect("Grok's first fetch starts");
        until_finished(&rx);
        let p = &service.report(SystemTime::now()).providers[0];
        assert_eq!((p.health, p.health_message.as_deref()), (Health::ProviderError, Some("Grok didn't answer")));
        service.refresh();
        let events = until_finished(&rx);
        // A duplicate fetch would time out and publish another Grok update, even if its thread has not started yet.
        assert!(
            !events.contains(&Event::ProviderUpdated(ProviderId::Grok)),
            "Grok retried while its first fetch was held"
        );
        drop(release);
    }

    #[test]
    fn one_app_at_a_time_and_prefs_persist() {
        let dir = TempDir::new("live-once");
        let fetch: FetchFn = Arc::new(|id, now| reading(id, 1.0, now));
        let first =
            LiveService::with_parts(dir.0.clone(), fetch.clone(), no_marker(), clock(), PROVIDER_LIMIT).unwrap();
        assert!(matches!(
            LiveService::with_parts(dir.0.clone(), fetch.clone(), no_marker(), clock(), PROVIDER_LIMIT),
            Err(OpenError::AlreadyRunning)
        ));
        let mut prefs = first.prefs();
        prefs.enabled.retain(|id| *id != ProviderId::Grok);
        first.set_prefs(prefs.clone());
        drop(first);
        let second = LiveService::with_parts(dir.0.clone(), fetch, no_marker(), clock(), PROVIDER_LIMIT).unwrap();
        assert_eq!(second.prefs(), prefs);
        assert_eq!(second.report(SystemTime::now()).notice.as_deref(), Some("Checking usage…"));
        let all = second.report_all(SystemTime::now());
        assert_eq!(all.providers.len(), 4, "Settings sees the disabled provider too");
        assert!(!all.providers.iter().find(|p| p.id == ProviderId::Grok).unwrap().enabled);
    }

    #[test]
    fn enabling_a_provider_fetches_it_with_an_ordinary_pass() {
        let dir = TempDir::new("live-enable");
        let fetch: FetchFn = Arc::new(|id, now| reading(id, 5.0, now));
        let service = LiveService::with_parts(dir.0.clone(), fetch, no_marker(), clock(), PROVIDER_LIMIT).unwrap();
        let rx = collect(&service);
        let off = AccountPrefs { enabled: vec![ProviderId::Claude], ..AccountPrefs::default() };
        service.set_prefs(off.clone());
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err(), "switching off fetches nothing");
        service.set_prefs(AccountPrefs { enabled: vec![ProviderId::Claude, ProviderId::Codex], ..off });
        let events = until_finished(&rx);
        assert!(events.contains(&Event::ProviderUpdated(ProviderId::Codex)));
    }

    #[test]
    fn last_runs_readings_are_stale_until_a_fetch_lands() {
        let dir = TempDir::new("live-relaunch");
        let fetch: FetchFn = Arc::new(|id, now| reading(id, 5.0, now));
        let first =
            LiveService::with_parts(dir.0.clone(), fetch.clone(), no_marker(), clock(), PROVIDER_LIMIT).unwrap();
        let rx = collect(&first);
        first.refresh();
        until_finished(&rx);
        drop(first);
        // The pass thread lets go of the service just after its last event.
        let deadline = Instant::now() + Duration::from_secs(2);
        let second = loop {
            match LiveService::with_parts(dir.0.clone(), fetch.clone(), no_marker(), clock(), PROVIDER_LIMIT) {
                Err(OpenError::AlreadyRunning) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
                other => break other.unwrap(),
            }
        };
        let report = second.report(SystemTime::now());
        assert!(report.providers.iter().all(|p| p.health == Health::Stale && p.windows[0].percent_used == Some(5.0)));
    }
}
