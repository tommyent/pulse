//! The PC's battery: its reading, the levels and their alerts, and the card's lines. Ported from
//! `Sources/Pulse/Battery.swift` and `BatteryAlert.swift`. Windows gives no "condition", no adapter wattage and no time
//! until full, so those lines aren't there; what it does give comes through `system`.

pub mod pushover;
pub mod sounds;
#[cfg(windows)]
mod system;

#[cfg(windows)]
pub use system::{details, read, watch};

use crate::json::Json;

/// The battery right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub percent: u8,
    pub on_ac: bool,
    /// On battery only; `None` while Windows is still estimating.
    pub minutes_left: Option<u32>,
    pub simulated: bool,
}

impl Reading {
    /// `simulatedBattery`: "8" is on battery at 8%, "8 25" adds 25 minutes left, "8 ac" is plugged in.
    pub fn simulated(spec: &str) -> Option<Reading> {
        let mut parts = spec.split_whitespace();
        let percent = parts.next()?.parse().ok().filter(|p| *p <= 100)?;
        let rest: Vec<&str> = parts.collect();
        let on_ac = rest.contains(&"ac");
        let minutes_left = if on_ac { None } else { rest.iter().find_map(|p| p.parse().ok()) };
        Some(Reading { percent, on_ac, minutes_left, simulated: true })
    }

    /// The ring's tooltip.
    pub fn summary(&self) -> String {
        let state = match self.minutes_left {
            _ if self.on_ac => ", plugged in".to_owned(),
            Some(minutes) => format!(", about {} left", time_left(minutes)),
            None => String::new(),
        };
        format!("{}%{state}{}", self.percent, self.simulated_note())
    }

    fn simulated_note(&self) -> &'static str {
        if self.simulated { " (simulated)" } else { "" }
    }
}

/// "1 hr, 5 min".
pub fn time_left(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} hr"),
        (h, m) => format!("{h} hr, {m} min"),
    }
}

/// Green, yellow and red.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Ok,
    Low,
    Critical,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub show_in_rail: bool,
    pub alerts: bool,
    /// Yellow at or below.
    pub low_percent: u8,
    /// Red at or below.
    pub critical_percent: u8,
    /// `None` is silent.
    pub low_sound: Option<String>,
    pub low_loops: bool,
    pub critical_sound: Option<String>,
    pub critical_loops: bool,
    /// Only when `pushover.env` has the keys.
    pub pushover: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            show_in_rail: true,
            alerts: true,
            low_percent: 20,
            critical_percent: 10,
            low_sound: Some(sounds::LOW.into()),
            low_loops: false,
            critical_sound: Some(sounds::CRITICAL.into()),
            critical_loops: true,
            pushover: true,
        }
    }
}

impl Settings {
    /// The levels move in steps of 5 and stay 5 apart, as the steppers in Settings do.
    pub const STEP: u8 = 5;

    pub fn low_range(&self) -> std::ops::RangeInclusive<u8> {
        self.critical_percent + Self::STEP..=90
    }

    pub fn critical_range(&self) -> std::ops::RangeInclusive<u8> {
        Self::STEP..=self.low_percent - Self::STEP
    }

    pub fn level(&self, percent: u8) -> Level {
        if percent <= self.critical_percent {
            Level::Critical
        } else if percent <= self.low_percent {
            Level::Low
        } else {
            Level::Ok
        }
    }

