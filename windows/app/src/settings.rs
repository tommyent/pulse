use crate::{dock::Dock, platform};
use eframe::egui::{self, ThemePreference};
use pulse_core::UsageService;
use std::time::SystemTime;

pub struct Settings {
    #[cfg(windows)]
    login: bool,
    message: String,
}

impl Settings {
    pub fn new() -> Self {
        Self {
            #[cfg(windows)]
            login: platform::launch_enabled(),
            message: String::new(),
        }
    }

    pub fn draw(&mut self, ui: &mut egui::Ui, service: &dyn UsageService, dock: &mut Dock) {
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| self.controls(ui, service, dock));
        });
    }

    fn controls(&mut self, ui: &mut egui::Ui, service: &dyn UsageService, dock: &mut Dock) {
        ui.heading("Accounts");
        let mut prefs = service.prefs();
        let before = prefs.clone();
        let report = service.report_all(SystemTime::now());
        for (i, id) in before.order.iter().copied().enumerate() {
            ui.push_id(id, |ui| {
                ui.horizontal(|ui| {
                    let mut enabled = prefs.is_enabled(id);
                    if ui.checkbox(&mut enabled, id.display_name()).changed() {
                        prefs.enabled.retain(|&p| p != id);
                        if enabled {
                            prefs.enabled.push(id);
                        }
                    }
                    if ui.add_enabled(i > 0, egui::Button::new("Move up")).clicked() {
                        prefs.order.swap(i, i - 1);
                    }
                    if ui.add_enabled(i + 1 < before.order.len(), egui::Button::new("Move down")).clicked() {
                        prefs.order.swap(i, i + 1);
                    }
                });
                if let Some(p) = report.providers.iter().find(|p| p.id == id) {
                    let mut pools = Vec::new();
                    for name in p.windows.iter().filter_map(|w| w.pool.as_deref()) {
                        if !pools.contains(&name) {
                            pools.push(name);
                        }
                    }
                    for name in pools.into_iter().skip(1) {
                        let key = format!("{}.{name}", id.key());
                        let mut show = prefs.shows_pool(id, name);
                        if ui.checkbox(&mut show, format!("Show {name} ring")).changed() {
                            prefs.hidden_pools.retain(|pool| pool != &key);
                            if !show {
                                prefs.hidden_pools.push(key);
                            }
                        }
                    }
                }
            });
        }
        if prefs != before {
            service.set_prefs(prefs);
            crate::wake_root(ui.ctx());
            ui.ctx().request_repaint_of(crate::rail::id());
        }
        ui.separator();
        ui.heading("Rings");
        ui.checkbox(&mut dock.show, "Show usage rings on desktop");
        ui.checkbox(&mut dock.topmost, "Always on top");
        ui.checkbox(&mut dock.remaining, "Show what’s left");
        ui.checkbox(&mut dock.peek, "Peek when the pointer rests on minimized rings");
        ui.separator();
        ui.heading("Appearance");
        ui.horizontal(|ui| {
            for (value, label) in
                [(ThemePreference::System, "Auto"), (ThemePreference::Light, "Light"), (ThemePreference::Dark, "Dark")]
            {
                if ui.selectable_value(&mut dock.theme, value, label).changed() {
                    ui.ctx().set_theme(value);
                }
            }
        });
        #[cfg(windows)]
        if ui.checkbox(&mut self.login, "Launch at login").changed() {
            if let Err(e) = platform::launch_at_login(self.login) {
                self.message = format!("Couldn’t change launch at login: {e}");
            }
            self.login = platform::launch_enabled();
        }
        ui.separator();
        ui.heading("Usage command");
        #[cfg(windows)]
        let command = std::env::current_exe().map(|exe| powershell(&exe.with_file_name("pulse.exe").to_string_lossy()));
        #[cfg(not(windows))]
        let command = Ok::<_, std::io::Error>(powershell(r".\pulse.exe"));
        match command {
            Ok(command) => {
                ui.label("PowerShell");
                ui.monospace(&command);
                if ui.button("Copy agent instructions").clicked() {
                    self.copy(&format!("- Pulse reports plan usage for Claude, Codex, Grok and Antigravity: percent used, reset times, forecasts and sign-in health.\n  Run {command} in PowerShell (add --json for data).\n  Ask the user how they want it used before acting on what it reports."));
                }
            }
            Err(e) => {
                ui.label(format!("Couldn’t locate pulse.exe: {e}"));
            }
        }
        ui.separator();
        let version = concat!("Pulse ", env!("CARGO_PKG_VERSION"));
        ui.horizontal(|ui| {
            ui.label(version);
            if ui.button("Copy version").clicked() {
                self.copy(version);
            }
        });
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
    }

    fn copy(&mut self, text: &str) {
        self.message = platform::copy_text(text).map_or_else(|e| format!("Copy failed: {e}"), |()| "Copied".into());
    }
}

fn powershell(path: &str) -> String {
    format!("& '{}' usage", path.replace('\'', "''"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::click;
    use pulse_core::{ProviderId, Scenario, StubService};
    use std::time::Duration;

    #[test]
    fn command_quotes_windows_paths() {
        assert_eq!(powershell(r"C:\User's Apps\pulse.exe"), r"& 'C:\User''s Apps\pulse.exe' usage");
    }

    #[test]
    fn settings_controls_edit_the_service_and_restore_hidden_pool() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let service = StubService::new(Scenario::Typical, Duration::ZERO);
        let id = ProviderId::Antigravity;
        let mut prefs = service.prefs();
        prefs.hidden_pools.push("antigravity.Claude and GPT".to_owned());
        service.set_prefs(prefs);
        let mut settings = Settings {
            #[cfg(windows)]
            login: false,
            message: String::new(),
        };
        let mut dock = Dock::default();
        let mut render = |events| {
            let mut out = ctx
                .run_ui(egui::RawInput { events, ..Default::default() }, |ui| settings.draw(ui, &service, &mut dock));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        };
        let tree = render(vec![]);
        let find = |label: &str| tree.nodes.iter().find(|(_, n)| n.label() == Some(label)).unwrap().0;
        render(vec![click(find("Show Claude and GPT ring"))]);
        assert!(service.prefs().shows_pool(id, "Claude and GPT"));
        render(vec![click(find("Antigravity"))]);
        assert!(!service.prefs().is_enabled(id));
        let tree = render(vec![]);
        assert!(tree.nodes.iter().any(|(_, n)| n.label() == Some("Antigravity")));
        render(vec![click(find("Always on top"))]);
        assert!(!dock.topmost);
    }
}
