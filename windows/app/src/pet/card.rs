//! The pet's card: the conversation, and the field and buttons to go on with it.

use super::{icons, system};
use crate::palette::{CLEAR, Palette, TEXTURE_TINT};
use crate::plug::{Host, SlotId};
use crate::settings::caption;
use eframe::egui::{
    self, Align, Button, Color32, Key, Label, Layout, Modifiers, Painter, Pos2, Rect, RichText, Sense, Stroke, Ui,
    pos2, text::LayoutJob, vec2,
};
use pulse_core::ProviderId;
use pulse_core::pet::links::{self, Link};
use pulse_core::pet::markdown;
use pulse_core::pet::session::{MICROPHONE_BLOCKED, RECONNECT_NOTE, Session, VoiceState};
use pulse_core::pet::talk::{Message, Role};
use pulse_core::time::{SystemClock, month_day};
use std::ops::Range;
use std::path::Path;

const TRANSCRIPT: f32 = 260.0;
const BUTTON: egui::Vec2 = vec2(26.0, 26.0);

#[derive(Default)]
pub struct Card {
    /// It has just opened: the field takes the keyboard and the transcript shows its end.
    opened: bool,
    /// The list of work models is unfolded.
    choosing: bool,
    /// The user's last message on show. A new one always scrolls into sight.
    last_said: Option<u64>,
    /// The height of what is under the transcript, from the pass before.
    below: f32,
    /// The text field's height, from the pass before.
    typed: f32,
}

impl Card {
    pub fn opened(&mut self) {
        *self = Self { opened: true, below: self.below, ..Self::default() };
    }

    /// Returns where the contents end, and whether the user did something.
    pub fn draw(&mut self, ui: &mut Ui, session: &mut Session, host: &mut Host, home: &str) -> (f32, bool) {
        let palette = host.palette;
        ui.spacing_mut().item_spacing.y = 10.0;
        let mut acted = false;
        // The rail closes the card on Escape; the call ends with it.
        if ui.is_visible() && session.voice() != VoiceState::Off && ui.input(|i| i.key_pressed(Key::Escape)) {
            session.stop_voice();
            acted = true;
        }
        acted |= self.header(ui, session, host);
        activity(ui, session, palette);
        let room = (ui.max_rect().bottom() - ui.cursor().top() - self.below).clamp(60.0, TRANSCRIPT);
        let (missing, end, moved) = self.transcript(ui, session, palette, room, home);
        notes(ui, session, palette);
        acted |= moved | self.field(ui, session, palette);
        let bottom = ui.min_rect().bottom();
        self.below = bottom - end;
        if ui.is_visible() {
            self.opened = false;
        }
        (bottom + missing, acted)
    }

