//! The pet and the agents on the break screen: the pet, the Claude crabs and small Codex pets along the bottom in
//! staggered sizes; other apps, and the agents the floor has no room for, floating as rings. A blocked agent stands
//! still with a "!" (red when it failed), an idle one is dimmed and asleep until the break's last seconds. What the
//! Mac's `BreakAgentsLayer` draws, in its order.

use super::art::{Crab, Eyes, GRID, ROOM, Symbol};
use super::fonts;
use super::hats::{self, Outfit, Piece, Week};
use super::layout::scale;
use super::tricks::{self, Actor, ActorKind, Area, Move, Perch, Point, Pose, Stage};
use crate::palette::Palette;
use crate::pet_sheet::{self, State};
use crate::ring::Marks;
use eframe::egui::{
    self, Align2, Color32, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, TextureHandle, TextureOptions, Ui, Vec2,
    pos2, vec2,
};
use pulse_core::ProviderId;
use pulse_core::agents::{Agent, App, Crowd, crowd};
use std::collections::HashMap;

const LANES: usize = 24;
const LADDER: Color32 = Color32::from_rgb(0xB4, 0x8A, 0x5E);
const ROPE: Color32 = Color32::from_rgb(0xD8, 0xC4, 0x9A);
const RING: Color32 = Color32::from_gray(8);
const WAITING: Color32 = Color32::from_rgb(255, 159, 10);
const FAILED: Color32 = Color32::from_rgb(255, 69, 58);

/// One moment of the floor.
pub struct Play<'a> {
    pub size: Vec2,
    pub agents: &'a [Agent],
    /// The Codex pet's helpers at work.
    pub helpers: usize,
    /// Its side: the right, unless the rail is on the left.
    pub pet_on_right: bool,
    pub perches: &'a [Perch],
    /// Animations are off.
    pub still: bool,
    /// Party mode: hats, costumes and props.
    pub dressed: bool,
    pub week: Option<Week>,
    /// Unix seconds when the break began, and the seconds since and until its end.
    pub started: f64,
    pub elapsed: f64,
    pub left: f64,
}

/// Neighbours differ in size, so a crowded floor reads as a crowd.
fn stagger(i: usize) -> f64 {
    [1.0, 0.72, 0.86][i % 3]
}

/// The floor's sprites grow with the words, not the screen's width, so they fit its gaps on any screen.
fn unit(width: f32) -> f64 {
    f64::from(scale(width)) * 14.4
}

/// New tricks and looks each break: the Mac's seed, milliseconds since 2001.
fn seed(started: f64) -> u64 {
    ((started - 978_307_200.0) * 1000.0) as i64 as u64
}

fn asleep(agent: &Agent) -> bool {
    agent.idle && !agent.done
}

/// "Rail on studio · waiting for you · Run the tests?"
fn tip(agent: &Agent) -> String {
    let name = if agent.label.is_empty() { agent.app.name() } else { &agent.label };
    let host = if agent.host.is_empty() { String::new() } else { format!(" on {}", agent.host) };
    let state = if agent.blocked {
        " · waiting for you"
    } else if agent.failed {
        " · failed"
    } else if agent.done {
        " · finished"
    } else if agent.idle {
        " · idle"
    } else {
        ""
    };
    let msg = if agent.msg.is_empty() { String::new() } else { format!(" · {}", agent.msg) };
    format!("{name}{host}{state}{msg}")
}

fn pet_tip(helpers: usize) -> String {
    match helpers {
        0 => "Codex pet".into(),
        1 => "Codex pet · 1 helper working".into(),
        n => format!("Codex pet · {n} helpers working"),
    }
}

