//! What the break screen's pets and crabs do between strolls, as a pure function of time: no state, so every redraw
//! agrees. The numbers are the Mac's (`Sources/Pulse/BreakTricks.swift`).

use std::f64::consts::PI;
use std::ops::RangeInclusive;

pub type Point = (f64, f64);

/// A box in the break screen's points, y down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Area {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self { x, y, width, height }
    }
    pub fn right(&self) -> f64 {
        self.x + self.width
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }
    pub fn mid_x(&self) -> f64 {
        self.x + self.width / 2.0
    }
    /// Boxes that only touch don't intersect.
    pub fn intersects(&self, o: &Area) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    fn around(center: Point, half: f64) -> Self {
        Self::new(center.0 - half, center.1 - half, 2.0 * half, 2.0 * half)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerchKind {
    Button,
    IdeaRow,
    Text,
}

/// Something on the break screen the sprites care about: a button to stand on, the idea's sentence to climb onto, or
/// other words to keep clear of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Perch {
    pub kind: PerchKind,
    pub rect: Area,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Trick {
    Hop,
    Flip,
    Spin,
    Dance,
    Oops,
    Scuttle,
    Peek,
    Leapfrog,
    Perch,
    Climb,
    Bounce,
    Fly,
    Moonwalk,
    Type,
    Wave,
    Ladder,
    Helicopter,
    Rappel,
}

impl Trick {
    fn uses_perch(self) -> bool {
        matches!(self, Self::Perch | Self::Climb | Self::Ladder)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorKind {
    Pet,
    Crab,
    Codex,
}

/// One sprite on the floor. It strolls from `home` by `span` (negative is leftward) and back. `foot_margin` is the
/// share of `height` below its feet in its artwork.
#[derive(Clone, Debug, PartialEq)]
pub struct Actor {
    pub kind: ActorKind,
    pub home: f64,
    pub span: f64,
    pub width: f64,
    pub height: f64,
    pub foot_margin: f64,
    /// Seconds before its first stroll (the pet walks in and waves first).
    pub delay: f64,
    /// Seconds its cycle runs ahead of the others.
    pub phase: f64,
    /// Idle, blocked or animations off: it stays where it is.
    pub still: bool,
    /// With nothing to do it sleeps sitting, and gets up as the break ends.
    pub idle: bool,
}

impl Actor {
    pub fn tricks(&self) -> &'static [Trick] {
        use Trick::*;
        match self.kind {
            ActorKind::Pet => &[Hop, Flip, Spin, Dance, Oops, Bounce, Fly, Moonwalk, Type, Helicopter, Rappel],
            ActorKind::Crab => &[Hop, Flip, Scuttle, Peek, Leapfrog, Bounce, Fly, Wave, Helicopter, Rappel],
            ActorKind::Codex => &[Hop, Flip, Spin, Dance, Bounce, Fly, Moonwalk, Type, Helicopter, Rappel],
        }
    }

    /// The small ones it does back home before it rests.
    pub fn flourishes(&self) -> &'static [Trick] {
        use Trick::*;
        match self.kind {
            ActorKind::Pet => &[Wave, Hop, Dance, Type],
            ActorKind::Crab => &[Wave, Hop, Peek],
            ActorKind::Codex => &[Hop, Wave, Type, Spin],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Move {
    Stand,
    Walk {
        right: bool,
        fast: bool,
    },
    Dance,
    Dizzy,
    Wave,
    Type,
    Sleep,
    /// Seated like `Sleep`, but awake and about to get up.
    Sit,
    Ladder,
    /// 0 to 1 through the leap: crouch, rise, top, fall, land.
    Jump(f64),
    /// Wings (the arms) up or down.
    Fly {
        up: bool,
    },
    /// 0 to 1 through the turn-around.
    Spin(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub x: f64,
    /// Where its feet are; on a perch, the perch's top edge.
    pub feet: f64,
    pub action: Move,
    /// Radians, a flip's rotation or a glide's lean.
    pub turn: f64,
    /// Points of it below the floor, hidden.
    pub sunk: f64,
    /// A bounce's give at the floor: 0.2 is a fifth shorter and that much wider.
    pub squash: f64,
    pub ladder: Option<Area>,
    /// A rope down from the top of the screen, top first.
    pub rope: Vec<Point>,
    /// Held up by its propeller cap without flapping.
    pub propeller: bool,
    /// Drawn over a button or the idea row: it must let clicks through.
    pub over_control: bool,
}

impl Pose {
    pub fn at(x: f64, feet: f64) -> Self {
        Self {
            x,
            feet,
            action: Move::Stand,
            turn: 0.0,
            sunk: 0.0,
            squash: 0.0,
            ladder: None,
            rope: Vec::new(),
            propeller: false,
            over_control: false,
        }
    }
    fn doing(x: f64, feet: f64, action: Move) -> Self {
        Self { action, ..Self::at(x, feet) }
    }
    fn walking(x: f64, feet: f64, right: bool, fast: bool) -> Self {
        Self::doing(x, feet, Move::Walk { right, fast })
    }
}

pub const CYCLE: f64 = 12.0;
/// Actors sharing a button take turns this long: exactly one of each one's cycles fits inside its turn.
pub const TURN: f64 = 2.0 * CYCLE;
/// Seconds before the break ends that the sleepers wake.
pub const WAKE: f64 = 4.0;
/// How far a flight's hover sways up and down, as a share of the sprite's height.
const SWAY: f64 = 0.08;
/// How far a floating ring drifts each way, as a share of its diameter.
pub const FLOAT_DRIFT: f64 = 0.15;

pub struct SplitMix(pub u64);

impl SplitMix {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Swift's `Int.random(in: 0..<bound)`, so both apps draw the same order from one seed.
    fn below(&mut self, bound: u64) -> u64 {
        let mut wide = u128::from(self.next()) * u128::from(bound);
        if (wide as u64) < bound {
            let least = bound.wrapping_neg() % bound;
            while (wide as u64) < least {
                wide = u128::from(self.next()) * u128::from(bound);
            }
        }
        (wide >> 64) as u64
    }
}

/// Swift's `shuffled(using:)`.
fn shuffled<T: Copy>(items: &[T], seed: u64) -> Vec<T> {
    let mut rng = SplitMix(seed);
    let mut out = items.to_vec();
    for i in 0..out.len().saturating_sub(1) {
        let j = i + rng.below((out.len() - i) as u64) as usize;
        out.swap(i, j);
    }
    out
}

/// A seeded order of `tricks`, rotated by one each round, so the same trick never comes twice in a row.
fn pick(tricks: &[Trick], index: usize, cycle: i64, seed: u64) -> Option<Trick> {
    if cycle < 0 || tricks.is_empty() {
        return None;
    }
    let order = shuffled(tricks, seed.wrapping_add((index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)));
    let (c, n) = (cycle as usize, order.len());
    Some(order[(c + c / n) % n])
}

/// An actor's button and its place in the line of `count` actors who take turns on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub button: Area,
    pub place: usize,
    pub count: usize,
}

/// What an actor does in a cycle: on its turn at its button a jump up on it, a ladder up it, or a climb on to the idea,
/// in that order turn by turn; otherwise its next trick.
fn trick(a: &Actor, index: usize, cycle: i64, seed: u64, turn: Option<Turn>, row: bool) -> Option<Trick> {
    if let Some(turn) = turn {
        let start = a.delay - a.phase + cycle as f64 * CYCLE;
        let n = (start / TURN).floor();
        if start - n * TURN < CYCLE && (n as i64).rem_euclid(turn.count as i64) == turn.place as i64 {
            let round = (n / turn.count as f64).floor() as i64;
            let last = if row { Trick::Climb } else { Trick::Ladder };
            return Some([Trick::Perch, Trick::Ladder, last][round.rem_euclid(3) as usize]);
        }
    }
    pick(a.tricks(), index, cycle, seed)
}

/// The share of its height a seated sprite sinks below the floor: its legs.
fn sit_drop(kind: ActorKind) -> f64 {
    if kind == ActorKind::Crab { 2.921 / 17.0 } else { 16.0 / 208.0 }
}

/// The screen the actors play on.
#[derive(Clone, Copy)]
pub struct Stage<'a> {
    pub floor: f64,
    pub width: f64,
    pub perches: &'a [Perch],
    pub seed: u64,
}

/// Every actor's pose at `t` seconds into the break, `left` seconds before it ends.
pub fn poses(actors: &[Actor], t: f64, left: f64, stage: Stage) -> Vec<Pose> {
    let turns = turns(actors, stage.perches, 0.28 * stage.width);
    let words = obstacles(stage.perches);
    actors
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let footing = turns[i].and_then(|t| footing(&t.button, a, &words, a.home));
            let neighbor = actors.get(i + 1).filter(|n| n.still && n.kind != ActorKind::Pet);
            let mut pose = pose(a, i, t, left, stage, turns[i], footing, neighbor, &words);
            // never past a screen edge, a flip's turned box included
            let half = (a.width * pose.turn.cos().abs() + a.height * pose.turn.sin().abs()) / 2.0;
            let x = pose.x.max(half).min(stage.width - half);
            for p in &mut pose.rope {
                p.0 += x - pose.x;
            }
            pose.x = x;
            pose.over_control = over_control(a, &pose, stage.perches);
            pose
        })
        .collect()
}

/// True when the sprite's artwork overlaps a button or the idea, so it must let clicks through.
pub fn over_control(a: &Actor, p: &Pose, perches: &[Perch]) -> bool {
    let sprite = sprite_rect(a, p);
    perches.iter().any(|perch| perch.rect.intersects(&sprite))
}

#[expect(clippy::too_many_arguments, reason = "one call, from `poses`")]
fn pose(
    a: &Actor,
    index: usize,
    t: f64,
    left: f64,
    stage: Stage,
    turn: Option<Turn>,
    footing: Option<RangeInclusive<f64>>,
    neighbor: Option<&Actor>,
    words: &[Area],
) -> Pose {
    let ground = stage.floor - a.foot_margin * a.height;
    if a.idle {
        return sleeper_pose(a, index, t, left, ground);
    }
    if a.still || t < a.delay {
        return Pose::at(a.home, ground);
    }
    let local = t - a.delay + a.phase;
    let c = (local / CYCLE) as i64;
    let k = local - c as f64 * CYCLE;
    let row = stage.perches.iter().find(|p| p.kind == PerchKind::IdeaRow).map(|p| p.rect);
    let mut act = trick(a, index, c, stage.seed, turn, row.is_some());
    if act == Some(Trick::Leapfrog) && neighbor.is_none() {
        act = None;
    }
    if let (Some(act), Some(turn)) = (act, turn)
        && act.uses_perch()
    {
        let way = Way {
            ground,
            speed: 0.08 * stage.width,
            button: turn.button,
            row: row.filter(|_| act == Trick::Climb),
            footing,
            clear: words,
            screen: stage.width,
        };
        return if act == Trick::Ladder { ladder_pose(a, k, &way) } else { perch_pose(a, k, &way) };
    }
    stroll_pose(a, k, ground, act, pick(a.flourishes(), index, c, !stage.seed), neighbor)
}

/// Where the sprite is drawn: its artwork's box, feet `foot_margin` above its bottom.
pub fn sprite_rect(a: &Actor, p: &Pose) -> Area {
    Area::new(p.x - a.width / 2.0, p.feet + a.foot_margin * a.height - a.height, a.width, a.height)
}

/// An idle actor at home: asleep sitting, its legs below the floor, until `WAKE` seconds before the break ends; then
/// its eyes open, it gets up with a stretch, and stands ready for work.
fn sleeper_pose(a: &Actor, index: usize, t: f64, left: f64, ground: f64) -> Pose {
    let drop = sit_drop(a.kind) * a.height;
    let awake = WAKE - left;
    let mut p = Pose { sunk: drop, ..Pose::doing(a.home, ground + drop, Move::Sleep) };
    if awake < 0.0 {
        p.squash = 0.025 * (t * 2.0 * PI / 3.6 + index as f64 * 0.9).sin(); // a breath every 3.6 s
    } else if awake < 0.7 {
        p.action = Move::Sit;
    } else if let Some(q) = progress(awake, 0.7, 1.0) {
        p.sunk = drop * (1.0 - smooth(q));
        p.feet = ground + p.sunk;
        p.action = Move::Stand;
        p.squash = -0.07 * (PI * q).sin();
    } else {
        p = Pose::at(a.home, ground);
    }
    p
}

/// How solid a sleeper is drawn: dimmed asleep and seated, brightening as it gets up, full once it stands.
pub fn sleeper_opacity(a: &Actor, p: &Pose) -> f64 {
    if matches!(p.action, Move::Sleep | Move::Sit) {
        return 0.45;
    }
    0.45 + 0.55 * (1.0 - p.sunk / (sit_drop(a.kind) * a.height)).max(0.0)
}

/// The top of its head (the crab's body), lowered by a seat and a squash.
fn head_top(a: &Actor, p: &Pose) -> f64 {
    let r = sprite_rect(a, p);
    let inset = if a.kind == ActorKind::Crab { 1.0 / 17.0 } else { 30.0 / 208.0 };
    r.bottom() - r.height * (1.0 - inset) * (1.0 - p.squash)
}

/// The room kept for a hat.
fn hat_room(a: &Actor, p: &Pose) -> Area {
    let tall = hat_height(a);
    Area::new(p.x - 0.4 * a.width, head_top(a, p) - tall, 0.8 * a.width, tall)
}

fn hat_height(a: &Actor) -> f64 {
    if a.kind == ActorKind::Crab { 9.0 / 24.0 * a.width } else { 0.3 * a.height }
}

/// The highest its feet go: its head and a hat 6 points under the top of the screen.
fn ceiling(a: &Actor) -> f64 {
    (1.0 - a.foot_margin) * a.height + hat_height(a) + 6.0
}

/// One of the Zs over a sleeper: its middle, its size (the letter's point size) and how solid it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snore {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub opacity: f64,
}

