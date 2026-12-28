//! The pet's own small drawings: its face in the ring, and the card's buttons.

use crate::pet_sheet::{self, State};
use crate::{palette, plug::Ink, ring};
use eframe::egui::{self, Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};
use pulse_core::ProviderId;
use pulse_core::pet::session::{Session, VoiceState};

/// The call's colour: connecting, microphone paused, on; `None` without a call.
pub fn voice_tint(session: &Session, palette: palette::Palette) -> Option<Color32> {
    match session.voice() {
        VoiceState::Off => None,
        VoiceState::Connecting => Some(palette.low()),
        VoiceState::Live | VoiceState::Speaking if session.microphone_paused() => Some(palette.alert),
        VoiceState::Live | VoiceState::Speaking => Some(palette.accent(ProviderId::Codex, 0)),
    }
}

/// What the pet is doing.
pub fn mood(session: &Session) -> State {
    match session.voice() {
        _ if session.waiting_on_you() => State::Waiting,
        VoiceState::Speaking => State::Running,
        VoiceState::Live | VoiceState::Connecting => State::Waving,
        VoiceState::Off if session.thinking() => State::Waiting,
        VoiceState::Off => State::Idle,
    }
}

pub fn ring(session: &Session, painter: &Painter, center: Pos2, size: f32, ink: &Ink) {
    let color = voice_tint(session, ink.palette).unwrap_or(ink.palette.track);
    ring::arc(painter, center, size * 0.5, Stroke::new(size * 0.12, color), 100.0);
    let ctx = painter.ctx();
    let state = mood(session);
    // Idle on a rail nobody is using it stands still, and always with animations off.
    let moves = ctx.global_style().animation_time > 0.0 && (ink.in_use && size > 30.0 || state != State::Idle);
    let elapsed = if moves { ctx.input(|i| i.time) } else { 0.0 };
    if moves {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    let face = Rect::from_center_size(center, vec2(size * 0.72, size * 0.78));
    let frame = pet_sheet::uv(state, pet_sheet::frame(state, elapsed));
    painter.image(pet_sheet::texture(ctx).id(), face, frame, palette::TEXTURE_TINT);
    if session.microphone_paused() {
        let badge = (size * 0.36).max(14.0);
        let at = center + Vec2::splat(size * 0.5 - badge * 0.3);
        painter.circle_filled(at, badge / 2.0, ink.palette.alert);
        microphone(painter, at, badge * 0.62, palette::TEXTURE_TINT, true);
    }
}

pub fn waveform(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    for (i, height) in [0.35, 0.7, 1.0, 0.55, 0.3].into_iter().enumerate() {
        let x = center.x + (i as f32 - 2.0) * size * 0.2;
        let half = size * height / 2.0;
        painter.line_segment([pos2(x, center.y - half), pos2(x, center.y + half)], Stroke::new(size * 0.1, color));
    }
}

pub fn microphone(painter: &Painter, center: Pos2, size: f32, color: Color32, slashed: bool) {
    let stroke = Stroke::new((size * 0.1).max(1.0), color);
    let body = Rect::from_center_size(center - vec2(0.0, size * 0.16), vec2(size * 0.34, size * 0.6));
    painter.rect_filled(body, CornerRadius::same((size * 0.17) as u8), color);
    let cup = (0..=12).map(|i| center + Vec2::angled(std::f32::consts::PI * i as f32 / 12.0) * size * 0.32).collect();
    painter.line(cup, stroke);
    painter.line_segment([center + vec2(0.0, size * 0.32), center + vec2(0.0, size * 0.5)], stroke);
    if slashed {
        let reach = Vec2::splat(size * 0.45);
        painter.line_segment([center - reach, center + reach], stroke);
    }
}

pub fn send(painter: &Painter, center: Pos2, color: Color32, inside: Color32) {
    painter.circle_filled(center, 9.0, color);
    let stroke = Stroke::new(1.8, inside);
    let tip = center - vec2(0.0, 4.5);
    painter.line_segment([center + vec2(0.0, 4.5), tip], stroke);
    painter.line(vec![tip + vec2(-3.5, 3.5), tip, tip + vec2(3.5, 3.5)], stroke);
}

pub fn stop(painter: &Painter, center: Pos2, color: Color32, inside: Color32) {
    painter.circle_filled(center, 9.0, color);
    painter.rect_filled(Rect::from_center_size(center, Vec2::splat(6.5)), 1.0, inside);
}

/// A sheet of paper with a pencil on it.
pub fn compose(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    let page = Rect::from_center_size(center + vec2(-1.0, 1.0), Vec2::splat(11.0));
    painter.rect_stroke(page, 2.5, stroke, StrokeKind::Middle);
    painter.line_segment([center + vec2(-2.0, 2.0), center + vec2(6.0, -6.0)], Stroke::new(2.2, color));
}

/// The Codex mark in the card's header.
pub fn codex(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::unique("codex mark");
    if let Some(mark) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return mark;
    }
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/codex.png")).expect("bundled mark");
    let image = egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
    let mark = ctx.load_texture("Codex", image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, mark.clone()));
    mark
}
