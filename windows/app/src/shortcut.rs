//! System-wide shortcuts: what each one is set to, registering it, and the control that records a new one.

use crate::prefs::Prefs;
use eframe::egui::{self, Event, Key, Modifiers, Ui};
use std::collections::BTreeMap;

const SECTION: &str = "shortcuts";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Combo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: Key,
}

impl Combo {
    pub const fn ctrl_alt(key: Key) -> Self {
        Self { ctrl: true, alt: true, shift: false, key }
    }

    /// Needs Ctrl or Alt, and a key every keyboard layout has.
    /// shortcut: no punctuation keys, whose codes differ by layout; look them up with VkKeyScanW if anyone asks.
    fn new(modifiers: Modifiers, key: Key) -> Option<Self> {
        let combo = Self { ctrl: modifiers.ctrl, alt: modifiers.alt, shift: modifiers.shift, key };
        ((combo.ctrl || combo.alt) && combo.virtual_key().is_some()).then_some(combo)
    }

    pub fn label(self) -> String {
        let held = [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")];
        held.iter().filter(|(on, _)| *on).map(|(_, name)| *name).chain([self.key.name()]).collect()
    }

    fn parse(text: &str) -> Option<Self> {
        let (mut modifiers, mut key) = (Modifiers::NONE, None);
        for part in text.split('+') {
            match part {
                "Ctrl" => modifiers.ctrl = true,
                "Alt" => modifiers.alt = true,
                "Shift" => modifiers.shift = true,
                name => key = Some(Key::from_name(name)?),
            }
        }
        Self::new(modifiers, key?)
    }

    /// Windows' code for the key.
    pub fn virtual_key(self) -> Option<u32> {
        let name = self.key.name();
        if let [c @ (b'A'..=b'Z' | b'0'..=b'9')] = name.as_bytes() {
            return Some(u32::from(*c));
        }
        if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=24).contains(n)) {
            return Some(0x6f + n);
        }
        Some(match self.key {
            Key::Backspace => 0x08,
            Key::Tab => 0x09,
            Key::Enter => 0x0d,
            Key::Space => 0x20,
            Key::PageUp => 0x21,
            Key::PageDown => 0x22,
            Key::End => 0x23,
            Key::Home => 0x24,
            Key::ArrowLeft => 0x25,
            Key::ArrowUp => 0x26,
            Key::ArrowRight => 0x27,
            Key::ArrowDown => 0x28,
            Key::Insert => 0x2d,
            Key::Delete => 0x2e,
            _ => return None,
        })
    }
}

/// A shortcut a feature declares in `Feature::shortcuts`, for as long as it wants it registered:
///
/// ```ignore
/// Shortcut { id: "agents", name: "agents card shortcut", default: Combo::ctrl_alt(Key::K), clearable: true }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    /// Its key in the settings file, and what `Feature::shortcut` is called with.
    pub id: &'static str,
    /// What the recorder's buttons are called: "Record agents card shortcut".
    pub name: &'static str,
    pub default: Combo,
    pub clearable: bool,
}

impl Shortcut {
    /// What it's set to now; `None` once cleared, which is saved as itself and isn't the default.
    pub fn combo(&self, prefs: &Prefs) -> Option<Combo> {
        match prefs.get(SECTION, self.id).as_str() {
            Some("") => None,
            Some(text) => Combo::parse(text).or(Some(self.default)),
            None => Some(self.default),
        }
    }

    pub fn set(&self, prefs: &mut Prefs, combo: Option<Combo>) {
        prefs.set(SECTION, self.id, combo.map_or_else(String::new, Combo::label));
    }
}

#[derive(Default)]
pub struct Shortcuts {
    recording: Option<&'static str>,
    /// A shortcut's place here is its number with Windows.
    live: Vec<(&'static str, Option<Combo>)>,
    notes: BTreeMap<&'static str, String>,
}

impl Shortcuts {
    /// Why a shortcut isn't working, for the pane it's set in.
    pub fn note(&self, id: &str) -> Option<&str> {
        self.notes.get(id).map(String::as_str)
    }

    pub fn id(&self, number: usize) -> Option<&'static str> {
        self.live.get(number).map(|(id, _)| *id)
    }

