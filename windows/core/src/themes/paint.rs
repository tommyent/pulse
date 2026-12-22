//! A sculpted theme's slab, rings, bars and discs as pictures: the drawing half of the Mac's `Skin.swift`. The app keeps
//! each as a texture and draws it again only when what it shows changes. Colours are mixed as sRGB values, as the Mac's
//! canvas does. Sizes are in pixels unless a name says otherwise; `u` is a ring unit, where 100 is the ring's size.

use super::skin::{Groove, SkinColor, SkinShadow, Track};
use std::f64::consts::TAU;

type Rgba = [f32; 4];

fn rgba(colour: &SkinColor) -> Rgba {
    colour.srgb8().map(|v| v as f32 / 255.0)
}

/// How much of each pixel a shape covers, 0 to 1.
#[derive(Clone, Debug)]
pub struct Mask {
    pub width: usize,
    pub height: usize,
    a: Vec<f32>,
}

impl Mask {
    /// From a function giving a point's distance to the shape's edge, negative inside.
    fn of(width: usize, height: usize, distance: impl Fn(f64, f64) -> f64) -> Mask {
        let at = |i: usize| ((i % width) as f64 + 0.5, (i / width) as f64 + 0.5);
        let a = (0..width * height).map(at).map(|(x, y)| (0.5 - distance(x, y)).clamp(0.0, 1.0) as f32);
        Mask { width, height, a: a.collect() }
    }

    /// A closed outline's inside, such as a card with its tail; sixteen samples to a pixel.
    pub fn polygon(width: usize, height: usize, points: &[(f64, f64)]) -> Mask {
        let mut a = vec![0.0; width * height];
        let mut crossings: Vec<f64> = Vec::new();
        for sub in 0..height * 4 {
            let y = (sub as f64 + 0.5) / 4.0;
            crossings.clear();
            for (i, p) in points.iter().enumerate() {
                let q = points[(i + 1) % points.len()];
                if (p.1 <= y) != (q.1 <= y) {
                    crossings.push(p.0 + (y - p.1) / (q.1 - p.1) * (q.0 - p.0));
                }
            }
            crossings.sort_by(f64::total_cmp);
            for pair in crossings.as_chunks::<2>().0 {
                let first = |x: f64| ((x * 4.0 - 0.5).ceil().max(0.0) as usize).min(width * 4);
                for x in first(pair[0])..first(pair[1]) {
                    a[sub / 4 * width + x / 4] += 1.0 / 16.0;
                }
            }
        }
        Mask { width, height, a }
    }

    pub fn rounded(width: usize, height: usize, [x, y, w, h]: [f64; 4], radius: f64) -> Mask {
        let r = radius.min(w / 2.0).min(h / 2.0).max(0.0);
        Mask::of(width, height, |px, py| {
            let dx = (px - x - w / 2.0).abs() - (w / 2.0 - r);
            let dy = (py - y - h / 2.0).abs() - (h / 2.0 - r);
            dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r
        })
    }

    /// The mask moved and blurred; outside it there's nothing.
    fn blurred(&self, dx: f64, dy: f64, sigma: f64) -> Mask {
        let (w, h) = (self.width, self.height);
        // A Gaussian moved by less than a pixel, so a shadow's offset needn't be a whole one.
        let kernel = |shift: f64| -> (isize, Vec<f32>) {
            let sigma = sigma.max(0.3);
            let (from, to) = ((shift - 3.0 * sigma).floor() as isize, (shift + 3.0 * sigma).ceil() as isize);
            let weights: Vec<f64> =
                (from..=to).map(|i| (-(i as f64 - shift).powi(2) / (2.0 * sigma * sigma)).exp()).collect();
            let total: f64 = weights.iter().sum();
            (from, weights.iter().map(|v| (v / total) as f32).collect())
        };
        let (from, weights) = kernel(dx);
        let mut across = vec![0.0f32; w * h];
        for (line, out) in self.a.chunks_exact(w).zip(across.chunks_exact_mut(w)) {
            for (x, v) in out.iter_mut().enumerate() {
                for (i, weight) in weights.iter().enumerate() {
                    let source = x as isize - from - i as isize;
                    if (0..w as isize).contains(&source) {
                        *v += weight * line[source as usize];
                    }
                }
            }
        }
        let (from, weights) = kernel(dy);
        let mut a = vec![0.0f32; w * h];
        for (y, out) in a.chunks_exact_mut(w).enumerate() {
            for (i, weight) in weights.iter().enumerate() {
                let source = y as isize - from - i as isize;
                if (0..h as isize).contains(&source) {
                    for (v, s) in out.iter_mut().zip(&across[source as usize * w..]) {
                        *v += weight * s;
                    }
                }
            }
        }
        Mask { width: w, height: h, a }
    }