/// A pose's row on the pet sheet, its frame when the pose picks one, and how fast it plays.
fn pet_state(action: Move, blocked: bool) -> (State, Option<usize>, f64) {
    match action {
        Move::Stand => (if blocked { State::Waiting } else { State::Idle }, None, 1.0),
        Move::Sleep => (State::Idle, Some(pet_sheet::ASLEEP), 1.0),
        Move::Sit => (State::Idle, Some(0), 1.0),
        Move::Ladder => (State::Turn, Some(pet_sheet::BACK), 1.0),
        Move::Walk { right, fast } => {
            (if right { State::WalkRight } else { State::WalkLeft }, None, if fast { 2.0 } else { 1.0 })
        }
        Move::Jump(q) => (State::Jump, Some(pet_sheet::leap(q)), 1.0),
        Move::Fly { up } => (State::Jump, Some(pet_sheet::flap(up)), 1.0),
        Move::Dance => (State::Happy, None, 1.0),
        Move::Dizzy => (State::Oops, None, 1.0),
        Move::Wave => (State::Waving, None, 1.0),
        Move::Type => (State::Running, None, 1.0), // the row where it sits at its laptop
        Move::Spin(q) => {
            let (state, frame) = pet_sheet::spin(q);
            (state, Some(frame), 1.0)
        }
    }
}

fn pet_frame(action: Move, t: f64, blocked: bool, still: bool) -> (State, usize) {
    let (state, frame, speed) = pet_state(action, blocked);
    (state, frame.unwrap_or_else(|| if still { 0 } else { pet_sheet::frame(state, t * speed) }))
}

/// How a crab holds itself `t` seconds in; `beat` is its own clock, for blinking.
fn crab(action: Move, t: f64, beat: f64, blocked: bool) -> Crab {
    let step = |speed: f64| (t.max(0.0) * speed) as usize % 4;
    let step = match action {
        Move::Walk { fast, .. } => step(if fast { 16.0 } else { 8.0 }),
        Move::Jump(_) => 1,
        Move::Dance | Move::Ladder => step(10.0),
        _ => 0,
    };
    let raise = match action {
        Move::Fly { up } => {
            if up {
                (65, 65)
            } else {
                (-15, -15)
            }
        }
        Move::Wave => (0, if (t * 6.0) as i64 % 2 == 0 { 65 } else { 48 }),
        // a claw up each step
        Move::Ladder => match step {
            1 => (40, 0),
            3 => (0, 40),
            _ => (20, 20),
        },
        _ => (0, 0),
    };
    let beat = beat % 1.0;
    let eyes = match action {
        Move::Sleep => Eyes::Sleepy,
        Move::Stand if !blocked && beat > 0.45 && beat < 0.6 => Eyes::Blink,
        _ => Eyes::Open,
    };
    Crab { step, eyes, raise }
}

/// Everyone swaps to the propeller cap to fly or spin down, and puts the prop away.
fn worn(outfit: Outfit, pose: &Pose) -> Outfit {
    let flies = pose.propeller || matches!(pose.action, Move::Fly { .. });
    if flies { Outfit { hat: Some(hats::Hat::Propeller), prop: None, ..outfit } } else { outfit }
}

/// Where a floating ring is at `t`, drifting round its spot.
fn drift(spot: Point, slot: usize, t: f64, ring: f64) -> Point {
    let (w, p) = (0.17 + (slot % 7) as f64 * 0.02, slot as f64 * 1.7);
    let reach = tricks::FLOAT_DRIFT * ring;
    (spot.0 + reach * (w * t * 2.0 + p).sin(), spot.1 + reach * (w * t * 1.3 + p * 1.7).sin())
}

/// Who is where, worked out anew for each redraw.
struct Cast {
    spots: Vec<Point>,
    crowd: Crowd,
    actors: Vec<Actor>,
}

