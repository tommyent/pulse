//! The Codex pet on screen: its ring, its card, the windows where Codex asks, its Settings pane and its shortcut. What
//! it does is in `pulse_core::pet`.

mod card;
mod dialog;
mod icons;
mod system;

use crate::agents::Shared;
use crate::dock::Dock;
use crate::palette::Palette;
use crate::plug::{Caption, Click, Feature, Host, Ink, Pane, Slot, SlotId, Wake};
use crate::settings::{caption, divider, row, section, toggle_row};
use crate::shortcut::{Combo, Shortcut};
use dialog::{Ask, Said};
use eframe::egui::{self, Align, Key, Layout, Rect, RichText, Ui, ViewportId};
use pulse_core::pet::gesture::{Action, Gesture};
use pulse_core::pet::host::{Pet, Places};
use pulse_core::pet::install::{Codex, voice_lock};
use pulse_core::pet::session::Cue;
use pulse_core::providers::ProviderEnv;
use pulse_core::signals::Signals;
use std::sync::{Arc, Mutex, atomic::Ordering};
use std::time::{Duration, Instant};

const SHORTCUT: Shortcut =
    Shortcut { id: "pet", name: "voice shortcut", default: Combo::ctrl_alt(Key::Space), clearable: false };

pub struct CodexPet {
    pet: Pet,
    wake: Wake,
    /// Breaks wait for a call.
    signals: Signals,
    /// A call was on at the last tick.
    on_call: bool,
    home: String,
    card: card::Card,
    gesture: Gesture,
    /// The keys the gesture is about: other ones start a new one.
    keys: Option<Combo>,
    /// It is on the rail: "Show the Codex pet" and the rings are on.
    shown: bool,
    /// The user did something the rings don't show yet.
    acted: bool,
    ask: Arc<Mutex<Option<Ask>>>,
    reset: Reset,
    /// Why there is no voice, and when that was looked up.
    voice: Option<(Instant, Option<String>)>,
    /// Told how many helpers work, for the break screen.
    agents: Shared,
}

/// The remembered approvals' row in Settings.
#[derive(Default)]
struct Reset {
    confirming: bool,
    done: Option<String>,
}

impl CodexPet {
    pub fn new(signals: Signals, wake: &Wake) -> Self {
        // Previews and the made-up readings never start a real Codex or write a real file.
        let sample = std::env::var_os("PULSE_STUB").is_some() || cfg!(not(windows));
        let home = std::env::home_dir().unwrap_or_default();
        let folder = if sample { std::env::temp_dir().join("pulse-sample") } else { system::documents(&home) };
        let local = std::env::var_os("LOCALAPPDATA").map_or_else(|| home.join("AppData").join("Local"), Into::into);
        let places = Places {
            folder: folder.join("codex-pet"),
            home: home.clone(),
            saved: pulse_core::storage::data_dir().filter(|_| !sample).map(|dir| dir.join("pet.json")),
            voice_lock: voice_lock(&local),
        };
        let find = move || {
            let http = Arc::new(pulse_core::UreqClient::new());
            Codex::find(&ProviderEnv::from_system(http)?).filter(|_| !sample)
        };
        Self::with(places, find, signals, wake)
    }

    pub fn with_agents(self, agents: Shared) -> Self {
        Self { agents, ..self }
    }

    fn with(places: Places, find: impl Fn() -> Option<Codex> + Send + 'static, signals: Signals, wake: &Wake) -> Self {
        let home = places.home.to_string_lossy().into_owned();
        let woken = wake.clone();
        let version = env!("CARGO_PKG_VERSION");
        Self {
            pet: Pet::new(places, version, find, system::microphone_allowed, move || woken.now()),
            wake: wake.clone(),
            signals,
            on_call: false,
            home,
            card: card::Card::default(),
            gesture: Gesture::default(),
            keys: None,
            shown: false,
            acted: false,
            ask: Arc::default(),
            reset: Reset::default(),
            voice: None,
            agents: Shared::default(),
        }
    }

