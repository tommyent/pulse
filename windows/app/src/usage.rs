use crate::{dock::Edge, ring};
use eframe::egui::{self, Pos2, Rect, Vec2, pos2, vec2};
use pulse_core::{Provider, ProviderId, UsageReport, WindowKind};

pub fn refresh_button(ui: &mut egui::Ui, busy: bool) -> bool {
    if busy {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Refreshing");
        });
        false
    } else {
        ui.button("Refresh").clicked()
    }
}

fn rows(ui: &mut egui::Ui, p: &Provider, pool: Option<&Option<String>>, remaining: bool) {
    if let Some(message) = &p.health_message {
        ui.label(message);
    }
    let mut shares = false;
    for w in p.windows.iter().filter(|w| pool.is_none_or(|pool| &w.pool == pool)) {
        if w.kind == WindowKind::Share && !shares {
            shares = true;
            ui.strong("Usage by product");
        }
        ui.add_space(4.0);
        ui.label(&w.label);
        if w.kind == WindowKind::Share {
            ui.small(w.share_label.as_deref().unwrap_or("Unavailable"));
        } else if let Some(shown) = w.percent_shown(remaining) {
            // The tray includes windows even when their ring is hidden. Keep their original pool color.
            let index = usize::from(p.windows.first().is_some_and(|first| first.pool != w.pool));
            let fill = if w.near_limit { ui.visuals().error_fg_color } else { ring::accent(p.id, index) };
            let bar = ui.add(egui::ProgressBar::new((shown / 100.0) as f32).desired_height(6.0).fill(fill));
            if let Some(whole) = w.whole_percent(remaining) {
                let value = format!("{whole}% {}", if remaining { "left" } else { "used" });
                ui.ctx().accesskit_node_builder(bar.id, |n| {
                    n.set_label(format!("{} · {}", p.name, w.label));
                    n.set_value(value.clone());
                    n.set_numeric_value(f64::from(whole));
                    n.set_min_numeric_value(0.0);
                    n.set_max_numeric_value(100.0);
                });
                ui.small(value);
            }
        } else {
            ui.small("Unavailable");
        }
        for text in [&w.reset_label, &w.forecast_label].into_iter().flatten() {
            ui.small(text);
        }
    }
}

#[derive(Default)]
pub struct Browser {
    selected: Option<(ProviderId, Option<String>)>,
    return_to: Option<(ProviderId, Option<String>)>,
    focus_close: bool,
}

impl Browser {
    pub fn open(&mut self, provider: ProviderId, pool: Option<String>) {
        self.selected = Some((provider, pool));
        self.focus_close = true;
    }
    // The desktop overlays stay non-activating. The tray window hosts the same card for keyboard users.
    pub fn selected_card(
        &mut self,
        ui: &mut egui::Ui,
        report: &UsageReport,
        remaining: bool,
        marks: &ring::Marks,
    ) -> Option<bool> {
        let (id, pool) = self.selected.as_ref()?;
        let provider = report.providers.iter().find(|p| p.id == *id);
        let Some((p, r)) = provider.and_then(|p| p.rings.iter().find(|r| &r.pool == pool).map(|r| (p, r))) else {
            self.selected = None;
            return None;
        };
        let reading = ring::Reading { provider: p, ring: r, remaining };
        let (close, refresh, _) =
            card_contents(ui, &reading, marks, report.refreshing, std::mem::take(&mut self.focus_close));
        if close || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.return_to = self.selected.take();
            ui.ctx().request_repaint();
        }
        Some(refresh)
    }

    pub fn overview(&mut self, ui: &mut egui::Ui, report: &UsageReport, remaining: bool) {
        let restore = self.return_to.take();
        if let Some(notice) = &report.notice {
            ui.label(notice);
        }
        if report.providers.is_empty() {
            ui.label("All accounts disabled");
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for p in &report.providers {
                ui.add_space(8.0);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    for r in &p.rings {
                        let reading = ring::Reading { provider: p, ring: r, remaining };
                        let name = reading.name();
                        let button = ui.push_id((p.id, &r.pool), |ui| ui.button(&name)).inner;
                        ui.ctx().accesskit_node_builder(button.id, |n| {
                            n.set_label(format!("Open {name} usage card"));
                            n.set_description(reading.description());
                        });
                        if restore.as_ref().is_some_and(|(id, pool)| *id == p.id && *pool == r.pool) {
                            button.request_focus();
                            button.scroll_to_me(None);
                        }
                        if button.clicked() {
                            self.open(p.id, r.pool.clone());
                            ui.ctx().request_repaint();
                        }
                    }
                    if let Some(plan) = &p.plan {
                        ui.weak(plan);
                    }
                    if let Some(age) = &p.age_label {
                        ui.weak(age);
                    }
                });
                rows(ui, p, None, remaining);
            }
            crate::scroll_to_keyboard_focus(ui);
        });
    }
}

