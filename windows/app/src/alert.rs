use crate::{plug::Plugs, ring::Marks};
use eframe::egui;
use pulse_core::{ProviderId, Window};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const BUTTON: f32 = 28.0;
/// Dismiss and the space above it.
const FOOTER: f32 = 16.0 + BUTTON;

#[derive(Default)]
pub struct Alert {
    entries: BTreeMap<(ProviderId, String), Window>,
    shown: Option<Instant>,
    sounded: bool,
    announce_in_usage: bool,
    routed_remaining: Option<bool>,
}

impl Alert {
    fn frame(style: &egui::Style) -> egui::Frame {
        egui::Frame::central_panel(style)
            .corner_radius(26)
            .stroke(crate::palette::panel_edge(&style.visuals))
            .inner_margin(egui::Margin::symmetric(28, 24))
    }

    pub fn merge(&mut self, id: ProviderId, windows: Vec<Window>) {
        for w in windows {
            let key = (id, w.id.clone());
            if self.entries.get(&key) != Some(&w) {
                self.entries.insert(key, w);
                self.routed_remaining = None;
            }
        }
    }

    pub fn is_open(&self) -> bool {
        !self.entries.is_empty()
    }

    /// Each account's title, the number of its fullest window, and a line for each window.
    fn accounts(&self, remaining: bool) -> Vec<(ProviderId, String, String, String)> {
        let mut accounts: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for ((id, _), window) in &self.entries {
            accounts.entry(*id).or_default().push(window);
        }
        let account = |(id, windows): (ProviderId, Vec<&Window>)| {
            let used = |w: &&Window| w.percent_used.unwrap_or_default();
            let fullest = windows.iter().copied().max_by(|a, b| used(a).total_cmp(&used(b))).unwrap();
            let verb = if used(&fullest) >= 100.0 { "hit a limit" } else { "is near a limit" };
            let left = |w: &Window| w.whole_percent(remaining).unwrap_or_default();
            let line = |w: &Window| {
                let reset = w.reset_label.as_ref().map(|reset| format!(" {reset}.")).unwrap_or_default();
                let (n, label) = (left(w), &w.label);
                if remaining { format!("{label} has {n}% left.{reset}") } else { format!("{label} is at {n}%.{reset}") }
            };
            let number = format!("{}%{}", left(fullest), if remaining { " left" } else { "" });
            let lines = windows.iter().map(|w| line(w)).collect::<Vec<_>>().join("\n");
            (id, format!("{} {verb}", id.display_name()), number, lines)
        };
        accounts.into_iter().map(account).collect()
    }

    fn announcement(&self, remaining: bool) -> String {
        let accounts = self.accounts(remaining).into_iter();
        accounts
            .map(|(_, title, _, lines)| format!("{title}. {}", lines.replace('\n', " ")))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Draws the limits and returns their first title.
    fn limits(&self, ui: &mut egui::Ui, marks: &Marks, remaining: bool) -> Option<egui::Id> {
        let mut first = None;
        for (id, title, number, lines) in self.accounts(remaining) {
            if first.is_some() {
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);
            }
            let (icon, _) = ui.allocate_exact_size(egui::Vec2::splat(40.0), egui::Sense::hover());
            marks.paint(ui.painter(), id, None, icon.center(), 40.0, ui.visuals().text_color());
            let title = crate::semibold(ui, egui::RichText::new(title).size(17.0), egui::Sense::hover());
            first.get_or_insert(title.id);
            let red = ui.visuals().error_fg_color;
            ui.label(egui::RichText::new(number).size(44.0).color(red).variation(b"wght", 700.0));
            ui.weak(lines);
        }
        first
    }

    /// The limits and the features' parts, centred, 10 points apart.
    fn contents(&self, ui: &mut egui::Ui, marks: &Marks, remaining: bool, plugs: &mut Plugs) -> Option<egui::Id> {
        ui.spacing_mut().item_spacing.y = 10.0;
        let title = self.limits(ui, marks, remaining);
        plugs.draw_alerts(ui, title.is_some());
        title
    }

