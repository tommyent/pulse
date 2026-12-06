use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, TextureHandle, Vec2};
use pulse_core::{Provider, ProviderId, Ring};
use std::f32::consts::{FRAC_PI_2, TAU};

pub const TRACK: Color32 = Color32::from_rgb(0x30, 0x30, 0x33);

// Classic's Circle.stroke is centered. epaint's circle_stroke draws outside its radius.
fn arc(painter: &Painter, center: Pos2, radius: f32, stroke: Stroke, percent: f32) {
    if percent <= 0.0 {
        return;
    }
    let steps = (TAU * radius * painter.ctx().pixels_per_point() / 2.0).ceil().max(16.0);
    let point = |turn: f32| center + Vec2::angled(TAU * turn - FRAC_PI_2) * radius;
    let end = percent.min(100.0) / 100.0;
    let mut points: Vec<_> = (0..(steps * end).ceil() as usize).map(|i| point(i as f32 / steps)).collect();
    if end == 1.0 {
        painter.add(Shape::closed_line(points, stroke));
    } else {
        points.push(point(end));
        painter.add(Shape::line(points, stroke));
        for cap in [point(0.0), point(end)] {
            painter.circle_filled(cap, stroke.width / 2.0, stroke.color);
        }
    }
}

pub fn accent(id: ProviderId, pool: usize) -> Color32 {
    // Classic's Display P3 accents converted to the renderer's sRGB gamut.
    match (id, pool) {
        (ProviderId::Claude, _) => Color32::from_rgb(255, 87, 0),
        (ProviderId::Codex, _) => Color32::from_rgb(0, 83, 255),
        (ProviderId::Grok, _) => Color32::from_rgb(255, 180, 0),
        (ProviderId::Antigravity, 0) => Color32::from_rgb(128, 33, 255),
        (ProviderId::Antigravity, _) => Color32::from_rgb(0, 208, 247),
    }
}

pub struct Marks {
    pub gloss: TextureHandle,
    claude: TextureHandle,
    codex: TextureHandle,
    grok: TextureHandle,
    antigravity: TextureHandle,
    openai: TextureHandle,
    cap_level: TextureHandle,
    cap_glint: TextureHandle,
}

impl Marks {
    pub fn load(ctx: &egui::Context) -> Self {
        let load = |name, png: &[u8]| {
            let icon = eframe::icon_data::from_png_bytes(png).expect("bundled provider mark");
            let image =
                egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
            ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
        };
        let glint = (0..64 * 64)
            .map(|i| {
                let uv = (egui::vec2((i % 64) as f32, (i / 64) as f32) + Vec2::splat(0.5)) / 64.0;
                let light = (1.0 - (uv - egui::vec2(0.31, 0.25)).length() / 0.21).max(0.0);
                Color32::from_white_alpha((255.0 * 0.22 * light).round() as u8)
            })
            .collect();
        Self {
            gloss: crate::classic::gloss(ctx),
            cap_level: ctx.load_texture(
                "Cap level",
                egui::ColorImage::new([1, 2], vec![Color32::from_white_alpha(107), Color32::from_white_alpha(51)]),
                egui::TextureOptions::LINEAR,
            ),
            cap_glint: ctx.load_texture(
                "Cap glint",
                egui::ColorImage::new([64, 64], glint),
                egui::TextureOptions::LINEAR,
            ),
            claude: load("Claude", include_bytes!("../assets/claude.png")),
            codex: load("Codex", include_bytes!("../assets/codex.png")),
            grok: load("Grok", include_bytes!("../assets/grok.png")),
            antigravity: load("Antigravity", include_bytes!("../assets/antigravity.png")),
            openai: load("OpenAI", include_bytes!("../assets/openai.png")),
        }
    }

    pub fn paint(&self, painter: &Painter, id: ProviderId, pool: Option<&str>, center: Pos2, size: f32, ink: Color32) {
        let draw = |texture: &TextureHandle, center, size| {
            let aspect = texture.aspect_ratio();
            let bounds = Rect::from_center_size(center, egui::vec2(size * aspect.min(1.0), size / aspect.max(1.0)));
            let tint =
                if texture.id() == self.grok.id() || texture.id() == self.openai.id() { ink } else { Color32::WHITE };
            painter.image(texture.id(), bounds, Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)), tint);
        };
        let paired =
            pool.is_some_and(|p| p.eq_ignore_ascii_case("Claude and GPT") || p.eq_ignore_ascii_case("Claude & GPT"));
        if id == ProviderId::Antigravity && paired {
            draw(&self.claude, center - Vec2::splat(size * 0.23), size * 0.82);
            draw(&self.openai, center + Vec2::splat(size * 0.23), size * 0.72);
        } else {
            let mark = match id {
                ProviderId::Claude => &self.claude,
                ProviderId::Codex => &self.codex,
                ProviderId::Grok => &self.grok,
                ProviderId::Antigravity => &self.antigravity,
            };
            draw(mark, center, size);
        }
    }
}

