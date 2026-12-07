use eframe::egui::{Context, FullOutput, Plugin, RawInput, Theme};

pub struct WindowsAppTheme<F> {
    read: F,
    depth: usize,
    theme: Option<Theme>,
}

impl<F> WindowsAppTheme<F> {
    pub fn new(read: F) -> Self {
        Self { read, depth: 0, theme: None }
    }
}

impl<F: Fn() -> Option<Theme> + Send + Sync + 'static> Plugin for WindowsAppTheme<F> {
    fn debug_name(&self) -> &'static str {
        "Windows app theme"
    }

    fn input_hook(&mut self, _: &Context, input: &mut RawInput) {
        // The card paints inside the rail's pass. Use the same theme for layout and painting in both.
        if self.depth == 0 {
            self.theme = (self.read)().or(input.system_theme);
        }
        input.system_theme = self.theme;
        self.depth += 1;
    }

    fn output_hook(&mut self, _: &Context, _: &mut FullOutput) {
        self.depth -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::WindowsAppTheme;
    use crate::{
        dock::{Dock, Edge, Look},
        palette::{Palette, tests::painted_shapes},
        ring::{Marks, Reading},
        usage::{self, CardPlacement},
    };
    use eframe::egui::{self, FullOutput, RawInput, Rect, Shape, Theme, ViewportId, pos2, vec2};
    use pulse_core::{ProviderId, Scenario, StubService, UsageService};
    use std::{
        cell::RefCell,
        rc::Rc,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::{Duration, Instant, SystemTime},
    };

    fn assert_surface_and_title(out: &FullOutput, palette: Palette, title: &str, case: &str) {
        let shapes = painted_shapes(out);
        assert!(
            shapes.iter().any(|shape| matches!(shape, Shape::Rect(rect)
                if rect.fill == palette.surface && rect.rect.width() > 150.0 && rect.rect.height() > 100.0)),
            "{case} {title}: wrong surface"
        );
        assert!(
            shapes.iter().any(|shape| matches!(shape, Shape::Text(text)
                if text.galley.text() == title && text.fallback_color == palette.primary)),
            "{case} {title}: wrong title ink"
        );
    }

    #[test]
    fn auto_theme_switch_keeps_the_detached_card_and_other_windows_consistent() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        ctx.set_theme(egui::ThemePreference::System);
        let system_dark = Arc::new(AtomicBool::new(false));
        let read_theme = system_dark.clone();
        ctx.add_plugin(WindowsAppTheme::new(move || {
            Some(if read_theme.load(Ordering::Relaxed) { Theme::Dark } else { Theme::Light })
        }));
        Palette::install(&ctx, Look::Windows);
        let dock = Dock::default();
        let mut settings = crate::settings::Settings::new();
        let mut alert = crate::alert::Alert::default();
        let service = StubService::new(Scenario::Typical, Duration::ZERO);
        let report = service.report(SystemTime::now());
        let near = StubService::new(Scenario::NearLimit, Duration::ZERO).report(SystemTime::now());
        let claude = near.providers.iter().find(|p| p.id == ProviderId::Claude).unwrap();
        alert.merge(claude.id, claude.windows[..1].to_vec());
        let provider = report.providers.iter().find(|p| p.id == ProviderId::Antigravity).unwrap();
        let reading = || Reading { provider, ring: provider.rings.last().unwrap(), remaining: false };
        let marks = Marks::load(&ctx);
        let card_output = Rc::new(RefCell::new(None));
        let rendered_card = card_output.clone();
        let stale = Rc::new(std::cell::Cell::new(Theme::Light));
        let card_theme = stale.clone();
        let input = |viewport_id, system_theme, size| {
            let mut input = RawInput {
                viewport_id,
                system_theme: Some(system_theme),
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)),
                ..Default::default()
            };
            input.viewports.entry(viewport_id).or_default();
            input
        };
        egui::Context::set_immediate_viewport_renderer(move |ctx, mut viewport| {
            let mut input = input(viewport.ids.this, card_theme.get(), vec2(345.0, 168.0));
            input.viewports.get_mut(&viewport.ids.this).unwrap().parent = Some(viewport.ids.parent);
            let mut out = ctx.run_ui(input, |ui| (viewport.viewport_ui_cb)(ui));
            out.textures_delta.clear();
            *rendered_card.borrow_mut() = Some(out);
        });
        let placement = || CardPlacement {
            area_px: Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 900.0)),
            rail_px: Rect::from_min_size(pos2(1120.0, 200.0), vec2(76.0, 460.0)),
            anchor_px: pos2(1158.0, 605.0),
            edge: Edge::Right,
        };
        let render_usage = |input| {
            let mut out = ctx.run_ui(input, |ui| {
                let palette = Palette::of(dock.look, ui.visuals().dark_mode);
                let panel = usage::window_frame(ui, &marks, palette);
                egui::CentralPanel::default().frame(panel).show(ui, |ui| crate::heading(ui, "Usage"));
            });
            out.textures_delta.clear();
            out
        };
        let render_rail = |mut input: RawInput, root_visibility, settings_open| {
            input.viewports.insert(ViewportId::ROOT, root_visibility);
            if settings_open {
                input.viewports.insert(ViewportId::from_hash_of("settings"), Default::default());
            }
            ctx.run_ui(input, |ui| {
                usage::card(
                    ui,
                    reading(),
                    placement(),
                    &marks,
                    false,
                    dock,
                    #[cfg(windows)]
                    None,
                );
            })
            .textures_delta
            .clear();
            card_output.borrow_mut().take().expect("detached card")
        };

        for (case, minimized, occluded, settings_open) in [
            ("Usage visible", false, false, false),
            ("Usage minimized", true, false, false),
            ("Usage hidden", false, true, false),
            ("Settings open with Usage hidden", false, true, true),
        ] {
            for (old, new) in [(Theme::Light, Theme::Dark), (Theme::Dark, Theme::Light)] {
                stale.set(old);
                system_dark.store(old == Theme::Dark, Ordering::Relaxed);
                let root =
                    egui::ViewportInfo { minimized: Some(minimized), occluded: Some(occluded), ..Default::default() };
                let warm = render_rail(input(crate::rail::id(), old, vec2(76.0, 460.0)), root.clone(), settings_open);
                assert_surface_and_title(&warm, Palette::of(dock.look, old == Theme::Dark), "Antigravity Usage", case);
                let next = Palette::of(dock.look, new == Theme::Dark);
                let case = format!("{case}, {old:?} to {new:?}");
                system_dark.store(new == Theme::Dark, Ordering::Relaxed);
                if settings_open {
                    let mut settings_dock = dock;
                    let id = ViewportId::from_hash_of("settings");
                    let mut settings_out = ctx.run_ui(input(id, old, vec2(480.0, 1050.0)), |ui| {
                        settings.draw(ui, &service, &mut settings_dock, &marks, &[]);
                    });
                    settings_out.textures_delta.clear();
                    assert_surface_and_title(&settings_out, next, "Settings", &case);
                }
                let out = render_rail(input(crate::rail::id(), new, vec2(76.0, 460.0)), root, settings_open);
                assert_surface_and_title(&out, next, "Antigravity Usage", &case);
                let shapes = painted_shapes(&out);
                assert!(
                    shapes.iter().any(|shape| matches!(shape, Shape::Text(text)
                    if text.galley.text() == "Claude and GPT · 5-hour" && text.fallback_color == next.primary)),
                    "{case} card: wrong row ink"
                );
                let tracks: Vec<_> = shapes
                    .iter()
                    .filter_map(|shape| match shape {
                        Shape::Rect(rect) if rect.rect.height() == 6.0 && rect.rect.width() > 100.0 => Some(rect.fill),
                        _ => None,
                    })
                    .collect();
                assert_eq!(tracks, [next.track; 2], "{case} card: wrong track colors");
                let usage = render_usage(input(ViewportId::ROOT, old, vec2(380.0, 520.0)));
                assert_surface_and_title(&usage, next, "Usage", &case);
                let id = ViewportId::from_hash_of("limit alert");
                let mut alert_out = ctx.run_ui(input(id, old, vec2(340.0, 170.0)), |ui| {
                    alert.draw_at(ui, false, Instant::now(), || {});
                });
                alert_out.textures_delta.clear();
                assert_surface_and_title(&alert_out, next, "Usage limit alert", &case);
            }
        }
    }
}