impl Play<'_> {
    fn u(&self) -> f64 {
        f64::from(self.size.x) / 100.0
    }

    fn floor(&self) -> f64 {
        f64::from(self.size.y) - 1.2 * self.u()
    }

    fn cast(&self) -> Cast {
        let unit = unit(self.size.x);
        let words: Vec<Area> = self.perches.iter().map(|p| p.rect).collect();
        let spots = tricks::float_spots(self.size.x.into(), 5.0 * unit, &words, self.floor() - 8.0 * unit);
        let crowd = crowd(self.agents, LANES, spots.len(), self.helpers);
        let actors = self.actors(&crowd.shown.walkers);
        Cast { spots, crowd, actors }
    }

    /// Lanes 13% of the width apart, closer once more than 5 share the floor; the last stops short of the pet.
    fn lane(&self, lane: usize, of: usize) -> f64 {
        let step = (60.0 / of.saturating_sub(1).max(1) as f64).min(13.0) * lane as f64;
        if self.pet_on_right { 4.0 + step } else { 88.0 - step }
    }

    /// The pet first, then the walkers in their lanes on the side away from it. Idle and blocked ones stand still.
    fn actors(&self, walkers: &[Agent]) -> Vec<Actor> {
        let (u, unit) = (self.u(), unit(self.size.x));
        let feet = pet_sheet::foot_margin(State::Idle);
        let width = 7.0 * unit;
        let mut out = vec![Actor {
            kind: ActorKind::Pet,
            home: if self.pet_on_right { 82.0 } else { 18.0 } * u,
            span: -6.0 * u,
            width,
            height: width * 208.0 / 192.0,
            foot_margin: feet,
            delay: 4.8,
            phase: 0.0,
            still: self.still,
            idle: false,
        }];
        out.extend(walkers.iter().enumerate().map(|(lane, agent)| {
            let codex = agent.app == App::Codex;
            let width = if codex { 5.0 } else { 5.6 } * unit * stagger(lane);
            Actor {
                kind: if codex { ActorKind::Codex } else { ActorKind::Crab },
                home: self.lane(lane, walkers.len()) * u,
                span: 8.0 * u,
                width,
                height: if codex { width * 208.0 / 192.0 } else { width * 17.0 / 24.0 },
                foot_margin: if codex { feet } else { 1.0 / 17.0 }, // the crab's legs end 1/17 up
                delay: 0.0,
                phase: lane as f64 * 3.1,
                // a finished agent celebrates instead of sleeping
                still: self.still || asleep(agent) || agent.needs_you(),
                idle: asleep(agent),
            }
        }));
        out
    }

    fn poses(&self, actors: &[Actor]) -> Vec<Pose> {
        let stage =
            Stage { floor: self.floor(), width: self.size.x.into(), perches: self.perches, seed: seed(self.started) };
        // with animations off the sleepers are up at the end, without the getting up
        let (t, left) = match self.still {
            true => (0.0, if self.left > tricks::WAKE { f64::INFINITY } else { 0.0 }),
            false => (self.elapsed, self.left),
        };
        let mut poses = tricks::poses(actors, t, left, stage);
        let (pet, pose) = (&actors[0], &mut poses[0]);
        // it walks in from the rail's side and waves
        if !self.still && t < 3.2 {
            let enter = if self.pet_on_right { 104.0 } else { -4.0 } * self.u();
            pose.x = enter + (pet.home - enter) * t / 3.2;
            pose.action = Move::Walk { right: !self.pet_on_right, fast: false };
        } else if !self.still && t < 4.8 {
            pose.action = Move::Wave;
        }
        pose.over_control = tricks::over_control(pet, pose, self.perches);
        poses
    }

    fn outfit(&self, agent: &Agent, crowd: usize) -> Outfit {
        if !self.dressed {
            return Outfit::default();
        }
        Outfit::pick(asleep(agent), agent.done, crowd, self.week, hats::roll(&agent.id, seed(self.started)))
    }
}

/// A sprite's box on the screen, squashed at its feet and turned round its middle.
#[derive(Clone, Copy)]
struct Body {
    origin: Point,
    size: Point,
    squash: f64,
    turn: f64,
}

impl Body {
    fn new(a: &Actor, p: &Pose, margin: f64) -> Self {
        let top = p.feet + margin * a.height - a.height;
        Self { origin: (p.x - a.width / 2.0, top), size: (a.width, a.height), squash: p.squash, turn: p.turn }
    }