pub struct Reading<'a> {
    pub provider: &'a Provider,
    pub ring: &'a Ring,
    pub remaining: bool,
}

impl Reading<'_> {
    pub fn percent(&self, index: Option<usize>) -> Option<f32> {
        let window = self.provider.windows.get(index?)?;
        window.percent_shown(self.remaining).map(|n| n.clamp(0.0, 100.0) as f32)
    }

    pub fn caption(&self) -> String {
        self.ring
            .outer
            .and_then(|i| self.provider.windows.get(i)?.whole_percent(self.remaining))
            .map_or_else(|| "—".into(), |n| format!("{n}%"))
    }

    pub fn near_limit(&self) -> bool {
        self.ring.near_limit
    }

    pub fn color(&self) -> Color32 {
        accent(self.provider.id, self.ring.color_index)
    }

    pub fn name(&self) -> String {
        let mut name = self.provider.name.clone();
        if let Some(pool) = &self.ring.pool {
            name.push_str(" · ");
            name.push_str(pool);
        }
        name
    }

    pub fn description(&self) -> String {
        let spoken = if self.remaining { &self.ring.spoken_left } else { &self.ring.spoken_used };
        let value = if spoken.is_empty() { "usage unavailable" } else { spoken };
        let mut text = format!(
            "{value}{}{}",
            if self.provider.stale { ", stale" } else { "" },
            if self.near_limit() { ", near limit" } else { "" }
        );
        if let Some(health) = &self.provider.health_message {
            text.push_str(". ");
            text.push_str(health);
        }
        text
    }

    pub fn paint(&self, painter: &Painter, marks: &Marks, center: Pos2, size: f32) {
        let mut face = painter.clone();
        if self.provider.stale {
            face.multiply_opacity(0.5);
        }
        if self.ring.disc.is_some() {
            let radius = size * 0.305;
            face.circle_filled(center, radius, Color32::from_white_alpha(36));
            let level = self.percent(self.ring.disc).unwrap_or_default() / 100.0;
            let rect = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
            let disc = egui::epaint::RectShape::filled(rect, radius, Color32::WHITE);
            if level > 0.0 {
                let mut clip = rect;
                clip.min.y = clip.max.y - clip.height() * level;
                // The centers of the two texels span just the filled part of the disc.
                let uv = Rect::from_min_max(egui::pos2(0.0, 0.75 - 0.5 / level), egui::pos2(1.0, 0.75));
                face.with_clip_rect(clip).add(disc.clone().with_texture(marks.cap_level.id(), uv));
            }
            face.add(disc.with_texture(marks.cap_glint.id(), Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0))));
            let rim = (2.0 * radius * 0.03).max(0.5);
            arc(&face, center, radius - rim / 2.0, Stroke::new(rim, Color32::from_white_alpha(41)), 100.0);
        }
        let outer = self.percent(self.ring.outer).unwrap_or_default();
        if outer < 100.0 {
            arc(&face, center, size * 0.5, Stroke::new(size * 0.12, TRACK), 100.0);
        }
        arc(&face, center, size * 0.5, Stroke::new(size * 0.12, self.color()), outer);
        if let Some(inner) = self.percent(self.ring.inner) {
            arc(&face, center, size * 0.34, Stroke::new(size * 0.07, self.color()), inner);
        }
        marks.paint(
            &face,
            self.provider.id,
            self.ring.pool.as_deref(),
            center,
            size * 0.4,
            Color32::from_white_alpha(217),
        );
        if self.near_limit() {
            let badge = center + Vec2::splat(size * 0.34);
            let radius = (size * 0.14).max(5.0);
            painter.circle_filled(badge, radius, Color32::from_rgb(200, 40, 54));
            painter.text(badge, Align2::CENTER_CENTER, "!", FontId::proportional(radius * 1.7), Color32::WHITE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::epaint::Primitive;
    use pulse_core::{Scenario, StubService, UsageService};
    use std::time::{Duration, SystemTime};

    #[test]
    fn colored_pixels_stay_in_the_classic_ring_bands() {
        let center = egui::pos2(60.0, 60.0);
        let mut report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            let ctx = egui::Context::default();
            ctx.set_theme(theme);
            // Get the actual cap vertices rather than an atlas quad with transparent corners.
            ctx.tessellation_options_mut(|o| o.prerasterized_discs = false);
            let marks = Marks::load(&ctx);
            for provider in
                report.providers.iter_mut().filter(|p| matches!(p.id, ProviderId::Claude | ProviderId::Grok))
            {
                let r = &provider.rings[0];
                let color = accent(provider.id, r.color_index);
                for size in [28.0, 52.0] {
                    for value in [0.0, 2.0, 50.0, 100.0] {
                        for w in &mut provider.windows {
                            w.percent_used = Some(value);
                        }
                        let mut out = ctx.run_ui(Default::default(), |ui| {
                            Reading { provider, ring: r, remaining: false }.paint(ui.painter(), &marks, center, size);
                        });
                        out.textures_delta.clear();
                        let mut outer = false;
                        let mut inner = false;
                        let mut track = false;
                        for item in ctx.tessellate(out.shapes, out.pixels_per_point) {
                            let Primitive::Mesh(mesh) = item.primitive else { continue };
                            for v in mesh.vertices {
                                if v.color != color && v.color != TRACK {
                                    continue;
                                }
                                let radius = v.pos.distance(center);
                                let in_outer = (radius - size * 0.5).abs() <= size * 0.06 + 0.1;
                                let in_inner = (radius - size * 0.34).abs() <= size * 0.035 + 0.1;
                                if v.color == TRACK {
                                    assert!(in_outer, "track at {radius} for size {size}");
                                    track = true;
                                } else {
                                    assert!(in_outer || in_inner, "arc at {radius} for size {size}, {value}%");
                                    outer |= in_outer;
                                    inner |= in_inner;
                                }
                            }
                        }
                        assert_eq!(
                            (track, outer, inner),
                            (value < 100.0, value > 0.0, value > 0.0 && r.inner.is_some())
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn rings_use_pool_artwork_and_the_cores_window_indexes() {
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let claude = &report.providers[0];
        let ring = &claude.rings[0];
        let reading = Reading { provider: claude, ring, remaining: true };
        assert_eq!(
            (reading.percent(ring.outer), reading.percent(ring.inner), reading.percent(ring.disc)),
            (Some(86.0), Some(43.0), Some(89.0))
        );
        assert_eq!(reading.caption(), "86%");

        let provider = report.providers.iter().find(|p| p.id == ProviderId::Antigravity).unwrap();
        let ctx = egui::Context::default();
        let marks = Marks::load(&ctx);
        for mask in [include_bytes!("../assets/grok.png").as_slice(), include_bytes!("../assets/openai.png").as_slice()]
        {
            let rgba = eframe::icon_data::from_png_bytes(mask).unwrap().rgba;
            assert!(
                rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 192).all(|p| p[..3] == [255; 3]),
                "monochrome artwork must take its color from the surface's text color"
            );
        }
        for (i, ring) in provider.rings.iter().enumerate() {
            let reading = Reading { provider, ring, remaining: false };
            let mut output =
                ctx.run_ui(Default::default(), |ui| reading.paint(ui.painter(), &marks, egui::pos2(40.0, 40.0), 52.0));
            output.textures_delta.clear();
            let meshes = ctx.tessellate(output.shapes, output.pixels_per_point);
            let textures: Vec<_> = meshes
                .iter()
                .filter_map(|p| match &p.primitive {
                    Primitive::Mesh(mesh) => Some(mesh.texture_id),
                    _ => None,
                })
                .collect();
            assert_eq!(textures.contains(&marks.antigravity.id()), i == 0);
            assert_eq!(textures.contains(&marks.claude.id()), i == 1);
            assert_eq!(textures.contains(&marks.openai.id()), i == 1);
        }
        let report = StubService::new(Scenario::Trouble, Duration::ZERO).report(SystemTime::now());
        let provider = report.providers.iter().find(|p| p.id == ProviderId::Codex).unwrap();
        let reading = Reading { provider, ring: &provider.rings[0], remaining: true };
        assert_eq!(reading.caption(), "—");
        assert!(reading.description().contains("stale, near limit"));
    }
}