/// Three Zs at a time, each coming off the side of the head past the hat's room, rising, growing and fading over 3 s.
/// They rise no higher than 3 points under whatever of `clear` is above.
pub fn snores(a: &Actor, p: &Pose, index: usize, t: f64, clear: &[Area]) -> Vec<Snore> {
    if p.action != Move::Sleep {
        return Vec::new();
    }
    let (hat, life) = (hat_room(a, p), 3.0);
    let (small, grow) = (0.14 * a.height, 0.1 * a.height);
    let lo = hat.right();
    let hi = lo + 0.3 * a.width + 0.8 * (small + grow);
    let roof = clear
        .iter()
        .filter(|c| c.x < hi && c.right() > lo && c.bottom() <= hat.bottom())
        .map(Area::bottom)
        .reduce(f64::max)
        .unwrap_or(0.0);
    let from = hat.bottom() - 0.1 * a.height;
    let rise = (0.45 * a.height).min(from - roof - 3.0 - small - grow / 2.0).max(0.0);
    (0..3)
        .map(|n| {
            let age = ((t + index as f64 * 0.77 + f64::from(n) * life / 3.0) / life) % 1.0;
            let size = small + grow * age;
            Snore {
                x: lo + 0.4 * size + 0.25 * a.width * age + 0.04 * a.width * (age * 3.0 * PI).sin(),
                y: from - rise * age,
                size,
                opacity: 0.8 * (age / 0.15).min(1.0) * ((1.0 - age) / 0.4).min(1.0),
            }
        })
        .collect()
}

