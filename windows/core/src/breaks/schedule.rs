use super::{AwayMode, BreakKind, BreakSettings};
use crate::json::{Json, obj};
use crate::time::MAX_UNIX_SECS;

/// The end of a pause that lasts until someone resumes: the last moment the saved clocks can hold.
pub const NO_END: f64 = MAX_UNIX_SECS;

const COUNTDOWN: f64 = 30.0;
const SNOOZE: f64 = 5.0 * 60.0;
/// No input this long counts as time away, unless the mode is fixed.
const IDLE_AWAY: f64 = 5.0 * 60.0;
/// A long break due this soon takes the place of a due micro break.
pub(super) const MERGE: f64 = 2.0 * 60.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Working,
    Countdown {
        kind: BreakKind,
        ends_at: f64,
    },
    OnBreak {
        kind: BreakKind,
        ends_at: f64,
    },
    Paused {
        kind: BreakKind,
        remaining: f64,
    },
}

impl Phase {
    pub fn kind(self) -> Option<BreakKind> {
        match self {
            Phase::Working => None,
            Phase::Countdown { kind, .. } | Phase::OnBreak { kind, .. } | Phase::Paused { kind, .. } => Some(kind),
        }
    }

    pub fn is_countdown(self) -> bool {
        matches!(self, Phase::Countdown { .. })
    }

    /// The break covers the screen, paused or not.
    pub fn on_screen(self) -> bool {
        matches!(self, Phase::OnBreak { .. } | Phase::Paused { .. })
    }
}

/// How a break ended, as the history keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Taken,
    EndedEarly,
    Snoozed,
    Skipped,
    Away,
}

impl Outcome {
    pub const ALL: [Outcome; 5] =
        [Outcome::Taken, Outcome::EndedEarly, Outcome::Snoozed, Outcome::Skipped, Outcome::Away];

    pub fn key(self) -> &'static str {
        match self {
            Outcome::EndedEarly => "endedEarly",
            other => other.label(),
        }
    }

    pub fn from_key(key: &str) -> Option<Outcome> {
        Self::ALL.into_iter().find(|o| o.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Outcome::Taken => "taken",
            Outcome::EndedEarly => "ended early",
            Outcome::Snoozed => "snoozed",
            Outcome::Skipped => "skipped",
            Outcome::Away => "away",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Countdown(BreakKind),
    Start(BreakKind),
    /// No outcome: interrupted, and still due. No due time: a simulated break, which leaves no history.
    End {
        kind: BreakKind,
        outcome: Option<Outcome>,
        due: Option<f64>,
    },
    /// Time away counted as these breaks, each with the time it was due.
    Away(Vec<(BreakKind, f64)>),
}

/// What's left of the countdown or the break, and how long that whole span is, in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Remaining {
    pub left: f64,
    pub total: f64,
}

/// When breaks come and what they're doing.
///
/// Each kind has a due time on a fixed grid: the next one is due one interval after the previous one was *due*, so
/// "every 10 minutes" means every 10 minutes, however long the break, its countdown or a hold took. Slots that passed
/// meanwhile are skipped, never stacked.
#[derive(Clone, Debug)]
pub struct Schedule {
    pub settings: BreakSettings,
    phase: Phase,
    next_micro: f64,
    next_long: f64,
    snoozed_until: Option<f64>,
    /// The cup's Pause: no breaks until then, through time away and a restart. The clocks keep running, so a break that
    /// came due meanwhile comes as the pause ends.
    paused_until: Option<f64>,
    /// `None` for a simulated break.
    current_due: Option<f64>,
    /// What the current time away already counted (micro, long), to report it once.
    away_counted: [bool; 2],
    last_break_end: Option<f64>,
}

