use crate::dock::{self, Dock, monitor_at};
use crate::ring::{Marks, Reading};
use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Role, Sense, Stroke, Ui, Vec2, ViewportCommand, ViewportId, pos2, vec2,
};
use pulse_core::{ProviderId, UsageReport};
use std::time::Duration;

pub fn id() -> ViewportId {
    ViewportId::from_hash_of("usage rings")
}

pub fn builder() -> egui::ViewportBuilder {
    egui::ViewportBuilder::default()
        .with_title("Pulse rings")
        .with_inner_size([40.0, 180.0])
        .with_decorations(false)
        .with_resizable(false)
        .with_transparent(true)
        .with_has_shadow(false)
        .with_always_on_top()
        .with_active(false)
        .with_taskbar(false)
}

struct Press {
    start: Pos2,
    last: Pos2,
    offset: Vec2,
    time: f64,
    velocity: Vec2,
    dragged: bool,
}

pub struct Rail {
    pub dock: Dock,
    pub save_error: Option<String>,
    marks: Marks,
    monitor: Option<Pos2>,
    press: Option<Press>,
    glide: Option<(Pos2, f64)>,
    last_frame: Option<Rect>,
    selected: Option<(ProviderId, Option<String>)>,
    hover_since: Option<f64>,
}

impl Rail {
    pub fn new(ctx: &egui::Context, monitor: Option<Pos2>, dock: Dock) -> Self {
        Self {
            dock,
            save_error: None,
            marks: Marks::load(ctx),
            monitor,
            press: None,
            glide: None,
            last_frame: None,
            selected: None,
            hover_since: None,
        }
    }

    pub fn save(&mut self) {
        self.save_error = dock::prefs_path()
            .and_then(|p| dock::save(&p, self.dock))
            .err()
            .map(|e| format!("Couldn’t save ring settings: {e}"));
    }

    pub fn hide(&mut self) {
        self.selected = None;
        self.hover_since = None;
        self.press = None;
        self.glide = None;
        self.last_frame = None;
    }

