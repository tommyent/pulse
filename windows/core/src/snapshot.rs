//! A provider's reading and the rules every view of it shares, ported from `Sources/PulseCore/Models.swift`
//! (`UsageWindow`, `AccountSnapshot`). Files store instants as Unix seconds.

use crate::json::{Json, obj};
use crate::model::{Health, ProviderId};
use crate::time::{LocalClock, last_updated, secs_between, try_add_secs, try_from_unix, unix_secs};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

/// How old a live reading can be before forecasts stop showing and it counts as stale.
pub const FRESH_SECS: f64 = 10.0 * 60.0;
pub const NEAR_LIMIT_PERCENT: f64 = 98.0;
const PACE_HORIZON: f64 = 24.0 * 3600.0;
/// Two resets this close are the same period: Claude's carry sub-second noise, Codex may rebuild one from seconds left.
const SAME_PERIOD: f64 = 15.0 * 60.0;

/// Where a reading came from (shown nowhere; kept for logs and saved files).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    OfficialProtocol,
    OfficialUsagePage,
    CliStatus,
    Mock,
}

impl Source {
    fn key(self) -> &'static str {
        match self {
            Self::OfficialProtocol => "officialProtocol",
            Self::OfficialUsagePage => "officialUsagePage",
            Self::CliStatus => "cliStatus",
            Self::Mock => "mock",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        [Self::OfficialProtocol, Self::OfficialUsagePage, Self::CliStatus, Self::Mock]
            .into_iter()
            .find(|s| s.key() == key)
    }
}

/// When a limit's used percent rose. A flat stretch adds nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub at: SystemTime,
    pub used: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreditPeriod {
    Weekly,
    Monthly,
}

