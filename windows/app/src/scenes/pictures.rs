//! For tests: puts the break screen's layers together without a window and saves the result.

use super::backdrops::Layer;
use eframe::egui::{Color32, ColorImage, Pos2};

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
