use eframe::egui::{self, TextureId, ViewportId, epaint::TextureAtlas};

#[derive(Default)]
pub struct FontAtlasOrder {
    viewport: ViewportId,
    hidden: bool,
    retry: bool,
    root_upload_waiting: bool,
}

impl egui::Plugin for FontAtlasOrder {
    fn debug_name(&self) -> &'static str {
        "Font atlas upload order"
    }

    fn on_end_pass(&mut self, ui: &mut egui::Ui) {
        self.viewport = ui.ctx().viewport_id();
        self.hidden = ui.input(|input| input.viewport().visible() == Some(false));
        self.retry = ui.will_discard();
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        let font = TextureId::default();
        if self.viewport == ViewportId::ROOT && self.hidden {
            self.root_upload_waiting |= output.textures_delta.set.contains_key(&font);
            return;
        }
        let immediate_card = self.viewport == crate::usage::card_id();
        if self.root_upload_waiting && (immediate_card || !self.hidden) {
            // eframe defers hidden Usage uploads, but paints the immediate card before flushing them.
            // A complete atlas lets the card paint now and supersedes the queued data at the next shared paint.
            let image = ctx.fonts(|fonts| fonts.image());
            output.textures_delta.push(font, egui::epaint::ImageDelta::full(image, TextureAtlas::texture_options()));
            self.root_upload_waiting = immediate_card || self.retry;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        dock::{Dock, Look},
        palette::Palette,
        preview::Preview,
        rail, usage,
    };
    use egui::{Color32, ColorImage, RawInput, Rect, pos2, vec2};
    use pulse_core::{Scenario, StubService, UsageService};
    use std::{
        cell::RefCell,
        rc::Rc,
        time::{Duration, SystemTime},
    };

    struct PendingUploads(egui::TexturesDelta);

    impl Drop for PendingUploads {
        fn drop(&mut self) {
            // Keep epaint's unapplied-deltas assertion from masking the original test failure.
            self.0.clear();
        }
    }

    fn upload(texture: &mut ColorImage, updates: &mut egui::TexturesDelta) {
        let deltas = updates.set.remove(&TextureId::default());
        updates.clear();
        if let Some(deltas) = deltas {
            for delta in deltas {
                let egui::ImageData::Color(image) = delta.image;
                if let Some([x, y]) = delta.pos {
                    for dy in 0..image.height() {
                        let start = (y + dy) * texture.width() + x;
                        let row = dy * image.width();
                        texture.pixels_mut()[start..start + image.width()]
                            .copy_from_slice(&image.pixels()[row..row + image.width()]);
                    }
                } else {
                    *texture = (*image).clone();
                }
            }
        }
    }

    fn check_text(
        ctx: &egui::Context,
        out: &egui::FullOutput,
        uploaded: &ColorImage,
        name: &str,
        ink: Color32,
        surface: Color32,
    ) {
        let shapes = crate::palette::tests::painted_shapes(out);
        let expected = ctx.fonts(|font| font.image());
        let mut has_ink = false;
        for shape in shapes {
            let egui::Shape::Text(text) = shape else { continue };
            if text.galley.text() != name {
                continue;
            }
            let mesh = ctx.tessellate(
                vec![egui::epaint::ClippedShape::new(Rect::EVERYTHING, shape.clone())],
                out.pixels_per_point,
            );
            has_ink |= mesh.iter().any(|item| match &item.primitive {
                egui::epaint::Primitive::Mesh(mesh) => mesh.vertices.iter().all(|vertex| vertex.color == ink),
                _ => false,
            });
            for glyph in text.galley.rows.iter().flat_map(|row| &row.glyphs).filter(|glyph| !glyph.chr.is_whitespace())
            {
                let min = glyph.uv_rect.min.map(usize::from);
                let max = glyph.uv_rect.max.map(usize::from);
                let size = [max[0] - min[0], max[1] - min[1]];
                let bitmap = expected.region_by_pixels(min, size);
                assert!(bitmap.pixels().iter().any(|pixel| pixel.a() > 0), "{name}: missing raster for {}", glyph.chr);
                assert!(
                    max[0] <= uploaded.width()
                        && max[1] <= uploaded.height()
                        && uploaded.region_by_pixels(min, size) == bitmap,
                    "{:?} {name}: wrong uploaded bitmap for {}",
                    ctx.theme(),
                    glyph.chr
                );
            }
        }
        assert!(has_ink, "{name}: no glyph mesh in the look's ink");
        let luminance = |color: Color32| {
            let channel = |component| {
                let n = f64::from(component) / 255.0;
                if n <= 0.04045 { n / 12.92 } else { ((n + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
        };
        let [a, b] = [luminance(ink), luminance(surface)];
        assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5, "{name}: low text contrast");
    }

    #[test]
    fn hidden_usage_uploads_cannot_erase_rail_or_card_glyphs_after_switching_looks() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        ctx.all_styles_mut(|style| style.animation_time = 0.0);
        ctx.add_plugin(FontAtlasOrder::default());
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(2400.0, 1800.0));
        let mut rail = rail::Rail::new(&ctx, None, Dock::default());
        let marks = crate::ring::Marks::load(&ctx);
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        rail.set_preview(Some(Preview::CardLast), &report);
        let frame = rail.initial_window(&[area], 2.0, (5, false)).unwrap();
        let uploaded = Rc::new(RefCell::new(ColorImage::default()));
        let card_upload = uploaded.clone();
        let card_output = Rc::new(RefCell::new(None));
        let rendered_card = card_output.clone();
        let input = |viewport_id, size| {
            let mut input = RawInput {
                viewport_id,
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)),
                ..Default::default()
            };
            input.viewports.entry(viewport_id).or_default().native_pixels_per_point = Some(2.0);
            input
        };
        egui::Context::set_immediate_viewport_renderer(move |ctx, mut viewport| {
            let mut input = input(viewport.ids.this, vec2(345.0, 165.0));
            input.viewports.get_mut(&viewport.ids.this).unwrap().parent = Some(viewport.ids.parent);
            let mut out = ctx.run_ui(input, |ui| (viewport.viewport_ui_cb)(ui));
            upload(&mut card_upload.borrow_mut(), &mut out.textures_delta);
            *rendered_card.borrow_mut() = Some(out);
        });

        let mut bundled_fonts = None;
        for (look, dark, use_system_face) in [
            (Look::Windows, true, false),
            (Look::Windows, false, false),
            (Look::Windows, true, true),
            (Look::Classic, true, false),
            (Look::Windows, false, false),
        ] {
            rail.dock.look = look;
            ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
            Palette::install(&ctx, look);
            if use_system_face {
                let bundled = ctx.fonts(|fonts| fonts.definitions().clone());
                let mut fonts = bundled.clone();
                // Use an available face to exercise the same set_fonts transition as Segoe UI Variable.
                fonts.families.get_mut(&egui::FontFamily::Proportional).unwrap().insert(0, "Hack".into());
                ctx.set_fonts(fonts);
                bundled_fonts = Some(bundled);
            } else if let Some(bundled) = bundled_fonts.take() {
                ctx.set_fonts(bundled);
            }
            let palette = Palette::of(look, dark);
            let mut root_input = input(ViewportId::ROOT, vec2(380.0, 520.0));
            root_input.viewports.get_mut(&ViewportId::ROOT).unwrap().minimized = Some(true);
            let root = ctx.run_ui(root_input, |ui| {
                let frame = usage::window_frame(ui, &marks, palette);
                egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                    usage::Browser::default().overview(
                        ui,
                        &report,
                        &mut crate::plug::tests::plugs(&ctx, Vec::new()),
                        false,
                        &marks,
                        palette,
                    );
                });
            });
            let mut pending = PendingUploads(root.textures_delta);
            if look == Look::Classic {
                let full = pending
                    .0
                    .set
                    .get(&TextureId::default())
                    .is_some_and(|deltas| deltas.iter().any(egui::epaint::ImageDelta::is_whole));
                assert!(full, "Dark to Gloss should replace the font atlas when restoring the bundled face");
            }
            let mut rail_input = input(rail::id(), frame.size());
            let info = rail_input.viewports.get_mut(&rail::id()).unwrap();
            info.inner_rect = Some(frame);
            info.minimized = Some(false);
            info.occluded = Some(false);
            let mut out = ctx.run_ui(rail_input, |ui| {
                rail.show(ui, &report, &[area]);
            });
            pending.0.append(std::mem::take(&mut out.textures_delta));
            let card = card_output.borrow_mut().take().expect("detached Claude and GPT card");
            let card_texture = uploaded.borrow().clone();
            upload(&mut uploaded.borrow_mut(), &mut pending.0);
            for (name, ink) in [("Antigravity · Claude & GPT", palette.primary), ("Google", palette.secondary)] {
                check_text(&ctx, &card, &card_texture, name, ink, palette.surface);
                check_text(&ctx, &card, &uploaded.borrow(), name, ink, palette.surface);
            }
            for name in ["14%", "32%", "39%", "20%", "0%"] {
                check_text(&ctx, &out, &uploaded.borrow(), name, palette.primary, palette.surface);
            }
        }
    }
}
