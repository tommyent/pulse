use crate::{
    dock::{Dock, Look},
    palette::{CLEAR, Palette},
    platform,
    plug::{Pane, Plugs, SignIn},
    ring::Marks,
};
use eframe::egui::{self, Align, Frame, Layout, Margin, RichText, Role, Stroke, Ui, pos2, vec2};
use pulse_core::time::{LocalClock, SystemClock, clock_label};
use pulse_core::{Health, Provider, ProviderId, UsageService};
use std::time::SystemTime;

const SIDEBAR: f32 = 190.0;
const SIZE: egui::Vec2 = vec2(SIDEBAR + 460.0, 600.0);
/// The sidebar's list, Launch at login and the version still fit.
pub const MINIMUM: egui::Vec2 = vec2(SIZE.x, 376.0);
/// The shell's own. The rest show once a feature draws them.
const OWN_PANES: [Pane; 3] = [Pane::Accounts, Pane::Rings, Pane::Agents];
const PEEK: &str = "Peek when the pointer rests on the minimized rings";
const DOCKING: &str = "Drag or throw the usage rings to any screen edge; top and bottom arrange horizontally. Throw them into their own edge to minimize them to a sliver, and click it to bring them back.";
const COPY_VERSION: &str = "Copy version for a bug report";
const SWITCH_WIDTH: f32 = 76.0;
const TITLE: &str = "Pulse Settings";

pub struct Settings {
    #[cfg(windows)]
    login: bool,
    #[cfg(windows)]
    pub opening: bool,
    pub pane: Pane,
    login_error: Option<String>,
    message: String,
    #[cfg(any(windows, test))]
    minimum_scale: Option<f32>,
    initial_viewport: std::cell::OnceCell<egui::ViewportBuilder>,
    focus_move: Option<(ProviderId, bool)>,
    copied_until: f64,
    version_copied_until: f64,
}

/// A group of rows in a pane, under its title when it has one.
pub fn section(ui: &mut Ui, title: &str, contents: impl FnOnce(&mut Ui)) {
    ui.add_space(8.0);
    if !title.is_empty() {
        let header = crate::semibold(ui, RichText::new(title).size(14.0), egui::Sense::hover());
        ui.ctx().accesskit_node_builder(header.id, |n| {
            n.set_role(Role::Heading);
            n.set_level(2);
            n.set_label(title);
            n.clear_value();
        });
        ui.add_space(4.0);
    }
    Frame::new()
        .inner_margin(Margin::symmetric(12, 4))
        .corner_radius(8)
        .fill(ui.visuals().faint_bg_color)
        .stroke(ui.visuals().window_stroke)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            contents(ui);
        });
}

pub fn row<R>(ui: &mut Ui, height: f32, contents: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), height), Layout::left_to_right(Align::Center), contents).inner
}

pub fn choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &'static str,
    salt: &'static str,
    selected: &mut T,
    choices: &[(T, &'static str)],
) {
    row(ui, 36.0, |ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let value = choices.iter().find(|(theme, _)| theme == selected).unwrap().1;
            let button_id = ui.make_persistent_id(egui::IdSalt::new(salt));
            let popup = button_id.with("popup");
            let was_open = egui::Popup::is_id_open(ui.ctx(), popup);
            use egui::accesskit::Action;
            if ui.input(|i| i.has_accesskit_action_request(button_id, Action::Expand)) {
                egui::Popup::open_id(ui.ctx(), popup);
            } else if ui.input(|i| i.has_accesskit_action_request(button_id, Action::Collapse)) {
                egui::Popup::close_id(ui.ctx(), popup);
            }
            let combo = egui::ComboBox::from_id_salt(salt).width(104.0).selected_text(value).show_ui(ui, |ui| {
                for &(value, label) in choices {
                    if ui.selectable_value(selected, value, label).clicked() {
                        ui.close();
                    }
                }
            });
            let open = egui::Popup::is_id_open(ui.ctx(), popup);
            if was_open
                && !open
                && ui.input(|i| {
                    i.events.iter().any(|event| {
                        matches!(event, egui::Event::Key { pressed: true, .. } | egui::Event::AccessKitActionRequest(_))
                    })
                })
            {
                combo.response.request_focus();
            }
            ui.ctx().accesskit_node_builder(combo.response.id, |n| {
                n.set_label(label);
                n.set_expanded(open);
                n.add_action(if open { Action::Collapse } else { Action::Expand });
            });
        });
    });
}

pub fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, ui.visuals().widgets.noninteractive.bg_stroke);
}

/// One line of a menu beside the rail, the card's width. One of a choice says whether it's the one chosen, and has a
/// check mark at its end when it is.
pub fn menu_item(ui: &mut Ui, title: &str, chosen: Option<bool>) -> bool {
    let size = vec2(ui.available_width(), 28.0);
    let line = ui.add(egui::Button::new(title).min_size(size).frame_when_inactive(false).right_text(""));
    line.widget_info(|| match chosen {
        Some(chosen) => egui::WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), chosen, title),
        None => egui::WidgetInfo::labeled(Role::Button, ui.is_enabled(), title),
    });
    if chosen == Some(true) {
        let end = line.rect.right_center() - vec2(16.0, 0.0);
        let mark = [vec2(-5.0, 0.0), vec2(-1.5, 3.5), vec2(5.0, -4.0)].map(|d| end + d);
        ui.painter().line(mark.to_vec(), egui::Stroke::new(1.8, ui.visuals().text_color()));
    }
    line.clicked()
}

pub fn caption(ui: &Ui, text: &str) -> RichText {
    RichText::new(text).size(12.0).color(ui.visuals().weak_text_color())
}

fn switch(ui: &mut Ui, look: Look, label: &str, value: &mut bool, label_clicked: bool) -> bool {
    let (rect, mut response) = ui.allocate_exact_size(vec2(SWITCH_WIDTH, 28.0), egui::Sense::click());
    if response.clicked() || label_clicked {
        response.request_focus();
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(Role::Switch, ui.is_enabled(), *value, label));
    let palette = Palette::of(look, ui.visuals().dark_mode);
    let (accent, knob, ink) = (palette.toggle_on, palette.toggle_knob, palette.secondary);
    let track = egui::Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), vec2(40.0, 20.0));
    ui.painter().rect(
        track,
        10,
        if *value { accent } else { CLEAR },
        Stroke::new(1.0, if *value { accent } else { ink }),
        egui::StrokeKind::Inside,
    );
    let x = if *value { track.right() - 10.0 } else { track.left() + 10.0 };
    ui.painter().circle_filled(
        pos2(x, track.center().y),
        if response.hovered() { 7.0 } else { 6.0 },
        if *value || palette.gloss { knob } else { ink },
    );
    if response.has_focus() {
        ui.painter().rect_stroke(track.expand(3.0), 12, Stroke::new(2.0, palette.primary), egui::StrokeKind::Outside);
    }
    ui.painter().text(
        pos2(track.left() - 8.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        if *value { "On" } else { "Off" },
        egui::TextStyle::Body.resolve(ui.style()),
        ui.visuals().text_color(),
    );
    response.changed()
}

pub fn toggle_row(ui: &mut Ui, look: Look, label: &str, description: &str, value: &mut bool) -> bool {
    let text: egui::WidgetText = if description.is_empty() {
        label.into()
    } else {
        let mut block = egui::text::LayoutJob::default();
        for text in [RichText::new(format!("{label}\n")), caption(ui, description)] {
            text.append_to(&mut block, ui.style(), egui::FontSelection::Default, Align::Center);
        }
        block.into()
    };
    let width = (ui.available_width() - SWITCH_WIDTH - ui.spacing().item_spacing.x).max(1.0);
    let galley = text.into_galley(ui, Some(egui::TextWrapMode::Wrap), width, egui::TextStyle::Body);
    let height = (galley.size().y + 12.0).max(if description.is_empty() { 32.0 } else { 44.0 });
    row(ui, height, |ui| {
        let text = ui.label(galley).rect;
        let clicked = ui.interact(text, ui.make_persistent_id((label, "label")), egui::Sense::CLICK).clicked();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| switch(ui, look, label, value, clicked)).inner
    })
}

