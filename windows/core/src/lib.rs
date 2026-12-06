//! Pulse for Windows, the core: usage models, each provider's reader, saved readings and the report the UI and
//! `pulse usage` show. The UI depends on `UsageService` and the `model` types only.

pub mod labels;
pub mod model;
pub mod rings;
pub mod service;
pub mod stub;

pub use model::{AccountPrefs, Health, Provider, ProviderId, Ring, UsageReport, Window, WindowKind};
pub use service::{Event, Listener, REFRESH_INTERVAL_SECS, UsageService};
pub use stub::{Scenario, StubService};
