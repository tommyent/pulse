//! For tests: puts the break screen's layers together without a window and saves the result.

use super::backdrops::Layer;
use eframe::egui::epaint::{ImageData, Primitive, Vertex, textures::TextureFilter};
use eframe::egui::{Color32, ColorImage, Context, FullOutput, Pos2, TextureId, Vec2};
use std::collections::HashMap;

pub struct Sheet {
    image: ColorImage,
    scale: f32,
}

impl Sheet {
    pub fn new(image: ColorImage, scale: f32) -> Self {
        Self { image, scale }
    }

    /// Lays `layer` over what is there, stretched smoothly as the texture is on screen.
    pub fn add(&mut self, layer: &Layer) {
        let [width, height] = self.image.resolution();
        let [w, h] = layer.image.resolution();
        let area = layer.rect * self.scale;
        for y in area.top().max(0.0) as usize..(area.bottom().ceil() as usize).min(height) {
            for x in area.left().max(0.0) as usize..(area.right().ceil() as usize).min(width) {
                let at = Pos2::new(x as f32 + 0.5, y as f32 + 0.5);
                if !area.contains(at) {
                    continue;
                }
                let u = (at.x - area.left()) / area.width() * w as f32 - 0.5;
                let v = (at.y - area.top()) / area.height() * h as f32 - 0.5;
                let pick = |i: f32, j: f32| {
                    let column = i.clamp(0.0, w as f32 - 1.0) as usize;
                    let row = j.clamp(0.0, h as f32 - 1.0) as usize;
                    layer.image.pixels()[row * w + column].to_array().map(f32::from)
                };
                let (i, j) = (u.floor(), v.floor());
                let (a, b, c, d) = (pick(i, j), pick(i + 1.0, j), pick(i, j + 1.0), pick(i + 1.0, j + 1.0));
                let (s, t) = (u - i, v - j);
                let over: [f32; 4] = std::array::from_fn(|k| {
                    (a[k] * (1.0 - s) + b[k] * s) * (1.0 - t) + (c[k] * (1.0 - s) + d[k] * s) * t
                });
                let under = &mut self.image.pixels_mut()[y * width + x];
                let mixed: [u8; 4] = std::array::from_fn(|k| {
                    (over[k] + f32::from(under.to_array()[k]) * (1.0 - over[3] / 255.0)).round() as u8
                });
                *under = Color32::from_rgba_premultiplied(mixed[0], mixed[1], mixed[2], mixed[3]);
            }
        }
    }

    pub fn save(&self, name: &str) {
        let folder = std::env::var_os("PULSE_PICTURES").expect("PULSE_PICTURES names the folder to write to");
        let [width, height] = self.image.resolution();
        let icon = eframe::egui::IconData {
            rgba: self.image.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect(),
            width: width as u32,
            height: height as u32,
        };
        let png = eframe::icon_data::IconDataExt::to_png_bytes(&icon).unwrap();
        std::fs::write(std::path::Path::new(&folder).join(format!("{name}.png")), png).unwrap();
    }
}

/// Draws what egui painted into a picture, as the app's window shows it, without a window or a graphics card.
#[derive(Default)]
pub struct Camera {
    textures: HashMap<TextureId, (ColorImage, bool)>,
}

impl Camera {
    pub fn take(&mut self, ctx: &Context, out: &mut FullOutput, size: Vec2, scale: f32) -> Sheet {
        for (id, deltas) in &out.textures_delta.set {
            for delta in deltas {
                let ImageData::Color(part) = &delta.image;
                let Some(at) = delta.pos else {
                    let smooth = delta.options.magnification == TextureFilter::Linear;
                    self.textures.insert(*id, (ColorImage::clone(part), smooth));
                    continue;
                };
                let whole = &mut self.textures.get_mut(id).expect("a patch follows its texture").0;
                let (stride, [w, h]) = (whole.resolution()[0], part.resolution());
                for y in 0..h {
                    let start = (at[1] + y) * stride + at[0];
                    whole.pixels_mut()[start..start + w].copy_from_slice(&part.pixels()[y * w..][..w]);
                }
            }
        }
        out.textures_delta.clear();
        let [width, height] = [size.x * scale, size.y * scale].map(|v| v.round() as usize);
        let mut image = ColorImage::filled([width, height], Color32::BLACK);
        for part in ctx.tessellate(std::mem::take(&mut out.shapes), scale) {
            let clip = part.clip_rect * scale;
            let clip = [clip.left(), clip.top(), clip.right(), clip.bottom()].map(|v| v.round().max(0.0) as usize);
            let Primitive::Mesh(mesh) = part.primitive else { continue };
            let (texture, smooth) = &self.textures[&mesh.texture_id];
            for corners in mesh.indices.as_chunks::<3>().0 {
                let corners = corners.map(|i| mesh.vertices[i as usize]);
                triangle(&mut image, corners, scale, clip, texture, *smooth);
            }
        }
        Sheet::new(image, scale)
    }
}

