//! From saved snapshots to the `UsageReport` the UI draws and `pulse usage` prints, ported from
//! `Sources/PulseCore/UsageReport.swift` (JSON format version 1).

use crate::json::{Json, obj};
use crate::labels::age_label;
use crate::model::{AccountPrefs, Health, Provider, ProviderId, UsageReport, Window, WindowKind};
use crate::rings::rings;
use crate::snapshot::{AccountSnapshot, Source, UsageWindow};
use crate::time::{LocalClock, forecast_label, iso8601, reset_label, secs_between};
use std::time::SystemTime;

pub const JSON_VERSION: u32 = 1;

/// What to report, beyond the snapshots themselves.
pub struct ReportOptions<'a> {
    pub prefs: &'a AccountPrefs,
    pub pulse_running: bool,
    /// The running Pulse's launch: readings from before it are stale. `None` inside the app.
    pub launched_at: Option<SystemTime>,
    pub now: SystemTime,
    /// Providers switched off in Settings → Accounts too (`--all`).
    pub include_disabled: bool,
    /// Only these, in this order, enabled or not (`pulse usage claude codex`).
    pub filter: Option<&'a [ProviderId]>,
    pub clock: &'a dyn LocalClock,
}

/// `snapshots[id as usize]`; `None` for nothing saved at all (no snapshots file, or an empty one).
pub fn build(snapshots: Option<&[Option<AccountSnapshot>; 4]>, o: &ReportOptions) -> UsageReport {
    let saved = snapshots.filter(|all| all.iter().any(Option::is_some));
    let Some(saved) = saved else {
        let notice = if o.pulse_running {
            "Pulse is running, but hasn't saved a usage reading yet. Try again in a moment."
        } else {
            "Pulse is not running and has no saved usage data. Open Pulse to start tracking usage."
        };
        return UsageReport {
            generated_at: o.now,
            pulse_running: o.pulse_running,
            stale: true,
            notice: Some(notice.into()),
            providers: Vec::new(),
            refreshing: false,
        };
    };
    let ids: Vec<ProviderId> = match o.filter {
        Some(filter) => filter.to_vec(),
        None if o.include_disabled => o.prefs.order.clone(),
        None => o.prefs.order.iter().copied().filter(|id| o.prefs.is_enabled(*id)).collect(),
    };
    let providers: Vec<Provider> = ids
        .into_iter()
        .map(|id| {
            let enabled = o.prefs.is_enabled(id);
            match &saved[id as usize] {
                Some(snap) => provider(snap, enabled, o),
                None => no_data(id, enabled),
            }
        })
        .collect();
    UsageReport {
        generated_at: o.now,
        pulse_running: o.pulse_running,
        stale: !o.pulse_running || providers.is_empty() || providers.iter().any(|p| p.stale),
        notice: (!o.pulse_running).then(|| "Pulse is not running; showing last saved readings.".into()),
        providers,
        refreshing: false,
    }
}

/// A provider with no reading saved yet: its ring is there, empty.
pub fn no_data(id: ProviderId, enabled: bool) -> Provider {
    Provider {
        id,
        name: id.display_name().into(),
        plan: None,
        enabled,
        health: Health::NoData,
        stale: true,
        health_message: Some("No reading saved yet".into()),
        web_session: false,
        fetched_at: None,
        age_seconds: None,
        age_label: None,
        windows: Vec::new(),
        rings: rings(&[], |_| false),
    }
}

fn provider(snap: &AccountSnapshot, enabled: bool, o: &ReportOptions) -> Provider {
    let age = secs_between(snap.fetched_at, o.now).round().max(0.0) as u64;
    let health = snap.shown_health(o.now, o.pulse_running, o.launched_at);
    let shown = snap.shown_windows(o.now, o.pulse_running, o.launched_at);
    let credit_total = shown.iter().find(|w| w.id == "period_all");
    let mut pools: Vec<Option<&str>> = Vec::new();
    for w in &shown {
        if !pools.contains(&w.pool.as_deref()) {
            pools.push(w.pool.as_deref());
        }
    }
    let mut windows = Vec::new();
    for pool in pools {
        let in_pool = || shown.iter().filter(move |w| w.pool.as_deref() == pool);
        let mut shares: Vec<&UsageWindow> = in_pool().filter(|w| w.is_share()).collect();
        shares.sort_by(|a, b| {
            let (x, y) = (a.percent_used.unwrap_or(-1.0), b.percent_used.unwrap_or(-1.0));
            y.total_cmp(&x).then_with(|| a.id.cmp(&b.id))
        });
        for w in in_pool().filter(|w| !w.is_share()).chain(shares) {
            windows.push(window(w, credit_total, o));
        }
    }
    let plan = snap.plan_label.trim();
    let id = snap.id;
    let rings = rings(&windows, |pool| !o.prefs.shows_pool(id, pool));
    Provider {
        id,
        name: snap.display_name.clone(),
        plan: (!plan.is_empty()).then(|| plan.to_owned()),
        enabled,
        health,
        stale: snap.is_stale(o.now, o.pulse_running, o.launched_at),
        health_message: snap.health_message(health, o.now, o.clock),
        web_session: snap.source == Source::OfficialUsagePage,
        fetched_at: Some(snap.fetched_at),
        age_seconds: Some(age),
        age_label: Some(age_label(age)),
        windows,
        rings,
    }
}