    /// Registers what changed. `register` gets a shortcut's number and its keys, or `None` to give them up.
    pub fn sync(&mut self, wanted: &[Shortcut], prefs: &Prefs, mut register: impl FnMut(usize, Option<Combo>) -> bool) {
        // A registered combination never reaches the recorder, so all are given up while one is being recorded.
        let combo = |id| {
            let shortcut = wanted.iter().find(|s| s.id == id && self.recording.is_none())?;
            shortcut.combo(prefs)
        };
        let next: Vec<_> = self.live.iter().map(|(id, _)| combo(*id)).collect();
        // Free the old keys first, so two shortcuts can trade places.
        for (number, (live, next)) in self.live.iter_mut().zip(&next).enumerate() {
            if live.1 != *next && live.1.take().is_some() {
                register(number, None);
            }
        }
        self.notes.retain(|id, _| wanted.iter().any(|s| s.id == *id));
        for shortcut in wanted {
            let number = self.live.iter().position(|(id, _)| *id == shortcut.id).unwrap_or_else(|| {
                self.live.push((shortcut.id, None));
                self.live.len() - 1
            });
            if self.recording.is_some() || self.live[number].1.is_some() {
                continue;
            }
            let Some(combo) = shortcut.combo(prefs) else {
                self.notes.remove(shortcut.id);
                continue;
            };
            let label = combo.label();
            let taken = self.live.iter().any(|(_, other)| *other == Some(combo));
            let failed = if taken {
                Some(format!("Pulse already uses {label}. Choose another one here."))
            } else if self.notes.get(shortcut.id).is_some_and(|n| n.contains(&format!("register {label}."))) {
                continue; // it failed before; asked again only once the keys change
            } else if register(number, Some(combo)) {
                self.live[number].1 = Some(combo);
                None
            } else {
                Some(format!("Pulse couldn’t register {label}. Another app may be using it. Choose another one here."))
            };
            match failed {
                Some(note) => self.notes.insert(shortcut.id, note),
                None => self.notes.remove(shortcut.id),
            };
        }
    }

    /// Settings closed while a shortcut was being recorded.
    pub fn stop_recording(&mut self) {
        self.recording = None;
    }

