//! Settings → Breaks.

use crate::{
    battery::all_sounds,
    dock::Look,
    palette::{self, Palette},
    settings::{caption, divider, row, section, toggle_row},
    sound::Sounds,
};
use eframe::egui::{self, Align, Layout, RichText, Role, Sense, Shape, Stroke, Ui, vec2};
use pulse_core::battery::sounds::{Sound, find};
use pulse_core::breaks::{AwayMode, BreakSettings, Breaks, scene};
use pulse_core::time::{SystemClock, unix_secs};
use std::time::{Duration, SystemTime};

const PREVIEW: &str = "break sound preview";
const REX: &str = "https://www.superlogical.com/rex";

#[derive(Default)]
pub struct State {
    /// Read each time the pane comes up: Settings → Battery imports more.
    sounds: Vec<Sound>,
    drawn: Option<f64>,
    explained: bool,
    /// The custom colour's hex code while it is typed.
    hex: Option<String>,
    pub rex_found: bool,
}

pub fn draw(ui: &mut Ui, look: Look, s: &mut BreakSettings, breaks: &Breaks, state: &mut State, sounds: &mut Sounds) {
    let (on, now) = (s.enabled, ui.input(|i| i.time));
    if state.drawn.replace(now).is_none_or(|last| now - last > 1.0) {
        state.sounds = all_sounds();
    }
    section(ui, "Schedule", |ui| {
        toggle_row(ui, look, "Remind me to take breaks", "", &mut s.enabled);
        divider(ui);
        ui.add_enabled_ui(on, |ui| {
            labeled(ui, "Micro break", |ui| {
                length(ui, "Micro break duration", &mut s.micro_length, &[10, 20, 30, 45, 60], SECONDS);
                ui.label(caption(ui, "for"));
                length(ui, "Micro break interval", &mut s.micro_every, &[10, 15, 20, 25, 30, 45, 60], MINUTES);
                ui.label(caption(ui, "every"));
            });
            divider(ui);
            labeled(ui, "Long break", |ui| {
                let toggle = ui.checkbox(&mut s.long_enabled, "");
                ui.ctx().accesskit_node_builder(toggle.id, |n| n.set_label("Enable long breaks"));
                ui.add_enabled_ui(s.long_enabled, |ui| {
                    length(ui, "Long break duration", &mut s.long_length, &[2, 3, 5, 10, 15], MINUTES);
                    ui.label(caption(ui, "for"));
                    length(ui, "Long break interval", &mut s.long_every, &[30, 45, 60, 90, 120], MINUTES);
                    ui.label(caption(ui, "every"));
                });
            });
        });
        if let Some(next) = breaks.next_text(unix_secs(SystemTime::now())) {
            divider(ui);
            row(ui, 32.0, |ui| ui.label(caption(ui, &next)));
            ui.ctx().request_repaint_after(Duration::from_secs(30));
        }
        divider(ui);
        ui.add_enabled_ui(on, |ui| {
            toggle_row(
                ui,
                look,
                "Wait during calls",
                "Hold a reminder once another app has used the microphone for 10 seconds straight. Call time still counts toward your next break.",
                &mut s.wait_for_calls,
            );
            divider(ui);
            ui.add_space(8.0);
            ui.label("Time away counts as a break");
            ui.add_space(4.0);
            for (mode, title) in [
                (AwayMode::Idle, "When locked, asleep or idle for 5 minutes"),
                (AwayMode::Fixed, "Only when locked or asleep (fixed schedule)"),
            ] {
                ui.radio_value(&mut s.away_mode, mode, title);
                ui.add_space(4.0);
            }
        });
        divider(ui);
        disclosure(ui, "How scheduling works", &mut state.explained);
        if state.explained {
            for text in [
                "Breaks are timed from one start to the next. A long break replaces a micro break due within two minutes of it.",
                "Breaks wait while the screen is locked or a Pulse voice call is active. To pause reminders through a meeting, right-click the rail and choose Pause breaks.",
                "Choose the fixed schedule if you often watch the screen without using the keyboard or mouse.",
            ] {
                ui.add(egui::Label::new(caption(ui, text)).wrap());
                ui.add_space(8.0);
            }
        }
    });

    section(ui, "Break screen", |ui| {
        ui.add_enabled_ui(on, |ui| {
            labeled(ui, "Colour", |ui| colour(ui, look, &mut s.color, &mut state.hex));
            divider(ui);
            sound_row(ui, "Sound at start", &mut s.start_sound, &state.sounds, sounds);
            divider(ui);
            sound_row(ui, "Sound at end", &mut s.end_sound, &state.sounds, sounds);
            divider(ui);
            let agents = if state.rex_found {
                "The Codex pet. With Rex, also the agents open in it on this PC and the computers it connects to: working, waiting for you, failed, just finished, or asleep"
            } else {
                "The Codex pet. Other agents need Rex, which Pulse didn’t find on this PC."
            };
            toggle_row(ui, look, "Show agents", agents, &mut s.show_agents);
        });
        if !state.rex_found {
            // Outside the switch, so it can be opened while breaks are off.
            ui.hyperlink_to(RichText::new("Get Rex…").size(12.0), REX);
            ui.add_space(8.0);
        }
        divider(ui);
        ui.add_enabled_ui(on && s.show_agents, |ui| {
            toggle_row(ui, look, "Party mode", "Hats, costumes and props on the agents", &mut s.party_mode);
        });
        divider(ui);
        ui.add_enabled_ui(on, |ui| toggle_row(ui, look, "Holiday surprises", "", &mut s.holidays));
    });

    section(ui, "Ideas", |ui| {
        ui.add_enabled_ui(on, |ui| {
            let about = "From Pulse’s list of quick ideas, or your own";
            toggle_row(ui, look, "Suggest something to do", about, &mut s.ideas);
        });
        divider(ui);
        ui.add_enabled_ui(on && s.ideas, |ui| {
            labeled(ui, "Level", |ui| {
                ui.label(caption(ui, "Wild"));
                let slider = ui.add(egui::Slider::new(&mut s.idea_level, 0..=2).show_value(false));
                let level = BreakSettings::LEVELS[usize::from(s.idea_level.min(2))];
                ui.ctx().accesskit_node_builder(slider.id, |n| {
                    n.set_label("Idea level");
                    n.set_value(level);
                });
                ui.label(caption(ui, "Easy"));
            });
            divider(ui);
            ui.add_space(6.0);
            ui.horizontal_top(|ui| {
                ui.label("Your own ideas");
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    let edit = egui::TextEdit::multiline(&mut s.own_ideas).desired_width(250.0).desired_rows(4);
                    let edit = egui::ScrollArea::vertical().max_height(72.0).show(ui, |ui| ui.add(edit)).inner;
                    ui.ctx().accesskit_node_builder(edit.id, |n| n.set_label("Your own ideas"));
                });
            });
            ui.add_space(6.0);
            let about = "One idea per line; yours come up about one break in three. Reroll picks another at your level, Surprise me one from any level.";
            ui.add(egui::Label::new(caption(ui, about)).wrap());
            ui.add_space(8.0);
        });
    });

    section(ui, "History", |ui| {
        // Stays readable while breaks are off.
        let view = breaks.history().view(SystemTime::now(), &SystemClock);
        for (name, summary) in [("Today", &view.today), ("This week", &view.week)] {
            labeled(ui, name, |ui| ui.label(caption(ui, summary)));
            divider(ui);
        }
        ui.add_space(6.0);
        if view.latest.is_empty() {
            ui.label(caption(ui, "No breaks yet."));
        }
        for line in &view.latest {
            row(ui, 20.0, |ui| {
                ui.allocate_ui_with_layout(vec2(92.0, 20.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_min_width(92.0);
                    ui.label(caption(ui, &line.when));
                });
                ui.label(RichText::new(line.kind).size(12.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let outcome = RichText::new(&line.outcome).size(12.0);
                    ui.label(if line.taken { outcome } else { outcome.color(ui.visuals().weak_text_color()) });
                });
            });
        }
        ui.add_space(6.0);
        let about = "Kept on this PC for 90 days. Skipped means dismissed with the countdown’s ×, or breaks turned off during one.";
        ui.add(egui::Label::new(caption(ui, about)).wrap());
        ui.add_space(8.0);
    });
}