/// 0–3 s out by `span`, 3–5 s the trick, 5–8 s back, 8.2–10.2 s a flourish at home, then standing until the cycle ends.
/// A bounce hops out and back; a fly, a helicopter and a rappel take the whole trip up to the top of the screen, or
/// flutter at the far end where the screen is too short.
fn stroll_pose(
    a: &Actor,
    k: f64,
    ground: f64,
    trick: Option<Trick>,
    flourish: Option<Trick>,
    neighbor: Option<&Actor>,
) -> Pose {
    let (far, out) = (a.home + a.span, a.span >= 0.0);
    if k < 8.0
        && let Some(lift) = flight_lift(a, ground)
    {
        match trick {
            Some(Trick::Fly) => return flight_pose(a, k, ground, lift),
            Some(Trick::Helicopter) => return helicopter_pose(a, k, ground, lift),
            Some(Trick::Rappel) => return rappel_pose(a, k, ground, lift),
            _ => {}
        }
    }
    let hops = trick == Some(Trick::Bounce);
    if k < 3.0 {
        return travel(a, a.home, far, k / 3.0, ground, hops);
    }
    if (5.0..8.0).contains(&k) {
        return travel(a, far, a.home, (k - 5.0) / 3.0, ground, hops);
    }
    if k >= 8.0 {
        let j = k - 8.2;
        return slot_pose(a, j, a.home, !out, ground, flourish.filter(|_| (0.0..2.0).contains(&j)), None);
    }
    slot_pose(a, k - 3.0, far, out, ground, trick, neighbor)
}