impl Schedule {
    pub fn new(settings: BreakSettings, now: f64) -> Schedule {
        Schedule {
            next_micro: now + settings.micro_every,
            next_long: now + settings.long_every,
            settings,
            phase: Phase::Working,
            snoozed_until: None,
            paused_until: None,
            current_due: None,
            away_counted: [false; 2],
            last_break_end: None,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn paused_until(&self) -> Option<f64> {
        self.paused_until
    }

    /// The break that's due now, if any. A long break due within `MERGE` takes the place of a due micro break.
    pub fn due(&self, now: f64) -> Option<BreakKind> {
        if self.snoozed_until.is_some_and(|s| now < s) || self.paused_until.is_some_and(|p| now < p) {
            return None;
        }
        let long = self.settings.long_enabled;
        if long && now >= self.next_long {
            return Some(BreakKind::Long);
        }
        let kind = if long && self.next_long - now <= MERGE { BreakKind::Long } else { BreakKind::Micro };
        (now >= self.next_micro).then_some(kind)
    }

    /// When the next micro and long break come, a snooze or pause included; `None` for the long break when it's off.
    pub fn upcoming(&self) -> (f64, Option<f64>) {
        let hold = self.snoozed_until.unwrap_or(f64::MIN).max(self.paused_until.unwrap_or(f64::MIN));
        (self.next_micro.max(hold), self.settings.long_enabled.then(|| self.next_long.max(hold)))
    }

    /// Only the idle time after a finished break can count as a separate stretch away.
    fn idle_since_break(&self, idle: f64, now: f64) -> f64 {
        self.last_break_end.map_or(idle, |end| idle.min((now - end).max(0.0)))
    }

    /// Whether a call would change anything at this tick, so the microphone needs a look: a break due or counting down,
    /// or time away about to count.
    pub fn call_matters(&self, idle: f64, now: f64) -> bool {
        self.settings.enabled
            && self.settings.wait_for_calls
            && (self.due(now).is_some() || self.phase.is_countdown() || self.idle_since_break(idle, now) >= IDLE_AWAY)
    }

    /// The countdown has run out: the next tick starts the break.
    pub fn countdown_over(&self, now: f64) -> bool {
        matches!(self.phase, Phase::Countdown { ends_at, .. } if now >= ends_at)
    }

    /// Called about once a second. `idle`: seconds with no input; `locked`: the screen is locked or the PC asleep (no
    /// countdown or break then; the controller reports how long when it's over); `voice_active`, a call in Pulse or
    /// another app, holds new breaks back.
    pub fn tick(&mut self, now: f64, idle: f64, locked: bool, voice_active: bool) -> Option<Event> {
        let micro_from_now = now + self.settings.micro_every;
        let long_from_now = now + self.settings.long_every;
        if !self.settings.enabled {
            self.next_micro = micro_from_now; // turning breaks on starts the clocks then
            self.next_long = long_from_now;
            self.snoozed_until = None;
            self.paused_until = None;
            self.away_counted = [false; 2];
            return self.interrupt(Some(Outcome::Skipped));
        }
        if !self.settings.long_enabled {
            self.next_long = long_from_now;
        }
        // a shorter interval chosen in Settings applies at once
        self.next_micro = self.next_micro.min(micro_from_now);
        self.next_long = self.next_long.min(long_from_now);
        match self.phase {
            Phase::Working => {
                if !locked {
                    let idle = self.idle_since_break(idle, now);
                    if self.settings.away_mode == AwayMode::Idle && idle >= IDLE_AWAY {
                        if let Some(event) = self.away(idle, now) {
                            return Some(event);
                        }
                    } else {
                        self.away_counted = [false; 2];
                    }
                }
                if voice_active || locked {
                    return None;
                }
                let kind = self.due(now)?;
                self.snoozed_until = None;
                self.current_due = Some(if kind == BreakKind::Long { self.next_long } else { self.next_micro });
                self.phase = Phase::Countdown { kind, ends_at: now + COUNTDOWN };
                Some(Event::Countdown(kind))
            }
            // still due: it comes back after the call or the lock
            Phase::Countdown { .. } if voice_active || locked => self.interrupt(None),
            Phase::Countdown { kind, ends_at } => (now >= ends_at).then(|| self.start(kind, now)),
            // the lock decides: long enough counts as time away
            Phase::OnBreak { .. } | Phase::Paused { .. } if locked => self.interrupt(None),
            Phase::OnBreak { kind, ends_at } => (now >= ends_at).then(|| self.finish(kind, Outcome::Taken, now)),
            Phase::Paused { .. } => None,
        }
    }

    /// Time away counts as a break: as long as a micro break counts as one, as long as a long break as both. The clocks
    /// then restart from now. Called with the idle time on every tick it lasts, and once for a lock or sleep.
    pub fn away(&mut self, seconds: f64, now: f64) -> Option<Event> {
        if !self.settings.enabled || self.phase != Phase::Working {
            return None;
        }
        let mut counted = Vec::new();
        if seconds >= self.settings.micro_length {
            if !std::mem::replace(&mut self.away_counted[0], true) {
                counted.push((BreakKind::Micro, self.next_micro));
            }
            self.next_micro = now + self.settings.micro_every;
        }
        if self.settings.long_enabled && seconds >= self.settings.long_length {
            if !std::mem::replace(&mut self.away_counted[1], true) {
                counted.push((BreakKind::Long, self.next_long));
            }
            self.next_long = now + self.settings.long_every;
        }
        if counted.is_empty() {
            return None;
        }
        self.snoozed_until = None;
        Some(Event::Away(counted))
    }

    /// A countdown right now, whatever is due: the `simulatedBreak` test hook. It leaves the clocks as they are.
    pub fn begin(&mut self, kind: BreakKind, now: f64) -> Option<Event> {
        if !self.settings.enabled || self.phase != Phase::Working {
            return None;
        }
        self.current_due = None;
        self.phase = Phase::Countdown { kind, ends_at: now + COUNTDOWN };
        Some(Event::Countdown(kind))
    }

    /// Clicking the countdown.
    pub fn start_now(&mut self, now: f64) -> Option<Event> {
        match self.phase {
            Phase::Countdown { kind, .. } => Some(self.start(kind, now)),
            _ => None,
        }
    }

    /// The cup's menu. An infinite pause lasts until someone resumes.
    pub fn pause_breaks(&mut self, seconds: f64, now: f64) -> Option<Event> {
        self.paused_until = Some((now + seconds).min(NO_END));
        if self.phase.is_countdown() { self.interrupt(None) } else { None }
    }

    pub fn resume_breaks(&mut self) {
        self.paused_until = None;
    }

    pub fn pause(&mut self, now: f64) {
        if let Phase::OnBreak { kind, ends_at } = self.phase {
            self.phase = Phase::Paused { kind, remaining: (ends_at - now).max(0.0) };
        }
    }

    pub fn resume(&mut self, now: f64) {
        if let Phase::Paused { kind, remaining } = self.phase {
            self.phase = Phase::OnBreak { kind, ends_at: now + remaining };
        }
    }

    /// The same break comes back in five minutes; the ones after it keep their grid.
    pub fn snooze(&mut self, now: f64) -> Option<Event> {
        let kind = self.phase.kind()?;
        self.phase = Phase::Working;
        let due = self.current_due.take();
        if due.is_some() {
            self.snoozed_until = Some(now + SNOOZE);
        }
        Some(Event::End { kind, outcome: Some(Outcome::Snoozed), due })
    }

    /// Back to Work: ends the break as taken, early.
    pub fn back_to_work(&mut self, now: f64) -> Option<Event> {
        match self.phase {
            Phase::OnBreak { kind, .. } | Phase::Paused { kind, .. } => {
                Some(self.finish(kind, Outcome::EndedEarly, now))
            }
            _ => None,
        }
    }

    /// The countdown's × (or Pulse quitting during a break): dismisses the break without taking it. The next one keeps
    /// its grid.
    pub fn skip(&mut self, now: f64) -> Option<Event> {
        let kind = self.phase.kind()?;
        Some(self.finish(kind, Outcome::Skipped, now))
    }

    pub fn remaining(&self, now: f64) -> Option<Remaining> {
        Some(match self.phase {
            Phase::Working => return None,
            Phase::Countdown { ends_at, .. } => Remaining { left: (ends_at - now).max(0.0), total: COUNTDOWN },
            Phase::OnBreak { kind, ends_at } => {
                Remaining { left: (ends_at - now).max(0.0), total: self.settings.length(kind) }
            }
            Phase::Paused { kind, remaining } => Remaining { left: remaining, total: self.settings.length(kind) },
        })
    }

    pub fn clocks(&self, now: f64) -> Clocks {
        Clocks {
            next_micro: self.next_micro,
            next_long: self.next_long,
            paused_until: self.paused_until,
            saved_at: now,
        }
    }

    /// Carries on from the clocks saved before Pulse quit. `quit_for` is how long Pulse wasn't running, `down_for` how
    /// much of that the PC was off or asleep. Asleep or off counts as time away in both modes; the rest counts only in
    /// the idle mode and only from 5 minutes, as no input would. At most one break is left due, never a burst.
    pub fn restore(&mut self, saved: &Clocks, now: f64, quit_for: f64, down_for: f64) -> Option<Event> {
        if !self.settings.enabled || self.phase != Phase::Working {
            return None;
        }
        // a saved time further off than one interval (a shorter interval since, a clock change) restarts from now
        self.next_micro = saved.next_micro.min(now + self.settings.micro_every);
        self.next_long = now + self.settings.long_every;
        if self.settings.long_enabled {
            self.next_long = self.next_long.min(saved.next_long);
        }
        self.paused_until = saved.paused_until.filter(|p| *p > now);
        let quit_counts = self.settings.away_mode == AwayMode::Idle && quit_for >= IDLE_AWAY;
        let away_for = if quit_counts { quit_for } else { down_for };
        let event = if away_for > 0.0 { self.away(away_for, now) } else { None };
        self.away_counted = [false; 2];
        // overdue: only one break comes, the long one if both are due; an overdue micro moves to its next slot
        if self.due(now) == Some(BreakKind::Long) && self.next_micro <= now {
            self.next_micro = slot(self.next_micro, self.settings.micro_every, now);
        }
        event
    }

    fn interrupt(&mut self, outcome: Option<Outcome>) -> Option<Event> {
        let kind = self.phase.kind()?;
        self.phase = Phase::Working;
        let due = self.current_due;
        if outcome.is_some() {
            self.current_due = None;
        }
        Some(Event::End { kind, outcome, due })
    }

    fn start(&mut self, kind: BreakKind, now: f64) -> Event {
        self.phase = Phase::OnBreak { kind, ends_at: now + self.settings.length(kind) };
        Event::Start(kind)
    }

    fn finish(&mut self, kind: BreakKind, outcome: Outcome, now: f64) -> Event {
        if matches!(outcome, Outcome::Taken | Outcome::EndedEarly) {
            self.last_break_end = Some(now);
        }
        let due = self.current_due.take();
        if let Some(due) = due {
            let micro_every = self.settings.micro_every;
            if kind == BreakKind::Long {
                self.next_long = slot(due, self.settings.long_every, now);
                // the micro slot it took the place of, and any that passed during it
                if self.next_micro <= now + MERGE {
                    self.next_micro = slot(self.next_micro, micro_every, now);
                }
            } else {
                self.next_micro = slot(due, micro_every, now);
            }
            self.snoozed_until = None;
        }
        self.phase = Phase::Working;
        Event::End { kind, outcome: Some(outcome), due }
    }
}

/// The first slot of a grid starting at `due` that's later than `now`, at least one interval on.
fn slot(due: f64, every: f64, now: f64) -> f64 {
    if every <= 0.0 {
        return now;
    }
    due + (((now - due) / every).floor() + 1.0).max(1.0) * every
}

/// The due times saved across a restart, `break-clock.json`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clocks {
    pub next_micro: f64,
    pub next_long: f64,
    pub paused_until: Option<f64>,
    pub saved_at: f64,
}

impl Clocks {
    pub fn to_json(&self) -> Json {
        obj([
            ("nextMicro", self.next_micro.into()),
            ("nextLong", self.next_long.into()),
            ("pausedUntil", self.paused_until.into()),
            ("savedAt", self.saved_at.into()),
        ])
    }