fn window(w: &UsageWindow, credit_total: Option<&UsageWindow>, o: &ReportOptions) -> Window {
    let kind = if w.is_share() {
        WindowKind::Share
    } else if w.is_cap() {
        WindowKind::Cap
    } else {
        WindowKind::Limit
    };
    let reset_text = match w.resets_at {
        _ if w.is_share() => None,
        Some(reset) if w.percent_used.is_none() && reset <= o.now => Some("Reset since the last update".to_owned()),
        Some(_) => Some(reset_label(w.resets_at, o.now, o.clock)).filter(|l| !l.is_empty()),
        None => None,
    };
    let forecast_text = forecast_label(w.forecast, o.now, o.clock);
    let share = credit_total.and_then(|total| {
        w.share_of_usage(total.percent_used).map(|(percent, label)| {
            ((percent * 10.0).round() / 10.0, format!("{label} {}", total.product_share_label()))
        })
    });
    Window {
        id: w.id.clone(),
        label: w.label.clone(),
        kind,
        pool: w.pool.clone(),
        percent_used: w.percent_used,
        resets_at: w.resets_at,
        reset_label: reset_text,
        forecast_at: forecast_text.as_ref().and(w.forecast),
        forecast_label: forecast_text,
        near_limit: w.is_near_limit(),
        share_percent: share.as_ref().map(|s| s.0),
        share_label: share.map(|s| s.1),
    }
}

fn kind_key(kind: WindowKind) -> &'static str {
    match kind {
        WindowKind::Limit => "limit",
        WindowKind::Cap => "cap",
        WindowKind::Share => "share",
    }
}

/// `pulse usage --json`: sorted keys, two-space indent, optional members left out, `percent_used` always present.
pub fn to_json(report: &UsageReport) -> String {
    let opt_time = |t: Option<SystemTime>| Json::from(t.map(iso8601));
    let mut root = obj([
        ("version", (JSON_VERSION as f64).into()),
        ("pulse_running", report.pulse_running.into()),
        ("stale", report.stale.into()),
        ("generated_at", iso8601(report.generated_at).into()),
        ("notice", report.notice.clone().into()),
    ]);
    let providers = report
        .providers
        .iter()
        .map(|p| {
            let windows = p
                .windows
                .iter()
                .map(|w| {
                    let mut j = obj([
                        ("id", w.id.as_str().into()),
                        ("label", w.label.as_str().into()),
                        ("kind", kind_key(w.kind).into()),
                        ("pool", w.pool.clone().into()),
                        ("resets_at", opt_time(w.resets_at)),
                        ("reset_label", w.reset_label.clone().into()),
                        ("forecast_at", opt_time(w.forecast_at)),
                        ("forecast_label", w.forecast_label.clone().into()),
                        ("near_limit", w.near_limit.into()),
                        ("share_percent", w.share_percent.into()),
                        ("share_label", w.share_label.clone().into()),
                    ]);
                    drop_nulls(&mut j);
                    j.set("percent_used", w.percent_used.into());
                    j
                })
                .collect();
            let mut j = obj([
                ("id", p.id.key().into()),
                ("name", p.name.as_str().into()),
                ("plan", p.plan.clone().into()),
                ("enabled", p.enabled.into()),
                ("health", p.health.key().into()),
                ("stale", p.stale.into()),
                ("health_message", p.health_message.clone().into()),
                ("fetched_at", opt_time(p.fetched_at)),
                ("age_seconds", p.age_seconds.map(|a| a as f64).into()),
                ("age_label", p.age_label.clone().into()),
            ]);
            drop_nulls(&mut j);
            j.set("windows", Json::Array(windows));
            j
        })
        .collect();
    drop_nulls(&mut root);
    root.set("providers", Json::Array(providers));
    root.to_pretty()
}