impl CreditPeriod {
    pub fn key(self) -> &'static str {
        match self {
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
        }
    }

    pub fn share_label(self) -> &'static str {
        match self {
            Self::Weekly => "of this week’s usage",
            Self::Monthly => "of this month’s usage",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct UsageWindow {
    /// session_5h…, weekly_all…, weekly_model_<model>, period_<product>, or a provider's own.
    pub id: String,
    pub label: String,
    /// 0–100.
    pub percent_used: Option<f64>,
    pub resets_at: Option<SystemTime>,
    /// The group of models sharing this limit, where an account has several.
    pub pool: Option<String>,
    /// The history behind `forecast`, from `keeping_history`.
    pub samples: Option<Vec<Sample>>,
    /// When this pace reaches the limit, set only if that's before the reset.
    pub forecast: Option<SystemTime>,
    pub credit_period: Option<CreditPeriod>,
}

impl UsageWindow {
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        used: Option<f64>,
        resets_at: Option<SystemTime>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            percent_used: used,
            resets_at,
            pool: None,
            samples: None,
            forecast: None,
            credit_period: None,
        }
    }

    /// A product's part of Grok's credits, not a limit of its own.
    pub fn is_share(&self) -> bool {
        self.id.starts_with("period_") && self.id != "period_all"
    }

    /// A limit on one model beside the account's general limits.
    pub fn is_cap(&self) -> bool {
        self.id.starts_with("weekly_model")
    }

    pub fn is_near_limit(&self) -> bool {
        !self.is_share() && self.percent_used.unwrap_or(0.0) >= NEAR_LIMIT_PERCENT
    }

    pub fn product_share_label(&self) -> &'static str {
        if let Some(period) = self.credit_period {
            return period.share_label();
        }
        // Earlier snapshots stored the billing period only in the total's label.
        match self.label.as_str() {
            "Credits (weekly)" => CreditPeriod::Weekly.share_label(),
            "Credits (monthly)" => CreditPeriod::Monthly.share_label(),
            _ => "of this period’s usage",
        }
    }

    /// Product percentages and the period total are both fractions of the allowance: (76.9, "77%").
    pub fn share_of_usage(&self, total: Option<f64>) -> Option<(f64, String)> {
        let total = total.filter(|t| t.is_finite() && *t > 0.0)?;
        let used = self.percent_used.filter(|u| u.is_finite() && *u >= 0.0 && *u <= total)?;
        if !self.is_share() {
            return None;
        }
        let percent = used / total * 100.0;
        let label =
            if percent > 0.0 && percent < 0.5 { "<1%".to_owned() } else { format!("{}%", percent.round() as i64) };
        Some((percent, label))
    }

    fn to_json(&self) -> Json {
        let mut j = obj([("id", self.id.as_str().into()), ("label", self.label.as_str().into())]);
        if let Some(p) = self.percent_used {
            j.set("percentUsed", p.into());
        }
        if let Some(t) = self.resets_at {
            j.set("resetsAt", unix_secs(t).into());
        }
        if let Some(pool) = &self.pool {
            j.set("pool", pool.as_str().into());
        }
        if let Some(samples) = &self.samples {
            let items =
                samples.iter().map(|s| obj([("at", unix_secs(s.at).into()), ("used", s.used.into())])).collect();
            j.set("samples", Json::Array(items));
        }
        if let Some(t) = self.forecast {
            j.set("forecast", unix_secs(t).into());
        }
        if let Some(c) = self.credit_period {
            j.set("creditPeriod", c.key().into());
        }
        j
    }

    fn from_json(j: &Json) -> Option<Self> {
        let time = |key: &str| j.get(key).as_f64().and_then(try_from_unix);
        Some(Self {
            id: j.get("id").as_str()?.to_owned(),
            label: j.get("label").as_str()?.to_owned(),
            percent_used: j.get("percentUsed").as_f64(),
            resets_at: time("resetsAt"),
            pool: j.get("pool").as_str().map(str::to_owned),
            samples: matches!(j.get("samples"), Json::Array(_)).then(|| {
                j.get("samples")
                    .items()
                    .iter()
                    .filter_map(|s| {
                        Some(Sample { at: try_from_unix(s.get("at").as_f64()?)?, used: s.get("used").as_f64()? })
                    })
                    .collect()
            }),
            forecast: time("forecast"),
            credit_period: match j.get("creditPeriod").as_str() {
                Some("weekly") => Some(CreditPeriod::Weekly),
                Some("monthly") => Some(CreditPeriod::Monthly),
                _ => None,
            },
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccountSnapshot {
    pub id: ProviderId,
    pub display_name: String,
    pub plan_label: String,
    /// Never `NoData`: that is a report's word for a provider with no snapshot.
    pub health: Health,
    pub windows: Vec<UsageWindow>,
    pub fetched_at: SystemTime,
    pub source: Source,
    /// The provider-specific reason behind NeedsAuth / ProviderError / Stale.
    pub detail: Option<String>,
}

impl AccountSnapshot {
    pub fn new(id: ProviderId, plan: &str, health: Health, fetched_at: SystemTime, source: Source) -> Self {
        Self {
            id,
            display_name: id.display_name().into(),
            plan_label: plan.into(),
            health,
            windows: Vec::new(),
            fetched_at,
            source,
            detail: None,
        }
    }

    /// A failed fetch keeps the last good windows on screen, marked stale, with this failure's reason.
    pub fn stale_keeping(&self, old: &AccountSnapshot) -> AccountSnapshot {
        AccountSnapshot { health: Health::Stale, detail: self.detail.clone(), ..old.clone() }
    }

    /// A fetch that ran out of time.
    pub fn no_answer(id: ProviderId, now: SystemTime) -> AccountSnapshot {
        AccountSnapshot {
            detail: Some(format!("{} didn't answer", id.display_name())),
            ..AccountSnapshot::new(id, "", Health::ProviderError, now, Source::CliStatus)
        }
    }

    /// Stale: Pulse isn't running, the snapshot is `Stale`, it's older than 10 minutes, or it predates this launch.
    pub fn is_stale(&self, now: SystemTime, pulse_running: bool, launched_at: Option<SystemTime>) -> bool {
        !pulse_running
            || self.health == Health::Stale
            || secs_between(self.fetched_at, now) > FRESH_SECS
            || launched_at.is_some_and(|l| self.fetched_at < l)
    }

    /// The health shown at `now`: an `Ok` reading that is stale becomes `Stale`; errors stay as they are.
    pub fn shown_health(&self, now: SystemTime, pulse_running: bool, launched_at: Option<SystemTime>) -> Health {
        if self.health == Health::Ok && self.is_stale(now, pulse_running, launched_at) {
            Health::Stale
        } else {
            self.health
        }
    }

    /// The windows to draw and report at `now`: a forecast only from a fresh `Ok` reading; a window whose reset has
    /// passed loses its number and forecast. Until its reset a stale number can only have grown, so it stays.
    pub fn shown_windows(
        &self,
        now: SystemTime,
        pulse_running: bool,
        launched_at: Option<SystemTime>,
    ) -> Vec<UsageWindow> {
        let fresh = self.health == Health::Ok && !self.is_stale(now, pulse_running, launched_at);
        self.windows
            .iter()
            .map(|w| {
                let mut shown = w.clone();
                if !fresh {
                    shown.forecast = None;
                }
                if w.resets_at.is_some_and(|r| r <= now) {
                    shown.percent_used = None;
                    shown.forecast = None;
                }
                shown
            })
            .collect()
    }

    /// A live fetch's windows with the history each continues and, where the pace over the last day reaches the limit
    /// before the reset, a forecast. A share, or a window with no reset or no percent, gets neither.
    pub fn keeping_history(mut self, old: Option<&AccountSnapshot>) -> AccountSnapshot {
        if self.health != Health::Ok {
            return self;
        }
        let fetched = self.fetched_at;
        for i in 0..self.windows.len() {
            let window = &self.windows[i];
            let (Some(used), Some(reset)) = (window.percent_used, window.resets_at) else { continue };
            if window.is_share() {
                continue;
            }
            let mut samples = continued_samples(window, used, reset, fetched, old);
            if samples.last().is_none_or(|s| used > s.used) {
                samples.push(Sample { at: fetched, used });
            }
            // Nothing rose after the newest sample past the horizon, so it says where use stood a day ago.
            if let Some(baseline) = samples.iter().rposition(|s| secs_between(s.at, fetched) >= PACE_HORIZON) {
                samples.drain(..baseline);
            }
            let span = PACE_HORIZON.min(secs_between(samples[0].at, fetched));
            let rise = used - samples[0].used;
            let window = &mut self.windows[i];
            window.samples = Some(samples);
            if (10.0..100.0).contains(&used) && span >= 20.0 * 60.0 && rise > 0.0 {
                // A tiny rise can put the hit past any date a clock can hold: then it's after the reset anyway.
                if let Some(hit) = try_add_secs(fetched, (100.0 - used) * span / rise).filter(|hit| *hit < reset) {
                    window.forecast = Some(hit);
                }
            }
        }
        self
    }

    /// Windows that just reached 98, 99 or 100%, each step announced once per reset period. `alerted` maps
    /// "provider.window" (98) and "provider.window@99" / "@100" to the reset already announced; dropping under 95%
    /// rearms them except for Grok, whose dips don't prove a reset. A jump past several steps is one announcement.
    pub fn newly_near_limit(&self, alerted: &mut BTreeMap<String, SystemTime>, now: SystemTime) -> Vec<UsageWindow> {
        if self.health != Health::Ok {
            return Vec::new(); // cached and stale numbers never alert
        }
        // "No reset time" (Swift's distantPast on the Mac). The Unix epoch rather than year 1: Windows can't hold an
        // instant before 1601, and no real reset is in 1970.
        let distant_past = UNIX_EPOCH;
        let mut crossed = Vec::new();
        for w in self.windows.iter().filter(|w| !w.is_share()) {
            let Some(p) = w.percent_used else { continue };
            let base = self.alert_key(w);
            let keys = [(98.0, base.clone()), (99.0, format!("{base}@99")), (100.0, format!("{base}@100"))];
            if p < 95.0 && self.id != ProviderId::Grok {
                for (_, k) in &keys {
                    alerted.remove(k);
                }
                continue;
            }
            let reset = w.resets_at.unwrap_or(distant_past);
            let mut due = Vec::new();
            for (step, key) in &keys {
                if p < *step {
                    continue; // whole percents: 98.9 is still 98
                }
                match alerted.get(key).copied() {
                    Some(previous) if self.id == ProviderId::Grok => {
                        // A changed future deadline or a missing deadline is not evidence of a reset.
                        if previous == distant_past {
                            if reset > now {
                                alerted.insert(key.clone(), reset);
                            }
                            continue;
                        }
                        if previous <= now && reset > now && secs_between(previous, reset) >= SAME_PERIOD {
                            due.push(key.clone());
                        }
                    }
                    Some(previous) if secs_between(previous, reset).abs() < SAME_PERIOD => {}
                    _ => due.push(key.clone()),
                }
            }
            if due.is_empty() {
                continue;
            }
            for key in due {
                alerted.insert(key, reset);
            }
            crossed.push(w.clone());
        }
        crossed
    }

    pub fn alert_key(&self, w: &UsageWindow) -> String {
        format!("{}.{}", self.id.key(), w.id)
    }

    /// Why there are no fresh numbers, in words; `None` when the health is `Ok`. `health` is the shown health.
    pub fn health_message(&self, health: Health, now: SystemTime, clock: &dyn LocalClock) -> Option<String> {
        // A pause can keep an older build's instructions on screen indefinitely.
        let detail = match (self.id, self.detail.as_deref()) {
            (ProviderId::Antigravity, Some("Run agy once to sign in to Antigravity, then click Refresh")) => {
                Some(crate::providers::antigravity::SIGN_IN)
            }
            (ProviderId::Antigravity, Some(d)) => Some(d.strip_suffix(", or click Refresh").unwrap_or(d)),
            (_, d) => d,
        };
        match health {
            Health::Ok | Health::NoData => None,
            Health::NeedsAuth => Some(detail.unwrap_or_else(|| self.sign_in_message()).to_owned()),
            Health::MissingClient => Some(format!("Install {} CLI", self.display_name)),
            Health::Stale => Some(format!(
                "Stale — last updated {}{}",
                last_updated(self.fetched_at, now, clock),
                detail.map(|d| format!(". {d}")).unwrap_or_default()
            )),
            Health::ProviderError => {
                Some(detail.map(str::to_owned).unwrap_or_else(|| format!("{} usage unavailable", self.display_name)))
            }
        }
    }

    /// Here rather than in the readers, so a snapshot saved without a reason also says what to do.
    fn sign_in_message(&self) -> &'static str {
        match self.id {
            ProviderId::Claude => "Sign in to Claude Code, or use Connect",
            ProviderId::Codex => "Run `codex login` in a terminal",
            ProviderId::Grok => "Sign in to Grok (run grok once)",
            ProviderId::Antigravity => "Sign in to Antigravity (run agy once)",
        }
    }

    pub fn to_json(&self) -> Json {
        let mut j = obj([
            ("id", self.id.key().into()),
            ("displayName", self.display_name.as_str().into()),
            ("planLabel", self.plan_label.as_str().into()),
            ("health", health_key(self.health).into()),
            ("windows", Json::Array(self.windows.iter().map(UsageWindow::to_json).collect())),
            ("fetchedAt", unix_secs(self.fetched_at).into()),
            ("source", self.source.key().into()),
        ]);
        if let Some(d) = &self.detail {
            j.set("detail", d.as_str().into());
        }
        j
    }

    /// `None` for anything this version can't read, such as a newer Pulse's provider.
    pub fn from_json(j: &Json) -> Option<Self> {
        Some(Self {
            id: ProviderId::from_key(j.get("id").as_str()?)?,
            display_name: j.get("displayName").as_str()?.to_owned(),
            plan_label: j.get("planLabel").as_str().unwrap_or_default().to_owned(),
            health: health_from_key(j.get("health").as_str()?)?,
            windows: j.get("windows").items().iter().filter_map(UsageWindow::from_json).collect(),
            fetched_at: try_from_unix(j.get("fetchedAt").as_f64()?)?,
            source: j.get("source").as_str().and_then(Source::from_key).unwrap_or(Source::CliStatus),
            detail: j.get("detail").as_str().map(str::to_owned),
        })
    }
}

fn health_key(h: Health) -> &'static str {
    match h {
        Health::Ok => "ok",
        Health::NeedsAuth => "needsAuth",
        Health::MissingClient => "missingClient",
        Health::Stale => "stale",
        Health::ProviderError | Health::NoData => "providerError",
    }
}

fn health_from_key(key: &str) -> Option<Health> {
    Some(match key {
        "ok" => Health::Ok,
        "needsAuth" => Health::NeedsAuth,
        "missingClient" => Health::MissingClient,
        "stale" => Health::Stale,
        "providerError" => Health::ProviderError,
        _ => return None,
    })
}

/// The history a reading goes on from: none when it can't be the same stretch of use.
fn continued_samples(
    window: &UsageWindow,
    used: f64,
    reset: SystemTime,
    fetched: SystemTime,
    old: Option<&AccountSnapshot>,
) -> Vec<Sample> {
    let Some(old) = old else { return Vec::new() };
    let Some(before) = old.windows.iter().find(|w| w.id == window.id) else { return Vec::new() };
    let Some(old_reset) = before.resets_at else { return Vec::new() };
    let Some(samples) = &before.samples else { return Vec::new() };
    let Some(last) = samples.last() else { return Vec::new() };
    let same = secs_between(old_reset, reset).abs() < SAME_PERIOD // a new period; Grok's moving deadlines land here too
        && secs_between(old.fetched_at, fetched) <= PACE_HORIZON // a rise across days away isn't one day's use
        && last.at <= fetched // the clock went backward
        && last.used - used <= 5.0; // a provider can cut its number with the same reset; smaller dips are noise
    if same { samples.clone() } else { Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::{FixedClock, add_secs, from_unix};

    fn start() -> SystemTime {
        from_unix(1_800_000_000.0)
    }
    fn at(hours: f64) -> SystemTime {
        add_secs(start(), hours * 3600.0)
    }
    fn far_reset() -> SystemTime {
        at(7.0 * 24.0)
    }

    fn fetch(
        used: Option<f64>,
        hours: f64,
        old: Option<&AccountSnapshot>,
        reset: Option<SystemTime>,
        id: &str,
        health: Health,
    ) -> AccountSnapshot {
        let mut s = AccountSnapshot::new(ProviderId::Codex, "", health, at(hours), Source::Mock);
        s.windows = vec![UsageWindow::new(id, "Weekly", used, reset)];
        s.keeping_history(old)
    }

    fn run_with(readings: &[(f64, f64)], reset: SystemTime, id: &str) -> AccountSnapshot {
        let mut last: Option<AccountSnapshot> = None;
        for &(h, u) in readings {
            last = Some(fetch(Some(u), h, last.as_ref(), Some(reset), id, Health::Ok));
        }
        last.unwrap()
    }

    fn run(readings: &[(f64, f64)]) -> AccountSnapshot {
        run_with(readings, far_reset(), "weekly_all")
    }

    fn hits(s: &AccountSnapshot, hours: f64) -> bool {
        s.windows[0].forecast.is_some_and(|f| (secs_between(s.fetched_at, f) - hours * 3600.0).abs() < 1.0)
    }

    fn none(s: &AccountSnapshot) -> bool {
        s.windows[0].forecast.is_none()
    }

    fn used(s: &AccountSnapshot) -> Vec<f64> {
        s.windows[0].samples.clone().unwrap_or_default().iter().map(|s| s.used).collect()
    }

    #[test]
    fn pace() {
        assert!(hits(&run(&[(0.0, 20.0), (10.0, 30.0)]), 70.0));
        let four = run(&[(0.0, 10.0), (18.0, 20.0), (28.0, 30.0), (48.0, 40.0)]);
        assert!(hits(&four, 72.0), "from the newest reading a day ago");
        assert_eq!(used(&four), [20.0, 30.0, 40.0]);
        let mut idle: Vec<(f64, f64)> = (0..=19).map(|i| (i as f64 * 6.0, 40.0)).collect();
        idle.extend([(118.0, 55.0), (120.0, 70.0)]);
        assert!(hits(&run(&idle), 24.0), "the rise counts over the last day");
        let fractional = run_with(&[(0.0, 20.2), (5.0, 20.7)], at(10_000.0), "weekly_all");
        assert_eq!(used(&fractional), [20.2, 20.7]);
        assert!(hits(&fractional, 793.0));
    }

    #[test]
    fn guards() {
        assert!(
            none(&run(&[(0.0, 20.0), (19.0 / 60.0, 25.0)])) && hits(&run(&[(0.0, 20.0), (20.0 / 60.0, 25.0)]), 5.0)
        );
        assert!(none(&run(&[(0.0, 5.0), (1.0, 9.9)])) && hits(&run(&[(0.0, 5.0), (1.0, 10.0)]), 18.0));
        assert!(none(&run(&[(0.0, 50.0), (1.0, 100.0)])) && !none(&run(&[(0.0, 50.0), (1.0, 99.9)])));
        assert!(none(&run(&[(0.0, 60.0), (20.0 / 60.0, 60.0)])));
        assert!(none(&run(&[(72.0, 75.0), (73.0, 75.0)])));
        assert!(hits(&run(&[(72.0, 75.0), (72.5, 75.0), (73.0, 76.0)]), 24.0));
        assert!(none(&run_with(&[(0.0, 20.0), (5.0, 25.0)], at(10.0), "weekly_all")), "the pace outlasts the reset");
        assert!(none(&run_with(&[(0.0, 20.0), (5.0, 25.0)], at(80.0), "weekly_all")), "exactly at the reset");
        assert!(!none(&run_with(&[(0.0, 20.0), (5.0, 25.0)], at(80.1), "weekly_all")));
    }

    #[test]
    fn bounded_history() {
        let polls: Vec<(f64, f64)> = (0..144 * 30).map(|i| (i as f64 / 30.0, i as f64 / 30.0 / 144.0 * 99.0)).collect();
        let busy = run(&polls).windows[0].samples.as_ref().unwrap().len();
        assert!((720..=722).contains(&busy), "{busy}");
        let flat: Vec<(f64, f64)> = (0..144 * 30).map(|i| (i as f64 / 30.0, 50.5)).collect();
        assert_eq!(run(&flat).windows[0].samples.as_ref().unwrap().len(), 1);
    }

    #[test]
    fn horizon_and_limits() {
        let middle = run_with(&[(0.0, 10.0), (24.0, 20.0), (48.0, 30.0)], at(500.0), "weekly_all");
        assert_eq!(used(&middle), [20.0, 30.0]);
        assert!(hits(&middle, 168.0));
        for share in ["period_GrokBuild", "period_SomeNewProduct"] {
            let first = fetch(Some(20.0), 0.0, None, Some(far_reset()), share, Health::Ok);
            let snap = fetch(Some(40.0), 1.0, Some(&first), Some(far_reset()), share, Health::Ok);
            assert!(none(&snap) && snap.windows[0].samples.is_none(), "{share} is a share");
        }
        assert!(!none(&run_with(&[(0.0, 20.0), (5.0, 25.0)], far_reset(), "period_all")));
        for health in [Health::NeedsAuth, Health::MissingClient, Health::Stale, Health::ProviderError] {
            let first = fetch(Some(20.0), 0.0, None, Some(far_reset()), "weekly_all", Health::Ok);
            let snap = fetch(Some(40.0), 5.0, Some(&first), Some(far_reset()), "weekly_all", health);
            assert!(none(&snap) && snap.windows[0].samples.is_none(), "{health:?} passes through");
        }
    }

    #[test]
    fn history_starts_over() {
        let base = run(&[(0.0, 20.0), (4.0, 30.0)]);
        let moved = |secs: f64| {
            fetch(Some(35.0), 5.0, Some(&base), Some(add_secs(far_reset(), secs)), "weekly_all", Health::Ok)
        };
        assert_eq!(used(&moved(14.0 * 60.0)).len(), 3, "under 15 minutes goes on");
        assert_eq!(used(&moved(-15.0 * 60.0)), [35.0], "15 minutes starts over");
        let dip = fetch(Some(24.0), 5.0, Some(&base), Some(far_reset()), "weekly_all", Health::Ok);
        assert_eq!(used(&dip), [24.0], "a cut of more than 5 points starts over");
        let away = fetch(Some(35.0), 29.0, Some(&base), Some(far_reset()), "weekly_all", Health::Ok);
        assert_eq!(used(&away), [35.0], "a day away starts over");
    }

    #[test]
    fn freshness() {
        let snap = run(&[(0.0, 20.0), (10.0, 30.0)]);
        let shown =
            |s: &AccountSnapshot, secs: f64| s.shown_windows(add_secs(s.fetched_at, secs), true, None)[0].clone();
        assert!(shown(&snap, 600.0).forecast.is_some());
        assert!(shown(&snap, 601.0).forecast.is_none() && shown(&snap, 601.0).percent_used == Some(30.0));
        let stale = AccountSnapshot { health: Health::Stale, ..snap.clone() };
        assert!(shown(&stale, 0.0).forecast.is_none() && shown(&stale, 0.0).percent_used == Some(30.0));
        assert_eq!(stale.shown_windows(far_reset(), true, None)[0].percent_used, None, "not past its reset");
        let kept = AccountSnapshot::no_answer(ProviderId::Codex, at(11.0)).stale_keeping(&snap);
        assert_eq!(kept.health, Health::Stale);
        assert_eq!(kept.detail.as_deref(), Some("Codex didn't answer"));
        assert!(snap.is_stale(snap.fetched_at, true, Some(add_secs(snap.fetched_at, 1.0))), "from before this launch");
        assert!(snap.is_stale(snap.fetched_at, false, None), "Pulse not running");
        assert_eq!(snap.shown_health(add_secs(snap.fetched_at, 601.0), true, None), Health::Stale);
    }

    #[test]
    fn near_limit_steps() {
        let mut alerted = BTreeMap::new();
        let reading = |used: f64, reset: SystemTime, id: ProviderId| {
            let mut s = AccountSnapshot::new(id, "", Health::Ok, at(0.0), Source::Mock);
            s.windows = vec![UsageWindow::new("weekly_all", "Weekly", Some(used), Some(reset))];
            s
        };
        let now = at(0.0);
        let r = far_reset();
        assert_eq!(reading(98.4, r, ProviderId::Codex).newly_near_limit(&mut alerted, now).len(), 1);
        assert!(reading(98.9, r, ProviderId::Codex).newly_near_limit(&mut alerted, now).is_empty(), "once per period");
        assert_eq!(
            reading(100.0, r, ProviderId::Codex).newly_near_limit(&mut alerted, now).len(),
            1,
            "99 and 100 together"
        );
        assert!(reading(100.0, add_secs(r, 60.0), ProviderId::Codex).newly_near_limit(&mut alerted, now).is_empty());
        assert!(reading(50.0, r, ProviderId::Codex).newly_near_limit(&mut alerted, now).is_empty());
        assert!(alerted.is_empty(), "under 95% rearms");
        let mut stale = reading(99.0, r, ProviderId::Codex);
        stale.health = Health::Stale;
        assert!(stale.newly_near_limit(&mut alerted, now).is_empty(), "stale numbers never alert");

        let mut grok = BTreeMap::new();
        assert_eq!(reading(98.0, r, ProviderId::Grok).newly_near_limit(&mut grok, now).len(), 1);
        assert!(reading(50.0, r, ProviderId::Grok).newly_near_limit(&mut grok, now).is_empty());
        assert!(
            reading(98.0, add_secs(r, 3600.0), ProviderId::Grok).newly_near_limit(&mut grok, now).is_empty(),
            "a moved deadline"
        );
        let after = add_secs(r, 1.0);
        let next = add_secs(r, 7.0 * 86_400.0);
        assert_eq!(
            reading(98.0, next, ProviderId::Grok).newly_near_limit(&mut grok, after).len(),
            1,
            "a real new period"
        );
    }

    #[test]
    fn unholdable_numbers_never_panic() {
        // A rise of a hair over a day puts the pace's hit ~3e20 s out, past what a Duration can even hold: no forecast,
        // no panic.
        let hair = run(&[(0.0, 50.0), (24.0, 50.0 + 1e-14)]);
        assert!(none(&hair) && used(&hair).len() == 2);
        let saved = r#"{"id":"codex","displayName":"Codex","health":"ok","fetchedAt":1e300,"windows":[]}"#;
        assert_eq!(AccountSnapshot::from_json(&Json::parse(saved).unwrap()), None);
        let window = r#"{"id":"codex","displayName":"Codex","health":"ok","fetchedAt":0,
            "windows":[{"id":"w","label":"W","resetsAt":-62135596800,"samples":[{"at":-1e20,"used":1}]}]}"#;
        let snap = AccountSnapshot::from_json(&Json::parse(window).unwrap()).unwrap();
        assert_eq!((snap.windows[0].resets_at, snap.windows[0].samples.as_deref()), (None, Some(&[][..])));
    }

    #[test]
    fn grok_without_a_reset_time_alerts_once() {
        let mut alerted = BTreeMap::new();
        let mut s = AccountSnapshot::new(ProviderId::Grok, "", Health::Ok, at(0.0), Source::Mock);
        s.windows = vec![UsageWindow::new("period_all", "Credits", Some(99.0), None)];
        assert_eq!(s.newly_near_limit(&mut alerted, at(0.0)).len(), 1);
        assert!(s.newly_near_limit(&mut alerted, at(1.0)).is_empty());
        assert_eq!(alerted.get("grok.period_all"), Some(&UNIX_EPOCH), "a sentinel Windows can hold and save");
    }

    #[test]
    fn saved_file_round_trip() {
        let snap = run(&[(0.0, 20.0), (10.0, 30.0)]);
        let back = AccountSnapshot::from_json(&Json::parse(&snap.to_json().to_pretty()).unwrap()).unwrap();
        assert_eq!(back, snap);
        let first = fetch(Some(32.0), 11.0, Some(&back), Some(far_reset()), "weekly_all", Health::Ok);
        assert!(hits(&first, 68.0 * 11.0 / 12.0), "history survives a restart");
        let newer =
            Json::parse(r#"{"id":"gemini","displayName":"G","health":"ok","fetchedAt":0,"windows":[]}"#).unwrap();
        assert_eq!(AccountSnapshot::from_json(&newer), None);
    }

    #[test]
    fn saved_antigravity_errors_use_the_current_instructions() {
        use crate::providers::antigravity::{SIGN_IN, STALLED};
        let clock = FixedClock { offset_secs: 0, hour24: false };
        let mut s = AccountSnapshot::new(ProviderId::Antigravity, "", Health::NeedsAuth, at(0.0), Source::CliStatus);
        s.detail = Some("Run agy once to sign in to Antigravity, then click Refresh".into());
        assert_eq!(s.health_message(s.health, at(0.0), &clock).as_deref(), Some(SIGN_IN));
        s.detail = Some(format!("{STALLED}, or click Refresh"));
        for health in [Health::ProviderError, Health::Stale] {
            assert!(s.health_message(health, at(0.0), &clock).unwrap().ends_with(STALLED));
        }
    }

    #[test]
    fn messages() {
        let clock = FixedClock { offset_secs: 0, hour24: false };
        let mut s = AccountSnapshot::new(ProviderId::Codex, "", Health::NeedsAuth, at(0.0), Source::Mock);
        assert_eq!(s.health_message(Health::NeedsAuth, at(0.0), &clock).unwrap(), "Run `codex login` in a terminal");
        s.detail = Some("Codex didn't answer".into());
        let msg = s.health_message(Health::Stale, at(0.0), &clock).unwrap();
        assert!(msg.starts_with("Stale — last updated ") && msg.ends_with(". Codex didn't answer"), "{msg}");
        assert_eq!(s.health_message(Health::MissingClient, at(0.0), &clock).unwrap(), "Install Codex CLI");
    }

    #[test]
    fn shares_of_usage() {
        let w = UsageWindow {
            credit_period: Some(CreditPeriod::Weekly),
            ..UsageWindow::new("period_GrokBuild", "Grok Build", Some(30.0), None)
        };
        let (p, label) = w.share_of_usage(Some(39.0)).unwrap();
        assert!((p - 76.92).abs() < 0.01 && label == "77%");
        let tiny = UsageWindow::new("period_GrokChat", "Grok Chat", Some(0.1), None);
        assert_eq!(tiny.share_of_usage(Some(39.0)).unwrap().1, "<1%");
        assert_eq!(tiny.share_of_usage(Some(0.0)), None);
        assert_eq!(UsageWindow::new("period_all", "Credits", Some(39.0), None).share_of_usage(Some(39.0)), None);
    }
}