    fn header(&mut self, ui: &mut Ui, session: &mut Session, host: &mut Host) -> bool {
        let mut acted = false;
        let usage = host.accounts.contains(&ProviderId::Codex);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (mark, _) = ui.allocate_exact_size(vec2(17.0, 20.0), Sense::hover());
            let face = Rect::from_center_size(mark.center(), vec2(17.0, 17.0));
            let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            ui.painter().image(icons::codex(ui.ctx()).id(), face, whole, TEXTURE_TINT);
            let buttons = BUTTON.x + 8.0 + if usage { 48.0 } else { 0.0 };
            let width = (ui.available_width() - buttons).max(1.0);
            ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 1.0;
                crate::semibold(ui, RichText::new("Codex").size(14.0), Sense::hover());
                self.work_line(ui, session);
                if let Some(split) = split_line(session) {
                    ui.add(Label::new(caption(ui, &split)).wrap());
                }
                if let Some(place) = place_line(session) {
                    ui.add(Label::new(caption(ui, &place)).truncate());
                }
            });
            if usage
                && ui
                    .add(Button::new(caption(ui, "Usage")).min_size(vec2(40.0, 26.0)).frame_when_inactive(false))
                    .clicked()
            {
                host.open_card(SlotId::Usage(ProviderId::Codex, None));
            }
            if button(ui, "New conversation: starts over and stops running helpers", true, icons::compose) {
                session.clear();
                acted = true;
            }
        });
        if self.choosing {
            acted |= self.models(ui, session);
        }
        acted
    }

    /// The model at work, which unfolds the list to choose from.
    fn work_line(&mut self, ui: &mut Ui, session: &Session) {
        let model = model_line(session);
        if session.work_models().is_empty() {
            self.choosing = false;
            if let Some(model) = model {
                ui.add(Label::new(caption(ui, &model)).truncate());
            }
            return;
        }
        let shown = model.as_deref().unwrap_or("Choose a work model");
        let detail = [model.clone(), split_line(session)].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let detail = if detail.is_empty() { "Choose a work model" } else { &detail };
        let planned = if session.next_split().is_some() { " (for the next conversation)" } else { "" };
        let mark = if self.choosing { "⏶" } else { "⏷" };
        let label = caption(ui, &format!("{shown} {mark}"));
        let line = ui.add_enabled(
            !session.choosing_work(),
            Button::new(label).frame(false).truncate().min_size(vec2(0.0, 16.0)),
        );
        let name = format!("Work model: {detail}{planned}");
        ui.ctx().accesskit_node_builder(line.id, |n| {
            n.set_label(name.clone());
            n.set_expanded(self.choosing);
        });
        if line.clicked() {
            self.choosing = !self.choosing;
        }
        line.on_hover_text(format!(
            "{name}. Choose the model and effort Codex works with; the voice doesn't change. With helpers and an \
             effort above medium, the pet talks at medium and helpers work at the effort you pick; a new helper \
             effort, or a model that can't run the helpers' current effort, applies from the next conversation or \
             Pulse restart."
        ));
    }

    // A menu can't reach past the card's own window, so the list unfolds inside the card.
    fn models(&mut self, ui: &mut Ui, session: &mut Session) -> bool {
        let mut chosen = None;
        egui::Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(8).inner_margin(8).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.set_width(ui.available_width());
            ui.label(caption(ui, "Work model · the voice stays the same"));
            egui::ScrollArea::vertical().id_salt("work models").max_height(180.0).show(ui, |ui| {
                for work in session.work_models() {
                    let current = session.shown_model() == Some(work.id.as_str());
                    ui.label(if current { format!("✔ {}", work.name) } else { work.name.clone() });
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                        for effort in &work.efforts {
                            let on = current && session.chosen_effort() == Some(effort.as_str());
                            let pick = ui.add_enabled(
                                !session.choosing_work(),
                                Button::selectable(on, RichText::new(effort).size(12.0)),
                            );
                            let name = format!("{}, {effort}", work.name);
                            ui.ctx().accesskit_node_builder(pick.id, |n| n.set_label(name));
                            if pick.clicked() {
                                chosen = Some((work.id.clone(), effort.clone()));
                            }
                        }
                    });
                }
            });
        });
        let Some((model, effort)) = chosen else { return false };
        session.choose_work(&model, &effort);
        self.choosing = false;
        true
    }

    /// Returns how much taller the transcript would like to be, where it ends, and whether the user did something.
    fn transcript(
        &mut self,
        ui: &mut Ui,
        session: &mut Session,
        palette: Palette,
        room: f32,
        home: &str,
    ) -> (f32, f32, bool) {
        let mut earlier = false;
        let mut link = None;
        let said = session.messages().iter().rev().find(|m| m.role == Role::User).map(|m| m.id);
        let to_end = ui.is_visible() && (self.opened || (said.is_some() && said != self.last_said));
        if ui.is_visible() {
            self.last_said = said;
        }
        let area = egui::ScrollArea::vertical().id_salt("transcript").max_height(room).stick_to_bottom(true);
        let area = area.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.set_width(ui.available_width());
            if session.can_load_earlier() {
                earlier = ui.add(Button::new(caption(ui, "Load earlier messages")).frame(false)).clicked();
            }
            if session.messages().is_empty() {
                ui.label(caption(ui, empty_text(session)));
            }
            for message in session.messages() {
                link = bubble(ui, message, palette).or(link.take());
            }
            if session.waiting_on_you() {
                ui.label(caption(ui, "Waiting for your answer in the Codex prompt"));
            } else if session.thinking() && !session.messages().last().is_some_and(|m| m.live) {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(12.0));
                    ui.label(caption(ui, "Thinking…"));
                });
            }
            if to_end {
                ui.scroll_to_cursor(Some(Align::BOTTOM));
            }
        });
        if let Some(link) = link {
            follow(&link, session.folder(), home);
        }
        if earlier {
            session.load_earlier();
        }
        // `inner_rect` is the room it was given; a short conversation takes less.
        let shown = area.content_size.y.min(area.inner_rect.height());
        (area.content_size.y.min(TRANSCRIPT) - shown, area.inner_rect.top() + shown, earlier)
    }

    fn field(&mut self, ui: &mut Ui, session: &mut Session, palette: Palette) -> bool {
        let on_call = session.voice() != VoiceState::Off;
        let mut acted = false;
        // As tall as its tallest part from the start, so the field and the buttons share one middle.
        let row = vec2(ui.available_width(), self.typed.max(BUTTON.y));
        ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let buttons = if on_call { 4.0 } else { 3.0 };
            let width = (ui.available_width() - buttons * (BUTTON.x + 4.0)).max(40.0);
            let line = ui.text_style_height(&egui::TextStyle::Body);
            let id = ui.make_persistent_id("message to Codex");
            // Enter sends, Shift+Enter starts a line.
            let enter = ui.is_visible() && ui.memory(|m| m.has_focus(id)) && ui.input_mut(take_enter);
            // Top down: in a row's own layout, a scroll area takes 64 points however little is typed.
            let field = ui.allocate_ui_with_layout(vec2(width, self.typed), Layout::top_down(Align::Min), |ui| {
                let area = egui::ScrollArea::vertical().id_salt("field").max_height(line * 4.0 + 8.0);
                area.show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut session.draft)
                            .id(id)
                            .hint_text("Ask Codex…")
                            .desired_rows(1)
                            .desired_width(width)
                            .return_key(egui::KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter)),
                    )
                })
                .inner
            });
            self.typed = field.response.rect.height();
            if self.opened && ui.is_visible() {
                field.inner.request_focus();
            }
            // Fixed places: Send never moves, and Stop never appears where a click meant for Send lands.
            let ready = !session.draft.trim().is_empty() && session.can_send();
            let inside = ui.visuals().extreme_bg_color;
            if (button(ui, "Send", ready, |p, c, ink| icons::send(p, c, ink, inside)) || enter) && ready {
                let text = std::mem::take(&mut session.draft);
                session.send(&text);
                acted = true;
            }
            if session.thinking() || session.helpers_working() > 0 {
                if button(ui, "Stop work and helpers", true, |p, c, ink| icons::stop(p, c, ink, inside)) {
                    session.interrupt();
                    acted = true;
                }
            } else {
                ui.allocate_exact_size(BUTTON, Sense::hover());
            }
            if on_call {
                let muted = session.muted();
                let name = if muted { "Unmute" } else { "Mute" };
                if button(ui, name, true, |p, c, ink| icons::microphone(p, c, 16.0, ink, muted)) {
                    session.set_muted(!muted);
                    acted = true;
                }
            }
            let tint = icons::voice_tint(session, palette);
            let name = if on_call { "End live voice" } else { "Start live voice" };
            if button(ui, name, true, |p, c, ink| icons::waveform(p, c, 16.0, tint.unwrap_or(ink))) {
                session.toggle_voice();
                acted = true;
            }
        });
        acted
    }
}

