use crate::{dock::Dock, platform, ring::Marks};
use eframe::egui::{
    self, Align, Color32, Frame, Layout, Margin, RichText, Role, Stroke, ThemePreference, Ui, pos2, vec2,
};
use pulse_core::{ProviderId, UsageService};
use std::time::SystemTime;

pub const WIDTH: f32 = 480.0;

pub struct Settings {
    #[cfg(windows)]
    login: bool,
    message: String,
    fitted_content: Option<f32>,
}

fn section(ui: &mut Ui, title: &str, contents: impl FnOnce(&mut Ui)) {
    ui.add_space(8.0);
    let header = ui.label(RichText::new(title).size(14.0).strong());
    ui.ctx().accesskit_node_builder(header.id, |n| {
        n.set_role(Role::Heading);
        n.set_level(2);
        n.set_label(title);
        n.clear_value();
    });
    ui.add_space(4.0);
    let dark = ui.visuals().dark_mode;
    Frame::new()
        .inner_margin(Margin::symmetric(12, 4))
        .corner_radius(8)
        .fill(if dark { Color32::from_gray(48) } else { Color32::WHITE })
        .stroke(Stroke::new(1.0, Color32::from_gray(if dark { 65 } else { 218 })))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            contents(ui);
        });
}

fn row(ui: &mut Ui, height: f32, contents: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), height), Layout::left_to_right(Align::Center), contents);
}

fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, ui.visuals().widgets.noninteractive.bg_stroke);
}

fn caption(ui: &mut Ui, text: &str) {
    let ink = Color32::from_gray(if ui.visuals().dark_mode { 188 } else { 96 });
    ui.label(RichText::new(text).size(12.0).color(ink));
}

fn switch(ui: &mut Ui, label: &str, value: &mut bool) -> bool {
    let (rect, mut response) = ui.allocate_exact_size(vec2(44.0, 28.0), egui::Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(Role::Switch, ui.is_enabled(), *value, label));
    let dark = ui.visuals().dark_mode;
    let accent = if dark { Color32::from_rgb(107, 196, 243) } else { Color32::from_rgb(0, 95, 184) };
    let ink = if dark { Color32::from_gray(210) } else { Color32::from_gray(93) };
    let track = egui::Rect::from_center_size(rect.center(), vec2(40.0, 20.0));
    ui.painter().rect(
        track,
        10,
        if *value { accent } else { Color32::TRANSPARENT },
        Stroke::new(1.0, if *value { accent } else { ink }),
        egui::StrokeKind::Inside,
    );
    let x = if *value { track.right() - 10.0 } else { track.left() + 10.0 };
    ui.painter().circle_filled(
        pos2(x, track.center().y),
        if response.hovered() { 7.0 } else { 6.0 },
        if *value { if dark { Color32::from_gray(26) } else { Color32::WHITE } } else { ink },
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            track.expand(3.0),
            12,
            Stroke::new(2.0, ui.visuals().strong_text_color()),
            egui::StrokeKind::Outside,
        );
    }
    ui.label(if *value { "On" } else { "Off" });
    response.changed()
}

fn toggle_row(ui: &mut Ui, label: &str, description: &str, value: &mut bool) -> bool {
    let mut changed = false;
    row(ui, if description.is_empty() { 32.0 } else { 44.0 }, |ui| {
        if description.is_empty() {
            ui.label(label);
        } else {
            ui.vertical(|ui| {
                ui.label(label);
                caption(ui, description);
            });
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| changed = switch(ui, label, value));
    });
    changed
}

fn move_button(ui: &mut Ui, id: ProviderId, up: bool, enabled: bool) -> bool {
    let name = format!("Move {} {}", id.display_name(), if up { "up" } else { "down" });
    let button = ui.add_enabled(enabled, egui::Button::new("").min_size(vec2(28.0, 28.0)).frame_when_inactive(false));
    let c = button.rect.center();
    let d = if up { 1.0 } else { -1.0 };
    let ink = if enabled { ui.visuals().text_color() } else { ui.visuals().weak_text_color().gamma_multiply(0.45) };
    ui.painter()
        .line(vec![c + vec2(-4.0, 2.0 * d), c - vec2(0.0, 2.0 * d), c + vec2(4.0, 2.0 * d)], Stroke::new(1.5, ink));
    ui.ctx().accesskit_node_builder(button.id, |n| n.set_label(name.clone()));
    let button = button.on_hover_text(name);
    if button.clicked() {
        button.request_focus();
    }
    button.clicked()
}