/// A name on the left and its controls on the right, added from the right edge inwards.
fn labeled<R>(ui: &mut Ui, name: &str, controls: impl FnOnce(&mut Ui) -> R) {
    row(ui, 36.0, |ui| {
        ui.label(name);
        ui.with_layout(Layout::right_to_left(Align::Center), controls);
    });
}

const SECONDS: (f64, &str) = (1.0, "s");
const MINUTES: (f64, &str) = (60.0, "min");

fn length(ui: &mut Ui, name: &str, value: &mut f64, options: &[u32], (unit, suffix): (f64, &str)) {
    let text = |n: f64| format!("{n} {suffix}");
    let combo = egui::ComboBox::from_id_salt(name).width(64.0).selected_text(text(*value / unit)).show_ui(ui, |ui| {
        for &n in options {
            ui.selectable_value(value, f64::from(n) * unit, text(f64::from(n)));
        }
    });
    ui.ctx().accesskit_node_builder(combo.response.id, |n| n.set_label(name));
}

/// None, then the sounds, and a button that plays the chosen one once or stops it.
pub fn sound_row(ui: &mut Ui, name: &str, chosen: &mut String, list: &[Sound], sounds: &mut Sounds) {
    labeled(ui, name, |ui| {
        let (rect, play) =
            ui.allocate_exact_size(vec2(28.0, 28.0), if chosen.is_empty() { Sense::hover() } else { Sense::click() });
        let enabled = ui.is_enabled() && !chosen.is_empty();
        let label = format!("Play {}", name.to_lowercase());
        play.widget_info(|| egui::WidgetInfo::labeled(Role::Button, enabled, &label));
        let ink = if enabled { ui.visuals().text_color() } else { ui.visuals().weak_text_color().gamma_multiply(0.45) };
        let c = rect.center();
        let triangle = vec![c + vec2(-4.0, -5.5), c + vec2(6.0, 0.0), c + vec2(-4.0, 5.5)];
        ui.painter().add(Shape::convex_polygon(triangle, ink, Stroke::NONE));
        if play.has_focus() {
            ui.painter().rect_stroke(rect, 6, ui.visuals().selection.stroke, egui::StrokeKind::Inside);
        }
        if play.clicked() {
            if sounds.is_playing(PREVIEW) {
                sounds.stop(PREVIEW);
            } else if let Some(file) = find(Some(chosen), list) {
                sounds.play(PREVIEW, &file.to_string_lossy());
            }
        }
        play.on_hover_text("Play this sound once; click again to stop");
        let shown = if chosen.is_empty() { "None" } else { chosen.as_str() }.to_owned();
        let combo = egui::ComboBox::from_id_salt(name).width(180.0).selected_text(shown).show_ui(ui, |ui| {
            ui.selectable_value(chosen, String::new(), "None");
            for Sound { name, .. } in list {
                ui.selectable_value(chosen, name.clone(), name);
            }
        });
        ui.ctx().accesskit_node_builder(combo.response.id, |n| n.set_label(name));
    });
}