    fn at(&self, x: f64, y: f64) -> Pos2 {
        let (w, h) = self.size;
        let x = (x - w / 2.0) * (1.0 + self.squash);
        let y = h - (h - y) * (1.0 - self.squash) - h / 2.0;
        let (sin, cos) = self.turn.sin_cos();
        let (x, y) = (x * cos - y * sin, x * sin + y * cos);
        pos2((self.origin.0 + w / 2.0 + x) as f32, (self.origin.1 + h / 2.0 + y) as f32)
    }

    fn rect(&self) -> Rect {
        let min = pos2(self.origin.0 as f32, self.origin.1 as f32);
        Rect::from_min_size(min, vec2(self.size.0 as f32, self.size.1 as f32))
    }

    /// Lays a picture over `area`, in the box's own points.
    fn paint(&self, painter: &Painter, picture: &TextureHandle, uv: Rect, area: Rect, opacity: f64) {
        let mut mesh = Mesh::with_texture(picture.id());
        let tint = Color32::from_white_alpha((opacity * 255.0).round() as u8);
        let corners = [
            (area.left_top(), uv.left_top()),
            (area.right_top(), uv.right_top()),
            (area.right_bottom(), uv.right_bottom()),
            (area.left_bottom(), uv.left_bottom()),
        ];
        for (corner, uv) in corners {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: self.at(corner.x.into(), corner.y.into()),
                uv,
                color: tint,
            });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(Shape::mesh(mesh));
    }
}

const WHOLE: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));

/// The pictures the break screen has needed so far.
#[derive(Default)]
pub struct Art {
    crabs: HashMap<Crab, TextureHandle>,
    pieces: HashMap<Piece, TextureHandle>,
    outfits: HashMap<Outfit, TextureHandle>,
    symbols: HashMap<Symbol, TextureHandle>,
    marks: Option<Marks>,
}

impl Art {
    fn crab(&mut self, ctx: &egui::Context, crab: Crab) -> &TextureHandle {
        let load = || ctx.load_texture("break crab", crab.image(8), TextureOptions::LINEAR);
        self.crabs.entry(crab).or_insert_with(load)
    }

    fn piece(&mut self, ctx: &egui::Context, piece: Piece) -> &TextureHandle {
        let load = || ctx.load_texture("break hat", hats::crab_image(piece), TextureOptions::NEAREST);
        self.pieces.entry(piece).or_insert_with(load)
    }

    fn outfit(&mut self, ctx: &egui::Context, outfit: Outfit) -> &TextureHandle {
        let load = || ctx.load_texture("break outfit", hats::pet_image(outfit), TextureOptions::NEAREST);
        self.outfits.entry(outfit).or_insert_with(load)
    }

    /// A symbol `size` points across, in one colour.
    pub fn symbol(&mut self, painter: &Painter, symbol: Symbol, center: Pos2, size: f32, ink: Color32) {
        let load = || painter.ctx().load_texture("break symbol", symbol.image(96), TextureOptions::LINEAR);
        let picture = self.symbols.entry(symbol).or_insert_with(load);
        painter.image(picture.id(), Rect::from_center_size(center, Vec2::splat(size)), WHOLE, ink);
    }

    fn mark(&mut self, painter: &Painter, app: App, center: Pos2, size: f32) {
        let marks = self.marks.get_or_insert_with(|| Marks::load(painter.ctx()));
        marks.paint(painter, provider(app), None, center, size, Color32::WHITE);
    }

    fn badge(&mut self, painter: &Painter, center: Pos2, size: f32, failed: bool) {
        painter.circle_filled(center, size / 2.0, if failed { FAILED } else { WAITING });
        self.symbol(painter, Symbol::Alert, center, size * 0.8, Color32::WHITE);
    }
}

fn provider(app: App) -> ProviderId {
    match app {
        App::Claude => ProviderId::Claude,
        App::Codex => ProviderId::Codex,
        App::Antigravity => ProviderId::Antigravity,
        App::Grok => ProviderId::Grok,
    }
}