    fn inverted(&self) -> Mask {
        Mask { a: self.a.iter().map(|v| 1.0 - v).collect(), ..*self }
    }

    fn clipped(mut self, to: &Mask) -> Mask {
        self.a.iter_mut().zip(&to.a).for_each(|(v, c)| *v *= c);
        self
    }
}

/// A logo or symbol: RGBA, 8 bits a channel, alpha not multiplied in.
#[derive(Clone, Copy, Debug)]
pub struct Mark<'a> {
    pub width: usize,
    pub height: usize,
    pub rgba: &'a [u8],
    /// The one colour it's drawn in; `None`: its own colours.
    pub ink: Option<[u8; 4]>,
}

impl Mark<'_> {
    /// The colour, multiplied by its alpha, of the pixel at (`x`, `y`) when the mark is drawn at `scale`.
    fn sample(&self, x: f64, y: f64, scale: f64) -> Rgba {
        let step = (1.0 / scale).max(1.0);
        let taps = step.ceil() as usize;
        let mut sum = [0.0f64; 4];
        for i in 0..taps * taps {
            let part = |n: usize| (n as f64 + 0.5) / taps as f64;
            let (sx, sy) = ((x + part(i % taps)) / scale, (y + part(i / taps)) / scale);
            if sx < 0.0 || sy < 0.0 || sx >= self.width as f64 || sy >= self.height as f64 {
                continue;
            }
            let at = (sy as usize * self.width + sx as usize) * 4;
            let Some(pixel) = self.rgba.get(at..at + 4) else { continue };
            let alpha = pixel[3] as f64 / 255.0;
            for (c, total) in sum.iter_mut().enumerate().take(3) {
                *total += self.ink.map_or(pixel[c], |ink| ink[c]) as f64 / 255.0 * alpha;
            }
            sum[3] += alpha;
        }
        sum.map(|v| (v / (taps * taps) as f64) as f32)
    }
}

/// What a shape is filled with, a point at a time.
enum Fill<'a> {
    Plain(Rgba),
    /// From one point to another, by stops from 0 to 1.
    Linear([f64; 4], &'a [(f64, Rgba)]),
    /// Out from a point.
    Radial([f64; 3], &'a [(f64, Rgba)]),
}

impl Fill<'_> {
    fn at(&self, x: f64, y: f64) -> Rgba {
        let stop = |t: f64, stops: &[(f64, Rgba)]| {
            let after = stops.iter().position(|(at, _)| *at >= t).unwrap_or(stops.len());
            match (after.checked_sub(1).map(|i| stops[i]), stops.get(after)) {
                (Some((_, last)), None) => last,
                (None, first) => first.expect("a gradient has stops").1,
                (Some((a, from)), Some((b, to))) => {
                    let part = ((t - a) / (b - a)) as f32;
                    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * part)
                }
            }
        };
        match self {
            Fill::Plain(colour) => *colour,
            Fill::Linear([x0, y0, x1, y1], stops) => {
                let (dx, dy) = (x1 - x0, y1 - y0);
                stop(((x - x0) * dx + (y - y0) * dy) / (dx * dx + dy * dy).max(1e-9), stops)
            }
            Fill::Radial([cx, cy, radius], stops) => stop((x - cx).hypot(y - cy) / radius, stops),
        }
    }
}

/// A picture being drawn, each colour multiplied by its alpha.
#[derive(Clone, Debug)]
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    px: Vec<Rgba>,
}

impl Canvas {
    fn new(width: usize, height: usize) -> Canvas {
        Canvas { width, height, px: vec![[0.0; 4]; width * height] }
    }