    /// Reads what `saved` gave, key by key. A value that is missing or makes no sense keeps its default.
    pub fn read<'a>(get: impl Fn(&str) -> &'a Json) -> Settings {
        let d = Settings::default();
        let flag = |key: &str, default: bool| get(key).as_bool().unwrap_or(default);
        let sound = |key: &str, default: Option<String>| match get(key).as_str() {
            Some("") => None, // silent
            Some(name) => Some(name.to_owned()),
            None => default,
        };
        let percent = |key: &str| get(key).as_f64().filter(|p| (5.0..=90.0).contains(p)).map(|p| p as u8);
        let (low_percent, critical_percent) = match (percent("lowPercent"), percent("criticalPercent")) {
            (Some(low), Some(critical)) if critical + Self::STEP <= low => (low, critical),
            _ => (d.low_percent, d.critical_percent),
        };
        Settings {
            show_in_rail: flag("showInRail", d.show_in_rail),
            alerts: flag("alerts", d.alerts),
            low_percent,
            critical_percent,
            low_sound: sound("lowSound", d.low_sound),
            low_loops: flag("lowLoops", d.low_loops),
            critical_sound: sound("criticalSound", d.critical_sound),
            critical_loops: flag("criticalLoops", d.critical_loops),
            pushover: flag("pushover", d.pushover),
        }
    }

    /// Every setting under its key.
    pub fn saved(&self) -> [(&'static str, Json); 9] {
        [
            ("showInRail", self.show_in_rail.into()),
            ("alerts", self.alerts.into()),
            ("lowPercent", f64::from(self.low_percent).into()),
            ("criticalPercent", f64::from(self.critical_percent).into()),
            ("lowSound", self.low_sound.clone().unwrap_or_default().into()),
            ("lowLoops", self.low_loops.into()),
            ("criticalSound", self.critical_sound.clone().unwrap_or_default().into()),
            ("criticalLoops", self.critical_loops.into()),
            ("pushover", self.pushover.into()),
        ]
    }
}

/// What a new reading or a changed setting does to the alert on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Step {
    /// Take the alert away and stop its sound: plugged in, or alerts were switched off.
    pub close: bool,
    /// Put this alert up, in place of one that is there.
    pub show: Option<Level>,
}

/// Each level alerts once per discharge, on the way down. Plugging in rearms both; so does charge climbing back above a
/// level (a threshold moved under it).
#[derive(Debug)]
pub struct Alerts {
    announced: Level,
}

impl Default for Alerts {
    fn default() -> Self {
        Alerts { announced: Level::Ok }
    }
}

impl Alerts {
    pub fn update(&mut self, reading: Option<Reading>, settings: &Settings) -> Step {
        let discharging = reading.filter(|r| !r.on_ac);
        let level = discharging.map_or(Level::Ok, |r| settings.level(r.percent));
        let crossed = level > std::mem::replace(&mut self.announced, level);
        Step {
            close: discharging.is_none() || !settings.alerts,
            show: (crossed && settings.alerts).then_some(level), // counted as announced with the alerts off too
        }
    }
}

/// The alert's words, over its percentage.
pub fn alert_title(level: Level) -> &'static str {
    if level == Level::Critical { "Battery critical" } else { "Battery low" }
}

pub fn alert_text(reading: Option<Reading>) -> String {
    let left = reading.and_then(|r| r.minutes_left).map(|m| format!("About {} left. ", time_left(m)));
    format!("{}Plug in your PC before it goes to sleep.", left.unwrap_or_default())
}

/// The title and message pushed to the phone at the critical level.
pub fn push_text(reading: Reading, computer: Option<&str>) -> (String, String) {
    let left = reading.minutes_left.map(|m| format!(" with about {} left", time_left(m))).unwrap_or_default();
    (
        format!("Battery critical: {}%", reading.percent),
        format!("{} is at {}%{left}. Plug it in.", computer.unwrap_or("Your PC"), reading.percent),
    )
}

/// One battery as its driver reports it. `None` is a value the driver says it doesn't know.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pack {
    /// Capacities and rates are in units of the driver's own, not mWh and mW.
    pub relative: bool,
    pub designed: Option<u32>,
    pub full: Option<u32>,
    pub cycles: Option<u32>,
    /// mW into the battery, negative out of it.
    pub rate: Option<i32>,
}

/// The battery card's lines beyond the charge.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub charging: bool,
    /// Into the battery while charging, out of it (negative) on battery.
    pub battery_watts: Option<f64>,
    /// Full charge against design capacity, in percent.
    pub max_capacity: Option<u8>,
    pub cycles: Option<u32>,
    pub battery_saver: bool,
}

impl Details {
    /// A laptop with two batteries drains and wears them as one, so capacities and rates add up when every battery gives
    /// them. Cycles don't add up to anything: with two batteries they are left out.
    pub fn of(charging: bool, battery_saver: bool, packs: &[Pack]) -> Details {
        let all = |value: &dyn Fn(&Pack) -> Option<f64>| -> Option<f64> {
            (!packs.is_empty()).then(|| packs.iter().map(value).sum::<Option<f64>>())?
        };
        let comparable = packs.len() == 1 || packs.iter().all(|p| !p.relative);
        let designed = all(&|p| p.designed.map(f64::from)).filter(|d| comparable && *d > 0.0);
        let full = all(&|p| p.full.map(f64::from)).filter(|f| *f > 0.0);
        Details {
            charging,
            battery_watts: all(&|p| p.rate.filter(|_| !p.relative).map(|mw| f64::from(mw) / 1000.0)),
            // A new battery can hold a little more than it was designed for.
            max_capacity: designed.zip(full).map(|(d, f)| (f / d * 100.0).round().min(100.0) as u8),
            cycles: if let [pack] = packs { pack.cycles } else { None },
            battery_saver,
        }
    }

