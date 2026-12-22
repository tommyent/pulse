//! Break reminders without any drawing or system calls, as the Mac's `Breaks.swift`: the settings, the schedule, the
//! history, the ideas, and what the break screen draws. Moments are Unix seconds, passed in, so the tests can run a day
//! in a millisecond.

mod controller;
mod history;
pub mod ideas;
pub mod scene;
mod schedule;
mod settings;

pub use controller::{Breaks, Countdown, Output, Simulated};
pub use history::{History, HistoryRow, HistoryView, Record};
pub use ideas::BreakIdea;
pub use scene::{Backdrop, BreakAction, BreakScreen, Collection, Colors, Holiday};
pub use schedule::{Clocks, Event, NO_END, Outcome, Phase, Remaining, Schedule};
pub use settings::{AwayMode, BreakSettings};

use crate::time::{LocalClock, clock_label, try_from_unix};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BreakKind {
    Micro,
    Long,
}

impl BreakKind {
    pub fn key(self) -> &'static str {
        match self {
            BreakKind::Micro => "micro",
            BreakKind::Long => "long",
        }
    }

    pub fn from_key(key: &str) -> Option<BreakKind> {
        [BreakKind::Micro, BreakKind::Long].into_iter().find(|k| k.key() == key)
    }
}

/// "5-min break" / "20-sec break".
pub fn length_label(seconds: f64) -> String {
    if seconds >= 60.0 {
        format!("{}-min break", (seconds / 60.0) as u32)
    } else {
        format!("{}-sec break", seconds as u32)
    }
}

/// What follows "paused until": "3:05 PM", or "you resume" for a pause with no end.
pub fn pause_end(until: f64, clock: &dyn LocalClock) -> String {
    match try_from_unix(until) {
        Some(at) if until < NO_END => clock_label(at, clock),
        _ => "you resume".into(),
    }
}

/// "Next: micro in 7 min", or "Next: long in 7 min" when the long break comes first or takes the micro's place.
pub fn next_break_text(micro: f64, long: Option<f64>, now: f64) -> String {
    let until = |at: f64| {
        let s = (at - now).max(0.0);
        if s < 60.0 {
            return "under a minute".to_owned();
        }
        let m = (s / 60.0).ceil() as u64;
        match (m / 60, m % 60) {
            (0, m) => format!("{m} min"),
            (h, 0) => format!("{h} h"),
            (h, m) => format!("{h} h {m} min"),
        }
    };
    match long {
        Some(long) if long - micro <= schedule::MERGE => format!("Next: long in {}", until(micro.min(long))),
        _ => format!("Next: micro in {}", until(micro)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::FixedClock;

    #[test]
    fn labels() {
        assert_eq!((length_label(300.0), length_label(20.0)), ("5-min break".into(), "20-sec break".into()));
        let clock = |hour24| FixedClock { offset_secs: -5 * 3600, hour24 };
        let at = crate::time::unix_secs(crate::time::parse_iso8601("2026-12-22T20:05:59Z").unwrap());
        assert_eq!(pause_end(at, &clock(false)), "3:05 PM");
        assert_eq!(pause_end(at, &clock(true)), "15:05");
        assert_eq!(pause_end(NO_END, &clock(false)), "you resume");
    }

    #[test]
    fn next_break() {
        let at = |m: f64| m * 60.0;
        let text = |micro: f64, long: Option<f64>| next_break_text(at(micro), long.map(at), at(100.0));
        assert_eq!(text(107.0, Some(142.0)), "Next: micro in 7 min");
        assert_eq!(text(100.5, None), "Next: micro in under a minute");
        assert_eq!(text(165.0, None), "Next: micro in 1 h 5 min");
        assert_eq!(text(160.0, None), "Next: micro in 1 h");
        // the long break takes the micro's place when they fall together, and goes first when it's sooner
        assert_eq!(text(107.0, Some(107.0)), "Next: long in 7 min");
        assert_eq!(text(107.0, Some(108.5)), "Next: long in 7 min");
        assert_eq!(text(120.0, Some(105.0)), "Next: long in 5 min");
    }
}