    /// 8 bits a channel, each colour multiplied by its alpha.
    pub fn premultiplied(&self) -> Vec<u8> {
        self.px.iter().flat_map(|p| p.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)).collect()
    }

    fn over(&mut self, i: usize, colour: Rgba) {
        let under = self.px[i];
        self.px[i] = std::array::from_fn(|c| colour[c] + under[c] * (1.0 - colour[3]));
    }

    fn fill(&mut self, mask: &Mask, fill: &Fill) {
        for (i, cover) in mask.a.iter().enumerate() {
            if *cover > 0.0 {
                let [r, g, b, a] = fill.at((i % self.width) as f64 + 0.5, (i / self.width) as f64 + 0.5);
                let a = a * cover;
                self.over(i, [r * a, g * a, b * a, a]);
            }
        }
    }

    /// The shadow `shape` casts, without the shape itself. `accent` stands in for "accent".
    fn drop(&mut self, shape: &Mask, s: &SkinShadow, u: f64, accent: Rgba, clip: Option<&Mask>) {
        let shadow = shape.blurred(s.x * u, s.y * u, s.blur * u / 2.0);
        let shadow = if let Some(clip) = clip { shadow.clipped(clip) } else { shadow };
        self.fill(&shadow, &Fill::Plain(shade(s, accent)));
    }

    /// The shadow of everything outside `shape`, kept to its inside.
    fn inner(&mut self, shape: &Mask, s: &SkinShadow, u: f64, clip: Option<&Mask>) {
        // What lies past the picture's edge is outside the shape too: blur the inside and turn that over.
        let shadow = shape.blurred(s.x * u, s.y * u, s.blur * u / 2.0).inverted().clipped(shape);
        let shadow = if let Some(clip) = clip { shadow.clipped(clip) } else { shadow };
        self.fill(&shadow, &Fill::Plain(shade(s, [0.0; 4])));
    }

    /// A filled shape with its shadows as the Mac layers them: drops under it, inner ones over it.
    fn solid(&mut self, shape: &Mask, fill: &Fill, inner: &[SkinShadow], drop: &[SkinShadow], u: f64) {
        for s in drop.iter().rev() {
            self.drop(shape, s, u, [0.0; 4], None);
        }
        self.fill(shape, fill);
        for s in inner {
            self.inner(shape, s, u, None);
        }
    }
}

fn shade(s: &SkinShadow, accent: Rgba) -> Rgba {
    let [r, g, b, a] = s.colour.as_ref().map_or(accent, rgba);
    [r, g, b, a * s.opacity as f32]
}

// MARK: the slab

/// The room a slab's own shadows need around it, in points.
pub const SLAB_MARGIN: f64 = 12.0;

/// The raised slab in `shape`, whose bounds are `bounds` (left, top, width, height): lit from the top left, a fine
/// grain, no outline. `floats`: it casts its own shadow, which a window's own shadow otherwise does.
pub fn slab(g: &Groove, shape: &Mask, bounds: [f64; 4], pixels_per_point: f64, floats: bool) -> Canvas {
    let mut canvas = Canvas::new(shape.width, shape.height);
    let [x, y, w, h] = bounds;
    let stops = [(0.0, rgba(&g.slab_top)), (0.45, rgba(&g.slab)), (1.0, rgba(&g.slab_bottom))];
    let fill = Fill::Linear([x, y, x + w, y + h], &stops);
    canvas.solid(shape, &fill, &g.raise, if floats { &g.drop } else { &[] }, pixels_per_point);
    let grain = grain();
    for (i, cover) in shape.a.iter().enumerate() {
        // A speck is half a point; a pixel is the average of the four quarters of it.
        let at = |part: f64, whole: usize| (((whole as f64 + part) * 2.0 / pixels_per_point) as usize) % GRAIN;
        let (px, py) = (i % shape.width, i / shape.width);
        let quarters = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)];
        let speck: f32 = quarters.iter().map(|(a, b)| grain[at(*b, py) * GRAIN + at(*a, px)]).sum::<f32>() / 4.0;
        let a = speck * g.grain as f32 * cover;
        canvas.over(i, [a; 4]);
    }
    canvas
}

const GRAIN: usize = 128;

/// White specks of random strength, the same at every launch.
fn grain() -> &'static [f32] {
    static SPECKS: std::sync::LazyLock<Vec<f32>> = std::sync::LazyLock::new(|| {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut byte = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 32) as u8
        };
        (0..GRAIN * GRAIN).map(|_| if byte() > 160 { byte() as f32 / 255.0 } else { 0.0 }).collect()
    });
    &SPECKS
}