/// Enter without Shift; `consume_key` would take both.
fn take_enter(input: &mut egui::InputState) -> bool {
    let before = input.events.len();
    let sends = |e: &egui::Event| matches!(e, egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. } if !modifiers.shift);
    input.events.retain(|e| !sends(e));
    input.events.len() < before
}

fn button(ui: &mut Ui, name: &str, enabled: bool, paint: impl FnOnce(&Painter, Pos2, Color32)) -> bool {
    let response = ui.add_enabled(enabled, Button::new("").min_size(BUTTON).frame_when_inactive(false));
    let ink = ui.visuals().text_color();
    paint(ui.painter(), response.rect.center(), if enabled { ink } else { ink.gamma_multiply(0.35) });
    crate::name_command(ui, response, name).clicked()
}

fn activity(ui: &mut Ui, session: &Session, palette: Palette) {
    if session.activity().is_empty() {
        return;
    }
    let accent = palette.accent(ProviderId::Codex, 0);
    egui::ScrollArea::horizontal().id_salt("activity").stick_to_right(true).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for pill in session.activity() {
                let fill = accent.gamma_multiply(if pill.done { 0.18 } else { 0.35 });
                egui::Frame::new().fill(fill).corner_radius(10).inner_margin(egui::Margin::symmetric(8, 3)).show(
                    ui,
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if !pill.done {
                            ui.add(egui::Spinner::new().size(10.0));
                        }
                        ui.label(RichText::new(&pill.label).size(11.0));
                    },
                );
            }
        });
    });
}

