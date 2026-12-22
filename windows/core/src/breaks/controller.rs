//! Runs the break schedule, as the Mac's `BreakController`: what each event does to the files, the idea, the background
//! and the sounds, why a due break waits, and what counts as time away. The UI ticks it once a second while breaks are
//! on, hands it what was clicked and draws what it says.

use super::scene::Rng;
use super::{
    AwayMode, Backdrop, BreakAction, BreakIdea, BreakKind, BreakScreen, BreakSettings, Clocks, Colors, Event, History,
    Holiday, Outcome, Phase, Record, Schedule, ideas, next_break_text, pause_end,
};
use crate::json::Json;
use crate::signals::{Change, Now};
use crate::storage::write_atomic;
use crate::time::{LocalClock, try_from_unix};
use std::path::PathBuf;

/// The stand-ins for trying breaks without waiting, from the prefs file, by the Mac's names.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Simulated {
    /// `simulatedIdea`: shown as every break's idea.
    pub idea: Option<String>,
    /// `simulatedHoliday`: dresses every break as this holiday.
    pub holiday: Option<String>,
    /// `simulatedBreakBackdrop`: every break has this background.
    pub backdrop: Option<Backdrop>,
}

/// The countdown beside the rail.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Countdown {
    pub kind: BreakKind,
    pub left: f64,
    pub total: f64,
    /// Of the whole break, for "20-sec break".
    pub length: f64,
}

/// What the UI does after a call, once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Output {
    /// Play this sound, in place of one still playing.
    pub sound: Option<String>,
    /// What breaks did, a line each, for Windows' debug output.
    pub log: Vec<String>,
}

pub struct Breaks {
    dir: Option<PathBuf>,
    clock: Box<dyn LocalClock>,
    pub simulated: Simulated,
    schedule: Schedule,
    history: History,
    idea: Option<BreakIdea>,
    /// The ideas last shown, oldest first.
    recent: Vec<String>,
    backdrop: Backdrop,
    last_backdrop: Option<Backdrop>,
    /// A `backdrops` test break: the background changes every five seconds.
    previews_backdrops: bool,
    holiday: Option<&'static Holiday>,
    started: f64,
    locked_at: Option<f64>,
    slept_at: Option<f64>,
    /// No input has counted as time away; "back" is logged when input returns.
    away_idle: bool,
    /// Why a due break is waiting.
    held: Option<&'static str>,
    /// A call counts as input: on one, you're at the PC, not away.
    last_call: f64,
    saved: Option<Clocks>,
    rng: Rng,
    output: Output,
}

