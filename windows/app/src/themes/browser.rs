//! The theme browser over Settings › Appearance: the list, a preview, imports, exports and removals.

use super::feature::{News, Themes};
use super::pane::{State, scheme_name};
use crate::{
    dock::Dock,
    palette::Palette,
    platform,
    settings::{caption, divider},
};
use eframe::egui::{self, Align, Key, Layout, Modifiers, RichText, Role, Ui, vec2};
use pulse_core::themes::words::{self, look_name};
use pulse_core::themes::{Appearance, ColorScheme, ImportItem, Theme, guide};

const COLLECTION: &str = "https://github.com/tommyent/pulse/tree/main/themes";
const JSON: (&str, &str) = ("Theme files", "*.json");

pub struct Browser {
    slot: ColorScheme,
    /// A theme's id; `None` is the Windows look.
    selection: Option<String>,
    /// Themes for the other look only, imported while this is open.
    other_look: Vec<String>,
    batch: Vec<ImportItem>,
    pub message: Option<String>,
    issues_open: bool,
    create: Option<Create>,
    removing: Option<Theme>,
    /// The list scrolls to the selection once it moves, and as it opens.
    reveal: bool,
}

#[derive(Default)]
struct Create {
    name: String,
    said: Option<String>,
    copied_until: f64,
}

impl Create {
    fn copy_result(&mut self, now: f64, result: std::io::Result<()>) {
        self.copied_until = if result.is_ok() { now + 2.0 } else { 0.0 };
        self.said = Some(match result {
            Ok(()) => "Paste the prompt into your coding agent.".into(),
            Err(e) => format!("Copy failed: {e}"),
        });
    }
}

/// A window of its own over what's below it. Only Escape or a button closes it: `false` when Escape did.
pub fn sheet(ui: &Ui, id: &str, width: f32, contents: impl FnOnce(&mut Ui)) -> bool {
    let visuals = ui.visuals();
    let fill = if visuals.panel_fill == crate::palette::CLEAR { visuals.window_fill } else { visuals.panel_fill };
    let frame =
        egui::Frame::new().fill(fill).stroke(egui::Stroke::new(1.0, visuals.window_stroke.color)).corner_radius(12);
    let modal = egui::Modal::new(egui::Id::unique(id)).frame(frame.inner_margin(16)).show(ui.ctx(), |ui| {
        ui.set_width(width);
        ui.style_mut().text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        contents(ui);
    });
    !(modal.is_top_modal && !modal.any_popup_open && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)))
}

pub fn title(ui: &mut Ui, text: &str, size: f32) {
    crate::semibold(ui, RichText::new(text).size(size), egui::Sense::hover());
}

pub fn wrapped(ui: &mut Ui, text: impl Into<egui::WidgetText>) {
    ui.add(egui::Label::new(text).wrap());
}

/// Buttons at the right, the last one first.
pub fn trailing(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    ui.with_layout(Layout::right_to_left(Align::Center), contents);
}

/// Return presses the sheet's main button unless something else has the keyboard.
pub fn returned(ui: &Ui) -> bool {
    ui.memory(|m| m.focused().is_none()) && ui.input(|i| i.key_pressed(Key::Enter))
}

impl Browser {
    pub fn new(slot: ColorScheme, selection: Option<String>) -> Self {
        Self {
            slot,
            selection,
            other_look: Vec::new(),
            batch: Vec::new(),
            message: None,
            issues_open: false,
            create: None,
            removing: None,
            reveal: true,
        }
    }

    pub fn imported(&mut self, items: Vec<ImportItem>) {
        for id in words::other_look_ids(&items, self.slot) {
            if !self.other_look.iter().any(|known| known == id) {
                self.other_look.push(id.to_owned());
            }
        }
        if let Some(id) = words::preferred(&items, self.slot) {
            self.selection = Some(id.to_owned());
            self.reveal = true;
        }
        self.message = None;
        self.batch = items;
    }

