//! Settings › Agents.

use super::{Agents, SHORTCUT, draw, icons, show};
use crate::dock::Dock;
use crate::plug::Host;
use crate::settings::{caption, divider, row, section, toggle_row, usage_command};
use eframe::egui::{self, Align, Color32, Layout, RichText, Ui, Vec2};
use pulse_core::agents::AgentSettings;
use std::time::Duration;

const WHAT_PULSE_READS: [&str; 4] = [
    "While the ring is on, Pulse reads pane labels and status lines through Rex. It never starts a Rex server. Orange means an agent is waiting, red means it failed, and a tick marks a recent finish.",
    "While the card is open, Pulse also checks context usage for idle local agents. It uses the process start time and open files to find the agent’s session, then reads its token counts. This needs no extra permission.",
    "When an agent needs you, a pop-up beside the ring lists it with what it waits on. Codex doesn’t tell Rex, so for a Codex agent on this PC waiting on a question, Pulse reads the question from the agent’s session file the same way, when it can tell which one. It never reads a Codex approval’s reason or command.",
    "Use ↑ and ↓ to choose an agent, Enter to show its pane in Rex, or Esc to close the card. Replies happen in Rex. Pulse sends no notifications.",
];

/// A title with a line under it, and a control at the end.
fn setting(ui: &mut Ui, title: &str, note: &str, color: Option<Color32>, control: f32, add: impl FnOnce(&mut Ui)) {
    let mut text = egui::text::LayoutJob::default();
    let break_line = if note.is_empty() { "" } else { "\n" };
    let note = caption(ui, note);
    let note = color.map_or(note.clone(), |color| note.color(color));
    for part in [RichText::new(format!("{title}{break_line}")), note] {
        part.append_to(&mut text, ui.style(), egui::FontSelection::Default, Align::Center);
    }
    let width = (ui.available_width() - control - ui.spacing().item_spacing.x).max(1.0);
    let wrap = Some(egui::TextWrapMode::Wrap);
    let text = egui::WidgetText::from(text).into_galley(ui, wrap, width, egui::TextStyle::Body);
    let height = (text.size().y + 8.0).max(44.0);
    row(ui, height, |ui| {
        ui.label(text);
        ui.with_layout(Layout::right_to_left(Align::Center), add);
    });
}