impl Settings {
    pub fn new() -> Self {
        Self {
            #[cfg(windows)]
            login: platform::launch_enabled(),
            message: String::new(),
            fitted_content: None,
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, service: &dyn UsageService, dock: &mut Dock, marks: &Marks) {
        let bg = if ui.visuals().dark_mode { Color32::from_gray(32) } else { Color32::from_rgb(245, 245, 245) };
        let panel = Frame::new().inner_margin(12).fill(bg);
        egui::CentralPanel::default().frame(panel).show(ui, |ui| {
            ui.style_mut().text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
            if ui.visuals().dark_mode {
                let visuals = ui.visuals_mut();
                visuals.widgets.noninteractive.fg_stroke.color = Color32::from_gray(236);
                visuals.widgets.inactive.weak_bg_fill = Color32::from_gray(71);
                visuals.widgets.inactive.bg_fill = Color32::from_gray(71);
                visuals.widgets.hovered.weak_bg_fill = Color32::from_gray(84);
                visuals.widgets.hovered.bg_fill = Color32::from_gray(84);
            }
            let content = egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                self.controls(ui, service, dock, marks);
                crate::scroll_to_keyboard_focus(ui);
            });
            if let Some(monitor) = ui.input(|i| i.viewport().monitor_size) {
                let height = (content.content_size.y.ceil() + 24.0).min((monitor.y - 80.0).max(240.0));
                if self.fitted_content != Some(height) {
                    self.fitted_content = Some(height);
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(
                        ui.ctx().content_rect().width(),
                        height,
                    )));
                }
            }
        });
    }

    fn controls(&mut self, ui: &mut Ui, service: &dyn UsageService, dock: &mut Dock, marks: &Marks) {
        let title = ui.label(RichText::new("Settings").size(28.0).strong());
        ui.ctx().accesskit_node_builder(title.id, |n| {
            n.set_role(Role::Heading);
            n.set_level(1);
            n.set_label("Settings");
            n.clear_value();
        });
        let mut prefs = service.prefs();
        let before = prefs.clone();
        let report = service.report_all(SystemTime::now());
        section(ui, "Accounts", |ui| {
            for (i, id) in before.order.iter().copied().enumerate() {
                ui.push_id(id, |ui| {
                    if i > 0 {
                        divider(ui);
                    }
                    row(ui, 32.0, |ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), egui::Sense::hover());
                        marks.paint(ui.painter(), id, None, rect.center(), 20.0, ui.visuals().text_color());
                        ui.label(id.display_name());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mut enabled = prefs.is_enabled(id);
                            if switch(ui, id.display_name(), &mut enabled) {
                                prefs.enabled.retain(|&p| p != id);
                                if enabled {
                                    prefs.enabled.push(id);
                                }
                            }
                            if move_button(ui, id, false, i + 1 < before.order.len()) {
                                prefs.order.swap(i, i + 1);
                            }
                            if move_button(ui, id, true, i > 0) {
                                prefs.order.swap(i, i - 1);
                            }
                        });
                    });
                    if let Some(p) = report.providers.iter().find(|p| p.id == id) {
                        let mut pools = Vec::new();
                        for name in p.windows.iter().filter_map(|w| w.pool.as_deref()) {
                            if !pools.contains(&name) {
                                pools.push(name);
                            }
                        }
                        for name in pools.into_iter().skip(1) {
                            let mut show = prefs.shows_pool(id, name);
                            divider(ui);
                            let label = format!("{name} as a separate ring");
                            let changed = Frame::NONE
                                .inner_margin(Margin { left: 44, ..Default::default() })
                                .show(ui, |ui| toggle_row(ui, &label, "", &mut show))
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
        if prefs != before {
            service.set_prefs(prefs);
            crate::wake_root(ui.ctx());
            ui.ctx().request_repaint_of(crate::rail::id());
        }
        section(ui, "Desktop rings", |ui| {
            toggle_row(ui, "Show desktop rings", "", &mut dock.show);
            divider(ui);
            toggle_row(ui, "Always on top", "", &mut dock.topmost);
            divider(ui);
            toggle_row(ui, "Show remaining usage", "Display the percentage left in each limit.", &mut dock.remaining);
            divider(ui);
            toggle_row(ui, "Expand on hover", "Rest the pointer on minimized rings to open them.", &mut dock.peek);
        });
        section(ui, "Appearance", |ui| {
            row(ui, 36.0, |ui| {
                ui.label("App theme");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let themes = [
                        (ThemePreference::System, "Auto"),
                        (ThemePreference::Light, "Light"),
                        (ThemePreference::Dark, "Dark"),
                    ];
                    let value = themes.iter().find(|(theme, _)| *theme == dock.theme).unwrap().1;
                    let combo =
                        egui::ComboBox::from_id_salt("theme").width(104.0).selected_text(value).show_ui(ui, |ui| {
                            for (theme, label) in themes {
                                if ui.selectable_value(&mut dock.theme, theme, label).clicked() {
                                    ui.ctx().set_theme(theme);
                                    ui.close();
                                }
                            }
                        });
                    ui.ctx().accesskit_node_builder(combo.response.id, |n| {
                        n.set_label("App theme");
                        n.set_expanded(combo.inner.is_some());
                    });
                });
            });
        });
        #[cfg(windows)]
        section(ui, "Startup", |ui| {
            if toggle_row(ui, "Launch at login", "", &mut self.login) && crate::preview::Preview::requested().is_none()
            {
                if let Err(e) = platform::launch_at_login(self.login) {
                    self.message = format!("Couldn’t change launch at login: {e}");
                }
                self.login = platform::launch_enabled();
            }
        });
        section(ui, "Usage command", |ui| {
            #[cfg(windows)]
            let command =
                std::env::current_exe().map(|exe| powershell(&exe.with_file_name("pulse.exe").to_string_lossy()));
            #[cfg(not(windows))]
            let command = Ok::<_, std::io::Error>(powershell(if crate::preview::Preview::requested().is_some() {
                r"C:\pulse\src\windows\target\debug\pulse.exe"
            } else {
                r".\pulse.exe"
            }));
            match command {
                Ok(command) => {
                    ui.add_space(4.0);
                    row(ui, 32.0, |ui| command_row(ui, &command, |text| self.copy(text)));
                    row(ui, 28.0, |ui| {
                        if ui.button("Copy agent instructions").clicked() {
                            self.copy(&format!("- Pulse reports plan usage for Claude, Codex, Grok and Antigravity: percent used, reset times, forecasts and sign-in health.\n  Run {command} in PowerShell (add --json for data).\n  Ask the user how they want it used before acting on what it reports."));
                        }
                    });
                }
                Err(e) => {
                    ui.label(format!("Couldn’t locate pulse.exe: {e}"));
                }
            }
        });
        section(ui, "About", |ui| {
            row(ui, 32.0, |ui| {
                let version = concat!("Pulse ", env!("CARGO_PKG_VERSION"));
                ui.label(version);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Copy version").clicked() {
                        self.copy(version);
                    }
                });
            });
        });
        if !self.message.is_empty() {
            let status = ui.label(&self.message);
            ui.ctx().accesskit_node_builder(status.id, |node| node.set_live(egui::accesskit::Live::Polite));
        }
    }

    fn copy(&mut self, text: &str) {
        self.message = platform::copy_text(text).map_or_else(|e| format!("Copy failed: {e}"), |()| "Copied".into());
    }
}