/// A trick in a 2-second slot at `x`, `j` seconds in. `out`: the way it walked there, for a flip's turn.
fn slot_pose(
    a: &Actor,
    j: f64,
    x: f64,
    out: bool,
    ground: f64,
    trick: Option<Trick>,
    neighbor: Option<&Actor>,
) -> Pose {
    let mut p = Pose::at(x, ground);
    let Some(trick) = trick else { return p };
    match trick {
        Trick::Perch | Trick::Climb | Trick::Ladder => {}
        Trick::Fly | Trick::Helicopter | Trick::Rappel => {
            if let Some(q) = progress(j, 0.1, 1.8) {
                p.feet = ground - 0.9 * a.height * (1.6 * (PI * q).sin()).min(1.0);
                p.action = Move::Fly { up: beat(j, 8.0) };
            }
        }
        Trick::Hop => {
            if let Some(q) = progress(j, 0.5, 0.8) {
                p.feet = arc(ground, ground, q, 1.4 * a.height);
                p.action = Move::Jump(q);
            }
        }
        Trick::Flip | Trick::Oops => {
            if let Some(q) = progress(j, 0.2, 1.1) {
                p.feet = arc(ground, ground, q, 2.4 * a.height);
                p.turn = if out { -1.0 } else { 1.0 } * 2.0 * PI * smooth(q);
                p.action = Move::Jump(q);
            } else if trick == Trick::Oops && j >= 1.3 {
                p.action = Move::Dizzy;
            }
        }
        Trick::Spin => {
            if let Some(q) = progress(j, 0.3, 1.12) {
                p.action = Move::Spin(q);
            }
        }
        Trick::Dance => p.action = Move::Dance,
        Trick::Scuttle => {
            // a fast dash back and forth around the far end
            let around = j / 2.0 * 2.0 * PI * 2.0;
            p.x = x + 0.5 * a.span.abs() * around.sin();
            p.action = Move::Walk { right: around.cos() > 0.0, fast: true };
        }
        Trick::Peek => {
            // sinks below the floor, waits, pops back up
            let down = a.height * (1.0 - a.foot_margin);
            if let Some(q) = progress(j, 0.2, 0.5) {
                p.sunk = down * smooth(q);
            } else if (0.7..1.3).contains(&j) {
                p.sunk = down;
            } else if let Some(q) = progress(j, 1.3, 0.3) {
                p.sunk = down * (1.0 - smooth(q));
            }
            p.feet = ground + p.sunk;
        }
        Trick::Leapfrog => {
            // over the still neighbour, a moment past it, and back
            let Some(n) = neighbor else { return p };
            let side = if n.home >= x { 1.0 } else { -1.0 };
            let past = n.home + side * (n.width / 2.0 + a.width * 0.7);
            let apex = n.height + 0.3 * a.height;
            if let Some(q) = progress(j, 0.1, 0.7) {
                p.x = x + (past - x) * q;
                p.feet = arc(ground, ground, q, apex);
                p.action = Move::Jump(q);
            } else if (0.8..1.1).contains(&j) {
                p.x = past;
            } else if let Some(q) = progress(j, 1.1, 0.7) {
                p.x = past + (x - past) * q;
                p.feet = arc(ground, ground, q, apex);
                p.action = Move::Jump(q);
            }
        }
        Trick::Bounce => {
            // three bounces on the spot, each lower and quicker than the last
            for (from, length, apex) in [(0.1, 0.7, 1.8), (0.8, 0.55, 1.0), (1.35, 0.4, 0.5)] {
                if let Some(q) = progress(j, from, length) {
                    bounce(&mut p, q, apex * a.height, ground);
                }
            }
        }
        Trick::Moonwalk => {
            // glides on outward while facing home, then walks back
            let d = if out { 0.5 } else { -0.5 } * a.span.abs();
            if let Some(q) = progress(j, 0.1, 1.2) {
                p.x = x + d * q;
                p.action = Move::Walk { right: !out, fast: false };
            } else if let Some(q) = progress(j, 1.3, 0.6) {
                p.x = x + d * (1.0 - q);
                p.action = Move::Walk { right: !out, fast: true };
            }
        }
        Trick::Type => {
            if progress(j, 0.1, 1.8).is_some() {
                p.action = Move::Type;
            }
        }
        Trick::Wave => {
            if progress(j, 0.2, 1.6).is_some() {
                p.action = Move::Wave;
            }
        }
    }
    p
}

