//! Drawing on the CPU into a picture, in the terms the Mac's `GraphicsContext` uses: a still scene is drawn once and
//! kept as a texture, so a break leaves the GPU alone.

use eframe::egui::ColorImage;
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::filter_effects::{EdgeMode, Filter, FilterPrimitive};
use vello_cpu::kurbo::{Affine, BezPath, Cap, Ellipse, Join, Point, Rect, Shape, Stroke, Vec2};
use vello_cpu::peniko::{Fill, Gradient, InterpolationAlphaSpace};
use vello_cpu::{PaintType, Pixmap, RenderContext, RenderSettings, Resources};

pub type Color = AlphaColor<Srgb>;
pub const CLEAR: Color = Color::TRANSPARENT;
/// Fine enough for the unit shapes that are drawn scaled up.
const TOLERANCE: f64 = 1e-4;

pub fn rgb(hex: u32) -> Color {
    Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub fn white(alpha: f64) -> Color {
    Color::WHITE.with_alpha(alpha as f32)
}

pub fn black(alpha: f64) -> Color {
    Color::BLACK.with_alpha(alpha as f32)
}

pub fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(x, y, x + width, y + height)
}

pub fn oval(x: f64, y: f64, width: f64, height: f64) -> BezPath {
    Ellipse::from_rect(rect(x, y, width, height)).to_path(TOLERANCE)
}

pub fn circle(center: Point, radius: f64) -> BezPath {
    oval(center.x - radius, center.y - radius, 2.0 * radius, 2.0 * radius)
}

pub fn polygon(points: &[(f64, f64)]) -> BezPath {
    let mut path = lines(points.iter().map(|p| Point::from(*p)));
    path.close_path();
    path
}

pub fn lines(points: impl IntoIterator<Item = Point>) -> BezPath {
    let mut path = BezPath::new();
    for p in points {
        if path.elements().is_empty() { path.move_to(p) } else { path.line_to(p) }
    }
    path
}

/// `angle` clockwise from the top.
pub fn polar(angle: f64, radius: f64, center: Point) -> Point {
    center + Vec2::new(radius * angle.sin(), -radius * angle.cos())
}

/// SwiftUI fades to `.clear` through black: colour and alpha run separately, so a glow falls off faster than its alpha.
fn stops(gradient: Gradient, colors: &[Color]) -> Gradient {
    Gradient { interpolation_alpha_space: InterpolationAlphaSpace::Unpremultiplied, ..gradient }.with_stops(colors)
}

pub fn linear(colors: &[Color], from: (f64, f64), to: (f64, f64)) -> Gradient {
    stops(Gradient::new_linear(from, to), colors)
}

pub fn radial(colors: &[Color], center: (f64, f64), start: f64, end: f64) -> Gradient {
    stops(Gradient::new_two_point_radial(center, start as f32, center, end as f32), colors)
}

/// `at` moved to (`x`, `y`) and scaled there.
pub fn placed(at: Affine, x: f64, y: f64, fit: (f64, f64), scale: f64) -> Affine {
    at * Affine::translate((x, y)) * Affine::scale_non_uniform(fit.0 * scale, fit.1 * scale)
}

pub struct Pen {
    ctx: RenderContext,
}

impl Pen {
    pub fn new(width: usize, height: usize) -> Self {
        let side = |v: usize| v.clamp(1, usize::from(u16::MAX)) as u16;
        // on the calling thread, as epaint sets it: a pool per picture costs more than it saves
        let settings = RenderSettings { num_threads: 0, ..Default::default() };
        Self { ctx: RenderContext::new_with(side(width), side(height), settings) }
    }

    pub fn fill(&mut self, at: Affine, shape: &BezPath, paint: impl Into<PaintType>) {
        self.ctx.set_transform(at);
        self.ctx.set_paint(paint);
        self.ctx.fill_path(shape);
    }

