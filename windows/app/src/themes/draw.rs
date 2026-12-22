//! A theme's panels, rings, bars and letters. `classic.rs`, `ring.rs` and `usage.rs` come here when the palette carries a
//! theme; `pulse_core::themes::paint` makes the pictures, which stay as textures until what they show changes.

use super::look::Dress;
use crate::dock::Edge;
use crate::palette::{CLEAR, Palette, TEXTURE_TINT, rgba as color, veil};
use crate::ring::Marks;
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Shape, TextureHandle, Ui, Vec2, pos2, vec2};
use pulse_core::ProviderId;
use pulse_core::themes::paint::{self, Canvas, Mask, RingBox};
use pulse_core::themes::skin::{Groove, SkinShadow};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, LazyLock, Mutex};

/// The Glass theme's black over the live desktop. Windows gives a window like Pulse's no blur, so much lighter than this
/// and a bright window behind it takes the words; the Mac's is 0.65 over its blur.
pub const VEIL: f32 = 0.65;

/// `VEIL`, or what `PULSE_VEIL` says while `PULSE_STUB` shows sample numbers, so one build can show several.
fn veil_strength(stub: Option<&OsStr>, asked: Option<&OsStr>) -> f32 {
    let asked = stub.and(asked).and_then(|v| v.to_str()?.parse().ok());
    asked.filter(|v| (0.0..=1.0).contains(v)).unwrap_or(VEIL)
}

// MARK: textures

/// Pictures unused for this long go once there are more than `KEPT`.
const IDLE: f64 = 5.0;
const KEPT: usize = 48;

type Shelf = Arc<Mutex<HashMap<u64, (TextureHandle, f64)>>>;

fn texture(ctx: &egui::Context, key: impl Hash, make: impl FnOnce() -> Canvas) -> TextureHandle {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    let key = hasher.finish();
    let now = ctx.input(|i| i.time);
    let shelf = ctx.data_mut(|d| d.get_temp_mut_or_default::<Shelf>(egui::Id::unique("theme textures")).clone());
    let mut shelf = shelf.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((texture, used)) = shelf.get_mut(&key) {
        *used = now;
        return texture.clone();
    }
    if shelf.len() >= KEPT {
        shelf.retain(|_, (_, used)| (now - *used).abs() < IDLE);
    }
    let canvas = make();
    let image = egui::ColorImage::from_rgba_premultiplied([canvas.width, canvas.height], &canvas.premultiplied());
    let texture = ctx.load_texture("theme", image, egui::TextureOptions::LINEAR);
    shelf.insert(key, (texture.clone(), now));
    texture
}

fn put(painter: &Painter, texture: &TextureHandle, rect: Rect) {
    painter.image(texture.id(), rect, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), TEXTURE_TINT);
}

fn address<T>(value: &T) -> usize {
    std::ptr::from_ref(value) as usize
}

// MARK: panels

/// A panel's shape: its whole rectangle, the body without the tail, and the tail's corners.
struct Panel {
    rect: Rect,
    body: Rect,
    outline: Vec<Pos2>,
    tail: Option<[Pos2; 3]>,
}

impl Panel {
    fn new(rect: Rect, radius: f32, tail: Option<(Edge, Pos2)>) -> Self {
        let body = tail.map_or(rect, |(edge, _)| rect - crate::classic::tail_margin(edge));
        let (outline, tail) = crate::classic::bubble_outline(body, radius, tail);
        Self { rect, body, outline, tail }
    }

    /// Fills the shape with one colour, or with a picture laid over the whole rectangle.
    fn fill(&self, painter: &Painter, radius: f32, picture: Option<egui::TextureId>, tint: Color32) {
        let uv = |p: Pos2| ((p - self.rect.min) / self.rect.size()).to_pos2();
        let mut body = egui::epaint::RectShape::filled(self.body, radius, tint);
        if let Some(id) = picture {
            body = body.with_texture(id, Rect::from_min_max(uv(self.body.min), uv(self.body.max)));
        }
        painter.add(body);
        if let Some(points) = self.tail {
            let mut mesh = egui::Mesh::with_texture(picture.unwrap_or_default());
            for p in points {
                let uv = if picture.is_some() { uv(p) } else { egui::epaint::WHITE_UV };
                mesh.vertices.push(egui::epaint::Vertex { pos: p, uv, color: tint });
            }
            mesh.add_triangle(0, 1, 2);
            painter.add(mesh);
        }
    }
}

