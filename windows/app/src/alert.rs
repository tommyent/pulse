use eframe::egui;
use pulse_core::{ProviderId, Window};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Alert {
    entries: BTreeMap<(ProviderId, String), Window>,
    shown: Option<Instant>,
}

impl Alert {
    pub fn merge(&mut self, id: ProviderId, windows: Vec<Window>) {
        for w in windows {
            self.entries.insert((id, w.id.clone()), w);
        }
    }

    pub fn is_open(&self) -> bool {
        !self.entries.is_empty()
    }

    fn dismiss_button(&mut self, ui: &mut egui::Ui, label: &str, now: Instant) -> bool {
        let elapsed = self.shown.map_or(Duration::ZERO, |shown| now.saturating_duration_since(shown));
        let wait = Duration::from_secs(1).saturating_sub(elapsed);
        if !wait.is_zero() {
            ui.ctx().request_repaint_after(wait);
        }
        ui.add_enabled(wait.is_zero(), egui::Button::new(label)).clicked()
    }

    fn dismiss(&mut self, ctx: &egui::Context) {
        self.entries.clear();
        self.shown = None;
        crate::wake_root(ctx);
    }

    pub fn tray_dismiss(&mut self, ui: &mut egui::Ui) {
        if self.is_open() {
            let names = self.entries.keys().map(|(provider, _)| *provider).collect::<std::collections::BTreeSet<_>>();
            let names = names.into_iter().map(|id| id.display_name()).collect::<Vec<_>>().join(", ");
            if self.dismiss_button(ui, &format!("Dismiss limit alert · {names}"), Instant::now()) {
                self.dismiss(ui.ctx());
            }
        }
    }

    pub fn draw(&mut self, ui: &mut egui::Ui, remaining: bool) {
        #[cfg(windows)]
        crate::platform::nonactivating("Pulse limit alert");
        self.draw_at(ui, remaining, Instant::now(), crate::platform::beep);
    }

    fn draw_at(&mut self, ui: &mut egui::Ui, remaining: bool, now: Instant, beep: impl FnOnce()) {
        if self.shown.is_none() {
            self.shown = Some(now);
            beep();
        }
        egui::CentralPanel::default().show(ui, |ui| {
            let heading = crate::heading(ui, "Usage limit alert");
            let dismiss = self.dismiss_button(ui, "Dismiss", now);
            egui::ScrollArea::vertical().show(ui, |ui| {
                let mut announcement = Vec::new();
                for ((id, _), window) in &self.entries {
                    let percent = window.whole_percent(remaining).unwrap_or_default();
                    let line = format!(
                        "{} · {} · {}",
                        id.display_name(),
                        window.label,
                        if remaining { format!("{percent}% left") } else { format!("{percent}% used") }
                    );
                    ui.strong(&line);
                    announcement.push(line);
                    if let Some(reset) = &window.reset_label {
                        ui.label(reset);
                        announcement.push(reset.clone());
                    }
                }
                ui.ctx().accesskit_node_builder(heading, |node| {
                    node.set_live(egui::accesskit::Live::Assertive);
                    node.set_label(format!("Usage limit alert. {}", announcement.join(". ")));
                });
            });
            if dismiss {
                self.dismiss(ui.ctx());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::click;
    use pulse_core::{Scenario, StubService, UsageService};
    use std::time::SystemTime;

    #[test]
    fn keyboard_can_dismiss_an_armed_alert_from_the_usage_window() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut alert = Alert::default();
        let service = StubService::new(Scenario::NearLimit, Duration::ZERO);
        let window = service.report(SystemTime::now()).providers[0].windows[0].clone();
        alert.merge(ProviderId::Claude, vec![window]);
        let render = |alert: &mut Alert, input| {
            let mut out = ctx.run_ui(input, |ui| alert.tray_dismiss(ui));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        };
        let tree = render(&mut alert, Default::default());
        assert!(tree.nodes.iter().any(|(_, n)| n.label() == Some("Dismiss limit alert · Claude") && n.is_disabled()));
        alert.shown = Some(Instant::now() - Duration::from_secs(2));
        let tree = render(&mut alert, crate::tests::key(egui::Key::Tab, egui::Modifiers::NONE));
        assert_eq!(crate::tests::focused(&tree), Some("Dismiss limit alert · Claude"));
        render(&mut alert, crate::tests::key(egui::Key::Enter, egui::Modifiers::NONE));
        assert!(!alert.is_open());
    }

    #[test]
    fn successive_steps_merge_and_announce_without_rearming_or_repeating_sound() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let service = StubService::new(Scenario::NearLimit, Duration::ZERO);
        let mut w = service.report(SystemTime::now()).providers[0].windows[0].clone();
        let mut alert = Alert::default();
        let mut beeps = 0;
        let start = Instant::now();
        let mut draw = |alert: &mut Alert, elapsed, events| {
            let input = egui::RawInput { events, ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| {
                alert.draw_at(ui, false, start + Duration::from_millis(elapsed), || beeps += 1);
            });
            output.textures_delta.clear();
            output.platform_output.accesskit_update.unwrap()
        };
        w.percent_used = Some(98.0);
        alert.merge(ProviderId::Claude, vec![w.clone()]);
        let tree = draw(&mut alert, 0, vec![]);
        let baseline = crate::accessibility::before_first_announcement(&tree).expect("first alert is live");
        let live = egui::accesskit::Live::Assertive;
        let (id, heading) = tree.nodes.iter().find(|(_, n)| n.live() == Some(live)).unwrap();
        assert_eq!(heading.role(), egui::accesskit::Role::Heading);
        assert!(heading.label().unwrap().contains("Claude · Current session · 98% used"));
        assert!(heading.label().unwrap().contains(w.reset_label.as_deref().unwrap()));
        let (_, quiet) = baseline.nodes.iter().find(|(node, _)| node == id).unwrap();
        assert_eq!(quiet.label(), heading.label());
        assert_eq!(quiet.live(), Some(egui::accesskit::Live::Off));
        assert!(crate::accessibility::before_first_announcement(&baseline).is_none());
        let (button, node) = tree.nodes.iter().find(|(_, n)| n.label() == Some("Dismiss")).unwrap();
        assert!(node.is_disabled());
        w.percent_used = Some(99.0);
        alert.merge(ProviderId::Claude, vec![w.clone()]);
        alert.merge(ProviderId::Codex, vec![w]);
        let tree = draw(&mut alert, 999, vec![click(*button)]);
        assert!(alert.is_open());
        assert_eq!(alert.entries.len(), 2);
        let (_, live) = tree.nodes.iter().find(|(_, n)| n.live() == Some(egui::accesskit::Live::Assertive)).unwrap();
        let label = live.label().unwrap();
        assert!(label.contains("Claude") && label.contains("Codex") && label.contains("99% used"));
        draw(&mut alert, 1000, vec![]);
        draw(&mut alert, 1010, vec![click(*button)]);
        assert!(!alert.is_open());
        assert_eq!(beeps, 1);
    }
}