    pub fn fill_rect(&mut self, at: Affine, shape: Rect, paint: impl Into<PaintType>) {
        self.ctx.set_transform(at);
        self.ctx.set_paint(paint);
        self.ctx.fill_rect(&shape);
    }

    /// Flat ends and sharp corners, as SwiftUI strokes by default.
    pub fn stroke(&mut self, at: Affine, shape: &BezPath, paint: impl Into<PaintType>, width: f64) {
        self.stroke_style(at, shape, paint, width, Cap::Butt);
    }

    pub fn stroke_style(&mut self, at: Affine, shape: &BezPath, paint: impl Into<PaintType>, width: f64, cap: Cap) {
        self.ctx.set_transform(at);
        self.ctx.set_paint(paint);
        self.ctx.set_stroke(Stroke::new(width).with_caps(cap).with_join(Join::Miter).with_miter_limit(10.0));
        self.ctx.stroke_path(shape);
    }

    pub fn stroke_round_joins(&mut self, at: Affine, shape: &BezPath, paint: impl Into<PaintType>, width: f64) {
        self.ctx.set_transform(at);
        self.ctx.set_paint(paint);
        self.ctx.set_stroke(Stroke::new(width).with_caps(Cap::Butt).with_join(Join::Round));
        self.ctx.stroke_path(shape);
    }

    /// Filled where an odd number of its outlines go round: a ring's hole stays open.
    pub fn fill_even_odd(&mut self, at: Affine, shape: &BezPath, paint: impl Into<PaintType>) {
        self.ctx.set_fill_rule(Fill::EvenOdd);
        self.fill(at, shape, paint);
        self.ctx.set_fill_rule(Fill::NonZero);
    }

    pub fn wash(&mut self, at: Affine, shape: &BezPath, colors: &[Color], from: (f64, f64), to: (f64, f64)) {
        self.fill(at, shape, linear(colors, from, to));
    }

    /// An oval glow, `x` by `y` in half-widths.
    pub fn halo(&mut self, at: Affine, center: (f64, f64), x: f64, y: f64, colors: &[Color]) {
        let at = at * Affine::translate(center) * Affine::scale_non_uniform(x, y);
        self.fill(at, &oval(-1.0, -1.0, 2.0, 2.0), radial(colors, (0.0, 0.0), 0.0, 1.0));
    }

    pub fn clipped(&mut self, at: Affine, shape: &BezPath, draw: impl FnOnce(&mut Self)) {
        self.ctx.set_transform(at);
        self.ctx.push_clip_path(shape);
        draw(self);
        self.ctx.pop_clip();
    }

    /// What `draw` draws, blurred: `radius` is the blur's standard deviation in `at`'s units, as SwiftUI's is.
    pub fn blurred(&mut self, at: Affine, radius: f64, draw: impl FnOnce(&mut Self)) {
        self.ctx.set_transform(at);
        let blur = FilterPrimitive::gaussian_blur(radius as f32, EdgeMode::None);
        self.ctx.push_filter_layer(Filter::from_primitive(blur));
        draw(self);
        self.ctx.pop_layer();
    }

    /// What `draw` draws, faded as one piece.
    pub fn faded(&mut self, opacity: f64, draw: impl FnOnce(&mut Self)) {
        self.ctx.push_opacity_layer(opacity as f32);
        draw(self);
        self.ctx.pop_layer();
    }

    /// Hard-edged pixels from here on, or smooth edges again.
    pub fn smooth(&mut self, on: bool) {
        self.ctx.set_aliasing_threshold((!on).then_some(127));
    }

    pub fn finish(mut self) -> ColorImage {
        let (width, height) = (self.ctx.width(), self.ctx.height());
        let mut picture = Pixmap::new(width, height);
        self.ctx.flush();
        self.ctx.render(&mut picture, &mut Resources::new());
        ColorImage::from_rgba_premultiplied([width.into(), height.into()], picture.data_as_u8_slice())
    }
}
