//! Pulse for Windows, the core: usage models, each provider's reader, saved readings and the report the UI and
//! `pulse usage` show. The UI depends on `UsageService` and the `model` types only.

pub mod agents;
pub mod battery;
pub mod breaks;
pub mod http;
pub mod inbox;
pub mod json;
pub mod labels;
pub mod live;
pub mod model;
pub mod pet;
pub mod providers;
pub mod report;
pub mod rings;
pub mod service;
pub mod signals;
pub mod snapshot;
pub mod storage;
pub mod stub;
pub mod themes;
pub mod time;
pub mod updates;
pub mod usage_command;

pub use http::{HttpClient, UreqClient};
pub use live::{LiveService, OpenError};
pub use model::{AccountPrefs, Health, Provider, ProviderId, Ring, UsageReport, Window, WindowKind};
pub use service::{Event, Listener, REFRESH_INTERVAL_SECS, UsageService};
pub use stub::{Scenario, StubService};