/// The surface under a panel's contents. A window has square corners and no rim: `radius` 0.
pub fn surface(ui: &Ui, rect: Rect, radius: f32, tail: Option<(Edge, Pos2)>, dress: &'static Dress) {
    let painter = ui.painter();
    let fill = Palette::dressed(dress).surface;
    let panel = Panel::new(rect, radius, tail);
    if radius == 0.0 {
        panel.fill(painter, radius, None, fill);
    } else if let Some(backdrop) = &dress.backdrop {
        match backdrop.texture(ui, rect.size()) {
            Some(picture) => panel.fill(painter, radius, Some(picture.id()), TEXTURE_TINT),
            None => panel.fill(painter, radius, None, fill),
        }
    } else if let Some(groove) = &dress.skin.groove {
        put(painter, &slab(ui, &panel, groove), rect);
    } else if dress.skin.glass == Some(true) {
        static STRENGTH: LazyLock<f32> = LazyLock::new(|| {
            veil_strength(std::env::var_os("PULSE_STUB").as_deref(), std::env::var_os("PULSE_VEIL").as_deref())
        });
        panel.fill(painter, radius, None, veil(*STRENGTH));
    } else {
        panel.fill(painter, radius, None, fill);
    }
}

/// While a panel changes size it's drawn at a pixel to the point, and in full once it rests.
fn slab(ui: &Ui, panel: &Panel, groove: &Groove) -> TextureHandle {
    let ctx = ui.ctx();
    let size = panel.rect.size();
    let window = egui::Id::unique(("slab size", ctx.viewport_id(), ui.unique_id()));
    let last = ctx.data_mut(|d| {
        let last = d.get_temp_mut_or_insert_with(window, || size);
        std::mem::replace(last, size)
    });
    let resting = (last - size).abs().max_elem() < 0.01;
    if !resting {
        ctx.request_repaint();
    }
    let scale = if resting { ctx.pixels_per_point() } else { 1.0 };
    let at = |p: Pos2| (((p.x - panel.rect.min.x) * scale) as f64, ((p.y - panel.rect.min.y) * scale) as f64);
    let points: Vec<(f64, f64)> = panel.outline.iter().map(|p| at(*p)).collect();
    let (left, top) = at(panel.body.min);
    let (right, bottom) = at(panel.body.max);
    let pixels = |side: f32| (side * scale).round().max(1.0) as usize;
    let key: Vec<i64> = points.iter().flat_map(|p| [p.0, p.1]).map(|v| (v * 8.0).round() as i64).collect();
    texture(ctx, ("slab", address(groove), pixels(size.x), pixels(size.y), key), || {
        let shape = Mask::polygon(pixels(size.x), pixels(size.y), &points);
        // The window ends where the slab does, so there's no room for the shadow it would cast.
        paint::slab(groove, &shape, [left, top, right - left, bottom - top], f64::from(scale), false)
    })
}

/// A flat theme's gloss and rim, over the contents. A slab has neither.
pub fn finish(
    ui: &Ui,
    rect: Rect,
    radius: f32,
    gloss: &TextureHandle,
    rim: bool,
    tail: Option<(Edge, Pos2)>,
    dress: &'static Dress,
) {
    if dress.skin.groove.is_some() {
        return;
    }
    let panel = Panel::new(rect, radius, tail);
    if dress.skin.gloss != Some(false) {
        panel.fill(ui.painter(), radius, Some(gloss.id()), TEXTURE_TINT);
    }
    if !rim {
        return;
    }
    let stroke = match &dress.skin.border {
        Some(border) => egui::epaint::PathStroke::new(1.0, color(border.srgb8())),
        None => crate::classic::lit_rim(rect),
    };
    ui.painter().add(Shape::closed_line(panel.outline, stroke.inside()));
}

// MARK: letters

/// Where the letters drawn from now on begin, for `letters`.
pub fn before_letters(ui: &Ui) -> usize {
    ui.ctx().graphics(|g| g.get(ui.layer_id()).map_or(0, |list| list.next_idx().0))
}