// MARK: the rings

/// A ring's place in its picture, a square 1.2 times the ring's size: the channel reaches past the ring's frame.
#[derive(Clone, Copy, Debug)]
pub struct RingBox {
    side: usize,
    u: f64,
    two_tracks: bool,
}

pub const RING_ROOM: f64 = 1.2;

impl RingBox {
    pub fn new(size: f64, two_tracks: bool) -> RingBox {
        RingBox { side: (size * RING_ROOM).ceil().max(1.0) as usize, u: size / 100.0, two_tracks }
    }

    /// The picture's side.
    pub fn side(&self) -> usize {
        self.side
    }

    fn centre(&self) -> f64 {
        self.side as f64 / 2.0
    }

    fn circle(&self, radius: f64) -> Mask {
        let c = self.centre();
        Mask::of(self.side, self.side, |x, y| (x - c).hypot(y - c) - radius * self.u)
    }

    fn channel(&self, track: &Track) -> Mask {
        let c = self.centre();
        let (r, half) = (track.radius * self.u, track.channel * self.u / 2.0);
        Mask::of(self.side, self.side, |x, y| ((x - c).hypot(y - c) - r).abs() - half)
    }

    /// The colour's tube, round at both ends, clockwise from the top.
    fn tube(&self, track: &Track, percent: f64) -> Mask {
        let c = self.centre();
        let (r, half) = (track.radius * self.u, track.tube * self.u / 2.0);
        let end = percent.min(100.0) / 100.0 * TAU;
        let cap = |angle: f64| (c + r * angle.sin(), c - r * angle.cos());
        let (first, last) = (cap(0.0), cap(end));
        Mask::of(self.side, self.side, |x, y| {
            let angle = (x - c).atan2(c - y).rem_euclid(TAU);
            let from = if angle <= end {
                ((x - c).hypot(y - c) - r).abs()
            } else {
                (x - first.0).hypot(y - first.1).min((x - last.0).hypot(y - last.1))
            };
            from - half
        })
    }

    fn tracks<'a>(&self, g: &'a Groove) -> impl Iterator<Item = &'a Track> {
        [&g.outer, &g.inner].into_iter().take(if self.two_tracks { 2 } else { 1 })
    }

    fn hub(&self, g: &Groove) -> f64 {
        if self.two_tracks { g.hub_double } else { g.hub_single }
    }
}

/// What never moves under the colour: the puck, and the channels pressed into it or the slab.
pub fn ring_under(g: &Groove, place: RingBox) -> Canvas {
    let (mut canvas, c, u) = (Canvas::new(place.side, place.side), place.centre(), place.u);
    if let Some(porthole) = &g.porthole {
        let puck = place.circle(porthole.radius);
        canvas.drop(&puck, &porthole.lip, u, [0.0; 4], None);
        let stops = [(0.0, rgba(&g.face_top)), (0.5, rgba(&g.face)), (1.0, rgba(&g.face_bottom))];
        let reach = 42.0 * u;
        canvas.fill(&puck, &Fill::Linear([c - reach, c - reach, c + reach, c + reach], &stops));
        for s in &porthole.inner {
            canvas.inner(&puck, s, u, None);
        }
    }
    for track in place.tracks(g) {
        let channel = place.channel(track);
        canvas.drop(&channel, &g.press_lip, u, [0.0; 4], None);
        canvas.fill(&channel, &Fill::Plain(rgba(&g.floor)));
        for s in &g.press_inner {
            canvas.inner(&channel, s, u, None);
        }
    }
    canvas
}

/// The colour on the channels' floors, the only layer an animated value draws again. Values are 0 to 100.
pub fn ring_colour(g: &Groove, place: RingBox, colour: [u8; 4], outer: f64, inner: f64) -> Canvas {
    let mut canvas = Canvas::new(place.side, place.side);
    let colour = colour.map(|v| v as f32 / 255.0);
    for (track, percent) in place.tracks(g).zip([outer, inner]) {
        if percent > 0.0 {
            let (channel, tube) = (place.channel(track), place.tube(track, percent));
            canvas.drop(&tube, &g.tube_bleed, place.u, colour, Some(&channel));
            let lit = tube.clone().clipped(&channel);
            canvas.fill(&lit, &Fill::Plain(colour));
            canvas.inner(&tube, &g.tube_inner, place.u, Some(&channel));
        }
    }
    canvas
}