    /// The session has something to do now.
    fn act(&mut self) {
        self.acted = true;
        self.wake.now();
    }

    fn apply(&mut self, action: Action, host: &mut Host) {
        let session = &mut self.pet.session;
        match action {
            Action::Start => {
                session.set_muted(false);
                session.start_voice();
                host.open_card(SlotId::Pet);
            }
            Action::Unmute => session.set_muted(false),
            Action::Mute => session.set_muted(true),
            Action::End => session.stop_voice(),
        }
        self.act();
    }

    /// A release may no longer count for the press before it. A call that starts itself again stays muted until the
    /// next press.
    fn let_go(&mut self) {
        if self.gesture.cancel() {
            self.pet.session.set_muted(true);
        }
    }

    /// Hands the session the answer given in a window, and shows the request it wants answered now.
    fn ask(&mut self) -> bool {
        let mut open = self.ask.lock().unwrap();
        let session = &mut self.pet.session;
        let answered = open.take_if(|ask| ask.said.is_some());
        let changed = answered.is_some();
        if let Some(Ask { serial, said: Some(said), .. }) = answered {
            match said {
                Said::Decide(decision) => session.decide(serial, decision),
                Said::Answer(picks) => session.answer(serial, &picks),
            }
        }
        let wanted = session.prompt();
        if open.as_ref().map(|ask| ask.serial) == wanted.map(|request| request.serial) {
            return changed;
        }
        *open = wanted.map(Ask::new);
        true
    }

    fn voice_note(&mut self) -> Option<String> {
        let fresh = self.voice.as_ref().is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(10));
        if !fresh {
            self.voice = Some((Instant::now(), self.pet.voice_ships().err()));
        }
        self.voice.as_ref()?.1.clone()
    }

    fn approvals_row(&mut self, ui: &mut Ui) {
        let count = self.pet.session.saved().remembered.len();
        let state = match (&self.reset.done, count) {
            (Some(done), 0) => done.clone(),
            (None, 0) => "None saved.".into(),
            (_, n) => format!("{n} saved for future command and folder requests."),
        };
        row(ui, 44.0, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let reset = ui.add_enabled(count > 0, egui::Button::new("Reset remembered approvals…"));
                ui.ctx().accesskit_node_builder(reset.id, |n| n.set_label("Reset remembered approvals"));
                let reset = reset.on_hover_text(
                    "Ask again for future command and folder-access requests. Current task grants expire when that \
                     task ends.",
                );
                if reset.clicked() {
                    self.reset = Reset { confirming: true, done: None };
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add_space(6.0);
                    ui.label("Remembered approvals");
                    ui.add(egui::Label::new(caption(ui, &state)).wrap());
                });
            });
        });
        if !self.reset.confirming {
            return;
        }
        let modal = egui::Modal::new(egui::Id::unique("reset approvals")).show(ui.ctx(), |ui| {
            ui.set_width(340.0);
            crate::semibold(ui, RichText::new("Reset remembered approvals?").size(14.0), egui::Sense::hover());
            ui.add_space(6.0);
            ui.label(caption(ui, &confirmation(count)));
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let reset = ui.button("Reset Approvals");
                ui.ctx().accesskit_node_builder(reset.id, |n| n.set_label("Confirm reset remembered approvals"));
                let cancel = ui.button("Cancel").clicked();
                let enter = ui.input(|i| i.key_pressed(Key::Enter)) && ui.memory(|m| m.focused().is_none());
                (reset.clicked() || enter, cancel)
            })
            .inner
        });
        let (confirmed, cancelled) = modal.inner;
        if confirmed {
            self.pet.session.reset_remembered();
            self.reset.done = Some(cleared(count));
            self.act();
        }
        self.reset.confirming = !(confirmed || cancelled || modal.should_close());
    }
}