fn drop_nulls(j: &mut Json) {
    if let Json::Object(members) = j {
        members.retain(|(_, v)| !v.is_null());
    }
}

/// The text the Mac prints from Apple's `Date.formatted` has no narrow no-break spaces here, so this is plain already.
fn health_text(h: Health) -> &'static str {
    match h {
        Health::Ok => "ok",
        Health::Stale => "stale",
        Health::NeedsAuth => "needs sign-in",
        Health::MissingClient => "client missing",
        Health::ProviderError => "error",
        Health::NoData => "no data",
    }
}

/// `pulse usage`: a short summary for terminals and agents.
pub fn to_text(report: &UsageReport) -> String {
    let mut lines: Vec<String> = report.notice.iter().cloned().collect();
    if report.providers.is_empty() {
        if lines.is_empty() {
            lines.push("No enabled providers.".into());
        }
        return lines.join("\n");
    }
    if !lines.is_empty() {
        lines.push(String::new());
    }
    for (index, p) in report.providers.iter().enumerate() {
        if index > 0 {
            lines.push(String::new());
        }
        let mut header = p.name.clone();
        if let Some(plan) = &p.plan {
            header += &format!(" ({plan})");
        }
        if !p.enabled {
            header += " [disabled]";
        }
        header += &format!(" · {}", health_text(p.health));
        if let Some(age) = &p.age_label {
            header += &format!(" · {age}");
        }
        lines.push(header);
        if let Some(msg) = &p.health_message {
            lines.push(format!("  {msg}"));
        }
        let mut pools: Vec<Option<&str>> = Vec::new();
        for w in &p.windows {
            if !pools.contains(&w.pool.as_deref()) {
                pools.push(w.pool.as_deref());
            }
        }
        let named = pools.iter().any(Option::is_some);
        for pool in pools {
            let group: Vec<&Window> = p.windows.iter().filter(|w| w.pool.as_deref() == pool).collect();
            let indent = match pool {
                Some(name) if named => {
                    lines.push(format!("  {name}:"));
                    "    "
                }
                _ => "  ",
            };
            let (shares, limits): (Vec<&Window>, Vec<&Window>) =
                group.into_iter().partition(|w| w.kind == WindowKind::Share);
            for w in &limits {
                lines.extend(window_lines(w, if named { pool } else { None }, indent));
            }
            if shares.is_empty() {
                continue;
            }
            let total = limits.iter().find(|w| w.id == "period_all");
            if total.and_then(|t| t.percent_used) == Some(0.0) && shares.iter().all(|s| s.percent_used == Some(0.0)) {
                lines.push(format!("{indent}Usage by product: No usage this period"));
                continue;
            }
            let suffix = shares
                .iter()
                .find_map(|s| s.share_label.as_deref())
                .and_then(|label| label.split_once(' ').map(|(_, rest)| rest.to_owned()));
            let parts: Vec<String> = shares
                .iter()
                .map(|s| match &s.share_label {
                    Some(label) => format!("{} {}", s.label, label.split(' ').next().unwrap_or(label)),
                    None => format!("{} Unavailable", s.label),
                })
                .collect();
            let tail = suffix.map(|s| format!(" ({s})")).unwrap_or_default();
            lines.push(format!("{indent}Usage by product: {}{tail}", parts.join(", ")));
        }
    }
    lines.join("\n")
}

