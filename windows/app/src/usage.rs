use crate::{
    dock::Edge,
    palette::{CLEAR, Palette},
    plug::{Plugs, SignIn},
    ring, themes,
};
use eframe::egui::{self, Color32, Pos2, Rect, Vec2, pos2, vec2};
use pulse_core::{Health, Provider, ProviderId, UsageReport, Window, WindowKind};

pub fn window_frame(ui: &mut egui::Ui, marks: &ring::Marks, palette: Palette) -> egui::Frame {
    if palette.gloss {
        crate::classic::panel(ui, 0.0, &marks.gloss, false, None);
    }
    egui::Frame::central_panel(ui.style()).stroke(crate::palette::panel_edge(ui.visuals())).inner_margin(14)
}

pub fn refresh_button(ui: &mut egui::Ui, busy: bool, button: egui::Button<'_>) -> bool {
    let response = ui.add_enabled(!busy, button);
    if busy {
        ui.ctx().accesskit_node_builder(response.id, |node| node.set_description("Refreshing…"));
    }
    let c = response.rect.center();
    let ink = if busy { ui.visuals().weak_text_color() } else { ui.visuals().text_color() };
    let stroke = egui::Stroke::new(1.6, ink);
    let arc = (0..=24).map(|i| c + Vec2::angled((i as f32 * 12.0 + 20.0).to_radians()) * 6.0).collect();
    ui.painter().line(arc, stroke);
    let tip = c + Vec2::angled(308.0_f32.to_radians()) * 6.0;
    ui.painter().line(vec![tip - vec2(4.0, 0.0), tip, tip - vec2(0.0, 4.0)], stroke);
    crate::name_command(ui, response, "Refresh").on_disabled_hover_text("Refreshing…").clicked()
}

fn detail_text(ui: &egui::Ui, text: impl Into<egui::RichText>) -> egui::RichText {
    let mut text = text.into().small();
    if let Some(color) = ui.visuals().weak_text_color {
        text = text.color(color);
    }
    text
}

fn reading_and_reset(ui: &mut egui::Ui, reading: &str, reset: Option<&str>, near_limit: bool) {
    let mut reading = detail_text(ui, reading);
    if near_limit {
        reading = reading.color(ui.visuals().error_fg_color);
    }
    let Some(reset) = reset else {
        ui.label(reading);
        return;
    };
    let reset = detail_text(ui, reset);
    let measure = |text: &egui::RichText| {
        egui::WidgetText::from(text.clone()).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Small,
        )
    };
    let left = measure(&reading);
    let right = measure(&reset);
    if left.size().x + ui.spacing().item_spacing.x + right.size().x <= ui.available_width() {
        let size = vec2(ui.available_width(), left.size().y.max(right.size().y));
        ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.label(left);
            ui.add_space((ui.available_width() - right.size().x).max(0.0));
            ui.label(right);
        });
    } else {
        ui.add(egui::Label::new(reading).wrap());
        ui.add(egui::Label::new(reset).wrap());
    }
}

fn connect_button(ui: &mut egui::Ui, p: &Provider, plugs: &mut Plugs) {
    if p.health == Health::NeedsAuth && plugs.sign_in(p) == Some(SignIn::Connect) {
        ui.add_space(4.0);
        if ui.button(format!("Connect {}…", p.name)).clicked() {
            plugs.press_sign_in(p.id, SignIn::Connect);
        }
    }
}

/// A window's bar: a colour in a track, or raised in a sculpted theme's slot.
fn track(ui: &mut egui::Ui, percent: f32, fill: Color32, palette: Palette) -> egui::Response {
    let bar = egui::ProgressBar::new(percent / 100.0);
    let Some(groove) = palette.groove() else { return ui.add(bar.desired_height(6.0).fill(fill)) };
    let response = ui
        .scope(|ui| {
            ui.visuals_mut().extreme_bg_color = CLEAR;
            ui.add(bar.desired_height(groove.bar_slot as f32).fill(CLEAR))
        })
        .inner;
    if ui.is_visible() {
        themes::bar(ui.painter(), response.rect, percent, fill, groove);
    }
    response
}

pub fn rows(ui: &mut egui::Ui, p: &Provider, pool: Option<&Option<String>>, remaining: bool, palette: Palette) {
    let bar = |ui: &mut egui::Ui, w: &Window, shown: f64, value: &str, fill| {
        let bar = track(ui, shown as f32, fill, palette);
        ui.ctx().accesskit_node_builder(bar.id, |n| {
            n.set_label(format!("{} · {}", p.name, w.label));
            n.set_value(value);
            n.set_numeric_value(shown.trunc());
            n.set_min_numeric_value(0.0);
            n.set_max_numeric_value(100.0);
        });
    };
    let second = |accent: Color32| match palette.groove() {
        Some(groove) => themes::second_bar(accent, groove),
        None => accent.gamma_multiply(0.5),
    };
    let shown = p.windows.iter().filter(|w| pool.is_none_or(|pool| &w.pool == pool));
    let (mut products, limits): (Vec<_>, Vec<_>) = shown.partition(|w| w.kind == WindowKind::Share);
    for (i, w) in limits.iter().enumerate() {
        ui.add_space(4.0);
        ui.label(&w.label);
        if let (Some(shown), Some(whole)) = (w.percent_shown(remaining), w.whole_percent(remaining)) {
            // The tray includes windows even when their ring is hidden. Keep their original pool color.
            let index = usize::from(p.windows.first().is_some_and(|first| first.pool != w.pool));
            let accent = palette.accent(p.id, index);
            let fill = if w.near_limit {
                palette.alert
            } else if limits[..i].iter().any(|earlier| earlier.pool == w.pool) {
                second(accent)
            } else {
                accent
            };
            let value = format!("{whole}% {}", if remaining { "Left" } else { "Used" });
            bar(ui, w, shown, &value, fill);
            reading_and_reset(ui, &value, w.reset_label.as_deref(), w.near_limit);
            if let Some(forecast) = &w.forecast_label {
                ui.label(detail_text(ui, forecast));
            }
        } else if let Some(reset) = &w.reset_label {
            ui.label(detail_text(ui, reset));
        }
    }
    if !products.is_empty() {
        ui.add_space(4.0);
        crate::semibold(ui, egui::RichText::new("Usage by product"), egui::Sense::hover());
        let total = limits.iter().find(|w| w.id == "period_all");
        if total.is_some_and(|w| w.percent_used == Some(0.0)) && products.iter().all(|w| w.percent_used == Some(0.0)) {
            ui.label(detail_text(ui, "No usage this period"));
            products.clear();
        }
        let used = |w: &Window| w.percent_used.unwrap_or(-1.0);
        products.sort_by(|a, b| used(b).total_cmp(&used(a)));
        for w in products {
            ui.add_space(4.0);
            ui.label(&w.label);
            if let (Some(share), Some(label)) = (w.share_percent, &w.share_label) {
                bar(ui, w, share.clamp(0.0, 100.0), label, second(palette.accent(p.id, 0)));
                // Shares have no reset_label of their own (the report matches pulse usage --json); the period's is on period_all.
                reading_and_reset(ui, label, total.and_then(|t| t.reset_label.as_deref()), false);
            } else {
                ui.label(detail_text(ui, "Unavailable"));
            }
        }
    }
    if let Some(message) = &p.health_message {
        ui.add_space(4.0);
        ui.label(detail_text(ui, message));
    }
}

#[derive(Default)]
pub struct Browser {
    selected: Option<(ProviderId, Option<String>)>,
    return_to: Option<(ProviderId, Option<String>)>,
    focus_close: bool,
    focus_first: bool,
}

impl Browser {
    pub fn focus_overview(&mut self) {
        self.focus_first = true;
    }

    pub fn focus_entry(&mut self, button: &egui::Response) {
        if self.focus_first && button.ctx.input(|i| i.focused) {
            button.request_focus();
            self.focus_first = false;
        }
    }

