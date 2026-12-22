//! The boundary between the core and the UI. The UI holds an `Arc<dyn UsageService>` and nothing else from the core:
//! `StubService` until the real one exists, then the real one, with no change on the UI side.

use crate::model::{AccountPrefs, ProviderId, UsageReport, Window};
use std::time::SystemTime;

/// How often the core refreshes by itself once started, as on the Mac.
pub const REFRESH_INTERVAL_SECS: u64 = 120;

/// Something changed; read `report` again for the details.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    RefreshStarted,
    /// One provider's reading landed (fresh or failed) during a pass.
    ProviderUpdated(ProviderId),
    RefreshFinished,
    /// These windows just reached 98, 99 or 100% used, as they were at that moment (a later `report` may already show
    /// them reset). Each step is announced once per reset period; the UI shows its own alert (never a toast) naming them.
    NearLimit {
        provider: ProviderId,
        windows: Vec<Window>,
    },
}

/// Called on a core worker thread, never the UI thread: forward to the UI's event loop (for egui,
/// `ctx.request_repaint()`) and return quickly.
pub type Listener = Box<dyn Fn(Event) + Send + Sync>;

pub trait UsageService: Send + Sync {
    /// Starts the background refresh loop (a pass now, then every `REFRESH_INTERVAL_SECS`). Calling it again does nothing.
    fn start(&self);

    /// Everything to draw at `now`, for the enabled providers in the user's order. Memory only, so call it on every repaint
    /// or once a minute for the countdowns; labels like "Resets in 51 min" depend on `now`.
    fn report(&self, now: SystemTime) -> UsageReport;

    /// The same with the providers switched off too (each with `enabled: false`), for Settings → Accounts.
    fn report_all(&self, now: SystemTime) -> UsageReport;

    /// The Refresh button, and only that: it also lets Antigravity run again after a sign-out or failed runs paused it.
    /// Starts a pass at once, or marks one to follow the pass already running. Never blocks.
    fn refresh(&self);

    /// An ordinary pass now, after a sign-in or a sign-out: unlike `refresh` it leaves a paused Antigravity paused.
    fn recheck(&self) {}

    /// Drops an account's last reading: signed out on request, its old numbers mustn't stay on as stale.
    fn forget(&self, _: ProviderId) {}

    fn prefs(&self) -> AccountPrefs;

    /// Saves Settings → Accounts. A newly enabled provider is fetched at once by an ordinary pass (not `refresh`, which
    /// would also wake a paused Antigravity).
    fn set_prefs(&self, prefs: AccountPrefs);

    /// Replaces the listener. One listener; the UI fans out itself.
    fn set_listener(&self, listener: Listener);
}