    pub fn show(&mut self, ui: &mut Ui, report: &UsageReport, screens: &[Rect]) -> bool {
        #[cfg(windows)]
        crate::platform::nonactivating("Pulse rings");
        let ctx = ui.ctx().clone();
        let scale = ctx.pixels_per_point();
        let (frame, pointer, pressed, down, released, time) = ctx.input(|i| {
            (
                i.viewport().inner_rect,
                i.events.iter().rev().find_map(|event| match event {
                    egui::Event::PointerMoved(pos) | egui::Event::PointerButton { pos, .. } => Some(*pos),
                    _ => None,
                }),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.time,
            )
        });
        let frame = frame.unwrap_or(ui.max_rect());
        let actual = ui.max_rect();
        let pixel = |p: Pos2| pos2(p.x * scale, p.y * scale);
        let fallback = pixel(frame.center());
        let Some(home) = monitor_at(screens, self.monitor.unwrap_or(fallback)) else { return false };
        let hover = ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| actual.contains(p)));
        let mut peeking = false;
        if self.dock.tucked && self.dock.peek && hover {
            let elapsed = time - *self.hover_since.get_or_insert(time);
            peeking = elapsed >= 0.4;
            if !peeking {
                ctx.request_repaint_after(Duration::from_secs_f64(0.4 - elapsed));
            }
        } else {
            self.hover_since = None;
        }
        let expanded = (!self.dock.tucked || peeking || self.selected.is_some())
            && (hover || self.press.is_some() || self.selected.is_some());
        let global = pointer.map(|p| pixel(frame.min + (p - actual.min)));
        if pressed && let (Some(point), Some(local)) = (global, pointer) {
            self.glide = None;
            self.press = Some(Press {
                start: point,
                last: point,
                offset: local - actual.min,
                time,
                velocity: Vec2::ZERO,
                dragged: false,
            });
        }
        let mut drop_was_drag = false;
        if let Some(press) = &mut self.press {
            if let Some(point) = global
                && point != press.last
            {
                let dt = (time - press.time).max(0.001) as f32;
                press.velocity = (point - press.last) / (scale * dt);
                press.dragged |= point.distance(press.start) >= scale * 4.0;
                press.last = point;
                press.time = time;
            }
            if released && press.dragged {
                let target = monitor_at(screens, press.last).unwrap_or(home);
                let point = pos2(press.last.x / scale, press.last.y / scale);
                let velocity = if time - press.time < 0.12 { press.velocity } else { Vec2::ZERO };
                self.dock.drop_at(
                    dock::logical_rect(target, scale),
                    point,
                    (press.last - press.start) / scale,
                    velocity,
                    target == home,
                );
                self.monitor = Some(target.center());
                self.selected = None;
                self.glide = Some((press.last - press.offset * scale, time));
                drop_was_drag = true;
            }
        }
        if !down {
            self.press = None;
        }
        let area = dock::logical_rect(monitor_at(screens, self.monitor.unwrap_or(fallback)).unwrap_or(home), scale);
        let vertical = self.dock.edge.vertical();
        let tucked = self.dock.tucked && !peeking && self.selected.is_none();
        let count: usize = report.providers.iter().map(|p| p.rings.len()).sum();
        if count == 0 {
            return false;
        }
        let (stride, cross): (f32, f32) = match (tucked, expanded, vertical) {
            (true, _, _) => (24.0, 9.0),
            (false, false, _) => (34.0, 40.0),
            (false, true, true) => (78.0, 66.0),
            (false, true, false) => (104.0, 62.0),
        };
        let along = if vertical { area.height() } else { area.width() };
        let stride = stride.min((along - 8.0).max(1.0) / count as f32);
        let length = count as f32 * stride + 8.0;
        let size = if vertical { vec2(cross, length) } else { vec2(length, cross) };
        let mut origin = self
            .press
            .as_ref()
            .filter(|p| p.dragged)
            .map_or_else(|| self.dock.origin(area, size), |p| pos2(p.last.x / scale, p.last.y / scale) - p.offset);
        if let Some((from, start)) = self.glide {
            let duration = ui.style().animation_time;
            #[cfg(windows)]
            let duration = if crate::platform::reduced_motion() { 0.0 } else { duration };
            let progress = ((time - start) as f32 / duration.max(0.001)).clamp(0.0, 1.0);
            if duration > 0.0 && progress < 1.0 {
                origin = pos2(from.x / scale, from.y / scale).lerp(origin, 1.0 - (1.0 - progress).powi(3));
                ctx.request_repaint();
            } else {
                self.glide = None;
            }
        }
        let desired = Rect::from_min_size(origin, size);
        if self.last_frame.is_none_or(|r| (r.size() - size).length() > 0.05) {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        }
        if self.last_frame.map(|r| r.min) != Some(origin) {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(origin));
        }
        self.last_frame = Some(desired);
        let bounds = Rect::from_min_size(actual.min, size);
        ui.painter().rect_filled(bounds, if tucked { 4 } else { 18 }, ui.visuals().panel_fill);
        let mut index = 0;
        let mut card = None;
        for provider in &report.providers {
            for ring in &provider.rings {
                let reading = Reading { provider, ring, remaining: self.dock.remaining };
                let along = 4.0 + (index as f32 + 0.5) * stride;
                let center = bounds.min + if vertical { vec2(cross / 2.0, along) } else { vec2(along, cross / 2.0) };
                let cell = if vertical { vec2(cross, stride) } else { vec2(stride, cross) };
                let mut rect = Rect::from_center_size(center, cell);
                let axis = usize::from(vertical);
                if index == 0 {
                    rect.min[axis] = bounds.min[axis];
                }
                if index + 1 == count {
                    rect.max[axis] = bounds.max[axis];
                }
                let response =
                    ui.interact(rect, ui.scope_id().with((provider.id, ring.color_index)), Sense::click_and_drag());
                let label = if tucked { format!("Restore rings · {}", reading.label()) } else { reading.label() };
                response.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, &label));
                if response.has_focus() {
                    ui.painter().rect_stroke(
                        rect.shrink(1.0),
                        4,
                        Stroke::new(1.0, Color32::WHITE),
                        egui::StrokeKind::Inside,
                    );
                }
                if tucked {
                    let half = 2.0 + 8.0 * reading.percent(ring.outer).unwrap_or_default() / 100.0;
                    let tick = if vertical { vec2(0.0, half) } else { vec2(half, 0.0) };
                    let color = if ring.longest_limit_spent { Color32::RED } else { reading.color() };
                    ui.painter().line_segment([center - tick, center + tick], Stroke::new(3.0, color));
                    if reading.near_limit() {
                        ui.painter().circle_filled(center + tick, 2.0, Color32::RED);
                    }
                } else {
                    let offset = if !expanded {
                        Vec2::ZERO
                    } else if vertical {
                        vec2(0.0, -9.5)
                    } else {
                        vec2(-22.0, 0.0)
                    };
                    let diameter: f32 = if expanded { 52.0 } else { 28.0 };
                    reading.paint(ui.painter(), &self.marks, center + offset, diameter.min(stride));
                    if expanded {
                        let (offset, align) = if vertical {
                            (vec2(0.0, 26.0), Align2::CENTER_CENTER)
                        } else {
                            (vec2(9.0, 0.0), Align2::LEFT_CENTER)
                        };
                        let color =
                            if provider.stale { ui.visuals().weak_text_color() } else { ui.visuals().text_color() };
                        ui.painter().text(center + offset, align, reading.caption(), FontId::proportional(15.0), color);
                    }
                }
                if response.clicked() && !drop_was_drag {
                    if tucked {
                        self.dock.tucked = false;
                        ctx.request_repaint();
                    } else {
                        let key = (provider.id, ring.pool.clone());
                        self.selected = (self.selected.as_ref() != Some(&key)).then_some(key);
                        ctx.request_repaint();
                    }
                }
                if self.selected.as_ref().is_some_and(|(id, pool)| *id == provider.id && pool == &ring.pool) {
                    card = Some((reading, desired.min + (center - bounds.min)));
                }
                index += 1;
            }
        }
        ctx.request_repaint_after(Duration::from_secs(60));
        if let Some((reading, anchor)) = card {
            let placement = crate::usage::CardPlacement { area, rail: desired, anchor, edge: self.dock.edge };
            let (close, refresh) =
                crate::usage::card(&ctx, reading, placement, &self.marks, report.refreshing, self.dock.topmost);
            if close {
                self.selected = None;
                ctx.request_repaint();
            }
            refresh
        } else {
            self.selected = None;
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput};
    use pulse_core::{Scenario, StubService, UsageService};
    use std::time::SystemTime;

    #[test]
    fn hover_push_to_tuck_and_click_to_restore() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let mut rail = Rail::new(&ctx, Some(screen.center()), Dock::default());
        let mut frame = Rect::from_min_size(pos2(1160.0, 360.0), vec2(40.0, 178.0));
        let mut time = 0.0;
        let mut paint = |rail: &mut Rail, events| {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, frame.size())),
                time: Some(time),
                events,
                ..Default::default()
            };
            input.viewports.get_mut(&ViewportId::ROOT).unwrap().inner_rect = Some(frame);
            let mut output = ctx.run_ui(input, |ui| {
                rail.show(ui, &report, &[screen]);
            });
            output.textures_delta.clear();
            frame = rail.last_frame.unwrap();
            time += 0.25;
            frame
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let compact = paint(&mut rail, vec![]);
        assert_eq!(compact.right(), screen.right());
        let expanded = paint(&mut rail, vec![Event::PointerMoved(pos2(25.0, 20.0))]);
        assert!(expanded.width() > compact.width() && expanded.height() > compact.height());
        let press = pos2(38.0, 40.0);
        paint(&mut rail, vec![Event::PointerMoved(press), button(press, true)]);
        let end = pos2(expanded.width() - 1.0, press.y);
        paint(&mut rail, vec![Event::PointerMoved(end), button(end, false)]);
        assert!(rail.dock.tucked);
        let tucked = paint(&mut rail, vec![Event::PointerGone]);
        assert!(tucked.width() < compact.width());
        assert_eq!(tucked.right(), screen.right());
        let tick = pos2(tucked.width() / 2.0, 16.0);
        rail.dock.peek = true;
        assert_eq!(paint(&mut rail, vec![Event::PointerMoved(tick)]).width(), tucked.width());
        paint(&mut rail, vec![]);
        assert!(paint(&mut rail, vec![]).width() > compact.width());
        assert!(rail.dock.tucked);
        assert_eq!(paint(&mut rail, vec![Event::PointerGone]).width(), tucked.width());
        paint(&mut rail, vec![Event::PointerMoved(tick), button(tick, true)]);
        paint(&mut rail, vec![button(tick, false)]);
        assert!(!rail.dock.tucked);
    }
}