/// Everyone on the floor and in the air. A name shows under the pointer, except over a button or the idea, where the
/// pointer is the button's.
pub fn paint(ui: &mut Ui, art: &mut Art, play: &Play) {
    let cast = play.cast();
    let poses = play.poses(&cast.actors);
    let t = if play.still { 0.0 } else { play.elapsed };
    let ring = 5.0 * unit(play.size.x);
    let floaters = &cast.crowd.shown.floaters;
    let moves = |a: &Agent| !a.needs_you() && !a.idle && !play.still;

    for (slot, agent) in floaters.iter().enumerate().filter(|(_, a)| !moves(a)) {
        floater(ui, art, play, agent, slot, cast.spots[slot]);
    }
    if cast.crowd.more > 0 {
        // with no spot left on a very short screen, the top-right corner
        let corner = (f64::from(play.size.x) - ring, ring);
        more(ui, play, cast.crowd.more, cast.spots.last().copied().unwrap_or(corner));
    }
    ladders(ui.painter(), &cast.actors, &poses);
    pet(ui, art, play, &cast.actors[0], &poses[0], t);
    let walkers = &cast.crowd.shown.walkers;
    let mut order: Vec<usize> = (0..walkers.len()).collect();
    order.sort_by(|a, b| stagger(*a).total_cmp(&stagger(*b))); // the bigger ones in front
    for i in order {
        let outfit = play.outfit(&walkers[i], walkers.len());
        walker(ui, art, play, &walkers[i], &cast.actors[i + 1], &poses[i + 1], t, outfit);
    }
    let clear: Vec<Area> = play.perches.iter().map(|p| p.rect).collect();
    for (i, (a, p)) in cast.actors.iter().zip(&poses).enumerate().skip(1) {
        for z in tricks::snores(a, p, i, t, &clear) {
            let ink = Color32::from_gray(219).gamma_multiply(z.opacity as f32);
            art.symbol(ui.painter(), Symbol::Snore, pos2(z.x as f32, z.y as f32), z.size as f32, ink);
        }
    }
    for (slot, agent) in floaters.iter().enumerate().filter(|(_, a)| moves(a)) {
        floater(ui, art, play, agent, slot, drift(cast.spots[slot], slot, t, ring));
    }
    for (slot, &spot) in cast.spots.iter().enumerate().skip(floaters.len()).take(cast.crowd.helpers) {
        helper(ui, if play.still { spot } else { drift(spot, slot, t, ring) }, slot, t, play);
    }
}

fn ladders(painter: &Painter, actors: &[Actor], poses: &[Pose]) {
    for (a, p) in actors.iter().zip(poses) {
        let crab = a.kind == ActorKind::Crab;
        if p.rope.len() > 1 {
            let width = if crab { 1.5 / 24.0 } else { 0.035 } * a.width;
            let points = p.rope.iter().map(|p| pos2(p.0 as f32, p.1 as f32)).collect();
            painter.add(Shape::line(points, Stroke::new(width as f32, ROPE)));
        }
        if let Some(ladder) = p.ladder.filter(|l| l.height > 0.0) {
            for bar in rungs(a, ladder) {
                let min = pos2(bar.x as f32, bar.y as f32);
                let bar = Rect::from_min_size(min, vec2(bar.width as f32, bar.height as f32));
                painter.rect_filled(bar, 0.0, LADDER);
            }
        }
    }
}

/// A ladder's rails and rungs, on the crab's grid for a crab and finer for a Codex pet.
fn rungs(a: &Actor, r: Area) -> Vec<Area> {
    let crab = a.kind == ActorKind::Crab;
    let rail = if crab { 1.5 / 24.0 } else { 0.05 } * a.width;
    let rung = if crab { rail } else { 0.025 * a.height };
    let mut bars = vec![Area::new(r.x, r.y, rail, r.height), Area::new(r.right() - rail, r.y, rail, r.height)];
    let pitch = tricks::rung_pitch(a);
    let mut y = r.bottom() - pitch / 2.0; // from the floor up, so rungs stay put as it's propped up
    while y - rung >= r.y {
        bars.push(Area::new(r.x, y - rung, r.width, rung));
        y -= pitch;
    }
    bars
}

