use crate::dock::Edge;
use eframe::egui::{self, Color32, Pos2, Rect, Ui, vec2};
use egui::epaint::{PathStroke, RectShape, RoundedRect, tessellator::path};

pub const SURFACE: Color32 = Color32::from_rgb(6, 6, 8);
pub const TAIL: i8 = 13;

pub fn gloss(ctx: &egui::Context) -> egui::TextureHandle {
    // PulseLight uses a white elliptical highlight at (0.16, -0.08) in the capsule's unit rect.
    let side = 64;
    let mut pixels = Vec::with_capacity(side * side);
    for y in 0..side {
        for x in 0..side {
            let uv = vec2(x as f32 + 0.5, y as f32 + 0.5) / side as f32;
            let t = (uv - vec2(0.16, -0.08)).length() / 0.85;
            let alpha = if t < 0.26 {
                egui::lerp(0.36..=0.08, t / 0.26)
            } else {
                0.08 * (1.0 - egui::remap_clamp(t, 0.26..=0.6, 0.0..=1.0))
            };
            pixels.push(Color32::from_white_alpha((255.0 * alpha).round() as u8));
        }
    }
    ctx.load_texture("Classic highlight", egui::ColorImage::new([side, side], pixels), egui::TextureOptions::LINEAR)
}

pub fn palette(ui: &mut Ui) {
    let v = ui.visuals_mut();
    v.widgets.noninteractive.fg_stroke.color = Color32::from_gray(246);
    v.weak_text_color = Some(Color32::from_gray(200));
    v.extreme_bg_color = crate::ring::TRACK;
}

pub fn tail_margin(edge: Edge) -> egui::Margin {
    let mut margin = egui::Margin::ZERO;
    match edge {
        Edge::Left => margin.left = TAIL,
        Edge::Right => margin.right = TAIL,
        Edge::Top => margin.top = TAIL,
        Edge::Bottom => margin.bottom = TAIL,
    }
    margin
}

fn triangle(body: Rect, edge: Edge, anchor: Pos2) -> [Pos2; 3] {
    let (center, tangent, normal) = match edge {
        Edge::Right => (body.right_center(), vec2(0.0, 1.0), vec2(1.0, 0.0)),
        Edge::Bottom => (body.center_bottom(), vec2(-1.0, 0.0), vec2(0.0, 1.0)),
        Edge::Left => (body.left_center(), vec2(0.0, -1.0), vec2(-1.0, 0.0)),
        Edge::Top => (body.center_top(), vec2(1.0, 0.0), vec2(0.0, -1.0)),
    };
    // Keep the 24-point base between the two 18-point corners when the viewport hits a work-area edge.
    let travel = (body.size().dot(tangent.abs()) * 0.5 - 30.0).max(0.0);
    let base = center + tangent * (anchor - center).dot(tangent).clamp(-travel, travel);
    [base - tangent * 12.0, base + normal * f32::from(TAIL), base + tangent * 12.0]
}

// The rail already paints its base below the rings. The other surfaces paint this finish below their controls.
pub fn finish(ui: &Ui, rect: Rect, radius: f32, gloss: &egui::TextureHandle, rim: bool, tail: Option<(Edge, Pos2)>) {
    let body = tail.map_or(rect, |(edge, _)| rect - tail_margin(edge));
    let uv = |p: Pos2| ((p - rect.min) / rect.size()).to_pos2();
    let bounds = Rect::from_min_max(uv(body.min), uv(body.max));
    ui.painter().add(RectShape::filled(body, radius, Color32::WHITE).with_texture(gloss.id(), bounds));
    if !rim {
        return;
    }
    let mut outline = Vec::new();
    path::rounded_rectangle(&mut outline, RoundedRect::new(body, radius));
    if let Some((edge, anchor)) = tail {
        let points = triangle(body, edge, anchor);
        let along = |p: Pos2| if edge.vertical() { p.x } else { p.y };
        // The rounded rectangle runs clockwise, including the final segment back to its first vertex.
        if let Some(i) = (0..outline.len()).find(|&i| {
            (along(outline[i]) - along(points[0])).abs() < 0.01
                && (along(outline[(i + 1) % outline.len()]) - along(points[0])).abs() < 0.01
        }) {
            outline.splice(i + 1..i + 1, points);
            ui.painter().add(egui::Shape::convex_polygon(points.to_vec(), SURFACE, egui::Stroke::NONE));
            let mut mesh = egui::Mesh::with_texture(gloss.id());
            for p in points {
                mesh.vertices.push(egui::epaint::Vertex { pos: p, uv: uv(p), color: Color32::WHITE });
            }
            mesh.add_triangle(0, 1, 2);
            ui.painter().add(mesh);
        }
    }
    let rim = PathStroke::new_uv(1.0, move |_, p| {
        let diagonal = rect.size();
        let t = ((p - rect.min).dot(diagonal) / diagonal.length_sq()).clamp(0.0, 1.0);
        if t < 0.5 {
            Color32::from_white_alpha(107).lerp_to_gamma(crate::ring::TRACK, t * 2.0)
        } else {
            crate::ring::TRACK.lerp_to_gamma(Color32::from_gray(28), t * 2.0 - 1.0)
        }
    })
    .inside();
    ui.painter().add(egui::Shape::closed_line(outline, rim));
}

pub fn panel(ui: &mut Ui, radius: f32, gloss: &egui::TextureHandle, rim: bool, tail: Option<(Edge, Pos2)>) {
    palette(ui);
    let rect = ui.max_rect();
    let body = tail.map_or(rect, |(edge, _)| rect - tail_margin(edge));
    ui.painter().rect_filled(body, radius, SURFACE);
    finish(ui, rect, radius, gloss, rim, tail);
    ui.visuals_mut().panel_fill = Color32::TRANSPARENT;
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn clamped_pointers_reach_the_rail_side_and_clear_the_corners() {
        let rect = Rect::from_min_size(pos2(12.0, 18.0), vec2(210.0, 160.0));
        for edge in [Edge::Top, Edge::Right, Edge::Bottom, Edge::Left] {
            let body = rect - tail_margin(edge);
            for anchor in [rect.min, rect.center(), rect.max] {
                let [a, tip, b] = triangle(body, edge, anchor);
                assert_eq!(a.distance(b), 24.0);
                assert_eq!(body.distance_to_pos(tip), 13.0);
                assert!(rect.contains(tip));
                let range = if edge.vertical() { body.y_range() } else { body.x_range() };
                for base in [a, b] {
                    let along = if edge.vertical() { base.y } else { base.x };
                    assert!((range.min + 18.0..=range.max - 18.0).contains(&along));
                }
                if anchor == rect.center() {
                    assert_eq!(if edge.vertical() { tip.y - anchor.y } else { tip.x - anchor.x }, 0.0);
                }
            }
        }
    }
}
