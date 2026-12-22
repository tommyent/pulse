//! The rail and a usage card in a look that needn't be the one in use, for Settings › Appearance.

use super::look::Side;
use crate::{
    classic,
    dock::{Dock, Edge},
    palette::Palette,
    ring::{Marks, Reading},
    usage,
};
use eframe::egui::{self, Align, Layout, Pos2, Rect, Ui, UiBuilder, pos2, vec2};
use pulse_core::{Provider, ProviderId, Scenario, StubService, UsageService};
use std::time::{Duration, SystemTime};

const RING: f32 = 28.0;
const CARD: f32 = 320.0;

pub struct Sample {
    codex: Provider,
    claude: Provider,
    /// The crop editor's ring.
    pub cropped: Provider,
    pub marks: Marks,
}

impl Sample {
    pub fn new(ctx: &egui::Context) -> Self {
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let provider = |id, percent| {
            let mut provider = report.providers.iter().find(|p| p.id == id).expect("a sample account").clone();
            provider.plan = Some("Sample".into());
            provider.health_message = None;
            provider.stale = false;
            provider.windows.truncate(1);
            provider.rings.truncate(1);
            let (window, ring) = (&mut provider.windows[0], &mut provider.rings[0]);
            window.label = "Weekly".into();
            window.percent_used = Some(percent);
            window.reset_label = Some("Resets in 2 days".into());
            window.forecast_label = None;
            window.near_limit = false;
            (ring.outer, ring.inner, ring.disc) = (Some(0), None, None);
            (ring.near_limit, ring.longest_limit_spent) = (false, false);
            provider
        };
        Self {
            codex: provider(ProviderId::Codex, 7.0),
            claude: provider(ProviderId::Claude, 62.0),
            cropped: provider(ProviderId::Codex, 35.0),
            marks: Marks::load(ctx),
        }
    }

    /// The rail as it lies on its edge, and Codex's card pointing at it, on a quiet ground across the pane.
    pub fn draw(&self, ui: &mut Ui, side: Side, dark: bool, dock: &Dock, least: f32, about: String) {
        let palette = side.palette(dark);
        let upright = dock.edge.vertical();
        let remembered = ui.scope_id().with("sample card height");
        let card_height = ui.data(|d| d.get_temp::<f32>(remembered)).unwrap_or(120.0);
        let tail = f32::from(classic::TAIL);
        let rail = if upright { vec2(44.0, 82.0) } else { vec2(82.0, 44.0) };
        let card = if upright { vec2(CARD + tail, card_height) } else { vec2(CARD, card_height + tail) };
        let both =
            if upright { vec2(rail.x + 3.0 + card.x, rail.y.max(card.y)) } else { vec2(card.x, rail.y + 3.0 + card.y) };
        let ground = vec2(ui.available_width(), least.max(both.y + 16.0));
        let (ground, response) = ui.allocate_exact_size(ground, egui::Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Rail and usage card preview"));
        ui.ctx().accesskit_node_builder(response.id, |n| n.set_value(about));
        ui.painter().rect_filled(ground, 12, ui.visuals().text_color().gamma_multiply(0.06));

        let all = Rect::from_center_size(ground.center(), both);
        let (rail, card, edge) = if upright {
            let rail = Rect::from_center_size(pos2(all.left() + rail.x / 2.0, all.center().y), rail);
            let card = Rect::from_center_size(pos2(all.right() - card.x / 2.0, all.center().y), card);
            (rail, card, Edge::Left)
        } else {
            let rail = Rect::from_center_size(pos2(all.center().x, all.top() + rail.y / 2.0), rail);
            (rail, Rect::from_min_size(pos2(all.left(), all.bottom() - card.y), card), Edge::Top)
        };

        let mut child = |salt: &str, rect| {
            let mut child =
                ui.new_child(UiBuilder::new().id_salt(salt).max_rect(rect).layout(Layout::top_down(Align::Min)));
            child.set_clip_rect(ui.clip_rect().intersect(ground));
            child.ctx().accesskit_node_builder(child.unique_id(), |n| n.set_hidden());
            *child.visuals_mut() = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
            palette.apply(child.visuals_mut());
            child
        };
        let on_rail = child("sample rail", rail);
        self.surface(&on_rail, rail, 22.0, None, palette);
        for (i, provider) in [&self.codex, &self.claude].into_iter().enumerate() {
            let along = 8.0 + RING / 2.0 + i as f32 * (RING + 10.0);
            let center = rail.min + if upright { vec2(22.0, along) } else { vec2(along, 22.0) };
            let reading = Reading { provider, ring: &provider.rings[0], remaining: dock.remaining };
            reading.paint(on_rail.painter(), &self.marks, center, RING, palette);
        }
        self.over(&on_rail, rail, 22.0, None, palette);

        let anchor = if upright { rail.right_center() } else { rail.center_bottom() };
        let mut on_card = child("sample card", card);
        let place = Some((edge, anchor));
        self.surface(&on_card, card, 18.0, place, palette);
        self.over(&on_card, card, 18.0, place, palette);
        let letters = super::before_letters(&on_card);
        let inside = (card - classic::tail_margin(edge)).shrink(16.0);
        let bottom = on_card
            .scope_builder(UiBuilder::new().max_rect(inside), |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 3.0);
                ui.horizontal_top(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(20.0, 26.0), egui::Sense::hover());
                    super::logo(ui.painter(), &self.marks, ProviderId::Codex, None, rect.center(), 17.0, palette);
                    ui.vertical(|ui| {
                        crate::heading(ui, "Codex Usage");
                        ui.label(crate::settings::caption(ui, "Sample"));
                    });
                });
                usage::rows(ui, &self.codex, None, dock.remaining, palette);
                ui.min_rect().bottom()
            })
            .inner;
        super::letters(&on_card, letters, palette);
        let needed = (bottom - inside.top() + 32.0).ceil();
        if (needed - card_height).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(remembered, needed));
            ui.ctx().request_repaint();
        }
    }

    fn surface(&self, ui: &Ui, rect: Rect, radius: f32, tail: Option<(Edge, Pos2)>, palette: Palette) {
        if let Some(dress) = palette.dress {
            super::surface(ui, rect, radius, tail, dress);
        } else if let (Some((edge, anchor)), false) = (tail, palette.gloss) {
            usage::flat_card_surface(ui, palette, edge, anchor);
        } else {
            let body = tail.map_or(rect, |(edge, _)| rect - classic::tail_margin(edge));
            ui.painter().rect_filled(body, radius, palette.surface);
        }
    }

    fn over(&self, ui: &Ui, rect: Rect, radius: f32, tail: Option<(Edge, Pos2)>, palette: Palette) {
        if palette.gloss {
            classic::finish_in(palette, ui, rect, radius, &self.marks.gloss, true, tail);
        } else if tail.is_none() {
            let rim = egui::Stroke::new(1.0, palette.border);
            ui.painter().rect_stroke(rect, radius, rim, egui::StrokeKind::Inside);
        }
    }
}
