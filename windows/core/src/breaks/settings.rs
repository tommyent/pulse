use super::scene::{Collection, STANDARD};
use super::{BreakKind, Event, Outcome};
use crate::json::{Json, obj};

/// What counts as a break taken without one on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AwayMode {
    /// The screen locked, the PC asleep, or 5 minutes with no input.
    #[default]
    Idle,
    /// Only locked or asleep, for people who watch the screen without touching it.
    Fixed,
}

impl AwayMode {
    pub const ALL: [AwayMode; 2] = [AwayMode::Idle, AwayMode::Fixed];

    fn key(self) -> &'static str {
        match self {
            AwayMode::Idle => "idle",
            AwayMode::Fixed => "fixed",
        }
    }
}

/// Lengths are seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct BreakSettings {
    /// A window over every screen is opt-in.
    pub enabled: bool,
    pub micro_every: f64,
    pub micro_length: f64,
    pub long_enabled: bool,
    pub long_every: f64,
    pub long_length: f64,
    /// A preset's name, or "#RRGGBB".
    pub color: String,
    pub collection: Collection,
    pub show_agents: bool,
    /// Hats, costumes and props on the agents.
    pub party_mode: bool,
    /// A holiday's video behind the countdown, and its hats that week.
    pub holidays: bool,
    pub ideas: bool,
    /// 0 easy, 1 middle, 2 wild.
    pub idea_level: u8,
    /// The person's own ideas, one per line.
    pub own_ideas: String,
    pub away_mode: AwayMode,
    /// A break due while an app records from a microphone waits for the call to end.
    pub wait_for_calls: bool,
    /// A sound's name, as the pickers list them; "" is None.
    pub start_sound: String,
    pub end_sound: String,
}

impl Default for BreakSettings {
    fn default() -> Self {
        BreakSettings {
            enabled: false,
            micro_every: 20.0 * 60.0,
            micro_length: 20.0,
            long_enabled: true,
            long_every: 60.0 * 60.0,
            long_length: 5.0 * 60.0,
            color: STANDARD.name.into(),
            collection: Collection::V1,
            show_agents: true,
            party_mode: true,
            holidays: true,
            ideas: true,
            idea_level: 0,
            own_ideas: String::new(),
            away_mode: AwayMode::Idle,
            wait_for_calls: true,
            start_sound: "Windows Notify Calendar".into(),
            end_sound: "chimes".into(),
        }
    }
}

impl BreakSettings {
    pub const LEVELS: [&str; 3] = ["Easy", "Middle", "Wild"];

    pub fn length(&self, kind: BreakKind) -> f64 {
        match kind {
            BreakKind::Micro => self.micro_length,
            BreakKind::Long => self.long_length,
        }
    }

    /// The sound a break event plays: one as a break starts, another when it runs its full length, so it can be taken
    /// with the eyes closed. Nothing for Snooze, skipping or Back to Work: then you're looking already.
    pub fn sound(&self, event: &Event) -> Option<&str> {
        let name = match event {
            Event::Start(_) => &self.start_sound,
            Event::End { outcome: Some(Outcome::Taken), .. } => &self.end_sound,
            _ => return None,
        };
        (!name.is_empty()).then_some(name)
    }

    /// Every value may be missing or unreadable: it costs only that value, so own ideas survive a bad colour. The names
    /// are the Mac's.
    pub fn from_json(json: &Json) -> BreakSettings {
        let d = BreakSettings::default();
        let flag = |key, default| json.get(key).as_bool().unwrap_or(default);
        let text = |key, default: String| json.get(key).as_str().map_or(default, str::to_owned);
        // A length of zero or less would bring breaks without end; the pickers never write one.
        let secs = |key, default| json.get(key).as_f64().filter(|s| (1.0..=86_400.0).contains(s)).unwrap_or(default);
        BreakSettings {
            enabled: flag("enabled", d.enabled),
            micro_every: secs("microEvery", d.micro_every),
            micro_length: secs("microLength", d.micro_length),
            long_enabled: flag("longEnabled", d.long_enabled),
            long_every: secs("longEvery", d.long_every),
            long_length: secs("longLength", d.long_length),
            color: text("color", d.color),
            collection: json.get("collection").as_str().and_then(Collection::from_key).unwrap_or(d.collection),
            show_agents: flag("showAgents", d.show_agents),
            party_mode: flag("partyMode", d.party_mode),
            holidays: flag("holidays", d.holidays),
            ideas: flag("ideas", d.ideas),
            idea_level: json.get("ideaLevel").as_f64().map_or(d.idea_level, |l| l.clamp(0.0, 2.0) as u8),
            own_ideas: text("ownIdeas", d.own_ideas),
            away_mode: AwayMode::ALL
                .into_iter()
                .find(|m| json.get("awayMode").as_str() == Some(m.key()))
                .unwrap_or(d.away_mode),
            wait_for_calls: flag("waitForCalls", d.wait_for_calls),
            start_sound: text("startSound", d.start_sound),
            end_sound: text("endSound", d.end_sound),
        }
    }