/// Walking from `x0` to `x1` at `q` 0 to 1, or with `hops` bouncing there in four hops.
fn travel(a: &Actor, x0: f64, x1: f64, q: f64, ground: f64, hops: bool) -> Pose {
    let mut p = Pose::walking(x0 + (x1 - x0) * q, ground, x1 >= x0, false);
    if hops {
        bounce(&mut p, (q * 4.0) % 1.0, 0.5 * a.height, ground);
    }
    p
}

/// A hop at `q` 0 to 1, `apex` high, giving a little at the floor as it takes off and lands.
fn bounce(p: &mut Pose, q: f64, apex: f64, ground: f64) {
    p.feet = arc(ground, ground, q, apex);
    p.squash = 0.18 * (1.0 - q.min(1.0 - q) / 0.12).max(0.0);
    p.action = Move::Jump(q);
}

/// True on every other of `rate` beats a second.
fn beat(k: f64, rate: f64) -> bool {
    (k * rate) as i64 % 2 == 0
}

/// How high a fly goes, its hat and sway kept under the edge; `None` when the screen is too short to read as flying.
fn flight_lift(a: &Actor, ground: f64) -> Option<f64> {
    let lift = ground - ceiling(a) - SWAY * a.height;
    (lift >= 0.5 * a.height).then_some(lift)
}

/// Up and out to the top of the screen, a hover, then down slowly on the spot, turning round and round under its
/// propeller cap (a crab, with no turn-around, sways), a landing that gives and a run home, by 8 s.
fn helicopter_pose(a: &Actor, k: f64, ground: f64, lift: f64) -> Pose {
    let (far, top) = (a.home + a.span, ground - lift);
    let mut p = Pose::at(far, top);
    if k < 0.4 {
        p = Pose { squash: 0.16 * smooth(k / 0.4), ..Pose::at(a.home, ground) };
    } else if k < 2.6 {
        let q = (k - 0.4) / 2.2;
        p.x = a.home + a.span * smooth(q);
        p.feet = ground - lift * (1.0 - (1.0 - q) * (1.0 - q));
        p.action = Move::Fly { up: beat(k, 8.0) };
    } else if k < 3.0 {
        p.action = Move::Fly { up: beat(k, 5.0) };
    } else if let Some(q) = progress(k, 3.0, 3.8) {
        p.feet = top + lift * q;
        p.x = far + 0.12 * a.width * (q * 6.0 * PI).sin();
        p.propeller = true;
        if a.kind == ActorKind::Crab {
            p.turn = 0.15 * (k * 2.0 * PI * 1.2).sin();
        } else {
            p.action = Move::Spin((k * 1.25) % 1.0); // round once every 0.8 s
        }
    } else if let Some(q) = progress(k, 6.8, 0.3) {
        p.feet = ground;
        p.squash = 0.16 * (PI * q).sin();
    } else {
        p = travel(a, far, a.home, ((k - 7.1) / 0.9).min(1.0), ground, false);
        p.action = Move::Walk { right: a.home >= far, fast: true };
    }
    p
}

type Step<'a> = (f64, Box<dyn Fn(f64) -> Pose + 'a>);

/// Hand over hand: `q` 0 to 1 up `height` in `steps`, slowing at each.
fn stepped(q: f64, steps: f64, height: f64, ground: f64) -> f64 {
    let f = q * steps;
    ground - height * (f.floor() + smooth(f - f.floor())) / steps
}

/// Out by `span`, a rope drops from the top of the screen, it climbs to the top, waves, and comes back down in three
/// bounds, kicking out and swinging back to the rope's line; the rope goes up and it runs home, by 8 s.
fn rappel_pose(a: &Actor, k: f64, ground: f64, lift: f64) -> Pose {
    let (far, top) = (a.home + a.span, ground - lift);
    let steps = (lift / (0.45 * a.height)).round().max(3.0);
    let (anchor, floor_end) = ((far, 0.0), (far, ground));
    let hung = |p: Pose, rope: Vec<Point>| Pose { rope, ..p };
    let plan: Vec<Step> = vec![
        (1.0, Box::new(|q| Pose::walking(a.home + a.span * q, ground, a.span >= 0.0, true))),
        (0.35, Box::new(|q| hung(Pose::at(far, ground), vec![anchor, (far, ground * smooth(q))]))),
        (
            2.65,
            Box::new(|q| {
                hung(Pose::doing(far, stepped(q, steps, lift, ground), Move::Ladder), vec![anchor, floor_end])
            }),
        ),
        (0.5, Box::new(|_| hung(Pose::doing(far, top, Move::Wave), vec![anchor, floor_end]))),
        (
            2.5,
            Box::new(|q| {
                // each bound kicks out from the rope's line and falls a third of the way
                let b = (q * 3.0).floor().min(2.0);
                let u = q * 3.0 - b;
                let side = if a.span >= 0.0 { 1.0 } else { -1.0 };
                let feet = top + lift * (b + u * u) / 3.0;
                let x = far + side * 0.5 * a.width * (PI * u).sin();
                let hands = (x, feet - 0.6 * (1.0 - a.foot_margin) * a.height);
                let p = Pose { turn: -side * 0.25 * (PI * u).sin(), ..Pose::doing(x, feet, Move::Jump(0.5)) };
                hung(p, vec![anchor, hands, floor_end])
            }),
        ),
        (0.3, Box::new(|q| hung(Pose::at(far, ground), vec![anchor, (far, ground * (1.0 - smooth(q)))]))),
        (0.7, Box::new(|q| Pose::walking(far - a.span * q, ground, a.span < 0.0, true))),
    ];
    play(&plan, k, Pose::at(a.home, ground))
}