    pub fn open(&mut self, provider: ProviderId, pool: Option<String>) {
        self.selected = Some((provider, pool));
        self.focus_close = true;
    }
    // The desktop overlays stay non-activating. The tray window hosts the same card for keyboard users.
    pub fn selected_card(
        &mut self,
        ui: &mut egui::Ui,
        report: &UsageReport,
        plugs: &mut Plugs,
        remaining: bool,
        marks: &ring::Marks,
        palette: Palette,
    ) -> Option<bool> {
        let (id, pool) = self.selected.as_ref()?;
        let provider = report.providers.iter().find(|p| p.id == *id);
        let Some((p, r)) = provider.and_then(|p| p.rings.iter().find(|r| &r.pool == pool).map(|r| (p, r))) else {
            self.selected = None;
            return None;
        };
        let reading = ring::Reading { provider: p, ring: r, remaining };
        let (close, refresh, _) = card_contents(
            ui,
            &reading,
            plugs,
            marks,
            report.refreshing,
            std::mem::take(&mut self.focus_close),
            palette,
        );
        if close || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.return_to = self.selected.take();
            ui.ctx().request_repaint();
        }
        Some(refresh)
    }

    pub fn overview(
        &mut self,
        ui: &mut egui::Ui,
        report: &UsageReport,
        plugs: &mut Plugs,
        remaining: bool,
        marks: &ring::Marks,
        palette: Palette,
    ) {
        let restore = self.return_to.take();
        if let Some(notice) = &report.notice {
            ui.label(notice);
        }
        if report.providers.is_empty() {
            ui.label("All accounts disabled");
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for p in &report.providers {
                ui.add_space(8.0);
                ui.separator();
                let title = format!("{} Usage", p.name);
                let mut card_action = |button: egui::Response, r: &pulse_core::Ring| {
                    self.focus_entry(&button);
                    let reading = ring::Reading { provider: p, ring: r, remaining };
                    button.ctx.accesskit_node_builder(button.id, |n| n.set_description(reading.description()));
                    if restore.as_ref().is_some_and(|(id, pool)| *id == p.id && *pool == r.pool) {
                        button.request_focus();
                        button.scroll_to_me(None);
                    }
                    if button.clicked() {
                        self.open(p.id, r.pool.clone());
                        button.ctx.request_repaint();
                    }
                };
                ui.horizontal_wrapped(|ui| {
                    let (icon, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
                    themes::logo(ui.painter(), marks, p.id, None, icon.center(), 16.0, palette);
                    let target = p.rings.iter().find(|r| r.pool.is_none());
                    let sense = if target.is_some() { egui::Sense::click() } else { egui::Sense::hover() };
                    let text = egui::RichText::new(&title).size(16.0);
                    let heading = ui.push_id(p.id, |ui| crate::semibold(ui, text, sense)).inner;
                    ui.ctx().accesskit_node_builder(heading.id, |n| {
                        n.set_role(egui::Role::Heading);
                        n.set_level(2);
                        n.set_label(&title);
                        n.clear_value();
                    });
                    if let Some(r) = target {
                        card_action(heading.on_hover_text("Open usage card"), r);
                    }
                    if let Some(plan) = &p.plan {
                        ui.weak(plan);
                    }
                });
                if p.rings.iter().any(|r| r.pool.is_some()) {
                    ui.horizontal_wrapped(|ui| {
                        for r in &p.rings {
                            if let Some(pool) = &r.pool {
                                let button =
                                    ui.push_id((p.id, pool), |ui| ui.link(egui::RichText::new(pool).underline())).inner;
                                ui.ctx()
                                    .accesskit_node_builder(button.id, |n| n.set_label(format!("{title} · {pool}")));
                                card_action(button, r);
                            }
                        }
                    });
                }
                rows(ui, p, None, remaining, palette);
                connect_button(ui, p, plugs);
            }
            crate::scroll_to_keyboard_focus(ui);
        });
    }
}

pub fn clamp_origin(point: Pos2, size: Vec2, area: Rect) -> Pos2 {
    point.clamp(area.min, (area.max - size).max(area.min))
}

pub struct CardPlacement {
    pub area_px: Rect,
    pub rail_px: Rect,
    pub anchor_px: Pos2,
    pub edge: Edge,
    pub neighbour: Option<Neighbour>,
}

/// The other window beside the rail, for a card and a countdown to stay clear of each other.
pub struct Neighbour {
    /// Its length along the rail, tail and all.
    pub length_px: f32,
    pub anchor_px: Pos2,
    /// It's the countdown. Otherwise it's a card, and the countdown is what is being placed.
    pub countdown: bool,
}

/// Where a card and the countdown start along the rail, each given as its length and what it points at. The countdown
/// stays at the cup and the card makes room, on the side its ring is on unless only the other has room. With no room
/// on either side the card goes to the end of the screen, and the countdown past it.
fn side_by_side(card: (f32, f32), countdown: (f32, f32), area: std::ops::RangeInclusive<f32>, gap: f32) -> (f32, f32) {
    let (first, last) = (*area.start(), *area.end());
    let within = |start: f32, length: f32| start.max(first).min((last - length).max(first));
    let centred = |(length, anchor): (f32, f32)| within(anchor - length / 2.0, length);
    let (at, pill) = (centred(card), centred(countdown));
    let (before, after) = (pill - gap - card.0, pill + countdown.0 + gap);
    if at <= before || at >= after {
        return (at, pill);
    }
    let leads = card.1 < pill + countdown.0 / 2.0;
    match (before >= first, after + card.0 <= last) {
        (true, fits) if leads || !fits => (before, pill),
        (_, true) => (after, pill),
        _ if leads => (first, within(first + card.0 + gap, countdown.0)),
        _ => {
            let at = within(last - card.0, card.0);
            (at, within(at - gap - countdown.0, countdown.0))
        }
    }
}

impl CardPlacement {
    fn origin(&self, size: Vec2, rail_scale: f32, card_scale: f32) -> Pos2 {
        // The rail determines the destination DPI. Winit interprets a move at the card's current DPI.
        let size = size * rail_scale;
        let gap = 4.0 * rail_scale;
        let p = match self.edge {
            Edge::Left => pos2(self.rail_px.right() + gap, self.anchor_px.y - size.y / 2.0),
            Edge::Right => pos2(self.rail_px.left() - size.x - gap, self.anchor_px.y - size.y / 2.0),
            Edge::Top => pos2(self.anchor_px.x - size.x / 2.0, self.rail_px.bottom() + gap),
            Edge::Bottom => pos2(self.anchor_px.x - size.x / 2.0, self.rail_px.top() - size.y - gap),
        };
        let mut p = clamp_origin(p, size, self.area_px);
        if let Some(other) = &self.neighbour {
            // Both windows work this out, from the same measures.
            let axis = usize::from(self.edge.vertical());
            let (this, other_one) = ((size[axis], self.anchor_px[axis]), (other.length_px, other.anchor_px[axis]));
            let area = self.area_px.min[axis]..=self.area_px.max[axis];
            let gap = 10.0 * rail_scale;
            p[axis] = if other.countdown {
                side_by_side(this, other_one, area, gap).0
            } else {
                side_by_side(other_one, this, area, gap).1
            };
        }
        p / card_scale
    }

    #[cfg(any(windows, test))]
    fn pointer_outside(&self, cursor_px: Pos2, frame: Rect, card_scale: f32, rail_scale: f32) -> bool {
        !self.rail_px.expand(4.0 * rail_scale).contains(cursor_px)
            && !(frame.expand(4.0) * card_scale).contains(cursor_px)
    }
}

#[cfg(any(windows, test))]
#[derive(Default)]
pub struct CardDismiss {
    outside_since: Option<f64>,
    escape_down: bool,
    mouse_down: bool,
}

