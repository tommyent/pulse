//! The Agents pane's settings, with the Mac's names and defaults (`AgentSettings` in `Sources/Pulse/Agents.swift`).

use crate::json::{Json, obj};

#[derive(Clone, Debug, PartialEq)]
pub struct AgentSettings {
    /// Opt-in: while it's on, Pulse reads Rex all day.
    pub show_on_rail: bool,
    /// A sound's name; "" is None, because Rex has sounds of its own.
    pub sound: String,
    /// The centre-screen alert once an agent has waited `wait_minutes`.
    pub wait_alert: bool,
    pub wait_minutes: u32,
    /// The sound waits while an app uses the microphone or a Pulse voice call runs.
    pub hold_during_calls: bool,
    /// The pop-up, the sound and the alert wait while the screen is locked or the PC asleep.
    pub hold_while_locked: bool,
}

impl Default for AgentSettings {
    fn default() -> Self {
        AgentSettings {
            show_on_rail: false,
            sound: String::new(),
            wait_alert: true,
            wait_minutes: 5,
            hold_during_calls: true,
            hold_while_locked: true,
        }
    }
}

impl AgentSettings {
    pub const WAIT_CHOICES: [u32; 6] = [1, 2, 5, 10, 15, 30];

    /// The ring is on the rail only with the switch on and Rex found: without Rex there's nothing to read.
    pub fn on_rail(&self, rex_found: bool) -> bool {
        self.show_on_rail && rex_found
    }

    /// Every field may be missing or unreadable, which costs only that field.
    pub fn from_json(json: &Json) -> AgentSettings {
        let d = AgentSettings::default();
        let flag = |key: &str, default: bool| json.get(key).as_bool().unwrap_or(default);
        AgentSettings {
            show_on_rail: flag("showOnRail", d.show_on_rail),
            sound: json.get("sound").as_str().map_or(d.sound, str::to_owned),
            wait_alert: flag("waitAlert", d.wait_alert),
            wait_minutes: json
                .get("waitMinutes")
                .as_f64()
                .filter(|n| n.fract() == 0.0)
                .map_or(d.wait_minutes, |n| n.clamp(1.0, 24.0 * 60.0) as u32),
            hold_during_calls: flag("holdDuringCalls", d.hold_during_calls),
            hold_while_locked: flag("holdWhileLocked", d.hold_while_locked),
        }
    }

    pub fn to_json(&self) -> Json {
        obj([
            ("showOnRail", self.show_on_rail.into()),
            ("sound", self.sound.as_str().into()),
            ("waitAlert", self.wait_alert.into()),
            ("waitMinutes", f64::from(self.wait_minutes).into()),
            ("holdDuringCalls", self.hold_during_calls.into()),
            ("holdWhileLocked", self.hold_while_locked.into()),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> AgentSettings {
        AgentSettings::from_json(&Json::parse(text).unwrap())
    }

    #[test]
    fn off_by_default_with_every_quiet_rule_on() {
        let d = AgentSettings::default();
        assert!(!d.show_on_rail && d.sound.is_empty() && d.wait_alert && d.hold_during_calls && d.hold_while_locked);
        assert_eq!(d.wait_minutes, 5);
        assert!(AgentSettings::WAIT_CHOICES.contains(&d.wait_minutes));
        assert_eq!(read("{}"), d);
    }

    #[test]
    fn settings_round_trip_and_a_bad_value_costs_only_itself() {
        let changed = AgentSettings {
            show_on_rail: true,
            sound: "Chimes".into(),
            wait_minutes: 10,
            hold_during_calls: false,
            ..AgentSettings::default()
        };
        assert_eq!(read(&changed.to_json().to_pretty()), changed);
        let partial = read(r#"{"showOnRail":true,"sound":7,"waitMinutes":0,"holdWhileLocked":"no","later":1}"#);
        assert!(partial.show_on_rail && partial.sound.is_empty() && partial.hold_while_locked);
        assert_eq!(partial.wait_minutes, 1);
    }

    #[test]
    fn the_retired_pause_key_is_dropped() {
        let legacy = read(
            r#"{"showOnRail":true,"sound":"Submarine","waitAlert":false,"waitMinutes":15,"holdWhilePaused":true,"holdDuringCalls":false,"holdWhileLocked":false}"#,
        );
        let expected = AgentSettings {
            show_on_rail: true,
            sound: "Submarine".into(),
            wait_alert: false,
            wait_minutes: 15,
            hold_during_calls: false,
            hold_while_locked: false,
        };
        assert_eq!(legacy, expected);
        assert!(legacy.to_json().get("holdWhilePaused").is_null());
    }

    #[test]
    fn no_ring_without_rex() {
        let on = AgentSettings { show_on_rail: true, ..AgentSettings::default() };
        assert!(!on.on_rail(false) && on.on_rail(true) && !AgentSettings::default().on_rail(true));
    }
}
