use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, TextureHandle, Vec2};
use pulse_core::{Provider, ProviderId, Ring};
use std::f32::consts::{FRAC_PI_2, TAU};

pub fn accent(id: ProviderId, pool: usize) -> Color32 {
    match (id, pool) {
        (ProviderId::Claude, _) => Color32::from_rgb(255, 102, 41),
        (ProviderId::Codex, _) => Color32::from_rgb(20, 82, 255),
        (ProviderId::Grok, _) => Color32::from_rgb(255, 184, 26),
        (ProviderId::Antigravity, 0) => Color32::from_rgb(117, 41, 250),
        (ProviderId::Antigravity, _) => Color32::from_rgb(51, 204, 242),
    }
}

pub struct Marks {
    claude: TextureHandle,
    codex: TextureHandle,
    grok: TextureHandle,
    antigravity: TextureHandle,
    openai: TextureHandle,
}

impl Marks {
    pub fn load(ctx: &egui::Context) -> Self {
        let load = |name, png: &[u8]| {
            let icon = eframe::icon_data::from_png_bytes(png).expect("bundled provider mark");
            let image =
                egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
            ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
        };
        Self {
            claude: load("Claude", include_bytes!("../assets/claude.png")),
            codex: load("Codex", include_bytes!("../assets/codex.png")),
            grok: load("Grok", include_bytes!("../assets/grok.png")),
            antigravity: load("Antigravity", include_bytes!("../../../Sources/Pulse/Resources/antigravity.png")),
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
            face.set_opacity(0.55);
        }
        let visuals = &painter.ctx().global_style().visuals;
        if self.ring.disc.is_some() {
            let radius = size * 0.26;
            face.circle_filled(center, radius, visuals.extreme_bg_color);
            let level = self.percent(self.ring.disc).unwrap_or_default() / 100.0;
            let mut clip = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
            clip.min.y = clip.max.y - clip.height() * level;
            face.with_clip_rect(clip).circle_filled(center, radius, visuals.widgets.hovered.bg_fill);
        }
        let tracks =
            std::iter::once((self.ring.outer, 0.44, 0.12)).chain(self.ring.inner.map(|i| (Some(i), 0.32, 0.065)));
        for (index, radius, width) in tracks {
            let radius = size * radius;
            let width = size * width;
            face.circle_stroke(center, radius, Stroke::new(width, visuals.widgets.inactive.bg_fill));
            let Some(n) = self.percent(index).filter(|n| *n > 0.0) else { continue };
            let sweep = TAU * n / 100.0;
            let steps = (sweep * radius / 2.0).ceil().max(1.0) as usize;
            let point = |i| center + Vec2::angled(sweep * i as f32 / steps as f32 - FRAC_PI_2) * radius;
            face.add(Shape::line((0..=steps).map(point).collect(), Stroke::new(width, self.color())));
            for end in [point(0), point(steps)] {
                face.circle_filled(end, width / 2.0, self.color());
            }
        }
        marks.paint(
            &face,
            self.provider.id,
            self.ring.pool.as_deref(),
            center,
            size * 0.41,
            painter.ctx().global_style().visuals.text_color(),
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