fn confirmation(count: usize) -> String {
    let what = match count {
        1 => "1 remembered command or folder approval".into(),
        n => format!("{n} remembered command and folder approvals"),
    };
    format!("This clears {what}. Pulse will ask again next time. Current task grants expire when that task ends.")
}

fn cleared(count: usize) -> String {
    let what = if count == 1 { "approval" } else { "approvals" };
    format!("Cleared {count} remembered {what}. Pulse will ask again next time.")
}

/// "Show the Codex pet".
fn wanted(host: &Host) -> bool {
    host.prefs.get("pet", "show").as_bool().unwrap_or(true)
}

/// Windows' own sounds, from its Media folder.
fn sound(cue: Cue) -> &'static str {
    match cue {
        Cue::Start => "Speech On",
        Cue::End => "Speech Off",
        Cue::Attention => "Windows Notify System Generic",
    }
}

impl Feature for CodexPet {
    fn slots(&self, _: &Ink) -> Vec<Slot<'_>> {
        if !self.shown {
            return Vec::new();
        }
        let session = &self.pet.session;
        let on_call = self.pet.on_call();
        let value = match () {
            () if !on_call => "Voice off",
            () if session.is_recording() => "Recording",
            () if session.microphone_paused() => "Voice on, microphone paused",
            () => "Connecting",
        };
        let voice = if on_call { "End live voice" } else { "Start live voice" };
        vec![Slot {
            value: value.into(),
            action: "Open chat",
            needs_you: Some(on_call), // an open microphone is never hidden
            caption: Caption::Button(
                voice,
                Box::new(move |painter, center, size, ink| {
                    let tint = icons::voice_tint(session, ink.palette).unwrap_or(ink.palette.primary);
                    icons::waveform(painter, center, size, tint);
                }),
            ),
            ..Slot::new(SlotId::Pet, "Codex pet — chat and voice", move |painter, center, size, ink| {
                icons::ring(session, painter, center, size, ink);
            })
        }]
    }

    fn click(&mut self, slot: &SlotId, click: Click, host: &mut Host) {
        match click {
            Click::Primary => host.toggle_card(slot.clone()),
            Click::Ctrl | Click::Caption => {
                self.pet.session.toggle_voice();
                self.act();
            }
            Click::Right => {}
        }
    }

    fn card(&mut self, _: &SlotId, ui: &mut Ui, host: &mut Host) -> f32 {
        let (bottom, acted) = self.card.draw(ui, &mut self.pet.session, host, &self.home);
        if acted {
            self.act();
        }
        bottom
    }

    fn card_width(&self, _: &SlotId) -> f32 {
        340.0
    }

    fn card_types(&self, _: &SlotId) -> bool {
        true
    }

    fn card_moved(&mut self, _: &SlotId, open: bool, _: &mut Host) {
        self.pet.session.set_card_open(open);
        if open {
            self.card.opened();
            self.pet.session.reopen();
            self.pet.session.load_work_models();
        }
        self.act();
    }

    fn panes(&self) -> &'static [Pane] {
        &[Pane::CodexPet]
    }

    fn pane(&mut self, _: Pane, ui: &mut Ui, dock: &mut Dock, host: &mut Host) {
        section(ui, "", |ui| {
            let mut shown = wanted(host);
            let help = "Turning this off hides the rail pet, ends a call and frees the shortcut. No new work starts. \
                        Codex stops when current work finishes. The usage ring stays independent. Show agents in \
                        Breaks controls the break-screen pet.";
            if toggle_row(ui, dock.look, "Show the Codex pet", help, &mut shown) {
                host.prefs.set("pet", "show", shown);
                self.act();
            }
            divider(ui);
            ui.add_enabled_ui(shown, |ui| {
                row(ui, 36.0, |ui| {
                    ui.label("Shortcut");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        host.shortcuts.recorder(ui, &SHORTCUT, &mut host.prefs);
                    });
                });
            });
            if let Some(note) = host.shortcuts.note(SHORTCUT.id) {
                ui.add(egui::Label::new(caption(ui, note).color(host.palette.alert)).wrap());
            }
            let how = "Tap to start hands-free voice; tap again to pause or resume the microphone. Hold to talk; \
                       letting go pauses the microphone while replies keep playing. Double-tap to end the call; \
                       Escape also ends it and closes the card.";
            ui.add(egui::Label::new(caption(ui, how)).wrap());
            if let Some(why) = self.voice_note() {
                ui.add(egui::Label::new(caption(ui, &format!("No live voice: {why}"))).wrap());
            }
            ui.add_space(4.0);
            divider(ui);
            self.approvals_row(ui);
        });
    }

    fn windows(&mut self, ctx: &egui::Context, displays: &[Rect], host: &mut Host) {
        let Some((serial, size)) = self.ask.lock().unwrap().as_ref().map(|ask| (ask.serial, ask.size())) else {
            return;
        };
        let mut builder = egui::ViewportBuilder::default()
            .with_title("Codex in Pulse")
            .with_inner_size(size)
            .with_resizable(false)
            .with_minimize_button(false)
            .with_maximize_button(false)
            .with_always_on_top();
        if let Some(main) = displays.first() {
            builder = builder.with_position(main.center() / ctx.pixels_per_point() - size / 2.0);
        }
        let (ask, wake, palette): (_, _, Palette) = (self.ask.clone(), self.wake.clone(), host.palette);
        ctx.show_viewport_deferred(ViewportId::from_hash_of(("codex asks", serial)), builder, move |ui, _| {
            if let Some(ask) = ask.lock().unwrap().as_mut().filter(|ask| ask.serial == serial) {
                ask.draw(ui, palette);
                if ask.said.is_some() {
                    wake.now();
                }
            }
        });
    }

    fn quit(&mut self) {
        self.pet.session.stop_voice();
        self.signals.set_voice_call(false);
        self.pet.pump(); // gives Codex the end of the call; dropping the pet ends both programs
    }

    fn shortcuts(&self) -> Vec<Shortcut> {
        if self.shown { vec![SHORTCUT] } else { Vec::new() }
    }

    fn shortcut(&mut self, _: &str, down: bool, host: &mut Host) {
        let at = self.pet.now();
        let (on_call, muted) = (self.pet.on_call(), self.pet.session.muted());
        let action = if down { self.gesture.down(at, on_call, muted) } else { self.gesture.up(at) };
        if let Some(action) = action {
            self.apply(action, host);
        }
    }

    fn tick(&mut self, host: &mut Host) -> Option<Duration> {
        // The rings hide the pet with them.
        let shown = host.rings && wanted(host);
        let keys = SHORTCUT.combo(&host.prefs).filter(|_| shown);
        let mut changed = std::mem::take(&mut self.acted);
        if self.shown != shown {
            self.shown = shown;
            // The rail starts without a card and cannot send a close once the slot disappears.
            self.pet.session.set_card_open(false);
            changed = true;
        }
        self.pet.session.set_hidden(!shown);
        changed |= self.pet.pump();
        if self.ask() {
            changed = true;
            self.pet.pump();
        }
        if (std::mem::replace(&mut self.keys, keys) != keys) | (self.on_call && !self.pet.on_call()) {
            self.let_go();
            self.pet.pump();
        }
        if self.on_call != self.pet.on_call() {
            self.on_call = !self.on_call;
            self.signals.set_voice_call(self.on_call);
        }
        self.agents.helpers.store(self.pet.session.helpers_working(), Ordering::Relaxed);
        for cue in self.pet.cues() {
            host.sounds.play("pet", sound(cue));
        }
        if changed {
            host.changed();
        }
        self.pet.next()
    }
}

#[cfg(test)]
mod tests;