    /// The recorder: click, press a combination, done. Escape cancels.
    pub fn recorder(&mut self, ui: &mut Ui, shortcut: &Shortcut, prefs: &mut Prefs) {
        let named = |ui: &Ui, response: egui::Response, verb: &str| {
            ui.ctx().accesskit_node_builder(response.id, |n| n.set_label(format!("{verb} {}", shortcut.name)));
            response.clicked()
        };
        let mut recording = self.recording == Some(shortcut.id);
        if recording && !ui.is_enabled() {
            self.recording = None;
            recording = false;
        }
        if recording {
            // Swallowed here, before the button below can take Space or Enter as a click.
            let pressed = ui.input_mut(|i| {
                let modifiers = i.modifiers;
                let mut pressed = None;
                i.events.retain(|event| {
                    let combo = match event {
                        Event::Key { key: Key::Escape, pressed: true, .. } => None,
                        Event::Key { key, pressed: true, modifiers, .. } => match Combo::new(*modifiers, *key) {
                            Some(combo) => Some(combo),
                            None => return false,
                        },
                        // egui turns the clipboard keys into these.
                        Event::Copy => Combo::new(modifiers, Key::C),
                        Event::Cut => Combo::new(modifiers, Key::X),
                        Event::Paste(_) => Combo::new(modifiers, Key::V),
                        Event::Text(_) => return false,
                        _ => return true,
                    };
                    pressed = Some(combo);
                    false
                });
                pressed
            });
            if let Some(combo) = pressed {
                if combo.is_some() {
                    shortcut.set(prefs, combo);
                }
                self.recording = None;
                recording = false;
                crate::wake_root(ui.ctx());
            }
        }
        let combo = shortcut.combo(prefs);
        let text = if recording { "Press keys…".into() } else { combo.map_or_else(|| "None".into(), Combo::label) };
        let button = ui.add(egui::Button::new(&text).min_size(egui::vec2(110.0, 26.0)));
        ui.ctx().accesskit_node_builder(button.id, |n| n.set_value(text.clone()));
        if named(ui, button, "Record") {
            self.recording = (!recording).then_some(shortcut.id);
            crate::wake_root(ui.ctx());
        }
        let small = |text: &str| egui::Button::new(egui::RichText::new(text).size(12.0)).frame_when_inactive(false);
        if !recording && combo != Some(shortcut.default) {
            let reset = ui.add(small("Reset"));
            if named(ui, reset, "Reset") {
                shortcut.set(prefs, Some(shortcut.default));
                crate::wake_root(ui.ctx());
            }
        }
        if !recording && shortcut.clearable && combo.is_some() {
            let clear = ui.add(small("Clear"));
            if named(ui, clear, "Clear") {
                shortcut.set(prefs, None);
                crate::wake_root(ui.ctx());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{click, key};

    const AGENTS: Shortcut =
        Shortcut { id: "agents", name: "agents card shortcut", default: Combo::ctrl_alt(Key::K), clearable: true };
    const VOICE: Shortcut =
        Shortcut { id: "voice", name: "voice shortcut", default: Combo::ctrl_alt(Key::Space), clearable: false };

    #[test]
    fn shortcuts_register_once_say_what_clashed_and_stay_cleared() {
        let mut prefs = Prefs::in_memory();
        let mut shortcuts = Shortcuts::default();
        let mut calls = Vec::new();
        let mut sync = |shortcuts: &mut Shortcuts, prefs: &Prefs, wanted: &[Shortcut], free: bool| {
            calls.clear();
            shortcuts.sync(wanted, prefs, |number, combo| {
                calls.push((number, combo.map(Combo::label)));
                free
            });
            calls.clone()
        };
        let both = [AGENTS, VOICE];
        let label = |s: &str| Some(s.to_owned());
        assert_eq!(sync(&mut shortcuts, &prefs, &both, true), [(0, label("Ctrl+Alt+K")), (1, label("Ctrl+Alt+Space"))]);
        assert_eq!(sync(&mut shortcuts, &prefs, &both, true), []);
        assert_eq!(shortcuts.id(1), Some("voice"));

        // The same keys as Pulse's other shortcut.
        VOICE.set(&mut prefs, Some(AGENTS.default));
        assert_eq!(sync(&mut shortcuts, &prefs, &both, true), [(1, None)]);
        assert_eq!(shortcuts.note("voice"), Some("Pulse already uses Ctrl+Alt+K. Choose another one here."));

        // Keys another app holds: asked for once.
        VOICE.set(&mut prefs, Combo::parse("Ctrl+Shift+F9"));
        assert_eq!(sync(&mut shortcuts, &prefs, &both, false), [(1, label("Ctrl+Shift+F9"))]);
        assert!(shortcuts.note("voice").unwrap().starts_with("Pulse couldn’t register Ctrl+Shift+F9."));
        assert_eq!(sync(&mut shortcuts, &prefs, &both, false), []);

        AGENTS.set(&mut prefs, None);
        assert_eq!(AGENTS.combo(&prefs), None);
        assert_eq!(sync(&mut shortcuts, &prefs, &[AGENTS], true), [(0, None)]);
    }

    #[test]
    fn recorder_takes_the_pressed_keys_and_escape_keeps_the_old_ones() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut prefs = Prefs::in_memory();
        let mut shortcuts = Shortcuts::default();
        let mut render = |input: egui::RawInput| {
            let mut out = ctx.run_ui(input, |ui| shortcuts.recorder(ui, &AGENTS, &mut prefs));
            out.textures_delta.clear();
            let combo = AGENTS.combo(&prefs).map(Combo::label);
            (out.platform_output.accesskit_update.unwrap(), combo)
        };
        let find = |tree: &egui::accesskit::TreeUpdate, name: &str| {
            tree.nodes.iter().find(|(_, n)| n.label() == Some(name)).map(|(id, n)| (*id, n.value().map(str::to_owned)))
        };
        let (tree, _) = render(Default::default());
        let (record, value) = find(&tree, "Record agents card shortcut").unwrap();
        assert_eq!(value.as_deref(), Some("Ctrl+Alt+K"));
        assert!(find(&tree, "Reset agents card shortcut").is_none());
        for (pressed, modifiers, expected) in
            [(Key::Escape, Modifiers::NONE, "Ctrl+Alt+K"), (Key::J, Modifiers::CTRL | Modifiers::SHIFT, "Ctrl+Shift+J")]
        {
            render(egui::RawInput { events: vec![click(record)], ..Default::default() });
            let (tree, _) = render(Default::default());
            assert_eq!(find(&tree, "Record agents card shortcut").unwrap().1.as_deref(), Some("Press keys…"));
            let (tree, _) = render(key(Key::J, Modifiers::NONE)); // no Ctrl or Alt: still waiting
            assert_eq!(find(&tree, "Record agents card shortcut").unwrap().1.as_deref(), Some("Press keys…"));
            assert_eq!(render(key(pressed, modifiers)).1.as_deref(), Some(expected));
        }
        let (tree, _) = render(Default::default());
        let (clear, _) = find(&tree, "Clear agents card shortcut").unwrap();
        assert!(find(&tree, "Reset agents card shortcut").is_some());
        assert_eq!(render(egui::RawInput { events: vec![click(clear)], ..Default::default() }).1, None);
    }
}