impl Agents {
    pub(super) fn draw_pane(&mut self, ui: &mut Ui, dock: &mut Dock, host: &mut Host) {
        // Rex or the Inbox may have come since Pulse started
        if self.looked.is_some_and(|at| at.elapsed() > Duration::from_secs(5)) {
            self.looked = None;
            self.wake.now();
        }
        let look = dock.look;
        let palette = host.palette;
        let rex_found = self.view.rex_found;
        let before = self.view.settings.clone();
        let mut s = before.clone();
        section(ui, "On the rail", |ui| {
            let mut on = s.on_rail(rex_found);
            let note = match (self.preview, rex_found) {
                (true, _) => {
                    "Preview uses stand-in agents (not Rex). Shortcuts, sounds and alerts are off in a preview."
                }
                (_, true) => "Shows agents from Rex on this PC and its connected PCs.",
                _ => "Needs Rex, which Pulse didn’t find on this PC.",
            };
            ui.add_enabled_ui(rex_found, |ui| {
                if toggle_row(ui, look, "Show agents on the rail", note, &mut on) {
                    s.show_on_rail = on;
                }
            });
            // outside the switch, which is off without Rex: a link in a disabled control couldn't be clicked
            if !rex_found && ui.link(RichText::new("Get Rex…").size(12.0)).clicked() {
                show::open_page("https://www.superlogical.com/rex");
            }
            divider(ui);
            ui.add_enabled_ui(!self.preview && on, |ui| {
                let clash = host.shortcuts.note(SHORTCUT.id).map(str::to_owned);
                let note = clash.as_deref().unwrap_or("Opens or closes the card from any app.");
                let color = clash.is_some().then_some(palette.waiting);
                setting(ui, "Shortcut for the agents card", note, color, 220.0, |ui| {
                    host.shortcuts.recorder(ui, &SHORTCUT, &mut host.prefs);
                });
            });
            divider(ui);
            ui.add_space(6.0);
            let status = "Pulse reads agent status. Messages stay private and status is kept in memory.";
            ui.add(egui::Label::new(caption(ui, status)).wrap());
            ui.collapsing("What Pulse reads", |ui| {
                for paragraph in WHAT_PULSE_READS {
                    ui.add(egui::Label::new(caption(ui, paragraph)).wrap());
                    ui.add_space(8.0);
                }
            });
            ui.add_space(6.0);
        });
        ui.add_enabled_ui(!self.preview && rex_found, |ui| {
            section(ui, "Sounds and alerts", |ui| {
                const SOUND: &str = "Sound when an agent needs you";
                setting(ui, SOUND, "None by default: Rex can play its own", None, 160.0, |ui| {
                    let button = egui::Button::new("").min_size(Vec2::splat(26.0)).frame_when_inactive(false);
                    let play = ui.add_enabled(!s.sound.is_empty(), button);
                    let ink = if s.sound.is_empty() { palette.track } else { palette.primary };
                    icons::play(ui.painter(), play.rect.center(), 9.0, ink);
                    ui.ctx().accesskit_node_builder(play.id, |n| n.set_label("Play sound when an agent needs you"));
                    if play.on_hover_text("Play this sound once; click again to stop").clicked() {
                        if host.sounds.is_playing("agents") {
                            host.sounds.stop("agents");
                        } else {
                            host.sounds.play("agents", &s.sound);
                        }
                    }
                    let sounds = self.sounds.get_or_insert_with(|| {
                        std::iter::once("None".to_owned()).chain(crate::sound::windows_sounds()).collect()
                    });
                    let chosen = if s.sound.is_empty() { "None" } else { &s.sound };
                    if let Some(i) = draw::pick(ui, SOUND, chosen, sounds) {
                        s.sound = if i == 0 { String::new() } else { sounds[i].clone() };
                    }
                });
                divider(ui);
                toggle_row(
                    ui,
                    look,
                    "Alert after an agent has waited",
                    "Pulse’s own alert in the middle of the screen, once for each wait. It stays until you click Dismiss, or until nobody needs you any more",
                    &mut s.wait_alert,
                );
                ui.add_enabled_ui(s.wait_alert, |ui| {
                    setting(ui, "Minutes an agent waits before the alert", "", None, 120.0, |ui| {
                        let mut minutes = AgentSettings::WAIT_CHOICES.to_vec();
                        if !minutes.contains(&s.wait_minutes) {
                            minutes.push(s.wait_minutes); // written into the settings file by hand
                        }
                        let names: Vec<_> = minutes.iter().map(|n| format!("{n} min")).collect();
                        let chosen = format!("{} min", s.wait_minutes);
                        if let Some(i) = draw::pick(ui, "Minutes an agent waits before the alert", &chosen, &names) {
                            s.wait_minutes = minutes[i];
                        }
                    });
                });
            });
            section(ui, "Hold the pop-up, sounds and alerts", |ui| {
                toggle_row(
                    ui,
                    look,
                    "Delay sounds during calls",
                    "Stays silent once an app has used the microphone for 10 seconds straight, or as soon as a Pulse voice call starts. The pop-up and the alert still show. The sound plays when the call ends.",
                    &mut s.hold_during_calls,
                );
                divider(ui);
                toggle_row(ui, look, "While the screen is locked", "", &mut s.hold_while_locked);
                divider(ui);
                ui.add_space(6.0);
                let always = "The pop-up, sounds and alerts always wait during a break on screen, too. The rail keeps counting. When a lock or break ends, the pop-up lists the agents still waiting. If the alert is on and a wait has passed its minutes, one alert covers them all; otherwise the sound you chose plays once.";
                ui.add(egui::Label::new(caption(ui, always)).wrap());
                ui.add_space(6.0);
            });
        });
        let mut changed = s != before;
        if changed {
            for (key, value) in s.to_json().members().unwrap_or_default() {
                host.prefs.set("agents", key, value.clone());
            }
        }
        if self.view.inbox_found {
            section(ui, "Plannotator Inbox", |ui| {
                let note = if self.preview {
                    "Preview shows sample threads, not your Inbox."
                } else {
                    "Counts the threads waiting on you, on this PC and the PCs its Inbox links to: red when one is stopped on you, teal when one holds up work, orange for the rest. Click the ring to see them, and a thread on this PC to open it in the Inbox. Pulse follows the Inbox’s changes as they happen and keeps only what the card shows of the waiting threads, and the ids that open them, in memory."
                };
                let mut on = self.view.inbox_on;
                if toggle_row(ui, look, "Show the Plannotator Inbox on the rail", note, &mut on) {
                    host.prefs.set("inbox", "showOnRail", on);
                    changed = true;
                }
            });
        }
        if rex_found || self.view.inbox_found {
            section(ui, "When something new needs you", |ui| {
                let mut on = self.view.pulses;
                let note = "The agents ring when an agent starts waiting or fails, and the Inbox ring when a thread starts waiting on you: it pulses for 15 seconds, then stays solid. Opening its card stops it. Never with Windows’ animation effects off.";
                if toggle_row(ui, look, "Pulse the ring", note, &mut on) {
                    host.prefs.set("agents", "pulseRings", on);
                    changed = true;
                }
            });
        }
        if changed {
            self.settle(&host.prefs); // the switches show it at once
            self.wake.now();
            crate::wake_root(ui.ctx());
        }
        usage_command(ui, &mut self.copied_until, &mut self.message);
        if !self.message.is_empty() {
            ui.add_space(8.0);
            ui.label(&self.message);
        }
    }
}