fn move_button(ui: &mut Ui, id: ProviderId, up: bool, enabled: bool, focus: &mut Option<(ProviderId, bool)>) -> bool {
    let name = format!("Move {} {}", id.display_name(), if up { "up" } else { "down" });
    let button = ui.add_enabled(enabled, egui::Button::new("").min_size(vec2(28.0, 28.0)).frame_when_inactive(false));
    let c = button.rect.center();
    let d = if up { 1.0 } else { -1.0 };
    let ink = if enabled { ui.visuals().text_color() } else { ui.visuals().weak_text_color().gamma_multiply(0.45) };
    ui.painter()
        .line(vec![c + vec2(-4.0, 2.0 * d), c - vec2(0.0, 2.0 * d), c + vec2(4.0, 2.0 * d)], Stroke::new(1.5, ink));
    ui.ctx().accesskit_node_builder(button.id, |n| n.set_label(name.clone()));
    let button = button.on_hover_ui(|ui| {
        ui.label(name);
    });
    if *focus == Some((id, up)) {
        *focus = None;
        button.request_focus();
    }
    button.clicked()
}

impl Settings {
    pub fn new(pane: Pane) -> Self {
        Self {
            pane,
            login_error: None,
            #[cfg(windows)]
            login: crate::preview::Preview::requested().is_none() && platform::launch_enabled(),
            #[cfg(windows)]
            opening: true,
            message: String::new(),
            #[cfg(any(windows, test))]
            minimum_scale: None,
            initial_viewport: Default::default(),
            focus_move: None,
            copied_until: 0.0,
            version_copied_until: 0.0,
        }
    }

    pub fn viewport(&self, ctx: &egui::Context, screens: &[egui::Rect]) -> egui::ViewportBuilder {
        self.initial_viewport
            .get_or_init(|| {
                let mut builder = egui::ViewportBuilder::default()
                    .with_title(TITLE)
                    .with_inner_size(SIZE)
                    .with_min_inner_size(MINIMUM);
                #[cfg(windows)]
                {
                    builder.visible = Some(false);
                }
                let scale = ctx.pixels_per_point();
                let center = ctx.input(|i| i.viewport().outer_rect.map_or(egui::Pos2::ZERO, |r| r.center()));
                if let Some(area) = crate::dock::monitor_at(screens, center * scale) {
                    let area = crate::dock::logical_rect(area, scale);
                    let size = vec2(SIZE.x, SIZE.y.min((area.height() - 48.0).max(MINIMUM.y)));
                    builder =
                        builder.with_inner_size(size).with_position(area.center() - (size + vec2(0.0, 48.0)) / 2.0);
                }
                builder
            })
            .clone()
    }

    #[cfg(windows)]
    pub fn show_with_title_bar(&mut self, ctx: &egui::Context, dock: Dock) {
        platform::sync_title_bar(ctx, TITLE, dock);
        if std::mem::take(&mut self.opening) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, service: &dyn UsageService, dock: &mut Dock, marks: &Marks, plugs: &mut Plugs) {
        #[cfg(any(windows, test))]
        crate::enforce_window_minimum(ui.ctx(), MINIMUM, &mut self.minimum_scale);
        let palette = Palette::of(dock.look, ui.visuals().dark_mode);
        let stroke = if palette.gloss { Stroke::NONE } else { ui.visuals().window_stroke };
        let panel = Frame::new().fill(palette.surface).stroke(stroke);
        egui::CentralPanel::default().frame(panel).show(ui, |ui| {
            ui.style_mut().text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
            let scroll = &mut ui.spacing_mut().scroll;
            scroll.fade.strength = 0.0;
            scroll.floating_width = 4.0;
            scroll.dormant_handle_opacity = scroll.active_handle_opacity;
            let gutter = Margin { right: (scroll.bar_width + scroll.bar_inner_margin).ceil() as i8, ..Margin::ZERO };
            let area = ui.max_rect();
            let (side, rest) = area.split_left_right_at_x(area.left() + SIDEBAR);
            let layout = Layout::top_down(Align::Min);
            let mut sidebar =
                ui.new_child(egui::UiBuilder::new().max_rect(side.shrink(10.0)).layout(layout).id_salt("sidebar"));
            self.sidebar(&mut sidebar, plugs);
            ui.painter().vline(side.right(), area.y_range(), ui.visuals().widgets.noninteractive.bg_stroke);
            // Only the pane scrolls. Each keeps its own place, and the window keeps its size.
            let mut pane = ui.new_child(
                egui::UiBuilder::new().max_rect(rest.shrink(12.0)).layout(layout).id_salt(self.pane.title()),
            );
            egui::ScrollArea::vertical().content_margin(gutter).auto_shrink([false, false]).show(&mut pane, |ui| {
                self.draw_pane(ui, service, dock, marks, plugs);
                crate::scroll_to_keyboard_focus(ui);
            });
        });
    }