fn hint(ui: &Ui, area: Rect, id: impl std::hash::Hash + std::fmt::Debug, tip: impl FnOnce() -> String) {
    let response = ui.interact(area, ui.scope_id().with(id), Sense::hover());
    if response.hovered() {
        response.on_hover_text(tip());
    }
}

/// The pet's picture for a pose, dressed.
fn pet_sprite(ui: &Ui, art: &mut Art, body: &Body, (state, frame): (State, usize), outfit: Outfit, opacity: f64) {
    let sheet = pet_sheet::texture(ui.ctx());
    let area = Rect::from_min_size(Pos2::ZERO, vec2(body.size.0 as f32, body.size.1 as f32));
    body.paint(ui.painter(), &sheet, pet_sheet::uv(state, frame), area, opacity);
    if outfit != Outfit::default() {
        let place = hats::on_pet(body.size.0, pet_sheet::head_offset(state, frame));
        body.paint(ui.painter(), art.outfit(ui.ctx(), outfit), WHOLE, place, opacity);
    }
}

fn pet(ui: &Ui, art: &mut Art, play: &Play, a: &Actor, p: &Pose, t: f64) {
    let sprite = pet_frame(p.action, t, false, play.still);
    let body = Body::new(a, p, pet_sheet::foot_margin(sprite.0));
    let outfit = if play.dressed { worn(Outfit::pet(play.week), p) } else { Outfit::default() };
    pet_sprite(ui, art, &body, sprite, outfit, 1.0);
    if !p.over_control {
        hint(ui, body.rect(), "pet", || pet_tip(play.helpers));
    }
}

#[expect(clippy::too_many_arguments)]
fn walker(ui: &mut Ui, art: &mut Art, play: &Play, agent: &Agent, a: &Actor, p: &Pose, t: f64, outfit: Outfit) {
    let codex = a.kind == ActorKind::Codex;
    let own = t + a.phase;
    let sprite = pet_frame(p.action, own, agent.needs_you(), play.still);
    let margin = if codex { pet_sheet::foot_margin(sprite.0) } else { a.foot_margin };
    let body = Body::new(a, p, margin);
    let outfit = if play.dressed { worn(outfit, p) } else { outfit };
    let opacity = if asleep(agent) { tricks::sleeper_opacity(a, p) } else { 1.0 };

    // whatever is below the floor is hidden: a peek, a seated sprite's legs
    let clip = ui.clip_rect();
    ui.set_clip_rect(clip.intersect(shown(a, p, margin, &body)));
    if codex {
        pet_sprite(ui, art, &body, sprite, outfit, opacity);
    } else {
        let look = crab(p.action, t, own, agent.needs_you());
        let u = a.width / GRID.0;
        let min = pos2((-ROOM * u) as f32, (-ROOM * u) as f32);
        let size = vec2(((GRID.0 + 2.0 * ROOM) * u) as f32, ((GRID.1 + 2.0 * ROOM) * u) as f32);
        body.paint(ui.painter(), art.crab(ui.ctx(), look), WHOLE, Rect::from_min_size(min, size), opacity);
        let (bob, swing) = Crab::sway(look.step);
        let hand = (22.5, 7.5 + bob - swing - f64::from(look.raise.1) / 10.0);
        for (piece, place) in hats::on_crab(outfit, a.width, 1.0 + bob, hand) {
            body.paint(ui.painter(), art.piece(ui.ctx(), piece), WHOLE, place, opacity);
        }
    }
    if agent.needs_you() {
        let u = play.u();
        let (x, y) = if codex { (0.2 * u, 0.2 * u) } else { (0.4 * u, -0.6 * u) };
        let size = 1.3 * u;
        let center = body.at(a.width + x - size / 2.0, y + size / 2.0);
        art.badge(ui.painter(), center, size as f32, agent.failed);
    }
    ui.set_clip_rect(clip);
    if !p.over_control {
        hint(ui, body.rect(), &agent.id, || tip(agent));
    }
}