    /// "100% · Charging", or "64% · On battery, about 3 hr left".
    pub fn status(&self, reading: Reading) -> String {
        let state = match reading.minutes_left {
            Some(minutes) if !reading.on_ac => format!("On battery, about {} left", time_left(minutes)),
            None if !reading.on_ac => "On battery".into(),
            _ if self.charging => "Charging".into(),
            _ if reading.percent >= 100 => "Plugged in, fully charged".into(),
            _ => "Plugged in, not charging".into(),
        };
        format!("{}% · {state}{}", reading.percent, reading.simulated_note())
    }

    /// "The PC is using 8.0 W" on battery, "Charging at 2.2 W" while it charges. Plugged in, Windows doesn't say what the
    /// PC draws. A non-breaking space keeps each number with its unit.
    pub fn power(&self, reading: Reading) -> Option<String> {
        let watts = self.battery_watts?;
        if reading.on_ac && self.charging && watts >= 0.1 {
            Some(format!("Charging at {watts:.1}\u{a0}W"))
        } else if !reading.on_ac && watts < 0.0 {
            Some(format!("The PC is using {:.1}\u{a0}W", -watts))
        } else {
            None
        }
    }

    /// Under the status line, in the card's order.
    pub fn lines(&self, reading: Reading) -> Vec<String> {
        let cycles = self.cycles.map(|n| if n == 1 { "1 cycle".into() } else { format!("{n} cycles") });
        [
            self.power(reading),
            self.max_capacity.map(|c| format!("Maximum Capacity {c}%")),
            cycles,
            self.battery_saver.then(|| "Battery saver is on".into()),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// Windows' `SYSTEM_POWER_STATUS`: its line, battery flag, percent, saver flag and seconds left.
#[cfg(any(windows, test))]
#[derive(Clone, Copy)]
struct PowerStatus {
    line: u8,
    flag: u8,
    percent: u8,
    saver: u8,
    seconds: u32,
}

/// `None` on a PC without a battery, and while Windows can't say what the battery holds.
#[cfg(any(windows, test))]
fn from_power_status(s: PowerStatus) -> Option<(Reading, bool, bool)> {
    const NO_BATTERY: u8 = 128;
    const UNKNOWN: u8 = 255;
    if s.percent == UNKNOWN || (s.flag != UNKNOWN && s.flag & NO_BATTERY != 0) || s.line == UNKNOWN {
        return None;
    }
    let on_ac = s.line == 1;
    let minutes_left = (!on_ac && s.seconds != u32::MAX).then_some(s.seconds / 60).filter(|m| *m > 0);
    let charging = on_ac && s.flag != UNKNOWN && s.flag & 8 != 0;
    Some((Reading { percent: s.percent.min(100), on_ac, minutes_left, simulated: false }, charging, s.saver == 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(percent: u8) -> Reading {
        Reading { percent, on_ac: false, minutes_left: None, simulated: false }
    }

    fn ac(percent: u8) -> Reading {
        Reading { on_ac: true, ..on(percent) }
    }

    #[test]
    fn levels_at_their_thresholds() {
        let s = Settings::default();
        let levels = [100, 21, 20, 11, 10, 0].map(|p| s.level(p));
        assert_eq!(levels, [Level::Ok, Level::Ok, Level::Low, Level::Low, Level::Critical, Level::Critical]);
        let moved = Settings { low_percent: 40, critical_percent: 25, ..s };
        assert_eq!([40, 41, 25].map(|p| moved.level(p)), [Level::Low, Level::Ok, Level::Critical]);
        assert_eq!((moved.low_range(), moved.critical_range()), (30..=90, 5..=35));
    }

    #[test]
    fn each_level_alerts_once_per_discharge() {
        let s = Settings::default();
        let mut alerts = Alerts::default();
        let mut shown = |r: Option<Reading>, s: &Settings| alerts.update(r, s).show;
        assert_eq!([50, 20, 19, 15].map(|p| shown(Some(on(p)), &s)), [None, Some(Level::Low), None, None]);
        assert_eq!([10, 9, 1].map(|p| shown(Some(on(p)), &s)), [Some(Level::Critical), None, None]);
        assert_eq!(shown(Some(ac(9)), &s), None);
        assert_eq!(shown(Some(on(9)), &s), Some(Level::Critical), "unplugged still low: it says so again");
        assert_eq!(shown(None, &s), None, "the battery is gone");
        assert_eq!(shown(Some(on(5)), &s), Some(Level::Critical), "woke far down: only the worse alert");
        assert_eq!([ac(5), ac(50), on(49)].map(|r| shown(Some(r), &s)), [None; 3]);
        assert_eq!(shown(Some(on(15)), &s), Some(Level::Low));
        let lower = Settings { low_percent: 10, critical_percent: 5, ..s };
        assert_eq!(shown(Some(on(15)), &lower), None, "the threshold moved under the charge");
        assert_eq!(shown(Some(on(10)), &lower), Some(Level::Low));
    }

    #[test]
    fn an_alert_goes_when_plugged_in_or_switched_off() {
        let s = Settings::default();
        let off = Settings { alerts: false, ..s.clone() };
        let mut alerts = Alerts::default();
        assert_eq!(alerts.update(Some(on(8)), &s), Step { close: false, show: Some(Level::Critical) });
        assert_eq!(alerts.update(Some(on(7)), &s), Step::default(), "it stays up");
        assert_eq!(alerts.update(Some(on(7)), &off), Step { close: true, show: None });
        assert_eq!(alerts.update(Some(on(7)), &s), Step::default(), "switched on again: nothing new to say");
        assert_eq!(alerts.update(Some(ac(7)), &s), Step { close: true, show: None });
        assert_eq!(alerts.update(Some(on(6)), &off).show, None);
        assert_eq!(alerts.update(Some(on(6)), &s).show, None, "passed while the alerts were off");
    }

    #[test]
    fn simulated_readings() {
        let eight = Reading { simulated: true, ..on(8) };
        assert_eq!(Reading::simulated("8"), Some(eight));
        assert_eq!(Reading::simulated("8 25"), Some(Reading { minutes_left: Some(25), ..eight }));
        assert_eq!(Reading::simulated("8 ac"), Some(Reading { on_ac: true, ..eight }));
        assert_eq!(Reading::simulated("8 25 ac").unwrap().minutes_left, None);
        assert_eq!(["", "x", "101", "-1", "300"].map(Reading::simulated), [None; 5]);
        assert_eq!((eight.summary(), ac(50).summary()), ("8% (simulated)".into(), "50%, plugged in".into()));
        assert_eq!(Reading { minutes_left: Some(65), ..on(30) }.summary(), "30%, about 1 hr, 5 min left");
    }

    #[test]
    fn time_in_words() {
        assert_eq!([5, 60, 65, 180, 1500].map(time_left), ["5 min", "1 hr", "1 hr, 5 min", "3 hr", "25 hr"]);
    }

    #[test]
    fn alert_words() {
        let low = Reading { minutes_left: Some(25), ..on(8) };
        assert_eq!(alert_text(Some(low)), "About 25 min left. Plug in your PC before it goes to sleep.");
        assert_eq!(alert_text(None), "Plug in your PC before it goes to sleep.");
        assert_eq!(
            push_text(low, Some("DESK")),
            ("Battery critical: 8%".into(), "DESK is at 8% with about 25 min left. Plug it in.".into())
        );
        assert_eq!(push_text(on(8), None).1, "Your PC is at 8%. Plug it in.");
    }

    #[test]
    fn settings_round_trip_and_ignore_nonsense() {
        let changed = Settings {
            show_in_rail: false,
            low_percent: 45,
            critical_percent: 15,
            low_sound: None,
            critical_sound: Some("Mine".into()),
            low_loops: true,
            pushover: false,
            ..Settings::default()
        };
        let read = |text: &str| {
            let json = Json::parse(text).unwrap();
            Settings::read(|key| json.get(key))
        };
        assert_eq!(read(&crate::json::obj(changed.saved()).to_pretty()), changed);
        assert_eq!(read("{}"), Settings::default());
        for odd in [
            r#"{"lowPercent": 10, "criticalPercent": 10}"#, // the levels must stay apart
            r#"{"lowPercent": 400, "criticalPercent": -3}"#,
            r#"{"lowPercent": "20", "alerts": 1, "lowSound": 7}"#,
        ] {
            assert_eq!(read(odd), Settings::default(), "{odd}");
        }
    }

    #[test]
    fn windows_power_status() {
        let status = PowerStatus { line: 0, flag: 0, percent: 64, saver: 0, seconds: 10_800 };
        let read = |s| from_power_status(s);
        assert_eq!(read(status), Some((Reading { minutes_left: Some(180), ..on(64) }, false, false)));
        assert_eq!(read(PowerStatus { seconds: u32::MAX, saver: 1, ..status }), Some((on(64), false, true)));
        assert_eq!(read(PowerStatus { line: 1, flag: 9, ..status }), Some((ac(64), true, false)));
        assert_eq!(read(PowerStatus { line: 1, flag: 1, ..status }), Some((ac(64), false, false)));
        assert_eq!(read(PowerStatus { flag: 255, ..status }).map(|r| r.1), Some(false), "255 isn't every flag at once");
        for none in [
            PowerStatus { flag: 128, ..status },
            PowerStatus { percent: 255, ..status },
            PowerStatus { line: 255, ..status },
        ] {
            assert_eq!(read(none), None);
        }
    }

    #[test]
    fn card_lines_say_only_what_windows_knows() {
        let pack =
            Pack { relative: false, designed: Some(50_000), full: Some(47_500), cycles: Some(234), rate: Some(2_242) };
        let charging = Details::of(true, false, &[pack]);
        assert_eq!(charging.status(ac(100)), "100% · Charging");
        assert_eq!(charging.lines(ac(80)), ["Charging at 2.2\u{a0}W", "Maximum Capacity 95%", "234 cycles"]);
        let draining = Details::of(false, true, &[Pack { rate: Some(-8_000), cycles: Some(1), ..pack }]);
        assert_eq!(draining.status(Reading { minutes_left: Some(180), ..on(64) }), "64% · On battery, about 3 hr left");
        assert_eq!(draining.status(on(64)), "64% · On battery");
        assert_eq!(
            draining.lines(on(64)),
            ["The PC is using 8.0\u{a0}W", "Maximum Capacity 95%", "1 cycle", "Battery saver is on"]
        );
        assert_eq!(draining.power(ac(64)), None, "just plugged in, the rate is still the old one");
        assert_eq!(charging.power(on(64)), None, "just unplugged, the charging rate is still the old one");
        let idle = Details::of(false, false, &[Pack { rate: Some(0), ..pack }]);
        assert_eq!((idle.status(ac(100)), idle.power(ac(100))), ("100% · Plugged in, fully charged".into(), None));
        assert_eq!(idle.status(ac(80)), "80% · Plugged in, not charging");
        assert_eq!(Details::of(false, false, &[]).lines(on(50)), Vec::<String>::new());
        assert_eq!(Details::of(false, false, &[Pack::default()]).lines(on(50)), Vec::<String>::new());
        let relative = Details::of(false, false, &[Pack { relative: true, rate: Some(-40), ..pack }]);
        assert_eq!(relative.lines(on(50)), ["Maximum Capacity 95%", "234 cycles"], "no watts from unknown units");
        assert_eq!(Details::of(false, false, &[Pack { full: Some(51_000), ..pack }]).max_capacity, Some(100));
    }

    #[test]
    fn two_batteries_count_as_one() {
        let a =
            Pack { designed: Some(20_000), full: Some(10_000), cycles: Some(3), rate: Some(-5_000), ..Pack::default() };
        let b = Pack { designed: Some(20_000), full: Some(20_000), rate: Some(0), ..a };
        let both = Details::of(false, false, &[a, b]);
        assert_eq!((both.max_capacity, both.battery_watts, both.cycles), (Some(75), Some(-5.0), None));
        let silent = Details::of(false, false, &[a, Pack { rate: None, full: None, ..b }]);
        assert_eq!((silent.max_capacity, silent.battery_watts), (None, None), "half a sum is a wrong number");
        assert_eq!(Details::of(false, false, &[a, Pack { relative: true, ..b }]).max_capacity, None);
    }
}
