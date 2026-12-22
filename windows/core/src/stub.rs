//! Made-up data behind the real `UsageService` interface, so the UI can be built and tested without sign-ins or the
//! network. Nothing here reads a file, a credential or the network. Labels come from the same code as the real core's,
//! in this machine's local time.

use crate::labels::age_label;
use crate::model::{AccountPrefs, Health, Provider, ProviderId, UsageReport, Window, WindowKind};
use crate::rings::rings;
use crate::service::{Event, Listener, REFRESH_INTERVAL_SECS, UsageService};
use crate::time::{self, SystemClock};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, SystemTime};

/// A set of made-up readings covering one kind of situation the UI has to draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scenario {
    /// Everyone signed in with ordinary numbers: Claude's per-model cap, Grok's product shares, Antigravity's two pools.
    Typical,
    /// Every kind of trouble: a sign-in needed, a client missing, a failed refresh keeping stale numbers, an error.
    Trouble,
    /// Limits at 98–100%, a spent week, a forecast, a reset that passed since the reading.
    NearLimit,
    /// Typical readings at launch, then a near-limit reading after the UI has had time to open.
    NearLimitDelayed,
    /// Nothing saved yet.
    FirstLaunch,
}

impl Scenario {
    pub const ALL: [Scenario; 5] =
        [Self::Typical, Self::Trouble, Self::NearLimit, Self::NearLimitDelayed, Self::FirstLaunch];

    /// `typical`, `trouble`, `near-limit`, `near-limit-delayed`, or `first-launch` (for `PULSE_STUB`).
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Typical => "typical",
            Self::Trouble => "trouble",
            Self::NearLimit => "near-limit",
            Self::NearLimitDelayed => "near-limit-delayed",
            Self::FirstLaunch => "first-launch",
        }
    }
}

pub struct StubService {
    inner: Arc<Inner>,
}

struct Inner {
    delay: Duration,
    state: Mutex<State>,
    listener: Mutex<Option<Arc<Listener>>>,
}

struct State {
    scenario: Scenario,
    prefs: AccountPrefs,
    /// When each provider's made-up reading was taken; `None` until the first pass in `FirstLaunch`.
    fetched: [Option<SystemTime>; 4],
    refreshing: bool,
    again: bool,
    started: bool,
}

impl StubService {
    /// `delay` is how long each provider's made-up fetch takes during a pass (about a second looks real; tests use zero).
    pub fn new(scenario: Scenario, delay: Duration) -> Self {
        let now = SystemTime::now();
        let fetched =
            if scenario == Scenario::FirstLaunch { [None; 4] } else { [Some(now - Duration::from_secs(60)); 4] };
        let state = State {
            scenario,
            prefs: AccountPrefs::default(),
            fetched,
            refreshing: false,
            again: false,
            started: false,
        };
        Self { inner: Arc::new(Inner { delay, state: Mutex::new(state), listener: Mutex::new(None) }) }
    }

    /// Switches the made-up data at once (a debug menu in the UI); takes effect at the next `report`.
    pub fn set_scenario(&self, scenario: Scenario) {
        let mut s = self.inner.state.lock().unwrap();
        s.scenario = scenario;
        let now = SystemTime::now();
        s.fetched = if scenario == Scenario::FirstLaunch { [None; 4] } else { [Some(now); 4] };
    }
    fn start_with_alert_delay(&self, alert_delay: Duration) {
        let mut wait_for_limit = {
            let mut s = self.inner.state.lock().unwrap();
            if s.started {
                return;
            }
            s.started = true;
            (s.scenario == Scenario::NearLimitDelayed).then_some(alert_delay)
        };
        let weak = Arc::downgrade(&self.inner);
        thread::spawn(move || {
            while let Some(inner) = weak.upgrade() {
                Inner::refresh(&inner);
                drop(inner);
                if let Some(wait) = wait_for_limit.take() {
                    thread::sleep(wait);
                    if let Some(inner) = weak.upgrade() {
                        let mut s = inner.state.lock().unwrap();
                        if s.scenario == Scenario::NearLimitDelayed {
                            s.scenario = Scenario::NearLimit;
                        }
                    }
                } else {
                    thread::sleep(Duration::from_secs(REFRESH_INTERVAL_SECS));
                }
            }
        });
    }
}

