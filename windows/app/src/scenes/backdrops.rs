//! The break screen's fourteen backgrounds, computed as the Mac computes them (`Sources/Pulse/BreakBackdrops.swift`):
//! the same seeds, shapes and colours at any size. `plate` is the still part, drawn once a break; Dusk, Eclipse and
//! After the Ferry add small pictures over it that follow the clock.

use super::raster::{
    CLEAR, Color, Pen, black, circle, linear, lines, oval, placed, polar, polygon, radial, rect, rgb, white,
};
use super::tricks::SplitMix;
use eframe::egui::{self, Color32, ColorImage, pos2, vec2};
use pulse_core::breaks::{Backdrop, Colors};
use std::f64::consts::PI;
use vello_cpu::kurbo::{Affine, Arc, BezPath, Cap, Point, RoundedRect, Shape, Vec2};
use vello_cpu::peniko::Gradient;

const WHOLE: (f64, f64) = (1.0, 1.0);

/// A picture placed on the screen, in points.
pub struct Layer {
    pub rect: egui::Rect,
    pub image: ColorImage,
}

/// The break's colours as the backgrounds use them: a light glow is taken down so the words stay readable on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    glow: u32,
    bar: u32,
}

impl Ink {
    pub fn new(colors: Colors) -> Self {
        let [r, g, b] = channels(colors.glow);
        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let glow = if luma > 112.0 { mix(0, colors.glow, 112.0 / luma) } else { colors.glow };
        Self { glow, bar: colors.bar }
    }

    fn glow(self) -> Color {
        rgb(self.glow)
    }

    pub fn light(self) -> Color {
        rgb(self.bar)
    }

    pub fn bar(self) -> Color32 {
        let [r, g, b] = channels(self.bar);
        Color32::from_rgb(r as u8, g as u8, b as u8)
    }

    fn shade(self, t: f64) -> Color {
        self.shade_on(t, 0x0B0C12)
    }

    fn shade_on(self, t: f64, ground: u32) -> Color {
        rgb(mix(ground, self.glow, t))
    }

    fn print(self, t: f64) -> Color {
        rgb(mix(0x121318, self.bar, t))
    }

    /// The glow turned `hue` degrees around the wheel, `lift` brighter but no brighter than `cap`.
    fn shifted(self, hue: f64, lift: f64, cap: f64) -> Color {
        let [r, g, b] = channels(self.glow).map(|v| v / 255.0);
        let high = r.max(g).max(b);
        let span = high - r.min(g).min(b);
        let sixth = if span == 0.0 {
            0.0
        } else if high == r {
            ((g - b) / span).rem_euclid(6.0)
        } else if high == g {
            (b - r) / span + 2.0
        } else {
            (r - g) / span + 4.0
        };
        let turned = ((sixth / 6.0 + hue / 360.0 + 1.0) % 1.0) * 6.0;
        let saturation = if high == 0.0 { 0.0 } else { span / high };
        let value = cap.min(high + lift);
        let channel = |n: f64| {
            let k = (n + turned) % 6.0;
            (value * (1.0 - saturation * k.min(4.0 - k).clamp(0.0, 1.0))) as f32
        };
        Color::new([channel(5.0), channel(3.0), channel(1.0), 1.0])
    }
}

fn channels(hex: u32) -> [f64; 3] {
    [16, 8, 0].map(|shift| f64::from((hex >> shift) & 255))
}

fn mix(a: u32, b: u32, t: f64) -> u32 {
    let (a, b) = (channels(a), channels(b));
    (0..3).fold(0, |hex, i| hex << 8 | (a[i] + (b[i] - a[i]) * t).round() as u32)
}

fn dim(color: Color, opacity: f64) -> Color {
    color.multiply_alpha(opacity as f32)
}

struct Random(u32);

impl Random {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.0) / 4_294_967_296.0
    }
}

/// Swift's `stride(from:to:by:)` and `stride(from:through:by:)` over doubles.
fn stride_to(from: f64, to: f64, by: f64) -> impl Iterator<Item = f64> {
    (0..).map(move |i| from + f64::from(i) * by).take_while(move |v| *v < to)
}

fn stride_through(from: f64, through: f64, by: f64) -> impl Iterator<Item = f64> {
    (0..).map(move |i| from + f64::from(i) * by).take_while(move |v| *v <= through)
}

fn quad(path: &mut BezPath, to: (f64, f64), control: (f64, f64)) {
    path.quad_to(control, to);
}

/// The still part of `backdrop`, `size` points large at `scale` pixels a point, over `ground`: the look's own surface,
/// or a veil when the look is glass, which also lets some of what is behind through the colours.
pub fn plate(backdrop: Backdrop, ink: Ink, size: egui::Vec2, scale: f32, ground: Color32, glass: bool) -> ColorImage {
    let (width, height, scale) = (f64::from(size.x), f64::from(size.y), f64::from(scale));
    let mut pen = Pen::new((width * scale).round() as usize, (height * scale).round() as usize);
    let points = Affine::scale(scale);
    let [r, g, b, a] = ground.to_srgba_unmultiplied();
    pen.fill_rect(points, rect(0.0, 0.0, width, height), Color::from_rgba8(r, g, b, a));
    let (sx, sy) = (width / 1440.0, height / 900.0);
    // landscapes fill the screen, single objects keep their proportions
    let fit = ((sy / sx).min(1.0), (sx / sy).min(1.0));
    let at = points * Affine::scale_non_uniform(sx, sy);
    let across = if matches!(backdrop, Backdrop::Dusk | Backdrop::AfterTheFerry) { 0.0 } else { 1440.0 };
    let strength = if glass { 0.76 } else { 1.0 };
    let stops: Vec<_> = base(backdrop, ink).into_iter().map(|(offset, color)| (offset, dim(color, strength))).collect();
    let sky = Gradient::new_linear((0.0, 0.0), (across, 900.0)).with_stops(&stops[..]);
    pen.fill_rect(at, rect(0.0, 0.0, 1440.0, 900.0), sky);

    let small = sx.min(sy);
    let corner = (points * Affine::scale(small), width / small, height / small);
    let scene = Scene { at, fit, ink };
    match backdrop {
        Backdrop::AfterTheFerry => {
            scene.ferry(&mut pen);
            let moon = circle(Point::new(1157.0 * sx, 408.0 * sy), 45.0 * small);
            pen.fill(points, &moon, ink.shade_on(0.44, 0xE8DCD3));
        }
        Backdrop::RibbonCable => scene.ribbon(&mut pen),
        Backdrop::ListeningRoom => scene.weave(&mut pen),
        Backdrop::ThreeFolds => folds(&mut pen, ink, corner),
        Backdrop::NightHerbarium => herbarium(&mut pen, ink, corner),
        Backdrop::Aurora => scene.aurora(&mut pen),
        Backdrop::TidalPools => scene.tidal_pools(&mut pen),
        Backdrop::PaperPeaks => scene.paper_peaks(&mut pen),
        Backdrop::Planetarium => scene.planetarium(&mut pen),
        Backdrop::Lanterns => scene.lanterns(&mut pen),
        Backdrop::KelpForest => scene.kelp_forest(&mut pen),
        Backdrop::StainedGlass => scene.stained_glass(&mut pen),
        Backdrop::Dusk | Backdrop::Eclipse => {}
    }
    let mut image = pen.finish();
    match backdrop {
        Backdrop::Eclipse => {}
        Backdrop::ThreeFolds | Backdrop::NightHerbarium => grain(&mut image, 0.08),
        _ => grain(&mut image, 0.05),
    }
    image
}

