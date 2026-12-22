//! The quiet rules, and when Pulse's own sound and centre-screen alert fire. Ported from `AgentHold` and
//! `AgentNotifier` in `Sources/Pulse/Agents.swift`.

use super::{Agent, AgentSettings, Wait, elapsed};
use crate::time::secs_between;
use std::collections::HashMap;
use std::time::SystemTime;

/// A quiet rule that is holding the agents pop-up, Pulse's own sound and its alert right now; a call, only the sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentHold {
    Locked,
    OnBreak,
    VoiceCall,
    Call,
}

impl AgentHold {
    /// The rule in force. A break on screen holds always, with no switch. The rules that hold everything go before a
    /// call, which holds only the sound. `microphone` is read only when no rule before it holds.
    pub fn current(
        s: &AgentSettings,
        locked: bool,
        on_break: bool,
        voice_call: bool,
        microphone: impl FnOnce() -> bool,
    ) -> Option<AgentHold> {
        if s.hold_while_locked && locked {
            Some(AgentHold::Locked)
        } else if on_break {
            Some(AgentHold::OnBreak)
        } else if s.hold_during_calls && voice_call {
            Some(AgentHold::VoiceCall)
        } else if s.hold_during_calls && microphone() {
            Some(AgentHold::Call)
        } else {
            None
        }
    }

    /// Whether the rule holds the pop-up and the alert as well as the sound. A call holds only the sound.
    pub fn holds_all(self) -> bool {
        matches!(self, AgentHold::Locked | AgentHold::OnBreak)
    }

    /// A break holds while it's on screen and for 3 s after it, until the app that was in front is back.
    pub fn break_holds(on_screen: bool, ended: Option<SystemTime>, now: SystemTime) -> bool {
        on_screen || ended.is_some_and(|ended| secs_between(ended, now) < 3.0)
    }

    /// The rule the ring and the card explain: a call, and only while a sound is chosen, the one thing a call holds.
    pub fn explained(rule: Option<AgentHold>, sound: bool) -> Option<AgentHold> {
        rule.filter(|rule| sound && !rule.holds_all())
    }

    /// The card's last line while the rule holds.
    pub fn line(self) -> Option<&'static str> {
        match self {
            AgentHold::Call => Some("The sound waits for your call to end"),
            AgentHold::VoiceCall => Some("The sound waits for your voice call to end"),
            AgentHold::Locked | AgentHold::OnBreak => None,
        }
    }

    /// The alert's second line once the rule that held it is over. A call holds no alert.
    pub fn after(self) -> Option<&'static str> {
        match self {
            AgentHold::Locked => Some("While the screen was locked"),
            AgentHold::OnBreak => Some("During your break"),
            AgentHold::Call | AgentHold::VoiceCall => None,
        }
    }
}

/// What to do now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Notice {
    /// Play the chosen sound.
    pub sound: bool,
    /// Show the alert, or leave the open one up.
    pub alert: bool,
    /// The rule that held this alert back.
    pub after: Option<AgentHold>,
    /// The alert without its system sound: a call is on.
    pub quiet: bool,
}

/// Decides when the sound and the alert fire. The sound comes once as a wait begins. The alert comes once a wait it
/// hasn't announced passes the chosen minutes, and then covers everyone who needs you, so each wait is announced once.
/// While a quiet rule holds, neither fires; afterwards one alert (or, with the alert off, one sound) covers whoever
/// still needs you. A call holds only the sound: the alert comes on time without its system sound.
#[derive(Default)]
pub struct AgentNotifier {
    /// By block: the wait whose sound has played or was held.
    sounded: HashMap<String, Wait>,
    /// By block: the wait an alert has covered.
    alerted: HashMap<String, Wait>,
    /// The rule that last held a sound or an alert.
    held_back: Option<AgentHold>,
    /// By block: the wait whose sound a hold kept back.
    owed_sound: HashMap<String, Wait>,
}