    pub fn removed(&mut self, chosen: &Appearance) {
        self.batch.clear();
        self.selection = chosen.look(self.slot).theme.clone();
        self.reveal = true;
    }

    /// Whether it stays open.
    pub fn draw(&mut self, ui: &mut Ui, state: &mut State, themes: &mut Themes, dock: &Dock) -> bool {
        let window = ui.ctx().content_rect().size();
        let height = (window.y - 80.0).clamp(300.0, 640.0).min(window.y - 40.0) - 32.0;
        let mut open = true;
        let slot = self.slot;
        let there = themes.themes.clone();
        let imported = words::visible_imported(&there.all, slot, &self.other_look);
        let built_in = there.all.iter().filter(|t| t.built_in && t.file.appearance.fits(slot));
        let mut listed: Vec<Option<&Theme>> = imported.iter().copied().map(Some).collect();
        listed.push(None);
        listed.extend(built_in.map(Some));
        let find = |id: &str| there.all.iter().find(|t| t.id == id);
        // A theme that went away while it was selected leaves the one in use.
        let candidate = match &self.selection {
            Some(id) => find(id).or_else(|| themes.chosen.theme(slot, &there.all)),
            None => None,
        };
        let target = candidate.map_or(slot, |theme| words::target_look(theme, slot));

        let stays = sheet(ui, "theme browser", (window.x - 60.0).min(618.0), |ui| {
            ui.set_height(height);
            ui.horizontal(|ui| {
                title(ui, &format!("Themes for {} Look", look_name(slot)), 18.0);
                trailing(ui, |ui| {
                    let more = ui.menu_button("More", |ui| self.more(ui, themes, candidate)).response;
                    ui.ctx().accesskit_node_builder(more.id, |n| n.set_label("More theme actions"));
                    let button = ui.button("Import…");
                    ui.ctx().accesskit_node_builder(button.id, |n| n.set_label("Import theme files"));
                    if button.clicked() {
                        self.pick(themes);
                    }
                });
            });
            divider(ui);
            // The buttons keep their place at the bottom; the list and the preview take what's left.
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 30.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.label(RichText::new("Drop theme files here").color(ui.visuals().weak_text_color()));
                        trailing(ui, |ui| {
                            let name = scheme_name(candidate);
                            let id = candidate.map(|t| t.id.as_str());
                            let used = themes.chosen.theme(target, &there.all).map(|t| t.id.as_str()) == id;
                            let look = look_name(target);
                            let text = RichText::new(format!("Use for {look} Look")).variation(b"wght", 600.0);
                            let button = ui.add_enabled(!used, egui::Button::new(text));
                            ui.ctx().accesskit_node_builder(button.id, |n| {
                                n.set_label(format!("Use {name} for {look} Look"));
                            });
                            let alone = self.create.is_none() && self.removing.is_none();
                            let on_row = ui.memory(|m| m.has_focus(row_id(candidate)));
                            let entered = returned(ui) || (on_row && ui.input(|i| i.key_pressed(Key::Enter)));
                            if button.clicked() || (!used && alone && entered) {
                                themes.chosen.choose(target, id);
                                open = target != slot;
                            }
                            if ui.button("Done").clicked() {
                                open = false;
                            }
                        });
                    },
                );
                divider(ui);
                self.feedback(ui, themes, candidate);
                if let Some(failure) = words::failure_title(&self.batch) {
                    ui.horizontal(|ui| {
                        trailing(ui, |ui| {
                            if ui.button("Choose Another…").clicked() {
                                self.pick(themes);
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.add(egui::Label::new(failure).truncate());
                            });
                        });
                    });
                }
                let rest = vec2(ui.available_width(), ui.available_height());
                ui.allocate_ui_with_layout(rest, Layout::left_to_right(Align::Min), |ui| {
                    ui.allocate_ui_with_layout(vec2(174.0, rest.y), Layout::top_down(Align::Min), |ui| {
                        self.list(ui, themes, &listed, imported.len());
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        title(ui, scheme_name(candidate), 15.0);
                        let from = match candidate {
                            Some(theme) if !theme.built_in => format!("Imported · {}.json", theme.id),
                            _ => "Built-in".into(),
                        };
                        ui.label(caption(ui, &from));
                        state.sample(ui, themes, candidate, target, dock, 118.0);
                    });
                });
            });
        });
        let below = self.create.is_some() || self.removing.is_some();
        self.creating(ui, themes);
        self.confirm(ui, themes);
        open && (stays || below)
    }

    fn pick(&mut self, themes: &Themes) {
        self.message = None;
        let (Some(store), tell) = (themes.store.clone(), themes.tell()) else { return };
        let title = "Choose theme files to copy into Pulse's Themes folder";
        platform::pick_files(title, JSON, true, move |files| store.import(files, move |i| tell(News::Imported(i))));
    }

    fn more(&mut self, ui: &mut Ui, themes: &Themes, candidate: Option<&Theme>) {
        let folder = themes.store.as_ref().map(|store| store.folder());
        if let Some(theme) = candidate
            && ui.button(format!("Export {}…", theme.file.name)).clicked()
        {
            let (bytes, name, tell) = (theme.file.write(), theme.file.name.clone(), themes.tell());
            platform::save_file("Export theme", JSON, format!("{}.json", theme.id), move |file| {
                let to = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
                tell(News::Said(match pulse_core::storage::write_atomic(&file, &bytes) {
                    Ok(()) => format!("Exported {name} to {to}."),
                    Err(e) => format!("{name} wasn't exported: {e}"),
                }));
            });
        }
        match candidate {
            Some(theme) if !theme.built_in => {
                let file = format!("{}.json", theme.id);
                if ui.button(format!("Show {file} in File Explorer")).clicked()
                    && let Some(folder) = folder
                {
                    platform::reveal(&folder.join(file));
                }
            }
            _ => {
                if ui.button("Open Themes Folder").clicked()
                    && let Some(folder) = folder
                {
                    platform::explore(folder);
                }
            }
        }
        if ui.button("Create a Theme…").clicked() {
            self.create = Some(Create::default());
        }
        if ui.button("Browse the Theme Collection").clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(COLLECTION));
        }
        ui.separator();
        let own = candidate.filter(|theme| !theme.built_in);
        if ui.add_enabled(own.is_some(), egui::Button::new("Move to Recycle Bin…")).clicked()
            && let Some(theme) = own
        {
            if words::removal_question(theme, &themes.chosen).is_some() {
                self.removing = Some(theme.clone());
            } else {
                remove(themes, theme);
            }
        }
    }

    fn list(&mut self, ui: &mut Ui, themes: &Themes, listed: &[Option<&Theme>], imported: usize) {
        let there: Vec<&Theme> = listed.iter().copied().flatten().collect();
        let id = |theme: Option<&Theme>| theme.map(|t| t.id.clone());
        let place = listed.iter().position(|t| id(*t) == self.selection);
        let mut next = None;
        egui::ScrollArea::vertical().id_salt("theme list").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (i, theme) in listed.iter().copied().enumerate() {
                if i == 0 && imported > 0 {
                    ui.label(caption(ui, "Imported").strong());
                } else if i == imported {
                    if imported > 0 {
                        ui.add_space(6.0);
                        divider(ui);
                    }
                    ui.label(caption(ui, "Built-in").strong());
                }
                let look = theme.map_or(self.slot, |theme| words::target_look(theme, self.slot));
                let used = themes.chosen.theme(look, &themes.themes.all).map(|t| &t.id) == theme.map(|t| &t.id);
                let problem = theme.is_some_and(|theme| themes.themes.problems.contains_key(&theme.id));
                let chosen = place == Some(i);
                let row = entry(ui, theme, &there, self.slot, (chosen, used, problem));
                if row.clicked() {
                    next = Some(i);
                    row.request_focus();
                }
                if chosen && self.reveal {
                    row.scroll_to_me(None);
                }
                if chosen && row.has_focus() {
                    let arrows = egui::EventFilter { vertical_arrows: true, ..Default::default() };
                    ui.memory_mut(|m| m.set_focus_lock_filter(row.id, arrows));
                    for (key, to) in [(Key::ArrowUp, i.checked_sub(1)), (Key::ArrowDown, Some(i + 1))] {
                        if ui.input_mut(|input| input.consume_key(Modifiers::NONE, key)) {
                            next = to.filter(|to| *to < listed.len()).or(next);
                        }
                    }
                }
            }
        });
        self.reveal = false;
        if let Some(next) = next {
            self.selection = id(listed[next]);
            self.reveal = place != Some(next);
            ui.memory_mut(|m| m.request_focus(row_id(listed[next])));
            ui.ctx().request_repaint();
        }
    }

    /// What there is to say about the selection, the last import and the folder. Nothing takes no room.
    fn feedback(&mut self, ui: &mut Ui, themes: &Themes, candidate: Option<&Theme>) {
        let there = &themes.themes;
        let headline = words::folder_issues_headline(there.problems.len(), there.notice.is_some());
        let misfit = candidate.filter(|theme| !theme.file.appearance.fits(self.slot));
        let problem = candidate.and_then(|theme| Some((&theme.id, there.problems.get(&theme.id)?)));
        let single = if self.batch.len() == 1 { words::single_import(&self.batch[0]) } else { None };
        let quiet = misfit.is_none() && problem.is_none() && headline.is_none() && self.message.is_none();
        if quiet && single.is_none() && self.batch.len() < 2 {
            return;
        }
        let small = ui.ctx().content_rect().height() < 520.0;
        let most = match (words::failure_title(&self.batch).is_some(), small) {
            (true, false) => 110.0,
            (false, false) => 140.0,
            (true, true) => 46.0,
            (false, true) => 72.0,
        };
        egui::ScrollArea::vertical().id_salt("theme feedback").max_height(most).show(ui, |ui| {
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.set_width(ui.available_width());
                if let Some(theme) = misfit {
                    let look = words::target_look(theme, self.slot);
                    let saved = themes.chosen.look(look).theme.as_ref() == Some(&theme.id);
                    wrapped(ui, words::other_look_explanation(theme, themes.chosen.mode, saved));
                }
                if let Some((id, why)) = problem {
                    warning(ui, &format!("{id}.json couldn't be reloaded: {}", words::describe(why).0));
                }
                if self.batch.len() > 1 {
                    if words::failure_title(&self.batch).is_none()
                        && let Some(headline) = words::batch_headline(&self.batch)
                    {
                        wrapped(ui, headline);
                    }
                    for item in &self.batch {
                        wrapped(ui, caption(ui, &words::item_line(item)));
                    }
                } else if let Some((line, detail)) = single {
                    wrapped(ui, line);
                    detail.inspect(|detail| wrapped(ui, caption(ui, detail)));
                }
                if let Some(headline) = headline {
                    let open = self.issues_open;
                    let toggle = ui
                        .horizontal(|ui| {
                            let (at, toggle) = ui.allocate_exact_size(vec2(18.0, 20.0), egui::Sense::click());
                            let c = at.center();
                            let points = if open {
                                [c + vec2(-4.0, -2.0), c + vec2(0.0, 2.0), c + vec2(4.0, -2.0)]
                            } else {
                                [c + vec2(-2.0, -4.0), c + vec2(2.0, 0.0), c + vec2(-2.0, 4.0)]
                            };
                            let stroke = egui::Stroke::new(1.5, ui.visuals().text_color());
                            ui.painter().line(points.to_vec(), stroke);
                            warning(ui, &headline);
                            toggle
                        })
                        .inner;
                    ui.ctx().accesskit_node_builder(toggle.id, |n| {
                        n.set_role(Role::Button);
                        n.set_label(format!("Show Themes folder problems: {headline}"));
                        n.set_expanded(open);
                    });
                    if toggle.clicked() {
                        self.issues_open = !open;
                    }
                    if open {
                        for (id, why) in &there.problems {
                            let (summary, detail) = words::describe(why);
                            wrapped(ui, format!("{id}.json — {summary}"));
                            detail.inspect(|detail| wrapped(ui, caption(ui, detail)));
                        }
                        there.notice.iter().for_each(|notice| wrapped(ui, caption(ui, notice)));
                    }
                }
                self.message.iter().for_each(|line| wrapped(ui, line.as_str()));
            });
        });
    }

    fn creating(&mut self, ui: &mut Ui, themes: &Themes) {
        let Some(create) = &mut self.create else { return };
        let mut done = false;
        let stays = sheet(ui, "create a theme", 390.0, |ui| {
            title(ui, "Create a theme", 16.0);
            wrapped(ui, "The prompt directs your coding agent to the format guide in the Themes folder.");
            ui.horizontal(|ui| {
                let field = egui::TextEdit::singleline(&mut create.name).hint_text("Theme name (optional)");
                let field = ui.add(field.desired_width(170.0));
                ui.ctx().accesskit_node_builder(field.id, |n| n.set_label("Name for the agent's theme"));
                if field.changed() {
                    create.said = None;
                    create.copied_until = 0.0;
                }
                let now = ui.input(|i| i.time);
                let button = if now < create.copied_until {
                    ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(create.copied_until - now));
                    egui::Button::new(RichText::new("✓ Copied").color(crate::palette::TEXTURE_TINT))
                        .fill(crate::palette::COPIED)
                } else {
                    egui::Button::new("Copy Agent Prompt")
                };
                let copy = ui.add(button.min_size(vec2(148.0, 0.0))).on_hover_text(
                    "Copies a line for a coding agent: read the guide in the Themes folder and save a theme there",
                );
                if copy.clicked()
                    && let Some(store) = &themes.store
                {
                    let prompt = guide::agent_prompt(store.folder(), &create.name);
                    create.copy_result(now, platform::copy_text(&prompt));
                    ui.ctx().request_repaint();
                }
            });
            create.said.iter().for_each(|line| wrapped(ui, caption(ui, line)));
            ui.horizontal(|ui| trailing(ui, |ui| done = ui.button("Done").clicked() || returned(ui)));
        });
        if done || !stays {
            self.create = None;
        }
    }

    fn confirm(&mut self, ui: &mut Ui, themes: &Themes) {
        let Some(theme) = &self.removing else { return };
        let mut answer = None;
        if let Some((question, about)) = words::removal_question(theme, &themes.chosen) {
            let stays = sheet(ui, "remove a theme", 380.0, |ui| {
                title(ui, &question, 16.0);
                wrapped(ui, about);
                ui.horizontal(|ui| {
                    trailing(ui, |ui| {
                        let go = ui.button("Move to Recycle Bin");
                        ui.ctx().accesskit_node_builder(go.id, |n| {
                            n.set_label(format!("Move {} to the Recycle Bin", theme.file.name));
                        });
                        if go.clicked() || returned(ui) {
                            answer = Some(true);
                        }
                        if ui.button("Cancel").clicked() {
                            answer = Some(false);
                        }
                    });
                });
            });
            if !stays {
                answer = Some(false);
            }
        } else {
            answer = Some(false); // no look uses it any more
        }
        if answer == Some(true) {
            remove(themes, theme);
        }
        if answer.is_some() {
            self.removing = None;
        }
    }
}