fn window_lines(w: &Window, pool: Option<&str>, indent: &str) -> Vec<String> {
    let mut label = w.label.clone();
    if let Some(rest) = pool.and_then(|p| label.strip_prefix(&format!("{p} · "))) {
        label = rest.to_owned();
    }
    if w.kind == WindowKind::Cap {
        label += " [cap]";
    }
    let mut parts = vec![w.percent_used.map_or("—".to_owned(), |u| format!("{}% used", u as i64))];
    if w.near_limit {
        parts.push("[near limit]".into());
    }
    if let Some(reset) = w.reset_label.as_deref().filter(|r| !r.is_empty()) {
        parts.push(format!("({reset})"));
    }
    let mut out = vec![format!("{indent}{label}: {}", parts.join(" "))];
    if let Some(forecast) = &w.forecast_label {
        out.push(format!("{indent}  {forecast}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::{CreditPeriod, Source};
    use crate::time::{FixedClock, add_secs, from_unix};

    const CLOCK: FixedClock = FixedClock { offset_secs: 0, hour24: false };

    fn now() -> SystemTime {
        from_unix(1_795_964_400.0) // 2026-11-29T15:00:00Z
    }

    fn claude() -> AccountSnapshot {
        let mut s = AccountSnapshot::new(
            ProviderId::Claude,
            "Ultra",
            Health::Ok,
            add_secs(now(), -60.0),
            Source::OfficialProtocol,
        );
        let week = add_secs(now(), 5.0 * 86_400.0);
        s.windows = vec![
            UsageWindow::new(
                "session_5h_five_hour",
                "Current session",
                Some(14.0),
                Some(add_secs(now(), 3.0 * 3600.0 + 42.0 * 60.0)),
            ),
            UsageWindow {
                forecast: Some(add_secs(now(), 4.0 * 86_400.0)),
                ..UsageWindow::new("weekly_all_seven_day", "All models", Some(57.0), Some(week))
            },
            UsageWindow::new("weekly_model_seven_day_opus", "Opus", Some(11.0), Some(week)),
        ];
        s
    }

    fn grok(total: f64, build: f64, chat: f64) -> AccountSnapshot {
        let mut s =
            AccountSnapshot::new(ProviderId::Grok, "xAI", Health::Ok, add_secs(now(), -60.0), Source::CliStatus);
        let reset = Some(add_secs(now(), 86_400.0));
        s.windows = vec![
            UsageWindow {
                credit_period: Some(CreditPeriod::Weekly),
                ..UsageWindow::new("period_all", "Credits (weekly)", Some(total), reset)
            },
            UsageWindow::new("period_GrokChat", "Grok Chat", Some(chat), reset),
            UsageWindow::new("period_GrokBuild", "Grok Build", Some(build), reset),
        ];
        s
    }

    fn opts<'a>(prefs: &'a AccountPrefs, running: bool) -> ReportOptions<'a> {
        ReportOptions {
            prefs,
            pulse_running: running,
            launched_at: None,
            now: now(),
            include_disabled: false,
            filter: None,
            clock: &CLOCK,
        }
    }

    fn saved(list: Vec<AccountSnapshot>) -> [Option<AccountSnapshot>; 4] {
        let mut all: [Option<AccountSnapshot>; 4] = Default::default();
        for s in list {
            let i = s.id as usize;
            all[i] = Some(s);
        }
        all
    }

    #[test]
    fn documented_json_shape() {
        let prefs = AccountPrefs::default();
        let all = saved(vec![claude()]);
        let mut o = opts(&prefs, true);
        let only = [ProviderId::Claude];
        o.filter = Some(&only);
        let json = Json::parse(&to_json(&build(Some(&all), &o))).unwrap();
        assert_eq!(json.get("version").as_f64(), Some(1.0));
        assert_eq!(json.get("generated_at").as_str(), Some("2026-11-29T15:00:00Z"));
        assert!(json.get("notice").is_null());
        let p = &json.get("providers").items()[0];
        assert_eq!(p.get("health").as_str(), Some("ok"));
        assert_eq!(p.get("age_label").as_str(), Some("1 min ago"));
        assert_eq!(p.get("fetched_at").as_str(), Some("2026-11-29T14:59:00Z"));
        let w = p.get("windows").items();
        assert_eq!(w[0].get("reset_label").as_str(), Some("Resets in 3h 42m"));
        assert_eq!(w[1].get("forecast_label").as_str(), Some("At this rate you hit the limit Thu 3 PM"));
        assert_eq!(w[1].get("forecast_at").as_str(), Some("2026-12-03T15:00:00Z"));
        assert_eq!(w[2].get("kind").as_str(), Some("cap"));
        assert!(w[2].members().unwrap().iter().all(|(k, _)| k != "forecast_at"), "optional keys left out");
    }

    #[test]
    fn elapsed_resets_and_unknown_numbers_are_null() {
        let prefs = AccountPrefs::default();
        let mut c = claude();
        c.windows[0].resets_at = Some(add_secs(now(), -1.0));
        let all = saved(vec![c]);
        let report = build(Some(&all), &opts(&prefs, true));
        let w = &report.providers[0].windows[0];
        assert_eq!(
            (w.percent_used, w.reset_label.as_deref(), w.near_limit),
            (None, Some("Reset since the last update"), false)
        );
        let json = Json::parse(&to_json(&report)).unwrap();
        let first = &json.get("providers").items()[0].get("windows").items()[0];
        assert!(first.members().unwrap().iter().any(|(k, v)| k == "percent_used" && v.is_null()));
    }

    #[test]
    fn not_running_marks_everything_stale_and_drops_forecasts() {
        let prefs = AccountPrefs::default();
        let all = saved(vec![claude()]);
        let report = build(Some(&all), &opts(&prefs, false));
        assert!(report.stale && report.notice.as_deref() == Some("Pulse is not running; showing last saved readings."));
        let p = &report.providers[0];
        assert_eq!(p.health, Health::Stale);
        assert!(p.windows.iter().all(|w| w.forecast_label.is_none()));
        assert_eq!(report.providers.iter().filter(|p| p.health == Health::NoData).count(), 3);
    }

    #[test]
    fn nothing_saved() {
        let prefs = AccountPrefs::default();
        let report = build(None, &opts(&prefs, false));
        assert!(report.providers.is_empty() && report.stale);
        assert_eq!(
            to_text(&report),
            "Pulse is not running and has no saved usage data. Open Pulse to start tracking usage."
        );
    }

    #[test]
    fn grok_shares_in_text_and_json() {
        let prefs = AccountPrefs::default();
        let all = saved(vec![grok(39.0, 30.0, 9.0)]);
        let o = ReportOptions { filter: Some(&[ProviderId::Grok]), ..opts(&prefs, true) };
        let report = build(Some(&all), &o);
        let ids: Vec<&str> = report.providers[0].windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["period_all", "period_GrokBuild", "period_GrokChat"], "shares fullest first");
        assert_eq!(report.providers[0].windows[1].share_percent, Some(76.9));
        let text = to_text(&report);
        assert!(text.contains("  Credits (weekly): 39% used (Resets Mon 3:00 PM)"), "{text}");
        assert!(text.contains("  Usage by product: Grok Build 77%, Grok Chat 23% (of this week’s usage)"), "{text}");
        let idle = saved(vec![grok(0.0, 0.0, 0.0)]);
        assert!(to_text(&build(Some(&idle), &o)).contains("Usage by product: No usage this period"));
    }

    #[test]
    fn pools_in_text() {
        let prefs = AccountPrefs::default();
        let mut agy = AccountSnapshot::new(ProviderId::Antigravity, "Google", Health::Ok, now(), Source::CliStatus);
        let reset = Some(add_secs(now(), 3600.0));
        agy.windows = vec![
            UsageWindow { pool: Some("Gemini".into()), ..UsageWindow::new("g5", "Gemini · 5-hour", Some(0.0), reset) },
            UsageWindow {
                pool: Some("Gemini".into()),
                ..UsageWindow::new("weekly_model_x", "Gemini 4 Argon · weekly", Some(99.0), reset)
            },
            UsageWindow {
                pool: Some("Claude and GPT".into()),
                ..UsageWindow::new("c5", "Claude and GPT · 5-hour", None, None)
            },
        ];
        let all = saved(vec![agy]);
        let text = to_text(&build(
            Some(&all),
            &ReportOptions { filter: Some(&[ProviderId::Antigravity]), ..opts(&prefs, true) },
        ));
        assert_eq!(
            text,
            "Antigravity (Google) · ok · just now\n  Gemini:\n    5-hour: 0% used (Resets in 1h 0m)\n    Gemini 4 Argon · weekly [cap]: 99% used [near limit] (Resets in 1h 0m)\n  Claude and GPT:\n    5-hour: —"
        );
    }

    #[test]
    fn order_enabled_and_filter() {
        let prefs = AccountPrefs {
            order: vec![ProviderId::Grok, ProviderId::Claude, ProviderId::Codex, ProviderId::Antigravity],
            enabled: vec![ProviderId::Claude, ProviderId::Grok],
            hidden_pools: vec![],
        };
        let all = saved(vec![claude(), grok(1.0, 1.0, 0.0)]);
        let ids = |o: &ReportOptions| build(Some(&all), o).providers.iter().map(|p| p.id).collect::<Vec<_>>();
        assert_eq!(ids(&opts(&prefs, true)), [ProviderId::Grok, ProviderId::Claude]);
        assert_eq!(ids(&ReportOptions { include_disabled: true, ..opts(&prefs, true) }).len(), 4);
        let report = build(Some(&all), &ReportOptions { filter: Some(&[ProviderId::Codex]), ..opts(&prefs, true) });
        assert_eq!((report.providers[0].health, report.providers[0].enabled), (Health::NoData, false));
        assert!(to_text(&report).starts_with("Codex [disabled] · no data\n  No reading saved yet"));
    }
}