/// Embosses what was written since `start` on a slab, or backs it on a wallpaper. Nothing on any other surface.
pub fn letters(ui: &Ui, start: usize, palette: Palette) {
    let Some(dress) = palette.dress else { return };
    let shadows: Vec<(Vec2, bool, Color32)> = if let Some(groove) = &dress.skin.groove {
        // The first is the nearest. Their blur is a fraction of a pixel at these sizes.
        let shadow = |s: &SkinShadow| (vec2(s.x as f32, s.y as f32), true, tint(s));
        groove.type_.iter().rev().map(shadow).collect()
    } else if dress.backdrop.is_some() {
        let back = palette.backing();
        let ring = |radius: f32, n: usize| {
            (0..n).map(move |i| (Vec2::angled(std::f32::consts::TAU * i as f32 / n as f32) * radius, false, back))
        };
        ring(1.8, 10).chain(ring(0.9, 6)).collect()
    } else {
        return;
    };
    ui.ctx().graphics_mut(|g| {
        let Some(list) = g.get_mut(ui.layer_id()) else { return };
        for i in start..list.next_idx().0 {
            list.mutate_shape(egui::layers::ShapeIdx(i), |clipped| {
                let Shape::Text(text) = &clipped.shape else { return };
                let em = text.galley.job.sections.first().map_or(14.0, |s| s.format.font_id.size);
                let copy = |(offset, ems, colour): &(Vec2, bool, Color32)| {
                    let mut copy = text.clone().with_override_text_color(*colour);
                    copy.pos += *offset * if *ems { em } else { 1.0 };
                    copy.underline = egui::Stroke::NONE;
                    Shape::Text(copy)
                };
                let mut stack: Vec<Shape> = shadows.iter().map(copy).collect();
                stack.push(clipped.shape.clone());
                clipped.shape = Shape::Vec(stack);
            });
        }
    });
}

fn tint(s: &SkinShadow) -> Color32 {
    s.colour.as_ref().map_or(CLEAR, |c| color(c.srgb8())).gamma_multiply(s.opacity as f32)
}

// MARK: rings and bars

/// What a sculpted ring shows, its values from 0 to 100.
#[derive(Clone, Copy, Default)]
pub struct Dial<'a> {
    pub outer: f32,
    pub inner: Option<f32>,
    /// The hub stands in the middle.
    pub hub: bool,
    /// The cap disc's level.
    pub disc: Option<f32>,
    pub mark: Option<(&'a Marks, ProviderId, Option<&'a str>)>,
}

/// Rings are drawn at the rail's two sizes and scaled between them, so a growing rail draws nothing anew.
fn drawn_size(size: f32) -> f32 {
    if size <= 30.0 { 28.0 } else { 52.0 }
}

pub fn dial(painter: &Painter, center: Pos2, size: f32, dial: Dial, colour: Color32, groove: &Groove) {
    let ctx = painter.ctx();
    let pixels = drawn_size(size) * ctx.pixels_per_point();
    let place = RingBox::new(f64::from(pixels), dial.inner.is_some());
    let rect = Rect::from_center_size(center, Vec2::splat(size * place.side() as f32 / pixels));
    let key = (address(groove), pixels.to_bits(), dial.inner.is_some());
    put(painter, &texture(ctx, ("under", key), || paint::ring_under(groove, place)), rect);
    let inner = dial.inner.unwrap_or_default();
    if dial.outer > 0.0 || inner > 0.0 {
        let values = (dial.outer.to_bits(), inner.to_bits());
        let lit = texture(ctx, ("colour", key, colour, values), || {
            let colour = colour.to_srgba_unmultiplied();
            paint::ring_colour(groove, place, colour, f64::from(dial.outer), f64::from(inner))
        });
        put(painter, &lit, rect);
    }
    let level = dial.disc.map(|v| v / 100.0);
    let mark = dial.mark.map(|(_, id, pool)| (id, pool));
    let over = texture(ctx, ("over", key, dial.hub, level.map(f32::to_bits), mark), || {
        let side = f64::from(pixels) * if dial.inner.is_some() { 0.38 } else { 0.4 };
        let marks = dial.mark.map(|(marks, id, pool)| marks.pictures(id, pool, side, groove.on_face.srgb8()));
        paint::ring_over(groove, place, dial.hub, level.map(f64::from), &marks.unwrap_or_default())
    });
    put(painter, &over, rect);
}