#[cfg(any(windows, test))]
impl CardDismiss {
    /// Escape and a click elsewhere close it, in any app. So does the pointer leaving for a moment, unless it `stays`.
    fn update(&mut self, stays: bool, outside: bool, escape: bool, mouse: bool, now: f64) -> bool {
        let pressed = (escape && !self.escape_down) || (outside && mouse && !self.mouse_down);
        self.escape_down = escape;
        self.mouse_down = mouse;
        if outside && !stays {
            pressed || now - *self.outside_since.get_or_insert(now) >= 0.25
        } else {
            self.outside_since = None;
            pressed
        }
    }
}

pub fn flat_card_surface(ui: &egui::Ui, palette: Palette, tail: Option<(Edge, Pos2)>) {
    let body = tail.map_or(ui.max_rect(), |(edge, _)| ui.max_rect() - crate::classic::tail_margin(edge));
    let (outline, tail) = crate::classic::bubble_outline(body, 18.0, tail);
    if let Some([a, tip, b]) = tail {
        // Extend the fill along each slope into the body so the join has no transparent seam.
        let depth = f32::from(crate::classic::TAIL);
        let fill = vec![a + (a - tip) / depth, tip, b + (b - tip) / depth];
        ui.painter().add(egui::Shape::convex_polygon(fill, palette.surface, egui::Stroke::NONE));
    }
    ui.painter().rect_filled(body, 18, palette.surface);
    let stroke = egui::epaint::PathStroke::new(1.0, palette.border).inside();
    ui.painter().add(egui::Shape::closed_line(outline, stroke));
}

pub fn card_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("usage card")
}

pub const CARD_TITLE: &str = "Pulse usage card";

#[cfg_attr(windows, allow(clippy::too_many_arguments))]
pub fn card(
    ui: &mut egui::Ui,
    reading: ring::Reading<'_>,
    plugs: &mut Plugs,
    placement: CardPlacement,
    marks: &ring::Marks,
    busy: bool,
    dock: crate::dock::Dock,
    #[cfg(windows)] dismiss: Option<&mut CardDismiss>,
) -> (bool, bool) {
    let palette = Palette::of(dock.look, ui.visuals().dark_mode);
    let window = Beside { width: 332.0, ..Beside::card(marks, dock) };
    let mut refresh = false;
    let close = beside(
        ui,
        placement,
        window,
        #[cfg(windows)]
        dismiss,
        &mut |ui| {
            let (close, refreshed, height) = card_contents(ui, &reading, plugs, marks, busy, false, palette);
            refresh |= refreshed;
            (close, height)
        },
    );
    (close, refresh)
}

/// A window beside the rail: a card, or a pop-up.
pub struct Beside<'a> {
    pub id: egui::ViewportId,
    pub title: &'a str,
    /// Without the tail.
    pub width: f32,
    pub margin: i8,
    /// A capsule with a small tail, in place of a card.
    pub pill: Option<Pill>,
    /// Holds the keyboard.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub types: bool,
    /// Stays open when the pointer leaves, as a menu does.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub stays: bool,
    pub marks: &'a ring::Marks,
    pub dock: crate::dock::Dock,
}

impl<'a> Beside<'a> {
    pub fn card(marks: &'a ring::Marks, dock: crate::dock::Dock) -> Self {
        let (id, title) = (card_id(), CARD_TITLE);
        Self { id, title, width: 320.0, margin: 16, pill: None, types: false, stays: false, marks, dock }
    }

    fn tail_margin(&self, edge: Edge) -> egui::Margin {
        if self.pill.is_some() { Pill::margin(edge) } else { crate::classic::tail_margin(edge) }
    }

    fn frame(&self, ui: &egui::Ui, edge: Edge) -> egui::Frame {
        egui::Frame::central_panel(ui.style())
            .corner_radius(18)
            .inner_margin(egui::Margin::same(self.margin) + self.tail_margin(edge))
            .fill(CLEAR)
    }
}

/// How far a pill has grown out of the rail: its scale, from its tail, and its opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pill {
    pub scale: f32,
    pub opacity: f32,
}

impl Pill {
    const TAIL: f32 = 7.0;
    pub const FULL: Self = Self { scale: 1.0, opacity: 1.0 };

    /// Around the capsule: its tail's room, and what its spring overshoots into.
    pub fn margin(edge: Edge) -> egui::Margin {
        let tail = crate::classic::tail_margin(edge);
        let side = |tail| if tail > 0 { Self::TAIL as i8 } else { 4 };
        egui::Margin { left: side(tail.left), right: side(tail.right), top: side(tail.top), bottom: side(tail.bottom) }
    }

    /// Towards the rail.
    fn out(edge: Edge) -> egui::Vec2 {
        match edge {
            Edge::Right => vec2(1.0, 0.0),
            Edge::Left => vec2(-1.0, 0.0),
            Edge::Top => vec2(0.0, -1.0),
            Edge::Bottom => vec2(0.0, 1.0),
        }
    }

    /// Where its tail leaves the capsule for the `anchor`: on the flat side facing the rail, or the middle of a round end.
    pub fn tail_base(body: Rect, edge: Edge, anchor: Pos2) -> Pos2 {
        let mut base = match edge {
            Edge::Right => body.right_center(),
            Edge::Left => body.left_center(),
            Edge::Top => body.center_top(),
            Edge::Bottom => body.center_bottom(),
        };
        let axis = usize::from(edge.vertical());
        let flat = (body.size()[axis] - body.size().min_elem()) / 2.0;
        base[axis] += (anchor[axis] - base[axis]).clamp(-flat, flat);
        base
    }

    fn surface(ui: &mut egui::Ui, body: Rect, edge: Edge, middle: Pos2, palette: Palette, gloss: &egui::TextureHandle) {
        let radius = body.size().min_elem() / 2.0;
        if palette.gloss {
            let mut capsule = ui.new_child(egui::UiBuilder::new().max_rect(body));
            crate::classic::panel(&mut capsule, radius, gloss, true, None);
        } else {
            let stroke = egui::Stroke::new(1.0, palette.border);
            ui.painter().rect(body, radius, palette.surface, stroke, egui::StrokeKind::Inside);
        }
        let out = Self::out(edge);
        let tip = middle + out * Self::TAIL;
        let base = [-8.0, 8.0].map(|side| middle - out * 4.0 + out.rot90() * side);
        ui.painter().add(egui::Shape::convex_polygon(vec![base[0], tip, base[1]], palette.surface, egui::Stroke::NONE));
        // The outline follows the tail from where it leaves the capsule.
        for start in base {
            ui.painter().line_segment([start.lerp(tip, 0.32), tip], egui::Stroke::new(1.0, palette.border));
        }
    }
}

/// Shows a window beside the rail. `contents` returns whether to close it and the height it would like, margin
/// included; it runs once more, unseen, as the window opens.
pub fn beside(
    ui: &mut egui::Ui,
    placement: CardPlacement,
    window: Beside<'_>,
    #[cfg(windows)] mut dismiss: Option<&mut CardDismiss>,
    contents: &mut dyn FnMut(&mut egui::Ui) -> (bool, f32),
) -> bool {
    let rail_scale = ui.ctx().pixels_per_point();
    let (builder, opening) = beside_window(ui, &placement, &window, contents);
    ui.ctx().show_viewport_immediate(window.id, builder, |ui, _| {
        beside_contents(
            ui,
            &placement,
            &window,
            rail_scale,
            opening,
            #[cfg(windows)]
            dismiss.as_deref_mut(),
            contents,
        )
    })
}