/// A fine white grain, one speck a pixel as on a Retina screen; it also hides the steps in dark gradients.
fn grain(image: &mut ColorImage, opacity: f64) {
    const SIDE: usize = 128;
    let mut random = SplitMix(1);
    let specks: Vec<f64> = (0..SIDE * SIDE)
        .map(|_| {
            let (shows, level) = (random.next() >> 56, random.next() >> 56);
            if shows > 160 { level as f64 * opacity } else { 0.0 }
        })
        .collect();
    let width = image.width();
    for (i, pixel) in image.pixels_mut().iter_mut().enumerate() {
        let white = specks[(i / width % SIDE) * SIDE + i % width % SIDE];
        let over = |v: u8| (white + f64::from(v) * (1.0 - white / 255.0)).round() as u8;
        *pixel = Color32::from_rgba_premultiplied(over(pixel.r()), over(pixel.g()), over(pixel.b()), over(pixel.a()));
    }
}

fn base(backdrop: Backdrop, ink: Ink) -> Vec<(f32, Color)> {
    let on = |t, ground| ink.shade_on(t, ground);
    match backdrop {
        Backdrop::Dusk => {
            vec![(0.0, rgb(0x040406)), (0.46, dim(ink.shifted(-30.0, 0.0, 0.46), 0.13)), (0.92, on(0.23, 0x08070C))]
        }
        Backdrop::Eclipse => vec![(0.0, ink.shade(0.07)), (1.0, ink.shade(0.12))],
        Backdrop::RibbonCable => vec![(0.0, ink.shade(0.12)), (0.48, rgb(0x101016)), (1.0, ink.shade(0.09))],
        Backdrop::AfterTheFerry => {
            vec![(0.0, ink.shade(0.10)), (0.32, ink.shade(0.21)), (0.60, ink.shade(0.46)), (1.0, ink.shade(0.22))]
        }
        Backdrop::ThreeFolds => vec![(0.0, on(0.13, 0x19171C)), (0.60, rgb(0x1B191E)), (1.0, on(0.09, 0x161517))],
        Backdrop::ListeningRoom => vec![(0.0, rgb(0x17171C)), (1.0, rgb(0x17171C))],
        Backdrop::NightHerbarium => {
            vec![(0.0, on(0.25, 0x0E1014)), (0.38, ink.shade(0.14)), (0.72, ink.shade(0.13)), (1.0, ink.shade(0.26))]
        }
        Backdrop::Aurora => vec![(0.0, on(0.21, 0x09152C)), (0.5, rgb(0x060F23)), (1.0, rgb(0x10344A))],
        Backdrop::TidalPools => vec![(0.0, rgb(0x144B55)), (0.5, on(0.08, 0x041722)), (1.0, rgb(0x095059))],
        Backdrop::PaperPeaks => vec![(0.0, rgb(0x693F51)), (0.48, on(0.12, 0x24192B)), (1.0, rgb(0x432A41))],
        Backdrop::Planetarium => vec![(0.0, on(0.23, 0x0A1033)), (0.46, rgb(0x09091D)), (1.0, rgb(0x27173D))],
        Backdrop::Lanterns => vec![(0.0, rgb(0x41152B)), (0.48, on(0.07, 0x180E1C)), (1.0, rgb(0x300E21))],
        Backdrop::KelpForest => vec![(0.0, rgb(0x0C525B)), (0.51, on(0.06, 0x031B23)), (1.0, rgb(0x032029))],
        Backdrop::StainedGlass => vec![(0.0, rgb(0x25173D)), (0.5, on(0.09, 0x0B0D1C)), (1.0, rgb(0x11284A))],
    }
}

/// Dusk's light at `progress` (1 at the start of the break, 0 at its end): the sky, the ground and the line between.
/// All of it is soft, so it is drawn at half size and stretched.
pub fn dusk(ink: Ink, size: egui::Vec2, progress: f64, elapsed: f64, total: f64) -> [Layer; 3] {
    const HORIZON: f64 = 828.0;
    let sy = f64::from(size.y) / 900.0;
    let warm = ink.shifted(35.0, 0.14, 0.66);
    let glow = ink.shifted(0.0, 0.0, 0.54);
    let drift = 26.0 * (2.0 * PI * elapsed / total).sin();
    let light = 0.3 + 0.7 * progress;
    let strip = |top: f64, height: f64, draw: &dyn Fn(&mut Pen, Affine)| {
        let area = egui::Rect::from_min_size(pos2(0.0, (top * sy) as f32), vec2(size.x, (height * sy) as f32));
        let (w, h) = ((area.width() / 2.0).ceil().max(1.0), (area.height() / 2.0).ceil().max(1.0));
        let mut pen = Pen::new(w as usize, h as usize);
        let at = Affine::scale_non_uniform(f64::from(w) / 1440.0, f64::from(h) / height);
        draw(&mut pen, at * Affine::translate((0.0, -top)));
        Layer { rect: area, image: pen.finish() }
    };
    [
        strip(0.0, HORIZON, &|g, at| {
            let colors = [dim(glow, 0.78 * light), dim(glow, 0.34 * light), CLEAR];
            g.halo(at, (720.0, HORIZON), 1050.0, 120.0 + 330.0 * progress, &colors);
            let colors = [dim(warm, 0.92 * light), dim(warm, 0.68 * light), CLEAR];
            g.halo(at, (720.0, HORIZON), 560.0, 60.0 + 150.0 * progress, &colors);
            g.halo(at, (432.0 + drift, HORIZON - 46.0), 700.0, 26.0, &[dim(warm, 0.19), CLEAR]);
            g.halo(at, (1008.0 - 0.7 * drift, HORIZON - 112.0), 820.0, 34.0, &[dim(glow, 0.18), CLEAR]);
        }),
        strip(HORIZON, 900.0 - HORIZON, &|g, at| {
            let ground = linear(&[ink.shade(0.24), rgb(0x040405)], (0.0, HORIZON), (0.0, 891.0));
            g.fill_rect(at, rect(0.0, HORIZON, 1440.0, 72.0), ground);
            g.halo(at, (720.0, HORIZON), 760.0, 54.0, &[dim(warm, 0.12 + 0.50 * progress), CLEAR]);
        }),
        strip(HORIZON, 1.4, &|g, at| {
            let colors = [CLEAR, dim(ink.light(), 0.35 + 0.65 * progress), CLEAR];
            let line = linear(&colors, (25.0, HORIZON), (1415.0, HORIZON));
            g.fill_rect(at, rect(0.0, HORIZON, 1440.0, 1.4), line);
        }),
    ]
}

/// The radius of the eclipse's disc, times the screen's own scale.
pub const ECLIPSE: f64 = 405.0;

