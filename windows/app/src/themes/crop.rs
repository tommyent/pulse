//! "Adjust wallpaper crop": which part of a look's picture the panels show.

use super::browser::{returned, sheet, title, trailing, wrapped};
use super::wallpaper::{Backdrop, small};
use crate::palette::{self, Palette, TEXTURE_TINT};
use crate::ring::{Marks, Reading};
use crate::settings::{caption, divider};
use eframe::egui::{self, Key, Modifiers, Pos2, Rect, TextureHandle, Ui, Vec2, epaint::RectShape, pos2, vec2};
use pulse_core::themes::ColorScheme;
use pulse_core::themes::glass::{GlassLevel, Picture, WallpaperCrop};
use std::sync::Arc;

const WHOLE: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));

/// Where a drag took hold: the pointer then, and the outline's middle from it.
struct Grab {
    from: Pos2,
    offset: Vec2,
}

pub struct Editor {
    pub slot: ColorScheme,
    pub draft: WallpaperCrop,
    level: GlassLevel,
    picture: Arc<Picture>,
    rail: Vec2,
    whole: Option<TextureHandle>,
    grab: Option<Grab>,
    /// The rail's preview follows the draft ten times a second.
    shown: Option<(Backdrop, f64)>,
    last: Option<TextureHandle>,
    opened: bool,
}

pub enum Answer {
    Cancel,
    Done,
}

/// The crop with its part's middle at `focus`.
fn moved(crop: &WallpaperCrop, focus: (f64, f64)) -> WallpaperCrop {
    WallpaperCrop::new((focus.0.clamp(0.0, 1.0), focus.1.clamp(0.0, 1.0)), crop.zoom(), crop.rotated)
}

/// The middle of the part that shows, from the picture's top left, 0 to 1. The focus may lie nearer the edge.
fn middle(crop: &WallpaperCrop, picture: (f64, f64), rail: (f64, f64)) -> (f64, f64) {
    let part = crop.rect(picture, rail);
    ((part.x + part.width / 2.0) / picture.0, (part.y + part.height / 2.0) / picture.1)
}

/// One step of an arrow key: a hundredth of the picture, only where there's room to move.
fn nudged(crop: &WallpaperCrop, picture: (f64, f64), rail: (f64, f64), dx: f64, dy: f64) -> WallpaperCrop {
    let part = crop.rect(picture, rail);
    let at = middle(crop, picture, rail);
    let mut focus = crop.focus;
    if dx != 0.0 && part.width < picture.0 {
        focus.0 = at.0 + dx * 0.01;
    }
    if dy != 0.0 && part.height < picture.1 {
        focus.1 = at.1 + dy * 0.01;
    }
    moved(crop, focus)
}

fn in_capsule(rect: Rect, p: Pos2) -> bool {
    let radius = rect.size().min_elem() / 2.0;
    let spine = rect.shrink(radius);
    p.distance(spine.clamp(p)) <= radius
}

impl Editor {
    pub fn new(slot: ColorScheme, draft: WallpaperCrop, level: GlassLevel, picture: Arc<Picture>, rail: Vec2) -> Self {
        Self { slot, draft, level, picture, rail, whole: None, grab: None, shown: None, last: None, opened: false }
    }

    fn picture_size(&self) -> (f64, f64) {
        (self.picture.width as f64, self.picture.height as f64)
    }

    fn rail_size(&self) -> (f64, f64) {
        (f64::from(self.rail.x), f64::from(self.rail.y))
    }

