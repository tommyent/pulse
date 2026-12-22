//! The voice shortcut: a tap toggles the microphone, a hold listens until release, and a quick second tap, released as
//! a tap, ends the call.

use std::time::Duration;

const DOUBLE_TAP: Duration = Duration::from_millis(400);
const HOLD: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Start,
    Unmute,
    Mute,
    End,
}

struct Press {
    at: Duration,
    mutes_on_tap: bool,
    may_double: bool,
    second: bool,
}

#[derive(Default)]
pub struct Gesture {
    press: Option<Press>,
    /// A tap on a running call: a quick second tap ends the call.
    last_tap: Option<Duration>,
}

impl Gesture {
    pub fn down(&mut self, at: Duration, on_call: bool, muted: bool) -> Option<Action> {
        if self.press.is_some() {
            return None; // repeated key-down events are still one gesture
        }
        // A quick second press is only a candidate: held, it's push-to-talk as usual, so its release decides.
        let second = self.last_tap.take().is_some_and(|tap| on_call && at.saturating_sub(tap) <= DOUBLE_TAP);
        // A tap that starts a call never counts toward ending it.
        self.press = Some(Press { at, mutes_on_tap: on_call && !muted, may_double: on_call, second });
        match (on_call, muted) {
            (false, _) => Some(Action::Start),
            (true, true) => Some(Action::Unmute),
            (true, false) => None,
        }
    }

    pub fn up(&mut self, at: Duration) -> Option<Action> {
        let press = self.press.take()?;
        if at.saturating_sub(press.at) > HOLD {
            return Some(Action::Mute);
        }
        if press.second {
            return Some(Action::End);
        }
        if press.may_double {
            self.last_tap = Some(at);
        }
        press.mutes_on_tap.then_some(Action::Mute)
    }

    /// An ended call or a rebound shortcut must not leave a release aimed at a different call. True while it was held:
    /// the microphone should close.
    pub fn cancel(&mut self) -> bool {
        self.last_tap = None;
        self.press.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_hold_is_over_half_a_second_and_a_second_tap_within_400_ms() {
        for (held, action) in [(500, None), (501, Some(Action::Mute))] {
            let mut g = Gesture::default();
            g.down(ms(0), true, true);
            assert_eq!(g.up(ms(held)), action, "{held} ms");
        }
        for (later, action) in [(400, Some(Action::End)), (401, None)] {
            let mut g = Gesture::default();
            g.down(ms(0), true, true);
            g.up(ms(100));
            g.down(ms(100 + later), true, true);
            assert_eq!(g.up(ms(150 + later)), action, "{later} ms");
        }
    }

    #[test]
    fn a_tap_toggles_and_a_hold_talks() {
        let mut g = Gesture::default();
        assert_eq!(g.down(ms(1000), false, true), Some(Action::Start), "a fresh press starts even after a mute");
        assert_eq!(g.up(ms(1100)), None, "a short starting tap leaves voice on");
        assert_eq!(g.down(ms(2000), true, false), None);
        assert_eq!(g.up(ms(2100)), Some(Action::Mute), "a tap pauses the microphone and keeps the call");
        assert_eq!(g.down(ms(3000), false, false), Some(Action::Start));
        assert_eq!(g.up(ms(4000)), Some(Action::Mute), "a held start mutes on release, even while connecting");
        assert_eq!(g.down(ms(5000), true, true), Some(Action::Unmute));
        assert_eq!(g.down(ms(5800), true, false), None, "a key repeat doesn't restart the hold");
        assert_eq!(g.up(ms(6000)), Some(Action::Mute));
        assert_eq!(g.up(ms(6100)), None, "a repeated release does nothing");
        assert_eq!(g.down(ms(9000), true, true), Some(Action::Unmute));
        assert_eq!(g.up(ms(9500)), None, "half a second is still a tap");
    }

    #[test]
    fn a_cancelled_press_leaves_nothing_behind() {
        let mut g = Gesture::default();
        g.down(ms(10_000), true, false);
        assert!(g.cancel());
        assert_eq!(g.up(ms(11_000)), None);
        assert!(!g.cancel());
        assert_eq!(g.down(ms(12_000), false, true), Some(Action::Start));
        assert_eq!(g.up(ms(13_000)), Some(Action::Mute));
    }

    #[test]
    fn a_quick_second_tap_ends_the_call() {
        let mut g = Gesture::default();
        let mut tap = |down: u64, up: u64, on_call, muted| (g.down(ms(down), on_call, muted), g.up(ms(up)));
        assert_eq!(tap(20_000, 20_100, true, false), (None, Some(Action::Mute)));
        assert_eq!(tap(20_300, 20_400, true, true), (Some(Action::Unmute), Some(Action::End)));
        assert_eq!(tap(21_000, 21_100, true, true), (Some(Action::Unmute), None));
        assert_eq!(tap(21_500, 21_600, true, false), (None, Some(Action::End)), "0.4 s apart is still quick");
        assert_eq!(tap(30_000, 30_100, true, false), (None, Some(Action::Mute)));
        assert_eq!(tap(30_200, 31_200, true, true), (Some(Action::Unmute), Some(Action::Mute)), "held, it talks");
        assert_eq!(tap(40_000, 40_100, false, false), (Some(Action::Start), None));
        assert_eq!(tap(40_300, 40_400, true, false), (None, Some(Action::Mute)), "the starting tap never counts");
        assert_eq!(tap(41_000, 41_100, true, true), (Some(Action::Unmute), None), "a slow second tap is a tap");
        assert_eq!(tap(42_000, 43_000, true, false), (None, Some(Action::Mute)));
        assert_eq!(tap(43_200, 43_300, true, true), (Some(Action::Unmute), None), "nor does a hold count");
        assert!(!g.cancel());
        assert_eq!((g.down(ms(43_500), true, false), g.up(ms(43_600))), (None, Some(Action::Mute)));
    }
}