/// The light around the disc, all blur, so drawn at a third of its size. `progress` is the share of the ring still lit.
pub fn corona(ink: Ink, center: egui::Pos2, s: f64, progress: f64, elapsed: f64) -> Layer {
    const REACH: f64 = 640.0;
    let radius = ECLIPSE * s;
    let half = REACH * s;
    let side = (2.0 * half / 3.0).ceil().max(1.0);
    let mut pen = Pen::new(side as usize, side as usize);
    let at = Affine::scale(side / (2.0 * half)) * Affine::translate((half, half));
    let tick = elapsed % 10.0;
    let rise = if tick < 4.0 { tick / 4.0 } else { (10.0 - tick) / 6.0 };
    let breath = rise * rise * (3.0 - 2.0 * rise);
    let angle = progress.clamp(0.0, 1.0) * 2.0 * PI;
    if angle > 0.0 {
        let steps = ((angle * 20.0).ceil() as u32).max(2);
        let mut streams = vec![Point::ZERO];
        for i in 0..=steps {
            let a = angle * f64::from(i) / f64::from(steps);
            let stream =
                1.0 + 0.34 * (3.0 * a + 1.2).sin() + 0.24 * (7.0 * a + 4.1).sin() + 0.15 * (13.0 * a + 0.7).sin();
            streams.push(polar(a, radius + (120.0 + 36.0 * breath) * stream * s, Point::ZERO));
        }
        let mut streams = lines(streams);
        streams.close_path();
        let colors = [dim(ink.glow(), 0.85), dim(ink.glow(), 0.47), CLEAR];
        let light = radial(&colors, (0.0, 0.0), radius, radius + 172.0 * s);
        pen.blurred(at, 17.0 * s, |g| g.fill(at, &streams, light));
        let rim = Arc::new(Point::ZERO, Vec2::new(radius, radius), -PI / 2.0, angle, 0.0).to_path(0.1);
        pen.blurred(at, 9.0 * s, |g| g.stroke_style(at, &rim, ink.light(), 17.0 * s, Cap::Round));
    }
    Layer { rect: egui::Rect::from_center_size(center, egui::Vec2::splat((2.0 * half) as f32)), image: pen.finish() }
}

/// The disc itself with its faint edge: it never changes, so it is drawn once.
pub fn disc(ink: Ink, center: egui::Pos2, s: f64, scale: f32) -> Layer {
    let radius = ECLIPSE * s;
    let half = radius + 2.0 * s;
    let side = (2.0 * half * f64::from(scale)).ceil();
    let mut pen = Pen::new(side as usize, side as usize);
    let at = Affine::scale(side / (2.0 * half)) * Affine::translate((half, half));
    let shape = circle(Point::ZERO, radius);
    let dark = radial(&[rgb(0x030304), ink.shade_on(0.08, 0x030304)], (0.0, 0.0), radius - 38.0 * s, radius);
    pen.fill(at, &shape, dark);
    pen.stroke(at, &shape, dim(ink.light(), 0.24), 1.5 * s);
    Layer { rect: egui::Rect::from_center_size(center, egui::Vec2::splat((2.0 * half) as f32)), image: pen.finish() }
}

/// The moon's light on the water after the ferry.
pub fn reflection(ink: Ink, size: egui::Vec2, scale: f32, elapsed: f64) -> Layer {
    let (w, h) = (f64::from(size.x) * 0.22, f64::from(size.y) * 0.25);
    let area = egui::Rect::from_center_size(
        pos2(size.x * (1157.0 / 1440.0), size.y * (545.0 / 900.0 + 0.125)),
        vec2(w as f32, h as f32),
    );
    let scale = f64::from(scale);
    let mut pen = Pen::new((w * scale).ceil() as usize, (h * scale).ceil() as usize);
    let at = Affine::scale(scale);
    let (z, turn) = (w / 317.0, elapsed / 16.0 * 2.0 * PI);
    let mut seed = Random(497);
    for _ in 0..200 {
        let depth = seed.unit();
        let across = seed.unit() + seed.unit() + seed.unit() - 1.5;
        let width = 1.0 + seed.unit() * (3.0 + 10.0 * depth);
        let phase = seed.unit() * 2.0 * PI + depth * 6.0;
        let wave = (turn + phase).sin();
        let x = (0.5 + across * (0.10 + 0.30 * depth)) * w;
        let fleck = rect(
            x + wave * (1.0 + depth * 2.0) * z,
            (0.01 + depth * 0.96) * h,
            width * (0.78 + 0.22 * wave) * z,
            (0.9 + 0.8 * depth) * z,
        );
        pen.fill_rect(at, fleck, dim(ink.light(), (1.0 - depth * 0.78) * (0.16 + 0.21 * (1.0 + wave))));
    }
    Layer { rect: area, image: pen.finish() }
}

/// The corner scenes: the space they are drawn in, and the screen's size there.
type Corner = (Affine, f64, f64);

fn folds(g: &mut Pen, ink: Ink, (at, width, height): Corner) {
    let top = at * Affine::translate((width - 1440.0, 0.0));
    let fan = [
        (748.0, -20.0),
        (990.0, -20.0),
        (1194.0, -20.0),
        (1384.0, -20.0),
        (1460.0, 120.0),
        (1460.0, 314.0),
        (1460.0, 539.0),
        (1460.0, 717.0),
    ];
    for (i, tone) in [0.48, 0.28, 0.55, 0.32, 0.49, 0.22, 0.38].into_iter().enumerate() {
        let (a, b) = (fan[i], fan[i + 1]);
        let colors = [ink.shade_on(tone, 0x221E22), ink.shade_on(tone * 0.32, 0x232025)];
        g.wash(top, &polygon(&[(1110.0, 257.0), a, b]), &colors, a, b);
    }
    let low = at * Affine::translate((0.0, height - 900.0));
    let sheet = polygon(&[(-25.0, 375.0), (296.0, 625.0), (441.0, 937.0), (-25.0, 937.0)]);
    g.blurred(low, 9.0, |g| g.fill(low * Affine::translate((0.0, 7.0)), &sheet, black(0.6)));
    g.fill(low, &sheet, ink.shade(0.24));
    let v = (243.0, 699.0);
    let on = |t| ink.shade_on(t, 0x262225);
    let upper = polygon(&[(-20.0, 375.0), (296.0, 625.0), v, (-20.0, 787.0)]);
    g.wash(low, &upper, &[on(0.48), on(0.22)], (-20.0, 457.0), (263.0, 694.0));
    let side = polygon(&[(296.0, 625.0), (441.0, 936.0), v]);
    g.wash(low, &side, &[ink.shade(0.45), ink.shade(0.16)], (399.0, 885.0), (256.0, 685.0));
    let lower = polygon(&[(-20.0, 787.0), v, (441.0, 936.0), (-20.0, 936.0)]);
    g.wash(low, &lower, &[ink.shade_on(0.10, 0x201E20), on(0.37)], (13.0, 901.0), v);
}

struct Frond {
    length: f64,
    spread: f64,
    angle: f64,
    bend: f64,
    strength: f64,
    count: u32,
}

fn herbarium(g: &mut Pen, ink: Ink, (at, width, height): Corner) {
    let (bottom, right) = (height - 900.0, width - 1440.0);
    let fronds = [
        (-90.0, bottom + 818.0, [644.0, 127.0, 0.02, 110.0, 0.20], 21),
        (-68.0, bottom + 906.0, [691.0, 116.0, 0.25, 128.0, 0.48], 24),
        (-65.0, bottom + 884.0, [535.0, 91.0, 0.78, 77.0, 0.32], 19),
        (right + 1500.0, -62.0, [561.0, 108.0, 3.72, -35.0, 0.34], 20),
        (right + 1396.0, -66.0, [501.0, 128.0, 3.29, 49.0, 0.46], 21),
        (right + 1533.0, 117.0, [510.0, 81.0, 4.16, -30.0, 0.20], 20),
    ];
    let mut random = Random(63);
    for (x, y, [length, spread, angle, bend, strength], count) in fronds {
        let at = at * Affine::translate((x, y)) * Affine::rotate(angle);
        frond(g, ink, at, &Frond { length, spread, angle, bend, strength, count }, &mut random);
    }
}