/// A disc standing on the slab: an agent's bubble, or a ring's badge. `fill` is the theme's own when there's none.
pub fn bubble(painter: &Painter, center: Pos2, diameter: f32, fill: Option<Color32>, groove: &Groove) {
    let scale = painter.ctx().pixels_per_point();
    let fill = fill.map_or_else(|| paint::bubble_fill(groove), |c| c.to_srgba_unmultiplied());
    let pixels = (diameter * scale).round();
    let disc = texture(painter.ctx(), ("bubble", address(groove), pixels.to_bits(), scale.to_bits(), fill), || {
        paint::bubble(groove, f64::from(pixels), f64::from(scale), fill)
    });
    put(painter, &disc, Rect::from_center_size(center, disc.resolution_vec2() / scale));
}

/// A card's bar, `rect` high as the theme's slot.
pub fn bar(painter: &Painter, rect: Rect, percent: f32, colour: Color32, groove: &Groove) {
    let scale = painter.ctx().pixels_per_point();
    let key = ("bar", address(groove), rect.width().to_bits(), scale.to_bits(), percent.to_bits(), colour);
    let bar = texture(painter.ctx(), key, || {
        let colour = colour.to_srgba_unmultiplied();
        paint::bar(groove, f64::from(rect.width()), f64::from(scale), f64::from(percent), colour)
    });
    let corner = rect.min - Vec2::splat(paint::BAR_MARGIN as f32);
    put(painter, &bar, Rect::from_min_size(corner, bar.resolution_vec2() / scale));
}

/// A logo on a card, raised off a slab.
pub fn logo(
    painter: &Painter,
    marks: &Marks,
    id: ProviderId,
    pool: Option<&str>,
    center: Pos2,
    size: f32,
    palette: Palette,
) {
    let Some(groove) = palette.groove() else {
        return marks.paint(painter, id, pool, center, size, palette.primary);
    };
    let scale = painter.ctx().pixels_per_point();
    let ink = palette.primary.to_srgba_unmultiplied();
    let picture =
        texture(painter.ctx(), ("logo", address(groove), size.to_bits(), scale.to_bits(), id, pool, ink), || {
            let marks = marks.pictures(id, pool, f64::from(size * scale), ink);
            paint::raised(groove, &marks, f64::from(size * scale), f64::from(scale))
        });
    put(painter, &picture, Rect::from_center_size(center, picture.resolution_vec2() / scale));
}

/// A later window's bar: its colour halfway to the slot's.
pub fn second_bar(colour: Color32, groove: &Groove) -> Color32 {
    colour.lerp_to_gamma(color(groove.second_bar_ground.srgb8()), 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::tests::painted_shapes;
    use pulse_core::themes::built_ins;

    #[test]
    fn only_sample_numbers_can_have_another_veil() {
        let asked = |stub: Option<&str>, veil: &str| veil_strength(stub.map(OsStr::new), Some(OsStr::new(veil)));
        assert_eq!(asked(Some("typical"), "0.8"), 0.8);
        assert_eq!(asked(None, "0.8"), VEIL, "real use");
        assert_eq!(asked(Some("typical"), "dark"), VEIL);
        assert_eq!(asked(Some("typical"), "7"), VEIL);
    }

    #[test]
    fn each_built_in_has_its_own_kind_of_surface() {
        let mut kinds = [0; 3];
        for theme in built_ins().iter().filter(|t| t.id != "classic-solid") {
            for dark in [false, true] {
                let palette = Palette::of(crate::themes::look::tests::wearing(&theme.id), dark);
                let Some(dress) = palette.dress else { continue };
                let rect = Rect::from_min_size(pos2(5.0, 5.0), vec2(44.0, 94.0));
                let mut out =
                    egui::Context::default().run_ui(Default::default(), |ui| surface(ui, rect, 22.0, None, dress));
                out.textures_delta.clear();
                let look = &theme.file.look;
                let (kind, fill) = if look.groove.is_some() {
                    (0, None) // a picture
                } else if look.glass == Some(true) {
                    (1, Some(veil(VEIL)))
                } else {
                    (2, Some(color(look.ground().srgb8()).to_opaque()))
                };
                kinds[kind] += 1;
                let found = painted_shapes(&out).iter().any(|shape| match shape {
                    Shape::Rect(r) => r.rect == rect && Some(r.fill) == fill && r.brush.is_none(),
                    Shape::Mesh(m) => m.calc_bounds() == rect && fill.is_none() && m.texture_id != Default::default(),
                    _ => false,
                });
                assert!(found, "{} dark={dark}: {:?}", theme.id, painted_shapes(&out));
            }
        }
        assert!(kinds.iter().all(|n| *n > 0), "a kind went untested: {kinds:?}");
    }
}