/// The window for `beside_contents`, measured and placed when it isn't open yet, and whether it wasn't.
pub fn beside_window(
    ui: &mut egui::Ui,
    placement: &CardPlacement,
    window: &Beside<'_>,
    contents: &mut dyn FnMut(&mut egui::Ui) -> (bool, f32),
) -> (egui::ViewportBuilder, bool) {
    let rail_scale = ui.ctx().pixels_per_point();
    let available = placement.area_px.size() / rail_scale;
    let tail = window.tail_margin(placement.edge);
    let width = available.x.min(window.width + tail.sum().x);
    let frame = window.frame(ui, placement.edge);
    let opening = ui.input(|i| !i.raw.viewports.contains_key(&window.id));
    let mut builder = crate::overlay(window.title);
    if opening {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(width, available.y)) - frame.total_margin();
        let mut measure = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("measure card")
                .max_rect(rect)
                .invisible()
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        measure.ctx().accesskit_node_builder(measure.unique_id(), |node| node.set_hidden());
        let (_, height) = contents(&mut measure);
        let size = vec2(width, (height + f32::from(tail.bottom)).min(available.y));
        builder = builder.with_inner_size(size).with_position(placement.origin(size, rail_scale, rail_scale));
        // Win32 can show a window before applying its initial position. Reveal it after the first paint.
        #[cfg(windows)]
        {
            builder = builder.with_visible(false);
        }
    }
    if window.dock.topmost {
        builder = builder.with_always_on_top();
    }
    (builder, opening)
}

/// What `beside` paints in its window. Returns whether to close it.
pub fn beside_contents(
    ui: &mut egui::Ui,
    placement: &CardPlacement,
    window: &Beside<'_>,
    rail_scale: f32,
    #[cfg_attr(not(windows), allow(unused_variables))] opening: bool,
    #[cfg(windows)] mut dismiss: Option<&mut CardDismiss>,
    contents: &mut dyn FnMut(&mut egui::Ui) -> (bool, f32),
) -> bool {
    let Beside { marks, dock, .. } = window;
    let available = placement.area_px.size() / rail_scale;
    let palette = Palette::of(dock.look, ui.visuals().dark_mode);
    let tail = window.tail_margin(placement.edge);
    let width = available.x.min(window.width + tail.sum().x);
    let frame = window.frame(ui, placement.edge);
    #[cfg(windows)]
    if window.types {
        crate::platform::take_keyboard(window.title);
    } else {
        crate::platform::nonactivating(window.title);
    }
    let card_scale = ui.ctx().pixels_per_point();
    let mut close = ui.ctx().input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape));
    #[cfg(windows)]
    if let Some(dismiss) = &mut dismiss
        && let Some(cursor) = crate::platform::cursor()
        && let Some(frame) = ui.ctx().input(|i| i.viewport().inner_rect)
    {
        let outside = placement.pointer_outside(cursor, frame, card_scale, rail_scale);
        let (escape, mouse) = crate::platform::card_buttons_down();
        let now = ui.ctx().input(|i| i.time);
        close |= dismiss.update(window.types || window.stays, outside, escape, mouse, now);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
    let size = ui.max_rect().size();
    let origin = ui
        .input(|i| i.viewport().inner_rect.map(|r| r.min))
        .unwrap_or_else(|| placement.origin(size, rail_scale, card_scale));
    let anchor = ui.max_rect().min + (placement.anchor_px / card_scale - origin);
    let mut grown = egui::emath::TSTransform::IDENTITY;
    if let Some(pill) = window.pill {
        let body = ui.max_rect() - tail;
        let base = Pill::tail_base(body, placement.edge, anchor);
        let tip = base + Pill::out(placement.edge) * Pill::TAIL;
        grown = egui::emath::TSTransform::new(tip.to_vec2() * (1.0 - pill.scale), pill.scale);
        ui.set_opacity(pill.opacity);
        Pill::surface(ui, body, placement.edge, base, palette, &marks.gloss);
    } else {
        // Moved along by the countdown, it can stand past the rail's end. Then it has no tail: there's nothing to point at.
        let axis = usize::from(placement.edge.vertical());
        let rail = placement.rail_px / card_scale;
        let at = crate::classic::tail_tip(ui.max_rect() - tail, placement.edge, anchor)[axis] + origin[axis]
            - ui.max_rect().min[axis];
        let points = (rail.min[axis]..=rail.max[axis]).contains(&at);
        let body = if points { ui.max_rect() } else { ui.max_rect() - tail };
        let mut body = ui.new_child(egui::UiBuilder::new().max_rect(body));
        let tail = points.then_some((placement.edge, anchor));
        if palette.gloss {
            crate::classic::panel(&mut body, 18.0, &marks.gloss, true, tail);
            ui.visuals_mut().panel_fill = CLEAR;
        } else {
            flat_card_surface(&body, palette, tail);
        }
    }
    let letters = themes::before_letters(ui);
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        // The panel counts as filled from the start: contents that measured themselves in it could never get shorter.
        let (dismissed, height) = ui.scope(|ui| contents(ui)).inner;
        close |= dismissed;
        let height = (height + f32::from(tail.bottom)).min(available.y);
        let desired = vec2(width, height);
        let origin = placement.origin(desired, rail_scale, card_scale);
        let frame = ui.ctx().input(|i| i.viewport().inner_rect);
        if frame.is_some_and(|f| (f.size() - desired).abs().max_elem() > 1.0) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(desired));
        }
        if frame.is_none_or(|f| f.min.distance(origin) > 1.0) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::OuterPosition(origin));
        }
    });
    themes::letters(ui, letters, palette);
    // Not `set_transform_layer`: egui keeps that for every window, and this layer is each one's background.
    ui.ctx().transform_layer_shapes_after_rounding(ui.layer_id(), grown);
    #[cfg(windows)]
    if opening {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Visible(true));
    }
    close
}