fn frond(g: &mut Pen, ink: Ink, at: Affine, f: &Frond, random: &mut Random) {
    let mut stem = BezPath::new();
    stem.move_to((0.0, 0.0));
    quad(&mut stem, (f.bend, -f.length), (0.0, -f.length * 0.53));
    g.stroke(at, &stem, ink.print(f.strength * 0.91), f.length / 320.0);
    let (mut ribs, mut leaves) = (BezPath::new(), BezPath::new());
    for i in 0..f.count {
        for side in [-1.0, 1.0] {
            let t = 0.09 + 0.88 * (f64::from(i) + if side > 0.0 { 0.28 } else { 0.0 }) / f64::from(f.count);
            let (x, y) = (f.bend * t * t, -f.length * t);
            let w = f.spread * (PI * t).sin().powf(0.8) * (1.0 - 0.37 * t) * (0.91 + random.unit() * 0.16);
            let dy = w * (0.28 + t * 0.42);
            let point = |u: f64, v: f64| (x + u * side, y + v);
            ribs.move_to(point(0.0, 0.0));
            quad(&mut ribs, point(w, -dy), point(w * 0.58, -dy * 0.28));
            let n = ((w / 6.0) as u32).max(3);
            for j in 0..n {
                for direction in [-1.0, 1.0] {
                    let u = (f64::from(j) + if direction > 0.0 { 0.38 } else { 0.12 }) / f64::from(n);
                    let l =
                        (3.0 + w * 0.132) * (PI * (0.13 + 0.85 * u)).sin().powf(0.62) * (0.90 + random.unit() * 0.22);
                    let (px, py) = (u * w, -dy * (u * 0.58 + 0.42 * u * u));
                    let ex = px + l * (0.69 + 0.45 * u);
                    let ey = py + direction * l * (1.0 - u * 0.45) - l * 0.19;
                    let thick = l * (0.19 + 0.04 * random.unit());
                    let (mx, my) = ((px + ex) / 2.0, (py + ey) / 2.0);
                    leaves.move_to(point(px, py));
                    quad(&mut leaves, point(ex, ey), point(mx + thick, my + thick));
                    quad(&mut leaves, point(px, py), point(mx - thick, my - thick));
                    leaves.close_path();
                }
            }
        }
    }
    g.stroke(at, &ribs, ink.print(f.strength * 0.91), 1.0);
    g.fill(at, &leaves, ink.print(f.strength * 0.80));
}

/// The ribbon's two edges at `t`, 0 to 6 along its route.
fn ribbon_edges(t: f64) -> (Point, Point) {
    const ROUTE: [[(f64, f64); 4]; 6] = [
        [(-110.0, 90.0), (155.0, 21.0), (385.0, 174.0), (326.0, 329.0)],
        [(326.0, 329.0), (274.0, 486.0), (54.0, 551.0), (-14.0, 680.0)],
        [(-14.0, 680.0), (-98.0, 836.0), (167.0, 921.0), (518.0, 973.0)],
        [(518.0, 973.0), (863.0, 1021.0), (1182.0, 1132.0), (1336.0, 843.0)],
        [(1336.0, 843.0), (1415.0, 691.0), (1256.0, 597.0), (1308.0, 482.0)],
        [(1308.0, 482.0), (1344.0, 402.0), (1439.0, 372.0), (1532.0, 385.0)],
    ];
    let i = (t as usize).min(ROUTE.len() - 1);
    let u = t - i as f64;
    let v = 1.0 - u;
    let bezier = |[a, b, c, d]: [f64; 4]| {
        (
            v * v * v * a + 3.0 * v * v * u * b + 3.0 * v * u * u * c + u * u * u * d,
            v * v * (b - a) + 2.0 * v * u * (c - b) + u * u * (d - c),
        )
    };
    let (x, dx) = bezier(ROUTE[i].map(|p| p.0));
    let (y, dy) = bezier(ROUTE[i].map(|p| p.1));
    let width = (63.0 + 13.0 * (t * 1.7).cos()) * (t * 1.72 - 0.18).cos() / dx.hypot(dy);
    (Point::new(x + dy * width, y - dx * width), Point::new(x - dy * width, y + dx * width))
}

/// The scenes drawn on a 1440 by 900 sheet stretched over the screen.
struct Scene {
    at: Affine,
    fit: (f64, f64),
    ink: Ink,
}

impl Scene {
    fn placed(&self, x: f64, y: f64, scale: f64) -> Affine {
        placed(self.at, x, y, self.fit, scale)
    }

    fn ferry(&self, g: &mut Pen) {
        const WATER: f64 = 545.0;
        let (at, ink) = (self.at, self.ink);
        let colors = [ink.shade(0.25), ink.shade(0.14), ink.shade(0.05)];
        g.fill_rect(at, rect(0.0, WATER, 1440.0, 355.0), linear(&colors, (0.0, WATER), (0.0, 900.0)));
        let mut ridge = |x0: f64, x1: f64, heights: &[f64], tone: f64| {
            let last = (heights.len() - 1) as f64;
            let mut points: Vec<_> =
                heights.iter().enumerate().map(|(i, y)| (x0 + (x1 - x0) * i as f64 / last, WATER + y)).collect();
            points.extend([(x1, WATER + 1.0), (x0, WATER + 1.0)]);
            g.fill(at, &polygon(&points), ink.shade(tone));
        };
        let west = [
            -42.0, -39.0, -46.0, -47.0, -52.0, -48.0, -46.0, -37.0, -35.0, -30.0, -29.0, -18.0, -15.0, -13.0, -9.0,
            -10.0, -5.0, -5.0, -3.0, 0.0,
        ];
        ridge(-50.0, 485.0, &west, 0.17);
        let east = [
            0.0, -2.0, -3.0, -7.0, -6.0, -9.0, -13.0, -11.0, -19.0, -20.0, -26.0, -22.0, -30.0, -31.0, -38.0, -39.0,
            -42.0, -50.0, -48.0,
        ];
        ridge(960.0, 1480.0, &east, 0.19);
        let mut random = Random(337);
        let mut ripples = BezPath::new();
        for _ in 0..2600 {
            let d = random.unit().powf(1.5);
            let x = 1440.0 * random.unit();
            let width = 1.0 + random.unit() * (5.0 + 42.0 * d);
            let height = 0.45 + random.unit() * 0.8;
            ripples.extend(rect(x, WATER + 355.0 * d, width, height).path_elements(0.1));
        }
        g.fill(at, &ripples, dim(ink.light(), 0.095));
        let shore = [
            (-20.0, 568.0),
            (35.0, 575.0),
            (91.0, 591.0),
            (153.0, 606.0),
            (215.0, 618.0),
            (278.0, 626.0),
            (394.0, 638.0),
            (346.0, 645.0),
            (289.0, 645.0),
            (235.0, 653.0),
            (164.0, 657.0),
            (97.0, 672.0),
            (-20.0, 690.0),
        ];
        g.fill(at, &polygon(&shore), ink.shade(0.085));
    }