/// The round trip in the air: a crouch, a flapping climb out, a hover, a glide home leaning into it, and a landing that
/// gives, done by 8 s.
fn flight_pose(a: &Actor, k: f64, ground: f64, lift: f64) -> Pose {
    let far = a.home + a.span;
    let hover = ground - lift + SWAY * a.height * (k * 2.0 * PI * 0.8).sin();
    let mut p = Pose::at(a.home, ground);
    if k < 0.4 {
        p.squash = 0.16 * smooth(k / 0.4);
    } else if k < 3.0 {
        let q = (k - 0.4) / 2.6;
        p.x = a.home + a.span * smooth(q);
        p.feet = ground + (hover - ground) * (1.0 - (1.0 - q) * (1.0 - q));
        p.action = Move::Fly { up: beat(k, 8.0) };
    } else if k < 5.0 {
        p.x = far;
        p.feet = hover;
        p.action = Move::Fly { up: beat(k, 5.0) };
    } else if k < 7.6 {
        let q = (k - 5.0) / 2.6;
        p.x = far - a.span * smooth(q);
        p.feet = hover + (ground - hover) * q * q;
        p.action = Move::Fly { up: beat(k, 2.5) };
        p.turn = if a.span >= 0.0 { -1.0 } else { 1.0 } * 0.12 * (PI * q).sin();
    } else {
        p.squash = 0.16 * (1.0 - smooth((k - 7.6) / 0.4));
    }
    p
}

/// The way up to a button, and on to the idea when `row` is set.
#[derive(Clone)]
struct Way<'a> {
    ground: f64,
    speed: f64,
    button: Area,
    row: Option<Area>,
    /// The stretch of the button's top it may stand on; `None` is all of it.
    footing: Option<RangeInclusive<f64>>,
    clear: &'a [Area],
    screen: f64,
}

impl Way<'_> {
    fn span(&self, a: &Actor) -> (f64, f64) {
        self.footing.clone().map_or_else(|| stand(&self.button, a.width), RangeInclusive::into_inner)
    }
}

/// Run to below the button, jump onto it and stroll along its top, jump down and run home. A climb goes on up to the
/// idea: along the buttons' top line to beside the idea's end, straight up, onto its top, and off the same end before
/// dropping, so it never passes through the words. A climb with no room for that, or too long for its cycle, is a plain
/// perch.
fn perch_pose(a: &Actor, k: f64, way: &Way) -> Pose {
    let (ground, speed) = (way.ground, way.speed);
    let plain = || perch_pose(a, k, &Way { row: None, ..way.clone() });
    let (lo, hi) = way.span(a);
    let x1 = a.home.max(lo).min(hi);
    let top = way.button.y;
    let x1b = if x1 - lo < hi - x1 { hi } else { lo }; // the stretch's other end
    let run = (x1 - a.home).abs() / speed;
    let top_move = if a.kind == ActorKind::Codex { Move::Dance } else { Move::Wave };
    let mut steps: Vec<Step> = vec![
        (run, Box::new(move |q| Pose::walking(a.home + (x1 - a.home) * q, ground, x1 >= a.home, true))),
        // just enough lift to land: a higher arc would poke into the words above the buttons
        (
            0.6,
            Box::new(move |q| {
                Pose::doing(x1, arc(ground, top, q, (ground - top) / 4.0 + 0.08 * a.height), Move::Jump(q))
            }),
        ),
    ];
    let mut end = x1;
    if let Some(row) = way.row {
        let (high, right) = (row.y, a.home >= row.mid_x());
        let x2 = landing(if right { f64::INFINITY } else { f64::NEG_INFINITY }, &row, a.width);
        let beside = if right { row.right() + a.width / 2.0 + 4.0 } else { row.x - a.width / 2.0 - 4.0 };
        // the walk's box, a point in on every side
        let walk = Area::new(
            x1.min(beside) - a.width / 2.0 + 1.0,
            top + a.foot_margin * a.height - a.height + 1.0,
            (beside - x1).abs() + a.width - 2.0,
            a.height - 2.0,
        );
        if beside - a.width / 2.0 < 0.0
            || beside + a.width / 2.0 > way.screen
            || way.clear.iter().any(|c| c.intersects(&walk))
        {
            return plain();
        }
        let side = (beside - x1).abs() / speed;
        steps.push((0.6, Box::new(move |_| Pose::at(x1, top))));
        steps.push((side, Box::new(move |q| Pose::walking(x1 + (beside - x1) * q, top, beside > x1, true))));
        steps.push((
            0.6,
            Box::new(move |q| {
                Pose::doing(beside, arc(top, high, q, (top - high) / 4.0 + 0.35 * a.height), Move::Jump(q))
            }),
        ));
        steps.push((0.35, Box::new(move |q| Pose::walking(beside + (x2 - beside) * q, high, x2 > beside, false))));
        steps.push((1.2, Box::new(move |_| Pose::doing(x2, high, Move::Wave))));
        steps.push((0.35, Box::new(move |q| Pose::walking(x2 + (beside - x2) * q, high, beside > x2, false))));
        steps.push((
            0.5,
            Box::new(move |q| Pose::doing(beside, high + (ground - high) * q * q, Move::Jump(0.5 + q / 2.0))),
        ));
        end = beside;
    } else {
        steps.push((0.4, Box::new(move |_| Pose::at(x1, top))));
        steps.push((0.8, Box::new(move |q| Pose::walking(x1 + (x1b - x1) * q, top, x1b > x1, false))));
        steps.push((0.5, Box::new(move |_| Pose::doing(x1b, top, top_move))));
        steps.push((0.8, Box::new(move |q| Pose::walking(x1b + (x1 - x1b) * q, top, x1 > x1b, false))));
        steps.push((0.7, Box::new(move |q| Pose::doing(x1, arc(top, ground, q, 0.35 * a.height), Move::Jump(q)))));
    }
    let back = (a.home - end).abs() / speed;
    steps.push((back, Box::new(move |q| Pose::walking(end + (a.home - end) * q, ground, a.home > end, true))));
    if way.row.is_some() && length(&steps) > CYCLE {
        return plain();
    }
    play(&steps, k, Pose::at(a.home, ground))
}