impl AgentNotifier {
    /// `needing`: the agents that need you now (`AgentBoard::needing`). Call it when they change and every few seconds
    /// while there are any.
    pub fn step(&mut self, needing: &[Agent], now: SystemTime, s: &AgentSettings, hold: Option<AgentHold>) -> Notice {
        let waits: HashMap<String, Wait> = needing.iter().rev().map(|a| (a.id.clone(), a.wait())).collect();
        // an agent that was answered, or ran and waits again, starts over
        for kept in [&mut self.sounded, &mut self.alerted, &mut self.owed_sound] {
            kept.retain(|id, wait| waits.get(id) == Some(wait));
        }
        if needing.is_empty() {
            self.held_back = None;
            return Notice::default();
        }

        let fresh: HashMap<String, Wait> =
            waits.iter().filter(|(id, _)| !self.sounded.contains_key(*id)).map(|(id, w)| (id.clone(), *w)).collect();
        let due = s.wait_alert
            && needing.iter().any(|a| {
                !self.alerted.contains_key(&a.id) && elapsed(a.since, now) >= f64::from(s.wait_minutes) * 60.0
            });
        let has_sound = !s.sound.is_empty();
        let wants_sound = has_sound && !fresh.is_empty();
        if wants_sound && hold.is_some() {
            self.owed_sound.extend(fresh.clone());
        }
        self.sounded.extend(fresh);
        if let Some(rule) = hold.filter(|rule| rule.holds_all()) {
            if wants_sound || due {
                self.held_back = Some(rule);
            }
            return Notice::default();
        }
        let call = hold.is_some();
        let mut notice = Notice::default();
        if due {
            self.alerted.extend(waits);
            // the alert has the system sound, so no second one; during a call, neither
            notice = Notice { sound: false, alert: true, after: self.held_back, quiet: call };
        } else if !call && (wants_sound || (has_sound && !self.owed_sound.is_empty())) {
            notice.sound = true;
        }
        self.held_back = None;
        if !call {
            self.owed_sound.clear(); // a call keeps the sound owed until it's over
        }
        notice
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::*;
    use super::super::{AgentBoard, AgentPopup, App};
    use super::*;
    use AgentHold::*;
    use std::cell::Cell;

    const NOTHING: Notice = Notice { sound: false, alert: false, after: None, quiet: false };
    const ALERT: Notice = Notice { alert: true, ..NOTHING };
    const SOUND: Notice = Notice { sound: true, ..NOTHING };

    fn defaults() -> AgentSettings {
        AgentSettings::default()
    }

    fn loud() -> AgentSettings {
        AgentSettings { sound: "Chimes".into(), ..defaults() }
    }

    fn a() -> Agent {
        waiting("a", App::Claude, 0.0, None)
    }

    fn b() -> Agent {
        waiting("b", App::Claude, 3.0, None)
    }

    /// Runs the steps (agents, minute, hold, what's expected) on a fresh notifier.
    fn run(s: &AgentSettings, steps: &[(&[Agent], f64, Option<AgentHold>, Notice)]) {
        let mut n = AgentNotifier::default();
        for (i, (needing, minute, hold, expected)) in steps.iter().enumerate() {
            assert_eq!(n.step(needing, at(*minute), s, *hold), *expected, "step {i} at {minute} min");
        }
    }

    #[test]
    fn the_first_rule_in_order_holds() {
        let hold = |s: &AgentSettings, l, b, v, m| AgentHold::current(s, l, b, v, || m);
        let s = defaults();
        assert_eq!(hold(&s, false, false, false, false), None);
        assert_eq!(hold(&s, true, true, true, true), Some(Locked));
        assert_eq!(hold(&s, false, true, true, true), Some(OnBreak));
        assert_eq!(hold(&s, false, false, true, true), Some(VoiceCall));
        assert_eq!(hold(&s, false, false, false, true), Some(Call));
        let off = AgentSettings { hold_while_locked: false, hold_during_calls: false, ..defaults() };
        assert_eq!(hold(&off, true, false, true, true), None);
        assert_eq!(hold(&off, true, true, false, false), Some(OnBreak), "a break has no switch");
        let calls_off = AgentSettings { hold_during_calls: false, ..defaults() };
        assert_eq!(hold(&calls_off, false, false, true, true), None);
        assert_eq!(hold(&calls_off, true, false, false, false), Some(Locked));

        let reads = Cell::new(0);
        let mic = || {
            reads.set(reads.get() + 1);
            true
        };
        AgentHold::current(&s, true, false, false, mic);
        AgentHold::current(&s, false, true, false, mic);
        AgentHold::current(&s, false, false, true, mic);
        AgentHold::current(&calls_off, false, false, false, mic);
        assert_eq!(reads.get(), 0, "the microphone is only read when no rule before it holds");
    }

    #[test]
    fn a_break_holds_for_three_seconds_after_it() {
        assert!(AgentHold::break_holds(true, None, at(0.0)));
        assert!(AgentHold::break_holds(false, Some(at(0.0)), at(0.04)));
        assert!(!AgentHold::break_holds(false, Some(at(0.0)), at(0.06)));
        assert!(!AgentHold::break_holds(false, None, at(0.0)));
    }

    #[test]
    fn a_call_holds_only_the_sound() {
        assert!(!Call.holds_all() && !VoiceCall.holds_all() && Locked.holds_all() && OnBreak.holds_all());
        let mut popup = AgentPopup::default();
        let board = AgentBoard::new(&[a(), failed("x", 1.0)], &HashMap::new(), at(6.0));
        for (rule, listed) in [(Call, 2), (VoiceCall, 2), (OnBreak, 0), (Locked, 0)] {
            assert_eq!(popup.rows(&board, rule.holds_all()).len(), listed, "{rule:?}");
        }
    }

    #[test]
    fn what_the_card_and_the_alert_say() {
        assert_eq!(Call.line(), Some("The sound waits for your call to end"));
        assert_eq!(VoiceCall.line(), Some("The sound waits for your voice call to end"));
        assert_eq!((Locked.line(), OnBreak.line()), (None, None));
        assert_eq!(OnBreak.after(), Some("During your break"));
        assert_eq!(Locked.after(), Some("While the screen was locked"));
        assert_eq!((Call.after(), VoiceCall.after()), (None, None));
        for rule in [Call, VoiceCall] {
            assert_eq!(AgentHold::explained(Some(rule), true), Some(rule));
            assert_eq!(AgentHold::explained(Some(rule), false), None, "only while a sound is chosen");
        }
        assert_eq!([Some(Locked), Some(OnBreak), None].map(|r| AgentHold::explained(r, true)), [None; 3]);
    }

    #[test]
    fn one_alert_for_each_wait() {
        let f = failed("f", 4.0);
        let again = waiting("a", App::Claude, 11.0, None);
        run(
            &defaults(),
            &[
                (&[a()], 0.0, None, NOTHING),
                (&[a()], 4.9, None, NOTHING),
                (&[a(), b()], 5.0, None, ALERT),
                (&[a(), b()], 6.0, None, NOTHING),
                (&[a(), b()], 8.0, None, NOTHING), // b was in a's alert
                (&[a(), b(), f.clone()], 8.5, None, NOTHING),
                (&[a(), b(), f.clone()], 9.0, None, ALERT), // one that joins later gets its own
                (&[b(), f.clone()], 10.0, None, NOTHING),
                (&[again.clone(), b(), f.clone()], 15.9, None, NOTHING),
                (&[again, b(), f], 16.0, None, ALERT), // answered and waiting again
            ],
        );
        run(&defaults(), &[(&[a()], 5.0, None, ALERT), (&[a()], 60.0, None, NOTHING)]);
    }

    #[test]
    fn a_lock_holds_everything_and_one_alert_follows() {
        let m1 = waiting("m1", App::Claude, 15.0, None);
        let three = [m1.clone(), waiting("m2", App::Claude, 26.0, None), failed("m3", 45.0)];
        let after_lock = Notice { after: Some(Locked), ..ALERT };
        run(
            &defaults(),
            &[
                (&[], 0.0, None, NOTHING),
                (std::slice::from_ref(&m1), 15.0, Some(Locked), NOTHING),
                (std::slice::from_ref(&m1), 21.0, Some(Locked), NOTHING),
                (&three, 50.0, Some(Locked), NOTHING),
                (&three, 85.0, None, after_lock),
                (&three, 86.0, None, NOTHING),
            ],
        );
        // answered during the hold: nothing afterwards, and a later wait isn't blamed on the old hold
        run(
            &defaults(),
            &[
                (&[a()], 6.0, Some(Locked), NOTHING),
                (&[], 7.0, Some(Locked), NOTHING),
                (&[], 8.0, None, NOTHING),
                (&[b()], 9.0, None, ALERT),
            ],
        );
        // a wait that hasn't reached 5 minutes when the hold ends still waits its 5 minutes
        run(
            &defaults(),
            &[(&[a()], 2.0, Some(Locked), NOTHING), (&[a()], 3.0, None, NOTHING), (&[a()], 5.0, None, ALERT)],
        );
    }

    #[test]
    fn a_break_holds_with_or_without_a_sound() {
        for s in [defaults(), loud()] {
            run(
                &s,
                &[
                    (&[a()], 7.0, Some(OnBreak), NOTHING),
                    (&[a(), b()], 9.0, Some(OnBreak), NOTHING),
                    (&[a(), b()], 12.0, None, Notice { after: Some(OnBreak), ..ALERT }),
                    (&[a(), b()], 13.0, None, NOTHING),
                ],
            );
        }
    }

    #[test]
    fn the_alert_off_or_later() {
        let off = AgentSettings { wait_alert: false, ..defaults() };
        run(&off, &[(&[a()], 60.0, None, NOTHING)]);
        run(&off, &[(&[a()], 0.0, Some(Locked), NOTHING), (&[a()], 1.0, None, NOTHING)]); // no sound chosen, none owed
        let slow = AgentSettings { wait_minutes: 15, ..defaults() };
        run(&slow, &[(&[a()], 14.0, None, NOTHING), (&[a()], 15.0, None, ALERT)]);
    }

    #[test]
    fn the_sound_comes_once_as_a_wait_begins() {
        run(
            &loud(),
            &[
                (&[a()], 0.0, None, SOUND),
                (&[a()], 1.0, None, NOTHING),
                (&[a(), b()], 3.0, None, SOUND),
                (&[a(), b()], 5.0, None, ALERT), // the alert has the system sound
            ],
        );
        run(
            &loud(),
            &[
                (&[a()], 0.0, Some(Locked), NOTHING),
                (&[a(), b()], 3.0, Some(Locked), NOTHING),
                (&[a(), b()], 4.0, None, SOUND), // one for everyone
                (&[a(), b()], 4.5, None, NOTHING),
            ],
        );
        run(
            &loud(),
            &[
                (&[a()], 0.0, Some(Locked), NOTHING),
                (&[a()], 6.0, None, Notice { after: Some(Locked), ..ALERT }),
                (&[a()], 7.0, None, NOTHING),
            ],
        );
    }

    #[test]
    fn a_call_keeps_the_sound_and_lets_the_alert_come_silent() {
        let silent = Notice { quiet: true, ..ALERT };
        for call in [Call, VoiceCall] {
            run(
                &loud(),
                &[
                    (&[a()], 0.0, Some(call), NOTHING),
                    (&[a(), b()], 3.0, Some(call), NOTHING),
                    (&[a(), b()], 5.0, Some(call), silent),
                    (&[a(), b()], 6.0, Some(call), NOTHING),
                    (&[a(), b()], 7.0, None, SOUND),
                    (&[a(), b()], 8.0, None, NOTHING),
                ],
            );
        }
        run(&defaults(), &[(&[a()], 5.0, Some(Call), silent), (&[a()], 6.0, None, NOTHING)]);
        // a call that ends as the alert falls due: the alert stands for the sound owed
        run(&loud(), &[(&[a()], 0.0, Some(Call), NOTHING), (&[a()], 5.0, None, ALERT), (&[a()], 6.0, None, NOTHING)]);
        // a lock that held the alert ends during a call: silent, and it says the lock held it
        run(
            &defaults(),
            &[
                (&[a()], 6.0, Some(Locked), NOTHING),
                (&[a()], 7.0, Some(Call), Notice { after: Some(Locked), ..silent }),
            ],
        );
        // a call that turns into a lock
        run(
            &loud(),
            &[
                (&[a()], 0.0, Some(Call), NOTHING),
                (&[a()], 5.0, Some(Locked), NOTHING),
                (&[a()], 6.0, None, Notice { after: Some(Locked), ..ALERT }),
            ],
        );
        // answered during a call: nothing owed
        run(&loud(), &[(&[a()], 0.0, Some(Call), NOTHING), (&[], 1.0, Some(Call), NOTHING), (&[], 2.0, None, NOTHING)]);
    }

    #[test]
    fn a_sound_held_back_belongs_to_its_wait() {
        for hold in [Call, Locked] {
            run(
                &loud(),
                &[
                    (&[a()], 0.0, None, SOUND),
                    (&[a(), b()], 1.0, Some(hold), NOTHING),
                    (&[a()], 2.0, Some(hold), NOTHING), // b was answered during it
                    (&[a()], 3.0, None, NOTHING),
                ],
            );
        }
        run(
            &loud(),
            &[
                (&[a()], 0.0, None, SOUND),
                (&[a(), b()], 1.0, Some(Call), NOTHING),
                (&[a(), b()], 2.0, None, SOUND),
                (&[a(), b()], 3.0, None, NOTHING),
            ],
        );
    }
}