    fn ribbon(&self, g: &mut Pen) {
        for i in 0..600 {
            let t = f64::from(i) / 100.0;
            let ((a, b), (d, c)) = (ribbon_edges(t), ribbon_edges((t + 0.017).min(6.0)));
            let glint = 0.48 + 0.44 * (t * 2.8 - 0.85).cos();
            let stops: Vec<Color> = (0..=12)
                .map(|j| {
                    let u = f64::from(j) / 6.0 - 1.0;
                    let stripe = (-((u - 0.48 * (t * 2.3).cos()) / 0.16).powi(2)).exp();
                    let light = 0.14 + 0.48 * glint + 0.15 * u + 0.11 * (5.0 * u + t).sin() + 0.33 * stripe;
                    let foil = mix(0x101018, self.ink.glow, light.clamp(0.0, 1.0));
                    rgb(mix(foil, 0xD7D8E5, (light - 0.46).max(0.0) * 0.87))
                })
                .collect();
            let mut strip = lines([a, b, c, d]);
            strip.close_path();
            g.wash(self.at, &strip, &stops, (a.x, a.y), (b.x, b.y));
        }
    }

    fn weave(&self, g: &mut Pen) {
        let half = PI / 2.0;
        // centre, radius, start and end angle, the patch it shows in, its innermost thread, tone
        let bands = [
            ((-18.0, 350.0), 355.0, (-half, half), rect(0.0, 0.0, 310.0, 350.0), 10.0, 0.54),
            ((309.0, 350.0), 329.0, (0.0, PI), rect(0.0, 350.0, 309.0, 342.0), 14.0, 0.35),
            ((-18.0, 692.0), 332.0, (-half, half), rect(0.0, 692.0, 309.0, 208.0), 14.0, 0.27),
            ((1471.0, 568.0), 340.0, (half, 3.0 * half), rect(1142.0, 239.0, 298.0, 329.0), 8.0, 0.52),
            ((1142.0, 568.0), 335.0, (0.0, PI), rect(1142.0, 568.0, 298.0, 332.0), 10.0, 0.35),
        ];
        for (center, radius, (start, end), patch, inner, tone) in bands {
            let mut threads = BezPath::new();
            for r in stride_through(inner, radius, 8.5) {
                threads.extend(Arc::new(center, (r, r), start, end - start, 0.0).path_elements(0.01));
            }
            g.clipped(self.at, &patch.to_path(0.1), |g| {
                g.stroke(self.at, &threads, self.ink.shade_on(tone, 0x302D33), 4.1);
            });
        }
        let (mut warp, mut weft) = (BezPath::new(), BezPath::new());
        for x in stride_to(0.0, 1440.0, 3.1) {
            warp.extend(rect(x, 0.0, 0.76, 900.0).path_elements(0.1));
        }
        for y in stride_to(0.0, 900.0, 2.4) {
            weft.extend(rect(0.0, y, 1440.0, 0.9).path_elements(0.1));
        }
        g.fill(self.at, &warp, white(0.045));
        g.fill(self.at, &weft, black(0.34));
    }

    fn stars(&self, g: &mut Pen, count: u32) {
        let mut random = Random(213);
        for brightness in [0.18, 0.38, 0.75] {
            let mut dust = BezPath::new();
            for _ in 0..count {
                let (x, y) = (random.unit() * 1440.0, random.unit() * 900.0);
                if x > 325.0 && x < 1115.0 && y > 100.0 && y < 805.0 {
                    continue;
                }
                let r = 0.25 + random.unit() * brightness;
                dust.extend(circle(Point::new(x, y), r));
            }
            g.fill(self.at, &dust, white(brightness));
        }
    }

    fn aurora(&self, g: &mut Pen) {
        let (at, ink) = (self.at, self.ink);
        let (mint, blue) = (rgb(0x79FFD7), rgb(0x5285FF));
        g.halo(at, (200.0, 236.0), 510.0, 430.0, &[dim(mint, 0.27), CLEAR]);
        g.halo(at, (1330.0, 275.0), 480.0, 500.0, &[dim(ink.light(), 0.34), CLEAR]);
        self.stars(g, 350);
        let mut random = Random(438);
        // the hem folds back on itself; each shaft fades into the sky above its own point on it
        for side in [1.0, -1.0] {
            let sky = if side < 0.0 { at * Affine::new([-1.0, 0.0, 0.0, 1.0, 1440.0, 0.0]) } else { at };
            let (bright, tint) = if side > 0.0 { (mint, blue) } else { (rgb(0x91DFFF), rgb(0xC17AFF)) };
            let hem = |t: f64| {
                let x = -130.0 + t * 840.0 + 93.0 * (11.0 * t + side).sin();
                (x, (1.0 - t) * (350.0 + 68.0 * (12.0 * t).cos() + 38.0 * side) + 48.0)
            };
            for i in 0..320 {
                let t = f64::from(i) / 320.0;
                let ((x, y), (u, v)) = (hem(t), hem(t + 1.0 / 320.0));
                let h = 225.0 + 80.0 * (t * 23.0).sin() + 50.0 * random.unit();
                let k = ((385.0 - x) / 180.0).clamp(0.0, 1.0) * (0.46 + 0.48 * random.unit());
                let shaft = polygon(&[(x, y + 22.0), (u + 1.0, v + 22.0), (u + 46.0, v - h), (x + 45.0, y - h)]);
                let colors = [CLEAR, dim(bright, 0.76 * k), dim(bright, 0.28 * k), dim(tint, 0.43 * k), CLEAR];
                g.wash(sky, &shaft, &colors, (x, y + 22.0), (x, y - h));
            }
        }
        g.halo(at, (640.0, 876.0), 1100.0, 260.0, &[dim(blue, 0.36), CLEAR]);
        for layer in 0..=2 {
            let level = f64::from(layer);
            let mut ridge = lines([Point::new(0.0, 900.0)]);
            for x in stride_through(0.0, 1440.0, 6.0) {
                let edge = (x / 720.0 - 1.0).abs().powi(3);
                let y = 820.0 + level * 32.0 - edge * (151.0 + 40.0 * (x / 88.0 + level).cos());
                let top = y + 12.0 * (x / 49.0 + level).sin() + 9.0 * random.unit();
                ridge.line_to((x, top));
                if layer == 2 {
                    let h = (12.0 + 88.0 * edge) * random.unit();
                    ridge.line_to((x + 3.0, top - h));
                    ridge.line_to((x + 6.0, top));
                }
            }
            ridge.line_to((1440.0, 900.0));
            g.fill(at, &ridge, ink.shade_on(0.18 - 0.09 * level, 0x030912));
        }
    }

    fn tidal_pools(&self, g: &mut Pen) {
        let mut random = Random(762);
        for (x, y, rx, ry, phase) in [
            (64.0, 49.0, 331.0, 150.0, 2.0),
            (1419.0, 639.0, 225.0, 300.0, 5.0),
            (122.0, 708.0, 165.0, 248.0, 4.0),
            (1309.0, 96.0, 165.0, 180.0, 1.0),
            (-35.0, 359.0, 157.0, 121.0, 3.0),
            (1115.0, 918.0, 171.0, 105.0, 0.0),
        ] {
            self.pool(g, (x, y), (rx, ry), phase, &mut random);
        }
        self.starfish(g, 147.0, 635.0, 0.95, &mut random);
        self.starfish(g, 1302.0, 164.0, 0.65, &mut random);
        self.starfish(g, 1356.0, 726.0, 0.44, &mut random);
    }