pub fn clamp_origin(point: Pos2, size: Vec2, area: Rect) -> Pos2 {
    point.clamp(area.min, (area.max - size).max(area.min))
}

pub struct CardPlacement {
    pub area: Rect,
    pub rail: Rect,
    pub anchor: Pos2,
    pub edge: Edge,
}

impl CardPlacement {
    fn origin(&self, size: Vec2) -> Pos2 {
        let p = match self.edge {
            Edge::Left => pos2(self.rail.right() + 4.0, self.anchor.y - size.y / 2.0),
            Edge::Right => pos2(self.rail.left() - size.x - 4.0, self.anchor.y - size.y / 2.0),
            Edge::Top => pos2(self.anchor.x - size.x / 2.0, self.rail.bottom() + 4.0),
            Edge::Bottom => pos2(self.anchor.x - size.x / 2.0, self.rail.top() - size.y - 4.0),
        };
        clamp_origin(p, size, self.area)
    }
}

#[cfg(any(windows, test))]
#[derive(Clone, Default)]
struct CardDismiss {
    outside_since: Option<f64>,
    escape_down: bool,
    mouse_down: bool,
}

#[cfg(any(windows, test))]
impl CardDismiss {
    fn update(&mut self, outside: bool, escape: bool, mouse: bool, now: f64) -> bool {
        let pressed = (escape && !self.escape_down) || (outside && mouse && !self.mouse_down);
        self.escape_down = escape;
        self.mouse_down = mouse;
        if outside {
            pressed || now - *self.outside_since.get_or_insert(now) >= 0.25
        } else {
            self.outside_since = None;
            pressed
        }
    }
}

pub fn card(
    ctx: &egui::Context,
    reading: ring::Reading<'_>,
    placement: CardPlacement,
    marks: &ring::Marks,
    busy: bool,
    topmost: bool,
) -> (bool, bool) {
    let size = vec2(332.0, 250.0).min(placement.area.size());
    let mut builder = crate::overlay("Pulse usage card").with_inner_size(size).with_position(placement.origin(size));
    if topmost {
        builder = builder.with_always_on_top();
    }
    ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("usage card"), builder, |ui, _| {
        #[cfg(windows)]
        crate::platform::nonactivating("Pulse usage card");
        let mut close = ui.ctx().input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape));
        #[cfg(windows)]
        if let Some(cursor) = crate::platform::cursor()
            && let Some(frame) = ui.ctx().input(|i| i.viewport().inner_rect)
        {
            let cursor = cursor / ui.ctx().pixels_per_point();
            let outside = !placement.rail.expand(4.0).contains(cursor) && !frame.expand(4.0).contains(cursor);
            let id = egui::Id::unique("card pointer exit");
            let (escape, mouse) = crate::platform::card_buttons_down();
            let now = ui.ctx().input(|i| i.time);
            close |=
                ui.ctx().data_mut(|d| d.get_temp_mut_or_default::<CardDismiss>(id).update(outside, escape, mouse, now));
            if close {
                ui.ctx().data_mut(|d| d.remove::<CardDismiss>(id));
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        }
        let mut refresh = false;
        egui::CentralPanel::default().frame(egui::Frame::central_panel(ui.style()).inner_margin(12)).show(ui, |ui| {
            let (dismissed, refreshed, height) = card_contents(ui, &reading, marks, busy, false);
            close |= dismissed;
            refresh = refreshed;
            let height = height.min(placement.area.height());
            let desired = vec2(size.x, height);
            let origin = placement.origin(desired);
            if let Some(frame) = ui.ctx().input(|i| i.viewport().inner_rect) {
                if (frame.height() - height).abs() > 1.0 {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(desired));
                }
                if frame.min.distance(origin) > 1.0 {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::OuterPosition(origin));
                }
            }
        });
        (close, refresh)
    })
}