/// The lines between the transcript and the field.
fn notes(ui: &mut Ui, session: &Session, palette: Palette) {
    match session.helpers_working() {
        0 => {}
        1 => {
            ui.label(caption(ui, "A helper is working"));
        }
        n => {
            ui.label(caption(ui, &format!("{n} helpers are working")));
        }
    }
    if session.microphone_paused() {
        ui.label(caption(ui, "Microphone paused · voice still on"));
    }
    if let Some(status) = session.status() {
        let mut text = caption(ui, status);
        if status != RECONNECT_NOTE {
            text = text.color(palette.alert);
        }
        let mut job = LayoutJob::default();
        text.append_to(&mut job, ui.style(), egui::FontSelection::Default, Align::Center);
        job.wrap = egui::text::TextWrapping { max_width: ui.available_width(), max_rows: 3, ..Default::default() };
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        ui.label(galley).on_hover_text(status);
        if status == MICROPHONE_BLOCKED && ui.link(caption(ui, "Open Microphone Settings")).clicked() {
            system::open_link(system::MICROPHONE_SETTINGS);
        }
    }
}

fn empty_text(session: &Session) -> &'static str {
    match session.voice() {
        VoiceState::Off => "Type, or tap the waveform to talk. Same Codex sign-in, same threads.",
        VoiceState::Connecting => "Starting microphone…",
        _ if session.microphone_paused() => "Use the microphone button or shortcut to talk.",
        _ => "Listening…",
    }
}