    fn pool(&self, g: &mut Pen, (x, y): (f64, f64), (rx, ry): (f64, f64), phase: f64, random: &mut Random) {
        let (at, ink, foam) = (self.at, self.ink, rgb(0xA1FFE4));
        let point = |angle: f64, scale: f64| {
            let swell = 1.0 + 0.11 * (3.0 * angle + phase).cos();
            let r = scale * (swell + 0.055 * (7.0 * angle).sin() + 0.026 * (13.0 * angle + phase).sin());
            Point::new(x + rx * r * angle.cos(), y + ry * r * angle.sin())
        };
        let stone = ink.shade_on(0.19, 0x27313E);
        let strata = [stone, rgb(0x101924), rgb(0x1BB8AF), rgb(0x127782), rgb(0x083340)];
        for (i, scale) in [1.18, 1.07, 1.0, 0.96, 0.81, 0.69, 0.58, 0.51, 0.35].into_iter().enumerate() {
            let mut rim = lines((0..=180).map(|d| point(f64::from(d) * PI / 90.0, scale)));
            rim.close_path();
            if let Some(stratum) = strata.get(i) {
                g.wash(at, &rim, &[*stratum, ink.shade_on(0.08, 0x04151F)], (x, y - ry), (x, y + ry));
            }
            let (opacity, width) = if i == 2 { (0.77, 2.0) } else { (0.19, 0.8) };
            g.stroke(at, &rim, dim(foam, opacity), width);
        }
        let mut spray = BezPath::new();
        for _ in 0..240 {
            let angle = random.unit() * 2.0 * PI;
            let p = point(angle, 1.0 - random.unit().powi(3) * 0.16);
            let d = random.unit() * 3.6;
            spray.extend(oval(p.x, p.y, d, d));
        }
        g.fill(at, &spray, dim(foam, 0.61));
    }

    fn starfish(&self, g: &mut Pen, x: f64, y: f64, scale: f64, random: &mut Random) {
        let at = self.placed(x, y, scale) * Affine::rotate(scale);
        let (mut star, mut beads) = (BezPath::new(), BezPath::new());
        let arm = |a, r| polar(a, r, Point::ZERO);
        for i in 0..5 {
            let a = f64::from(i) * PI * 0.4;
            let tip = arm(a + 0.12, 85.0 + random.unit() * 18.0);
            if i == 0 {
                star.move_to(arm(a - PI / 5.0, 33.0));
            }
            star.quad_to(arm(a - 0.10, 99.0), tip);
            star.quad_to(arm(a + 0.29, 87.0), arm(a + PI / 5.0, 33.0));
            for j in (1..=9).map(f64::from) {
                beads.extend(circle(arm(a + 0.012 * j, 9.0 * j), 3.0 - 0.22 * j));
            }
        }
        star.close_path();
        g.stroke(at, &star, black(0.3), 8.0);
        g.wash(at, &star, &[rgb(0xFFD392), rgb(0xFF906D), rgb(0xA93651)], (-40.0, -70.0), (55.0, 79.0));
        g.fill(at, &beads, white(0.69));
    }

    fn paper_peaks(&self, g: &mut Pen) {
        let (at, ink) = (self.at, self.ink);
        let (apricot, rust) = (rgb(0xFFC087), rgb(0xC85D59));
        let sun = self.placed(211.0, 257.0, 1.0);
        g.halo(sun, (0.0, 0.0), 355.0, 355.0, &[dim(rust, 0.79), dim(rust, 0.32), CLEAR]);
        let disc = circle(Point::ZERO, 113.0);
        g.wash(sun, &disc, &[rgb(0xFFF0BA), apricot, rust], (0.0, -113.0), (0.0, 97.0));
        for (x, y, width) in [(-188.0, 4.0, 165.0), (18.0, 31.0, 171.0), (-145.0, 56.0, 226.0)] {
            let cloud = polygon(&[(x, y), (x + width * 0.6, y - 8.0), (x + width, y), (x + 32.0, y + 3.0)]);
            g.fill(sun, &cloud, dim(rgb(0xAB5053), 0.59));
        }
        let bird = polygon(&[
            (-21.0, -7.0),
            (-6.0, -5.0),
            (0.0, 0.0),
            (7.0, -8.0),
            (22.0, -12.0),
            (8.0, -5.0),
            (0.0, 5.0),
            (-8.0, -2.0),
        ]);
        for (x, y, s) in [(43.0, -48.0, 1.0), (18.0, -63.0, 0.66), (72.0, -67.0, 0.48)] {
            g.fill(placed(sun, x, y, WHOLE, s), &bird, ink.shade(0.13));
        }

        let (plum, shadow) = (ink.shade_on(0.19, 0x281729), rgb(0x130F20));
        for (x, y, span, lean, light, dark) in [
            (1170.0, 440.0, 384.0, 0.14, rust, plum),
            (277.0, 485.0, 356.0, -0.15, rust, plum),
            (1330.0, 234.0, 365.0, -0.14, apricot, plum),
            (73.0, 306.0, 532.0, 0.22, rust, plum),
            (1404.0, 418.0, 374.0, 0.17, rust, shadow),
            (245.0, 616.0, 316.0, -0.18, plum, shadow),
            (-27.0, 521.0, 401.0, 0.21, plum, shadow),
            (1201.0, 677.0, 315.0, 0.22, plum, shadow),
        ] {
            let paper = at * Affine::translate((x, y)) * Affine::scale_non_uniform(span, 901.0 - y);
            let top = (0.0, 0.0);
            g.wash(paper, &polygon(&[top, (-1.0, 1.0), (1.0, 1.0)]), &[dark, shadow], top, (0.0, 1.0));
            g.wash(paper, &polygon(&[top, (-1.0, 1.0), (lean, 1.0)]), &[light, dark, shadow], top, (0.0, 0.96));
            g.fill(paper, &polygon(&[top, (lean, 1.0), (0.64, 1.0)]), black(0.21));
            let snow = polygon(&[
                top,
                (-0.24, 0.24),
                (-0.08, 0.12),
                (-0.09, 0.22),
                (0.02, 0.13),
                (0.07, 0.18),
                (0.06, 0.10),
                (0.2, 0.2),
            ]);
            g.fill(paper, &snow, dim(apricot, 0.43));
        }
        g.halo(at, (720.0, 655.0), 650.0, 520.0, &[shadow, dim(shadow, 0.69), CLEAR]);
        let valley = polygon(&[
            (0.0, 777.0),
            (284.0, 818.0),
            (494.0, 872.0),
            (803.0, 858.0),
            (1120.0, 841.0),
            (1440.0, 716.0),
            (1440.0, 900.0),
            (0.0, 900.0),
        ]);
        g.fill(at, &valley, shadow);
    }

    fn constellation(&self, g: &mut Pen, points: &[(f64, f64)]) {
        let gold = rgb(0xFFDFA0);
        let line = lines(points.iter().map(|p| Point::from(*p)));
        g.stroke(self.at, &line, dim(gold, 0.39), 1.0);
        let shape = polygon(&[
            (0.0, -9.0),
            (1.6, -1.6),
            (7.0, 0.0),
            (1.6, 1.6),
            (0.0, 9.0),
            (-1.6, 1.6),
            (-7.0, 0.0),
            (-1.6, -1.6),
        ]);
        for (x, y) in points {
            let star = self.placed(*x, *y, 1.0);
            g.halo(star, (0.0, 0.0), 17.0, 17.0, &[dim(gold, 0.59), CLEAR]);
            g.fill(star, &shape, gold);
        }
    }