    fn sidebar(&mut self, ui: &mut Ui, plugs: &mut Plugs) {
        let panes: Vec<_> = Pane::ALL
            .into_iter()
            .filter(|pane| OWN_PANES.contains(pane) || plugs.features.iter().any(|f| f.panes().contains(pane)))
            .collect();
        let before = self.pane;
        let mut moved = false;
        ui.spacing_mut().item_spacing.y = 2.0;
        for (i, &pane) in panes.iter().enumerate() {
            let chosen = pane == before;
            let title = pane.title();
            // One stop for Tab, as a list is: the arrows choose.
            let sense = if chosen { egui::Sense::click() } else { egui::Sense::CLICK };
            let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 30.0));
            let row = ui.interact(rect, ui.make_persistent_id(pane.title()), sense);
            row.widget_info(|| egui::WidgetInfo::selected(Role::Tab, true, chosen, title));
            if row.clicked() {
                self.pane = pane;
                moved = true;
            }
            if chosen && row.has_focus() {
                let arrows = egui::EventFilter { vertical_arrows: true, ..Default::default() };
                ui.memory_mut(|m| m.set_focus_lock_filter(row.id, arrows));
                for (key, next) in [(egui::Key::ArrowUp, i.checked_sub(1)), (egui::Key::ArrowDown, Some(i + 1))] {
                    if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key))
                        && let Some(&next) = next.and_then(|n| panes.get(n))
                    {
                        self.pane = next;
                        moved = true;
                    }
                }
                ui.painter().rect_stroke(rect, 6, ui.visuals().selection.stroke, egui::StrokeKind::Inside);
            }
            let ink = ui.visuals().text_color();
            if chosen {
                ui.painter().rect_filled(rect, 6, ink.gamma_multiply(0.14));
            }
            let text = RichText::new(title).size(14.0);
            let text = if chosen { text.variation(b"wght", 600.0) } else { text };
            let galley = egui::WidgetText::from(text).into_galley(ui, None, f32::INFINITY, egui::TextStyle::Body);
            let place = pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0);
            ui.painter().galley(place, galley, ink);
        }
        if moved {
            ui.memory_mut(|m| m.request_focus(ui.make_persistent_id(self.pane.title())));
            plugs.host.shortcuts.stop_recording();
            ui.ctx().request_repaint();
        }
        ui.add_space(8.0);
        divider(ui);
        ui.add_space(8.0);
        #[cfg(windows)]
        if ui.checkbox(&mut self.login, "Launch at login").changed() && crate::preview::Preview::requested().is_none() {
            self.login_error = platform::launch_at_login(self.login).err().map(|e| e.to_string());
            self.login = platform::launch_enabled();
        }
        if let Some(error) = &self.login_error {
            ui.label(RichText::new(error).size(12.0).color(ui.visuals().error_fg_color));
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            plugs.updates_button(ui);
            if let Some(result) = version_row(ui, crate::COMMIT, &mut self.version_copied_until, platform::copy_text) {
                self.message = result.err().map_or_else(String::new, |e| format!("Copy failed: {e}"));
            }
        });
    }

    fn draw_pane(
        &mut self,
        ui: &mut Ui,
        service: &dyn UsageService,
        dock: &mut Dock,
        marks: &Marks,
        plugs: &mut Plugs,
    ) {
        let name = self.pane.title();
        let title = crate::semibold(ui, RichText::new(name).size(28.0), egui::Sense::hover());
        ui.ctx().accesskit_node_builder(title.id, |n| {
            n.set_role(Role::Heading);
            n.set_level(1);
            n.set_label(name);
            n.clear_value();
        });
        ui.add_space(4.0);
        if let Some(feature) = plugs.features.iter_mut().find(|f| f.panes().contains(&self.pane)) {
            feature.pane(self.pane, ui, dock, &mut plugs.host);
        } else {
            match self.pane {
                Pane::Accounts => self.accounts(ui, service, dock, marks, plugs),
                Pane::Rings => rings(ui, dock),
                Pane::Agents => usage_command(ui, &mut self.copied_until, &mut self.message),
                Pane::Appearance | Pane::Battery | Pane::CodexPet | Pane::Breaks => {}
            }
        }
        for message in [Some(&self.message), plugs.host.prefs.error.as_ref()].into_iter().flatten() {
            if !message.is_empty() {
                ui.add_space(8.0);
                let status = ui.label(message);
                ui.ctx().accesskit_node_builder(status.id, |node| node.set_live(egui::accesskit::Live::Polite));
            }
        }
    }

    fn accounts(&mut self, ui: &mut Ui, service: &dyn UsageService, dock: &Dock, marks: &Marks, plugs: &mut Plugs) {
        let mut prefs = service.prefs();
        let before = prefs.clone();
        let report = service.report_all(SystemTime::now());
        section(ui, "", |ui| {
            for (i, id) in before.order.iter().copied().enumerate() {
                ui.push_id(id, |ui| {
                    if i > 0 {
                        divider(ui);
                    }
                    let account = report.providers.iter().find(|p| p.id == id);
                    let on = before.is_enabled(id);
                    let control = Control::of(id, on, account, account.and_then(|p| plugs.sign_in(p)));
                    row(ui, 32.0, |ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), egui::Sense::hover());
                        marks.paint(ui.painter(), id, None, rect.center(), 20.0, ui.visuals().text_color());
                        let label = ui.label(id.display_name()).rect.union(rect);
                        let clicked =
                            ui.interact(label, ui.make_persistent_id("account label"), egui::Sense::CLICK).clicked();
                        let gap = ui.spacing().item_spacing.x;
                        let free = (ui.available_width() - 2.0 * (28.0 + gap) - SWITCH_WIDTH - gap).max(0.0);
                        let button = |ui: &mut Ui, text: &str| {
                            let response = ui.button(text);
                            let name = format!("{text} {}", id.display_name());
                            ui.ctx().accesskit_node_builder(response.id, |n| n.set_label(name));
                            response.clicked()
                        };
                        ui.allocate_ui_with_layout(vec2(free, 28.0), Layout::right_to_left(Align::Center), |ui| {
                            ui.set_width(free);
                            match control {
                                Control::Label(text) => {
                                    let label = ui.label(caption(ui, text));
                                    match id {
                                        ProviderId::Claude => label.on_hover_text(
                                            "Reads Claude Code’s own sign-in; no separate login needed",
                                        ),
                                        ProviderId::Codex => {
                                            label.on_hover_text("Codex signs in through its own CLI (codex login)")
                                        }
                                        ProviderId::Antigravity => label.on_hover_text(
                                            "Reads agy’s own /usage report; sign in by running agy once",
                                        ),
                                        ProviderId::Grok => label,
                                    };
                                }
                                Control::SignIn(what) => {
                                    let text = if what == SignIn::Connect { "Connect…" } else { "Disconnect" };
                                    if button(ui, text) {
                                        plugs.press_sign_in(id, what);
                                    }
                                }
                                Control::Retry => {
                                    let text = if id == ProviderId::Antigravity { "Check again" } else { "Retry" };
                                    if button(ui, text) {
                                        service.refresh();
                                    }
                                }
                                Control::None => {}
                            }
                        });
                        let last = before.order.len() - 1;
                        let up = move_button(ui, id, true, i > 0, &mut self.focus_move);
                        let down = move_button(ui, id, false, i < last, &mut self.focus_move);
                        if up || down {
                            let dest = if up { i - 1 } else { i + 1 };
                            prefs.order.swap(i, dest);
                            self.focus_move = Some((id, dest == last || (up && dest > 0)));
                        }
                        let mut enabled = prefs.is_enabled(id);
                        if switch(ui, dock.look, id.display_name(), &mut enabled, clicked) {
                            prefs.enabled.retain(|&p| p != id);
                            if enabled {
                                prefs.enabled.push(id);
                            }
                        }
                    });
                    if let Some(text) = subtitle(on, control, account, &SystemClock) {
                        let margin = Margin { left: 32, bottom: 6, ..Default::default() };
                        Frame::NONE
                            .inner_margin(margin)
                            .show(ui, |ui| ui.add(egui::Label::new(caption(ui, &text)).wrap()));
                    }
                    if let Some(p) = account.filter(|_| on) {
                        let mut pools = Vec::new();
                        for name in p.windows.iter().filter_map(|w| w.pool.as_deref()) {
                            if !pools.contains(&name) {
                                pools.push(name);
                            }
                        }
                        for name in pools.into_iter().skip(1) {
                            let mut show = prefs.shows_pool(id, name);
                            divider(ui);
                            let label = format!("{name} ring");
                            let help = format!(
                                "A second {} ring for the models that share these limits. Its limits stay in the Usage window and near-limit alerts either way.",
                                id.display_name()
                            );
                            let changed = Frame::NONE
                                .inner_margin(Margin { left: 44, ..Default::default() })
                                .show(ui, |ui| toggle_row(ui, dock.look, &label, &help, &mut show))
                                .inner;
                            if changed {
                                let key = format!("{}.{name}", id.key());
                                prefs.hidden_pools.retain(|pool| pool != &key);
                                if !show {
                                    prefs.hidden_pools.push(key);
                                }
                            }
                        }
                    }
                });
            }
        });
        ui.label(caption(ui, "Subscription accounts only. API keys are not supported."));
        if prefs != before {
            service.set_prefs(prefs);
            crate::wake_root(ui.ctx());
        }
    }
}

/// The Agents pane's last section, with or without Rex. `message` says when copying failed.
pub fn usage_command(ui: &mut Ui, copied_until: &mut f64, message: &mut String) {
    section(ui, "Usage command", |ui| {
        ui.label(caption(
            ui,
            "Let your coding agents check plan usage. Add this to their instructions (CLAUDE.md, AGENTS.md):",
        ));
        #[cfg(windows)]
        let command = std::env::current_exe().map(|exe| powershell(&exe.with_file_name("pulse.exe").to_string_lossy()));
        #[cfg(not(windows))]
        let command = Ok::<_, std::io::Error>(powershell(if crate::preview::Preview::requested().is_some() {
            r"C:\pulse\src\windows\target\debug\pulse.exe"
        } else {
            r".\pulse.exe"
        }));
        match command {
            Ok(command) => {
                ui.add_space(4.0);
                let instructions = agent_instructions(&command);
                if let Some(result) = instructions_box(ui, &instructions, copied_until, platform::copy_text) {
                    *message = result.err().map_or_else(String::new, |e| format!("Copy failed: {e}"));
                }
            }
            Err(e) => {
                ui.label(format!("Couldn’t locate pulse.exe: {e}"));
            }
        }
        ui.add_space(4.0);
        ui.collapsing("Example output", |ui| {
            let text = format!("> pulse.exe usage\n{}", pulse_core::report::to_text(&example_report()));
            example(ui, &text, f32::INFINITY);
        });
        ui.collapsing("Example --json output", |ui| {
            example(ui, &pulse_core::report::to_json(&example_report()), 220.0);
        });
        ui.add_space(4.0);
    });
}