/// What never moves over the colour: the wall's shadow, the hub, the cap disc at its level (0 to 1), and the marks
/// (a logo, how far down and right of the middle it lies, and its longer side), in pixels.
pub fn ring_over(g: &Groove, place: RingBox, hub: bool, disc: Option<f64>, marks: &[(Mark, f64, f64)]) -> Canvas {
    let (mut canvas, c, u) = (Canvas::new(place.side, place.side), place.centre(), place.u);
    if let Some(wall) = &g.wall {
        for track in place.tracks(g) {
            canvas.inner(&place.channel(track), wall, u, None);
        }
    }
    if hub {
        let dome = place.circle(place.hub(g));
        let stops = [(0.0, rgba(&g.face_top)), (0.6, rgba(&g.face)), (1.0, rgba(&g.face_bottom))];
        canvas.fill(&dome, &Fill::Radial([c - 12.0 * u, c - 16.0 * u, 46.0 * u], &stops));
        for s in &g.dome {
            canvas.inner(&dome, s, u, None);
        }
    }
    if let Some(level) = disc {
        let radius = place.hub(g) - 2.5;
        let (well, r) = (place.circle(radius), radius * u);
        canvas.drop(&well, &g.press_lip, u, [0.0; 4], None);
        canvas.fill(&well, &Fill::Plain(disc_floor(g)));
        let [red, green, blue, alpha] = g.disc_ink.as_ref().map_or([1.0; 4], rgba);
        let stops = [(0.0, [red, green, blue, alpha * 0.42]), (1.0, [red, green, blue, alpha * 0.2])];
        let top = c + r - 2.0 * r * level.clamp(0.0, 1.0);
        let filled = Mask::of(place.side, place.side, |_, y| top - y).clipped(&well);
        canvas.fill(&filled, &Fill::Linear([c, c - r, c, c + r], &stops));
        for s in &g.press_inner {
            canvas.inner(&well, s, u, None);
        }
    }
    logo(&mut canvas, marks, &g.logo_drop, &g.logo_inner, u);
    canvas
}

/// A logo standing off a slab, `side` pixels, with room for its shadows around.
pub fn raised(g: &Groove, marks: &[(Mark, f64, f64)], side: f64, pixels_per_point: f64) -> Canvas {
    let room = (side + 2.0 * BUBBLE_MARGIN * pixels_per_point).ceil() as usize;
    let mut canvas = Canvas::new(room, room);
    logo(&mut canvas, marks, &g.glyph, &[], pixels_per_point);
    canvas
}

/// Logos in the middle of a square, as one shape with its shadows.
fn logo(canvas: &mut Canvas, marks: &[(Mark, f64, f64)], drop: &[SkinShadow], inner: &[SkinShadow], u: f64) {
    let (side, c) = (canvas.width, canvas.width as f64 / 2.0);
    if !marks.is_empty() {
        let mut logo = Canvas::new(side, side);
        for (mark, offset, longer) in marks {
            let scale = longer / mark.width.max(mark.height) as f64;
            let left = c + offset - mark.width as f64 * scale / 2.0;
            let top = c + offset - mark.height as f64 * scale / 2.0;
            for i in 0..logo.px.len() {
                let (x, y) = ((i % side) as f64, (i / side) as f64);
                logo.over(i, mark.sample(x - left, y - top, scale));
            }
        }
        let shape = Mask { width: side, height: side, a: logo.px.iter().map(|p| p[3]).collect() };
        for s in drop.iter().rev() {
            canvas.drop(&shape, s, u, [0.0; 4], None);
        }
        for (i, colour) in logo.px.iter().enumerate() {
            canvas.over(i, *colour);
        }
        for s in inner {
            canvas.inner(&shape, s, u, None);
        }
    }
}

/// The cap disc's well: the theme's, or the floor lifted 16% toward white.
fn disc_floor(g: &Groove) -> Rgba {
    g.disc_well.as_ref().map_or_else(|| lifted(&g.floor, 0.16), rgba)
}

/// The agents' discs: the theme's colour, or the hub's face lifted 9% toward white.
pub fn bubble_fill(g: &Groove) -> [u8; 4] {
    g.bubble.as_ref().map_or_else(|| lifted(&g.face, 0.09), rgba).map(|v| (v * 255.0).round() as u8)
}