    fn planetarium(&self, g: &mut Pen) {
        let (at, ink) = (self.at, self.ink);
        let (gold, violet) = (rgb(0xFFDFA0), rgb(0xA18AFF));
        g.halo(at, (88.0, 647.0), 475.0, 576.0, &[dim(ink.glow(), 0.51), CLEAR]);
        self.stars(g, 620);
        self.constellation(g, &[(65.0, 153.0), (158.0, 116.0), (173.0, 206.0), (259.0, 171.0), (284.0, 248.0)]);
        self.constellation(g, &[(1150.0, 681.0), (1208.0, 607.0), (1314.0, 572.0), (1284.0, 692.0), (1208.0, 607.0)]);
        let dial = self.placed(119.0, 654.0, 1.0);
        for r in [104.0, 182.0, 190.0, 211.0, 270.0] {
            let opacity = if r == 270.0 { 0.17 } else { 0.42 };
            g.stroke(dial, &circle(Point::ZERO, r), dim(gold, opacity), 1.0);
        }
        let mut ticks = BezPath::new();
        for i in 0..120 {
            let a = f64::from(i) * PI / 60.0;
            ticks.move_to(polar(a, if i % 5 == 0 { 190.0 } else { 203.0 }, Point::ZERO));
            ticks.line_to(polar(a, 211.0, Point::ZERO));
        }
        g.stroke(dial, &ticks, dim(gold, 0.69), 1.3);
        g.halo(dial, (0.0, 0.0), 126.0, 126.0, &[dim(gold, 0.57), CLEAR]);
        g.fill(dial, &oval(-58.0, -58.0, 116.0, 116.0), gold);
        g.fill(dial, &oval(-37.0, -69.0, 116.0, 116.0), rgb(0x201B42));
        for (r, angle) in [(104.0, 0.4), (182.0, 1.8), (270.0, 0.62)] {
            g.fill(dial, &circle(polar(angle, r, Point::ZERO), 6.0), ink.light());
        }

        let planet = self.placed(1275.0, 257.0, 0.87) * Affine::rotate((-27.0_f64).to_radians());
        g.halo(planet, (0.0, 0.0), 306.0, 306.0, &[dim(violet, 0.65), CLEAR]);
        let rings = |g: &mut Pen, half: vello_cpu::kurbo::Rect| {
            g.clipped(planet, &half.to_path(0.1), |g| {
                for (r, w) in [(151.0, 2.0), (167.0, 19.0), (182.0, 4.0), (194.0, 11.0), (210.0, 1.6), (229.0, 1.0)] {
                    let ring = oval(-r, -r * 0.24, 2.0 * r, r * 0.48);
                    g.stroke(planet, &ring, dim(gold, if r == 167.0 { 0.45 } else { 0.79 }), w);
                }
            });
        };
        rings(g, rect(-240.0, -70.0, 480.0, 70.0));
        let orb = circle(Point::ZERO, 116.0);
        g.wash(planet, &orb, &[gold, rgb(0xED997D), violet, ink.glow()], (0.0, -116.0), (0.0, 116.0));
        g.clipped(planet, &orb, |g| {
            let mut random = Random(902);
            for _ in 0..35 {
                let y = random.unit() * 232.0 - 116.0;
                let mut band = lines([Point::new(-120.0, y)]);
                quad(&mut band, (120.0, y), (0.0, y + 50.0));
                g.stroke(planet, &band, dim(gold, 0.21), 1.0 + random.unit() * 6.0);
            }
        });
        g.fill(planet, &orb, radial(&[CLEAR, CLEAR, dim(rgb(0x120E33), 0.97)], (-79.0, -52.0), 0.0, 188.0));
        rings(g, rect(-240.0, 0.0, 480.0, 70.0));
    }

    fn lanterns(&self, g: &mut Pen) {
        let (gold, red) = (rgb(0xFFCB77), rgb(0xE73A29));
        let mut random = Random(527);
        for _ in 0..95 {
            let (inset, y) = (random.unit() * 349.0, random.unit() * 920.0);
            let x = if random.unit() < 0.5 { inset } else { 1440.0 - inset };
            let r = 1.0 + random.unit().powi(5) * 20.0;
            let spark = self.placed(x, y, 1.0);
            g.halo(spark, (0.0, 0.0), r * 3.0, r * 3.0, &[dim(red, 0.39), CLEAR]);
            g.fill(spark, &circle(Point::ZERO, r), dim(gold, if r > 4.0 { 0.12 } else { 0.64 }));
        }
        for (x, y, scale, angle) in [
            (300.0, 155.0, 0.43, 4.0),
            (1147.0, 248.0, 0.46, -3.0),
            (232.0, 502.0, 0.88, 5.0),
            (83.0, 224.0, 1.32, -4.0),
            (1405.0, 133.0, 0.93, -6.0),
            (1269.0, 422.0, 1.42, 4.0_f64),
        ] {
            g.fill_rect(self.at, rect(x - scale, 0.0, 2.0 * scale, y), dim(gold, 0.53));
            let lamp = self.placed(x, y, scale);
            g.halo(lamp, (0.0, 0.0), 215.0, 262.0, &[dim(red, 0.93), dim(red, 0.25), CLEAR]);
            lantern(g, lamp * Affine::rotate(angle.to_radians()), &mut random);
        }
    }

    fn kelp_forest(&self, g: &mut Pen) {
        let at = self.at;
        let (light, jade) = (rgb(0x93FFE6), rgb(0x188678));
        g.halo(at, (1180.0, -50.0), 713.0, 565.0, &[dim(jade, 0.88), CLEAR]);
        let mut random = Random(88);
        for _ in 0..20 {
            let (x, w) = (918.0 + 580.0 * random.unit(), 3.0 + 51.0 * random.unit());
            let shaft = polygon(&[(x, 0.0), (x + w, 0.0), (x - 250.0 + w * 2.0, 660.0), (x - 250.0, 660.0)]);
            g.wash(at, &shaft, &[dim(light, random.unit() * 0.15), CLEAR], (x, 0.0), (x - 250.0, 540.0));
        }
        for _ in 0..120 {
            let (x, y) = (random.unit() * 1440.0, random.unit().powi(2) * 65.0);
            let (rx, ry) = (12.0 + random.unit() * 89.0, 1.0 + random.unit() * 4.0);
            g.halo(at, (x, y), rx, ry, &[dim(light, 0.28), CLEAR]);
        }
        let (deep, near) = (rgb(0x03242B), rgb(0x041619));
        for (x, height, reach, color, tip) in [
            (1274.0, 670.0, 7.0, deep, dim(jade, 0.63)),
            (154.0, 792.0, -48.0, deep, dim(jade, 0.52)),
            (1415.0, 891.0, -86.0, deep, rgb(0x72BF8A)),
            (56.0, 685.0, 141.0, deep, rgb(0x66B68D)),
            (6.0, 944.0, 41.0, near, deep),
            (216.0, 310.0, -49.0, near, jade),
            (1217.0, 351.0, 13.0, near, jade),
            (1398.0, 620.0, 16.0, near, deep),
        ] {
            stalk(g, at, (x, height, reach), color, tip, &mut random);
        }

        for _ in 0..65 {
            let (x, y) = (26.0 + 261.0 * random.unit(), 900.0 * random.unit());
            let bubble = self.placed(if random.unit() > 0.5 { x } else { 1440.0 - x }, y, 1.0);
            let r = 1.0 + 6.0 * random.unit().powi(4);
            g.stroke(bubble, &circle(Point::ZERO, r), dim(light, 0.45), 0.85);
            g.fill(bubble, &oval(-r * 0.61, -r * 0.65, r * 0.52, r * 0.43), white(0.74));
        }
        let mut body = lines([Point::new(-36.0, 0.0)]);
        quad(&mut body, (22.0, 0.0), (-12.0, -27.0));
        quad(&mut body, (-36.0, 0.0), (-10.0, 28.0));
        let tail = polygon(&[(16.0, 0.0), (40.0, -14.0), (34.0, 0.0), (40.0, 14.0)]);
        for (x, y, s) in [
            (1029.0, 97.0, 0.65),
            (1111.0, 127.0, 1.0),
            (1135.0, 81.0, 0.71),
            (1197.0, 156.0, 0.52),
            (1247.0, 109.0, 0.57),
            (1187.0, 207.0, 0.79),
            (1258.0, 193.0, 0.44),
        ] {
            let fish = self.placed(x, y, s) * Affine::rotate(13.0_f64.to_radians());
            g.fill(fish, &tail, deep);
            g.wash(fish, &body, &[deep, jade, light], (0.0, -7.0), (0.0, 14.0));
            g.fill(fish, &oval(-25.0, -4.0, 4.0, 4.0), light);
        }
    }