fn remove(themes: &Themes, theme: &Theme) {
    let (tell, id) = (themes.tell(), theme.id.clone());
    if let Some(store) = &themes.store {
        store.remove(&theme.id, move |result| tell(News::Removed(id, result)));
    }
}

fn warning(ui: &mut Ui, text: &str) {
    let mut line = egui::text::LayoutJob::default();
    let mark = RichText::new("⚠ ").color(Palette::worn(ui).warning());
    for part in [mark, caption(ui, text)] {
        part.append_to(&mut line, ui.style(), egui::FontSelection::Default, Align::Center);
    }
    wrapped(ui, line);
}

fn row_id(theme: Option<&Theme>) -> egui::Id {
    egui::Id::unique(("theme row", theme.map(|t| t.id.as_str())))
}

#[test]
fn the_prompt_button_confirms_a_copy_for_two_seconds() {
    let ctx = egui::Context::default();
    let themes = Themes::new(&crate::plug::Wake::new(&ctx), None, crate::dock::Look::Windows);
    let mut browser = Browser::new(ColorScheme::Dark, None);
    let mut create = Create::default();
    create.copy_result(1.0, Ok(()));
    browser.create = Some(create);
    ctx.run_ui(Default::default(), |ui| browser.creating(ui, &themes)).textures_delta.clear();
    for (time, label) in [(1.1, "✓ Copied"), (2.9, "✓ Copied"), (3.1, "Copy Agent Prompt")] {
        let input = egui::RawInput { time: Some(time), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| browser.creating(ui, &themes));
        out.textures_delta.clear();
        let shapes = crate::palette::tests::painted_shapes(&out);
        assert!(shapes.iter().any(|s| matches!(s, egui::Shape::Text(t) if t.galley.text() == label)), "{label}");
        let green = shapes.iter().any(|s| matches!(s, egui::Shape::Rect(r) if r.fill == crate::palette::COPIED));
        assert_eq!(green, time < 3.0);
    }
}