impl UsageService for StubService {
    fn start(&self) {
        self.start_with_alert_delay(Duration::from_secs(10));
    }

    fn report(&self, now: SystemTime) -> UsageReport {
        let s = self.inner.state.lock().unwrap();
        build_report(&s, now, false)
    }

    fn report_all(&self, now: SystemTime) -> UsageReport {
        let s = self.inner.state.lock().unwrap();
        build_report(&s, now, true)
    }

    fn refresh(&self) {
        Inner::refresh(&self.inner);
    }

    fn prefs(&self) -> AccountPrefs {
        self.inner.state.lock().unwrap().prefs.clone()
    }

    fn set_prefs(&self, prefs: AccountPrefs) {
        let newly_enabled = {
            let mut s = self.inner.state.lock().unwrap();
            let newly = prefs.enabled.iter().any(|id| !s.prefs.enabled.contains(id));
            s.prefs = prefs;
            newly
        };
        if newly_enabled {
            Inner::refresh(&self.inner);
        }
    }

    fn set_listener(&self, listener: Listener) {
        *self.inner.listener.lock().unwrap() = Some(Arc::new(listener));
    }
}

impl Inner {
    fn emit(&self, event: Event) {
        let listener = self.listener.lock().unwrap().clone();
        if let Some(listener) = listener {
            listener(event);
        }
    }

    /// One pass on a worker thread; a call during a pass queues exactly one more.
    fn refresh(inner: &Arc<Inner>) {
        {
            let mut s = inner.state.lock().unwrap();
            if s.refreshing {
                s.again = true;
                return;
            }
            s.refreshing = true;
        }
        let weak: Weak<Inner> = Arc::downgrade(inner);
        thread::spawn(move || {
            loop {
                let Some(inner) = weak.upgrade() else { return };
                inner.emit(Event::RefreshStarted);
                let enabled = inner.state.lock().unwrap().prefs.enabled.clone();
                for id in ProviderId::ALL.into_iter().filter(|id| enabled.contains(id)) {
                    thread::sleep(inner.delay);
                    let (scenario, now) = (inner.state.lock().unwrap().scenario, SystemTime::now());
                    inner.state.lock().unwrap().fetched[id as usize] = Some(now);
                    inner.emit(Event::ProviderUpdated(id));
                    if scenario == Scenario::NearLimit && id == ProviderId::Claude {
                        let provider = build_provider(&inner.state.lock().unwrap(), id, now);
                        let windows = provider.windows.into_iter().filter(|w| w.id == "session_5h_five_hour").collect();
                        inner.emit(Event::NearLimit { provider: id, windows });
                    }
                }
                let again = {
                    let mut s = inner.state.lock().unwrap();
                    let again = std::mem::take(&mut s.again);
                    s.refreshing = again;
                    again
                };
                inner.emit(Event::RefreshFinished);
                if !again {
                    return;
                }
            }
        });
    }
}

/// A made-up reading: windows with reset and forecast times as offsets from the reading.
struct Reading {
    health: Health,
    plan: Option<&'static str>,
    detail: Option<&'static str>,
    /// How long before `now` the reading was taken, overriding the last pass (for stale readings).
    age_override: Option<u64>,
    windows: Vec<Spec>,
}