/// The six presets, then a custom colour with its hex code.
fn colour(ui: &mut Ui, look: Look, chosen: &mut String, typed: &mut Option<String>) {
    let palette = Palette::of(look, ui.visuals().dark_mode);
    let custom = scene::rgb(chosen);
    let mut text = typed.take().unwrap_or_else(|| custom.map(scene::hex).unwrap_or_default());
    let edit = egui::TextEdit::singleline(&mut text).desired_width(68.0).char_limit(7).hint_text("#RRGGBB");
    let edit = ui.add(edit).on_hover_text("Custom colour, as a hex code");
    ui.ctx().accesskit_node_builder(edit.id, |n| n.set_label("Custom colour’s hex code"));
    if edit.changed()
        && let Some(rgb) = scene::rgb(&text)
    {
        *chosen = scene::hex(rgb);
    }
    if edit.has_focus() {
        *typed = Some(text);
    }
    let before = scene::Colors::of(chosen).glow;
    let [_, r, g, b] = before.to_be_bytes();
    let mut rgb = [r, g, b];
    let well = ui.color_edit_button_srgb(&mut rgb).on_hover_text("Custom colour");
    ui.ctx().accesskit_node_builder(well.id, |n| n.set_label("Custom colour"));
    let picked = u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]]);
    if picked != before {
        *chosen = scene::hex(picked);
    }
    for preset in scene::PRESETS.iter().rev() {
        let (rect, swatch) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
        let name = preset.name[..1].to_uppercase() + &preset.name[1..];
        let selected = *chosen == preset.name;
        swatch.widget_info(|| egui::WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), selected, &name));
        ui.painter().circle_filled(rect.center(), 8.0, palette::rgb(preset.colors.bar));
        if selected || swatch.has_focus() {
            ui.painter().circle_stroke(rect.center(), 9.25, Stroke::new(1.5, palette.primary));
        }
        if swatch.clicked() {
            *chosen = preset.name.into();
        }
        swatch.on_hover_text(name);
    }
}

fn disclosure(ui: &mut Ui, title: &str, open: &mut bool) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    if response.clicked() {
        *open = !*open;
    }
    let expanded = *open;
    response.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, title));
    ui.ctx().accesskit_node_builder(response.id, |n| n.set_expanded(expanded));
    let c = rect.left_center() + vec2(6.0, 0.0);
    let ink = ui.visuals().text_color();
    let chevron = if expanded {
        [vec2(-4.0, -2.0), vec2(0.0, 2.0), vec2(4.0, -2.0)]
    } else {
        [vec2(-2.0, -4.0), vec2(2.0, 0.0), vec2(-2.0, 4.0)]
    };
    ui.painter().line(chevron.map(|d| c + d).to_vec(), Stroke::new(1.5, ink));
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.painter().text(rect.left_center() + vec2(17.0, 0.0), egui::Align2::LEFT_CENTER, title, font, ink);
    if response.has_focus() {
        ui.painter().rect_stroke(rect, 6, ui.visuals().selection.stroke, egui::StrokeKind::Inside);
    }
}
