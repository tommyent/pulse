//! The agents' app icons, in colour and grey, the Inbox's mascot, and the small marks both parts are drawn with.

use crate::palette::{Palette, TEXTURE_TINT};
use crate::themes;
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Shape, Stroke, TextureHandle, Vec2, pos2, vec2};
use pulse_core::agents::App;
use std::f32::consts::PI;
use std::sync::OnceLock;

/// Each app's icon, in colour and in grey, and Plannotator's mascot. Loaded the first time one is drawn.
#[derive(Default)]
pub struct Icons {
    apps: OnceLock<[[TextureHandle; 2]; 4]>,
    inbox: OnceLock<(egui::IconData, TextureHandle)>,
}

impl Icons {
    pub fn paint(&self, painter: &Painter, app: App, grey: bool, center: Pos2, size: f32, ink: Color32) {
        let icons = self.apps.get_or_init(|| {
            let files: [(&str, &[u8]); 4] = [
                ("claude", include_bytes!("../../assets/claude.png")),
                ("codex", include_bytes!("../../assets/codex.png")),
                ("grok", include_bytes!("../../assets/grok.png")),
                ("antigravity", include_bytes!("../../assets/antigravity.png")),
            ];
            files.map(|(name, png)| {
                [false, true].map(|grey| {
                    let mut icon = eframe::icon_data::from_png_bytes(png).expect("bundled provider mark");
                    if grey {
                        icon.rgba.as_chunks_mut::<4>().0.iter_mut().for_each(desaturate);
                    }
                    let size = [icon.width as usize, icon.height as usize];
                    let image = egui::ColorImage::from_rgba_unmultiplied(size, &icon.rgba);
                    let name = format!("agent {name}{}", if grey { " grey" } else { "" });
                    painter.ctx().load_texture(name, image, egui::TextureOptions::LINEAR)
                })
            })
        });
        let (index, tint) = match app {
            App::Claude => (0, TEXTURE_TINT),
            App::Codex => (1, TEXTURE_TINT),
            App::Grok => (2, ink), // a white mark
            App::Antigravity => (3, TEXTURE_TINT),
        };
        fitted(painter, &icons[index][usize::from(grey)], center, size, tint);
    }

    /// Plannotator's mascot, for the Inbox ring: raised off a sculpted theme's hub, as the usage rings' logos.
    pub fn inbox(&self, painter: &Painter, center: Pos2, size: f32, palette: Palette) {
        let (icon, texture) = self.inbox.get_or_init(|| {
            let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/inbox.png")).expect("the mascot");
            let image =
                egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
            let texture = painter.ctx().load_texture("Inbox", image, egui::TextureOptions::LINEAR);
            (icon, texture)
        });
        match palette.groove() {
            Some(groove) => themes::raised(painter, "Inbox", icon, center, size, groove),
            None => fitted(painter, texture, center, size, TEXTURE_TINT),
        }
    }
}

fn fitted(painter: &Painter, texture: &TextureHandle, center: Pos2, size: f32, tint: Color32) {
    let aspect = texture.aspect_ratio();
    let bounds = Rect::from_center_size(center, vec2(size * aspect.min(1.0), size / aspect.max(1.0)));
    painter.image(texture.id(), bounds, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), tint);
}

fn desaturate(pixel: &mut [u8; 4]) {
    let [r, g, b, _] = pixel.map(u32::from);
    let grey = ((r * 2126 + g * 7152 + b * 722) / 10_000) as u8;
    pixel[..3].fill(grey);
}

/// Two people, side by side: the agents.
pub fn people(painter: &Painter, center: Pos2, size: f32, ink: Color32) {
    for (x, scale) in [(-0.3, 1.0), (0.36, 0.82)] {
        let s = size * scale;
        let feet = center + vec2(size * x, size * 0.42);
        painter.circle_filled(feet - vec2(0.0, s * 0.66), s * 0.17, ink);
        let shoulders = (0..=12).map(|i| {
            let (sin, cos) = (PI * i as f32 / 12.0).sin_cos();
            feet + vec2(cos * s * 0.29, -sin * s * 0.4)
        });
        painter.add(Shape::convex_polygon(shoulders.collect(), ink, Stroke::NONE));
    }
}

/// An in-tray: the Inbox.
pub fn tray(painter: &Painter, center: Pos2, size: f32, ink: Color32) {
    let at = |x: f32, y: f32| center + vec2(x, y) * size;
    let stroke = Stroke::new((size * 0.09).max(1.0), ink);
    painter.line(vec![at(-0.46, 0.06), at(-0.3, -0.34), at(0.3, -0.34), at(0.46, 0.06)], stroke);
    // its front, with the notch paper is pulled out through
    let front = [
        [at(-0.5, 0.04), at(-0.18, 0.04), at(-0.1, 0.18), at(-0.5, 0.18)],
        [at(0.18, 0.04), at(0.5, 0.04), at(0.5, 0.18), at(0.1, 0.18)],
        [at(-0.5, 0.18), at(0.5, 0.18), at(0.44, 0.4), at(-0.44, 0.4)],
    ];
    for part in front {
        painter.add(Shape::convex_polygon(part.into(), ink, Stroke::NONE));
    }
}

/// A bell with a line through it: a quiet rule holds the sound.
pub fn bell_off(painter: &Painter, center: Pos2, size: f32, ink: Color32) {
    let at = |x: f32, y: f32| center + vec2(x, y) * size;
    let mut bell: Vec<_> = (0..=10)
        .map(|i| {
            let (sin, cos) = (PI * i as f32 / 10.0).sin_cos();
            at(-cos * 0.27, -0.08 - sin * 0.3)
        })
        .collect();
    bell.extend([at(0.38, 0.26), at(-0.38, 0.26)]);
    painter.add(Shape::convex_polygon(bell, ink, Stroke::NONE));
    painter.circle_filled(at(0.0, 0.36), size * 0.09, ink);
    painter.line_segment([at(-0.44, -0.42), at(0.44, 0.44)], Stroke::new((size * 0.1).max(1.0), ink));
}

pub fn check(painter: &Painter, center: Pos2, size: f32, ink: Color32) {
    let points = [vec2(-0.4, 0.02), vec2(-0.1, 0.32), vec2(0.42, -0.32)].map(|p| center + p * size);
    painter.line(points.into(), Stroke::new((size * 0.2).max(1.0), ink));
}

pub fn cross(painter: &Painter, center: Pos2, size: f32, ink: Color32) {
    for d in [Vec2::splat(size / 2.0), vec2(size / 2.0, -size / 2.0)] {
        painter.line_segment([center - d, center + d], Stroke::new(1.3, ink));
    }
}

/// A PC's screen on its stand, before a PC's name.
pub fn screen(painter: &Painter, center: Pos2, size: f32, ink: Color32) {
    let stroke = Stroke::new(1.0, ink);
    let screen = Rect::from_center_size(center - vec2(0.0, size * 0.1), vec2(size, size * 0.66));
    painter.rect_stroke(screen, 1.0, stroke, egui::StrokeKind::Inside);
    let foot = center + vec2(0.0, size * 0.4);
    painter.line_segment([foot - vec2(size * 0.25, 0.0), foot + vec2(size * 0.25, 0.0)], stroke);
}

pub fn play(painter: &Painter, center: Pos2, size: f32, ink: Color32) {
    let points = [vec2(-0.35, -0.45), vec2(0.45, 0.0), vec2(-0.35, 0.45)].map(|p| center + p * size);
    painter.add(Shape::convex_polygon(points.into(), ink, Stroke::NONE));
}