impl Breaks {
    /// Loads what the last run left in `dir`. `signed_in_at`: when this person signed in to Windows.
    pub fn open(
        dir: Option<PathBuf>,
        clock: Box<dyn LocalClock>,
        settings: BreakSettings,
        now: f64,
        signed_in_at: Option<f64>,
    ) -> Breaks {
        let mut breaks = Breaks {
            clock,
            simulated: Simulated::default(),
            schedule: Schedule::new(settings, now),
            history: History::default(),
            idea: None,
            recent: Vec::new(),
            backdrop: Backdrop::Dusk,
            last_backdrop: None,
            previews_backdrops: false,
            holiday: None,
            started: now,
            locked_at: None,
            slept_at: None,
            away_idle: false,
            held: None,
            last_call: f64::MIN,
            saved: None,
            rng: Rng::random(),
            output: Output::default(),
            dir,
        };
        breaks.history = History::parse(&breaks.read(HISTORY).unwrap_or_default());
        if breaks.history.prune(now) {
            let kept = breaks.history.to_lines();
            breaks.write(HISTORY, kept.as_bytes());
        }
        breaks.recent = breaks
            .read_json(IDEAS)
            .map(|json| json.items().iter().filter_map(|i| i.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        let clocks = breaks.read_json(CLOCKS).unwrap_or(Json::Null);
        breaks.last_backdrop = clocks.get(LAST_BACKDROP).as_str().and_then(Backdrop::from_key);
        if breaks.settings().enabled {
            breaks.restore(Clocks::from_json(&clocks), now, signed_in_at);
        }
        breaks
    }

    pub fn settings(&self) -> &BreakSettings {
        &self.schedule.settings
    }

    pub fn phase(&self) -> Phase {
        self.schedule.phase()
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    /// When the cup's pause ends, while one is on.
    pub fn paused_until(&self, now: f64) -> Option<f64> {
        self.schedule.paused_until().filter(|until| *until > now)
    }

    /// The sound to play and the lines to log since the last call.
    pub fn take_output(&mut self) -> Output {
        std::mem::take(&mut self.output)
    }

    /// Whether `tick` has anything to do. An idle Pulse with breaks off stays idle.
    pub fn needs_ticks(&self) -> bool {
        self.settings().enabled || self.phase() != Phase::Working
    }

    pub fn set_settings(&mut self, new: BreakSettings, now: f64, signals: &Now) {
        let old = self.settings().clone();
        if new == old {
            return;
        }
        if new.enabled && !old.enabled {
            self.schedule = Schedule::new(new, now);
            self.log(format!("breaks turned on, clocks start now: {}", describe(self.settings())));
        } else {
            if old.enabled && !new.enabled {
                self.log("breaks turned off".into());
            }
            if new.away_mode != old.away_mode {
                self.log(format!("time away now counts: {}", describe(&new)));
            }
            self.schedule.settings = new;
        }
        self.tick(now, signals);
    }

    /// For what the other parts draw: "Next: micro in 7 min". `None` while breaks are off.
    pub fn next_text(&self, now: f64) -> Option<String> {
        if !self.settings().enabled {
            return None;
        }
        if self.phase() != Phase::Working {
            return Some("Break now".into());
        }
        if let Some(until) = self.paused_until(now) {
            return Some(format!("Breaks paused until {}", pause_end(until, &*self.clock)));
        }
        if let Some(held) = self.held {
            return Some(format!("Next: a break is waiting for {held}"));
        }
        let (micro, long) = self.schedule.upcoming();
        Some(next_break_text(micro, long, now))
    }

    pub fn countdown(&self, now: f64) -> Option<Countdown> {
        let Phase::Countdown { kind, .. } = self.phase() else { return None };
        let r = self.schedule.remaining(now)?;
        Some(Countdown { kind, left: r.left, total: r.total, length: self.settings().length(kind) })
    }

    pub fn screen(&self, now: f64) -> Option<BreakScreen> {
        let phase = self.phase();
        if !phase.on_screen() {
            return None;
        }
        let (r, s) = (self.schedule.remaining(now)?, self.settings());
        Some(BreakScreen {
            kind: phase.kind()?,
            left: r.left,
            total: r.total,
            paused: matches!(phase, Phase::Paused { .. }),
            started: self.started,
            idea: self.idea.clone(),
            backdrop: self.backdrop,
            colors: Colors::of(&s.color),
            holiday: self.holiday,
            holiday_hats: s.holidays,
            simulated_holiday: self.simulated.holiday.clone(),
            show_agents: s.show_agents,
            party_mode: s.party_mode,
        })
    }

    // MARK: the clock

    /// Once a second while `needs_ticks`, with what the signals say at that moment.
    pub fn tick(&mut self, now: f64, signals: &Now) {
        let previous = self.phase();
        let locked = self.locked_at.is_some() || self.slept_at.is_some();
        let voice = signals.voice_call;
        let mut idle = signals.idle.as_secs_f64();
        let ending = self.schedule.countdown_over(now);
        // the last look before a break covers the screen counts any recording, however short
        let recording = if ending { signals.app_recording() } else { signals.call_active() };
        let call = !voice && recording && self.schedule.call_matters(idle, now);
        if voice || call {
            self.last_call = now;
        }
        idle = idle.min(now - self.last_call);
        let due = self.settings().enabled && previous == Phase::Working && self.schedule.due(now).is_some();
        let held = match () {
            () if !due => None,
            () if locked => Some("the screen to unlock"),
            () if voice => Some("your voice call to end"),
            () if call => Some("your call to end"),
            () => None,
        };
        let event = self.schedule.tick(now, idle, locked, voice || call);
        if held != self.held {
            self.log(held.map_or("hold over".into(), |why| format!("break due but held: waiting for {why}")));
            self.held = held;
        }
        if self.away_idle && (idle < 300.0 || self.settings().away_mode == AwayMode::Fixed) {
            self.log("back from time away: input again, the clocks run from here".into());
            self.away_idle = false;
        }
        let Some(event) = event else {
            if self.previews_backdrops
                && let Phase::OnBreak { .. } = self.phase()
                && let Some(r) = self.schedule.remaining(now)
            {
                self.backdrop = self.settings().collection.preview(r.total - r.left);
            }
            self.save_clocks(now, false);
            return;
        };
        let why = match &event {
            Event::Start(_) => "the countdown ran out".into(),
            Event::End { outcome: Some(Outcome::Taken), .. } => "finished".into(),
            Event::End { outcome: None, .. } if locked => "the screen locked".into(),
            Event::End { outcome: None, .. } if voice => "a Pulse voice call started".into(),
            Event::End { outcome: None, .. } if ending => "an app was recording as the countdown ran out".into(),
            Event::End { outcome: None, .. } => "a call started".into(),
            Event::End { .. } => "breaks turned off".into(),
            Event::Away(_) => format!("no input for {idle:.0} s"),
            Event::Countdown(_) => String::new(),
        };
        self.away_idle |= matches!(event, Event::Away(_));
        self.handle(event, now, &why);
    }

    /// A change the signals reported, with the moment it happened: a sleep is over before anyone can tick.
    pub fn signal(&mut self, change: Change, at: f64, signals: &Now) {
        match change {
            Change::Locked => self.locked_at = Some(at),
            Change::Asleep => self.slept_at = Some(at),
            Change::Unlocked => {
                let since = self.locked_at.take();
                return self.came_back(since, at, "locked");
            }
            Change::Awake => {
                let since = self.slept_at.take();
                return self.came_back(since, at, "asleep");
            }
            Change::Microphone | Change::VoiceCall | Change::Break => return,
        }
        self.save_clocks(at, true); // a sleep can end in a restart
        self.tick(at, signals); // a countdown or a break on screen stops now
    }

    fn came_back(&mut self, since: Option<f64>, at: f64, what: &str) {
        let Some(since) = since else { return };
        let away = at - since;
        match self.schedule.away(away, at) {
            Some(event) => self.handle(event, at, &format!("{what} for {away:.0} s")),
            None if !self.settings().enabled => {}
            None => {
                self.log(format!("back after {what} for {away:.0} s: shorter than a break, the clocks carry on"));
            }
        }
    }

    fn restore(&mut self, saved: Option<Clocks>, now: f64, signed_in_at: Option<f64>) {
        let Some(saved) = saved else {
            self.log(format!("breaks on at launch, clocks start now: {}", describe(self.settings())));
            return;
        };
        let quit_for = (now - saved.saved_at).max(0.0);
        // Signed in since the save: until then the PC was off, or nobody was signed in to it.
        let down_for = signed_in_at.map_or(0.0, |at| (at - saved.saved_at).clamp(0.0, quit_for));
        let event = self.schedule.restore(&saved, now, quit_for, down_for);
        self.log(format!(
            "clocks restored after Pulse was quit for {quit_for:.0} s (the PC down {down_for:.0} s): {}",
            self.next_line(now)
        ));
        if let Some(event) = event {
            self.handle(event, now, &format!("Pulse quit for {quit_for:.0} s"));
        }
    }

    /// Pulse is quitting: a break on screen is recorded as skipped.
    pub fn quit(&mut self, now: f64) {
        if let Some(event) = self.schedule.skip(now) {
            self.handle(event, now, "Pulse quit");
        }
        self.save_clocks(now, true);
    }

    // MARK: what was clicked

    pub fn act(&mut self, action: BreakAction, now: f64) {
        let (event, why) = match action {
            BreakAction::BackToWork => (self.schedule.back_to_work(now), "Back to Work"),
            BreakAction::Snooze => (self.schedule.snooze(now), "Snooze"),
            BreakAction::TogglePause => {
                if let Phase::Paused { .. } = self.phase() {
                    self.schedule.resume(now);
                    self.log("resumed".into());
                } else {
                    self.schedule.pause(now);
                    self.log("paused".into());
                }
                return;
            }
            BreakAction::Reroll => return self.pick_idea(false),
            BreakAction::SurpriseMe => return self.pick_idea(true),
        };
        if let Some(event) = event {
            self.handle(event, now, why);
        }
    }

    /// Clicking the countdown.
    pub fn start_now(&mut self, now: f64) {
        if let Some(event) = self.schedule.start_now(now) {
            self.handle(event, now, "clicked");
        }
    }

    /// The countdown's ×.
    pub fn dismiss_countdown(&mut self, now: f64) {
        if self.phase().is_countdown()
            && let Some(event) = self.schedule.skip(now)
        {
            self.handle(event, now, "countdown dismissed");
        }
    }

    /// The cup's menu, for a meeting that isn't a call on this PC. `f64::INFINITY` lasts until Resume.
    pub fn pause_breaks(&mut self, seconds: f64, now: f64) {
        self.log(format!("breaks paused for {seconds} s"));
        match self.schedule.pause_breaks(seconds, now) {
            Some(event) => self.handle(event, now, "breaks paused"),
            None => self.save_clocks(now, true),
        }
    }

    pub fn resume_breaks(&mut self, now: f64) {
        self.log("breaks resumed".into());
        self.schedule.resume_breaks();
        self.save_clocks(now, true);
    }

    /// `simulatedBreak`: `micro`, `long`, or `backdrops` for a long break that goes through the backgrounds. The caller
    /// clears it from the prefs file once this says true, so each write is one countdown and not one at every launch.
    pub fn simulate(&mut self, name: &str, now: f64) -> bool {
        let preview = name == "backdrops";
        let kind = if preview { Some(BreakKind::Long) } else { BreakKind::from_key(name) };
        let Some(kind) = kind.filter(|_| self.settings().enabled) else { return false };
        if let Some(event) = self.schedule.begin(kind, now) {
            self.previews_backdrops = preview;
            self.handle(event, now, "simulatedBreak");
        }
        true
    }

    // MARK: what an event does

    fn handle(&mut self, event: Event, now: f64, why: &str) {
        self.output.sound = self.settings().sound(&event).map(str::to_owned).or(self.output.sound.take());
        match &event {
            Event::Countdown(kind) => {
                self.log(format!("countdown: {} break ({why})", kind.key()).replace(" ()", ""));
                self.pick_idea(false);
            }
            Event::Start(kind) => {
                let length = self.settings().length(*kind);
                self.log(format!("break started: {} for {length} s ({why})", kind.key()));
                self.show(now);
            }
            Event::End { kind, outcome, due } => {
                self.previews_backdrops = false;
                self.idea = None;
                self.holiday = None;
                match outcome {
                    Some(outcome) => {
                        if let Some(due) = due {
                            self.record(Record { kind: *kind, due: *due, at: now, outcome: *outcome });
                        }
                        let next = self.next_line(now);
                        self.log(format!("break ended: {} {} ({why}); {next}", kind.key(), outcome.label()));
                    }
                    None => self.log(format!("break interrupted: {} ({why}), still due", kind.key())),
                }
            }
            Event::Away(counted) => {
                for (kind, due) in counted {
                    self.record(Record { kind: *kind, due: *due, at: now, outcome: Outcome::Away });
                }
                let kinds: Vec<&str> = counted.iter().map(|(kind, _)| kind.key()).collect();
                let next = self.next_line(now);
                self.log(format!("time away counted as a {} break ({why}); {next}", kinds.join(" and ")));
            }
        }
        self.save_clocks(now, true);
    }

    /// Dresses the break that starts now.
    fn show(&mut self, now: f64) {
        self.started = now;
        let collection = self.settings().collection;
        if self.previews_backdrops {
            self.backdrop = collection.preview(0.0);
            self.holiday = None;
        } else {
            let picked = self.simulated.backdrop;
            self.backdrop = picked.unwrap_or_else(|| collection.pick(self.last_backdrop, &mut self.rng));
            self.last_backdrop = Some(self.backdrop);
            self.holiday = try_from_unix(now)
                .filter(|_| self.settings().holidays)
                .and_then(|at| Holiday::on(&self.clock.civil(at), self.simulated.holiday.as_deref()));
        }
        self.remember_idea();
    }

    /// From Pulse's list or the person's own. Reroll never brings back the one on screen.
    fn pick_idea(&mut self, surprise: bool) {
        let Some(kind) = self.phase().kind() else { return };
        if let Some(text) = &self.simulated.idea {
            self.idea = Some(BreakIdea::own(text.clone()));
            return;
        }
        let s = &self.schedule.settings;
        if !s.ideas {
            self.idea = None;
            return;
        }
        let list: Vec<BreakIdea> = ideas::all().iter().map(|i| i.fitting(s.length(kind))).collect();
        let level = (!surprise).then_some(s.idea_level);
        let mut recent = self.recent.clone();
        recent.extend(self.idea.take().map(|current| current.text));
        self.idea = ideas::pick(&list, level, &ideas::own(&s.own_ideas), &recent, &mut self.rng);
        self.remember_idea();
    }

    /// Saves the idea once it's on the break screen: one picked during a countdown that was skipped never counts.
    fn remember_idea(&mut self) {
        if !self.phase().on_screen() || self.simulated.idea.is_some() {
            return;
        }
        let Some(idea) = &self.idea else { return };
        ideas::remember(&idea.text, &mut self.recent);
        let list = Json::Array(self.recent.iter().map(|i| i.as_str().into()).collect());
        self.write(IDEAS, list.to_pretty().as_bytes());
    }

    // MARK: files

    /// Written when a due time changes and once a minute, so a restart knows when Pulse stopped.
    fn save_clocks(&mut self, now: f64, force: bool) {
        if !self.settings().enabled {
            return;
        }
        let clocks = self.schedule.clocks(now);
        let unchanged = self.saved.is_some_and(|saved| {
            let same = (saved.next_micro, saved.next_long) == (clocks.next_micro, clocks.next_long);
            same && (0.0..60.0).contains(&(now - saved.saved_at))
        });
        if unchanged && !force {
            return;
        }
        let mut json = clocks.to_json();
        json.set(LAST_BACKDROP, self.last_backdrop.map(Backdrop::key).into());
        self.write(CLOCKS, json.to_pretty().as_bytes());
        self.saved = Some(clocks);
    }

    fn record(&mut self, record: Record) {
        self.history.add(record);
        let Some(dir) = &self.dir else { return };
        let written = std::fs::create_dir_all(dir).and_then(|()| History::append(&record, &dir.join(HISTORY)));
        if let Err(e) = written {
            self.log(format!("break history write failed: {e}"));
        }
    }

    fn read(&self, name: &str) -> Option<Vec<u8>> {
        crate::storage::read_retrying(&self.dir.as_ref()?.join(name)).ok()
    }

    fn read_json(&self, name: &str) -> Option<Json> {
        Json::parse_bytes(&self.read(name)?).ok()
    }

    fn write(&mut self, name: &str, data: &[u8]) {
        let Some(dir) = &self.dir else { return };
        if let Err(e) = write_atomic(&dir.join(name), data) {
            self.log(format!("{name} write failed: {e}"));
        }
    }

    fn next_line(&self, now: f64) -> String {
        let (micro, long) = self.schedule.upcoming();
        let long = long.map_or(String::new(), |long| format!(", long in {:.0} s", long - now));
        format!("next micro in {:.0} s{long}", micro - now)
    }

    fn log(&mut self, line: String) {
        self.output.log.push(line);
    }
}

const CLOCKS: &str = "break-clock.json";
const HISTORY: &str = "break-history.jsonl";
const IDEAS: &str = "break-ideas.json";
const LAST_BACKDROP: &str = "lastBackdrop";

fn describe(s: &BreakSettings) -> String {
    let long = if s.long_enabled { format!("every {} s for {} s", s.long_every, s.long_length) } else { "off".into() };
    let away = match s.away_mode {
        AwayMode::Idle => "locked, asleep or 300 s idle",
        AwayMode::Fixed => "only locked or asleep (fixed)",
    };
    format!("micro every {} s for {} s, long {long}; away: {away}", s.micro_every, s.micro_length)
}

#[cfg(test)]
mod tests {
    use super::BreakKind::{Long, Micro};
    use super::*;
    use crate::signals::Recording;
    use crate::storage::tests::TempDir;
    use crate::time::{FixedClock, parse_iso8601, unix_secs};
    use std::time::Duration;

    /// 9:00 AM on an ordinary Tuesday, five hours west of UTC.
    fn morning() -> f64 {
        unix_secs(parse_iso8601("2026-12-22T14:00:00Z").unwrap())
    }

    fn on() -> BreakSettings {
        BreakSettings { enabled: true, start_sound: "in".into(), end_sound: "out".into(), ..BreakSettings::default() }
    }

    fn open(dir: Option<&TempDir>, settings: BreakSettings, now: f64, signed_in: Option<f64>) -> Breaks {
        let clock = Box::new(FixedClock { offset_secs: -5 * 3600, hour24: false });
        Breaks::open(dir.map(|d| d.0.clone()), clock, settings, now, signed_in)
    }

    fn typing() -> Now {
        Now::default()
    }

    fn recording(secs: u64) -> Now {
        let app = Recording { pid: 1, app: "call.exe".into(), lasted: Duration::from_secs(secs) };
        Now { recording: vec![app], ..Now::default() }
    }

    fn outcomes(b: &Breaks) -> Vec<(BreakKind, Outcome)> {
        b.history().records().iter().map(|r| (r.kind, r.outcome)).collect()
    }

    /// Ticks once a second from `from` to `to`, both included.
    fn run(b: &mut Breaks, from: f64, to: f64, signals: &Now) {
        for i in 0..=(to - from) as u32 {
            b.tick(from + f64::from(i), signals);
        }
    }

    const MICRO: f64 = 1200.0;

    #[test]
    fn a_break_from_countdown_to_history() {
        let (dir, t) = (TempDir::new("break-run"), morning());
        let mut b = open(Some(&dir), on(), t, None);
        assert_eq!(b.next_text(t).unwrap(), "Next: micro in 20 min");
        run(&mut b, t, t + MICRO, &typing());
        assert_eq!(
            b.countdown(t + MICRO + 2.0),
            Some(Countdown { kind: Micro, left: 28.0, total: 30.0, length: 20.0 })
        );
        assert_eq!((b.screen(t + MICRO), b.take_output().sound), (None, None));
        assert_eq!(b.next_text(t).unwrap(), "Break now");
        assert!(!dir.0.join(IDEAS).exists()); // not seen yet
        run(&mut b, t + MICRO + 1.0, t + MICRO + 30.0, &typing());
        assert_eq!(b.take_output().sound.as_deref(), Some("in"));
        let screen = b.screen(t + MICRO + 35.0).unwrap();
        assert_eq!((screen.kind, screen.left, screen.total, screen.paused), (Micro, 15.0, 20.0, false));
        assert_eq!((screen.started, screen.holiday), (t + MICRO + 30.0, None));
        assert!(screen.show_agents && screen.party_mode && screen.holiday_hats);
        assert!(!screen.idea.as_ref().unwrap().text.contains("{seconds}"));
        assert_eq!(b.recent, [screen.idea.unwrap().text]);
        run(&mut b, t + MICRO + 31.0, t + MICRO + 50.0, &typing());
        assert_eq!((b.screen(t + MICRO + 50.0), b.take_output().sound.as_deref()), (None, Some("out")));
        assert_eq!(outcomes(&b), [(Micro, Outcome::Taken)]);
        // all of it is there for the next launch, and the next background is another one
        let again = open(Some(&dir), on(), t + MICRO + 60.0, None);
        assert_eq!(again.history(), b.history());
        assert_eq!((again.recent.clone(), again.last_backdrop), (b.recent.clone(), Some(b.backdrop)));
        assert_eq!(again.next_text(t + MICRO + 60.0).unwrap(), "Next: micro in 19 min");
    }

    #[test]
    fn the_buttons_on_the_break_screen() {
        let t = morning();
        let mut b = open(None, on(), t, None);
        assert!(b.simulate("long", t));
        b.start_now(t + 1.0);
        let first = b.screen(t + 1.0).unwrap().idea.unwrap();
        b.act(BreakAction::Reroll, t + 2.0);
        let second = b.screen(t + 2.0).unwrap().idea.unwrap();
        assert!(second != first && second.level == 0);
        b.act(BreakAction::SurpriseMe, t + 3.0);
        assert_eq!(b.recent.len(), 3);
        b.act(BreakAction::TogglePause, t + 11.0);
        let paused = b.screen(t + 500.0).unwrap();
        assert_eq!((paused.paused, paused.left, paused.started), (true, 290.0, t + 1.0));
        b.act(BreakAction::TogglePause, t + 500.0);
        assert_eq!(b.screen(t + 510.0).unwrap().left, 280.0);
        b.take_output();
        b.act(BreakAction::BackToWork, t + 510.0);
        assert_eq!((b.phase(), b.take_output().sound), (Phase::Working, None));
        assert!(b.history().records().is_empty()); // a test break leaves no history
        // a real one that is snoozed
        b.tick(t + MICRO, &typing());
        b.start_now(t + MICRO);
        b.act(BreakAction::Snooze, t + MICRO + 1.0);
        assert_eq!(outcomes(&b), [(Micro, Outcome::Snoozed)]);
        assert_eq!(b.next_text(t + MICRO + 1.0).unwrap(), "Next: micro in 5 min");
    }

    #[test]
    fn why_a_due_break_waits() {
        let t = morning();
        let due = t + MICRO;
        let waiting = |b: &Breaks| b.next_text(due + 1.0).unwrap();
        let mut b = open(None, on(), t, None);
        b.tick(due, &recording(10));
        assert_eq!(waiting(&b), "Next: a break is waiting for your call to end");
        b.tick(due + 1.0, &Now { voice_call: true, ..Now::default() });
        assert_eq!(waiting(&b), "Next: a break is waiting for your voice call to end");
        b.signal(Change::Locked, due + 2.0, &typing());
        assert_eq!(waiting(&b), "Next: a break is waiting for the screen to unlock");
        b.signal(Change::Unlocked, due + 3.0, &typing());
        b.tick(due + 3.0, &recording(9)); // under ten seconds holds nothing back
        assert!(b.phase().is_countdown());
        assert_eq!(b.held, None);
        // a call stops the countdown; a recording that just began only as it runs out
        b.tick(due + 5.0, &recording(11));
        assert_eq!(b.phase(), Phase::Working);
        b.tick(due + 6.0, &typing());
        b.tick(due + 35.0, &recording(1));
        assert!(b.phase().is_countdown());
        b.tick(due + 36.0, &recording(1));
        assert_eq!(b.phase(), Phase::Working);
        assert!(b.history().records().is_empty());
        // with Wait during calls off, only Pulse's own call holds
        let mut b = open(None, BreakSettings { wait_for_calls: false, ..on() }, t, None);
        b.tick(due, &Now { voice_call: true, ..Now::default() });
        assert_eq!(b.phase(), Phase::Working);
        b.tick(due + 1.0, &recording(60));
        assert!(b.phase().is_countdown());
    }

    #[test]
    fn time_on_a_call_is_not_time_away() {
        let t = morning();
        let idle = |secs, call: bool| Now {
            idle: Duration::from_secs(secs),
            ..if call { recording(60) } else { Now::default() }
        };
        let mut b = open(None, on(), t, None);
        b.tick(t + 600.0, &idle(400, true));
        b.tick(t + 601.0, &idle(401, false)); // hung up a second ago
        assert!(b.history().records().is_empty());
        b.tick(t + 900.0, &idle(700, false));
        assert_eq!(outcomes(&b), [(Micro, Outcome::Away), (Long, Outcome::Away)]);
        b.tick(t + 901.0, &idle(701, false));
        assert_eq!(b.history().records().len(), 2);
    }

    #[test]
    fn a_lock_and_a_sleep_count_from_when_they_happened() {
        let (dir, t) = (TempDir::new("break-away"), morning());
        let mut b = open(Some(&dir), on(), t, None);
        b.tick(t + MICRO, &typing());
        b.start_now(t + MICRO);
        b.signal(Change::Locked, t + MICRO + 5.0, &typing());
        assert_eq!(b.phase(), Phase::Working); // the break leaves the screen at once
        b.signal(Change::Unlocked, t + MICRO + 10.0, &typing());
        assert!(b.history().records().is_empty()); // too short: still due
        b.tick(t + MICRO + 11.0, &typing());
        assert!(b.phase().is_countdown());
        b.signal(Change::Asleep, t + MICRO + 12.0, &typing());
        b.signal(Change::Awake, t + MICRO + 4000.0, &typing());
        assert_eq!(outcomes(&b), [(Micro, Outcome::Away), (Long, Outcome::Away)]);
        assert_eq!(b.next_text(t + MICRO + 4000.0).unwrap(), "Next: micro in 20 min");
        // an unlock Pulse never saw the lock of
        b.signal(Change::Unlocked, t + MICRO + 4001.0, &typing());
        assert_eq!(b.history().records().len(), 2);
    }

    #[test]
    fn a_restart_counts_the_time_the_pc_was_off() {
        let (dir, t) = (TempDir::new("break-restart"), morning());
        let fixed = BreakSettings { away_mode: AwayMode::Fixed, ..on() };
        let mut b = open(Some(&dir), fixed.clone(), t, None);
        b.quit(t + 60.0);
        // quit for an hour with the person signed in all along: the fixed schedule doesn't count it
        let quit_only = open(Some(&dir), fixed.clone(), t + 3700.0, Some(t - 100.0));
        assert!(quit_only.history().records().is_empty());
        let off = open(Some(&dir), fixed, t + 3700.0, Some(t + 3600.0));
        assert_eq!(outcomes(&off), [(Micro, Outcome::Away), (Long, Outcome::Away)]);
    }

    #[test]
    fn quitting_during_a_break_skips_it() {
        let (dir, t) = (TempDir::new("break-quit"), morning());
        let mut b = open(Some(&dir), on(), t, None);
        b.tick(t + MICRO, &typing());
        b.start_now(t + MICRO);
        b.quit(t + MICRO + 3.0);
        let again = open(Some(&dir), on(), t + MICRO + 5.0, None);
        assert_eq!(outcomes(&again), [(Micro, Outcome::Skipped)]);
        assert_eq!(again.phase(), Phase::Working);
    }

    #[test]
    fn the_cups_pause_outlasts_a_restart() {
        let (dir, t) = (TempDir::new("break-pause"), morning());
        let mut b = open(Some(&dir), on(), t, None);
        b.pause_breaks(7200.0, t);
        let again = open(Some(&dir), on(), t + 1.0, None);
        assert_eq!(again.next_text(t + 1.0).unwrap(), "Breaks paused until 11:00 AM");
        b.pause_breaks(f64::INFINITY, t);
        let mut again = open(Some(&dir), on(), t + 1.0, None);
        assert_eq!(again.next_text(t + 1.0).unwrap(), "Breaks paused until you resume");
        again.resume_breaks(t + 2.0);
        assert_eq!(open(Some(&dir), on(), t + 3.0, None).paused_until(t + 3.0), None);
    }

    #[test]
    fn test_breaks_and_stand_ins() {
        let t = morning();
        let mut b = open(None, BreakSettings { collection: super::super::Collection::V2, ..on() }, t, None);
        assert!(!b.simulate("lunch", t));
        assert!(b.simulate("backdrops", t));
        b.simulated.holiday = Some("christmas".into());
        b.start_now(t);
        let seen: Vec<Backdrop> = (0..7)
            .map(|i| {
                b.tick(t + f64::from(i) * 5.0 + 1.0, &typing());
                b.screen(t).unwrap().backdrop
            })
            .collect();
        assert_eq!(seen, Backdrop::ALL[7..]);
        assert_eq!(b.screen(t).unwrap().holiday, None);
        b.act(BreakAction::BackToWork, t + 40.0);
        let seen_before = b.recent.clone();
        b.simulated.idea = Some("Stretch".into());
        b.simulated.backdrop = Some(Backdrop::Eclipse);
        assert!(b.simulate("micro", t + 41.0));
        b.start_now(t + 41.0);
        let screen = b.screen(t + 41.0).unwrap();
        assert_eq!((screen.idea, screen.backdrop), (Some(BreakIdea::own("Stretch")), Backdrop::Eclipse));
        assert_eq!(screen.holiday.unwrap().name, "christmas");
        assert_eq!(b.recent, seen_before); // a stand-in isn't remembered
        // breaks off: the request waits
        assert!(!open(None, BreakSettings::default(), t, None).simulate("micro", t));
    }

    #[test]
    fn todays_holiday_is_by_the_local_date() {
        // 11 PM on December 23 in New York is already the 24th in UTC
        let eve = unix_secs(parse_iso8601("2026-12-24T04:00:00Z").unwrap());
        let film = |now: f64, holidays| {
            let mut b = open(None, BreakSettings { holidays, ..on() }, now, None);
            b.simulate("micro", now);
            b.start_now(now);
            b.screen(now).unwrap().holiday.map(|h| h.name)
        };
        assert_eq!(film(eve, true), None);
        assert_eq!(film(eve + 3600.0, true), Some("christmas"));
        assert_eq!(film(eve + 3600.0, false), None);
    }

    #[test]
    fn settings_apply_while_running() {
        let t = morning();
        let mut b = open(None, BreakSettings::default(), t, None);
        assert_eq!((b.needs_ticks(), b.next_text(t)), (false, None));
        b.set_settings(on(), t + 5000.0, &typing());
        assert_eq!(b.next_text(t + 5000.0).unwrap(), "Next: micro in 20 min");
        b.simulate("micro", t + 5000.0);
        b.set_settings(BreakSettings { ideas: false, ..on() }, t + 5001.0, &typing());
        b.start_now(t + 5001.0);
        b.act(BreakAction::Reroll, t + 5002.0);
        assert_eq!(b.screen(t + 5002.0).unwrap().idea, None);
        b.set_settings(BreakSettings::default(), t + 5003.0, &typing());
        assert_eq!((b.phase(), b.needs_ticks()), (Phase::Working, false));
    }

    #[test]
    fn the_countdowns_x_skips_only_a_countdown() {
        let t = morning();
        let mut b = open(None, on(), t, None);
        b.tick(t + MICRO, &typing());
        b.dismiss_countdown(t + MICRO + 1.0);
        assert_eq!(outcomes(&b), [(Micro, Outcome::Skipped)]);
        b.simulate("micro", t + MICRO + 2.0);
        b.start_now(t + MICRO + 2.0);
        b.dismiss_countdown(t + MICRO + 3.0);
        assert!(b.screen(t + MICRO + 3.0).is_some());
    }

    #[test]
    fn the_clocks_are_saved_once_a_minute() {
        let (dir, t) = (TempDir::new("break-clock"), morning());
        let mut b = open(Some(&dir), on(), t, None);
        let saved_at =
            || Json::parse_bytes(&std::fs::read(dir.0.join(CLOCKS)).unwrap()).unwrap().get("savedAt").as_f64();
        run(&mut b, t, t + 59.0, &typing());
        assert_eq!(saved_at(), Some(t));
        run(&mut b, t + 60.0, t + 61.0, &typing());
        assert_eq!(saved_at(), Some(t + 60.0));
    }
}
