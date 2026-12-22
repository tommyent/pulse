//! What the UI draws and the CLI prints: one ready-made report per moment, the same for both, as on the Mac
//! (`UsageReport.swift`, the `pulse usage --json` format, version 1). Every label is final text: the UI never formats
//! a time, a percentage rule or a health message itself.

use std::time::SystemTime;

/// The four providers, in their default order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProviderId {
    Claude,
    Codex,
    Grok,
    Antigravity,
}

impl ProviderId {
    pub const ALL: [ProviderId; 4] = [Self::Claude, Self::Codex, Self::Grok, Self::Antigravity];

    /// The stable id used in files and in `pulse usage` (`claude`, `codex`, `grok`, `antigravity`).
    pub fn key(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Grok => "grok",
            Self::Antigravity => "antigravity",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
            Self::Grok => "Grok",
            Self::Antigravity => "Antigravity",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|id| id.key() == key)
    }
}

/// A provider's state as shown at the report's moment. `Stale` covers an old or failed reading that keeps its last numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    Ok,
    Stale,
    NeedsAuth,
    MissingClient,
    ProviderError,
    /// No reading saved yet.
    NoData,
}

impl Health {
    /// The value in `pulse usage --json` (`ok`, `stale`, `needs_auth`, `missing_client`, `provider_error`, `no_data`).
    pub fn key(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Stale => "stale",
            Self::NeedsAuth => "needs_auth",
            Self::MissingClient => "missing_client",
            Self::ProviderError => "provider_error",
            Self::NoData => "no_data",
        }
    }
}

/// What a window is. Rings place windows by kind, never by provider or model name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowKind {
    /// A general limit: a 5-hour session, a week, Grok's credit period.
    Limit,
    /// A limit on one model beside the general ones (Claude's per-model week, an Antigravity model's own limit).
    Cap,
    /// A product's part of Grok's credits, not a limit of its own: never drawn as an arc, never "left".
    Share,
}

/// One limit as shown at the report's moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// Stable within a provider (`session_5h_five_hour`, `weekly_all_seven_day`, `period_GrokBuild`, …).
    pub id: String,
    /// "Current session", "All models", "Opus", "Gemini · 5-hour".
    pub label: String,
    pub kind: WindowKind,
    /// The group of models sharing this limit, where a provider has several (Antigravity: "Gemini", "Claude and GPT").
    pub pool: Option<String>,
    /// 0–100. `None`: unknown, or the reset has passed since the reading (then `reset_label` says so).
    pub percent_used: Option<f64>,
    pub resets_at: Option<SystemTime>,
    /// "Resets in 3h 42m", "Resets Sat 6:00 AM", "Reset since the last update". `None` for shares and windows without a reset.
    pub reset_label: Option<String>,
    /// Only from a fresh reading whose pace reaches the limit before the reset.
    pub forecast_at: Option<SystemTime>,
    /// "At this rate you hit the limit Fri 2 PM".
    pub forecast_label: Option<String>,
    /// At or over 98% used (never for a share): the ring's badge and the card's warning.
    pub near_limit: bool,
    /// Shares only: this product's share of the credits spent so far this period (76.9).
    pub share_percent: Option<f64>,
    /// Shares only: "77% of this week’s usage".
    pub share_label: Option<String>,
}

impl Window {
    /// For drawing an arc or a bar: 0–100, used or (with "Show what's left") 100 − used; a share always reads as used.
    pub fn percent_shown(&self, remaining: bool) -> Option<f64> {
        let used = self.percent_used?.clamp(0.0, 100.0);
        Some(if remaining && self.kind != WindowKind::Share { 100.0 - used } else { used })
    }

    /// For printing: whole percents as the Mac, the alerts and `pulse usage` count them. 98.4% used is "98% used" and
    /// so "2% left" (never 1.6 shown as 1), so the two always add up to 100.
    pub fn whole_percent(&self, remaining: bool) -> Option<u8> {
        let used = self.percent_used?.clamp(0.0, 100.0) as u8;
        Some(if remaining && self.kind != WindowKind::Share { 100 - used } else { used })
    }
}