/// Made-up numbers for Claude and Antigravity, as in the Mac's example.
fn example_report() -> pulse_core::UsageReport {
    let service = pulse_core::StubService::new(pulse_core::Scenario::Typical, std::time::Duration::ZERO);
    let mut report = service.report(SystemTime::now());
    report.providers.retain(|p| matches!(p.id, ProviderId::Claude | ProviderId::Antigravity));
    report
}

fn example(ui: &mut Ui, text: &str, height: f32) {
    Frame::new().fill(ui.visuals().text_edit_bg_color()).inner_margin(10).corner_radius(8).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::both().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            let text = RichText::new(text).monospace().size(12.0);
            ui.add(egui::Label::new(text).wrap_mode(egui::TextWrapMode::Extend).selectable(true));
        });
    });
}

/// What stands before an account's switch.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Control {
    Label(&'static str),
    SignIn(SignIn),
    Retry,
    None,
}

impl Control {
    /// The Mac's `accountControl`. `sign_in` is what the sign-in part offers.
    fn of(id: ProviderId, on: bool, account: Option<&Provider>, sign_in: Option<SignIn>) -> Self {
        let health = account.map_or(Health::NoData, |p| p.health);
        match id {
            ProviderId::Codex => Self::Label("via Codex CLI"),
            // its failures hold its polling back, and their text says to check again
            ProviderId::Antigravity if on && !matches!(health, Health::Ok | Health::MissingClient | Health::NoData) => {
                Self::Retry
            }
            ProviderId::Antigravity => Self::Label("via Antigravity CLI"),
            ProviderId::Grok if !matches!(health, Health::Ok | Health::NeedsAuth | Health::NoData) => {
                if on {
                    Self::Retry
                } else {
                    Self::None
                }
            }
            _ => match sign_in {
                Some(button) => Self::SignIn(button),
                None if !matches!(health, Health::Ok | Health::Stale) => Self::None,
                None if id == ProviderId::Claude => Self::Label("via Claude Code"),
                None => Self::Label("via Grok CLI"),
            },
        }
    }
}

fn subtitle(on: bool, control: Control, account: Option<&Provider>, clock: &dyn LocalClock) -> Option<String> {
    if !on {
        let connect = control == Control::SignIn(SignIn::Connect);
        return Some(if connect { "Off · Readings start when switched on" } else { "Off" }.into());
    }
    let account = account?;
    account.health_message.clone().or_else(|| {
        let updated = format!("updated {}", clock_label(account.fetched_at?, clock));
        Some(account.plan.as_ref().map_or_else(|| updated.clone(), |plan| format!("{plan} · {updated}")))
    })
}

fn rings(ui: &mut Ui, dock: &mut Dock) {
    section(ui, "", |ui| {
        toggle_row(ui, dock.look, "Show usage rings on desktop", "", &mut dock.show);
        divider(ui);
        ui.add_enabled_ui(dock.show, |ui| {
            toggle_row(ui, dock.look, "Always on top", "", &mut dock.topmost);
            ui.add(egui::Label::new(caption(ui, DOCKING)).wrap());
            ui.add_space(8.0);
            divider(ui);
            toggle_row(
                ui,
                dock.look,
                PEEK,
                "The rings slide out while the pointer stays on the sliver, and back when it leaves. Off, only a click brings them back.",
                &mut dock.peek,
            );
            divider(ui);
            choice(ui, "Rail view", "rail view", &mut dock.view, &crate::dock::RailView::CHOICES);
            ui.label(caption(ui, "Or right-click the rail.")).on_hover_text(
                "Only what needs me keeps the agents ring on the rail and adds each other ring while it needs you. Point at the rail for all of them.",
            );
            ui.add_space(8.0);
        });
        divider(ui);
        // The usage window reads it too, so it stays on without the rings.
        toggle_row(
            ui,
            dock.look,
            "Show what’s left",
            "Rings, bars and percentages show what’s left of each limit instead of what’s used, emptying as you use it.",
            &mut dock.remaining,
        );
    });
}

fn powershell(path: &str) -> String {
    format!("& '{}' usage", path.replace('\'', "''"))
}

fn agent_instructions(command: &str) -> String {
    format!(
        "- Pulse reports plan usage for Claude, Codex, Grok and Antigravity: percent used, reset times, forecasts and sign-in health.\n  Run {command} in PowerShell (add --json for data).\n  Ask the user how they want it used before acting on what it reports."
    )
}

fn instruction_layout(ui: &Ui, text: &str, width: f32) -> std::sync::Arc<egui::Galley> {
    let font = egui::FontId::monospace(12.0);
    let ink = ui.visuals().text_color();
    ui.fonts_mut(|fonts| {
        let mut layout = |s: &str| fonts.layout_no_wrap(s.to_owned(), font.clone(), ink);
        let original = layout(text);
        if original.size().x <= width {
            return original;
        }
        let mut lines = Vec::new();
        let mut soft_breaks = Vec::new();
        for paragraph in text.split('\n') {
            let mut start = 0;
            let mut previous = 0;
            for end in paragraph.match_indices(['\\', ' ']).map(|(i, _)| i + 1).chain(std::iter::once(paragraph.len()))
            {
                if paragraph[..end].ends_with("& ") && paragraph[end..].starts_with('\'') {
                    continue;
                }
                if previous > start && layout(&paragraph[start..end]).size().x > width {
                    soft_breaks.push(lines.len());
                    lines.push(&paragraph[start..previous]);
                    start = previous;
                }
                previous = end;
            }
            lines.push(&paragraph[start..]);
        }
        let mut wrapped = layout(&lines.join("\n"));
        // The line breaks are visual. Selection, keyboard copy and UI Automation use the original characters.
        let galley = std::sync::Arc::make_mut(&mut wrapped);
        galley.job = original.job.clone();
        for index in soft_breaks {
            galley.rows[index].ends_with_newline = false;
        }
        wrapped
    })
}

fn instructions_box(
    ui: &mut Ui,
    mut instructions: &str,
    copied_until: &mut f64,
    copy_text: impl FnOnce(&str) -> std::io::Result<()>,
) -> Option<std::io::Result<()>> {
    let fill = ui.visuals().text_edit_bg_color();
    Frame::new().fill(fill).stroke(ui.visuals().window_stroke).inner_margin(10).corner_radius(8).show(ui, |ui| {
        let width = ui.available_width();
        let galley = instruction_layout(ui, instructions, width);
        // A single directory name can exceed the field width. Let it scroll intact.
        let field = egui::ScrollArea::horizontal()
            .max_width(width)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut instructions)
                        .desired_rows(1)
                        .font(egui::TextStyle::Monospace)
                        .frame(Frame::NONE)
                        .margin(Margin::ZERO)
                        .desired_width(width.max(galley.size().x))
                        .layouter(&mut |_, _, _| galley.clone()),
                )
            })
            .inner;
        ui.ctx().accesskit_node_builder(field.id, |n| {
            n.set_label("Agent instructions");
            n.set_read_only();
        });
        if field.has_focus() {
            ui.painter().rect_stroke(
                ui.clip_rect().intersect(field.rect).expand(2.0),
                3,
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
    });
    ui.add_space(6.0);
    copy_button(
        ui,
        "Copy agent instructions",
        copied_until,
        |ui, copied| ui.add(egui::Button::new(if copied { "Copied" } else { "Copy" }).min_size(vec2(62.0, 26.0))),
        || copy_text(instructions),
    )
}

