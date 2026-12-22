use crate::plug::Plugs;
use eframe::egui;
use pulse_core::{ProviderId, Window};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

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
            .inner_margin(egui::Margin::symmetric(18, 14))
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

    fn lines(&self, remaining: bool) -> impl Iterator<Item = (String, String, Option<&str>)> {
        self.entries.iter().map(move |((id, _), window)| {
            let percent = window.whole_percent(remaining).unwrap_or_default();
            let unit = if remaining { "left" } else { "used" };
            (
                format!("{} · {} · ", id.display_name(), window.label),
                format!("{percent}% {unit}"),
                window.reset_label.as_deref(),
            )
        })
    }

    fn announcement(&self, remaining: bool) -> String {
        let mut text = String::from("Usage limit alert");
        for (label, reading, reset) in self.lines(remaining) {
            text.push_str(". ");
            text.push_str(&label);
            text.push_str(&reading);
            if let Some(reset) = reset {
                text.push_str(". ");
                text.push_str(reset);
            }
        }
        text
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

    pub fn size(&self, ui: &egui::Ui, remaining: bool, available: egui::Vec2) -> egui::Vec2 {
        let margin = Self::frame(ui.style()).total_margin().sum();
        let wrap_width = (available.x.min(360.0) - margin.x).max(1.0);
        let measure = |text: egui::RichText, style| {
            egui::WidgetText::from(text).into_galley(ui, Some(egui::TextWrapMode::Wrap), wrap_width, style).size()
        };
        let heading = measure(
            egui::RichText::new("Usage limit alert").heading().variation(b"wght", 600.0),
            egui::TextStyle::Heading,
        );
        let spacing = ui.spacing();
        let button = (measure("Dismiss".into(), egui::TextStyle::Button) + 2.0 * spacing.button_padding)
            .max(spacing.interact_size);
        let mut width = heading.x.max(button.x);
        let mut height = heading.y + 2.0 * spacing.item_spacing.y + 8.0 + button.y;
        for (label, reading, reset) in self.lines(remaining) {
            for line in std::iter::once(label + &reading).chain(reset.map(str::to_owned)) {
                let size = measure(line.into(), egui::TextStyle::Body);
                width = width.max(size.x);
                height += spacing.item_spacing.y + size.y;
            }
        }
        (egui::vec2(width.ceil(), height.ceil()) + margin).min(available)
    }

    /// The panel's size with the features' parts under the limits.
    pub fn size_with(
        &self,
        ui: &mut egui::Ui,
        remaining: bool,
        plugs: &mut Plugs,
        available: egui::Vec2,
    ) -> egui::Vec2 {
        let limits = self.size(ui, remaining, available);
        if !plugs.alert_open() {
            return limits;
        }
        let margin = Self::frame(ui.style()).total_margin().sum();
        let width = available.x.min(360.0);
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2((width - margin.x).max(1.0), available.y));
        let layout = egui::Layout::top_down(egui::Align::Min);
        let mut measure =
            ui.new_child(egui::UiBuilder::new().id_salt("measure alert").max_rect(area).invisible().layout(layout));
        plugs.draw_alerts(&mut measure, self.is_open());
        let mut height = measure.min_rect().height() + ui.spacing().item_spacing.y;
        if self.is_open() {
            height += limits.y;
        } else {
            height += ui.spacing().interact_size.y + ui.spacing().item_spacing.y + 8.0 + margin.y;
        }
        egui::vec2(width, height.ceil()).min(available)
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
        ui.add_enabled(wait.is_zero(), egui::Button::new(label)).clicked()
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

    pub fn draw(&mut self, ui: &mut egui::Ui, remaining: bool, plugs: &mut Plugs) {
        #[cfg(windows)]
        {
            crate::platform::nonactivating("Pulse limit alert");
            self.route_announcement(remaining, crate::platform::usage_foreground);
        }
        self.draw_with(ui, remaining, plugs, Instant::now(), crate::platform::beep);
    }

    #[cfg(test)]
    pub(crate) fn draw_at(&mut self, ui: &mut egui::Ui, remaining: bool, now: Instant, beep: impl FnOnce()) {
        let mut plugs = crate::plug::tests::plugs(ui.ctx(), Vec::new());
        self.draw_with(ui, remaining, &mut plugs, now, beep);
    }

    fn draw_with(&mut self, ui: &mut egui::Ui, remaining: bool, plugs: &mut Plugs, now: Instant, beep: impl FnOnce()) {
        if self.shown.is_none() {
            self.shown = Some(now);
        }
        // Once for the limits, also under a feature's alert that was there first. That one brings its own sound.
        if self.is_open() && !std::mem::replace(&mut self.sounded, true) {
            beep();
        }
        egui::CentralPanel::default().frame(Self::frame(ui.style())).show(ui, |ui| {
            let heading = self.is_open().then(|| crate::heading(ui, "Usage limit alert"));
            ui.add_space(4.0);
            let footer = ui.spacing().interact_size.y + ui.spacing().item_spacing.y + 4.0;
            egui::ScrollArea::vertical()
                .min_scrolled_height(0.0)
                .max_height((ui.available_height() - footer).max(1.0))
                .show(ui, |ui| {
                    for (label, reading, reset) in self.lines(remaining) {
                        let mut line = egui::text::LayoutJob::default();
                        let font = egui::TextStyle::Body.resolve(ui.style());
                        line.append(&label, 0.0, egui::TextFormat::simple(font.clone(), ui.visuals().text_color()));
                        line.append(&reading, 0.0, egui::TextFormat::simple(font, ui.visuals().error_fg_color));
                        ui.label(line);
                        if let Some(reset) = reset {
                            ui.weak(reset);
                        }
                    }
                    if let Some(heading) = heading {
                        ui.ctx().accesskit_node_builder(heading, |node| {
                            if !self.announce_in_usage {
                                node.set_live(egui::accesskit::Live::Assertive);
                            }
                            node.set_label(self.announcement(remaining));
                        });
                    }
                    plugs.draw_alerts(ui, heading.is_some());
                });
            ui.add_space(4.0);
            if ui
                .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.dismiss_button(ui, "Dismiss", now)
                })
                .inner
            {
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
        let check = |alert: &mut Alert, remaining, max_size| {
            let mut size = egui::Vec2::ZERO;
            ctx.run_ui(Default::default(), |ui| size = alert.size(ui, remaining, max_size)).textures_delta.clear();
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
            assert!((10.0..=20.0).contains(&(size.y - bottom)), "window {size:?}, Dismiss ends at {bottom}");
            size
        };
        let single = check(&mut alert, false, available);
        assert!(single.x < 360.0 && single.y < 150.0, "{single:?}");
        window.label = "A longer usage window for a second account with a shared weekly limit".into();
        window.reset_label = None;
        alert.merge(ProviderId::Codex, vec![window]);
        let merged = check(&mut alert, true, available);
        assert!(merged.y > single.y && merged.x <= 360.0);
        let narrow = check(&mut alert, true, egui::vec2(210.0, 800.0));
        assert!(narrow.y > merged.y && narrow.x <= 210.0);
        ctx.run_ui(Default::default(), |ui| assert_eq!(alert.size(ui, true, egui::vec2(210.0, 110.0)).y, 110.0))
            .textures_delta
            .clear();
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
        let mut draw = |alert: &mut Alert, plugs: &mut Plugs, seconds, events| {
            let mut size = egui::Vec2::ZERO;
            let available = egui::vec2(1280.0, 800.0);
            ctx.run_ui(Default::default(), |ui| size = alert.size_with(ui, false, plugs, available))
                .textures_delta
                .clear();
            let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size));
            let mut out = ctx.run_ui(egui::RawInput { screen_rect, events, ..Default::default() }, |ui| {
                alert.draw_with(ui, false, plugs, start + Duration::from_secs(seconds), || beeps += 1);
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
            assert!((14.0..=28.0).contains(&(size.y - bottom)), "panel {size:?}, Dismiss ends at {bottom}");
            let button = |(_, n): &&(_, egui::accesskit::Node)| n.label() == Some("Dismiss");
            let tree = out.platform_output.accesskit_update.unwrap();
            (texts.into_iter().map(|(text, _)| text).collect::<Vec<_>>(), tree.nodes.iter().find(button).unwrap().0)
        };
        let (alone, _) = draw(&mut alert, &mut plugs, 0, vec![]);
        assert_eq!(alone, ["Sample alert", "Dismiss"]);
        let report = StubService::new(Scenario::NearLimit, Duration::ZERO).report(SystemTime::now());
        alert.merge(ProviderId::Claude, report.providers[0].windows[..1].to_vec());
        let (both, dismiss) = draw(&mut alert, &mut plugs, 1, vec![]);
        assert!(both.iter().any(|t| t == "Usage limit alert") && both.iter().any(|t| t == "Sample alert"), "{both:?}");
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
        assert!(heading.label().unwrap().contains("Claude · Current session · 98% used"));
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
        assert!(label.contains("Claude") && label.contains("Codex") && label.contains("99% used"));
        draw(&mut alert, 1000, vec![]);
        draw(&mut alert, 1010, vec![click(*button)]);
        assert!(!alert.is_open());
        assert_eq!(beeps, 1);
    }
}