fn joined(parts: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// The model, with its effort when the pet and its helpers share it.
fn model_line(session: &Session) -> Option<String> {
    let split = session.next_split().is_some() || session.helper_effort().is_some();
    let effort = session.shown_effort().filter(|_| !split);
    joined([session.shown_model(), effort].map(|part| part.map(str::to_owned)))
}

/// The pet's and the helpers' efforts when they differ, and what changes from the next open.
fn split_line(session: &Session) -> Option<String> {
    let (talks, helpers) = match session.next_split() {
        Some((talks, helpers)) => (Some(talks), Some(helpers)),
        None => {
            let helpers = session.helper_effort().map(str::to_owned);
            (helpers.as_ref().and(session.shown_effort()).map(str::to_owned), helpers)
        }
    };
    joined([
        talks.map(|t| format!("talks at {t}")),
        helpers.map(|h| format!("helpers at {h}")),
        session.pending_model().map(|m| format!("switches to {m} from the next open")),
        session.pending_helper_effort().map(|h| format!("helpers at {h} from the next open")),
    ])
}

/// The open conversation's folder, and since when it runs.
fn place_line(session: &Session) -> Option<String> {
    let since = session.conversation_started().map(|t| format!("since {}", month_day(t, &SystemClock)));
    joined([session.folder().map(str::to_owned), since])
}

/// A reply's text in its styles, and where its links are, counted in characters.
fn styled(ui: &Ui, message: &Message) -> (LayoutJob, Vec<(Range<usize>, String)>) {
    let spans = if message.role == Role::User {
        vec![markdown::Span { text: message.text.clone(), ..Default::default() }]
    } else {
        markdown::spans(&message.text)
    };
    let mut job = LayoutJob::default();
    let mut links = Vec::new();
    let mut at = 0;
    for span in spans {
        let length = span.text.chars().count();
        let mut text = RichText::new(span.text);
        if span.bold {
            text = text.strong().variation(b"wght", 600.0);
        }
        if span.italic {
            text = text.italics();
        }
        if span.code {
            text = text.monospace();
        }
        if let Some(link) = span.link {
            text = text.underline();
            links.push((at..at + length, link));
        }
        text.append_to(&mut job, ui.style(), egui::FontSelection::Default, Align::Center);
        at += length;
    }
    (job, links)
}

/// Draws a message. Returns the link in it that was clicked.
fn bubble(ui: &mut Ui, message: &Message, palette: Palette) -> Option<String> {
    if message.role == Role::Note {
        // Pulse's own notice, not a message.
        ui.with_layout(Layout::top_down(Align::Center), |ui| {
            ui.add(Label::new(caption(ui, &message.text)).selectable(true).wrap().halign(Align::Center));
        });
        return None;
    }
    let mine = message.role == Role::User;
    if let Some(above) = message.caption {
        ui.label(caption(ui, above).size(11.0));
    }
    let padding = vec2(10.0, 6.0);
    let (mut job, links) = styled(ui, message);
    job.wrap.max_width = (ui.available_width() - 40.0 - 2.0 * padding.x).max(40.0);
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let size = galley.size() + 2.0 * padding;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), size.y), Sense::hover());
    if !ui.is_rect_visible(row) {
        return None;
    }
    let left = if mine { row.right() - size.x } else { row.left() };
    let rect = Rect::from_min_size(pos2(left, row.top()), size);
    let (fill, edge) = match (mine, message.caption) {
        (true, _) => (palette.accent(ProviderId::Codex, 0).gamma_multiply(0.35), Stroke::NONE),
        (false, Some(_)) => (CLEAR, Stroke::new(1.0, palette.secondary.gamma_multiply(0.5))),
        (false, None) => (palette.bubble(), Stroke::NONE),
    };
    ui.painter().rect(rect, 12, fill, edge, egui::StrokeKind::Inside);
    let text = ui.put(rect.shrink2(padding), Label::new(galley.clone()).selectable(true));
    if links.is_empty() {
        return None;
    }
    let at = galley.cursor_from_pos(text.hover_pos()? - text.rect.min).index.0;
    let (_, link) = links.into_iter().find(|(range, _)| range.contains(&at))?;
    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    text.clicked().then_some(link)
}

/// Web and mail links open; a file opens or is shown in Explorer, as `links::opens` decides.
fn follow(link: &str, folder: Option<&str>, home: &str) {
    match links::target(link, folder.unwrap_or_default(), home) {
        Some(Link::Web(link)) => system::open_link(&link),
        Some(Link::File(file)) => match links::opens(Path::new(&file)) {
            Some((file, true)) => system::open(&file),
            Some((file, false)) => system::show_in_explorer(&file),
            None => {}
        },
        None => {}
    }
}