fn version_row(
    ui: &mut Ui,
    commit: Option<&str>,
    copied_until: &mut f64,
    copy: impl FnOnce(&str) -> std::io::Result<()>,
) -> Option<std::io::Result<()>> {
    row(ui, 32.0, |ui| {
        let version = caption(ui, &crate::version_line(None));
        ui.label(version);
        if let Some(commit) = commit {
            ui.label(caption(ui, commit).monospace());
        }
        copy_button(ui, COPY_VERSION, copied_until, version_icon, || {
            copy(&format!("{}, {}", crate::version_line(commit), platform::os_version()))
        })
    })
}

fn version_icon(ui: &mut Ui, copied: bool) -> egui::Response {
    let button = ui.add(egui::Button::new("").min_size(vec2(28.0, 28.0)).frame_when_inactive(false));
    let center = button.rect.center();
    let stroke = Stroke::new(1.5, ui.visuals().text_color());
    if copied {
        ui.painter().line(vec![center + vec2(-6.0, 0.0), center + vec2(-2.0, 4.0), center + vec2(6.0, -5.0)], stroke);
    } else {
        ui.painter().line(
            vec![
                center + vec2(-5.0, 3.0),
                center + vec2(-6.5, 3.0),
                center + vec2(-6.5, -6.5),
                center + vec2(2.5, -6.5),
                center + vec2(2.5, -5.0),
            ],
            stroke,
        );
        let front = egui::Rect::from_min_max(center + vec2(-3.0, -3.0), center + vec2(6.0, 6.5));
        ui.painter().rect_stroke(front, 1.5, stroke, egui::StrokeKind::Middle);
    }
    button.on_hover_ui(|ui| {
        ui.label(if copied { "Copied" } else { COPY_VERSION });
    })
}