    #[cfg(any(windows, test))]
    pub fn route_announcement(&mut self, remaining: bool, usage_foreground: impl FnOnce() -> bool) {
        if self.is_open() && self.routed_remaining != Some(remaining) {
            self.announce_in_usage = usage_foreground();
            self.routed_remaining = Some(remaining);
        }
    }

    #[cfg(any(windows, test))]
    pub fn usage_live_region(&self, ui: &egui::Ui, remaining: bool) {
        ui.ctx().accesskit_node_builder(ui.make_persistent_id("limit announcements"), |node| {
            node.set_role(egui::Role::Alert);
            node.set_live(egui::accesskit::Live::Assertive);
            if self.announce_in_usage && self.is_open() {
                node.set_label(self.announcement(remaining));
            }
        });
    }

    /// The panel's size: 320 points wide, as tall as what it holds.
    pub fn size(
        &self,
        ui: &mut egui::Ui,
        marks: &Marks,
        remaining: bool,
        plugs: &mut Plugs,
        available: egui::Vec2,
    ) -> egui::Vec2 {
        let margin = Self::frame(ui.style()).total_margin().sum();
        let width = available.x.min(320.0);
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2((width - margin.x).max(1.0), available.y));
        let layout = egui::Layout::top_down(egui::Align::Center);
        let mut measure =
            ui.new_child(egui::UiBuilder::new().id_salt("measure alert").max_rect(area).invisible().layout(layout));
        self.contents(&mut measure, marks, remaining, plugs);
        egui::vec2(width, (measure.min_rect().height() + FOOTER + margin.y).ceil()).min(available)
    }

    /// Nothing is left on the panel, so the next alert's button waits its second again.
    pub fn closed(&mut self) {
        self.shown = None;
    }

    fn dismiss_button(&mut self, ui: &mut egui::Ui, label: &str, now: Instant) -> bool {
        let elapsed = self.shown.map_or(Duration::ZERO, |shown| now.saturating_duration_since(shown));
        let wait = Duration::from_secs(1).saturating_sub(elapsed);
        if !wait.is_zero() {
            ui.ctx().request_repaint_after(wait);
        }
        ui.add_enabled(wait.is_zero(), egui::Button::new(label).min_size(egui::vec2(0.0, BUTTON))).clicked()
    }

    fn dismiss(&mut self, ctx: &egui::Context) {
        self.entries.clear();
        self.shown = None;
        self.sounded = false;
        self.routed_remaining = None;
        self.announce_in_usage = false;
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

    pub fn draw(&mut self, ui: &mut egui::Ui, marks: &Marks, remaining: bool, plugs: &mut Plugs) {
        #[cfg(windows)]
        {
            crate::platform::nonactivating("Pulse limit alert");
            self.route_announcement(remaining, crate::platform::usage_foreground);
        }
        self.draw_with(ui, marks, remaining, plugs, Instant::now(), crate::platform::beep);
    }

    #[cfg(test)]
    pub(crate) fn draw_at(&mut self, ui: &mut egui::Ui, remaining: bool, now: Instant, beep: impl FnOnce()) {
        let mut plugs = crate::plug::tests::plugs(ui.ctx(), Vec::new());
        let marks = Marks::load(ui.ctx());
        self.draw_with(ui, &marks, remaining, &mut plugs, now, beep);
    }

    fn draw_with(
        &mut self,
        ui: &mut egui::Ui,
        marks: &Marks,
        remaining: bool,
        plugs: &mut Plugs,
        now: Instant,
        beep: impl FnOnce(),
    ) {
        if self.shown.is_none() {
            self.shown = Some(now);
        }
        // Once for the limits, also under a feature's alert that was there first. That one brings its own sound.
        if self.is_open() && !std::mem::replace(&mut self.sounded, true) {
            beep();
        }
        egui::CentralPanel::default().frame(Self::frame(ui.style())).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical()
                .min_scrolled_height(0.0)
                .max_height((ui.available_height() - FOOTER).max(1.0))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        let Some(title) = self.contents(ui, marks, remaining, plugs) else { return };
                        ui.ctx().accesskit_node_builder(title, |node| {
                            node.set_role(egui::Role::Heading);
                            if !self.announce_in_usage {
                                node.set_live(egui::accesskit::Live::Assertive);
                            }
                            node.set_label(self.announcement(remaining));
                            node.clear_value();
                        });
                    });
                });
            ui.add_space(FOOTER - BUTTON);
            if ui.vertical_centered(|ui| self.dismiss_button(ui, "Dismiss", now)).inner {
                plugs.dismiss_alerts();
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

    #[test]
    fn alert_paints_the_flat_edge_or_classic_rim_for_its_look() {
        use crate::palette::{
            CLEAR, Palette,
            tests::{LOOKS, painted_shapes},
        };
        for (look, dark) in LOOKS {
            let ctx = egui::Context::default();
            ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
            Palette::install(&ctx, look);
            let palette = Palette::of(look, dark);
            let marks = crate::ring::Marks::load(&ctx);
            let report = StubService::new(Scenario::NearLimit, Duration::ZERO).report(std::time::SystemTime::now());
            let mut alert = Alert::default();
            alert.merge(ProviderId::Claude, report.providers[0].windows[..1].to_vec());
            let mut out = ctx.run_ui(Default::default(), |ui| {
                if palette.gloss {
                    crate::classic::panel(ui, 26.0, &marks.gloss, true, None);
                }
                alert.draw_at(ui, false, Instant::now(), || {});
            });
            out.textures_delta.clear();
            let shapes = painted_shapes(&out);
            if palette.gloss {
                assert!(
                    shapes.iter().any(
                        |shape| matches!(shape, egui::Shape::Path(path) if path.closed && path.stroke.width == 1.0)
                    )
                );
                assert!(!shapes.iter().any(|shape| matches!(shape, egui::Shape::Rect(rect) if rect.fill == CLEAR && rect.stroke.width > 0.0 && rect.corner_radius == egui::CornerRadius::same(26))));
            } else {
                let panel = shapes
                    .iter()
                    .find_map(|shape| match shape {
                        egui::Shape::Rect(rect)
                            if rect.fill == palette.surface && rect.corner_radius == egui::CornerRadius::same(26) =>
                        {
                            Some(rect)
                        }
                        _ => None,
                    })
                    .expect("painted alert background");
                assert_eq!(
                    panel.stroke,
                    egui::Stroke::new(1.0, palette.border),
                    "alert edge for {look:?}, dark={dark}"
                );
            }
        }
    }
    use std::time::SystemTime;

    #[test]
    fn window_fits_the_last_line_and_grows_for_merged_or_wrapped_limits() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let service = StubService::new(Scenario::NearLimit, Duration::ZERO);
        let mut window = service.report(SystemTime::now()).providers[0].windows[0].clone();
        window.reset_label = Some("Resets in 25 min".into());
        let mut alert = Alert::default();
        alert.merge(ProviderId::Claude, vec![window.clone()]);
        let available = egui::vec2(1280.0, 800.0);
        let marks = Marks::load(&ctx);
        let check = |alert: &mut Alert, remaining, max_size| {
            let mut size = egui::Vec2::ZERO;
            let mut plugs = crate::plug::tests::plugs(&ctx, Vec::new());
            let mut measure = |ui: &mut egui::Ui| size = alert.size(ui, &marks, remaining, &mut plugs, max_size);
            ctx.run_ui(Default::default(), &mut measure).textures_delta.clear();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| alert.draw_at(ui, remaining, Instant::now(), || {}));
            out.textures_delta.clear();
            let tree = out.platform_output.accesskit_update.unwrap();
            let bottom = tree
                .nodes
                .iter()
                .filter(|(_, n)| n.label() == Some("Dismiss"))
                .filter_map(|(_, n)| n.bounds())
                .map(|r| r.y1 as f32)
                .fold(0.0, f32::max);
            assert!((size.y - bottom - 24.0).abs() <= 1.0 || size.x < 320.0, "{size:?}, Dismiss ends at {bottom}");
            size
        };
        let single = check(&mut alert, false, available);
        assert!(single.x == 320.0 && single.y < 260.0, "{single:?}");
        window.label = "A longer usage window for a second account with a shared weekly limit".into();
        window.reset_label = None;
        alert.merge(ProviderId::Codex, vec![window]);
        let merged = check(&mut alert, true, available);
        assert!(merged.y > single.y && merged.x == 320.0);
        let narrow = check(&mut alert, true, egui::vec2(210.0, 800.0));
        assert!(narrow.y > merged.y && narrow.x <= 210.0);
        assert_eq!(check(&mut alert, true, egui::vec2(210.0, 160.0)).y, 160.0);
    }

    #[test]
    fn the_alert_says_what_the_macs_does() {
        let window = |id: &str, label: &str, used, reset: Option<&str>| {
            let report = StubService::new(Scenario::NearLimit, Duration::ZERO).report(SystemTime::now());
            let window = report.providers[0].windows[0].clone();
            Window {
                id: id.into(),
                label: label.into(),
                percent_used: Some(used),
                reset_label: reset.map(str::to_owned),
                ..window
            }
        };
        let mut alert = Alert::default();
        alert.merge(ProviderId::Claude, vec![window("5h", "Current session", 98.4, Some("Resets in 25 min"))]);
        alert.merge(ProviderId::Codex, vec![window("5h", "5-hour", 100.0, None), window("week", "Weekly", 99.0, None)]);
        let words = |remaining| {
            let accounts = alert.accounts(remaining).into_iter();
            accounts.map(|(_, title, number, lines)| format!("{title} | {number} | {lines}")).collect::<Vec<_>>()
        };
        assert_eq!(
            words(false),
            [
                "Claude is near a limit | 98% | Current session is at 98%. Resets in 25 min.",
                "Codex hit a limit | 100% | 5-hour is at 100%.\nWeekly is at 99%.",
            ]
        );
        assert_eq!(
            words(true),
            [
                "Claude is near a limit | 2% left | Current session has 2% left. Resets in 25 min.",
                "Codex hit a limit | 0% left | 5-hour has 0% left.\nWeekly has 1% left.",
            ]
        );
    }

    #[test]
    fn first_alert_is_announced_by_one_active_provider() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut alert = Alert::default();
        let root = |alert: &Alert| {
            let mut out = ctx.run_ui(Default::default(), |ui| alert.usage_live_region(ui, false));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        };
        let initial = root(&alert);
        let region = initial.nodes.iter().find(|(_, n)| n.role() == egui::Role::Alert).unwrap().0;
        let service = StubService::new(Scenario::NearLimit, Duration::ZERO);
        alert.merge(ProviderId::Claude, service.report(SystemTime::now()).providers[0].windows[..1].to_vec());
        let message = alert.announcement(false);
        let overlay = |alert: &mut Alert| {
            let mut out = ctx.run_ui(Default::default(), |ui| alert.draw_at(ui, false, Instant::now(), || {}));
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        };
        let tree = overlay(&mut alert);
        let mut first = crate::accessibility::FirstLiveRegion::default();
        for (visible, repaint, live) in [(false, false, false), (true, true, false), (true, false, true)] {
            let mut pass = tree.clone();
            assert_eq!(first.prepare(&mut pass, visible), repaint);
            assert_eq!(crate::accessibility::first_announcement(&pass), live.then_some(message.as_str()));
        }
        alert.route_announcement(false, || true);
        assert_eq!(crate::accessibility::first_announcement(&overlay(&mut alert)), None);
        let tree = root(&alert);
        assert_eq!(tree.nodes.iter().find(|(id, _)| *id == region).unwrap().1.label(), Some(message.as_str()));
    }

    #[test]
    fn each_changed_announcement_uses_the_current_foreground_window() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let service = StubService::new(Scenario::NearLimit, Duration::ZERO);
        let mut w = service.report(SystemTime::now()).providers[0].windows[0].clone();
        let mut alert = Alert::default();
        let check = |alert: &mut Alert, remaining, usage_foreground, expected_usage: bool| {
            alert.route_announcement(remaining, || usage_foreground);
            let mut usage = ctx.run_ui(Default::default(), |ui| alert.usage_live_region(ui, remaining));
            let mut overlay = ctx.run_ui(Default::default(), |ui| alert.draw_at(ui, remaining, Instant::now(), || {}));
            usage.textures_delta.clear();
            overlay.textures_delta.clear();
            let message = alert.announcement(remaining);
            for (output, active) in [(usage, expected_usage), (overlay, !expected_usage)] {
                let tree = output.platform_output.accesskit_update.unwrap();
                assert_eq!(crate::accessibility::first_announcement(&tree), active.then_some(message.as_str()));
            }
        };
        w.percent_used = Some(98.0);
        alert.merge(ProviderId::Claude, vec![w.clone()]);
        check(&mut alert, false, true, true);
        check(&mut alert, false, false, true);
        w.percent_used = Some(99.0);
        alert.merge(ProviderId::Claude, vec![w.clone()]);
        check(&mut alert, false, false, false);
        alert.merge(ProviderId::Codex, vec![w]);
        check(&mut alert, false, true, true);
        check(&mut alert, true, false, false);
    }

    #[test]
    fn a_features_alert_shares_the_panel_and_its_dismiss_button() {
        use crate::plug::{SlotId, tests::Sample};
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut plugs =
            crate::plug::tests::plugs(&ctx, vec![Box::new(Sample { alert: true, ..Sample::new(SlotId::Battery) })]);
        let mut alert = Alert::default();
        let start = Instant::now();
        let mut beeps = 0;
        let marks = Marks::load(&ctx);
        let mut draw = |alert: &mut Alert, plugs: &mut Plugs, seconds, events| {
            let mut size = egui::Vec2::ZERO;
            let available = egui::vec2(1280.0, 800.0);
            ctx.run_ui(Default::default(), |ui| size = alert.size(ui, &marks, false, plugs, available))
                .textures_delta
                .clear();
            let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size));
            let mut out = ctx.run_ui(egui::RawInput { screen_rect, events, ..Default::default() }, |ui| {
                alert.draw_with(ui, &marks, false, plugs, start + Duration::from_secs(seconds), || beeps += 1);
            });
            out.textures_delta.clear();
            let texts: Vec<_> = crate::palette::tests::painted_shapes(&out)
                .iter()
                .filter_map(|s| match s {
                    egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.visual_bounding_rect().bottom())),
                    _ => None,
                })
                .collect();
            let bottom = texts.iter().find(|(text, _)| text == "Dismiss").unwrap().1;
            assert!((28.0..=36.0).contains(&(size.y - bottom)), "panel {size:?}, Dismiss ends at {bottom}");
            let button = |(_, n): &&(_, egui::accesskit::Node)| n.label() == Some("Dismiss");
            let tree = out.platform_output.accesskit_update.unwrap();
            (texts.into_iter().map(|(text, _)| text).collect::<Vec<_>>(), tree.nodes.iter().find(button).unwrap().0)
        };
        let (alone, _) = draw(&mut alert, &mut plugs, 0, vec![]);
        assert_eq!(alone, ["Sample alert", "Dismiss"]);
        let report = StubService::new(Scenario::NearLimit, Duration::ZERO).report(SystemTime::now());
        alert.merge(ProviderId::Claude, report.providers[0].windows[..1].to_vec());
        let (both, dismiss) = draw(&mut alert, &mut plugs, 1, vec![]);
        assert!(
            both.iter().any(|t| t == "Claude is near a limit") && both.iter().any(|t| t == "Sample alert"),
            "{both:?}"
        );
        draw(&mut alert, &mut plugs, 2, vec![click(dismiss)]);
        assert!(!alert.is_open() && !plugs.alert_open());
        assert_eq!(beeps, 1, "for the limit that joined, not for the feature's own alert");
    }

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
        let live = egui::accesskit::Live::Assertive;
        let (_, heading) = tree.nodes.iter().find(|(_, n)| n.live() == Some(live)).unwrap();
        assert_eq!(heading.role(), egui::accesskit::Role::Heading);
        assert!(heading.label().unwrap().contains("Claude is near a limit. Current session is at 98%."));
        assert!(heading.label().unwrap().contains(w.reset_label.as_deref().unwrap()));
        assert_eq!(crate::accessibility::first_announcement(&tree), heading.label());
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
        assert!(label.contains("Claude") && label.contains("Codex") && label.contains("at 99%"));
        draw(&mut alert, 1000, vec![]);
        draw(&mut alert, 1010, vec![click(*button)]);
        assert!(!alert.is_open());
        assert_eq!(beeps, 1);
    }
}