fn powershell(path: &str) -> String {
    format!("& '{}' usage", path.replace('\'', "''"))
}

fn command_row(ui: &mut Ui, command: &str, copy_text: impl FnOnce(&str)) {
    let mut text = command;
    let field = ui.add(
        egui::TextEdit::multiline(&mut text)
            .desired_rows(1)
            .font(egui::TextStyle::Monospace)
            .margin(Margin::symmetric(0, 4))
            .desired_width((ui.available_width() - 80.0).max(80.0)),
    );
    ui.ctx().accesskit_node_builder(field.id, |n| {
        n.set_label("PowerShell usage command");
        n.set_read_only();
    });
    let copy = ui.button("Copy");
    ui.ctx().accesskit_node_builder(copy.id, |n| n.set_label("Copy usage command"));
    if copy.on_hover_text("Copy PowerShell command").clicked() {
        copy_text(command);
    }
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
    fn long_command_wraps_before_copy_and_copies_in_full() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let command = powershell(r"C:\User's Apps\Windows Edition\LongUnbrokenDirectoryNameForWrapping\pulse.exe");
        let mut copied = String::new();
        let mut render = |events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(330.0, 200.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx
                .run_ui(input, |ui| row(ui, 32.0, |ui| command_row(ui, &command, |value| copied = value.to_owned())));
            out.textures_delta.clear();
            out
        };
        let out = render(vec![]);
        let tree = out.platform_output.accesskit_update.unwrap();
        let (id, copy) = tree.nodes.iter().find(|(_, n)| n.label() == Some("Copy usage command")).unwrap();
        let galley = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == command => Some(t),
                _ => None,
            })
            .unwrap();
        assert!(galley.galley.rows.len() > 1);
        assert!(f64::from(galley.visual_bounding_rect().right()) < copy.bounds().unwrap().x0);
        render(vec![click(*id)]);
        assert_eq!(copied, command);
    }

    #[test]
    fn keyboard_reaches_enabled_settings_and_skips_disabled_reorder_buttons() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let marks = Marks::load(&ctx);
        let service = StubService::new(Scenario::Typical, Duration::ZERO);
        let mut settings = Settings {
            #[cfg(windows)]
            login: false,
            message: String::new(),
            fitted_content: None,
        };
        let mut dock = Dock::default();
        let mut render = |mut input: egui::RawInput| {
            input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(410.0, 320.0)));
            let mut out = ctx.run_ui(input, |ui| settings.draw(ui, &service, &mut dock, &marks));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        };
        render(Default::default());
        let mut reached = std::collections::HashSet::new();
        for _ in 0..100 {
            let tree = render(key(egui::Key::Tab, egui::Modifiers::NONE));
            if let Some(label) = focused(&tree) {
                reached.insert(label.to_owned());
                if label == "Copy version" {
                    break;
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
            "Claude and GPT as a separate ring",
            "Show desktop rings",
            "Always on top",
            "Show remaining usage",
            "Expand on hover",
            "App theme",
            "PowerShell usage command",
            "Copy usage command",
            "Copy agent instructions",
            "Copy version",
        ] {
            assert!(reached.contains(label), "missing {label}: {reached:?}");
        }
        #[cfg(windows)]
        assert!(reached.contains("Launch at login"));
        assert!(!reached.contains("Move Claude up") && !reached.contains("Move Antigravity down"));
    }

    #[test]
    fn theme_dropdown_changes_the_theme_and_settings_fit_the_window() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let marks = Marks::load(&ctx);
        let service = StubService::new(Scenario::Typical, Duration::ZERO);
        let mut settings = Settings::new();
        let mut dock = Dock::default();
        let mut render = |events| {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(380.0, 1000.0))),
                events,
                ..Default::default()
            };
            input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().monitor_size = Some(vec2(1280.0, 1080.0));
            let mut out = ctx.run_ui(input, |ui| settings.draw(ui, &service, &mut dock, &marks));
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
        for label in ["Dark", "Light"] {
            let combo = find(&tree, "App theme");
            render(vec![click(combo)]);
            let open = render(vec![]);
            let option = find(&open, label);
            render(vec![click(option)]);
            tree = render(vec![]);
            let node = &tree.nodes.iter().find(|(id, _)| *id == combo).unwrap().1;
            assert_eq!(node.role(), Role::ComboBox);
            assert_eq!(node.value(), Some(label));
            assert_eq!(ctx.global_style().visuals.dark_mode, label == "Dark");
            for (_, n) in &tree.nodes {
                if matches!(n.role(), Role::Switch | Role::Button | Role::ComboBox | Role::TextInput) {
                    let bounds = n.bounds().unwrap();
                    assert!(bounds.x0 >= 0.0 && bounds.x1 <= 380.0, "{:?} at {bounds:?}", n.label());
                }
            }
        }
        let version = &tree.nodes.iter().find(|(_, n)| n.label() == Some("Copy version")).unwrap().1;
        let bottom = version.bounds().unwrap().y1 as f32;
        let height = settings.fitted_content.unwrap();
        assert!(height >= bottom && height - bottom < 48.0, "content ends at {bottom}, window height {height}");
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
        let mut settings = Settings {
            #[cfg(windows)]
            login: false,
            message: String::new(),
            fitted_content: None,
        };
        let mut dock = Dock::default();
        let mut render = |events| {
            let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                settings.draw(ui, &service, &mut dock, &marks)
            });
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        };
        let tree = render(vec![]);
        let find = |label: &str| tree.nodes.iter().find(|(_, n)| n.label() == Some(label)).unwrap().0;
        let pool = find("Claude and GPT as a separate ring");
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
        render(vec![click(find("Always on top"))]);
        assert!(!dock.topmost);
    }
}