/// Run to the button's end nearest home, prop a ladder there, climb it a step at a time, walk on to stand and wave,
/// climb back down, take the ladder away and run home. The ladder stands in the button's rounded end, clear of its
/// label. A plain perch where standing at the ladder's top would touch the words, or where it wouldn't fit the cycle.
fn ladder_pose(a: &Actor, k: f64, way: &Way) -> Pose {
    let (ground, button) = (way.ground, way.button);
    let (lo, hi) = way.span(a);
    let (top, end) = (button.y, 0.3 * button.height);
    let foot = if a.home < button.mid_x() { button.x + end } else { button.right() - end };
    let x1 = foot.max(lo).min(hi);
    let height = ground - top;
    let wide = ladder_width(a);
    let steps = (height / rung_pitch(a) / 2.0).round().max(2.0); // two rungs a step
    let up = move |q| stepped(q, steps, height, ground);
    let propped = move |p: Pose, shown: f64| Pose {
        ladder: Some(Area::new(foot - wide / 2.0, ground - height * shown, wide, height * shown)),
        ..p
    };
    let run = (foot - a.home).abs() / way.speed;
    let top_move = if a.kind == ActorKind::Codex { Move::Dance } else { Move::Wave };
    let plan: Vec<Step> = vec![
        (run, Box::new(move |q| Pose::walking(a.home + (foot - a.home) * q, ground, foot >= a.home, true))),
        (0.35, Box::new(move |q| propped(Pose::at(foot, ground), smooth(q)))),
        (1.4, Box::new(move |q| propped(Pose::doing(foot, up(q), Move::Ladder), 1.0))),
        (0.3, Box::new(move |q| propped(Pose::walking(foot + (x1 - foot) * q, top, x1 >= foot, false), 1.0))),
        (0.8, Box::new(move |_| propped(Pose::doing(x1, top, top_move), 1.0))),
        (0.3, Box::new(move |q| propped(Pose::walking(x1 + (foot - x1) * q, top, foot >= x1, false), 1.0))),
        (1.0, Box::new(move |q| propped(Pose::doing(foot, up(1.0 - q), Move::Ladder), 1.0))),
        (0.3, Box::new(move |q| propped(Pose::at(foot, ground), 1.0 - smooth(q)))),
        (run, Box::new(move |q| Pose::walking(foot + (a.home - foot) * q, ground, a.home >= foot, true))),
    ];
    let standing = sprite_rect(a, &Pose::at(foot, top));
    if length(&plan) > CYCLE || way.clear.iter().any(|c| c.intersects(&standing)) {
        return perch_pose(a, k, &Way { row: None, ..way.clone() });
    }
    play(&plan, k, Pose::at(a.home, ground))
}

/// Chunky for the crab, on its grid, finer for a Codex pet.
fn ladder_width(a: &Actor) -> f64 {
    if a.kind == ActorKind::Crab { 12.0 / 24.0 * a.width } else { 0.42 * a.width }
}

pub fn rung_pitch(a: &Actor) -> f64 {
    if a.kind == ActorKind::Crab { 6.0 / 24.0 * a.width } else { 0.2 * a.height }
}

fn length(steps: &[Step]) -> f64 {
    steps.iter().map(|s| s.0).sum()
}

/// The pose `k` seconds into `steps`, each a length and its pose through 0 to 1; `home` once they're done.
fn play(steps: &[Step], k: f64, home: Pose) -> Pose {
    let mut start = 0.0;
    for (length, pose) in steps {
        if k < start + length {
            return pose(if *length > 0.0 { (k - start) / length } else { 1.0 });
        }
        start += length;
    }
    home
}