    pub fn draw(&mut self, ui: &Ui, marks: &Marks, reading: &Reading<'_>, palette: Palette) -> Option<Answer> {
        let window = ui.ctx().content_rect().size();
        let (width, height) = ((window.x - 60.0).min(560.0), (window.y - 270.0).clamp(120.0, 260.0));
        let mut answer = None;
        let stays = sheet(ui, "wallpaper crop", width, |ui| {
            title(ui, "Adjust wallpaper crop", 20.0);
            let about =
                "Drag to choose a detail for the rail, cards, and menu. The outline shows how it fits the rail.";
            wrapped(ui, caption(ui, about).size(14.0));
            ui.add_space(6.0);
            let across = if self.rail.x > self.rail.y { 202.0 } else { 110.0 };
            let (row, _) = ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
            let left = Rect::from_min_size(row.min, vec2(width - 18.0 - across, height));
            self.part(ui, left);
            let right = Rect::from_min_max(pos2(row.right() - across, row.top()), row.max);
            self.rail(ui, right, marks, reading, palette);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Zoom");
                let mut percent = (self.draft.zoom() * 100.0).round();
                ui.spacing_mut().slider_width = (ui.available_width() - 60.0).max(80.0);
                let range = WallpaperCrop::ZOOM.start() * 100.0..=WallpaperCrop::ZOOM.end() * 100.0;
                let slider = ui.add(egui::Slider::new(&mut percent, range).step_by(1.0).show_value(false));
                ui.ctx().accesskit_node_builder(slider.id, |n| n.set_label("Wallpaper zoom, percent"));
                if slider.changed() {
                    let focus = middle(&self.draft, self.picture_size(), self.rail_size());
                    self.draft = WallpaperCrop::new(focus, percent / 100.0, self.draft.rotated);
                }
                trailing(ui, |ui| {
                    ui.label(format!("{percent:.0}%"));
                });
            });
            ui.checkbox(&mut self.draft.rotated, "Rotate crop 90°")
                .on_hover_text("Turn the selected part of the wallpaper a quarter turn counterclockwise.");
            divider(ui);
            ui.horizontal(|ui| {
                if ui.button("Center").clicked() {
                    self.draft.focus = WallpaperCrop::MIDDLE;
                    ui.memory_mut(|m| m.request_focus(egui::Id::unique("wallpaper part")));
                }
                let on_part = ui.memory(|m| m.has_focus(egui::Id::unique("wallpaper part")));
                let entered = returned(ui) || (on_part && ui.input(|i| i.key_pressed(Key::Enter)));
                trailing(ui, |ui| {
                    if ui.button("Done").clicked() || entered {
                        answer = Some(Answer::Done);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(Answer::Cancel);
                    }
                });
            });
        });
        if stays { answer } else { Some(Answer::Cancel) }
    }

    /// The whole picture, dimmed but for the part the rail shows.
    fn part(&mut self, ui: &mut Ui, room: Rect) {
        let (w, h) = self.picture_size();
        let scale = (room.width() / w as f32).min(room.height() / h as f32);
        let at = Rect::from_center_size(room.center(), vec2(w as f32, h as f32) * scale);
        let id = egui::Id::unique("wallpaper part");
        let hold = ui.interact(at, id, egui::Sense::click_and_drag());
        hold.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Wallpaper crop"));
        if !std::mem::replace(&mut self.opened, true) {
            hold.request_focus();
        }
        let to_focus = |p: Pos2| {
            let part = (p - at.min) / at.size();
            (f64::from(part.x), f64::from(part.y))
        };
        let rail = self.rail_size();
        let part = |crop: &WallpaperCrop| {
            let part = crop.rect((w, h), rail);
            let min = vec2(part.x as f32, part.y as f32) * scale;
            Rect::from_min_size(at.min + min, vec2(part.width as f32, part.height as f32) * scale)
        };
        if let Some(p) = hold.interact_pointer_pos().filter(|_| hold.is_pointer_button_down_on()) {
            hold.request_focus();
            let outline = part(&self.draft);
            let offset = if in_capsule(outline, p) { outline.center() - p } else { Vec2::ZERO };
            let grab = self.grab.get_or_insert(Grab { from: p, offset });
            self.draft = moved(&self.draft, to_focus(p + grab.offset));
        } else if let Some(grab) = self.grab.take()
            && let Some(p) = ui.input(|i| i.pointer.latest_pos()).filter(|p| p.distance(grab.from) < 2.0)
        {
            self.draft = moved(&self.draft, to_focus(p)); // a click
        }
        if hold.has_focus() {
            let arrows = egui::EventFilter { vertical_arrows: true, horizontal_arrows: true, ..Default::default() };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, arrows));
            for (key, dx, dy) in [
                (Key::ArrowLeft, -1.0, 0.0),
                (Key::ArrowRight, 1.0, 0.0),
                (Key::ArrowUp, 0.0, -1.0),
                (Key::ArrowDown, 0.0, 1.0),
            ] {
                for _ in 0..ui.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, key)) {
                    self.draft = nudged(&self.draft, (w, h), rail, dx, dy);
                }
            }
        }
        let cursor = if self.grab.is_some() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab };
        hold.on_hover_cursor(cursor);

        if self.whole.is_none() {
            self.whole = small(ui.ctx(), &self.picture, at.size());
        }
        let Some(whole) = &self.whole else { return };
        let outline = part(&self.draft);
        let radius = outline.size().min_elem() / 2.0;
        let uv = |p: Pos2| ((p - at.min) / at.size()).to_pos2();
        let shown = Rect::from_min_max(uv(outline.min), uv(outline.max));
        let painter = ui.painter();
        painter.add(RectShape::filled(at, 8, palette::DIMMED).with_texture(whole.id(), WHOLE));
        painter.add(RectShape::filled(outline, radius, TEXTURE_TINT).with_texture(whole.id(), shown));
        for (width, color) in palette::CROP_OUTLINE {
            painter.rect_stroke(outline, radius, egui::Stroke::new(width, color), egui::StrokeKind::Middle);
        }
    }

    fn rail(&mut self, ui: &mut Ui, room: Rect, marks: &Marks, reading: &Reading<'_>, palette: Palette) {
        let across = if self.rail.x > self.rail.y { 200.0 } else { 108.0 };
        let scale = (across / self.rail.x).min((room.height() - 54.0) / self.rail.y).min(1.5);
        let center = room.center() - vec2(0.0, 12.0);
        let rail = Rect::from_center_size(center, self.rail * scale);
        let now = ui.input(|i| i.time);
        let due = self.shown.as_ref().is_none_or(|(b, since)| b.crop != self.draft && now - since >= 0.1);
        if due && let Some(backdrop) = Backdrop::new(&self.picture, self.draft, self.level) {
            self.shown = Some((backdrop, now));
        }
        if let Some((backdrop, _)) = &self.shown {
            if backdrop.crop != self.draft {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
            self.last = backdrop.texture(ui, self.rail).or(self.last.take());
        }
        let radius = rail.size().min_elem() / 2.0;
        if let Some(texture) = &self.last {
            ui.painter().add(RectShape::filled(rail, radius, TEXTURE_TINT).with_texture(texture.id(), WHOLE));
        } else {
            ui.painter().rect_filled(rail, radius, palette.surface);
        }
        let ring = self.rail.min_elem().min(28.0) * scale;
        reading.paint(ui.painter(), marks, rail.center(), ring, palette);
        let label = egui::WidgetText::from(caption(ui, "Rail preview"));
        let label = label.into_galley(ui, None, f32::INFINITY, egui::TextStyle::Body);
        let under = pos2(room.center().x - label.size().x / 2.0, rail.bottom() + 8.0);
        ui.painter().galley(under, label, ui.visuals().text_color());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PICTURE: (f64, f64) = (1000.0, 500.0);
    const RAIL: (f64, f64) = (50.0, 100.0);

    #[test]
    fn arrows_start_from_what_shows_and_stop_where_there_is_no_room() {
        // The rail shows 250 of 1000 across and the full height, so a focus at the edge shows 0.125.
        let edge = WallpaperCrop::new((0.0, 0.5), 1.0, false);
        assert_eq!(middle(&edge, PICTURE, RAIL), (0.125, 0.5));
        assert_eq!(nudged(&edge, PICTURE, RAIL, 1.0, 0.0).focus, (0.135, 0.5));
        assert_eq!(nudged(&edge, PICTURE, RAIL, 0.0, 1.0).focus, (0.0, 0.5), "no room up or down");
        let zoomed = WallpaperCrop::new((0.5, 0.5), 2.0, false);
        assert_eq!(nudged(&zoomed, PICTURE, RAIL, 0.0, -1.0).focus, (0.5, 0.49));
    }

    #[test]
    fn a_capsule_has_round_ends() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(40.0, 100.0));
        assert!(in_capsule(rect, pos2(20.0, 1.0)) && in_capsule(rect, pos2(1.0, 50.0)));
        assert!(!in_capsule(rect, pos2(2.0, 2.0)));
    }
}