    fn stained_glass(&self, g: &mut Pen) {
        self.rose(g, -23.0, 849.0, 0.65, 1);
        self.rose(g, 1463.0, 51.0, 0.65, 2);
        self.rose(g, -12.0, 281.0, 1.0, 0);
        self.rose(g, 1452.0, 619.0, 1.0, 3);
    }

    fn rose(&self, g: &mut Pen, x: f64, y: f64, scale: f64, offset: usize) {
        let (lead, brass) = (rgb(0x090D1B), rgb(0xE9B870));
        let panes = [rgb(0x137D98), rgb(0x5151BA), rgb(0xAD3B70), self.ink.shade_on(0.61, 0x71239B)];
        let highlights = [rgb(0x79FFE4), rgb(0x96B7FF), rgb(0xFFAD67), self.ink.light()];
        let mut glass = self.placed(x, y, scale);
        g.halo(glass, (0.0, 0.0), 505.0, 505.0, &[panes[offset], CLEAR]);
        for r in [350.0, 334.0, 312.0] {
            let rim = circle(Point::ZERO, r);
            g.fill(glass, &rim, if r == 334.0 { panes[offset] } else { lead });
            g.stroke(glass, &rim, dim(brass, 0.78), 2.0);
        }
        let mut petal = lines([Point::new(0.0, -84.0)]);
        petal.curve_to((-12.0, -154.0), (-82.0, -222.0), (0.0, -292.0));
        petal.curve_to((82.0, -222.0), (12.0, -154.0), (0.0, -84.0));
        let shard = polygon(&[(0.0, -73.0), (-18.0, -111.0), (0.0, -223.0), (18.0, -111.0)]);
        let wedge = polygon(&[(0.0, 0.0), (-61.0, -305.0), (61.0, -305.0)]);
        let step = Affine::rotate(22.5_f64.to_radians());
        for i in 0..16 {
            let k = (i + offset) % 4;
            let j = (k + 1) % 4;
            g.wash(glass, &wedge, &[lead, panes[j], lead], (0.0, -305.0), (0.0, -60.0));
            g.stroke(glass, &wedge, lead, 5.0);
            g.wash(glass, &petal, &[highlights[k], panes[k], lead], (-34.0, -288.0), (40.0, -139.0));
            g.stroke(glass, &petal, lead, 8.0);
            g.stroke(glass, &petal, dim(brass, 0.77), 1.3);
            g.wash(glass, &shard, &[brass, panes[k]], (0.0, -80.0), (0.0, -227.0));
            g.stroke(glass, &shard, lead, 4.0);
            glass *= step;
        }
        let jewel = oval(-13.0, -292.0, 26.0, 26.0);
        glass *= Affine::rotate(11.25_f64.to_radians());
        for i in 0..16 {
            let j = (i + offset + 1) % 4;
            g.wash(glass, &jewel, &[highlights[j], panes[j]], (-8.0, -290.0), (8.0, -268.0));
            g.stroke(glass, &jewel, brass, 2.0);
            glass *= step;
        }
        for r in [71.0, 56.0, 39.0] {
            let center = circle(Point::ZERO, r);
            g.wash(glass, &center, &[highlights[offset], panes[offset], lead], (-r, -r), (r, r));
            g.stroke(glass, &center, lead, 7.0);
            g.stroke(glass, &center, brass, 1.6);
        }
    }
}

fn lantern(g: &mut Pen, lamp: Affine, random: &mut Random) {
    let (gold, red, lacquer) = (rgb(0xFFCB77), rgb(0xE73A29), rgb(0x460E26));
    let silk = oval(-83.0, -98.0, 166.0, 196.0);
    g.fill(lamp, &silk, radial(&[rgb(0xFFF5B8), gold, red, lacquer], (-6.0, 17.0), 0.0, 111.0));
    g.clipped(lamp, &silk, |g| {
        for y in (-6..=6).map(|i| f64::from(i) * 14.0) {
            let mut rib = lines([Point::new(-85.0, y)]);
            quad(&mut rib, (85.0, y), (0.0, y * 1.17 + 6.0));
            g.stroke(lamp, &rib, dim(lacquer, 0.43), 2.0);
        }
    });
    for side in [-1.0, 1.0] {
        let cap = RoundedRect::from_rect(rect(-43.0, 91.0 * side - 8.0, 86.0, 16.0), 4.0).to_path(0.01);
        g.wash(lamp, &cap, &[lacquer, rgb(0x933127), lacquer], (-42.0, 0.0), (42.0, 0.0));
        g.stroke(lamp, &cap, dim(gold, 0.87), 1.7);
    }
    g.fill_rect(lamp, rect(-1.0, 99.0, 2.0, 31.0), gold);
    g.fill(lamp, &polygon(&[(0.0, 104.0), (10.0, 115.0), (0.0, 126.0), (-10.0, 115.0)]), gold);
    for i in -5..=5 {
        let x = f64::from(i);
        let mut fringe = lines([Point::new(x, 130.0)]);
        quad(&mut fringe, (x * 2.8 + 10.0, 201.0 + random.unit() * 8.0), (2.0 * x - 6.0, 177.0));
        g.stroke(lamp, &fringe, if i % 3 == 0 { gold } else { red }, 2.0);
    }
}

fn stalk(g: &mut Pen, at: Affine, (x, height, reach): (f64, f64, f64), color: Color, tip: Color, random: &mut Random) {
    let phase = random.unit() * 6.0;
    let stem = |t: f64| Point::new(x + reach * t + 32.0 * (10.0 * t + phase).sin(), 921.0 - height * t);
    g.stroke(at, &lines((0..=80).map(|i| stem(f64::from(i) / 80.0))), color, 5.0);
    let mut blade = lines([Point::ZERO]);
    blade.curve_to((57.0, -27.0), (24.0, -97.0), (84.0, -130.0));
    blade.curve_to((57.0, -87.0), (98.0, -48.0), (0.0, 0.0));
    let bulb = oval(-1.0, -16.0, 10.0, 17.0);
    let n = (height / 36.0) as u32;
    for i in 0..n {
        let root = stem(f64::from(i) / f64::from(n));
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let (sx, sy) = (side * (0.56 + 0.56 * random.unit()), 0.62 + 0.55 * random.unit());
        let leaf = at * Affine::translate(root.to_vec2()) * Affine::scale_non_uniform(sx, sy);
        g.wash(leaf, &blade, &[color, tip], (0.0, 0.0), (84.0, -130.0));
        g.fill(leaf, &bulb, tip);
    }
}

#[cfg(test)]
#[path = "backdrops_tests.rs"]
mod tests;