fn card_contents(
    ui: &mut egui::Ui,
    reading: &ring::Reading<'_>,
    plugs: &mut Plugs,
    marks: &ring::Marks,
    busy: bool,
    focus_close: bool,
    palette: Palette,
) -> (bool, bool, f32) {
    let p = reading.provider;
    let pool = &reading.ring.pool;
    let (close, refresh) = ui
        .horizontal_top(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(20.0, 26.0), egui::Sense::hover());
            themes::logo(ui.painter(), marks, p.id, pool.as_deref(), rect.center(), 17.0, palette);
            let action_size = vec2(28.0, 26.0);
            ui.spacing_mut().item_spacing.x = 4.0;
            let text_width = (ui.available_width() - 2.0 * (action_size.x + ui.spacing().item_spacing.x)).max(1.0);
            ui.allocate_ui_with_layout(vec2(text_width, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(text_width);
                let title = pool.as_ref().map(|pool| format!("{} · {}", p.name, pool.replace(" and ", " & ")));
                crate::heading(ui, &title.unwrap_or_else(|| format!("{} Usage", p.name)));
                if let Some(plan) = &p.plan {
                    ui.label(detail_text(ui, plan));
                }
            });
            let button = || egui::Button::new("").min_size(action_size).frame_when_inactive(false);
            let refresh = refresh_button(ui, busy, button());
            let close = ui.add(button());
            let close = crate::name_command(ui, close, "Close");
            let ink = ui.visuals().text_color();
            let c = close.rect.center();
            for y in [-4.5, 4.5] {
                let d = vec2(4.5, y);
                ui.painter().line_segment([c - d, c + d], egui::Stroke::new(1.6, ink));
            }
            if focus_close {
                close.request_focus();
            }
            (close.clicked(), refresh)
        })
        .inner;
    let scroll = egui::ScrollArea::vertical().show(ui, |ui| {
        rows(ui, p, Some(pool), reading.remaining, palette);
        connect_button(ui, p, plugs);
        if !ui.is_visible() {
            return;
        }
        crate::scroll_to_keyboard_focus(ui);
        let page = ui.clip_rect().height();
        for (key, delta) in [(egui::Key::PageDown, -page), (egui::Key::PageUp, page)] {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                ui.scroll_with_delta(vec2(0.0, delta));
            }
        }
    });
    (close, refresh, (scroll.inner_rect.top() + scroll.content_size.y + 14.0).ceil())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plug::{
        SlotId,
        tests::{Sample, plugs},
    };
    use crate::tests::{click, focused, key};
    use pulse_core::{ProviderId, Scenario, StubService, UsageService};
    use std::time::{Duration, SystemTime};
    const TEST_PALETTE: Palette = Palette::of(crate::dock::Look::Windows, true);

    #[test]
    fn an_account_that_needs_a_sign_in_offers_connect() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let sample = Sample::new(SlotId::Battery);
        let log = sample.log.clone();
        let mut plugs = plugs(&ctx, vec![Box::new(sample)]);
        for p in &mut report.providers {
            p.health = Health::NeedsAuth;
        }
        let mut render = |events| {
            let input = egui::RawInput { events, ..Default::default() };
            let mut out =
                ctx.run_ui(input, |ui| report.providers.iter().for_each(|p| connect_button(ui, p, &mut plugs)));
            out.textures_delta.clear();
            let tree = out.platform_output.accesskit_update.unwrap();
            let buttons = tree.nodes.into_iter().filter(|(_, n)| n.role() == egui::Role::Button);
            buttons.map(|(id, n)| (id, n.label().unwrap().to_owned())).collect::<Vec<_>>()
        };
        let mut buttons = render(vec![]);
        buttons.sort_by(|a, b| a.1.cmp(&b.1));
        assert_eq!(buttons.iter().map(|b| b.1.as_str()).collect::<Vec<_>>(), ["Connect Claude…", "Connect Grok…"]);
        render(vec![click(buttons[1].0)]);
        assert_eq!(*log.lock().unwrap(), ["Connect grok"]);
    }

    #[test]
    fn overview_and_card_keep_the_plan_without_showing_reading_age() {
        let mut report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let provider = report.providers.iter_mut().find(|p| p.id == ProviderId::Codex).unwrap();
        let age = "91 min ago";
        provider.age_label = Some(age.into());
        let plan = provider.plan.clone().unwrap();
        for (look, dark) in crate::palette::tests::LOOKS {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
            Palette::install(&ctx, look);
            let palette = Palette::of(look, dark);
            let marks = ring::Marks::load(&ctx);
            for card in [false, true] {
                let mut browser = Browser::default();
                let frame = Rect::from_min_size(Pos2::ZERO, vec2(crate::USAGE_MINIMUM.x, 2000.0));
                let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(frame), ..Default::default() }, |ui| {
                    if card {
                        browser.open(ProviderId::Codex, None);
                        assert!(
                            browser
                                .selected_card(ui, &report, &mut plugs(&ctx, Vec::new()), false, &marks, palette)
                                .is_some()
                        );
                    } else {
                        browser.overview(ui, &report, &mut plugs(&ctx, Vec::new()), false, &marks, palette);
                    }
                });
                out.textures_delta.clear();
                let shapes = crate::palette::tests::painted_shapes(&out);
                let painted = shapes.iter().filter_map(|shape| match shape {
                    egui::Shape::Text(text) => Some(text.galley.text()),
                    _ => None,
                });
                assert!(painted.clone().any(|text| text == plan));
                assert!(painted.clone().all(|text| !text.contains(age)));
                let tree = out.platform_output.accesskit_update.unwrap();
                assert!(tree.nodes.iter().all(|(_, node)| {
                    [node.label(), node.value(), node.description()]
                        .into_iter()
                        .flatten()
                        .all(|text| !text.contains(age))
                }));
            }
        }
    }

    #[test]
    fn products_go_by_their_share_and_a_passed_reset_has_no_bar() {
        let mut report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let grok = report.providers.iter_mut().find(|p| p.id == ProviderId::Grok).unwrap();
        let limit = Window { id: "period_all".into(), percent_used: Some(39.0), ..grok.windows[0].clone() };
        let product = |name: &str, used: f64| Window {
            id: format!("period_{name}"),
            label: name.into(),
            kind: WindowKind::Share,
            percent_used: Some(used),
            share_percent: Some(used / 39.0 * 100.0),
            share_label: Some(format!("{:.0}% of this week’s usage", used / 39.0 * 100.0)),
            reset_label: None,
            forecast_label: None,
            ..limit.clone()
        };
        let lines = |provider: &Provider, remaining| {
            let ctx = egui::Context::default();
            let mut out = ctx.run_ui(Default::default(), |ui| {
                rows(ui, provider, None, remaining, Palette::of(Default::default(), true))
            });
            out.textures_delta.clear();
            let mut lines: Vec<String> = Vec::new();
            for shape in crate::palette::tests::painted_shapes(&out) {
                match shape {
                    egui::Shape::Text(text) => lines.push(text.galley.text().to_owned()),
                    egui::Shape::Rect(r) if r.rect.height() == 6.0 && r.rect.width() > 100.0 => {
                        lines.push("bar".into())
                    }
                    _ => {}
                }
            }
            lines.dedup(); // a bar is its track and its fill, a heading may be drawn twice
            lines
        };
        grok.windows = vec![limit.clone(), product("Chat", 9.0), product("Build", 30.0)];
        let reset = limit.reset_label.as_deref().expect("the credits window has a reset");
        for remaining in [false, true] {
            let shown = lines(grok, remaining);
            let products = shown.iter().position(|l| l == "Usage by product").unwrap();
            let build = ["Usage by product", "Build", "bar", "77% of this week’s usage", reset, "Chat"];
            assert_eq!(shown[products..products + 6], build, "a share always reads as used, with the period's reset");
        }
        grok.windows = vec![Window { percent_used: Some(0.0), ..limit.clone() }, product("Build", 0.0)];
        assert_eq!(lines(grok, false).last().unwrap(), "No usage this period");
        let passed = "Reset since the last update";
        grok.windows = vec![Window { percent_used: None, reset_label: Some(passed.into()), ..limit.clone() }];
        assert_eq!(lines(grok, false), [limit.label.as_str(), passed]);
    }

    #[test]
    fn usage_overview_fits_the_minimum_client_width() {
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let frame = Rect::from_min_size(Pos2::ZERO, vec2(crate::USAGE_MINIMUM.x, 2000.0));
        for (look, dark) in crate::palette::tests::LOOKS {
            let ctx = egui::Context::default();
            ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
            Palette::install(&ctx, look);
            let palette = Palette::of(look, dark);
            let marks = ring::Marks::load(&ctx);
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(frame), ..Default::default() }, |ui| {
                let panel = window_frame(ui, &marks, palette);
                egui::CentralPanel::default().frame(panel).show(ui, |ui| {
                    Browser::default().overview(ui, &report, &mut plugs(&ctx, Vec::new()), false, &marks, palette);
                });
            });
            out.textures_delta.clear();
            let shapes = crate::palette::tests::painted_shapes(&out);
            let strokes: Vec<_> = shapes
                .iter()
                .filter_map(|shape| match shape {
                    egui::Shape::Rect(rect) if rect.rect == frame && !rect.stroke.is_empty() => Some(rect.stroke),
                    _ => None,
                })
                .collect();
            let expected =
                if look == crate::dock::Look::Classic { vec![] } else { vec![egui::Stroke::new(1.0, palette.border)] };
            assert_eq!(strokes, expected, "Usage outer edge for {look:?}, dark={dark}");

            let text: Vec<_> = shapes
                .iter()
                .filter_map(|shape| match shape {
                    egui::Shape::Text(text) => Some(text),
                    _ => None,
                })
                .collect();
            for label in &text {
                let bounds = label.visual_bounding_rect();
                assert!(bounds.right() <= frame.right() - 13.0, "{}: {bounds:?}", label.galley.text());
            }
            assert!(text.iter().filter(|label| label.galley.text().contains("% Used")).count() >= 4);
            for provider in &report.providers {
                let title = format!("{} Usage", provider.name);
                let plan_name = provider.plan.as_deref().unwrap();
                let heading = text.iter().find(|label| label.galley.text() == title).expect("provider title");
                let plan = text.iter().find(|label| label.galley.text() == plan_name).expect("provider plan");
                let (heading_rect, plan_rect) = (heading.visual_bounding_rect(), plan.visual_bounding_rect());
                assert!(
                    heading.galley.rows.len() == 1
                        && plan.galley.rows.len() == 1
                        && heading_rect.y_range().intersects(plan_rect.y_range())
                        && heading_rect.right() <= plan_rect.left(),
                    "{title} and its plan need one line for {look:?}, dark={dark}: {heading_rect:?} {plan_rect:?}"
                );
            }
        }
    }

    #[test]
    fn reading_and_reset_share_a_line_when_they_fit_and_wrap_in_reading_order() {
        let service = StubService::new(Scenario::Typical, Duration::ZERO);
        let mut report = service.report(SystemTime::now());
        let provider = report.providers.iter_mut().find(|p| p.id == ProviderId::Claude).unwrap();
        provider.windows.truncate(1);
        let window = &mut provider.windows[0];
        window.percent_used = Some(14.0);
        let reset = "Resets Sat 10:42 AM";
        let forecast = "At this rate you hit the limit Thu 10 PM";
        window.reset_label = Some(reset.into());
        window.forecast_label = Some(forecast.into());
        for width in [320.0, 100.0] {
            for (remaining, reading) in [(false, "14% Used"), (true, "86% Left")] {
                let ctx = egui::Context::default();
                ctx.enable_accesskit();
                let frame = Rect::from_min_size(Pos2::ZERO, vec2(width, 300.0));
                let input = egui::RawInput { screen_rect: Some(frame), ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| rows(ui, provider, None, remaining, TEST_PALETTE));
                out.textures_delta.clear();
                let rect = |text: &str| {
                    out.shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.text() == text => {
                                Some(Rect::from_min_size(t.pos, t.galley.size()))
                            }
                            _ => None,
                        })
                        .unwrap()
                };
                let (value, when, next) = (rect(reading), rect(reset), rect(forecast));
                assert!(frame.contains_rect(value) && frame.contains_rect(when));
                assert!(next.top() >= when.bottom());
                if width == 320.0 {
                    assert_eq!(value.top(), when.top());
                    assert!(value.right() < when.left());
                    assert!((when.right() - frame.right()).abs() < 1.0);
                } else {
                    assert!(when.top() >= value.bottom());
                }
                let tree = out.platform_output.accesskit_update.unwrap();
                for text in [reading, reset, forecast] {
                    assert!(tree.nodes.iter().any(|(_, n)| n.role() == egui::Role::Label && n.value() == Some(text)));
                }
                assert!(tree.nodes.iter().any(|(_, n)| n.role() == egui::Role::ProgressIndicator
                    && n.label() == Some("Claude · Current session")
                    && n.value() == Some(reading)));
            }
        }
    }

    #[test]
    fn opening_card_builder_matches_its_first_painted_frame() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        egui::Context::set_immediate_viewport_renderer(|ctx, mut viewport| {
            let id = viewport.ids.this;
            let size = viewport.builder.inner_size.unwrap();
            let origin = viewport.builder.position.unwrap();
            assert_eq!(origin, pos2(500.0 - size.x / 2.0, 700.0 - 4.0 - size.y));
            let mut input = egui::RawInput {
                viewport_id: id,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            };
            input.viewports.insert(
                id,
                egui::ViewportInfo {
                    parent: Some(viewport.ids.parent),
                    inner_rect: Some(Rect::from_min_size(origin, size)),
                    ..Default::default()
                },
            );
            let mut out = ctx.run_ui(input, |ui| (viewport.viewport_ui_cb)(ui));
            out.textures_delta.clear();
            let commands = &out.viewport_output[&id].commands;
            assert!(
                !commands.iter().any(|c| matches!(
                    c,
                    egui::ViewportCommand::InnerSize(_) | egui::ViewportCommand::OuterPosition(_)
                )),
                "{size:?} {commands:?}"
            );
        });
        let marks = ring::Marks::load(&ctx);
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        for look in [crate::dock::Look::Classic, crate::dock::Look::Windows] {
            for provider in &report.providers {
                for ring in &provider.rings {
                    let mut out = ctx.run_ui(Default::default(), |ui| {
                        let placement = CardPlacement {
                            area_px: Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0)),
                            rail_px: Rect::from_min_size(pos2(350.0, 700.0), vec2(300.0, 100.0)),
                            anchor_px: pos2(500.0, 750.0),
                            edge: Edge::Bottom,
                            neighbour: None,
                        };
                        card(
                            ui,
                            ring::Reading { provider, ring, remaining: false },
                            &mut plugs(&ctx, Vec::new()),
                            placement,
                            &marks,
                            false,
                            crate::dock::Dock { look, ..Default::default() },
                            #[cfg(windows)]
                            None,
                        );
                    });
                    out.textures_delta.clear();
                }
            }
        }
    }

    #[test]
    fn a_card_makes_room_for_the_countdown_and_both_move_when_neither_side_has_it() {
        let place = |card, countdown| side_by_side(card, countdown, 0.0..=800.0, 10.0);
        assert_eq!(place((100.0, 100.0), (50.0, 400.0)), (50.0, 375.0), "apart: each at its own ring");
        assert_eq!(place((100.0, 300.0), (50.0, 400.0)), (250.0, 375.0));
        assert_eq!(place((300.0, 350.0), (50.0, 400.0)), (65.0, 375.0), "before it, the side its ring is on");
        assert_eq!(place((300.0, 450.0), (50.0, 400.0)), (435.0, 375.0), "after it");
        assert_eq!(place((300.0, 90.0), (50.0, 100.0)), (135.0, 75.0), "only the other side has room");
        assert_eq!(place((300.0, 710.0), (50.0, 700.0)), (365.0, 675.0));
        assert_eq!(place((500.0, 390.0), (50.0, 400.0)), (0.0, 510.0), "neither has: both move");
        assert_eq!(place((500.0, 410.0), (50.0, 400.0)), (300.0, 240.0));
        assert_eq!(place((790.0, 390.0), (50.0, 400.0)), (0.0, 750.0), "no room for both: still on the screen");
        assert_eq!(place((900.0, 390.0), (50.0, 400.0)).0, 0.0);
    }

    #[test]
    fn a_countdown_that_shrinks_leaves_pulses_other_windows_as_they_are() {
        let ctx = egui::Context::default();
        let marks = ring::Marks::load(&ctx);
        let placement = CardPlacement {
            area_px: Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0)),
            rail_px: Rect::from_min_size(pos2(908.0, 0.0), vec2(76.0, 800.0)),
            anchor_px: pos2(946.0, 400.0),
            edge: Edge::Right,
            neighbour: None,
        };
        let painted = |contents: &mut dyn FnMut(&mut egui::Ui)| {
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 60.0)));
            let mut out = ctx.run_ui(egui::RawInput { screen_rect, ..Default::default() }, |ui| contents(ui));
            out.textures_delta.clear();
            let parts = ctx.tessellate(std::mem::take(&mut out.shapes), 1.0);
            parts.iter().fold(Rect::NOTHING, |all, part| match &part.primitive {
                egui::epaint::Primitive::Mesh(mesh) => all.union(mesh.calc_bounds()),
                _ => all,
            })
        };
        let countdown = |ui: &mut egui::Ui, scale| {
            let pill = Some(Pill { scale, opacity: 1.0 });
            let window = Beside { pill, ..Beside::card(&marks, crate::dock::Dock::default()) };
            beside_contents(
                ui,
                &placement,
                &window,
                1.0,
                false,
                #[cfg(windows)]
                None,
                &mut |_| (false, 40.0),
            );
        };
        let [full, half] = [1.0, 0.5].map(|scale| painted(&mut |ui| countdown(ui, scale)).width());
        assert!((half / full - 0.5).abs() < 0.03, "it grows from half its size: {half} of {full}");
        let window = Rect::from_min_size(Pos2::ZERO, vec2(200.0, 60.0));
        let other = painted(&mut |ui| _ = ui.painter().rect_filled(window, 0.0, crate::palette::TEXTURE_TINT));
        assert!((other.width() - 200.0).abs() < 2.0, "the next window shrank with it: {other:?}");
    }

    #[test]
    fn a_card_shrinks_to_contents_shorter_than_its_window() {
        let ctx = egui::Context::default();
        let marks = ring::Marks::load(&ctx);
        let placement = CardPlacement {
            area_px: Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0)),
            rail_px: Rect::from_min_size(pos2(908.0, 0.0), vec2(76.0, 800.0)),
            anchor_px: pos2(946.0, 400.0),
            edge: Edge::Right,
            neighbour: None,
        };
        let mut end = 0.0;
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(333.0, 240.0)));
        let mut out = ctx.run_ui(egui::RawInput { screen_rect, ..Default::default() }, |ui| {
            beside_contents(
                ui,
                &placement,
                &Beside::card(&marks, crate::dock::Dock::default()),
                1.0,
                false,
                #[cfg(windows)]
                None,
                &mut |ui| {
                    ui.label("64%");
                    end = ui.min_rect().bottom();
                    (false, end)
                },
            );
        });
        out.textures_delta.clear();
        assert!((20.0..60.0).contains(&end), "one line ends at {end}");
    }

    #[test]
    fn flat_card_tail_points_at_the_ring_and_carries_the_entire_outline() {
        use egui::{Shape, epaint::ColorMode};
        for dark in [true, false] {
            let ctx = egui::Context::default();
            let palette = Palette::of(crate::dock::Look::Windows, dark);
            let area = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0));
            for edge in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] {
                let vertical = edge.vertical();
                let along = if vertical { area.height() } else { area.width() };
                let rail = match edge {
                    Edge::Left => Rect::from_min_size(pos2(16.0, 0.0), vec2(76.0, along)),
                    Edge::Right => Rect::from_min_size(pos2(908.0, 0.0), vec2(76.0, along)),
                    Edge::Top => Rect::from_min_size(pos2(0.0, 16.0), vec2(along, 76.0)),
                    Edge::Bottom => Rect::from_min_size(pos2(0.0, 708.0), vec2(along, 76.0)),
                };
                let tail = crate::classic::tail_margin(edge);
                let size = vec2(332.0, 220.0) + tail.sum();
                for coordinate in [42.0, along / 2.0, along - 42.0, 10.0, along - 10.0] {
                    let mut ring = rail.center();
                    if vertical {
                        ring.y = coordinate
                    } else {
                        ring.x = coordinate
                    }
                    let placement =
                        CardPlacement { area_px: area, rail_px: rail, anchor_px: ring, edge, neighbour: None };
                    let origin = placement.origin(size, 1.0, 1.0);
                    let bounds = Rect::from_min_size(Pos2::ZERO, size);
                    let body = bounds - tail;
                    let input = egui::RawInput { screen_rect: Some(bounds), ..Default::default() };
                    let mut out = ctx.run_ui(input, |ui| {
                        flat_card_surface(ui, palette, Some((edge, ring - origin.to_vec2())));
                    });
                    out.textures_delta.clear();
                    let shapes = crate::palette::tests::painted_shapes(&out);
                    let mut strokes = shapes.iter().filter_map(|shape| match shape {
                        Shape::Path(path) if !path.stroke.is_empty() => Some(path),
                        _ => None,
                    });
                    let path = strokes.next().expect("card outline");
                    assert!(path.closed && strokes.next().is_none(), "one closed outline around body and tail");
                    assert!(matches!(path.stroke.color, ColorMode::Solid(color) if color == palette.border));
                    assert_eq!(path.stroke.width, 1.0);
                    let tip_along = coordinate.clamp(30.0, along - 30.0);
                    let tip = match edge {
                        Edge::Left => pos2(bounds.left(), tip_along - origin.y),
                        Edge::Right => pos2(bounds.right(), tip_along - origin.y),
                        Edge::Top => pos2(tip_along - origin.x, bounds.top()),
                        Edge::Bottom => pos2(tip_along - origin.x, bounds.bottom()),
                    };
                    let vertex =
                        path.points.iter().position(|point| point.distance(tip) < 0.001).unwrap_or_else(|| {
                            panic!("tail tip misses the ring line for {edge:?}, ring at {coordinate}")
                        });
                    let a = path.points[(vertex + path.points.len() - 1) % path.points.len()];
                    let b = path.points[(vertex + 1) % path.points.len()];
                    assert_eq!(a.distance(b), 24.0);
                    assert_eq!(body.distance_to_pos(tip), 13.0);
                    assert!(body.contains(a) && body.contains(b));
                }
            }
        }
    }

    #[test]
    fn card_actions_stay_beside_the_title_through_refresh() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let marks = ring::Marks::load(&ctx);
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let provider = report.providers.last().unwrap();
        let reading = ring::Reading { provider, ring: provider.rings.last().unwrap(), remaining: false };
        let render = |busy, events| {
            let input = egui::RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(252.0, 480.0))),
                ..Default::default()
            };
            let mut actions = (false, false);
            let mut out = ctx.run_ui(input, |ui| {
                let (close, refresh, _) =
                    card_contents(ui, &reading, &mut plugs(&ctx, Vec::new()), &marks, busy, false, TEST_PALETTE);
                actions = (close, refresh);
            });
            out.textures_delta.clear();
            let tree = out.platform_output.accesskit_update.unwrap();
            let named = |s| tree.nodes.iter().find(|(_, n)| n.label() == Some(s)).unwrap();
            let (refresh, r) = named("Refresh");
            let (close, c) = named("Close");
            let title = named("Antigravity · Claude & GPT").1.bounds().unwrap();
            let rb = r.bounds().unwrap();
            let cb = c.bounds().unwrap();
            assert_eq!(r.is_disabled(), busy);
            assert_eq!(r.description(), busy.then_some("Refreshing…"));
            assert!(title.x1 <= rb.x0 && rb.x1 <= cb.x0 && cb.x1 <= 252.5, "{title:?} {rb:?} {cb:?}");
            assert!(rb.y0 < title.y1 && cb.y0 < title.y1);
            ((*refresh, *close, rb, cb), actions)
        };
        let (idle, _) = render(false, vec![]);
        assert_eq!(render(true, vec![crate::tests::click(idle.0)]), (idle, (false, false)));
        assert_eq!(render(false, vec![crate::tests::click(idle.0)]).1, (false, true));
        assert_eq!(render(false, vec![crate::tests::click(idle.1)]).1, (true, false));
    }

    #[test]
    fn refreshing_keeps_the_button_and_its_neighbor_in_place() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let render = |busy, events| {
            let mut clicked = false;
            let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                ui.horizontal(|ui| {
                    clicked = refresh_button(ui, busy, crate::command_icon());
                    crate::settings_button(ui);
                });
            });
            out.textures_delta.clear();
            let tree = out.platform_output.accesskit_update.unwrap();
            let buttons: Vec<_> = tree
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == egui::accesskit::Role::Button)
                .map(|(id, n)| {
                    if n.label() == Some("Refresh") {
                        assert_eq!(n.description(), busy.then_some("Refreshing…"));
                    }
                    (*id, n.bounds().unwrap(), n.is_disabled(), n.label().unwrap().to_owned())
                })
                .collect();
            (buttons, clicked)
        };
        let (idle, _) = render(false, vec![]);
        let (busy, clicked) = render(true, vec![crate::tests::click(idle[0].0)]);
        assert!(!clicked);
        assert_eq!(busy[0], (idle[0].0, idle[0].1, true, "Refresh".to_owned()));
        assert_eq!(idle[0].1.size(), idle[1].1.size());
        assert_eq!(busy[1], idle[1]);
        assert_eq!(render(false, vec![crate::tests::click(idle[0].0)]), (idle, true));
    }

    #[test]
    fn tray_open_focuses_the_first_card_when_the_window_gains_focus() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let mut browser = Browser::default();
        browser.focus_overview();
        let marks = ring::Marks::load(&ctx);
        let mut render = |input| {
            let mut out = ctx.run_ui(input, |ui| {
                browser.overview(ui, &report, &mut plugs(&ctx, Vec::new()), true, &marks, TEST_PALETTE)
            });
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        };
        let before = render(egui::RawInput { focused: false, ..Default::default() });
        let first = "Claude Usage";
        let second = "Codex Usage";
        assert_ne!(focused(&before), Some(first));
        assert_eq!(focused(&render(Default::default())), Some(first));
        assert_eq!(focused(&render(key(egui::Key::Tab, egui::Modifiers::NONE))), Some(second));
        assert_eq!(focused(&render(Default::default())), Some(second));
    }

    #[test]
    fn tab_enter_and_escape_browse_each_ring_and_restore_focus() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let marks = ring::Marks::load(&ctx);
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let mut browser = Browser::default();
        let mut render = |input| {
            let mut out = ctx.run_ui(input, |ui| {
                if browser
                    .selected_card(ui, &report, &mut plugs(&ctx, Vec::new()), true, &marks, TEST_PALETTE)
                    .is_none()
                {
                    browser.overview(ui, &report, &mut plugs(&ctx, Vec::new()), true, &marks, TEST_PALETTE);
                }
            });
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        };
        let mut tree = render(Default::default());
        for p in &report.providers {
            for r in &p.rings {
                let reading = ring::Reading { provider: p, ring: r, remaining: true };
                let title = format!("{} Usage", p.name);
                assert!(tree.nodes.iter().any(|(_, n)| n.role() == egui::Role::Heading
                    && n.level() == Some(2)
                    && n.label() == Some(&title)));
                let name = r.pool.as_ref().map_or_else(|| title.clone(), |pool| format!("{title} · {pool}"));
                let node = tree.nodes.iter().find(|(_, n)| n.label() == Some(&name)).unwrap();
                assert_eq!(node.1.description(), Some(reading.description().as_str()));
                assert!(node.1.supports_action(egui::accesskit::Action::Click));
                for _ in 0..100 {
                    tree = render(key(egui::Key::Tab, egui::Modifiers::NONE));
                    if focused(&tree) == Some(&name) {
                        break;
                    }
                }
                assert_eq!(focused(&tree), Some(name.as_str()));
                render(key(egui::Key::Enter, egui::Modifiers::NONE));
                tree = render(Default::default());
                assert_eq!(focused(&tree), Some("Close"));
                let title = match r.pool.as_deref() {
                    Some("Claude and GPT") => "Antigravity · Claude & GPT".to_owned(),
                    Some(pool) => format!("{} · {pool}", p.name),
                    None => title,
                };
                assert!(
                    tree.nodes
                        .iter()
                        .any(|(_, n)| n.role() == egui::accesskit::Role::Heading && n.label() == Some(title.as_str()))
                );
                for w in p
                    .windows
                    .iter()
                    .filter(|w| w.pool == r.pool && w.whole_percent(true).is_some() && w.kind != WindowKind::Share)
                {
                    let label = format!("{} · {}", p.name, w.label);
                    assert!(
                        tree.nodes.iter().any(|(_, n)| n.label() == Some(&label)
                            && n.numeric_value() == w.whole_percent(true).map(f64::from))
                    );
                }
                render(key(egui::Key::Tab, egui::Modifiers::SHIFT));
                tree = render(Default::default());
                assert_eq!(focused(&tree), Some("Refresh"));
                render(key(egui::Key::Escape, egui::Modifiers::NONE));
                tree = render(Default::default());
                assert_eq!(focused(&tree), Some(name.as_str()));
            }
        }
    }

    #[test]
    fn card_stays_on_the_rails_physical_monitor_across_dpi_changes() {
        let size = vec2(332.0, 250.0);
        for (edge, area_px, rail_px, primary, target, expected_px) in [
            (
                Edge::Left,
                Rect::from_min_max(pos2(2560.0, 0.0), pos2(6400.0, 2160.0)),
                Rect::from_min_size(pos2(2560.0, 0.0), vec2(132.0, 340.0)),
                1.0,
                2.0,
                pos2(2700.0, 0.0),
            ),
            (
                Edge::Right,
                Rect::from_min_max(pos2(-1920.0, 0.0), pos2(0.0, 1080.0)),
                Rect::from_min_size(pos2(-66.0, 910.0), vec2(66.0, 170.0)),
                1.5,
                1.0,
                pos2(-402.0, 830.0),
            ),
        ] {
            let placement = CardPlacement { area_px, rail_px, anchor_px: rail_px.center(), edge, neighbour: None };
            for current in [primary, target] {
                let origin = placement.origin(size, target, current);
                assert!(expected_px.distance(origin * current) < 0.01);
                let frame = Rect::from_min_size(origin, size);
                assert!(!placement.pointer_outside(rail_px.center(), frame, current, target));
                assert!(!placement.pointer_outside(frame.center() * current, frame, current, target));
                assert!(placement.pointer_outside(pos2(1000.0, 500.0), frame, current, target));
            }
        }
    }

    #[test]
    fn card_dismissal_allows_crossing_the_gap_and_detects_escape_or_an_outside_press() {
        let mut dismiss = CardDismiss::default();
        assert!(!dismiss.update(false, false, false, true, 0.0));
        assert!(!dismiss.update(false, true, false, true, 0.1));
        assert!(!dismiss.update(false, false, false, false, 0.2));
        assert!(dismiss.update(false, true, false, true, 0.3));
        assert!(dismiss.update(false, false, true, false, 0.4));
        assert!(!dismiss.update(false, true, false, false, 0.5));
        assert!(dismiss.update(false, true, false, false, 0.8));

        let mut menu = CardDismiss::default();
        assert!(!menu.update(true, true, false, false, 0.0));
        assert!(!menu.update(true, true, false, false, 60.0), "the pointer leaving doesn't close a menu");
        assert!(!menu.update(true, false, false, true, 61.0), "nor a click on one of its lines");
        assert!(!menu.update(true, false, false, false, 61.1));
        assert!(menu.update(true, true, false, true, 62.0), "a click elsewhere does");
        assert!(menu.update(true, false, true, false, 63.0), "and Escape");
    }

    #[test]
    fn antigravity_card_shows_one_pool_and_overview_includes_hidden_rings() {
        let service = StubService::new(Scenario::Typical, Duration::ZERO);
        let mut prefs = service.prefs();
        prefs.hidden_pools.push("antigravity.Claude and GPT".into());
        service.set_prefs(prefs);
        let report = service.report(SystemTime::now());
        let p = report.providers.iter().find(|p| p.id == ProviderId::Antigravity).unwrap();
        assert_eq!(p.rings.len(), 1);
        for scoped in [true, false] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let marks = ring::Marks::load(&ctx);
            let mut output = ctx.run_ui(Default::default(), |ui| {
                if scoped {
                    rows(ui, p, Some(&p.rings[0].pool), false, TEST_PALETTE);
                } else {
                    Browser::default().overview(ui, &report, &mut plugs(&ctx, Vec::new()), false, &marks, TEST_PALETTE);
                }
            });
            output.textures_delta.clear();
            let tree = output.platform_output.accesskit_update.unwrap();
            let has = |text| tree.nodes.iter().any(|(_, n)| n.label() == Some(text) || n.value() == Some(text));
            assert!(has("Gemini · weekly"));
            assert_eq!(has("Claude and GPT · weekly"), !scoped);
        }
    }
}
