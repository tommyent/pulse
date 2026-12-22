//! The windows where Codex asks: a permission, or its questions one after the other. Escape and the close button take
//! the safest answer, and Enter never gives one: it may have been meant for what the user was typing.

use crate::palette::Palette;
use eframe::egui::{self, Event, Key, RichText, Ui, vec2};
use pulse_core::pet::approvals::{Approval, Decision, Question};

pub const PERMISSION: egui::Vec2 = vec2(600.0, 460.0);
pub const QUESTION: egui::Vec2 = vec2(480.0, 320.0);

#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Decide(Decision),
    /// The question and the label picked for it.
    Answer(Vec<(String, String)>),
}

pub struct Ask {
    pub serial: u64,
    title: String,
    asker: String,
    detail: String,
    choices: Vec<(&'static str, Decision)>,
    questions: Vec<Question>,
    /// The question on show.
    at: usize,
    picks: Vec<(String, String)>,
    pub said: Option<Said>,
}

impl Ask {
    pub fn new(request: &Approval) -> Self {
        Self {
            serial: request.serial,
            title: request.title.clone(),
            asker: request.asker(),
            detail: request.detail.clone(),
            choices: request.choices(),
            questions: request.questions.clone(),
            at: 0,
            picks: Vec::new(),
            said: None,
        }
    }

    pub fn size(&self) -> egui::Vec2 {
        if self.questions.is_empty() { PERMISSION } else { QUESTION }
    }

    /// Goes on to the next question; after the last one, answers. Every question skipped is no answer at all.
    fn pick(&mut self, option: Option<usize>) {
        let Some(question) = self.questions.get(self.at) else { return };
        if let Some((label, _)) = option.and_then(|i| question.options.get(i)) {
            self.picks.push((question.id.clone(), label.clone()));
        }
        self.at += 1;
        if self.at == self.questions.len() {
            let picks = std::mem::take(&mut self.picks);
            self.said = Some(if picks.is_empty() { Said::Decide(Decision::Dismiss) } else { Said::Answer(picks) });
        }
    }

    fn escape(&mut self) {
        if self.questions.is_empty() {
            self.said = self.choices.first().map(|(_, decision)| Said::Decide(*decision));
        } else {
            self.pick(None);
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, palette: Palette) {
        if self.said.is_some() {
            return; // answered; the window closes on the next pass
        }
        ui.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Key { key: Key::Enter, .. })));
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            return self.escape();
        }
        if ui.input(|i| i.viewport().close_requested()) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose); // it closes once the answer is in
            return self.escape();
        }
        let frame = egui::Frame::central_panel(ui.style()).fill(palette.group).inner_margin(20);
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            if self.questions.is_empty() { self.permission(ui, palette) } else { self.question(ui) }
        });
    }

    fn permission(&mut self, ui: &mut Ui, palette: Palette) {
        crate::heading(ui, &self.title);
        ui.label(&self.asker);
        egui::Frame::new()
            .fill(palette.surface)
            .stroke(egui::Stroke::new(1.0, palette.border))
            .corner_radius(6)
            .inner_margin(10)
            .show(ui, |ui| {
                let height = (ui.available_height() - 60.0).max(60.0);
                egui::ScrollArea::both().max_height(height).auto_shrink(false).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(&self.detail).monospace()).selectable(true).wrap());
                });
            });
        let mut chosen = None;
        ui.horizontal_wrapped(|ui| {
            for (label, decision) in &self.choices {
                if ui.button(*label).clicked() {
                    chosen = Some(Said::Decide(*decision));
                }
            }
        });
        self.said = chosen;
    }

    fn question(&mut self, ui: &mut Ui) {
        let Some(question) = self.questions.get(self.at) else { return };
        crate::heading(ui, if question.header.is_empty() { &self.title } else { &question.header });
        let mut chosen = None;
        egui::ScrollArea::vertical().id_salt(self.at).show(ui, |ui| {
            ui.add(egui::Label::new(&question.text).selectable(true).wrap());
            for (label, detail) in question.options.iter().filter(|(_, detail)| !detail.is_empty()) {
                ui.label(format!("{label}: {detail}"));
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Skip").clicked() {
                    chosen = Some(None);
                }
                for (i, (label, _)) in question.options.iter().enumerate() {
                    if ui.button(label).clicked() {
                        chosen = Some(Some(i));
                    }
                }
            });
        });
        if let Some(option) = chosen {
            self.pick(option);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::key;

    fn permission() -> Ask {
        Ask {
            serial: 1,
            title: "Run a command?".into(),
            asker: "Codex in Pulse is asking for your permission.".into(),
            detail: "git push".into(),
            choices: vec![
                ("Deny", Decision::Deny),
                ("Allow once", Decision::Allow),
                ("Always allow", Decision::Always),
            ],
            questions: Vec::new(),
            at: 0,
            picks: Vec::new(),
            said: None,
        }
    }

    fn questions() -> Ask {
        let question = |id: &str| Question {
            id: id.into(),
            header: String::new(),
            text: format!("{id}?"),
            options: vec![("Yes".into(), "Go on".into()), ("No".into(), String::new())],
        };
        Ask { questions: vec![question("a"), question("b")], ..permission() }
    }

    fn press(ask: &mut Ask, keys: &[Key]) {
        let ctx = egui::Context::default();
        let palette = Palette::of(Default::default(), true);
        for input in
            std::iter::once(egui::RawInput::default()).chain(keys.iter().map(|k| key(*k, egui::Modifiers::NONE)))
        {
            ctx.run_ui(input, |ui| ask.draw(ui, palette)).textures_delta.clear();
        }
    }

    #[test]
    fn enter_never_answers_and_escape_takes_the_safest_choice() {
        for tabs in 0..4 {
            let mut ask = permission();
            press(&mut ask, &[vec![Key::Tab; tabs], vec![Key::Enter; 2]].concat());
            assert_eq!(ask.said, None, "Enter answered after {tabs} tabs");
        }
        let mut ask = permission();
        press(&mut ask, &[Key::Space]);
        assert_eq!(ask.said, None, "no button starts with the focus");
        press(&mut ask, &[Key::Escape]);
        assert_eq!(ask.said, Some(Said::Decide(Decision::Deny)));
    }

    #[test]
    fn questions_come_one_at_a_time_and_none_answered_dismisses() {
        let mut ask = questions();
        ask.pick(Some(1));
        assert_eq!(ask.said, None);
        ask.pick(Some(0));
        let picked = |id: &str, label: &str| (id.to_owned(), label.to_owned());
        assert_eq!(ask.said, Some(Said::Answer(vec![picked("a", "No"), picked("b", "Yes")])));

        let mut ask = questions();
        press(&mut ask, &[Key::Escape]);
        ask.pick(Some(0));
        assert_eq!(ask.said, Some(Said::Answer(vec![picked("b", "Yes")])), "a skipped question is left out");

        let mut ask = questions();
        press(&mut ask, &[Key::Escape, Key::Escape]);
        assert_eq!(ask.said, Some(Said::Decide(Decision::Dismiss)));
    }
}