fn triangle(image: &mut ColorImage, v: [Vertex; 3], scale: f32, clip: [usize; 4], texture: &ColorImage, smooth: bool) {
    let p = v.map(|v| (f64::from(v.pos.x * scale), f64::from(v.pos.y * scale)));
    let cross = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let area = cross(p[0], p[1], p[2]);
    if area == 0.0 {
        return;
    }
    let [width, height] = image.resolution();
    let low = |f: fn(&(f64, f64)) -> f64| p.iter().map(f).fold(f64::INFINITY, f64::min).max(0.0) as usize;
    let high = |f: fn(&(f64, f64)) -> f64| p.iter().map(f).fold(0.0, f64::max).ceil() as usize;
    for y in low(|p| p.1).max(clip[1])..high(|p| p.1).min(clip[3]).min(height) {
        for x in low(|p| p.0).max(clip[0])..high(|p| p.0).min(clip[2]).min(width) {
            let at = (x as f64 + 0.5, y as f64 + 0.5);
            // a pixel on an edge two triangles share belongs to one of them only
            let inside = |a: (f64, f64), b: (f64, f64), k: f64| {
                let (dx, dy) = ((b.0 - a.0) * area.signum(), (b.1 - a.1) * area.signum());
                k > 0.0 || (k == 0.0 && (dy < 0.0 || (dy == 0.0 && dx > 0.0)))
            };
            let k = [cross(p[1], p[2], at) / area, cross(p[2], p[0], at) / area, cross(p[0], p[1], at) / area];
            if !(inside(p[1], p[2], k[0]) && inside(p[2], p[0], k[1]) && inside(p[0], p[1], k[2])) {
                continue;
            }
            let mix = |f: &dyn Fn(&Vertex) -> f32| (0..3).map(|i| k[i] as f32 * f(&v[i])).sum::<f32>();
            let texel = sample(texture, mix(&|v| v.uv.x), mix(&|v| v.uv.y), smooth);
            let over: [f32; 4] = std::array::from_fn(|c| texel[c] * mix(&|v| f32::from(v.color[c])) / 255.0);
            let under = &mut image.pixels_mut()[y * width + x];
            let mixed: [u8; 4] = std::array::from_fn(|c| {
                (over[c] + f32::from(under[c]) * (1.0 - over[3] / 255.0)).round().clamp(0.0, 255.0) as u8
            });
            *under = Color32::from_rgba_premultiplied(mixed[0], mixed[1], mixed[2], mixed[3]);
        }
    }
}

fn sample(texture: &ColorImage, u: f32, v: f32, smooth: bool) -> [f32; 4] {
    let [w, h] = texture.resolution();
    let pick = |x: f32, y: f32| {
        let (x, y) = (x.clamp(0.0, w as f32 - 1.0) as usize, y.clamp(0.0, h as f32 - 1.0) as usize);
        texture.pixels()[y * w + x].to_array().map(f32::from)
    };
    let (x, y) = (u * w as f32, v * h as f32);
    if !smooth {
        return pick(x.floor(), y.floor());
    }
    let (x, y) = (x - 0.5, y - 0.5);
    let (i, j) = (x.floor(), y.floor());
    let (a, b, c, d) = (pick(i, j), pick(i + 1.0, j), pick(i, j + 1.0), pick(i + 1.0, j + 1.0));
    std::array::from_fn(|k| {
        (a[k] * (1.0 - x + i) + b[k] * (x - i)) * (1.0 - y + j) + (c[k] * (1.0 - x + i) + d[k] * (x - i)) * (y - j)
    })
}