fn card_contents(
    ui: &mut egui::Ui,
    reading: &ring::Reading<'_>,
    marks: &ring::Marks,
    busy: bool,
    focus_close: bool,
) -> (bool, bool, f32) {
    let p = reading.provider;
    let pool = &reading.ring.pool;
    ui.horizontal_wrapped(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::hover());
        marks.paint(ui.painter(), p.id, pool.as_deref(), rect.center(), 20.0, ui.visuals().text_color());
        crate::heading(ui, &reading.name());
        if let Some(plan) = &p.plan {
            ui.weak(plan);
        }
    });
    let (close, refresh) = ui
        .horizontal(|ui| {
            let refresh = refresh_button(ui, busy);
            let close = ui.button("Close");
            ui.ctx().accesskit_node_builder(close.id, |n| n.set_label(format!("Close {} usage card", reading.name())));
            if focus_close {
                close.request_focus();
            }
            if let Some(age) = &p.age_label {
                ui.small(age);
            }
            (close.clicked(), refresh)
        })
        .inner;
    let scroll = egui::ScrollArea::vertical().show(ui, |ui| {
        rows(ui, p, Some(pool), reading.remaining);
        crate::scroll_to_keyboard_focus(ui);
        let page = ui.clip_rect().height();
        for (key, delta) in [(egui::Key::PageDown, -page), (egui::Key::PageUp, page)] {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                ui.scroll_with_delta(vec2(0.0, delta));
            }
        }
    });
    (close, refresh, (scroll.inner_rect.top() + scroll.content_size.y + 14.0).ceil())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{focused, key};
    use pulse_core::{ProviderId, Scenario, StubService, UsageService};
    use std::time::{Duration, SystemTime};

    #[test]
    fn tab_enter_and_escape_browse_each_ring_and_restore_focus() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let marks = ring::Marks::load(&ctx);
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let mut browser = Browser::default();
        let mut render = |input| {
            let mut out = ctx.run_ui(input, |ui| {
                if browser.selected_card(ui, &report, true, &marks).is_none() {
                    browser.overview(ui, &report, true);
                }
            });
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        };
        let mut tree = render(Default::default());
        for p in &report.providers {
            for r in &p.rings {
                let reading = ring::Reading { provider: p, ring: r, remaining: true };
                let name = format!("Open {} usage card", reading.name());
                let node = tree.nodes.iter().find(|(_, n)| n.label() == Some(&name)).unwrap();
                assert_eq!(node.1.description(), Some(reading.description().as_str()));
                assert_eq!(node.1.role(), egui::accesskit::Role::Button);
                for _ in 0..100 {
                    tree = render(key(egui::Key::Tab, egui::Modifiers::NONE));
                    if focused(&tree) == Some(&name) {
                        break;
                    }
                }
                assert_eq!(focused(&tree), Some(name.as_str()));
                render(key(egui::Key::Enter, egui::Modifiers::NONE));
                tree = render(Default::default());
                let close = format!("Close {} usage card", reading.name());
                assert_eq!(focused(&tree), Some(close.as_str()));
                assert!(
                    tree.nodes.iter().any(|(_, n)| n.role() == egui::accesskit::Role::Heading
                        && n.label() == Some(reading.name().as_str()))
                );
                assert!(
                    tree.nodes.iter().any(|(_, n)| n.value() == Some(reading.name().as_str())
                        || n.label() == Some(reading.name().as_str()))
                );
                for w in p
                    .windows
                    .iter()
                    .filter(|w| w.pool == r.pool && w.whole_percent(true).is_some() && w.kind != WindowKind::Share)
                {
                    let label = format!("{} · {}", p.name, w.label);
                    assert!(
                        tree.nodes.iter().any(|(_, n)| n.label() == Some(&label)
                            && n.numeric_value() == w.whole_percent(true).map(f64::from))
                    );
                }
                render(key(egui::Key::Tab, egui::Modifiers::SHIFT));
                tree = render(Default::default());
                assert_eq!(focused(&tree), Some("Refresh"));
                render(key(egui::Key::Escape, egui::Modifiers::NONE));
                tree = render(Default::default());
                assert_eq!(focused(&tree), Some(name.as_str()));
            }
        }
    }

    #[test]
    fn card_dismissal_allows_crossing_the_gap_and_detects_escape_or_an_outside_press() {
        let mut dismiss = CardDismiss::default();
        assert!(!dismiss.update(false, false, true, 0.0));
        assert!(!dismiss.update(true, false, true, 0.1));
        assert!(!dismiss.update(false, false, false, 0.2));
        assert!(dismiss.update(true, false, true, 0.3));
        assert!(dismiss.update(false, true, false, 0.4));
        assert!(!dismiss.update(true, false, false, 0.5));
        assert!(dismiss.update(true, false, false, 0.8));
    }

    #[test]
    fn antigravity_card_shows_one_pool_and_overview_includes_hidden_rings() {
        let service = StubService::new(Scenario::Typical, Duration::ZERO);
        let mut prefs = service.prefs();
        prefs.hidden_pools.push("antigravity.Claude and GPT".into());
        service.set_prefs(prefs);
        let report = service.report(SystemTime::now());
        let p = report.providers.iter().find(|p| p.id == ProviderId::Antigravity).unwrap();
        assert_eq!(p.rings.len(), 1);
        for scoped in [true, false] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut output = ctx.run_ui(Default::default(), |ui| {
                if scoped {
                    rows(ui, p, Some(&p.rings[0].pool), false);
                } else {
                    Browser::default().overview(ui, &report, false);
                }
            });
            output.textures_delta.clear();
            let tree = output.platform_output.accesskit_update.unwrap();
            let has = |text| tree.nodes.iter().any(|(_, n)| n.label() == Some(text) || n.value() == Some(text));
            assert!(has("Gemini · weekly"));
            assert_eq!(has("Claude and GPT · weekly"), !scoped);
        }
    }
}