fn copy_button(
    ui: &mut Ui,
    name: &str,
    copied_until: &mut f64,
    draw: impl FnOnce(&mut Ui, bool) -> egui::Response,
    copy: impl FnOnce() -> std::io::Result<()>,
) -> Option<std::io::Result<()>> {
    let now = ui.input(|i| i.time);
    let copied = now < *copied_until;
    if copied {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(*copied_until - now));
    }
    let button = draw(ui, copied);
    ui.ctx().accesskit_node_builder(button.id, |n| n.set_label(name));
    ui.ctx().accesskit_node_builder(button.id.with("copy feedback"), |n| {
        n.set_role(Role::Status);
        n.set_live(egui::accesskit::Live::Polite);
        if copied {
            n.set_label("Copied");
        }
    });
    button.clicked().then(|| {
        let result = copy();
        *copied_until = if result.is_ok() { now + 2.0 } else { 0.0 };
        ui.ctx().request_repaint();
        result
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{click, focused, key};
    use pulse_core::{ProviderId, Scenario, StubService};
    use std::time::Duration;

    #[test]
    fn command_quotes_windows_paths() {
        assert_eq!(powershell(r"C:\User's Apps\pulse.exe"), r"& 'C:\User''s Apps\pulse.exe' usage");
    }

    #[test]
    fn about_icon_copies_the_version_and_announces_success_temporarily() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut until = 0.0;
        let mut clipboard = String::new();
        let mut render = |time, events| {
            let mut out = ctx.run_ui(egui::RawInput { time: Some(time), events, ..Default::default() }, |ui| {
                version_row(ui, Some("abc1234"), &mut until, |text| {
                    clipboard = text.to_owned();
                    Ok(())
                });
            });
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        };
        let tree = render(0.0, vec![]);
        let (button, node) =
            tree.nodes.iter().find(|(_, n)| n.role() == Role::Button && n.label() == Some(COPY_VERSION)).unwrap();
        assert_eq!(node.description(), None);
        render(1.0, vec![click(*button)]);
        for (time, copied) in [(1.1, true), (3.1, false)] {
            let tree = render(time, vec![]);
            assert!(tree.nodes.iter().any(|(id, n)| id == button && n.label() == Some(COPY_VERSION)));
            assert_eq!(
                tree.nodes.iter().any(|(_, n)| n.role() == Role::Status
                    && n.label() == Some("Copied")
                    && n.live() == Some(egui::accesskit::Live::Polite)),
                copied
            );
        }
        let system = if cfg!(windows) { "Windows 10.0." } else { "not on Windows" };
        assert!(clipboard.starts_with(&format!("{}, {system}", crate::version_line(Some("abc1234")))), "{clipboard}");
    }

    #[test]
    fn agent_instructions_copy_in_full_by_keyboard_and_button() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let command = powershell(r"C:\User's Apps\Windows Edition\LongUnbrokenDirectoryNameForWrapping\pulse.exe");
        let instructions = agent_instructions(&command);
        let mut copied = String::new();
        let mut until = 0.0;
        let mut render = |time, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(248.0, 560.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                instructions_box(ui, &instructions, &mut until, |value| {
                    copied = value.to_owned();
                    Ok(())
                });
            });
            out.textures_delta.clear();
            out
        };
        let out = render(0.0, vec![]);
        let tree = out.platform_output.accesskit_update.unwrap();
        let (id, copy) = tree.nodes.iter().find(|(_, n)| n.label() == Some("Copy agent instructions")).unwrap();
        assert_eq!(tree.nodes.iter().filter(|(_, n)| n.role() == Role::Button).count(), 1);
        let (galley, clip) = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == instructions => Some((t, s.clip_rect)),
                _ => None,
            })
            .unwrap();
        assert!(galley.galley.rows.len() > 1);
        assert!(f64::from(galley.visual_bounding_rect().intersect(clip).bottom()) < copy.bounds().unwrap().y0);
        assert!(galley.galley.rows.iter().all(|row| !row.text().trim_end().ends_with('&')));
        assert!(galley.galley.rows.iter().any(|row| row.text().contains("LongUnbrokenDirectoryNameForWrapping")));
        render(0.1, key(egui::Key::Tab, egui::Modifiers::NONE).events);
        render(0.2, key(egui::Key::A, egui::Modifiers::COMMAND).events);
        let copied_selection = render(0.3, vec![egui::Event::Copy]);
        assert!(
            copied_selection
                .platform_output
                .commands
                .iter()
                .any(|item| matches!(item, egui::OutputCommand::CopyText(s) if s == &instructions))
        );
        render(1.0, vec![click(*id)]);
        for (time, label) in [(1.1, "Copied"), (3.1, "Copy")] {
            let out = render(time, vec![]);
            assert!(out.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==label)));
        }
        assert_eq!(copied, instructions);
    }

    #[test]
    fn screenshot_command_breaks_only_at_path_separators_or_spaces() {
        let command = powershell(r"C:\pulse\src\windows\target\debug\pulse.exe");
        egui::Context::default()
            .run_ui(Default::default(), |ui| {
                for width in [80.0, 220.0, 345.0, 1000.0] {
                    let layout = instruction_layout(ui, &command, width);
                    let rows: Vec<_> = layout.rows.iter().map(|row| row.text()).collect();
                    assert!(rows[0].starts_with(r"& 'C:\"));
                    assert!(rows.iter().any(|line| line.contains("pulse.exe'")));
                    assert!(rows[..rows.len() - 1].iter().all(|line| line.ends_with([' ', '\\'])));
                    assert_eq!(rows.concat(), command);
                    if width == 80.0 {
                        assert!(rows.len() > 1);
                    }
                    if width == 1000.0 {
                        assert_eq!(rows.len(), 1);
                    }
                }
            })
            .textures_delta
            .clear();
    }

    #[test]
    fn keyboard_reaches_enabled_settings_and_skips_disabled_reorder_buttons() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let marks = Marks::load(&ctx);
        let service = StubService::new(Scenario::Typical, Duration::ZERO);
        let mut settings = Settings::new(Pane::Accounts);
        let mut plugs = crate::plug::tests::plugs(&ctx, Vec::new());
        let mut dock = Dock::default();
        let mut render = |pane, mut input: egui::RawInput| {
            settings.pane = pane;
            input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, MINIMUM));
            let mut out = ctx.run_ui(input, |ui| settings.draw(ui, &service, &mut dock, &marks, &mut plugs));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        };
        let mut reached = std::collections::HashSet::new();
        let mut order = Vec::new();
        for pane in OWN_PANES {
            render(pane, Default::default());
            for _ in 0..30 {
                let tree = render(pane, key(egui::Key::Tab, egui::Modifiers::NONE));
                if let Some(label) = focused(&tree) {
                    reached.insert(label.to_owned());
                    order.push(label.to_owned());
                }
            }
        }
        for label in [
            "Claude",
            "Move Claude down",
            "Codex",
            "Move Codex up",
            "Move Codex down",
            "Grok",
            "Move Grok up",
            "Move Grok down",
            "Antigravity",
            "Move Antigravity up",
            "Claude and GPT ring",
            "Accounts",
            "Rings",
            "Show usage rings on desktop",
            "Always on top",
            "Show what’s left",
            PEEK,
            "Rail view",
            "Agent instructions",
            "Copy agent instructions",
            COPY_VERSION,
        ] {
            assert!(reached.contains(label), "missing {label}: {reached:?}");
        }
        #[cfg(windows)]
        assert!(reached.contains("Launch at login"));
        assert!(!reached.contains("Move Claude up") && !reached.contains("Move Antigravity down"));
        let codex = order.iter().position(|s| s == "Move Codex up").unwrap();
        assert_eq!(order[codex..codex + 3], ["Move Codex up", "Move Codex down", "Codex"]);
    }

    #[test]
    fn theme_dropdown_changes_the_theme_and_settings_fit_the_window() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let marks = Marks::load(&ctx);
        let service = StubService::new(Scenario::Typical, Duration::ZERO);
        let mut settings = Settings::new(Pane::Appearance);
        let mut plugs = crate::plug::tests::themed(&ctx, Look::Windows);
        let mut dock = Dock::default();
        let mut render = |events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, MINIMUM)),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| settings.draw(ui, &service, &mut dock, &marks, &mut plugs));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        };
        let find = |tree: &egui::accesskit::TreeUpdate, name: &str| {
            tree.nodes
                .iter()
                .find(|(_, n)| n.label() == Some(name))
                .unwrap_or_else(|| {
                    panic!("missing {name}: {:?}", tree.nodes.iter().filter_map(|(_, n)| n.label()).collect::<Vec<_>>())
                })
                .0
        };
        let mut tree = render(vec![]);
        let action = |id, action| {
            let egui::Event::AccessKitActionRequest(mut request) = click(id) else { unreachable!() };
            request.action = action;
            egui::Event::AccessKitActionRequest(request)
        };
        for label in ["Dark", "Light"] {
            let combo = find(&tree, "Mode");
            render(vec![action(combo, egui::accesskit::Action::Expand)]);
            let open = render(vec![]);
            let option = find(&open, label);
            render(vec![click(option)]);
            tree = render(vec![]);
            let node = &tree.nodes.iter().find(|(id, _)| *id == combo).unwrap().1;
            assert_eq!(node.role(), Role::ComboBox);
            assert_eq!(node.value(), Some(label));
            assert_eq!(focused(&tree), Some("Mode"));
            assert_eq!(ctx.global_style().visuals.dark_mode, label == "Dark");
            for (_, n) in &tree.nodes {
                if matches!(n.role(), Role::Switch | Role::Button | Role::ComboBox | Role::TextInput) {
                    let bounds = n.bounds().unwrap();
                    // The pane scrolls down, never across.
                    assert!(bounds.x0 >= 0.0 && bounds.x1 <= f64::from(MINIMUM.x), "{:?} at {bounds:?}", n.label());
                }
            }
        }
        let combo = find(&tree, "Mode");
        for close in [
            key(egui::Key::Escape, egui::Modifiers::NONE).events,
            vec![action(combo, egui::accesskit::Action::Collapse)],
        ] {
            render(vec![click(combo)]);
            render(vec![]);
            render(close);
            tree = render(vec![]);
            assert_eq!(focused(&tree), Some("Mode"));
            assert_eq!(tree.nodes.iter().find(|(id, _)| *id == combo).unwrap().1.is_expanded(), Some(false));
        }
        render(vec![action(combo, egui::accesskit::Action::Expand)]);
        let open = render(vec![]);
        let chosen = open.nodes.iter().find(|(_, n)| n.role() == Role::Tab && n.label() == Some("Appearance")).unwrap();
        let bounds = chosen.1.bounds().unwrap();
        let pos = pos2(((bounds.x0 + bounds.x1) / 2.0) as f32, ((bounds.y0 + bounds.y1) / 2.0) as f32);
        for pressed in [true, false] {
            render(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        tree = render(vec![]);
        assert_eq!(tree.nodes.iter().find(|(id, _)| *id == combo).unwrap().1.is_expanded(), Some(false));
        assert_eq!(focused(&tree), Some("Appearance"));
    }

    #[test]
    fn the_sidebar_lists_the_panes_there_are_and_the_arrows_choose() {
        use crate::plug::{SlotId, tests::Sample};
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let marks = Marks::load(&ctx);
        let service = StubService::new(Scenario::Typical, Duration::ZERO);
        let mut settings = Settings::new(Pane::Rings);
        let mut plugs = crate::plug::tests::plugs(&ctx, vec![Box::new(Sample::new(SlotId::Battery))]);
        let mut render = |input| {
            let mut out = ctx.run_ui(input, |ui| settings.draw(ui, &service, &mut Dock::default(), &marks, &mut plugs));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        };
        let tree = render(Default::default());
        let mut tabs: Vec<_> = tree.nodes.iter().map(|(_, n)| n).filter(|n| n.role() == Role::Tab).collect();
        tabs.sort_by(|a, b| a.bounds().unwrap().y0.total_cmp(&b.bounds().unwrap().y0));
        let tabs: Vec<_> = tabs.iter().map(|n| n.label()).collect();
        assert_eq!(tabs, ["Accounts", "Rings", "Battery", "Agents"].map(Some));
        render(key(egui::Key::Tab, egui::Modifiers::NONE));
        for (arrow, chosen) in [
            (egui::Key::ArrowDown, "Battery"),
            (egui::Key::ArrowDown, "Agents"),
            (egui::Key::ArrowDown, "Agents"),
            (egui::Key::ArrowUp, "Battery"),
        ] {
            render(key(arrow, egui::Modifiers::NONE));
            let tree = render(Default::default());
            assert_eq!(focused(&tree), Some(chosen));
            let title = tree.nodes.iter().find(|(_, n)| n.role() == Role::Heading && n.level() == Some(1)).unwrap();
            assert_eq!(title.1.label(), Some(chosen));
            let sample = tree.nodes.iter().any(|(_, n)| n.value().or(n.label()) == Some("Sample pane"));
            assert_eq!(sample, chosen == "Battery", "the feature draws its own pane");
        }
    }

    #[test]
    fn classic_switch_changes_its_paint_and_keeps_keyboard_activation() {
        for look in [Look::Classic, Look::Windows] {
            let Palette { toggle_on: accent, toggle_knob: knob, .. } = Palette::of(look, true);
            let ctx = egui::Context::default();
            ctx.set_theme(egui::Theme::Dark);
            ctx.enable_accesskit();
            let mut on = false;
            let mut render = |input| {
                let mut out = ctx.run_ui(input, |ui| {
                    switch(ui, look, "Expand on hover", &mut on, false);
                });
                out.textures_delta.clear();
                out
            };
            render(Default::default());
            render(key(egui::Key::Tab, egui::Modifiers::NONE));
            let out = render(key(egui::Key::Space, egui::Modifiers::NONE));
            let tree = out.platform_output.accesskit_update.unwrap();
            let (_, control) = tree.nodes.iter().find(|(_, n)| n.role() == Role::Switch).unwrap();
            assert_eq!(control.label(), Some("Expand on hover"));
            assert_eq!(control.toggled(), Some(true.into()));
            assert!(out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == accent)));
            assert!(out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Circle(c) if c.fill == knob)));
        }
    }

    #[test]
    fn minimum_width_keeps_wrapped_toggle_text_clear_of_its_switch_and_the_next_row() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let service = StubService::new(Scenario::Typical, Duration::ZERO);
        let marks = Marks::load(&ctx);
        let mut settings = Settings::new(Pane::Rings);
        let mut plugs = crate::plug::tests::plugs(&ctx, Vec::new());
        let mut dock = Dock::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(MINIMUM.x, 1600.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| settings.draw(ui, &service, &mut dock, &marks, &mut plugs));
        out.textures_delta.clear();
        let tree = out.platform_output.accesskit_update.unwrap();
        let control = tree.nodes.iter().map(|(_, n)| n).find(|n| n.role() == Role::Switch && n.label() == Some(PEEK));
        let control = control.unwrap().bounds().unwrap();
        let text = |prefix: &str| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text().starts_with(prefix) => Some(t),
                    _ => None,
                })
                .unwrap()
        };
        let painted = text(PEEK);
        assert!(painted.galley.rows.len() >= 3, "it should wrap");
        let bounds = painted.visual_bounding_rect();
        assert!(f64::from(bounds.right()) <= control.x0, "it overlaps its switch");
        assert!(bounds.bottom() < text("Show what’s left").visual_bounding_rect().top());
        assert!(control.x1 <= f64::from(MINIMUM.x));
    }

    #[test]
    fn the_rails_view_is_chosen_in_the_rings_pane_and_dimmed_with_the_rings_off() {
        use crate::dock::RailView;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let marks = Marks::load(&ctx);
        let service = StubService::new(Scenario::Typical, Duration::ZERO);
        let mut settings = Settings::new(Pane::Rings);
        let mut plugs = crate::plug::tests::plugs(&ctx, Vec::new());
        let mut dock = Dock::default();
        // The menu's node, the choices it lists, and how many rows its caption takes.
        let mut render = |dock: &mut Dock, events| {
            let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(MINIMUM.x, 1600.0)));
            let input = egui::RawInput { screen_rect, events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| settings.draw(ui, &service, dock, &marks, &mut plugs));
            out.textures_delta.clear();
            let rows = crate::palette::tests::painted_shapes(&out).iter().find_map(|s| match s {
                egui::Shape::Text(t) if t.galley.text() == "Or right-click the rail." => Some(t.galley.rows.len()),
                _ => None,
            });
            (out.platform_output.accesskit_update.unwrap().nodes, rows)
        };
        type Nodes = Vec<(egui::accesskit::NodeId, egui::accesskit::Node)>;
        let named = |nodes: &Nodes, name: &str| nodes.iter().find(|(_, n)| n.label() == Some(name)).unwrap().clone();
        for (view, title) in RailView::CHOICES {
            let (menu, _) = named(&render(&mut dock, vec![]).0, "Rail view");
            render(&mut dock, vec![click(menu)]);
            let (open, _) = render(&mut dock, vec![]);
            let y = |(_, title): (_, &str)| named(&open, title).1.bounds().unwrap().y0;
            assert!(RailView::CHOICES.map(y).is_sorted(), "in the Mac's order");
            // The menu's own text can be the same words: the choice is the last of them.
            let choice = open.iter().rfind(|(_, n)| n.role() == Role::Button && n.label() == Some(title)).unwrap().0;
            render(&mut dock, vec![click(choice)]);
            let (nodes, rows) = render(&mut dock, vec![]);
            assert_eq!((dock.view, rows), (view, Some(1)));
            assert_eq!(named(&nodes, "Rail view").1.value(), Some(title));
        }
        dock.show = false;
        assert!(named(&render(&mut dock, vec![]).0, "Rail view").1.is_disabled());
    }

    #[test]
    fn label_and_state_text_both_toggle_without_extra_accessible_controls() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut on = false;
        let mut render = |events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(360.0, 80.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                toggle_row(ui, Look::Windows, "Show rings", "Show usage on the desktop.", &mut on);
            });
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        };
        let mut tree = render(vec![]);
        for (x, expected) in [(25.0, true), (298.0, false)] {
            let pos = pos2(x, 17.0);
            for pressed in [true, false] {
                tree = render(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
            let node = tree.nodes.iter().find(|(_, n)| n.role() == Role::Switch).unwrap();
            assert_eq!(node.1.toggled(), Some(expected.into()));
            assert!(!tree.nodes.iter().any(|(_, n)| matches!(n.value().or(n.label()), Some("On" | "Off"))));
        }
    }

    #[test]
    fn settings_has_an_idle_scroll_thumb_and_keeps_cards_clear_of_its_gutter() {
        let ctx = egui::Context::default();
        Palette::install(&ctx, Look::Windows);
        let group = Palette::of(Look::Windows, ctx.theme() == egui::Theme::Dark).group;
        let service = StubService::new(Scenario::Typical, Duration::ZERO);
        let marks = Marks::load(&ctx);
        const WIDTH: f32 = SIZE.x;
        let mut settings = Settings::new(Pane::Accounts);
        let mut plugs = crate::plug::tests::plugs(&ctx, Vec::new());
        let mut time = 0.0;
        let mut paint = |height, events| {
            time += 1.0;
            let input = egui::RawInput {
                time: Some(time),
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(WIDTH, height))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| settings.draw(ui, &service, &mut Dock::default(), &marks, &mut plugs));
            out.textures_delta.clear();
            let mut cards = Vec::new();
            let mut thumb = None;
            for shape in out.shapes {
                if let egui::Shape::Mesh(mesh) = &shape.shape {
                    let bounds = mesh.calc_bounds();
                    assert!(
                        !(bounds.width() > WIDTH / 2.0
                            && (12.0..=13.0).contains(&bounds.top())
                            && mesh.vertices.iter().any(|v| v.color == CLEAR)),
                        "gradient over the first visible Settings row"
                    );
                }
                if let egui::Shape::Rect(r) = shape.shape {
                    if r.corner_radius == egui::CornerRadius::same(8)
                        && r.stroke.width == 1.0
                        && r.fill == group
                        && r.rect.width() > WIDTH / 2.0
                    {
                        assert!(shape.clip_rect.right() >= r.rect.right());
                        cards.push(r.rect.right());
                    } else if r.rect.right() >= WIDTH - 13.0
                        && r.rect.width() <= 10.0
                        && r.rect.height() > 20.0
                        && r.rect.height() < height - 24.0
                        && r.fill.a() > 0
                    {
                        thumb = Some(r.rect);
                    }
                }
            }
            assert!(!cards.is_empty());
            let right = cards[0];
            assert!(cards.iter().all(|x| (*x - right).abs() < 0.01));
            (right, thumb)
        };
        let (right, none) = paint(1600.0, vec![]);
        assert!(none.is_none());
        for _ in 0..3 {
            paint(240.0, vec![]);
        }
        let (before, idle) = paint(240.0, vec![]);
        let idle = idle.expect("visible overflow thumb before any pointer input");
        assert_eq!(right, before);
        assert!(right < idle.left());
        paint(
            240.0,
            vec![
                egui::Event::PointerMoved(pos2(400.0, 150.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -160.0),
                    modifiers: egui::Modifiers::NONE,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                },
            ],
        );
        let (after, moved) = paint(240.0, vec![]);
        assert_eq!(right, after);
        let moved = moved.unwrap();
        assert!(moved.top() > idle.top() && moved.left() > right);
    }

    #[test]
    fn open_settings_keeps_its_geometry_when_usage_moves_monitors() {
        let ctx = egui::Context::default();
        let monitors = [
            egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 960.0)),
            egui::Rect::from_min_size(pos2(1280.0, 0.0), vec2(960.0, 640.0)),
        ];
        let settings = Settings::new(Pane::Appearance);
        let viewport = |settings: &Settings, monitor| {
            let mut input = egui::RawInput::default();
            input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().outer_rect = Some(monitor);
            let mut builder = None;
            ctx.run_ui(input, |ui| builder = Some(settings.viewport(ui.ctx(), &monitors))).textures_delta.clear();
            builder.unwrap()
        };
        let mut initial = viewport(&settings, monitors[0]);
        assert!(monitors[0].contains(initial.position.unwrap()));
        let (commands, recreate) = initial.patch(viewport(&settings, monitors[1]));
        assert!(commands.is_empty() && !recreate);
        let reopened = viewport(&Settings::new(Pane::Appearance), monitors[1]);
        assert!(reopened.inner_size.unwrap().y < initial.inner_size.unwrap().y);
        // A title bar and the frame take up to 39 points.
        let window =
            egui::Rect::from_min_size(reopened.position.unwrap(), reopened.inner_size.unwrap() + vec2(16.0, 39.0));
        assert!(monitors[1].contains_rect(window), "{window:?}");
    }

    #[test]
    fn settings_reapplies_its_client_minimum_when_crossing_monitors_in_either_direction() {
        let ctx = egui::Context::default();
        let marks = Marks::load(&ctx);
        let service = StubService::new(Scenario::Typical, Duration::ZERO);
        let mut settings = Settings::new(Pane::Appearance);
        let mut plugs = crate::plug::tests::plugs(&ctx, Vec::new());
        let mut dock = Dock::default();
        let settings_id = egui::ViewportId::from_hash_of("settings");
        for (scale, width, reset_limit) in
            [(1.0, 700.0, true), (2.0, 325.0, true), (2.0, 650.0, false), (1.0, 1300.0, true)]
        {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 500.0));
            let mut input = egui::RawInput { viewport_id: settings_id, screen_rect: Some(rect), ..Default::default() };
            let view = input.viewports.entry(settings_id).or_default();
            view.parent = Some(egui::ViewportId::ROOT);
            view.native_pixels_per_point = Some(scale);
            view.inner_rect = Some(rect);
            view.monitor_size = Some(vec2(1600.0, 1000.0));
            let mut out = ctx.run_ui(input, |ui| settings.draw(ui, &service, &mut dock, &marks, &mut plugs));
            out.textures_delta.clear();
            let commands = &out.viewport_output[&settings_id].commands;
            assert_eq!(commands.contains(&egui::ViewportCommand::MinInnerSize(vec2(650.0, 376.0))), reset_limit);
            if width < MINIMUM.x {
                let sizes: Vec<_> = commands
                    .iter()
                    .filter_map(|c| match c {
                        egui::ViewportCommand::InnerSize(size) => Some(size),
                        _ => None,
                    })
                    .collect();
                assert!(!sizes.is_empty() && sizes.iter().all(|s| s.x >= MINIMUM.x && s.y >= MINIMUM.y), "{sizes:?}");
            }
        }
    }

    #[test]
    fn accounts_say_how_they_are_signed_in_as_on_the_mac() {
        use Control::{Label, None as Nothing, Retry};
        let service = StubService::new(Scenario::Typical, Duration::ZERO);
        let report = service.report_all(SystemTime::now());
        let account = |id, health| {
            let p = report.providers.iter().find(|p| p.id == id).unwrap();
            Provider { health, health_message: None, plan: Some("Max".into()), ..p.clone() }
        };
        let (claude, grok) = (ProviderId::Claude, ProviderId::Grok);
        let connect = Control::SignIn(SignIn::Connect);
        let disconnect = Control::SignIn(SignIn::Disconnect);
        for (id, on, health, sign_in, expected) in [
            (ProviderId::Codex, true, Health::NeedsAuth, None, Label("via Codex CLI")),
            (ProviderId::Antigravity, false, Health::Ok, None, Label("via Antigravity CLI")),
            (ProviderId::Antigravity, true, Health::NeedsAuth, None, Retry),
            (ProviderId::Antigravity, true, Health::Stale, None, Retry),
            (ProviderId::Antigravity, false, Health::NeedsAuth, None, Label("via Antigravity CLI")),
            (ProviderId::Antigravity, true, Health::MissingClient, None, Label("via Antigravity CLI")),
            (claude, true, Health::Ok, None, Label("via Claude Code")),
            (claude, true, Health::Stale, None, Label("via Claude Code")),
            (claude, true, Health::Stale, Some(SignIn::Disconnect), disconnect),
            (claude, true, Health::ProviderError, Some(SignIn::Connect), connect),
            (claude, true, Health::NeedsAuth, None, Nothing),
            (grok, true, Health::Ok, None, Label("via Grok CLI")),
            (grok, true, Health::Ok, Some(SignIn::Disconnect), disconnect),
            (grok, false, Health::NoData, Some(SignIn::Connect), connect),
            (grok, true, Health::Stale, Some(SignIn::Disconnect), Retry),
            (grok, false, Health::ProviderError, Some(SignIn::Connect), Nothing),
        ] {
            assert_eq!(Control::of(id, on, Some(&account(id, health)), sign_in), expected, "{id:?} {on} {health:?}");
        }

        let clock = pulse_core::time::FixedClock { offset_secs: 0, hour24: false };
        let mut p = account(claude, Health::Ok);
        p.fetched_at = Some(SystemTime::UNIX_EPOCH + Duration::from_secs((14 * 60 + 14) * 60));
        let say = |on, control, p: &Provider| subtitle(on, control, Some(p), &clock).unwrap();
        assert_eq!(say(true, connect, &p), "Max · updated 2:14 PM");
        assert_eq!(say(false, connect, &p), "Off · Readings start when switched on");
        assert_eq!(say(false, disconnect, &p), "Off");
        p.health_message = Some("Sign in again".into());
        assert_eq!(say(true, connect, &p), "Sign in again");
    }

    #[test]
    fn settings_controls_edit_the_service_and_restore_hidden_pool() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let marks = Marks::load(&ctx);
        let service = StubService::new(Scenario::Typical, Duration::ZERO);
        let id = ProviderId::Antigravity;
        let mut prefs = service.prefs();
        prefs.hidden_pools.push("antigravity.Claude and GPT".to_owned());
        service.set_prefs(prefs);
        let mut settings = Settings::new(Pane::Accounts);
        let mut plugs = crate::plug::tests::plugs(&ctx, Vec::new());
        let mut dock = Dock::default();
        let mut render_pane = |pane, events| {
            settings.pane = pane;
            let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                settings.draw(ui, &service, &mut dock, &marks, &mut plugs)
            });
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        };
        let mut render = |events| render_pane(Pane::Accounts, events);
        let tree = render(vec![]);
        let down = tree.nodes.iter().find(|(_, n)| n.label() == Some("Move Grok down")).unwrap();
        assert_eq!(down.1.description(), None);
        render(vec![click(down.0)]);
        let tree = render(vec![]);
        assert_eq!(focused(&tree), Some("Move Grok up"));
        let find = |label: &str| tree.nodes.iter().find(|(_, n)| n.label() == Some(label)).unwrap().0;
        let pool = find("Claude and GPT ring");
        let switch = &tree.nodes.iter().find(|(id, _)| *id == pool).unwrap().1;
        assert_eq!(switch.role(), Role::Switch);
        assert_eq!(switch.toggled(), Some(egui::accesskit::Toggled::False));
        let updated = render(vec![click(pool)]);
        assert_eq!(
            updated.nodes.iter().find(|(id, _)| *id == pool).unwrap().1.toggled(),
            Some(egui::accesskit::Toggled::True)
        );
        assert!(service.prefs().shows_pool(id, "Claude and GPT"));
        render(vec![click(find("Antigravity"))]);
        assert!(!service.prefs().is_enabled(id));
        let tree = render(vec![]);
        assert!(tree.nodes.iter().any(|(_, n)| n.label() == Some("Antigravity")));
        let tree = render_pane(Pane::Rings, vec![]);
        let topmost = tree.nodes.iter().find(|(_, n)| n.label() == Some("Always on top")).unwrap().0;
        render_pane(Pane::Rings, vec![click(topmost)]);
        assert!(!dock.topmost);
    }
}
