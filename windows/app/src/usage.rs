use crate::{dock::Edge, ring};
use eframe::egui::{self, Pos2, Rect, Vec2, pos2, vec2};
use pulse_core::{Provider, UsageReport, WindowKind};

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
            ui.add(egui::ProgressBar::new((shown / 100.0) as f32).desired_height(6.0).fill(fill));
            if let Some(whole) = w.whole_percent(remaining) {
                ui.small(format!("{whole}% {}", if remaining { "left" } else { "used" }));
            }
        } else {
            ui.small("—");
        }
        for text in [&w.reset_label, &w.forecast_label].into_iter().flatten() {
            ui.small(text);
        }
    }
}

pub fn overview(ui: &mut egui::Ui, report: &UsageReport, remaining: bool) {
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
                ui.strong(&p.name);
                if let Some(plan) = &p.plan {
                    ui.weak(plan);
                }
                if let Some(age) = &p.age_label {
                    ui.weak(age);
                }
            });
            rows(ui, p, None, remaining);
        }
    });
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
    let p = reading.provider;
    let pool = &reading.ring.pool;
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
            ui.horizontal_wrapped(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::hover());
                marks.paint(ui.painter(), p.id, pool.as_deref(), rect.center(), 20.0, ui.visuals().text_color());
                ui.strong(pool.as_ref().map_or_else(|| p.name.clone(), |name| format!("{} · {name}", p.name)));
                if let Some(plan) = &p.plan {
                    ui.weak(plan);
                }
            });
            ui.horizontal(|ui| {
                refresh = refresh_button(ui, busy);
                close |= ui.button("Close").clicked();
                if let Some(age) = &p.age_label {
                    ui.small(age);
                }
            });
            let scroll = egui::ScrollArea::vertical().show(ui, |ui| rows(ui, p, Some(pool), reading.remaining));
            let height = (scroll.inner_rect.top() + scroll.content_size.y + 14.0).ceil().min(placement.area.height());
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

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_core::{ProviderId, Scenario, StubService, UsageService};
    use std::time::{Duration, SystemTime};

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
                    overview(ui, &report, false);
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