    /// `None` unless all three clocks read: half of them would bring a break at the wrong time.
    pub fn from_json(json: &Json) -> Option<Clocks> {
        Some(Clocks {
            next_micro: json.get("nextMicro").as_f64()?,
            next_long: json.get("nextLong").as_f64()?,
            paused_until: json.get("pausedUntil").as_f64(),
            saved_at: json.get("savedAt").as_f64()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::BreakKind::{Long, Micro};
    use super::*;

    /// Minutes, as the Mac's checks count them.
    fn at(minutes: f64) -> f64 {
        minutes * 60.0
    }

    fn on() -> BreakSettings {
        BreakSettings { enabled: true, ..BreakSettings::default() }
    }

    fn schedule(settings: &BreakSettings) -> Schedule {
        Schedule::new(settings.clone(), 0.0)
    }

    /// A tick with the screen unlocked, someone typing and no call.
    fn tick(s: &mut Schedule, m: f64) -> Option<Event> {
        s.tick(at(m), 0.0, false, false)
    }

    fn end(kind: BreakKind, outcome: Outcome, due: f64) -> Option<Event> {
        Some(Event::End { kind, outcome: Some(outcome), due: Some(at(due)) })
    }

    fn interrupted(kind: BreakKind, due: f64) -> Option<Event> {
        Some(Event::End { kind, outcome: None, due: Some(at(due)) })
    }

    fn previewed(kind: BreakKind, outcome: Outcome) -> Option<Event> {
        Some(Event::End { kind, outcome: Some(outcome), due: None })
    }

    fn away(counted: &[(BreakKind, f64)]) -> Option<Event> {
        Some(Event::Away(counted.iter().map(|(k, m)| (*k, at(*m))).collect()))
    }

    const MICRO_COUNTDOWN: Option<Event> = Some(Event::Countdown(Micro));
    const LONG_COUNTDOWN: Option<Event> = Some(Event::Countdown(Long));
    const MICRO_START: Option<Event> = Some(Event::Start(Micro));
    const LONG_START: Option<Event> = Some(Event::Start(Long));

    #[test]
    fn breaks_keep_to_the_grid_of_when_they_were_due() {
        let d = on();
        assert_eq!((d.micro_every, d.micro_length, d.long_every, d.long_length), (1200.0, 20.0, 3600.0, 300.0));
        // a micro at 20 and 40 however long they took, the long one at 60 in place of that micro
        let mut s = schedule(&on());
        assert_eq!(tick(&mut s, 19.9), None);
        assert_eq!(tick(&mut s, 20.0), MICRO_COUNTDOWN);
        assert_eq!(s.remaining(at(20.25)), Some(Remaining { left: 15.0, total: 30.0 }));
        assert!(!s.countdown_over(at(20.4)) && s.countdown_over(at(20.5)));
        assert_eq!(tick(&mut s, 20.5), MICRO_START);
        assert_eq!(tick(&mut s, 20.5 + 1.0 / 3.0), end(Micro, Outcome::Taken, 20.0));
        assert_eq!(s.upcoming(), (at(40.0), Some(at(60.0))));
        assert_eq!(tick(&mut s, 39.99), None);
        assert_eq!(tick(&mut s, 40.0), MICRO_COUNTDOWN);
        assert_eq!(s.start_now(at(40.1)), MICRO_START);
        assert_eq!(s.back_to_work(at(40.2)), end(Micro, Outcome::EndedEarly, 40.0));
        assert_eq!(s.upcoming(), (at(60.0), Some(at(60.0))));
        assert_eq!(tick(&mut s, 60.0), LONG_COUNTDOWN);
        assert_eq!(tick(&mut s, 60.5), LONG_START);
        s.pause(at(61.0));
        assert_eq!(s.phase(), Phase::Paused { kind: Long, remaining: 270.0 });
        assert_eq!(tick(&mut s, 90.0), None);
        assert_eq!(s.remaining(at(90.0)), Some(Remaining { left: 270.0, total: 300.0 }));
        s.resume(at(90.0));
        assert_eq!(tick(&mut s, 94.5), end(Long, Outcome::Taken, 60.0));
        assert_eq!(s.upcoming(), (at(100.0), Some(at(120.0)))); // slots that passed are skipped, not stacked
    }

    #[test]
    fn a_long_break_due_soon_takes_the_micros_place() {
        let mut s = schedule(&BreakSettings { long_every: at(21.0), ..on() });
        assert_eq!(tick(&mut s, 20.0), LONG_COUNTDOWN);
        assert_eq!(tick(&mut s, 20.5), LONG_START);
        assert_eq!(tick(&mut s, 25.5), end(Long, Outcome::Taken, 21.0));
        assert_eq!(s.upcoming(), (at(40.0), Some(at(42.0))));
    }

    #[test]
    fn snooze_brings_the_same_break_back_and_keeps_the_grid() {
        let mut s = schedule(&on());
        assert_eq!(tick(&mut s, 20.0), MICRO_COUNTDOWN);
        assert_eq!(s.snooze(at(20.1)), end(Micro, Outcome::Snoozed, 20.0));
        assert_eq!(s.phase(), Phase::Working);
        assert_eq!(s.upcoming().0, at(20.1) + 300.0);
        assert_eq!(tick(&mut s, 25.0), None);
        assert_eq!(tick(&mut s, 25.11), MICRO_COUNTDOWN);
        assert_eq!(tick(&mut s, 25.62), MICRO_START);
        assert_eq!(tick(&mut s, 25.96), end(Micro, Outcome::Taken, 20.0));
        assert_eq!(s.upcoming().0, at(40.0));
    }

    #[test]
    fn a_call_holds_a_break_and_cancels_its_countdown() {
        let mut s = schedule(&on());
        assert_eq!(s.tick(at(20.0), 0.0, false, true), None);
        assert_eq!(s.phase(), Phase::Working);
        assert_eq!(tick(&mut s, 26.0), MICRO_COUNTDOWN);
        assert_eq!(s.tick(at(26.1), 0.0, false, true), interrupted(Micro, 20.0));
        assert_eq!(tick(&mut s, 45.0), MICRO_COUNTDOWN);
        assert_eq!(tick(&mut s, 45.5), MICRO_START);
        assert_eq!(tick(&mut s, 45.5 + 1.0 / 3.0), end(Micro, Outcome::Taken, 20.0));
        assert_eq!(s.upcoming().0, at(60.0)); // the slot at 40 passed during the hold
    }

    #[test]
    fn the_microphone_is_looked_at_only_when_a_call_would_matter() {
        let mut s = schedule(&on());
        assert!(!s.call_matters(299.0, at(10.0)));
        assert!(s.call_matters(300.0, at(10.0)));
        assert!(s.call_matters(0.0, at(20.0)));
        tick(&mut s, 20.0);
        assert!(s.call_matters(0.0, at(20.1)));
        s.settings.wait_for_calls = false;
        assert!(!s.call_matters(0.0, at(20.1)));
        assert!(!schedule(&BreakSettings::default()).call_matters(900.0, at(30.0)));
    }

    #[test]
    fn the_cups_pause_holds_every_break_until_it_ends() {
        let mut s = schedule(&on());
        assert_eq!(s.pause_breaks(at(90.0), 0.0), None);
        assert_eq!(s.upcoming(), (at(90.0), Some(at(90.0))));
        assert_eq!(tick(&mut s, 20.0), None);
        assert_eq!(tick(&mut s, 89.9), None);
        // time away leaves the pause
        assert_eq!(s.tick(at(89.95), 600.0, false, false), away(&[(Micro, 20.0), (Long, 60.0)]));
        assert_eq!(s.paused_until(), Some(at(90.0)));
        assert_eq!(tick(&mut s, 90.0), None);
        assert_eq!(tick(&mut s, 109.9), None);
        assert_eq!(tick(&mut s, 110.0), MICRO_COUNTDOWN);
        // turning breaks off ends it
        s.pause_breaks(at(90.0), at(110.0));
        s.settings.enabled = false;
        tick(&mut s, 111.0);
        assert_eq!(s.paused_until(), None);
    }

    #[test]
    fn no_input_for_five_minutes_counts_once() {
        let mut s = schedule(&on());
        assert_eq!(s.tick(at(10.0), 299.0, false, false), None);
        assert_eq!(s.upcoming(), (at(20.0), Some(at(60.0))));
        assert_eq!(s.tick(at(12.0), 300.0, false, false), away(&[(Micro, 20.0), (Long, 60.0)]));
        assert_eq!(s.upcoming(), (at(32.0), Some(at(72.0))));
        assert_eq!(s.tick(at(12.5), 330.0, false, false), None);
        assert_eq!(s.upcoming(), (at(32.5), Some(at(72.5)))); // the clocks follow while it lasts
        assert_eq!(tick(&mut s, 13.0), None);
        assert_eq!(tick(&mut s, 32.5), MICRO_COUNTDOWN);

        let mut s = schedule(&BreakSettings { long_length: 600.0, ..on() });
        assert_eq!(s.tick(at(10.0), 300.0, false, false), away(&[(Micro, 20.0)]));
        assert_eq!(s.tick(at(15.0), 600.0, false, false), away(&[(Long, 60.0)]));

        // a few minutes of reading never count
        let mut s = schedule(&on());
        for half_minutes in 2..40 {
            assert_eq!(s.tick(at(f64::from(half_minutes) / 2.0), 200.0, false, false), None);
        }
        assert_eq!(s.tick(at(20.0), 200.0, false, false), MICRO_COUNTDOWN);
    }

    #[test]
    fn the_fixed_schedule_ignores_no_input() {
        let mut s = schedule(&BreakSettings { away_mode: AwayMode::Fixed, ..on() });
        assert_eq!(s.tick(at(19.0), 3000.0, false, false), None);
        assert_eq!(s.tick(at(20.0), 3000.0, false, false), MICRO_COUNTDOWN);
    }

    #[test]
    fn a_lock_interrupts_and_counts_once_it_is_over() {
        for away_mode in AwayMode::ALL {
            let mut s = schedule(&BreakSettings { away_mode, ..on() });
            let locked = |s: &mut Schedule, m| s.tick(at(m), 0.0, true, false);
            assert_eq!(locked(&mut s, 20.0), None);
            assert_eq!(tick(&mut s, 20.1), MICRO_COUNTDOWN);
            assert_eq!(locked(&mut s, 20.2), interrupted(Micro, 20.0));
            assert_eq!(s.away(10.0, at(20.3)), None); // shorter than a micro break: still due
            assert_eq!(tick(&mut s, 20.3), MICRO_COUNTDOWN);
            assert_eq!(tick(&mut s, 20.8), MICRO_START);
            assert_eq!(locked(&mut s, 20.9), interrupted(Micro, 20.0));
            assert_eq!(s.away(400.0, at(27.0)), away(&[(Micro, 20.0), (Long, 60.0)]));
            assert_eq!(s.upcoming(), (at(47.0), Some(at(87.0))));
        }
        // a paused break too
        let mut s = schedule(&on());
        tick(&mut s, 20.0);
        s.start_now(at(20.0));
        s.pause(at(20.1));
        assert_eq!(s.tick(at(20.2), 0.0, true, false), interrupted(Micro, 20.0));
    }

    #[test]
    fn skipping_and_turning_breaks_off() {
        let mut s = schedule(&on());
        tick(&mut s, 20.0);
        tick(&mut s, 20.5);
        assert_eq!(s.skip(at(20.6)), end(Micro, Outcome::Skipped, 20.0));
        assert_eq!(s.upcoming().0, at(40.0));
        let mut dismissed = schedule(&on()); // the countdown's ×
        tick(&mut dismissed, 20.0);
        assert_eq!(dismissed.skip(at(20.2)), end(Micro, Outcome::Skipped, 20.0));
        assert_eq!(dismissed.upcoming().0, at(40.0));
        assert_eq!(tick(&mut s, 40.0), MICRO_COUNTDOWN);
        s.settings.enabled = false;
        assert_eq!(tick(&mut s, 40.1), end(Micro, Outcome::Skipped, 40.0));
        assert_eq!(tick(&mut s, 500.0), None);
        s.settings.enabled = true; // turning breaks on starts the clocks then
        assert_eq!(tick(&mut s, 519.0), None);
        assert_eq!(tick(&mut s, 520.0), MICRO_COUNTDOWN);
    }

    #[test]
    fn without_the_long_break_only_micros_come() {
        let mut s = schedule(&BreakSettings { long_enabled: false, ..on() });
        assert_eq!(s.upcoming().1, None);
        for m in [20.0, 40.0, 60.0, 80.0] {
            assert_eq!(tick(&mut s, m), MICRO_COUNTDOWN);
            assert_eq!(s.start_now(at(m)), MICRO_START);
            assert_eq!(s.back_to_work(at(m + 0.1)), end(Micro, Outcome::EndedEarly, m));
        }
    }

    #[test]
    fn a_shorter_interval_applies_at_once() {
        let mut s = schedule(&on());
        s.settings.micro_every = 600.0;
        assert_eq!(tick(&mut s, 1.0), None);
        assert_eq!(s.upcoming().0, at(11.0));
    }

    #[test]
    fn a_test_break_leaves_no_trace() {
        let mut s = schedule(&on());
        assert_eq!(s.begin(Long, at(1.0)), LONG_COUNTDOWN);
        assert_eq!(s.begin(Long, at(1.0)), None);
        assert_eq!(s.tick(at(1.5), 30.0, false, false), LONG_START);
        assert_eq!(s.tick(at(6.5), 330.0, false, false), previewed(Long, Outcome::Taken));
        assert_eq!(s.tick(at(6.5) + 1.0, 331.0, false, false), None); // no away credit for having watched it
        assert_eq!(s.upcoming(), (at(20.0), Some(at(60.0))));
        s.begin(Micro, at(18.0));
        s.start_now(at(18.0));
        assert_eq!(s.back_to_work(at(18.1)), previewed(Micro, Outcome::EndedEarly));
        s.begin(Micro, at(19.0));
        s.start_now(at(19.0));
        assert_eq!(s.snooze(at(19.1)), previewed(Micro, Outcome::Snoozed));
        assert_eq!(s.snoozed_until, None);
        assert_eq!(s.upcoming(), (at(20.0), Some(at(60.0))));
        // a real snooze survives test breaks, also on a PC already idle
        assert_eq!(tick(&mut s, 20.0), MICRO_COUNTDOWN);
        assert_eq!(s.snooze(at(20.1)), end(Micro, Outcome::Snoozed, 20.0));
        let real = s.snoozed_until;
        assert!(real.is_some());
        s.begin(Micro, at(21.0));
        assert_eq!(s.snooze(at(21.1)), previewed(Micro, Outcome::Snoozed));
        assert_eq!(s.snoozed_until, real);
        s.begin(Micro, at(22.0));
        assert_eq!(s.tick(at(22.5), 310.0, false, false), MICRO_START);
        assert_eq!(s.tick(at(22.5) + 20.0, 330.0, false, false), previewed(Micro, Outcome::Taken));
        assert_eq!(s.tick(at(22.5) + 21.0, 331.0, false, false), None);
        assert_eq!((s.next_micro, s.next_long, s.snoozed_until), (at(20.0), at(60.0), real));
        assert_eq!(schedule(&BreakSettings::default()).begin(Micro, at(1.0)), None);
    }

    #[test]
    fn slots_are_at_least_one_interval_on() {
        assert_eq!(slot(at(20.0), 600.0, at(20.0)), at(30.0));
        assert_eq!(slot(at(20.0), 600.0, at(45.0)), at(50.0));
        assert_eq!(slot(at(20.0), 600.0, at(5.0)), at(30.0));
    }

    fn saved_and_read(clocks: Clocks) -> Clocks {
        Clocks::from_json(&Json::parse(&clocks.to_json().to_pretty()).unwrap()).unwrap()
    }

    #[test]
    fn pausing_during_a_countdown_outlasts_a_restart() {
        let settings = BreakSettings { long_enabled: false, ..on() };
        let mut s = schedule(&settings);
        let due = settings.micro_every;
        let (paused_at, until) = (due + 8.0, due + 8.0 + 7200.0);
        assert_eq!(s.tick(due, 0.0, false, false), MICRO_COUNTDOWN);
        assert_eq!(s.pause_breaks(7200.0, paused_at), interrupted(Micro, 20.0));
        assert_eq!(s.phase(), Phase::Working);
        assert_eq!(s.start_now(paused_at), None);
        assert_eq!(s.tick(due + COUNTDOWN, 0.0, false, false), None);

        let saved = saved_and_read(s.clocks(paused_at));
        let mut again = Schedule::new(settings, paused_at + 60.0);
        assert_eq!(again.restore(&saved, paused_at + 60.0, 1.0, 0.0), None);
        assert_eq!(again.paused_until(), Some(until));
        assert_eq!(again.tick(until - 1.0, 0.0, false, false), None);
        assert_eq!(again.tick(until, 0.0, false, false), MICRO_COUNTDOWN);
    }

    #[test]
    fn a_pause_with_no_end_lasts_until_resume() {
        let now = 1_797_000_000.0;
        let much_later = now + 400.0 * 86_400.0;
        let mut s = Schedule::new(on(), now);
        assert_eq!(s.pause_breaks(f64::INFINITY, now), None);
        assert_eq!(s.paused_until(), Some(NO_END));
        let saved = saved_and_read(s.clocks(now));
        let mut again = Schedule::new(on(), now);
        again.restore(&saved, now, 1.0, 0.0);
        assert_eq!(again.paused_until(), Some(NO_END));
        assert_eq!(again.tick(much_later, 0.0, false, false), None);
        again.resume_breaks();
        assert_eq!(again.paused_until(), None);
        assert!(again.tick(much_later, 0.0, false, false).is_some());
    }

    #[test]
    fn idle_time_spent_on_a_break_gives_no_away_credit() {
        let settings = on();
        let mut s = schedule(&settings);
        let run = |s: &mut Schedule, now: f64| s.tick(now, 0.0, false, false);
        for due in [at(20.0), at(40.0)] {
            run(&mut s, due);
            run(&mut s, due + COUNTDOWN);
            run(&mut s, due + COUNTDOWN + settings.micro_length);
        }
        let due = at(60.0);
        let ends = due + COUNTDOWN + settings.long_length;
        assert_eq!(run(&mut s, due), LONG_COUNTDOWN);
        assert_eq!(s.tick(due + COUNTDOWN, COUNTDOWN, false, false), LONG_START);
        assert_eq!(s.tick(ends, ends - due, false, false), end(Long, Outcome::Taken, 60.0));
        assert_eq!(s.tick(ends + 1.0, ends + 1.0 - due, false, false), None);
        assert_eq!(s.clocks(ends).next_long, at(120.0));
        let gone = ends + IDLE_AWAY;
        assert_eq!(s.tick(gone, gone - due, false, false), away(&[(Micro, 80.0), (Long, 120.0)]));
    }

    fn clocks(micro: f64, long: f64, paused: Option<f64>, saved: f64) -> Clocks {
        Clocks { next_micro: at(micro), next_long: at(long), paused_until: paused.map(at), saved_at: at(saved) }
    }

    fn restored(settings: BreakSettings, saved: &Clocks, now: f64, quit: f64, down: f64) -> (Schedule, Option<Event>) {
        let mut s = Schedule::new(settings, at(now));
        let event = s.restore(saved, at(now), quit, down);
        (s, event)
    }

    #[test]
    fn a_quick_restart_carries_on() {
        let saved = clocks(40.0, 60.0, None, 29.0);
        let (mut s, event) = restored(on(), &saved, 30.0, 60.0, 0.0);
        assert_eq!(event, None);
        assert_eq!(s.upcoming(), (at(40.0), Some(at(60.0))));
        assert_eq!(tick(&mut s, 39.9), None);
        assert_eq!(tick(&mut s, 40.0), MICRO_COUNTDOWN);
        // overdue after a short quit: one countdown at launch
        let (mut s, event) = restored(on(), &saved, 41.0, 120.0, 0.0);
        assert_eq!(event, None);
        assert_eq!(tick(&mut s, 41.0), MICRO_COUNTDOWN);
        // both overdue: only the long one comes, no burst
        let (mut s, event) = restored(on(), &clocks(40.0, 60.0, None, 64.0), 65.0, 60.0, 0.0);
        assert_eq!(event, None);
        assert_eq!(tick(&mut s, 65.0), LONG_COUNTDOWN);
        assert_eq!(s.upcoming().0, at(80.0));
        assert_eq!(tick(&mut s, 65.5), LONG_START);
        assert_eq!(tick(&mut s, 70.5), end(Long, Outcome::Taken, 60.0));
        assert_eq!(tick(&mut s, 70.6), None);
        // a saved time further off than one interval restarts from now
        let (s, event) = restored(on(), &clocks(500.0, 900.0, None, 29.0), 30.0, 60.0, 0.0);
        assert_eq!(event, None);
        assert_eq!(s.upcoming(), (at(50.0), Some(at(90.0))));
        // breaks off: nothing restored
        assert_eq!(restored(BreakSettings::default(), &saved, 30.0, 60.0, 0.0).1, None);
    }

    #[test]
    fn time_pulse_was_not_running_counts_by_the_same_rules() {
        let saved = clocks(40.0, 60.0, None, 35.0);
        let both = away(&[(Micro, 40.0), (Long, 60.0)]);
        let (s, event) = restored(on(), &saved, 50.0, 900.0, 0.0);
        assert_eq!(event, both);
        assert_eq!(s.upcoming(), (at(70.0), Some(at(110.0))));
        // the fixed schedule: only the PC being off or asleep counts
        let fixed = BreakSettings { away_mode: AwayMode::Fixed, ..on() };
        let (mut s, event) = restored(fixed.clone(), &saved, 50.0, 900.0, 0.0);
        assert_eq!(event, None);
        assert_eq!(tick(&mut s, 50.0), MICRO_COUNTDOWN);
        assert_eq!(restored(fixed, &saved, 50.0, 900.0, 600.0).1, both);
    }

    #[test]
    fn saved_clocks_and_pauses() {
        let saved = clocks(40.0, 60.0, Some(90.0), 29.0);
        assert_eq!(saved_and_read(saved), saved);
        let (mut s, _) = restored(on(), &saved, 30.0, 60.0, 0.0);
        assert_eq!((s.paused_until(), s.upcoming().0), (Some(at(90.0)), at(90.0)));
        s.restore(&clocks(40.0, 60.0, Some(20.0), 29.0), at(30.0), 60.0, 0.0); // it ended meanwhile
        assert_eq!(s.paused_until(), None);
        let read = |text: &str| Clocks::from_json(&Json::parse(text).unwrap());
        assert_eq!(read(r#"{"nextMicro":0,"nextLong":60,"savedAt":0}"#).unwrap().paused_until, None);
        assert_eq!(read(r#"{"nextMicro":0,"savedAt":0}"#), None);
    }
}