/// One ring on the rail. A provider has one ring per pool; Antigravity has one for Gemini and one for Claude and GPT.
/// Arcs are indexes into the provider's `windows`.
#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    /// `None` for a provider without pools.
    pub pool: Option<String>,
    /// The pool's place among its provider's pools: picks the ring's colour, stable across refreshes.
    pub color_index: usize,
    /// The shortest general limit, usually the 5-hour session.
    pub outer: Option<usize>,
    /// The next limit, usually the week; or a cap when there is only one general limit.
    pub inner: Option<usize>,
    /// The disc behind the logo: the fullest per-model cap left over.
    pub disc: Option<usize>,
    /// The longest general limit (usually the week) is at or over 98%: the tucked rail's tick turns red.
    pub longest_limit_spent: bool,
    /// Any window of this ring's pool is at or over 98%, drawn or not (a fourth cap too): the ring's badge.
    pub near_limit: bool,
    /// What Narrator reads for the ring, used percentages ("Current session 14% used, resets in 3h 42m; …").
    pub spoken_used: String,
    /// The same with "Show what's left" on ("Current session has 86% left, …").
    pub spoken_left: String,
}

/// One provider's card and rings.
#[derive(Clone, Debug, PartialEq)]
pub struct Provider {
    pub id: ProviderId,
    pub name: String,
    /// "Ultra", "ChatGPT Pro", "xAI". `None` when the provider gives nothing.
    pub plan: Option<String>,
    /// Switched on in Settings → Accounts.
    pub enabled: bool,
    pub health: Health,
    /// Old, failed or from before this launch: the UI dims the ring and keeps the numbers.
    pub stale: bool,
    /// Why there are no fresh numbers: "Run `codex login` in a terminal", "Stale — last updated 2:14 PM. Claude didn't answer".
    pub health_message: Option<String>,
    /// Read through a sign-in made with Connect…, not the CLI's own.
    pub web_session: bool,
    pub fetched_at: Option<SystemTime>,
    pub age_seconds: Option<u64>,
    /// "1 min ago", "2 hr 5 min ago".
    pub age_label: Option<String>,
    /// Grouped by pool in the provider's order; within a pool, limits and caps first, then shares, fullest first.
    pub windows: Vec<Window>,
    /// Never empty: a provider with no numbers still has its ring.
    pub rings: Vec<Ring>,
}

/// Everything the UI shows at one moment. Cheap to build: no file or network access.
#[derive(Clone, Debug, PartialEq)]
pub struct UsageReport {
    pub generated_at: SystemTime,
    /// Only meaningful to the CLI: whether the Pulse app is running. Always true inside the app.
    pub pulse_running: bool,
    /// True when no reading exists yet or any listed provider is stale.
    pub stale: bool,
    /// "Pulse is running, but hasn't saved a usage reading yet. Try again in a moment."
    pub notice: Option<String>,
    /// In the order set in Settings → Accounts.
    pub providers: Vec<Provider>,
    /// A refresh pass is running (the UI's refresh button spins).
    pub refreshing: bool,
}

/// Settings → Accounts, owned and saved by the core.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountPrefs {
    /// Providers in their display order; every provider appears exactly once.
    pub order: Vec<ProviderId>,
    pub enabled: Vec<ProviderId>,
    /// `"<provider>.<pool>"` for a later pool whose ring is switched off (the first pool goes with its provider's switch).
    pub hidden_pools: Vec<String>,
}

impl Default for AccountPrefs {
    fn default() -> Self {
        Self { order: ProviderId::ALL.to_vec(), enabled: ProviderId::ALL.to_vec(), hidden_pools: Vec::new() }
    }
}

impl AccountPrefs {
    pub fn is_enabled(&self, id: ProviderId) -> bool {
        self.enabled.contains(&id)
    }

    pub fn shows_pool(&self, id: ProviderId, pool: &str) -> bool {
        !self.hidden_pools.iter().any(|p| p.split_once('.') == Some((id.key(), pool)))
    }
}