struct Spec {
    id: &'static str,
    label: &'static str,
    kind: WindowKind,
    pool: Option<&'static str>,
    used: Option<f64>,
    /// Seconds from the reading to the reset; negative means it passed.
    reset_in: Option<i64>,
    forecast_in: Option<i64>,
    share: Option<(f64, &'static str)>,
}

const MIN: i64 = 60;
const HOUR: i64 = 3600;
const DAY: i64 = 86_400;

fn limit(id: &'static str, label: &'static str, used: f64, reset_in: i64) -> Spec {
    Spec {
        id,
        label,
        kind: WindowKind::Limit,
        pool: None,
        used: Some(used),
        reset_in: Some(reset_in),
        forecast_in: None,
        share: None,
    }
}

fn cap(id: &'static str, label: &'static str, used: f64, reset_in: i64) -> Spec {
    Spec { kind: WindowKind::Cap, ..limit(id, label, used, reset_in) }
}

fn pooled(spec: Spec, pool: &'static str) -> Spec {
    Spec { pool: Some(pool), ..spec }
}

fn share(id: &'static str, label: &'static str, used: f64, reset_in: i64, share: (f64, &'static str)) -> Spec {
    Spec { kind: WindowKind::Share, share: Some(share), ..limit(id, label, used, reset_in) }
}

fn ok(plan: &'static str, windows: Vec<Spec>) -> Reading {
    Reading { health: Health::Ok, plan: Some(plan), detail: None, age_override: None, windows }
}

fn failed(health: Health, plan: Option<&'static str>, detail: &'static str) -> Reading {
    Reading { health, plan, detail: Some(detail), age_override: None, windows: Vec::new() }
}

fn claude_typical() -> Vec<Spec> {
    vec![
        limit("session_5h_five_hour", "Current session", 14.0, 3 * HOUR + 42 * MIN),
        Spec {
            forecast_in: Some(4 * DAY + 8 * HOUR),
            ..limit("weekly_all_seven_day", "All models", 57.0, 5 * DAY + 20 * HOUR)
        },
        cap("weekly_model_seven_day_opus", "Opus", 11.0, 5 * DAY + 20 * HOUR),
    ]
}

fn grok_typical(total: f64) -> Vec<Spec> {
    let resets = 3 * DAY + 2 * HOUR;
    vec![
        limit("period_all", "Credits (weekly)", total, resets),
        share("period_GrokBuild", "Grok Build", 30.0, resets, (76.9, "77% of this week’s usage")),
        share("period_GrokChat", "Grok Chat", 9.0, resets, (23.1, "23% of this week’s usage")),
        share("period_GrokImagine", "Grok Imagine", 0.0, resets, (0.0, "0% of this week’s usage")),
    ]
}

fn antigravity_typical() -> Vec<Spec> {
    vec![
        pooled(limit("gemini_5h", "Gemini · 5-hour", 20.0, 2 * HOUR), "Gemini"),
        pooled(limit("gemini_weekly", "Gemini · weekly", 45.0, 4 * DAY), "Gemini"),
        pooled(cap("weekly_model_gemini-4-argon", "Gemini 4 Argon · weekly", 60.0, 4 * DAY), "Gemini"),
        pooled(limit("claude_gpt_5h", "Claude and GPT · 5-hour", 0.0, 5 * HOUR), "Claude and GPT"),
        pooled(limit("claude_gpt_weekly", "Claude and GPT · weekly", 12.0, 6 * DAY + 3 * HOUR), "Claude and GPT"),
    ]
}

fn reading(scenario: Scenario, id: ProviderId) -> Reading {
    use ProviderId::*;
    match (scenario, id) {
        (Scenario::Typical, Claude) => ok("Ultra", claude_typical()),
        (Scenario::Typical, Codex) => ok(
            "ChatGPT Pro",
            vec![
                limit("session_5h", "5-hour window", 32.0, 2 * HOUR + 5 * MIN),
                limit("weekly_all", "Weekly", 71.0, 2 * DAY),
            ],
        ),
        (Scenario::Typical, Grok) => ok("xAI", grok_typical(39.0)),
        (Scenario::Typical, Antigravity) => ok("Google", antigravity_typical()),
        (Scenario::Trouble, Claude) => {
            failed(Health::NeedsAuth, Some("Anthropic"), "Sign in to Claude Code, then click Refresh")
        }
        (Scenario::Trouble, Codex) => Reading {
            health: Health::Stale,
            plan: Some("ChatGPT Pro"),
            detail: Some("Codex didn't answer"),
            age_override: Some(47 * 60),
            windows: vec![
                limit("session_5h", "5-hour window", 64.0, 40 * MIN),
                limit("weekly_all", "Weekly", 99.0, DAY + 6 * HOUR),
            ],
        },
        (Scenario::Trouble, Grok) => failed(Health::ProviderError, Some("xAI"), "Grok unreachable (HTTP 503)"),
        (Scenario::Trouble, Antigravity) => failed(Health::MissingClient, Some("Google"), "Install Antigravity CLI"),
        // Nothing until the first pass lands (`fetched` is empty), then ordinary numbers.
        (Scenario::FirstLaunch | Scenario::NearLimitDelayed, id) => reading(Scenario::Typical, id),
        (Scenario::NearLimit, Claude) => ok(
            "Ultra",
            vec![
                limit("session_5h_five_hour", "Current session", 98.0, 25 * MIN),
                limit("weekly_all_seven_day", "All models", 100.0, DAY + 3 * HOUR),
                cap("weekly_model_seven_day_opus", "Opus", 99.0, DAY + 3 * HOUR),
            ],
        ),
        (Scenario::NearLimit, Codex) => ok(
            "ChatGPT Plus",
            vec![
                Spec { used: None, ..limit("session_5h", "5-hour window", 0.0, -10 * MIN) },
                Spec { forecast_in: Some(9 * HOUR), ..limit("weekly_all", "Weekly", 88.0, 2 * DAY) },
            ],
        ),
        (Scenario::NearLimit, Grok) => ok("xAI", grok_typical(98.5)),
        (Scenario::NearLimit, Antigravity) => ok(
            "Google",
            antigravity_typical()
                .into_iter()
                .map(|s| if s.id == "gemini_5h" { Spec { used: Some(100.0), ..s } } else { s })
                .collect(),
        ),
    }
}

fn build_report(s: &State, now: SystemTime, include_disabled: bool) -> UsageReport {
    let providers: Vec<Provider> = s
        .prefs
        .order
        .iter()
        .copied()
        .filter(|id| include_disabled || s.prefs.is_enabled(*id))
        .map(|id| Provider { enabled: s.prefs.is_enabled(id), ..build_provider(s, id, now) })
        .collect();
    let first_launch = s.fetched.iter().all(Option::is_none);
    UsageReport {
        generated_at: now,
        pulse_running: true,
        stale: first_launch || providers.iter().any(|p| p.stale),
        notice: first_launch.then(|| "Checking usage…".to_owned()),
        providers,
        refreshing: s.refreshing,
    }
}

fn build_provider(s: &State, id: ProviderId, now: SystemTime) -> Provider {
    let Some(fetched) = s.fetched[id as usize] else {
        return Provider {
            id,
            name: id.display_name().into(),
            plan: None,
            enabled: true,
            health: Health::NoData,
            stale: true,
            health_message: Some("No reading saved yet".into()),
            web_session: false,
            fetched_at: None,
            age_seconds: None,
            age_label: None,
            windows: Vec::new(),
            rings: rings(&[], |_| false),
        };
    };
    let r = reading(s.scenario, id);
    let fetched = r.age_override.map_or(fetched, |age| now - Duration::from_secs(age));
    let age = now.duration_since(fetched).unwrap_or_default().as_secs();
    let stale = r.health == Health::Stale || age > 600;
    let health = if r.health == Health::Ok && stale { Health::Stale } else { r.health };
    let at = |offset: i64| shift(fetched, offset);
    let windows: Vec<Window> = r
        .windows
        .iter()
        .map(|spec| {
            let resets_at = spec.reset_in.map(at);
            let passed = resets_at.is_some_and(|t| t <= now);
            let forecast_at = spec.forecast_in.map(at).filter(|t| !stale && !passed && *t > now);
            let used = if passed { None } else { spec.used };
            Window {
                id: spec.id.into(),
                label: spec.label.into(),
                kind: spec.kind,
                pool: spec.pool.map(Into::into),
                percent_used: used,
                resets_at,
                reset_label: match (spec.kind, resets_at) {
                    (WindowKind::Share, _) | (_, None) => None,
                    (_, Some(_)) if passed => Some("Reset since the last update".into()),
                    (_, Some(t)) => Some(time::reset_label(Some(t), now, &SystemClock)),
                },
                forecast_at,
                forecast_label: forecast_at.and_then(|t| time::forecast_label(Some(t), now, &SystemClock)),
                near_limit: spec.kind != WindowKind::Share && used.unwrap_or(0.0) >= 98.0,
                share_percent: spec.share.map(|(p, _)| p),
                share_label: spec.share.map(|(_, l)| l.into()),
            }
        })
        .collect();
    let health_message = match health {
        Health::Ok => None,
        Health::Stale => Some(format!(
            "Stale — last updated {}{}",
            time::last_updated(fetched, now, &SystemClock),
            r.detail.map(|d| format!(". {d}")).unwrap_or_default()
        )),
        _ => r.detail.map(Into::into),
    };
    let rings = rings(&windows, |pool| !s.prefs.shows_pool(id, pool));
    Provider {
        id,
        name: id.display_name().into(),
        plan: r.plan.map(Into::into),
        enabled: true,
        health,
        stale,
        health_message,
        web_session: false,
        fetched_at: Some(fetched),
        age_seconds: Some(age),
        age_label: Some(age_label(age)),
        windows,
        rings,
    }
}

fn shift(t: SystemTime, secs: i64) -> SystemTime {
    if secs >= 0 { t + Duration::from_secs(secs as u64) } else { t - Duration::from_secs(secs.unsigned_abs()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn every_scenario_gives_each_provider_a_ring_with_valid_arcs() {
        for scenario in Scenario::ALL {
            let report = StubService::new(scenario, Duration::ZERO).report(SystemTime::now());
            assert_eq!(report.providers.len(), 4, "{scenario:?}");
            for p in &report.providers {
                assert!(!p.rings.is_empty(), "{scenario:?} {:?}", p.id);
                for r in &p.rings {
                    for arc in [r.outer, r.inner, r.disc].into_iter().flatten() {
                        assert_ne!(p.windows[arc].kind, WindowKind::Share);
                    }
                }
            }
        }
    }

    #[test]
    fn prefs_order_hide_providers_and_pools() {
        let stub = StubService::new(Scenario::Typical, Duration::ZERO);
        let mut prefs = stub.prefs();
        prefs.order = vec![ProviderId::Antigravity, ProviderId::Grok, ProviderId::Codex, ProviderId::Claude];
        prefs.enabled.retain(|id| *id != ProviderId::Codex);
        prefs.hidden_pools = vec!["antigravity.Claude and GPT".into()];
        stub.set_prefs(prefs);
        let report = stub.report(SystemTime::now());
        let ids: Vec<_> = report.providers.iter().map(|p| p.id).collect();
        assert_eq!(ids, [ProviderId::Antigravity, ProviderId::Grok, ProviderId::Claude]);
        assert_eq!(report.providers[0].rings.len(), 1);
    }

    #[test]
    fn a_passed_reset_clears_the_number_and_says_so() {
        let report = StubService::new(Scenario::NearLimit, Duration::ZERO).report(SystemTime::now());
        let codex = report.providers.iter().find(|p| p.id == ProviderId::Codex).unwrap();
        assert_eq!(codex.windows[0].percent_used, None);
        assert_eq!(codex.windows[0].reset_label.as_deref(), Some("Reset since the last update"));
    }

    #[test]
    fn delayed_fixture_has_a_quiet_initial_refresh_then_one_complete_alert() {
        let scenario = Scenario::from_name("near-limit-delayed").unwrap();
        let stub = StubService::new(scenario, Duration::ZERO);
        let (tx, rx) = mpsc::channel();
        stub.set_listener(Box::new(move |event| {
            let _ = tx.send(event);
        }));
        stub.start_with_alert_delay(Duration::from_millis(75));
        let collect_pass = || {
            std::iter::from_fn(|| {
                let event = rx.recv_timeout(Duration::from_secs(2)).expect("fixture refresh should finish");
                (event != Event::RefreshFinished).then_some(event)
            })
            .collect::<Vec<_>>()
        };
        assert!(collect_pass().iter().all(|event| !matches!(event, Event::NearLimit { .. })));
        let delayed = collect_pass();
        let alerts: Vec<_> = delayed
            .iter()
            .filter_map(|event| match event {
                Event::NearLimit { provider, windows } => Some((*provider, windows.as_slice())),
                _ => None,
            })
            .collect();
        let [(ProviderId::Claude, [window])] = alerts.as_slice() else {
            panic!("expected one Claude limit alert, got {alerts:?}");
        };
        assert_eq!(window.label, "Current session");
        assert_eq!(window.percent_used, Some(98.0));
        assert!(window.reset_label.is_some());
    }

    #[test]
    fn refresh_announces_each_enabled_provider_then_finishes() {
        let stub = StubService::new(Scenario::FirstLaunch, Duration::ZERO);
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        stub.set_listener(Box::new(move |e| tx.lock().unwrap().send(e).unwrap()));
        stub.refresh();
        let events: Vec<Event> = rx.iter().take_while(|e| *e != Event::RefreshFinished).collect();
        assert_eq!(events.first(), Some(&Event::RefreshStarted));
        assert_eq!(events.iter().filter(|e| matches!(e, Event::ProviderUpdated(_))).count(), 4);
        let report = stub.report(SystemTime::now());
        assert!(report.providers.iter().all(|p| p.health == Health::Ok));
    }
}
