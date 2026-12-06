//! The boundary between the core and the UI. The UI holds an `Arc<dyn UsageService>` and nothing else from the core:
//! `StubService` until the real one exists, then the real one, with no change on the UI side.

use crate::model::{AccountPrefs, ProviderId, UsageReport};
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
    /// These windows just reached 98, 99 or 100% used. Each step is announced once per reset period; the UI shows its
    /// own alert (never a toast) naming them.
    NearLimit {
        provider: ProviderId,
        window_ids: Vec<String>,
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

    /// Starts a pass at once (the Refresh button), or marks one to follow the pass already running. Never blocks.
    fn refresh(&self);

    fn prefs(&self) -> AccountPrefs;

    /// Saves Settings → Accounts. A newly enabled provider is fetched in the next pass; `refresh` to fetch it now.
    fn set_prefs(&self, prefs: AccountPrefs);

    /// Replaces the listener. One listener; the UI fans out itself.
    fn set_listener(&self, listener: Listener);
}