/// What of a walker isn't under the floor. The hat above and the prop beside it stay.
fn shown(a: &Actor, p: &Pose, margin: f64, body: &Body) -> Rect {
    let below = if p.sunk > 0.0 { (a.height * (1.0 - margin) - p.sunk).max(0.0) } else { a.height };
    let top = body.origin.1;
    Rect::from_min_max(
        pos2((p.x - a.width) as f32, (top - a.height) as f32),
        pos2((p.x + a.width) as f32, (top + below) as f32),
    )
}

/// A ring `size` across at `center` overlaps a button or words.
fn over_words(play: &Play, center: Point, size: f64) -> bool {
    let half = size / 2.0;
    let area = Area::new(center.0 - half, center.1 - half, size, size);
    play.perches.iter().any(|p| p.rect.intersects(&area))
}

fn disc(painter: &Painter, center: Pos2, size: f32, edge: Color32, width: f32) {
    // epaint strokes a circle outside its radius
    painter.circle(center, size / 2.0 - width, RING, Stroke::new(width, edge));
}

fn floater(ui: &mut Ui, art: &mut Art, play: &Play, agent: &Agent, slot: usize, at: Point) {
    let unit = unit(play.size.x);
    let size = 5.0 * unit * stagger(slot); // never more than the spot allows
    let (center, d) = (pos2(at.0 as f32, at.1 as f32), size as f32);
    let area = Rect::from_center_size(center, Vec2::splat(d));
    let opacity = ui.opacity();
    if agent.idle {
        ui.multiply_opacity(0.45);
    }
    let shadow = egui::epaint::Shadow {
        offset: [0, (0.25 * unit).round() as i8],
        blur: (1.2 * unit).round() as u8,
        spread: 0,
        color: Color32::from_black_alpha(153),
    };
    ui.painter().add(shadow.as_shape(area, (d / 2.0).min(255.0) as u8));
    let accent = Palette::of(crate::dock::Look::Classic, true).accent(provider(agent.app), 0);
    disc(ui.painter(), center, d, accent, (0.22 * unit) as f32);
    art.mark(ui.painter(), agent.app, center, d * 0.46);
    if agent.needs_you() {
        let badge = (1.3 * unit) as f32;
        art.badge(ui.painter(), area.right_top() + vec2(-badge, badge) / 2.0, badge, agent.failed);
    }
    ui.set_opacity(opacity);
    if !over_words(play, at, size) {
        hint(ui, area, &agent.id, || tip(agent));
    }
}

fn helper(ui: &Ui, at: Point, slot: usize, t: f64, play: &Play) {
    let width = 0.88 * 5.0 * unit(play.size.x);
    let size = (width, width * 208.0 / 192.0);
    let body = Body { origin: (at.0 - size.0 / 2.0, at.1 - size.1 / 2.0), size, squash: 0.0, turn: 0.0 };
    let frame = if play.still { 0 } else { pet_sheet::frame(State::Running, t + slot as f64 * 0.3) };
    let area = Rect::from_min_size(Pos2::ZERO, vec2(size.0 as f32, size.1 as f32));
    body.paint(ui.painter(), &pet_sheet::texture(ui.ctx()), pet_sheet::uv(State::Running, frame), area, 1.0);
    if !over_words(play, at, width) {
        hint(ui, body.rect(), ("helper", slot), || "Codex helper".into());
    }
}

/// The last spot when even the rings run out: how many agents and helpers aren't on screen.
fn more(ui: &Ui, play: &Play, count: usize, at: Point) {
    let unit = unit(play.size.x);
    let (center, size) = (pos2(at.0 as f32, at.1 as f32), 5.0 * unit);
    disc(ui.painter(), center, size as f32, Color32::from_white_alpha(77), (0.22 * unit) as f32);
    let font = fonts::medium(ui.ctx(), size as f32 * 0.3);
    ui.painter().text(center, Align2::CENTER_CENTER, format!("+{count}"), font, Color32::from_gray(204));
    if !over_words(play, at, size) {
        hint(ui, Rect::from_center_size(center, Vec2::splat(size as f32)), "more", || {
            format!("{count} more not shown")
        });
    }
}

#[cfg(test)]
#[path = "floor_tests.rs"]
mod tests;
