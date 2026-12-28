use crate::palette::{self, Palette, TEXTURE_TINT};
use crate::plug::{Caption, Slot, SlotId, Tick};
use crate::themes::{self, Dial};
use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, TextureHandle, Vec2};
use pulse_core::themes::paint::Mark;
use pulse_core::{Provider, ProviderId, Ring};
use std::f32::consts::{FRAC_PI_2, TAU};

// Classic's Circle.stroke is centered. epaint's circle_stroke draws outside its radius.
pub fn arc(painter: &Painter, center: Pos2, radius: f32, stroke: Stroke, percent: f32) {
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

/// A ring's track with one arc on it, as the usage rings': `percent` of the way round.
pub fn gauge(painter: &Painter, center: Pos2, size: f32, percent: f32, color: Color32, palette: Palette) {
    around(painter, center, size, percent, color, palette, true);
}

/// `gauge` for a ring that holds something of its own: a sculpted theme leaves its middle open where a hub would stand.
pub fn open_gauge(painter: &Painter, center: Pos2, size: f32, percent: f32, color: Color32, palette: Palette) {
    around(painter, center, size, percent, color, palette, false);
}

fn around(painter: &Painter, center: Pos2, size: f32, percent: f32, color: Color32, palette: Palette, hub: bool) {
    if let Some(groove) = palette.groove() {
        let dial = Dial { outer: percent, hub, ..Default::default() };
        return themes::dial(painter, center, size, dial, color, groove);
    }
    if percent < 100.0 {
        arc(painter, center, size * 0.5, Stroke::new(size * 0.12, palette.track), 100.0);
    }
    arc(painter, center, size * 0.5, Stroke::new(size * 0.12, color), percent);
}

pub struct Marks {
    pub gloss: TextureHandle,
    claude: TextureHandle,
    codex: TextureHandle,
    grok: TextureHandle,
    antigravity: TextureHandle,
    openai: TextureHandle,
    cap_level: TextureHandle,
    cap_glint: [TextureHandle; 2],
    /// Claude, Codex, Grok, Antigravity, OpenAI: a sculpted ring draws its logo into its own picture.
    icons: [egui::IconData; 5],
}

impl Marks {
    pub fn load(ctx: &egui::Context) -> Self {
        let icons = [
            &include_bytes!("../assets/claude.png")[..],
            include_bytes!("../assets/codex.png"),
            include_bytes!("../assets/grok.png"),
            include_bytes!("../assets/antigravity.png"),
            include_bytes!("../assets/openai.png"),
        ]
        .map(|png| eframe::icon_data::from_png_bytes(png).expect("bundled provider mark"));
        let load = |name, icon: &egui::IconData| {
            let image =
                egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
            ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
        };
        let cap_glint = [false, true].map(|light| {
            let pixels = (0..64 * 64)
                .map(|i| {
                    let uv = (egui::vec2((i % 64) as f32, (i / 64) as f32) + Vec2::splat(0.5)) / 64.0;
                    let intensity = (1.0 - (uv - egui::vec2(0.31, 0.25)).length() / 0.21).max(0.0);
                    palette::cap_glint(intensity, light)
                })
                .collect();
            ctx.load_texture("Cap glint", egui::ColorImage::new([64, 64], pixels), egui::TextureOptions::LINEAR)
        });
        Self {
            gloss: crate::classic::gloss(ctx),
            cap_level: ctx.load_texture(
                "Cap level",
                egui::ColorImage::new([1, 2], palette::cap_level().into()),
                egui::TextureOptions::LINEAR,
            ),
            cap_glint,
            claude: load("Claude", &icons[0]),
            codex: load("Codex", &icons[1]),
            grok: load("Grok", &icons[2]),
            antigravity: load("Antigravity", &icons[3]),
            openai: load("OpenAI", &icons[4]),
            icons,
        }
    }

    /// The account's logo, or its pool's pair, `size` pixels: for `pulse_core::themes::paint`.
    pub fn pictures(&self, id: ProviderId, pool: Option<&str>, size: f64, ink: [u8; 4]) -> Vec<(Mark<'_>, f64, f64)> {
        let mark = |i: usize| {
            let icon = &self.icons[i];
            let ink = matches!(i, 2 | 4).then_some(ink);
            Mark { width: icon.width as usize, height: icon.height as usize, rgba: &icon.rgba, ink }
        };
        match id {
            ProviderId::Antigravity if paired(pool) => {
                vec![(mark(0), -size * 0.23, size * 0.82), (mark(4), size * 0.23, size * 0.72)]
            }
            ProviderId::Claude => vec![(mark(0), 0.0, size)],
            ProviderId::Codex => vec![(mark(1), 0.0, size)],
            ProviderId::Grok => vec![(mark(2), 0.0, size)],
            ProviderId::Antigravity => vec![(mark(3), 0.0, size)],
        }
    }

    pub fn paint(&self, painter: &Painter, id: ProviderId, pool: Option<&str>, center: Pos2, size: f32, ink: Color32) {
        let draw = |texture: &TextureHandle, center, size| {
            let aspect = texture.aspect_ratio();
            let bounds = Rect::from_center_size(center, egui::vec2(size * aspect.min(1.0), size / aspect.max(1.0)));
            let tint =
                if texture.id() == self.grok.id() || texture.id() == self.openai.id() { ink } else { TEXTURE_TINT };
            painter.image(texture.id(), bounds, Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)), tint);
        };
        if id == ProviderId::Antigravity && paired(pool) {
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

fn paired(pool: Option<&str>) -> bool {
    pool.is_some_and(|p| p.eq_ignore_ascii_case("Claude and GPT") || p.eq_ignore_ascii_case("Claude & GPT"))
}

pub struct Reading<'a> {
    pub provider: &'a Provider,
    pub ring: &'a Ring,
    pub remaining: bool,
}

impl<'a> Reading<'a> {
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

    pub fn color(&self, palette: Palette) -> Color32 {
        palette.accent(self.provider.id, self.ring.color_index)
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

    /// The ring's place on the rail.
    pub fn slot(self, palette: Palette) -> Slot<'a> {
        let tick = self.percent(self.ring.outer).map(|n| Tick {
            length: 4.0 + 16.0 * n / 100.0,
            color: if self.ring.longest_limit_spent { palette.alert } else { self.color(palette) },
            dot: self.near_limit() && !self.ring.longest_limit_spent,
        });
        Slot {
            action: "Open usage card",
            value: self.description(),
            caption: Caption::Number(self.caption(), palette.primary),
            stale: self.provider.stale,
            tick,
            needs_you: Some(self.near_limit()),
            ..Slot::new(
                SlotId::Usage(self.provider.id, self.ring.pool.clone()),
                self.name(),
                move |painter, center, size, ink| self.paint(painter, ink.marks, center, size, ink.palette),
            )
        }
    }

    pub fn paint(&self, painter: &Painter, marks: &Marks, center: Pos2, size: f32, palette: Palette) {
        let mut face = painter.clone();
        if self.provider.stale {
            face.multiply_opacity(palette.stale);
        }
        if let Some(groove) = palette.groove() {
            let dial = Dial {
                outer: self.percent(self.ring.outer).unwrap_or_default(),
                inner: self.ring.inner.map(|i| self.percent(Some(i)).unwrap_or_default()),
                hub: true,
                disc: self.ring.disc.map(|i| self.percent(Some(i)).unwrap_or_default()),
                mark: Some((marks, self.provider.id, self.ring.pool.as_deref())),
            };
            themes::dial(&face, center, size, dial, self.color(palette), groove);
            if self.near_limit() {
                let badge = center + Vec2::splat(size * 0.34);
                let radius = (size * 0.14).max(5.0);
                themes::bubble(painter, badge, radius * 2.0, Some(palette.alert), groove);
                painter.text(badge, Align2::CENTER_CENTER, "!", FontId::proportional(radius * 1.7), TEXTURE_TINT);
            }
            return;
        }
        if self.ring.disc.is_some() {
            let radius = size * 0.305;
            face.circle_filled(center, radius, palette.cap_well());
            let level = self.percent(self.ring.disc).unwrap_or_default() / 100.0;
            let rect = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
            let disc = egui::epaint::RectShape::filled(rect, radius, TEXTURE_TINT);
            if level > 0.0 {
                let mut clip = rect;
                clip.min.y = clip.max.y - clip.height() * level;
                // The centers of the two texels span just the filled part of the disc.
                let uv = Rect::from_min_max(egui::pos2(0.0, 0.75 - 0.5 / level), egui::pos2(1.0, 0.75));
                face.with_clip_rect(clip).add(disc.clone().with_texture(marks.cap_level.id(), uv));
            }
            let glint = marks.cap_glint[usize::from(palette.light())].id();
            face.add(disc.with_texture(glint, Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0))));
            let rim = (2.0 * radius * 0.03).max(0.5);
            arc(&face, center, radius - rim / 2.0, Stroke::new(rim, palette.cap_edge()), 100.0);
        }
        gauge(&face, center, size, self.percent(self.ring.outer).unwrap_or_default(), self.color(palette), palette);
        if let Some(inner) = self.percent(self.ring.inner) {
            arc(&face, center, size * 0.34, Stroke::new(size * 0.07, self.color(palette)), inner);
        }
        marks.paint(
            &face,
            self.provider.id,
            self.ring.pool.as_deref(),
            center,
            size * 0.4,
            if self.ring.disc.is_some() { palette.cap_ink() } else { palette.primary },
        );
        if self.near_limit() {
            let badge = center + Vec2::splat(size * 0.34);
            let radius = (size * 0.14).max(5.0);
            painter.circle_filled(badge, radius, palette.alert);
            painter.text(badge, Align2::CENTER_CENTER, "!", FontId::proportional(radius * 1.7), TEXTURE_TINT);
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
            let palette = Palette::of(crate::dock::Look::Windows, theme == egui::ThemePreference::Dark);
            // Get the actual cap vertices rather than an atlas quad with transparent corners.
            ctx.tessellation_options_mut(|o| o.prerasterized_discs = false);
            let marks = Marks::load(&ctx);
            for provider in
                report.providers.iter_mut().filter(|p| matches!(p.id, ProviderId::Claude | ProviderId::Grok))
            {
                let r = &provider.rings[0];
                let color = palette.accent(provider.id, r.color_index);
                for size in [28.0, 52.0] {
                    for value in [0.0, 2.0, 50.0, 100.0] {
                        for w in &mut provider.windows {
                            w.percent_used = Some(value);
                        }
                        let mut out = ctx.run_ui(Default::default(), |ui| {
                            Reading { provider, ring: r, remaining: false }.paint(
                                ui.painter(),
                                &marks,
                                center,
                                size,
                                palette,
                            );
                        });
                        out.textures_delta.clear();
                        let mut outer = false;
                        let mut inner = false;
                        let mut track = false;
                        for item in ctx.tessellate(out.shapes, out.pixels_per_point) {
                            let Primitive::Mesh(mesh) = item.primitive else { continue };
                            for v in mesh.vertices {
                                if v.color != color && v.color != palette.track {
                                    continue;
                                }
                                let radius = v.pos.distance(center);
                                let in_outer = (radius - size * 0.5).abs() <= size * 0.06 + 0.1;
                                let in_inner = (radius - size * 0.34).abs() <= size * 0.035 + 0.1;
                                if v.color == palette.track {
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
                rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 192).all(|p| p[..3] == TEXTURE_TINT.to_array()[..3]),
                "monochrome artwork must take its color from the surface's text color"
            );
        }
        for (i, ring) in provider.rings.iter().enumerate() {
            let reading = Reading { provider, ring, remaining: false };
            let mut output = ctx.run_ui(Default::default(), |ui| {
                reading.paint(
                    ui.painter(),
                    &marks,
                    egui::pos2(40.0, 40.0),
                    52.0,
                    Palette::of(crate::dock::Look::Classic, true),
                )
            });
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