/// A theme in the list; `(chosen, used, problem)`.
fn entry(
    ui: &mut Ui,
    theme: Option<&Theme>,
    listed: &[&Theme],
    slot: ColorScheme,
    (chosen, used, problem): (bool, bool, bool),
) -> egui::Response {
    let subtitle = theme.and_then(|theme| words::row_subtitle(theme, listed, slot));
    let label = match theme {
        Some(theme) => words::row_label(theme, listed, used, problem, slot),
        None => if used { "Windows, in use" } else { "Windows" }.to_owned(),
    };
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), if subtitle.is_some() { 40.0 } else { 28.0 }));
    // One stop for Tab, as a list is: the arrows choose.
    let sense = if chosen { egui::Sense::click() } else { egui::Sense::CLICK };
    let row = ui.interact(rect, row_id(theme), sense);
    row.widget_info(|| egui::WidgetInfo::selected(Role::ListBoxOption, true, chosen, &label));
    let ink = ui.visuals().text_color();
    if chosen {
        ui.painter().rect_filled(rect, 5, ink.gamma_multiply(0.14));
    }
    if row.has_focus() {
        ui.painter().rect_stroke(rect, 5, ui.visuals().selection.stroke, egui::StrokeKind::Inside);
    }
    let mut inside = ui.new_child(
        egui::UiBuilder::new().max_rect(rect.shrink2(vec2(7.0, 4.0))).layout(Layout::right_to_left(Align::Center)),
    );
    inside.ctx().accesskit_node_builder(inside.unique_id(), |n| n.set_hidden());
    if problem {
        inside.add(egui::Label::new(RichText::new("⚠").color(Palette::worn(ui).warning())).selectable(false));
    }
    if used {
        let (at, _) = inside.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
        let c = at.center();
        let tick = vec![c + vec2(-4.0, 0.0), c + vec2(-1.0, 3.5), c + vec2(4.5, -4.0)];
        inside.painter().line(tick, egui::Stroke::new(1.6, ink));
    }
    inside.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add(egui::Label::new(scheme_name(theme)).truncate().selectable(false));
        if let Some(subtitle) = subtitle {
            ui.add(egui::Label::new(caption(ui, &subtitle).size(11.0)).truncate().selectable(false));
        }
    });
    row
}
