use crate::dock::Edge;
use crate::palette::{self, CLEAR, Palette, TEXTURE_TINT};
use crate::themes;
use eframe::egui::{self, Pos2, Rect, Ui, vec2};
use egui::epaint::{PathStroke, RectShape, RoundedRect, tessellator::path};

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
            pixels.push(palette::gloss_highlight(alpha));
        }
    }
    ctx.load_texture("Gloss highlight", egui::ColorImage::new([side, side], pixels), egui::TextureOptions::LINEAR)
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
    // Keep the 24-point base between the two 18-point corners when the viewport hits a work-area edge. A card too low
    // for that has a narrower one.
    let straight = (body.size().dot(tangent.abs()) * 0.5 - 18.0).max(0.0);
    let half = straight.min(12.0);
    let travel = straight - half;
    let base = center + tangent * (anchor - center).dot(tangent).clamp(-travel, travel);
    [base - tangent * half, base + normal * f32::from(TAIL), base + tangent * half]
}

/// Where the tail of this body ends: at the anchor, or as near to it as the body's straight part reaches.
pub fn tail_tip(body: Rect, edge: Edge, anchor: Pos2) -> Pos2 {
    triangle(body, edge, anchor)[1]
}

pub fn bubble_outline(body: Rect, radius: f32, tail: Option<(Edge, Pos2)>) -> (Vec<Pos2>, Option<[Pos2; 3]>) {
    let mut outline = Vec::new();
    path::rounded_rectangle(&mut outline, RoundedRect::new(body, radius));
    let tail = tail.and_then(|(edge, anchor)| {
        let points = triangle(body, edge, anchor);
        let along = |p: Pos2| if edge.vertical() { p.x } else { p.y };
        // The rounded rectangle runs clockwise, including the final segment back to its first vertex.
        let i = (0..outline.len()).find(|&i| {
            (along(outline[i]) - along(points[0])).abs() < 0.01
                && (along(outline[(i + 1) % outline.len()]) - along(points[0])).abs() < 0.01
        })?;
        outline.splice(i + 1..i + 1, points);
        Some(points)
    });
    (outline, tail)
}

// The rail already paints its base below the rings. The other surfaces paint this finish below their controls.
pub fn finish(ui: &Ui, rect: Rect, radius: f32, gloss: &egui::TextureHandle, rim: bool, tail: Option<(Edge, Pos2)>) {
    finish_in(Palette::worn(ui), ui, rect, radius, gloss, rim, tail);
}

/// `finish` in a look that needn't be the one in use.
pub fn finish_in(
    palette: Palette,
    ui: &Ui,
    rect: Rect,
    radius: f32,
    gloss: &egui::TextureHandle,
    rim: bool,
    tail: Option<(Edge, Pos2)>,
) {
    if let Some(dress) = palette.dress {
        return themes::finish(ui, rect, radius, gloss, rim, tail, dress);
    }
    let palette = Palette::of(crate::dock::Look::Classic, true);
    let body = tail.map_or(rect, |(edge, _)| rect - tail_margin(edge));
    let uv = |p: Pos2| ((p - rect.min) / rect.size()).to_pos2();
    let bounds = Rect::from_min_max(uv(body.min), uv(body.max));
    ui.painter().add(RectShape::filled(body, radius, TEXTURE_TINT).with_texture(gloss.id(), bounds));
    if !rim {
        return;
    }
    let (outline, tail) = bubble_outline(body, radius, tail);
    if let Some(points) = tail {
        ui.painter().add(egui::Shape::convex_polygon(points.to_vec(), palette.surface, egui::Stroke::NONE));
        let mut mesh = egui::Mesh::with_texture(gloss.id());
        for p in points {
            mesh.vertices.push(egui::epaint::Vertex { pos: p, uv: uv(p), color: TEXTURE_TINT });
        }
        mesh.add_triangle(0, 1, 2);
        ui.painter().add(mesh);
    }
    ui.painter().add(egui::Shape::closed_line(outline, lit_rim(rect).inside()));
}

/// The rim's colour, lit from the top left of `rect`.
pub fn lit_rim(rect: Rect) -> PathStroke {
    PathStroke::new_uv(1.0, move |_, p| {
        let diagonal = rect.size();
        let t = ((p - rect.min).dot(diagonal) / diagonal.length_sq()).clamp(0.0, 1.0);
        palette::gloss_rim(t)
    })
}

pub fn panel(ui: &mut Ui, radius: f32, gloss: &egui::TextureHandle, rim: bool, tail: Option<(Edge, Pos2)>) {
    let rect = ui.max_rect();
    let body = tail.map_or(rect, |(edge, _)| rect - tail_margin(edge));
    if let Some(dress) = Palette::worn(ui).dress {
        themes::surface(ui, rect, radius, tail, dress);
    } else {
        ui.painter().rect_filled(body, radius, ui.visuals().panel_fill);
    }
    finish(ui, rect, radius, gloss, rim, tail);
    ui.visuals_mut().panel_fill = CLEAR;
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn a_low_cards_tail_keeps_to_the_straight_part_of_its_side() {
        for (edge, size) in [
            (Edge::Right, vec2(272.0, 51.0)),
            (Edge::Left, vec2(272.0, 51.0)),
            (Edge::Top, vec2(51.0, 272.0)),
            (Edge::Bottom, vec2(51.0, 272.0)),
        ] {
            let body = Rect::from_min_size(pos2(12.0, 18.0), size);
            let (outline, tail) = bubble_outline(body, 18.0, Some((edge, body.center())));
            let [a, tip, b] = tail.expect("a tail");
            let at = outline.iter().position(|p| *p == tip).unwrap();
            let [before, after] = [outline.len() - 2, 2].map(|step| outline[(at + step) % outline.len()]);
            assert!((a - before).dot(b - a) >= 0.0, "{edge:?}: the outline runs back from {before:?} to {a:?}");
            assert!((after - b).dot(b - a) >= 0.0, "{edge:?}: the outline runs back from {b:?} to {after:?}");
        }
    }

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