fn lifted(colour: &SkinColor, part: f32) -> Rgba {
    let [r, g, b, a] = rgba(colour);
    [r + (1.0 - r) * part, g + (1.0 - g) * part, b + (1.0 - b) * part, a]
}

// MARK: discs and bars

pub const BUBBLE_MARGIN: f64 = 3.0;

/// A disc standing on the slab, the agents ring's bubbles and the rings' badges, `BUBBLE_MARGIN` points of room around.
pub fn bubble(g: &Groove, diameter: f64, pixels_per_point: f64, fill: [u8; 4]) -> Canvas {
    let side = (diameter + 2.0 * BUBBLE_MARGIN * pixels_per_point).ceil() as usize;
    let c = side as f64 / 2.0;
    let shape = Mask::of(side, side, |x, y| (x - c).hypot(y - c) - diameter / 2.0);
    let mut canvas = Canvas::new(side, side);
    let fill = Fill::Plain(fill.map(|v| v as f32 / 255.0));
    let drop = std::slice::from_ref(&g.bubble_drop);
    canvas.solid(&shape, &fill, &g.bubble_inner, drop, pixels_per_point);
    canvas
}

pub const BAR_MARGIN: f64 = 4.0;

/// A card's bar `width` points wide, `BAR_MARGIN` points of room around: a slot pressed into the slab, the window's
/// colour raised in it. Nothing at 0; any use at all shows at least a dot.
pub fn bar(g: &Groove, width: f64, pixels_per_point: f64, percent: f64, colour: [u8; 4]) -> Canvas {
    let s = pixels_per_point;
    let size = |points: f64| ((points + 2.0 * BAR_MARGIN) * s).ceil().max(1.0) as usize;
    let (w, h) = (size(width), size(g.bar_slot));
    let mut canvas = Canvas::new(w, h);
    let edge = BAR_MARGIN * s;
    let slot = Mask::rounded(w, h, [edge, edge, width * s, g.bar_slot * s], g.bar_radius * s);
    let lip = std::slice::from_ref(&g.bar_lip);
    canvas.solid(&slot, &Fill::Plain(rgba(&g.bar_floor)), &g.bar_press, lip, s);
    if percent > 0.0 {
        let inset = (g.bar_slot - g.bar_fill) / 2.0;
        let long = g.bar_fill.max((width - 2.0 * inset) * percent.min(100.0) / 100.0);
        let at = edge + inset * s;
        let radius = (g.bar_radius - 2.0).max(0.0);
        let fill = Mask::rounded(w, h, [at, at, long * s, g.bar_fill * s], radius * s);
        let drop = std::slice::from_ref(&g.fill_drop);
        canvas.solid(&fill, &Fill::Plain(colour.map(|v| v as f32 / 255.0)), &g.fill_inner, drop, s);
    }
    canvas
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themes::{built_in, built_ins};

    fn look(id: &str) -> &'static Groove {
        built_in(id).unwrap().file.look.groove.as_ref().unwrap()
    }

    fn pixel(canvas: &Canvas, x: usize, y: usize) -> [u8; 4] {
        let i = (y * canvas.width + x) * 4;
        canvas.premultiplied()[i..i + 4].try_into().unwrap()
    }

    fn grey([r, g, b, _]: [u8; 4]) -> i32 {
        (r as i32 + g as i32 + b as i32) / 3
    }

    #[test]
    fn shapes_cover_their_area() {
        let area = |m: &Mask| m.a.iter().sum::<f32>() as f64;
        let near = |got: f64, want: f64| assert!((got - want).abs() < want * 0.01, "{got}, not {want}");
        near(area(&Mask::polygon(100, 100, &[(10.0, 10.0), (90.0, 10.0), (90.0, 60.0), (10.0, 60.0)])), 4000.0);
        near(area(&Mask::polygon(100, 100, &[(10.0, 10.0), (90.5, 10.0), (10.0, 90.5)])), 3240.0);
        near(area(&Mask::rounded(100, 100, [10.0, 20.0, 80.0, 50.0], 0.0)), 4000.0);
        near(area(&Mask::rounded(100, 100, [10.0, 10.0, 80.0, 80.0], 40.0)), 5026.5);
        let place = RingBox::new(200.0, false);
        let track = Track { radius: 40.0, channel: 20.0, tube: 10.0 };
        near(area(&place.channel(&track)), TAU * 80.0 * 40.0);
        near(area(&place.tube(&track, 100.0)), TAU * 80.0 * 20.0);
        // Half the ring and its two round ends.
        near(area(&place.tube(&track, 50.0)), TAU * 40.0 * 20.0 + 314.2);
        let square = Mask::rounded(100, 100, [40.0, 40.0, 20.0, 20.0], 0.0);
        let moved = square.blurred(5.0, -3.0, 4.0);
        near(area(&moved), 400.0);
        let middle = |axis: fn(usize) -> usize| {
            moved.a.iter().enumerate().map(|(i, v)| axis(i) as f64 * *v as f64).sum::<f64>() / area(&moved) + 0.5
        };
        near(middle(|i| i % 100), 55.0);
        near(middle(|i| i / 100), 47.0);
    }

    #[test]
    fn the_colour_runs_clockwise_from_the_top_in_its_channel() {
        for id in ["groove", "groove-white", "groove-black"] {
            let (g, place) = (look(id), RingBox::new(200.0, false));
            let colour = [255, 0, 0, 255];
            let canvas = ring_colour(g, place, colour, 25.0, 0.0);
            let r = g.outer.radius * 2.0;
            let at = |turn: f64| {
                let a = turn * TAU;
                pixel(&canvas, (120.0 + r * a.sin()) as usize, (120.0 - r * a.cos()) as usize)
            };
            assert!(at(0.125)[3] == 255 && at(0.125)[0] > 180, "{id}: {:?}", at(0.125));
            assert_eq!((at(0.5), at(0.75)), ([0; 4], [0; 4]), "{id}");
            assert_eq!(pixel(&canvas, 120, 120), [0; 4], "{id}: nothing outside the channel");
            let empty = ring_colour(g, place, colour, 0.0, 0.0);
            assert!(empty.premultiplied().iter().all(|v| *v == 0), "{id}: nothing at 0");
        }
    }

    #[test]
    fn channels_are_pressed_in_and_slabs_stand_out() {
        let g = look("groove");
        let under = ring_under(g, RingBox::new(200.0, false));
        let r = g.outer.radius * 2.0;
        let floor = |down: f64| grey(pixel(&under, 120, (120.0 + down) as usize));
        assert!(floor(-r) < 40 && floor(r) < 60, "a dark floor: {} {}", floor(-r), floor(r));

        let shape = Mask::rounded(200, 200, [24.0, 24.0, 152.0, 152.0], 36.0);
        let slab = slab(g, &shape, [24.0, 24.0, 152.0, 152.0], 2.0, true);
        assert_eq!(pixel(&slab, 100, 100)[3], 255);
        assert!(grey(pixel(&slab, 40, 60)) > grey(pixel(&slab, 160, 140)), "lit from the top left");
        assert!(pixel(&slab, 100, 180)[3] > pixel(&slab, 100, 4)[3], "its shadow falls below it");
        let flush = super::slab(g, &shape, [24.0, 24.0, 152.0, 152.0], 2.0, false);
        assert_eq!(pixel(&flush, 100, 180)[3], 0, "none where the window has its own");
    }

    #[test]
    fn the_hub_holds_the_disc_and_the_mark() {
        let (g, place) = (look("groove"), RingBox::new(200.0, false));
        let half = ring_over(g, place, true, Some(0.5), &[]);
        let r = (g.hub_single - 2.5) * 2.0;
        let at = |down: f64| grey(pixel(&half, 120, (120.0 + down) as usize));
        assert!(at(r * 0.3) > at(-r * 0.3) + 20, "full below, empty above: {} {}", at(r * 0.3), at(-r * 0.3));

        let white = [255u8; 4 * 4 * 4];
        let mark = Mark { width: 4, height: 4, rgba: &white, ink: Some([0, 200, 0, 255]) };
        let marked = ring_over(g, place, true, None, &[(mark, 0.0, 40.0)]);
        let [red, green, _, alpha] = pixel(&marked, 120, 120);
        assert!(green > 150 && red < 60 && alpha == 255, "{red} {green}");
        assert_eq!(pixel(&marked, 120, 170), pixel(&ring_over(g, place, true, None, &[]), 120, 170));
    }

    #[test]
    fn a_bar_fills_from_the_left_and_shows_a_dot_for_any_use() {
        let g = look("groove");
        let red = |percent: f64, x: f64| {
            let canvas = bar(g, 100.0, 2.0, percent, [255, 0, 0, 255]);
            let [r, _, b, _] = pixel(&canvas, ((BAR_MARGIN + x) * 2.0) as usize, canvas.height / 2);
            r as i32 - b as i32 > 100
        };
        assert_eq!((red(50.0, 25.0), red(50.0, 75.0)), (true, false));
        assert_eq!((red(0.0, 4.0), red(0.1, 4.0), red(0.1, 25.0)), (false, true, false));
        assert!(red(250.0, 90.0));
    }

    /// A sheet of every sculpted built-in to look at, as a PPM file: `PULSE_SHEET=<file> cargo test -p pulse-core
    /// themes::paint::tests::sheet -- --ignored`.
    #[test]
    #[ignore = "writes a picture to look at"]
    fn sheet() {
        let looks: Vec<&Groove> = built_ins().iter().filter_map(|t| t.file.look.groove.as_deref()).collect();
        let (cell_w, cell_h, scale) = (560usize, 260usize, 2.0);
        let (width, height) = (cell_w * 2, cell_h * looks.len().div_ceil(2));
        let mut page = Canvas::new(width, height);
        page.px.fill([0.45, 0.5, 0.55, 1.0]);
        for (n, g) in looks.iter().enumerate() {
            let (left, top) = (n % 2 * cell_w, n / 2 * cell_h);
            let mut put = |canvas: &Canvas, x: usize, y: usize| {
                for i in 0..canvas.px.len() {
                    page.over((top + y + i / canvas.width) * width + left + x + i % canvas.width, canvas.px[i]);
                }
            };
            let bounds = [24.0, 24.0, 500.0, 200.0];
            put(&slab(g, &Mask::rounded(548, 250, bounds, 36.0), bounds, scale, true), 0, 0);
            let accents =
                &built_ins().iter().find(|t| t.file.look.groove.as_deref() == Some(*g)).unwrap().file.look.accents;
            let rings =
                [(&accents.claude, 62.0, None), (&accents.codex, 7.0, Some(20.0)), (&accents.grok, 100.0, None)];
            for (i, (colour, outer, inner)) in rings.into_iter().enumerate() {
                let place = RingBox::new(112.0, inner.is_some());
                let disc = (i == 2).then_some(0.6);
                let (x, y) = (40 + i * 145, 36);
                put(&ring_under(g, place), x, y);
                put(&ring_colour(g, place, colour.srgb8(), outer, inner.unwrap_or(0.0)), x, y);
                put(&ring_over(g, place, true, disc, &[]), x, y);
            }
            put(&bar(g, 150.0, scale, 45.0, accents.claude.srgb8()), 40, 178);
            put(&bubble(g, 32.0, scale, bubble_fill(g)), 400, 178);
        }
        let mut out = format!("P6 {width} {height} 255\n").into_bytes();
        out.extend(page.premultiplied().as_chunks::<4>().0.iter().flat_map(|p| p[..3].to_vec()));
        std::fs::write(std::env::var("PULSE_SHEET").expect("PULSE_SHEET names the file"), out).unwrap();
    }

    /// Every built-in sculpted theme draws at the sizes and scales Pulse uses, and quickly enough to draw on a change.
    #[test]
    fn every_sculpted_built_in_draws() {
        let mut count = 0;
        for g in built_ins().iter().filter_map(|t| t.file.look.groove.as_ref()) {
            for (size, two_tracks) in [(28.0, false), (28.0, true), (47.6, true)] {
                let place = RingBox::new(size, two_tracks);
                let under = ring_under(g, place);
                assert_eq!((under.width, under.width), (under.height, (size * 1.2f64).ceil() as usize));
                assert!(under.px.iter().flatten().all(|v| v.is_finite()));
                assert!(ring_over(g, place, true, Some(1.0), &[]).px.iter().flatten().all(|v| v.is_finite()));
            }
            assert_eq!(bubble(g, 20.0, 2.0, bubble_fill(g)).width, 32);
            count += 1;
        }
        assert!(count >= 10, "{count}");
    }
}
