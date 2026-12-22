//! What needs you on a ring (the Inbox's waiting threads, the agents' waits and failures), by key, so the ring can pulse
//! when something joins. Ported from `Sources/Pulse/Arrivals.swift`.

use std::collections::HashSet;
use std::f64::consts::TAU;
use std::hash::Hash;

pub struct Arrivals<K> {
    last: HashSet<K>,
}

impl<K> Default for Arrivals<K> {
    fn default() -> Self {
        Arrivals { last: HashSet::new() }
    }
}

impl<K: Eq + Hash> Arrivals<K> {
    /// Whether a key is new since the last reading. `None` (the source can't be read just now) keeps the last one, so a
    /// reconnect doesn't count everything again.
    pub fn update(&mut self, now: Option<HashSet<K>>) -> bool {
        let Some(now) = now else { return false };
        let new = !now.is_subset(&self.last);
        self.last = now;
        new
    }
}

/// How long a ring pulses after an arrival before it's solid again: moving all day would cost CPU all day.
pub const LENGTH_SECS: f64 = 15.0;
pub const PERIOD_SECS: f64 = 1.5;

/// How far the pulse has swelled `t` seconds after the arrival: from 0 up to 1 and back each `PERIOD_SECS`, and 0
/// outside `LENGTH_SECS`, which is whole periods so it ends at rest.
pub fn swell(t: f64) -> f64 {
    if t > 0.0 && t < LENGTH_SECS { (1.0 - (TAU * t / PERIOD_SECS).cos()) / 2.0 } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_something_that_joins_counts() {
        let mut arrivals = Arrivals::default();
        let set = |keys: &[&'static str]| Some(keys.iter().copied().collect::<HashSet<_>>());
        assert!(arrivals.update(set(&["a"])), "the first waiting thread");
        assert!(!arrivals.update(set(&["a"])), "still the same one");
        assert!(!arrivals.update(None), "the source can't be read: no change");
        assert!(!arrivals.update(set(&["a"])), "back, as it was");
        assert!(arrivals.update(set(&["a", "b"])), "another joins");
        assert!(!arrivals.update(set(&["b"])), "one leaves");
        assert!(arrivals.update(set(&["c"])), "one leaves as another joins: the count stays, still new");
        assert!(!arrivals.update(set(&[])));
        assert!(arrivals.update(set(&["c"])), "answered, then asked again");
    }

    #[test]
    fn the_pulse_ends_at_rest() {
        assert_eq!([swell(0.0), swell(-1.0), swell(LENGTH_SECS + 1.0)], [0.0; 3]);
        assert!((swell(PERIOD_SECS / 2.0) - 1.0).abs() < 1e-9);
        assert!(swell(LENGTH_SECS - 0.001) < 0.001, "no jump as it stops");
        assert_eq!((LENGTH_SECS / PERIOD_SECS).fract(), 0.0);
    }
}
