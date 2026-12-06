use crate::dock::{self, Dock, monitor_at};
use crate::ring::{Marks, Reading};
use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Role, Sense, Stroke, Ui, Vec2, ViewportCommand, ViewportId, pos2, vec2,
};
use pulse_core::{ProviderId, UsageReport};
use std::collections::VecDeque;
use std::time::Duration;

use crate::classic::{self, SURFACE};

fn caption_font(ctx: &egui::Context) -> FontId {
    #[cfg(windows)]
    let file = std::env::var_os("WINDIR").map(std::path::PathBuf::from).map(|dir| dir.join("Fonts/seguisb.ttf"));
    #[cfg(not(windows))]
    let file = Some(std::path::PathBuf::from("/System/Library/Fonts/SFNS.ttf"));
    let Some(bytes) = file.and_then(|path| std::fs::read(path).ok()) else { return FontId::proportional(15.0) };
    let mut data = egui::FontData::from_owned(bytes);
    data.tweak.coords.push(b"wght", 600.0);
    data.tweak.coords.push(b"opsz", 17.0);
    // Match the cap height of a 15-point system label in epaint's height-based font sizing.
    data.tweak.scale = 1.025;
    let name = "Rail semibold";
    let family = egui::FontFamily::Name(name.into());
    ctx.add_font(egui::epaint::text::FontInsert::new(
        name,
        data,
        vec![egui::epaint::text::InsertFontFamily {
            family: family.clone(),
            priority: egui::epaint::text::FontPriority::Highest,
        }],
    ));
    FontId::new(15.0, family)
}

pub fn id() -> ViewportId {
    ViewportId::from_hash_of("usage rings")
}

pub enum Action {
    Refresh,
    OpenCard(ProviderId, Option<String>),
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
    started_peeking: bool,
    samples: VecDeque<(f64, Pos2)>,
    dragged: bool,
}

impl Press {
    fn sample(&mut self, time: f64, point: Pos2) {
        self.samples.push_back((time, point));
        while self.samples.front().is_some_and(|(t, _)| time - t > 0.08) {
            self.samples.pop_front();
        }
    }

    fn velocity(&self, scale: f32) -> Vec2 {
        let Some(&(first, from)) = self.samples.front() else { return Vec2::ZERO };
        let &(last, to) = self.samples.back().unwrap();
        if last - first > 0.005 { (to - from) / ((last - first) as f32 * scale) } else { Vec2::ZERO }
    }
}

struct SelectedCard {
    provider: ProviderId,
    pool: Option<String>,
    #[cfg(windows)]
    dismiss: crate::usage::CardDismiss,
}

pub struct Rail {
    pub dock: Dock,
    pub save_error: Option<String>,
    pub marks: Marks,
    caption_font: FontId,
    preview: Option<crate::preview::Preview>,
    press: Option<Press>,
    glide: Option<(Pos2, f64)>,
    last_frame: Option<Rect>,
    window_frame: Option<Rect>,
    selected: Option<SelectedCard>,
    hover_px: Option<Pos2>,
    hover_since: Option<f64>,
}

impl Rail {
    pub fn new(ctx: &egui::Context, monitor: Option<Pos2>, mut dock: Dock) -> Self {
        dock.monitor = dock.monitor.or(monitor);
        Self {
            dock,
            save_error: None,
            marks: Marks::load(ctx),
            caption_font: caption_font(ctx),
            preview: None,
            press: None,
            glide: None,
            last_frame: None,
            window_frame: None,
            selected: None,
            hover_px: None,
            hover_since: None,
        }
    }

    pub fn save(&mut self) {
        if crate::preview::Preview::requested().is_some() {
            return;
        }
        self.save_error = dock::prefs_path()
            .and_then(|p| dock::save(&p, self.dock))
            .err()
            .map(|e| format!("Couldn’t save ring settings: {e}"));
    }

    pub fn hide(&mut self) {
        self.selected = None;
        self.hover_px = None;
        self.hover_since = None;
        self.press = None;
        self.glide = None;
        self.last_frame = None;
        self.window_frame = None;
    }

    pub fn preview_expanded(&self) -> Option<bool> {
        use crate::preview::Preview::*;
        match self.preview {
            Some(Card | Expanded) => Some(true),
            Some(Collapsed) => Some(false),
            _ => None,
        }
    }