/// Each moving actor lines up at the nearest button within `reach` where some of the top is clear of the words above,
/// the nearest actors first.
fn turns(actors: &[Actor], perches: &[Perch], reach: f64) -> Vec<Option<Turn>> {
    let buttons: Vec<Area> = perches.iter().filter(|p| p.kind == PerchKind::Button).map(|p| p.rect).collect();
    let words = obstacles(perches);
    let mut lines: Vec<Vec<(f64, usize)>> = vec![Vec::new(); buttons.len()];
    for (i, a) in actors.iter().enumerate().filter(|(_, a)| !a.still) {
        let near = buttons
            .iter()
            .enumerate()
            .map(|(j, b)| (j, (a.home - b.mid_x()).abs()))
            .filter(|&(j, d)| d <= reach && footing(&buttons[j], a, &words, a.home).is_some())
            .min_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((j, d)) = near {
            lines[j].push((d, i));
        }
    }
    let mut out = vec![None; actors.len()];
    for (button, mut line) in buttons.into_iter().zip(lines) {
        line.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
        for (place, &(_, actor)) in line.iter().enumerate() {
            out[actor] = Some(Turn { button, place, count: line.len() });
        }
    }
    out
}

/// The words a sprite keeps clear of: the idea and the quiet buttons under it.
fn obstacles(perches: &[Perch]) -> Vec<Area> {
    perches.iter().filter(|p| p.kind != PerchKind::Button).map(|p| p.rect).collect()
}

/// Both ends of a perch a sprite can stand fully on; its middle twice when it is narrower than the sprite.
fn stand(r: &Area, width: f64) -> (f64, f64) {
    (landing(f64::NEG_INFINITY, r, width), landing(f64::INFINITY, r, width))
}

/// The stretch of a button's top nearest `x` where a sprite's middle can stand without its artwork covering any of
/// `clear`.
fn footing(b: &Area, a: &Actor, clear: &[Area], x: f64) -> Option<RangeInclusive<f64>> {
    let (lo, hi) = stand(b, a.width);
    let bottom = b.y + a.foot_margin * a.height;
    let top = bottom - a.height;
    let mut blocked: Vec<(f64, f64)> = clear
        .iter()
        .filter(|c| c.bottom() > top && c.y < bottom)
        .map(|c| (c.x - a.width / 2.0, c.right() + a.width / 2.0))
        .collect();
    blocked.sort_by(|p, q| p.0.total_cmp(&q.0));
    let (mut free, mut start) = (Vec::new(), lo);
    for (from, to) in blocked {
        if from > start {
            free.push(start..=from.min(hi));
        }
        start = start.max(to);
        if start > hi {
            break;
        }
    }
    if start <= hi {
        free.push(start..=hi);
    }
    let distance = |r: &RangeInclusive<f64>| (r.start() - x).max(x - r.end()).max(0.0);
    free.into_iter().min_by(|p, q| distance(p).total_cmp(&distance(q)))
}

/// Where on a perch a sprite lands: as near `x` as it can while standing fully on it.
fn landing(x: f64, r: &Area, width: f64) -> f64 {
    let (lo, hi) = (r.x + width / 2.0, r.right() - width / 2.0);
    if lo > hi { r.mid_x() } else { x.max(lo).min(hi) }
}

/// Feet height along a jump from `y0` to `y1` (down is larger) at `q` 0 to 1, `apex` above the line.
fn arc(y0: f64, y1: f64, q: f64, apex: f64) -> f64 {
    y0 + (y1 - y0) * q - apex * 4.0 * q * (1.0 - q)
}

/// 0 to 1 through a span of `length` seconds that starts at `from`, `None` outside it.
fn progress(t: f64, from: f64, length: f64) -> Option<f64> {
    (t >= from && t < from + length).then(|| (t - from) / length)
}

fn smooth(q: f64) -> f64 {
    q * q * (3.0 - 2.0 * q)
}

/// Where floating rings `d` across go: two columns down each side and a row along the top, 1.5 rings apart so drifting
/// neighbours never meet. A spot is kept only where the ring, its drift and its shadow stay on screen, above
/// `floor_top` and clear of `obstacles`. The sides' top rows come first, then the top row from the outside in, two
/// sides to one top.
pub fn float_spots(width: f64, d: f64, obstacles: &[Area], floor_top: f64) -> Vec<Point> {
    let step = 1.5 * d;
    let reach = d / 2.0 + FLOAT_DRIFT * d + 0.18 * d; // ring, drift, shadow
    let fits = |p: &Point| {
        let b = Area::around(*p, reach);
        b.x >= 0.0
            && b.right() <= width
            && b.y >= 0.0
            && b.bottom() <= floor_top
            && !obstacles.iter().any(|o| o.intersects(&b))
    };
    let inset = reach + 0.2 * d;
    let (mut sides, mut y) = (Vec::new(), inset + step);
    while y + reach <= floor_top {
        for x in [inset, inset + step] {
            sides.extend([(x, y), (width - x, y)]);
        }
        y += step;
    }
    let (mut top, mut x) = (Vec::new(), inset + 2.0 * step);
    while x <= width - inset - 2.0 * step + 0.001 {
        top.push((x, inset));
        x += step;
    }
    top.sort_by(|p, q| (q.0 - width / 2.0).abs().total_cmp(&(p.0 - width / 2.0).abs()));
    let mut left = sides.into_iter().filter(fits).peekable();
    let mut above = top.into_iter().filter(fits).peekable();
    let mut out = Vec::new();
    while left.peek().is_some() || above.peek().is_some() {
        out.extend(left.by_ref().take(2));
        out.extend(above.next());
    }
    out
}

#[cfg(test)]
#[path = "tricks_tests.rs"]
mod tests;