    pub fn to_json(&self) -> Json {
        obj([
            ("enabled", self.enabled.into()),
            ("microEvery", self.micro_every.into()),
            ("microLength", self.micro_length.into()),
            ("longEnabled", self.long_enabled.into()),
            ("longEvery", self.long_every.into()),
            ("longLength", self.long_length.into()),
            ("color", self.color.as_str().into()),
            ("collection", self.collection.key().into()),
            ("showAgents", self.show_agents.into()),
            ("partyMode", self.party_mode.into()),
            ("holidays", self.holidays.into()),
            ("ideas", self.ideas.into()),
            ("ideaLevel", f64::from(self.idea_level).into()),
            ("ownIdeas", self.own_ideas.as_str().into()),
            ("awayMode", self.away_mode.key().into()),
            ("waitForCalls", self.wait_for_calls.into()),
            ("startSound", self.start_sound.as_str().into()),
            ("endSound", self.end_sound.as_str().into()),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> BreakSettings {
        BreakSettings::from_json(&Json::parse(text).unwrap())
    }

    #[test]
    fn a_missing_or_unreadable_value_costs_only_itself() {
        assert_eq!(read("{}"), BreakSettings::default());
        assert_eq!(BreakSettings::default().color, "violet");
        let future = read(r#"{"collection":"V3","color":"amber","awayMode":"someday","microEvery":0}"#);
        assert_eq!(future, BreakSettings { color: "amber".into(), ..BreakSettings::default() });
        let partial =
            read(r#"{"enabled":true,"ideaLevel":9,"ownIdeas":"Hum a tune","level":4,"interests":["tea"],"later":1}"#);
        assert!(partial.enabled && partial.idea_level == 2 && partial.own_ideas == "Hum a tune");
        assert_eq!(partial.micro_every, 1200.0);
        assert!(!read(r#"{"holidays":false}"#).holidays);
    }

    #[test]
    fn every_value_survives_a_save() {
        let all = BreakSettings {
            enabled: true,
            micro_every: 600.0,
            micro_length: 45.0,
            long_enabled: false,
            long_every: 5400.0,
            long_length: 900.0,
            color: "#3FB8AF".into(),
            collection: Collection::V2,
            show_agents: false,
            party_mode: false,
            holidays: false,
            ideas: false,
            idea_level: 1,
            own_ideas: "Hum\nTea".into(),
            away_mode: AwayMode::Fixed,
            wait_for_calls: false,
            start_sound: String::new(),
            end_sound: "ding".into(),
        };
        assert_eq!(read(&all.to_json().to_pretty()), all);
    }

    #[test]
    fn sounds_only_as_a_break_starts_and_runs_out() {
        use BreakKind::{Long, Micro};
        let s = BreakSettings { start_sound: "in".into(), end_sound: "out".into(), ..BreakSettings::default() };
        let end = |kind, outcome| Event::End { kind, outcome, due: Some(0.0) };
        assert_eq!(s.sound(&Event::Start(Micro)), Some("in"));
        assert_eq!(s.sound(&Event::Start(Long)), Some("in"));
        assert_eq!(s.sound(&end(Long, Some(Outcome::Taken))), Some("out"));
        for outcome in
            [None, Some(Outcome::EndedEarly), Some(Outcome::Snoozed), Some(Outcome::Skipped), Some(Outcome::Away)]
        {
            assert_eq!(s.sound(&end(Micro, outcome)), None);
        }
        assert_eq!(s.sound(&Event::Countdown(Micro)), None);
        assert_eq!(s.sound(&Event::Away(vec![(Micro, 0.0)])), None);
        let quiet = BreakSettings { start_sound: String::new(), end_sound: String::new(), ..s };
        assert_eq!(quiet.sound(&Event::Start(Micro)), None);
        assert_eq!(quiet.sound(&end(Micro, Some(Outcome::Taken))), None);
    }
}