    pub fn set_preview(&mut self, state: Option<crate::preview::Preview>, report: &UsageReport) {
        self.preview = state;
        self.selected = if state == Some(crate::preview::Preview::Card) {
            report.providers.iter().find_map(|p| {
                Some(SelectedCard {
                    provider: p.id,
                    pool: p.rings.first()?.pool.clone(),
                    #[cfg(windows)]
                    dismiss: Default::default(),
                })
            })
        } else {
            None
        };
    }

    pub fn show(&mut self, ui: &mut Ui, report: &UsageReport, screens: &[Rect]) -> Option<Action> {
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
        let home = monitor_at(screens, self.dock.monitor.unwrap_or(fallback))?;
        let pointer_present = ctx.input(|i| i.pointer.hover_pos().is_some());
        let global = pointer.map(|p| pixel(frame.min + (p - actual.min)));
        #[cfg(all(windows, not(test)))]
        let global = if pointer_present || down || released { crate::platform::cursor().or(global) } else { global };
        // A native resize can redraw with the previous window-local pointer position.
        self.hover_px = if pointer_present { global.or(self.hover_px) } else { None };
        let hover = self.hover_px.is_some_and(|p| (self.last_frame.unwrap_or(frame) * scale).contains(p));
        let mut peeking = down && self.press.as_ref().is_some_and(|p| p.started_peeking);
        if self.dock.tucked && self.dock.peek && hover {
            let elapsed = time - *self.hover_since.get_or_insert(time);
            peeking |= elapsed >= 0.4;
            if !peeking {
                ctx.request_repaint_after(Duration::from_secs_f64(0.4 - elapsed));
            }
        } else {
            self.hover_since = None;
        }
        let expanded = self.preview_expanded().unwrap_or(
            (!self.dock.tucked || peeking || self.selected.is_some())
                && (hover || self.press.is_some() || self.selected.is_some()),
        );
        if pressed
            && hover
            && let Some(point) = global
        {
            self.glide = None;
            self.press = Some(Press {
                start: point,
                last: point,
                offset: pos2(point.x / scale, point.y / scale) - self.last_frame.unwrap_or(frame).min,
                started_peeking: peeking,
                samples: VecDeque::new(),
                dragged: false,
            });
        }
        let mut drop_was_drag = false;
        if let Some(press) = &mut self.press {
            if let Some(point) = global {
                press.sample(time, point);
                press.dragged |= point.distance(press.start) >= scale * 4.0;
                press.last = point;
            }
            if released && press.dragged {
                let target = monitor_at(screens, press.last).unwrap_or(home);
                let point = pos2(press.last.x / scale, press.last.y / scale);
                let velocity = press.velocity(scale);
                self.dock.drop_at(
                    dock::logical_rect(target, scale),
                    point,
                    (press.last - press.start) / scale,
                    velocity,
                    target == home,
                );
                self.dock.monitor = Some(target.center());
                if self.dock.tucked {
                    self.hover_since = None;
                    ctx.request_repaint();
                }
                self.selected = None;
                self.glide = Some((press.last - press.offset * scale, time));
                drop_was_drag = true;
            }
        }
        if !down {
            self.press = None;
        }
        let area_px = monitor_at(screens, self.dock.monitor.unwrap_or(fallback)).unwrap_or(home);
        let area = dock::logical_rect(area_px, scale);
        let vertical = self.dock.edge.vertical();
        let tucked = self.dock.tucked && !peeking && self.selected.is_none() && self.preview_expanded().is_none();
        let count: usize = report.providers.iter().map(|p| p.rings.len()).sum();
        if count == 0 {
            self.selected = None;
            return None;
        }
        let duration = ui.style().animation_time;
        let animate = |key, target: bool| {
            // Measure from the toggle, even when the rail's previous frame was minutes ago.
            let progress = ctx.animate_value_with_time(ui.make_persistent_id(key), u8::from(target) as f32, duration);
            egui::emath::easing::cubic_in_out(progress)
        };
        let expansion = animate("expanded rings", expanded);
        let faces = animate("visible ring faces", !tucked);
        let caption_opacity = egui::remap_clamp(expansion.min(faces), 0.82..=1.0, 0.0..=1.0);
        let along = if vertical { area.height() } else { area.width() };
        let max_stride = (along - 8.0).max(1.0) / count as f32;
        let full_stride = (if vertical { 86.0_f32 } else { 104.0 }).min(max_stride);
        let rail_size = |expansion, faces| {
            let stride = egui::lerp(
                24.0_f32.min(max_stride)..=egui::lerp(34.0_f32.min(max_stride)..=full_stride, expansion),
                faces,
            );
            let cross = egui::lerp(9.0..=egui::lerp(40.0..=if vertical { 66.0 } else { 62.0 }, expansion), faces);
            let length = count as f32 * stride + 8.0;
            (if vertical { vec2(cross, length) } else { vec2(length, cross) }, stride, cross)
        };
        let (size, stride, cross) = rail_size(expansion, faces);
        let mut origin = self
            .press
            .as_ref()
            .filter(|p| p.dragged)
            .map_or_else(|| self.dock.origin(area, size), |p| pos2(p.last.x / scale, p.last.y / scale) - p.offset);
        if let Some((from, start)) = self.glide {
            let progress = ((time - start) as f32 / duration.max(0.001)).clamp(0.0, 1.0);
            if duration > 0.0 && progress < 1.0 {
                origin = pos2(from.x / scale, from.y / scale).lerp(origin, 1.0 - (1.0 - progress).powi(3));
                ctx.request_repaint();
            } else {
                self.glide = None;
            }
        }
        let desired = Rect::from_min_size(origin, size);
        let (target, _, _) = rail_size(u8::from(expanded) as f32, u8::from(!tucked) as f32);
        // Some compositors coalesce native resizes. Animate the capsule inside a stable transparent window.
        let window = if cfg!(any(windows, test)) {
            // Windows can present the previous swap-chain frame after moving or resizing its window.
            let room = rail_size(1.0, 1.0).0;
            let displacement = origin - self.dock.origin(area, size);
            Rect::from_min_size(self.dock.origin(area, room) + displacement, room)
        } else if size != target && !self.press.as_ref().is_some_and(|p| p.dragged) && self.glide.is_none() {
            let room = self.window_frame.unwrap_or(desired).size().max(target).max(size);
            Rect::from_min_size(self.dock.origin(area, room), room)
        } else {
            desired
        };
        if self.window_frame.is_none_or(|r| (r.size() - window.size()).length() > 0.05) {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(window.size()));
        }
        if self.window_frame.map(|r| r.min) != Some(window.min) {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(window.min));
        }
        self.window_frame = Some(window);
        let offset = self.dock.origin(area, size) - self.dock.origin(area, actual.size());
        let bounds = Rect::from_min_size(actual.min + offset, size);
        let surface = bounds.intersect(actual);
        #[cfg(windows)]
        {
            let at_rest = size == target
                && size != window.size()
                && (actual.size() - window.size()).abs().max_elem() * scale <= 1.0;
            // Let the final compact frame reach the compositor before trimming the transparent margins.
            let clip = at_rest && self.last_frame == Some(desired);
            crate::platform::rail_clip(clip.then(|| surface.translate(-actual.min.to_vec2()) * scale));
            if at_rest && !clip {
                ctx.request_repaint();
            }
        }
        self.last_frame = Some(desired);
        ui.painter().rect_filled(surface, surface.size().min_elem() / 2.0, SURFACE);
        let mut index = 0;
        let mut card = None;
        let mut open_card = None;
        for provider in &report.providers {
            for ring in &provider.rings {
                let reading = Reading { provider, ring, remaining: self.dock.remaining };
                let along = 4.0 + (index as f32 + 0.5) * stride;
                let center = bounds.min + if vertical { vec2(cross / 2.0, along) } else { vec2(along, cross / 2.0) };
                let mut anchor = center;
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
                let action = if tucked { "Restore rings" } else { "Open usage card" };
                let label = format!("{} · {action}. {}", reading.name(), reading.description());
                response.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, &label));
                if response.has_focus() {
                    ui.painter().rect_stroke(
                        rect.shrink(1.0),
                        4,
                        ui.visuals().selection.stroke,
                        egui::StrokeKind::Inside,
                    );
                }
                if faces < 1.0
                    && let Some(n) = reading.percent(ring.outer)
                {
                    let axis = if vertical { Vec2::Y } else { Vec2::X };
                    let half = (2.0 + 8.0 * n / 100.0).min(stride / 2.0);
                    let tick = axis * half;
                    let color = if ring.longest_limit_spent { Color32::RED } else { reading.color() };
                    let mut painter = ui.painter().clone();
                    if provider.stale {
                        painter.set_opacity(0.55);
                    }
                    painter.multiply_opacity(1.0 - faces);
                    painter.line_segment([center - tick, center + tick], Stroke::new(3.0, color));
                    if reading.near_limit() && !ring.longest_limit_spent {
                        painter.circle_filled(center - tick - axis * 4.0, 2.0, Color32::RED);
                    }
                }
                if faces > 0.0 {
                    // Stack the caption below its ring when a horizontal cell is too narrow to place them side by side.
                    let stacked = vertical || full_stride < 104.0;
                    let caption_fits = expansion > 0.0 && (vertical || full_stride >= 42.0);
                    let offset = if !caption_fits {
                        Vec2::ZERO
                    } else if stacked {
                        vec2(0.0, -9.5)
                    } else {
                        vec2(-22.0, 0.0)
                    };
                    let diameter = egui::lerp(28.0..=if !vertical && stacked { 38.0 } else { 52.0 }, expansion);
                    let mut painter = ui.painter().clone();
                    painter.multiply_opacity(faces);
                    let ring_center = center + offset * expansion;
                    if self.dock.look == dock::Look::Classic {
                        anchor = ring_center;
                    }
                    let diameter = diameter.min(stride).min(cross);
                    reading.paint(&painter, &self.marks, ring_center, diameter);
                    if caption_fits && caption_opacity > 0.0 {
                        let (offset, align) = if stacked {
                            (vec2(0.0, if vertical { 31.0 } else { 19.0 }), Align2::CENTER_CENTER)
                        } else {
                            (vec2(9.0, 0.0), Align2::LEFT_CENTER)
                        };
                        let color = Color32::from_white_alpha(if provider.stale { 109 } else { 217 });
                        let label = painter.layout_no_wrap(reading.caption(), self.caption_font.clone(), color);
                        let pos = align.anchor_size(center + offset, label.size()).min;
                        let ink = label.mesh_bounds.translate(pos.to_vec2());
                        let next = ring_center + if vertical { vec2(0.0, stride) } else { vec2(stride, 0.0) };
                        let clearance =
                            ink.distance_to_pos(ring_center).min(ink.distance_to_pos(next)) - diameter * 0.56;
                        if rect.contains_rect(ink) && clearance > 0.0 {
                            painter.multiply_opacity(caption_opacity * clearance.min(1.0));
                            painter.galley(pos, label, color);
                        }
                    }
                }
                if response.clicked() && !drop_was_drag {
                    if tucked {
                        self.dock.tucked = false;
                        ctx.request_repaint();
                    } else if !response.clicked_by(egui::PointerButton::Primary) {
                        self.selected = None;
                        open_card = Some(Action::OpenCard(provider.id, ring.pool.clone()));
                    } else {
                        let same =
                            self.selected.as_ref().is_some_and(|s| s.provider == provider.id && s.pool == ring.pool);
                        self.selected = (!same).then(|| SelectedCard {
                            provider: provider.id,
                            pool: ring.pool.clone(),
                            #[cfg(windows)]
                            dismiss: Default::default(),
                        });
                        ctx.request_repaint();
                    }
                }
                if self.selected.as_ref().is_some_and(|s| s.provider == provider.id && s.pool == ring.pool) {
                    card = Some((reading, desired.min + (anchor - bounds.min)));
                }
                index += 1;
            }
        }
        classic::finish(ui, surface, surface.size().min_elem() / 2.0, &self.marks.gloss, true, None);
        ctx.request_repaint_after(Duration::from_secs(60));
        if open_card.is_some() {
            return open_card;
        }
        if let Some((reading, anchor)) = card {
            let placement = crate::usage::CardPlacement {
                area_px,
                rail_px: desired * scale,
                anchor_px: anchor * scale,
                edge: self.dock.edge,
            };
            let (close, refresh) = crate::usage::card(
                ui,
                reading,
                placement,
                &self.marks,
                report.refreshing,
                self.dock,
                #[cfg(windows)]
                (self.preview != Some(crate::preview::Preview::Card)).then_some(&mut self.selected.as_mut()?.dismiss),
            );
            if close {
                self.selected = None;
                ctx.request_repaint();
            }
            refresh.then_some(Action::Refresh)
        } else {
            self.selected = None;
            None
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
    fn release_velocity_ignores_jitter_and_a_paused_throw() {
        let mut press = Press {
            start: Pos2::ZERO,
            last: Pos2::ZERO,
            offset: Vec2::ZERO,
            started_peeking: false,
            samples: Default::default(),
            dragged: true,
        };
        press.sample(1.0, pos2(150.0, 0.0));
        press.sample(1.001, pos2(152.0, 0.0));
        assert_eq!(press.velocity(1.0), Vec2::ZERO);
        press.sample(1.051, pos2(72.0, 0.0));
        assert!(press.velocity(1.0).x < -500.0);
        press.sample(1.3, pos2(72.0, 0.0));
        assert_eq!(press.velocity(1.0), Vec2::ZERO);
    }

    #[test]
    fn expanding_and_collapsing_keep_each_docked_edge_fixed() {
        use dock::Edge::*;
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        for (edge, width) in [(Left, 1200.0), (Right, 1200.0), (Top, 1200.0), (Bottom, 1200.0), (Top, 420.0)] {
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(width, 900.0));
            let ctx = egui::Context::default();
            let mut rail = Rail::new(&ctx, None, Dock { edge, ..Dock::default() });
            let mut widths = Vec::new();
            for step in 0..40 {
                let expanded = (1..20).contains(&step);
                rail.set_preview(
                    Some(if expanded { crate::preview::Preview::Expanded } else { crate::preview::Preview::Collapsed }),
                    &report,
                );
                let time = f64::from(step) / 60.0 + if step > 0 { 60.0 } else { 0.0 };
                let compact = if edge.vertical() { vec2(40.0, 178.0) } else { vec2(178.0, 40.0) };
                let host = rail.window_frame.unwrap_or(Rect::from_min_size(rail.dock.origin(screen, compact), compact));
                let mut input = RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, host.size())),
                    ..Default::default()
                };
                input.viewports.get_mut(&ViewportId::ROOT).unwrap().inner_rect = Some(host);
                let mut out = ctx.run_ui(input, |ui| {
                    rail.show(ui, &report, &[screen]);
                });
                out.textures_delta.clear();
                let frame = rail.last_frame.unwrap();
                let tracks: Vec<_> = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Path(p)
                            if p.closed
                                && matches!(p.stroke.color, egui::epaint::ColorMode::Solid(crate::ring::TRACK)) =>
                        {
                            Some(p.visual_bounding_rect())
                        }
                        _ => None,
                    })
                    .collect();
                let captions: Vec<_> = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.job.text.ends_with('%') => Some(t.visual_bounding_rect()),
                        _ => None,
                    })
                    .collect();
                assert_eq!(tracks.len(), 5);
                assert!(captions.iter().all(|c| tracks.iter().all(|r| !c.intersects(*r))));
                if step == 19 {
                    assert_eq!(captions.len(), 5);
                } else if frame.size().min_elem() < 55.0 {
                    assert!(captions.is_empty());
                }
                if step > 0 {
                    assert_eq!(rail.window_frame, Some(host), "{edge:?} frame {step}");
                    assert!(!out.viewport_output[&ViewportId::ROOT].commands.iter().any(|command| matches!(
                        command,
                        ViewportCommand::InnerSize(_) | ViewportCommand::OuterPosition(_)
                    )));
                    let surface = out
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Rect(rect) if rect.fill == SURFACE => {
                                Some(rect.rect.translate(host.min.to_vec2()))
                            }
                            _ => None,
                        })
                        .unwrap();
                    assert!((surface.min - frame.min).length() < 0.001);
                    assert!((surface.max - frame.max).length() < 0.001);
                }
                let gap = match edge {
                    Left => frame.left() - screen.left(),
                    Right => screen.right() - frame.right(),
                    Top => frame.top() - screen.top(),
                    Bottom => screen.bottom() - frame.bottom(),
                };
                assert!(gap.abs() < 0.001);
                widths.push(if edge.vertical() { frame.width() } else { frame.height() });
            }
            assert_eq!(widths[0], widths[39]);
            assert_eq!(widths[19], if edge.vertical() { 66.0 } else { 62.0 });
            assert!(widths[0] < widths[6] && widths[6] < widths[19]);
            assert!(widths[39] < widths[26] && widths[26] < widths[19]);
        }
    }

    #[test]
    fn click_during_expansion_opens_the_ring_on_each_edge() {
        for edge in [dock::Edge::Left, dock::Edge::Right, dock::Edge::Top, dock::Edge::Bottom] {
            let ctx = egui::Context::default();
            let mut rail = Rail::new(&ctx, None, Dock { edge, ..Dock::default() });
            let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
            pointer_frame(&mut rail, &ctx, &report, 0.0, None, None);
            let cursor = rail.last_frame.unwrap().center();
            let paint = |rail: &mut Rail, time, button| pointer_frame(rail, &ctx, &report, time, Some(cursor), button);
            paint(&mut rail, 0.02, None);
            paint(&mut rail, 0.05, None);
            let expanded_host = rail.window_frame.unwrap();
            assert!(rail.last_frame.unwrap().size().length() < expanded_host.size().length());
            paint(&mut rail, 0.07, Some(true));
            paint(&mut rail, 0.09, Some(false));
            assert!(rail.selected.as_ref().is_some_and(|s| s.provider == ProviderId::Grok), "{edge:?}");
            assert_eq!(rail.window_frame, Some(expanded_host));
        }
    }

    fn pointer_frame(
        rail: &mut Rail,
        ctx: &egui::Context,
        report: &UsageReport,
        time: f64,
        cursor: Option<Pos2>,
        button: Option<bool>,
    ) {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        let frame = rail.window_frame.unwrap_or(screen);
        let mut input = RawInput {
            time: Some(time),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, frame.size())),
            ..Default::default()
        };
        input.viewports.get_mut(&ViewportId::ROOT).unwrap().inner_rect = Some(frame);
        if let Some(point) = cursor {
            let pos = point - frame.min.to_vec2();
            input.events.push(Event::PointerMoved(pos));
            if let Some(pressed) = button {
                input.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
        }
        ctx.run_ui(input, |ui| {
            rail.show(ui, report, &[screen]);
        })
        .textures_delta
        .clear();
    }

    #[test]
    fn stationary_hover_survives_resize_without_another_pointer_event() {
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        for edge in [dock::Edge::Left, dock::Edge::Right, dock::Edge::Top, dock::Edge::Bottom] {
            for tucked in [false, true] {
                let ctx = egui::Context::default();
                let mut rail = Rail::new(&ctx, None, Dock { edge, tucked, peek: true, ..Dock::default() });
                pointer_frame(&mut rail, &ctx, &report, 0.0, None, None);
                let cursor = rail.last_frame.unwrap().center();
                pointer_frame(&mut rail, &ctx, &report, 0.1, Some(cursor), None);
                let mut thickness = rail.last_frame.unwrap().size().min_elem();
                for i in 1..=90 {
                    pointer_frame(&mut rail, &ctx, &report, 0.1 + f64::from(i) / 60.0, None, None);
                    let current = rail.last_frame.unwrap().size().min_elem();
                    assert!(current >= thickness, "{edge:?}, tucked={tucked}");
                    thickness = current;
                }
                assert_eq!(thickness, if edge.vertical() { 66.0 } else { 62.0 });
            }
        }
    }

    #[test]
    fn slow_push_to_retuck_starts_a_fresh_hover_delay() {
        let ctx = egui::Context::default();
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let mut rail = Rail::new(&ctx, None, Dock { tucked: true, peek: true, ..Dock::default() });
        pointer_frame(&mut rail, &ctx, &report, 0.0, None, None);
        let tick = rail.last_frame.unwrap().center();
        pointer_frame(&mut rail, &ctx, &report, 0.1, Some(tick), None);
        pointer_frame(&mut rail, &ctx, &report, 0.6, None, None);
        pointer_frame(&mut rail, &ctx, &report, 0.9, None, None);
        let peek = rail.last_frame.unwrap();
        assert_eq!(peek.width(), 66.0);
        let grab = peek.center();
        pointer_frame(&mut rail, &ctx, &report, 1.0, Some(grab), Some(true));
        for i in 1..=8 {
            let point = grab + vec2(4.0 * i as f32, 0.0);
            pointer_frame(&mut rail, &ctx, &report, 1.0 + f64::from(i) * 0.05, Some(point), None);
        }
        let edge = peek.right_center() - vec2(1.0, 0.0);
        pointer_frame(&mut rail, &ctx, &report, 1.42, Some(edge), Some(false));
        assert!(rail.dock.tucked);
        for i in 1..=20 {
            pointer_frame(&mut rail, &ctx, &report, 1.42 + f64::from(i) / 60.0, None, None);
        }
        assert_eq!(rail.last_frame.unwrap().width(), 9.0);
        pointer_frame(&mut rail, &ctx, &report, 1.90, None, None);
        pointer_frame(&mut rail, &ctx, &report, 2.15, None, None);
        assert_eq!(rail.last_frame.unwrap().width(), peek.width());
    }

    #[test]
    fn fast_drag_keeps_a_peeked_rail_under_the_pointer_until_release() {
        use dock::Edge::*;
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        for (edge, step) in
            [(Right, vec2(-80.0, 0.0)), (Left, vec2(80.0, 0.0)), (Top, vec2(0.0, 80.0)), (Bottom, vec2(0.0, -80.0))]
        {
            let ctx = egui::Context::default();
            let mut rail = Rail::new(&ctx, None, Dock { edge, tucked: true, peek: true, ..Dock::default() });
            pointer_frame(&mut rail, &ctx, &report, 0.0, None, None);
            let start = rail.last_frame.unwrap().center();
            pointer_frame(&mut rail, &ctx, &report, 0.1, Some(start), None);
            for i in 1..=60 {
                pointer_frame(&mut rail, &ctx, &report, 0.1 + f64::from(i) / 60.0, None, None);
            }
            let peeked = rail.last_frame.unwrap();
            assert_eq!(peeked.size().min_elem(), if edge.vertical() { 66.0 } else { 62.0 });
            let grab = peeked.center();
            pointer_frame(&mut rail, &ctx, &report, 1.2, Some(grab), Some(true));
            for i in 1..=8 {
                let delta = step * i as f32;
                pointer_frame(&mut rail, &ctx, &report, 1.2 + f64::from(i) / 60.0, Some(grab + delta), None);
                assert_eq!(rail.last_frame.unwrap(), peeked.translate(delta), "{edge:?}, drag frame {i}");
            }
            pointer_frame(&mut rail, &ctx, &report, 1.35, Some(grab + step * 8.0), Some(false));
            assert!(rail.press.is_none() && !rail.dock.tucked);
        }
    }

    #[test]
    fn hover_expansion_rounds_the_current_frame_while_waiting_for_the_resize() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        let collapsed = Rect::from_min_size(Pos2::ZERO, vec2(40.0, 178.0));
        let mut rail = Rail::new(&ctx, None, Dock::default());
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let input = RawInput {
            screen_rect: Some(collapsed),
            events: vec![Event::PointerMoved(collapsed.center())],
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            rail.show(ui, &report, &[screen]);
        });
        output.textures_delta.clear();
        assert!(rail.last_frame.unwrap().width() > collapsed.width());
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Rect(rect)
            if rect.rect == collapsed && rect.corner_radius == egui::CornerRadius::same(20))));
    }

    #[test]
    fn desktop_ring_buttons_expose_each_pools_core_sentence_and_health() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        for scenario in [Scenario::Typical, Scenario::Trouble, Scenario::NearLimit, Scenario::FirstLaunch] {
            for remaining in [true, false] {
                let ctx = egui::Context::default();
                ctx.enable_accesskit();
                let mut rail = Rail::new(&ctx, None, Dock { remaining, ..Dock::default() });
                let report = StubService::new(scenario, Duration::ZERO).report(SystemTime::now());
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    rail.show(ui, &report, &[screen]);
                });
                out.textures_delta.clear();
                let tree = out.platform_output.accesskit_update.unwrap();
                for p in &report.providers {
                    for r in &p.rings {
                        let reading = Reading { provider: p, ring: r, remaining };
                        let prefix = format!("{} · Open usage card.", reading.name());
                        let (_, node) = tree
                            .nodes
                            .iter()
                            .find(|(_, n)| n.label().is_some_and(|name| name.starts_with(&prefix)))
                            .unwrap();
                        assert_eq!(node.role(), egui::accesskit::Role::Button);
                        assert!(node.supports_action(egui::accesskit::Action::Click));
                        let label = node.label().unwrap();
                        let sentence = if remaining { &r.spoken_left } else { &r.spoken_used };
                        assert!(label.contains(if sentence.is_empty() { "usage unavailable" } else { sentence }));
                        if let Some(message) = &p.health_message {
                            assert!(label.contains(message));
                        }
                    }
                }
                let (target, _) = tree
                    .nodes
                    .iter()
                    .find(|(_, n)| n.label().is_some_and(|s| s.starts_with("Claude · Open usage card.")))
                    .unwrap();
                let mut action = None;
                let mut out = ctx.run_ui(
                    egui::RawInput { events: vec![crate::tests::click(*target)], ..Default::default() },
                    |ui| {
                        action = rail.show(ui, &report, &[screen]);
                    },
                );
                out.textures_delta.clear();
                assert!(matches!(action, Some(Action::OpenCard(ProviderId::Claude, None))));
                let click_tree = out.platform_output.accesskit_update.unwrap();
                for (id, button) in tree.nodes.iter().filter(|(_, n)| n.role() == egui::accesskit::Role::Button) {
                    assert!(
                        click_tree.nodes.iter().any(|(other, n)| {
                            id == other && n.role() == button.role() && n.label() == button.label()
                        }),
                        "missing ring on the activation frame: {:?}",
                        button.label()
                    );
                }
            }
        }
    }

    #[test]
    fn tucked_rail_draws_only_known_ticks_and_only_distinct_limit_badges() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        for scenario in [Scenario::FirstLaunch, Scenario::NearLimit, Scenario::Trouble] {
            let ctx = egui::Context::default();
            let mut rail = Rail::new(&ctx, None, Dock { tucked: true, ..Dock::default() });
            let report = StubService::new(scenario, Duration::ZERO).report(SystemTime::now());
            let mut out = ctx.run_ui(Default::default(), |ui| {
                rail.show(ui, &report, &[screen]);
            });
            out.textures_delta.clear();
            let mut ticks = 0;
            let mut dots = 0;
            for p in &report.providers {
                for r in &p.rings {
                    if r.outer.and_then(|i| p.windows[i].percent_used).is_some() {
                        ticks += 1;
                        dots += usize::from(r.near_limit && !r.longest_limit_spent);
                    }
                }
            }
            assert_eq!(out.shapes.iter().filter(|s| matches!(s.shape, egui::Shape::LineSegment { .. })).count(), ticks);
            assert_eq!(out.shapes.iter().filter(|s| matches!(s.shape, egui::Shape::Circle(_))).count(), dots);
        }
    }

    #[test]
    fn hover_push_to_tuck_and_click_to_restore() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let mut rail = Rail::new(&ctx, Some(screen.center()), Dock::default());
        let mut frame = Rect::from_min_size(pos2(1160.0, 360.0), vec2(40.0, 178.0));
        let mut time = 0.0;
        let mut stationary = None;
        let mut paint = |rail: &mut Rail, mut events: Vec<Event>| {
            if events.is_empty()
                && let Some(point) = stationary
            {
                events.push(Event::PointerMoved(point));
            }
            for event in &mut events {
                match event {
                    Event::PointerMoved(p) => {
                        stationary = Some(*p);
                        *p -= frame.min.to_vec2();
                    }
                    Event::PointerButton { pos, .. } => *pos -= frame.min.to_vec2(),
                    Event::PointerGone => stationary = None,
                    _ => {}
                }
            }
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
            frame = rail.window_frame.unwrap();
            time += 0.25;
            rail.last_frame.unwrap()
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let compact = paint(&mut rail, vec![]);
        assert_eq!(compact.right(), screen.right());
        paint(&mut rail, vec![Event::PointerMoved(compact.center())]);
        let expanded = paint(&mut rail, vec![]);
        assert!(expanded.width() > compact.width() && expanded.height() > compact.height());
        let press = expanded.min + vec2(38.0, 40.0);
        paint(&mut rail, vec![Event::PointerMoved(press), button(press, true)]);
        let end = pos2(expanded.right() - 1.0, press.y);
        paint(&mut rail, vec![Event::PointerMoved(end), button(end, false)]);
        assert!(rail.dock.tucked);
        let tucked = paint(&mut rail, vec![Event::PointerGone]);
        assert!(tucked.width() < compact.width());
        assert_eq!(tucked.right(), screen.right());
        let tick = tucked.min + vec2(tucked.width() / 2.0, 16.0);
        rail.dock.peek = true;
        assert_eq!(paint(&mut rail, vec![Event::PointerMoved(tick)]).width(), tucked.width());
        paint(&mut rail, vec![]);
        paint(&mut rail, vec![]);
        assert!(paint(&mut rail, vec![]).width() > compact.width());
        assert!(rail.dock.tucked);
        paint(&mut rail, vec![Event::PointerGone]);
        assert_eq!(paint(&mut rail, vec![]).width(), tucked.width());
        paint(&mut rail, vec![]);
        paint(&mut rail, vec![Event::PointerMoved(tick), button(tick, true)]);
        paint(&mut rail, vec![button(tick, false)]);
        assert!(!rail.dock.tucked);
    }
}
