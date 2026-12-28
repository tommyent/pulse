use crate::dock::{self, Dock, RailView, monitor_at};
use crate::palette::Palette;
use crate::plug::{Caption, CardAsk, Click, Feature, Ink, Plugs, Popup, Slot, SlotId, Spot, Tick};
use crate::ring::{Marks, Reading};
use crate::settings::menu_item;
use crate::usage::{Beside, CardPlacement, Neighbour, Pill};
use eframe::egui::{
    self, Align2, FontId, Pos2, Rect, Role, Sense, Stroke, Ui, Vec2, ViewportCommand, ViewportId, pos2, vec2,
};
use pulse_core::{ProviderId, UsageReport};
use std::collections::VecDeque;
use std::time::Duration;

use crate::classic;

fn caption_font(ctx: &egui::Context) -> FontId {
    #[cfg(windows)]
    let file = std::env::var_os("WINDIR").map(std::path::PathBuf::from).map(|dir| dir.join("Fonts/seguisb.ttf"));
    #[cfg(not(windows))]
    let file = Some(std::path::PathBuf::from("/System/Library/Fonts/SFNS.ttf"));
    let Some(bytes) = file.and_then(|path| std::fs::read(path).ok()) else { return FontId::proportional(15.0) };
    let mut data = egui::FontData::from_owned(bytes);
    data.tweak.coords.push(b"wght", 600.0);
    data.tweak.coords.push(b"opsz", 17.0);
    // Match the cap height of a 15-point system label in epaint's height-based font sizing.
    data.tweak.scale = 1.025;
    let name = "Rail semibold";
    let family = egui::FontFamily::Name(name.into());
    ctx.add_font(egui::epaint::text::FontInsert::new(
        name,
        data,
        vec![egui::epaint::text::InsertFontFamily {
            family: family.clone(),
            priority: egui::epaint::text::FontPriority::Highest,
        }],
    ));
    FontId::new(15.0, family)
}

pub fn id() -> ViewportId {
    ViewportId::from_hash_of("usage rings")
}

pub enum Action {
    Refresh,
    OpenCard(ProviderId, Option<String>),
    Quit,
}

// The breaks cup: no number, and there while the rail is grown. On a rail of only what needs the user it can be there at
// rest too, smaller.
const CUP: f32 = 44.0;
const SMALL_CUP: f32 = 44.0 * 0.7;

/// How the rail stands between its shapes, each from 0 to 1.
#[derive(Clone, Copy)]
struct Shape {
    /// Grown, as under the pointer.
    expansion: f32,
    /// Out of its edge, not minimized.
    faces: f32,
    /// Its numbers show at rest too: a rail of only what needs the user.
    numbers: f32,
}

impl Shape {
    const GROWN: Self = Self { expansion: 1.0, faces: 1.0, numbers: 0.0 };

    /// A measure that has one value on a small rail without numbers, another with them, and a third once grown.
    fn mix(&self, small: f32, numbered: f32, grown: f32) -> f32 {
        egui::lerp(egui::lerp(small..=numbered, self.numbers)..=grown, self.expansion)
    }
}

/// A ring's place on the rail.
#[derive(Clone, Copy)]
struct Place {
    /// From 0 to 1 as it joins, and back as it leaves.
    presence: f32,
    /// It has a number, which takes room beside the small ring too.
    number: bool,
}

struct Metrics {
    size: Vec2,
    cross: f32,
    /// Before the first ring's share, and after the last thing's.
    end: f32,
    /// What a ring with a number takes along the rail once it's there, gap included.
    stride: f32,
    /// What each ring takes now.
    strides: Vec<f32>,
    cup: f32,
}

fn rail_metrics(area: Rect, vertical: bool, rings: &[Place], cup: f32, shape: Shape) -> Metrics {
    let grown_gap = if vertical { 12.0 } else { 16.0 };
    let cup = (shape.mix(CUP, 28.0, CUP) + shape.mix(grown_gap, 10.0, grown_gap)) * shape.mix(0.0, 1.0, 1.0) * cup;
    let along = if vertical { area.height() } else { area.width() } - cup;
    // Each stride includes a full gap. At the two ends replace its two half-gaps with the Mac rail's insets.
    let end = egui::lerp(14.0..=if vertical { 16.0 } else { 20.0 }, shape.expansion);
    let gap = egui::lerp(10.0..=grown_gap, shape.expansion);
    let extra = (2.0 * end - gap).min(along);
    let count: f32 = rings.iter().map(|ring| ring.presence).sum();
    let max_stride = (along - extra) / count.max(1.0);
    // A 52-point ring plus its caption: 6 + 19 below or 9 + 34 beside. At 28 points the gap and the 10-point number
    // shrink along: 3.2 + 12.7 or 4.8 + 22.7.
    let (numbered, grown) = if vertical { (43.9, 77.0) } else { (55.5, 95.0) };
    let stride = |number| (shape.mix(28.0, if number { numbered } else { 28.0 }, grown) + gap).min(max_stride);
    let strides: Vec<_> = rings.iter().map(|ring| stride(ring.number) * ring.presence).collect();
    // Minimized, 7 points of it stay on screen, as long as the resting rail.
    let cross = egui::lerp(7.0..=egui::lerp(44.0..=76.0, shape.expansion), shape.faces);
    let length = strides.iter().sum::<f32>() + extra + cup;
    let size = if vertical { vec2(cross, length) } else { vec2(length, cross) };
    Metrics { size, cross, end: extra / 2.0, stride: stride(true), strides, cup }
}

/// The grown rail with everything on it, which is the most it ever takes: its window has that size in every view, so a
/// ring that joins or leaves doesn't resize it.
fn whole_rail(area: Rect, vertical: bool, count: usize, cup: bool) -> Vec2 {
    let rings = vec![Place { presence: 1.0, number: true }; count];
    rail_metrics(area, vertical, &rings, f32::from(u8::from(cup)), Shape::GROWN).size
}

/// What a rail of only what needs the user shows: its first ring always, and each other one while it needs them. One
/// that can't be read just now stays as it was. The first is the agents ring, else the Inbox, the usage rings, the
/// battery: the pet leads the rail, but it's the one that stays only when no other ring is there.
fn needing(rail: &[(SlotId, Option<bool>)], before: &[SlotId]) -> Vec<SlotId> {
    let rank = |id: &SlotId| if *id == SlotId::Pet { (SlotId::Battery.place(), 1) } else { (id.place(), 0) };
    let first = rail.iter().map(|(id, _)| id).min_by_key(|id| rank(id));
    let shows = |(id, needs): &&(SlotId, Option<bool>)| Some(id) == first || needs.unwrap_or(before.contains(id));
    rail.iter().filter(shows).map(|(id, _)| id.clone()).collect()
}

pub fn builder() -> egui::ViewportBuilder {
    let builder = egui::ViewportBuilder::default()
        .with_title("Pulse rings")
        .with_decorations(false)
        .with_resizable(false)
        .with_transparent(true)
        .with_has_shadow(false)
        .with_always_on_top()
        .with_active(false)
        .with_taskbar(false);
    if cfg!(windows) { builder } else { builder.with_inner_size([44.0, 208.0]) }
}

struct Press {
    start: Pos2,
    last: Pos2,
    offset: Vec2,
    started_peeking: bool,
    samples: VecDeque<(f64, Pos2)>,
    dragged: bool,
    started_in_flight: bool,
}

impl Press {
    fn sample(&mut self, time: f64, point: Pos2) {
        if self.samples.back().is_some_and(|&(_, last)| last == point) {
            return;
        }
        self.samples.push_back((time, point));
        while self.samples.len() > 2 && time - self.samples[0].0 > 0.08 {
            self.samples.pop_front();
        }
    }

    fn velocity(&self, time: f64, scale: f32) -> Vec2 {
        let Some(&(first, from)) = self.samples.front() else { return Vec2::ZERO };
        let &(last, to) = self.samples.back().unwrap();
        // Keep a brief wall pause or one slow frame from erasing the last movement.
        if last - first > 0.005 && last - first <= 0.12 && time - last <= 0.12 {
            (to - from) / ((last - first) as f32 * scale)
        } else {
            Vec2::ZERO
        }
    }
}

struct Glide {
    // Displacement from the dock in logical points, so reshaping the capsule doesn't move its wall.
    offset: Vec2,
    velocity: Vec2,
    started: f64,
    last: f64,
}

impl Glide {
    fn step(&mut self, now: f64, tucked: bool, min: Vec2, max: Vec2) -> bool {
        if now - self.started >= 2.0 {
            return true;
        }
        let elapsed = (now - self.last).max(0.0) as f32;
        self.last = now;
        // Check the wall at least every 1/30 s, including when a native resize delays a frame.
        let steps = (elapsed * 30.0).ceil().max(1.0) as u32;
        let dt = elapsed / steps as f32;
        // SwiftUI's bouncy(0.55) and smooth(0.35) springs, with unit mass.
        let (duration, bounce) = if tucked { (0.35, 0.0) } else { (0.55, 0.3) };
        let omega = std::f32::consts::TAU / duration;
        let damping = omega * (1.0 - bounce);
        let decay = (-dt * damping).exp();
        // Exact damped-spring step; at critical damping sin(f*t)/f tends to t.
        let (cos, sin_over_freq) = if tucked {
            (1.0, dt)
        } else {
            let freq = (omega * omega - damping * damping).sqrt();
            let (sin, cos) = (freq * dt).sin_cos();
            (cos, sin / freq)
        };
        self.offset = self.offset.clamp(min, max);
        for _ in 0..steps {
            let from = self.offset;
            let next = (from * (cos + damping * sin_over_freq) + self.velocity * sin_over_freq) * decay;
            self.velocity =
                (self.velocity * (cos - damping * sin_over_freq) - from * (omega * omega * sin_over_freq)) * decay;
            self.offset = next.clamp(min, max);
            for axis in 0..2 {
                if (next[axis] - self.offset[axis]) * self.velocity[axis] > 0.0 {
                    self.velocity[axis] *= -bounce;
                }
            }
        }
        self.offset.length() < 0.5 && self.velocity.length() < 10.0
    }
}

/// The minimized rail and the 12 points beside it: together they are what a click, a drag or a rest takes hold of.
fn sliver_handle(edge: dock::Edge, mut rect: Rect) -> Rect {
    match edge {
        dock::Edge::Left => rect.max.x += 12.0,
        dock::Edge::Right => rect.min.x -= 12.0,
        dock::Edge::Top => rect.max.y += 12.0,
        dock::Edge::Bottom => rect.min.y -= 12.0,
    }
    rect
}

/// Something of the rail that goes between hidden (0) and shown (1) by SwiftUI's `smooth` spring.
struct Motion {
    value: f32,
    velocity: f32,
    shown: bool,
    /// When `shown` last changed.
    since: f64,
    last: f64,
}

impl Motion {
    fn at(shown: bool) -> Self {
        Self { value: u8::from(shown) as f32, velocity: 0.0, shown, since: f64::NEG_INFINITY, last: 0.0 }
    }

    fn goal(&self) -> f32 {
        u8::from(self.shown) as f32
    }

    /// Goes on to `now`, and returns the seconds that took: none at rest, however long ago the last frame was.
    fn step(&mut self, shown: bool, now: f64, duration: f32) -> f32 {
        let resting = self.value == self.goal();
        if shown != self.shown {
            (self.shown, self.since) = (shown, now);
        }
        let dt = if resting { 0.0 } else { (now - self.last).max(0.0) as f32 };
        self.last = now;
        let omega = std::f32::consts::TAU / duration;
        let from = self.value - self.goal();
        let push = self.velocity + omega * from;
        let decay = (-omega * dt).exp();
        let left = (from + push * dt) * decay;
        self.velocity = (self.velocity - omega * push * dt) * decay;
        self.value = self.goal() + left;
        if left.abs() < 0.002 && self.velocity.abs() < 0.1 {
            *self = Self { since: self.since, last: now, ..Self::at(shown) };
        }
        dt
    }
}

/// What only one state of the rail shows: it comes `delay` after `since` over `rise` seconds, and goes over `fall`.
fn fade(opacity: &mut f32, on: bool, since: f64, now: f64, dt: f32, [delay, rise, fall]: [f32; 3]) {
    if !on {
        *opacity = (*opacity - dt / fall).max(0.0);
    } else {
        let lit = ((now - since) as f32 - delay).clamp(0.0, dt.max(0.0));
        *opacity = (*opacity + lit / rise).min(1.0);
    }
}

struct SelectedCard {
    slot: SlotId,
    #[cfg(windows)]
    dismiss: crate::usage::CardDismiss,
}

impl SelectedCard {
    fn new(slot: SlotId) -> Self {
        Self {
            slot,
            #[cfg(windows)]
            dismiss: Default::default(),
        }
    }
}

/// The menu a right-click on the rail opens: how much of the rail shows, and pausing breaks for when the cup isn't on it.
/// It's a card like the cup's menu. A menu of Windows' own needs Pulse in front, which takes the keyboard from the app
/// being typed in, and holds the rail still while it's open.
struct RailMenu {
    /// Where the click was, on the screen.
    at: Pos2,
    #[cfg(windows)]
    dismiss: crate::usage::CardDismiss,
}

impl RailMenu {
    fn new(at: Pos2) -> Self {
        Self {
            at,
            #[cfg(windows)]
            dismiss: Default::default(),
        }
    }
}

const MENU: &str = "rail menu";

fn menu_window(marks: &Marks, dock: Dock) -> Beside<'_> {
    Beside {
        id: ViewportId::from_hash_of(MENU),
        title: "Pulse rail menu",
        width: 230.0,
        stays: true,
        ..Beside::card(marks, dock)
    }
}

/// A break's countdown: it grows out of the rail, and shrinks back into it once its feature has no pop-up any more.
struct Countdown {
    feature: usize,
    width: f32,
    shown: bool,
    /// How far it had grown when `shown` last changed, and when that was.
    from: f32,
    since: f64,
    /// Where it stands along the rail, from the rail's middle, and when that was last looked at.
    at: Option<f32>,
    steered: f64,
}

impl Countdown {
    /// Where it stands now: at `target` from the start, and gliding after it when it moves, as the cup comes or goes.
    /// One that shrinks back into the rail does so where it stood.
    fn steer(&mut self, target: f32, now: f64, glide: bool) -> f32 {
        let dt = (now - self.steered).clamp(0.0, 1.0 / 30.0) as f32;
        self.steered = now;
        let at = match self.at {
            Some(at) if !self.shown => at,
            Some(at) if glide && (target - at).abs() > 0.5 => at + (target - at) * (1.0 - (-16.0 * dt).exp()),
            _ => target,
        };
        self.at = Some(at);
        at
    }

    /// SwiftUI's spring of 0.45 s with a bounce of 0.3, from 0 to 1. At 0.8 s it's within a thousandth.
    fn spring(t: f64) -> f32 {
        let omega = std::f64::consts::TAU / 0.45;
        let (damping, turn) = (0.7 * omega, omega * (1.0_f64 - 0.49).sqrt());
        (1.0 - (-damping * t).exp() * ((turn * t).cos() + damping / turn * (turn * t).sin())) as f32
    }

    fn grown(&self, now: f64) -> f32 {
        let to = f32::from(u8::from(self.shown));
        let t = now - self.since;
        if t >= 0.8 { to } else { self.from + (to - self.from) * Self::spring(t) }
    }

    /// Follows the pop-up there is now, and returns how to draw it, or `None` when there's nothing left to draw.
    fn follow(this: &mut Option<Self>, popup: Option<(usize, f32)>, now: f64, animate: bool) -> Option<Pill> {
        if let Some((feature, width)) = popup {
            let start = |from, at| Self { feature, width, shown: true, from, since: now, at, steered: now };
            match this {
                Some(c) if c.shown => (c.feature, c.width) = (feature, width),
                Some(c) => *c = start(c.grown(now), c.at),
                None => *this = Some(start(0.0, None)),
            }
        } else if let Some(c) = this
            && c.shown
        {
            (c.from, c.since, c.shown) = (c.grown(now), now, false);
        }
        let c = this.as_mut()?;
        if !animate {
            c.since = f64::NEG_INFINITY;
        }
        if !c.shown && now - c.since >= 0.8 {
            *this = None;
            return None;
        }
        let grown = c.grown(now);
        Some(Pill { scale: 0.5 + 0.5 * grown, opacity: if c.shown { 1.0 } else { grown.clamp(0.0, 1.0) } })
    }

    fn moving(&self, now: f64) -> bool {
        now - self.since < 0.8
    }
}

/// The pop-up beside the rail's middle, and its feature's place on the list.
fn rail_popup(features: &[Box<dyn Feature>]) -> Option<(usize, Popup)> {
    features.iter().enumerate().find_map(|(i, f)| Some((i, f.popup().filter(|p| p.at == Spot::Rail)?)))
}

const COUNTDOWN: &str = "rail pop-up";

fn popup_id(slot: &SlotId) -> ViewportId {
    ViewportId::from_hash_of(("pop-up", slot))
}

/// The pointer is on a pop-up or the countdown beside the rail, as it is on the screen now, or between it and the rail:
/// a few of those pixels are no window's, so none hears of a pointer there.
fn on_popup(
    ctx: &egui::Context,
    features: &[Box<dyn Feature>],
    edge: dock::Edge,
    rail_px: Rect,
    cursor_px: Option<Pos2>,
) -> bool {
    let Some(cursor) = cursor_px else { return false };
    let rail_px = rail_px.shrink(1.0); // its edge can lie inside a pixel
    features.iter().filter_map(|feature| feature.popup()).any(|popup| {
        let (id, tail) = match &popup.at {
            Spot::Slot(slot) => (popup_id(slot), classic::tail_margin(edge)),
            Spot::Rail => (ViewportId::from_hash_of(COUNTDOWN), Pill::margin(edge)),
        };
        let Some(frame) = ctx.input(|i| i.raw.viewports.get(&id)?.inner_rect) else { return false };
        let mut at = (frame - tail) * ctx.input_for(id, |i| i.pixels_per_point);
        match edge {
            dock::Edge::Left => at.min.x = at.min.x.min(rail_px.max.x),
            dock::Edge::Right => at.max.x = at.max.x.max(rail_px.min.x),
            dock::Edge::Top => at.min.y = at.min.y.min(rail_px.max.y),
            dock::Edge::Bottom => at.max.y = at.max.y.max(rail_px.min.y),
        }
        at.contains(cursor)
    })
}

fn countdown_window(marks: &Marks, dock: Dock, width: f32, pill: Pill) -> Beside<'_> {
    Beside {
        id: ViewportId::from_hash_of(COUNTDOWN),
        title: "Pulse countdown",
        width,
        margin: 0,
        pill: Some(pill),
        ..Beside::card(marks, dock)
    }
}

/// Everything on the rail, in its order: the features' rings around the usage rings.
fn slots<'a>(report: &'a UsageReport, features: &'a [Box<dyn Feature>], ink: &Ink) -> Vec<Slot<'a>> {
    let rings = report.providers.iter().flat_map(|provider| {
        provider.rings.iter().map(move |ring| Reading { provider, ring, remaining: ink.remaining }.slot(ink.palette))
    });
    let mut slots: Vec<_> = features.iter().flat_map(|f| f.slots(ink)).chain(rings).collect();
    slots.sort_by_key(|slot| slot.id.place());
    slots
}

fn answer(ask: Option<CardAsk>, selected: &mut Option<SelectedCard>) {
    match ask {
        Some(CardAsk::Toggle(slot)) if selected.as_ref().is_some_and(|s| s.slot == slot) => *selected = None,
        Some(CardAsk::Open(slot)) if selected.as_ref().is_some_and(|s| s.slot == slot) => {}
        Some(CardAsk::Open(slot) | CardAsk::Toggle(slot)) => *selected = Some(SelectedCard::new(slot)),
        Some(CardAsk::Close) => *selected = None,
        None => {}
    }
}

fn pixel_aligned_frame(dock: &Dock, area_px: Rect, size: Vec2, scale: f32) -> Rect {
    // Dock the rounded size so the far edge can't gain a pixel from two independent half-pixel rounds.
    let size_px = (size * scale).round();
    let origin = dock.origin(area_px / scale, size_px / scale);
    Rect::from_min_size((origin * scale).round(), size_px) / scale
}

#[cfg(any(windows, test))]
fn resting_clip(
    moving: bool,
    size: Vec2,
    target: Vec2,
    expanded: Vec2,
    surface: Rect,
    actual: Rect,
    scale: f32,
) -> Option<[i32; 4]> {
    if moving || size != target || size == expanded {
        return None;
    }
    let px = surface.translate(-actual.min.to_vec2()) * scale;
    let extent = (actual.size() * scale).round();
    Some([
        px.left().floor().clamp(0.0, extent.x) as i32,
        px.top().floor().clamp(0.0, extent.y) as i32,
        px.right().ceil().clamp(0.0, extent.x) as i32,
        px.bottom().ceil().clamp(0.0, extent.y) as i32,
    ])
}

#[cfg(any(windows, test))]
#[derive(Default)]
struct SettledFrame(Option<([i32; 4], u64)>);

#[cfg(any(windows, test))]
impl SettledFrame {
    fn presented(&mut self, clip: Option<[i32; 4]>, frame: u64) -> bool {
        if let (Some(rect), Some((previous, first_frame))) = (clip, self.0)
            && previous == rect
        {
            return frame > first_frame;
        }
        self.0 = clip.map(|rect| (rect, frame));
        false
    }
}

pub struct Rail {
    pub dock: Dock,
    pub save_error: Option<String>,
    #[cfg(test)]
    pub saved: Option<Dock>,
    pub marks: Marks,
    /// The whole displays in pixels, taskbar included.
    pub displays: Vec<Rect>,
    caption_font: FontId,
    preview: Option<crate::preview::Preview>,
    press: Option<Press>,
    glide: Option<Glide>,
    growth: Motion,
    faces: Motion,
    numbers: Motion,
    /// What a rail of only what needs the user shows. It changes while nobody is using the rail.
    shown: Vec<SlotId>,
    /// Everything that can be on the rail, each coming or going.
    places: Vec<(SlotId, Motion)>,
    /// How far the numbers and the minimized rail's ticks have faded in.
    captions: f32,
    ticks: f32,
    drop_pending: bool,
    last_frame: Option<Rect>,
    window_frame: Option<Rect>,
    fixed_window: bool,
    #[cfg(windows)]
    region: crate::platform::RailRegion,
    #[cfg(windows)]
    settled: SettledFrame,
    #[cfg(any(windows, test))]
    revealed: bool,
    selected: Option<SelectedCard>,
    /// Never beside an open card.
    menu: Option<RailMenu>,
    /// The open card holds the keyboard.
    typing: bool,
    countdown: Option<Countdown>,
    hover_px: Option<Pos2>,
    hover_since: Option<f64>,
}

impl Rail {
    pub fn new(ctx: &egui::Context, monitor: Option<Pos2>, mut dock: Dock) -> Self {
        dock.monitor = dock.monitor.or(monitor);
        Self {
            dock,
            save_error: None,
            #[cfg(test)]
            saved: None,
            marks: Marks::load(ctx),
            displays: Vec::new(),
            caption_font: caption_font(ctx),
            preview: None,
            press: None,
            glide: None,
            growth: Motion::at(false),
            faces: Motion::at(!dock.tucked),
            numbers: Motion::at(false),
            shown: Vec::new(),
            places: Vec::new(),
            captions: 0.0,
            ticks: u8::from(dock.tucked) as f32,
            drop_pending: false,
            last_frame: None,
            window_frame: None,
            fixed_window: cfg!(windows),
            #[cfg(windows)]
            region: Default::default(),
            #[cfg(windows)]
            settled: Default::default(),
            #[cfg(any(windows, test))]
            revealed: false,
            selected: None,
            menu: None,
            typing: false,
            countdown: None,
            hover_px: None,
            hover_since: None,
        }
    }

    #[cfg(any(windows, test))]
    pub fn initial_window(&self, screens: &[Rect], scale: f32, (count, cup): (usize, bool)) -> Option<Rect> {
        if self.revealed || count == 0 {
            return None;
        }
        let area = monitor_at(screens, self.dock.monitor.unwrap_or_default())?;
        let size = whole_rail(area / scale, self.dock.edge.vertical(), count, cup);
        Some(pixel_aligned_frame(&self.dock, area, size, scale))
    }

    pub fn save(&mut self) {
        self.drop_pending = false;
        if self.preview.is_some() || crate::preview::Preview::requested().is_some() {
            return;
        }
        // A test never writes a file that a Pulse on the same PC reads.
        #[cfg(test)]
        {
            self.saved = Some(self.dock);
        }
        #[cfg(not(test))]
        {
            self.save_error = dock::prefs_path()
                .and_then(|p| dock::save(&p, self.dock))
                .err()
                .map(|e| format!("Couldn’t save ring settings: {e}"));
        }
    }

    pub fn take_settled_drop(&mut self) -> bool {
        self.glide.is_none() && self.press.is_none() && std::mem::take(&mut self.drop_pending)
    }

    pub fn hide(&mut self) {
        #[cfg(windows)]
        {
            self.region = Default::default();
            self.settled = Default::default();
            self.revealed = false;
        }
        (self.selected, self.menu) = (None, None);
        self.hover_px = None;
        self.hover_since = None;
        self.press = None;
        self.glide = None;
        self.last_frame = None;
        self.window_frame = None;
        self.countdown = None;
    }

    /// The window for a pop-up beside the rail's middle while the rings are hidden: at the middle of the display's
    /// right edge, there and gone at once. It has the pop-up's place on the features' list.
    pub fn detached_popup(&self, plugs: &Plugs, area: Rect, scale: f32) -> Option<(usize, CardPlacement, f32)> {
        let (i, popup) = rail_popup(&plugs.features)?;
        let area_px = area * scale;
        // The tail ends 16 points from the edge of the display, as on the Mac, 4 of them the gap to a rail.
        let edge_px = Rect::from_center_size(area_px.right_center() - vec2(12.0 * scale, 0.0), Vec2::ZERO);
        let place = CardPlacement {
            area_px,
            rail_px: edge_px,
            anchor_px: edge_px.center(),
            edge: dock::Edge::Right,
            neighbour: None,
        };
        Some((i, place, popup.width))
    }

    pub fn detached_window(&self, width: f32) -> Beside<'_> {
        countdown_window(&self.marks, Dock { topmost: true, ..self.dock }, width, Pill::FULL)
    }

    pub fn preview_expanded(&self) -> Option<bool> {
        use crate::preview::Preview::*;
        match self.preview {
            Some(Card | CardMiddle | CardLast | Expanded) => Some(true),
            Some(Collapsed) => Some(false),
            _ => None,
        }
    }

    pub fn set_preview(&mut self, state: Option<crate::preview::Preview>, report: &UsageReport) {
        self.preview = state;
        let count = report.providers.iter().map(|p| p.rings.len()).sum();
        self.selected = state.and_then(|state| state.card_index(count)).and_then(|index| {
            let mut rings = report.providers.iter().flat_map(|p| p.rings.iter().map(move |r| (p.id, r)));
            rings.nth(index).map(|(id, ring)| SelectedCard::new(SlotId::Usage(id, ring.pool.clone())))
        });
    }

    pub fn ink(&self, dark: bool) -> Ink<'_> {
        let palette = Palette::of(self.dock.look, dark);
        Ink { marks: &self.marks, palette, remaining: self.dock.remaining, in_use: false }
    }

    /// How many rings the rail can show now, in any view, and whether it can grow a cup after them.
    pub fn count(&self, dark: bool, report: &UsageReport, plugs: &Plugs) -> (usize, bool) {
        let slots = slots(report, &plugs.features, &self.ink(dark));
        let cup = slots.iter().any(|s| s.id == SlotId::Cup);
        (slots.len() - usize::from(cup), cup)
    }

    pub fn open_card(&self) -> Option<&SlotId> {
        self.selected.as_ref().map(|s| &s.slot)
    }

    #[cfg(test)]
    pub fn show(&mut self, ui: &mut Ui, report: &UsageReport, screens: &[Rect]) -> Option<Action> {
        let mut plugs = crate::plug::tests::plugs(ui.ctx(), Vec::new());
        self.draw(ui, report, &mut plugs, screens)
    }

    pub fn draw(&mut self, ui: &mut Ui, report: &UsageReport, plugs: &mut Plugs, screens: &[Rect]) -> Option<Action> {
        #[cfg(windows)]
        crate::platform::nonactivating("Pulse rings");
        let before = self.dock;
        let palette = Palette::of(self.dock.look, ui.visuals().dark_mode);
        let ctx = ui.ctx().clone();
        let scale = ctx.pixels_per_point();
        let (frame, pointer, pressed, down, released, time) = ctx.input(|i| {
            (
                i.viewport().inner_rect,
                i.events.iter().rev().find_map(|event| match event {
                    egui::Event::PointerMoved(pos) | egui::Event::PointerButton { pos, .. } => Some(*pos),
                    _ => None,
                }),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.time,
            )
        });
        let frame = frame.unwrap_or(ui.max_rect());
        let actual = ui.max_rect();
        let pixel = |p: Pos2| pos2(p.x * scale, p.y * scale);
        let fallback = pixel(frame.center());
        let home = monitor_at(screens, self.dock.monitor.unwrap_or(fallback))?;
        answer(plugs.host.card.take(), &mut self.selected);
        plugs.host.accounts = report.providers.iter().map(|p| p.id).collect();
        let pointer_present = ctx.input(|i| i.pointer.hover_pos().is_some());
        let global = pointer.map(|p| pixel(frame.min + (p - actual.min)));
        #[cfg(all(windows, not(test)))]
        let global = if pointer_present || down || released { crate::platform::cursor().or(global) } else { global };
        // A native resize can redraw with the previous window-local pointer position.
        self.hover_px = if pointer_present { global.or(self.hover_px) } else { None };
        let reach = |rect| if self.dock.tucked { sliver_handle(self.dock.edge, rect) } else { rect };
        let hover = self.hover_px.is_some_and(|p| (reach(self.last_frame.unwrap_or(frame)) * scale).contains(p));
        let mut peeking = down && self.press.as_ref().is_some_and(|p| p.started_peeking);
        let hover_at_rest = hover && self.glide.is_none();
        let cursor = self.hover_px;
        #[cfg(all(windows, not(test)))]
        let cursor = crate::platform::cursor().or(cursor);
        let rail_px = self.last_frame.unwrap_or(frame) * scale;
        let on_popup = self.glide.is_none() && on_popup(&ctx, &plugs.features, self.dock.edge, rail_px, cursor);
        // A grown rail stays grown, and a peeking one out, while the pointer is there: shrinking would take the pop-up
        // along. One at rest doesn't grow from it.
        let kept = on_popup && self.growth.shown;
        if self.dock.tucked && self.dock.peek && (hover_at_rest || kept) {
            let elapsed = time - *self.hover_since.get_or_insert(time);
            peeking |= elapsed >= 0.4;
            if !peeking {
                ctx.request_repaint_after(Duration::from_secs_f64(0.4 - elapsed));
            }
        } else {
            self.hover_since = None;
        }
        if self.selected.is_some() || (pressed && hover) {
            self.menu = None;
        }
        let open = self.selected.is_some() || self.menu.is_some();
        let in_use = hover_at_rest || kept || self.press.is_some() || open;
        let expanded = self
            .preview_expanded()
            .unwrap_or((!self.dock.tucked || peeking || open) && (in_use || self.dock.view == RailView::Expanded));
        if pressed
            && hover
            && let Some(point) = global
        {
            self.press = Some(Press {
                start: point,
                last: point,
                offset: pos2(point.x / scale, point.y / scale) - self.last_frame.unwrap_or(frame).min,
                started_peeking: peeking,
                samples: VecDeque::new(),
                dragged: false,
                started_in_flight: self.glide.is_some(),
            });
        }
        let mut release = None;
        if let Some(press) = &mut self.press {
            if let Some(point) = global {
                if !press.dragged && point.distance(press.start) >= scale * 4.0 {
                    press.dragged = true;
                    if press.started_in_flight {
                        self.glide = None;
                        // Start following the pointer from the capsule's drawn position, not its old press position.
                        press.offset = pos2(point.x / scale, point.y / scale) - self.last_frame.unwrap_or(frame).min;
                        press.samples.clear();
                    }
                }
                press.sample(time, point);
                press.last = point;
            }
            if released && press.dragged {
                // The pointer can be on the taskbar, outside every work area.
                let display = monitor_at(&self.displays, press.last);
                let target = monitor_at(screens, display.map_or(press.last, |d| d.center())).unwrap_or(home);
                let point = pos2(press.last.x / scale, press.last.y / scale);
                let velocity = press.velocity(time, scale);
                self.dock.drop_at(
                    dock::logical_rect(target, scale),
                    dock::logical_rect(display.unwrap_or(target), scale),
                    point,
                    velocity,
                );
                self.dock.monitor = Some(target.center());
                if self.dock.tucked {
                    self.hover_since = None;
                    ctx.request_repaint();
                }
                self.selected = None;
                let center = point - press.offset + self.last_frame.unwrap_or(frame).size() * 0.5;
                release = Some((center, velocity));
            }
        }
        let flight_press = self.press.as_ref().is_some_and(|p| p.started_in_flight);
        if !down {
            self.press = None;
        }
        let drag = self.press.as_ref().filter(|p| p.dragged);
        let area_px = drag
            .and_then(|p| monitor_at(screens, p.last))
            .unwrap_or_else(|| monitor_at(screens, self.dock.monitor.unwrap_or(fallback)).unwrap_or(home));
        let area = dock::logical_rect(area_px, scale);
        let vertical = self.dock.edge.vertical();
        let open = self.selected.is_some() || self.menu.is_some();
        let tucked = self.dock.tucked && !peeking && !open && self.preview_expanded().is_none();
        let ink = Ink { marks: &self.marks, palette, remaining: self.dock.remaining, in_use };
        let slots = slots(report, &plugs.features, &ink);
        let cup = slots.iter().any(|s| s.id == SlotId::Cup);
        let count = slots.len() - usize::from(cup);
        if count == 0 {
            (self.selected, self.menu) = (None, None);
            self.drop_pending |= self.dock != before;
            return None;
        }
        // What a rail of only what needs the user shows at rest is read again once the pointer and any card are off the
        // rail and its pop-ups: a ring that joined or left while the pointer is on a pop-up would move it.
        let needs: Vec<_> = slots.iter().map(|slot| (slot.id.clone(), slot.needs_you)).collect();
        let now = needing(&needs, &self.shown);
        let waits = self.dock.view == RailView::NeedsMe && now != self.shown;
        if !(in_use || on_popup) || !slots[..count].iter().any(|slot| self.shown.contains(&slot.id)) {
            self.shown = now;
        }
        if kept || (on_popup && waits) {
            // The pointer can leave where no window hears it, and a pop-up can get shorter under a still one.
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        // An open microphone is never hidden.
        if needs.contains(&(SlotId::Pet, Some(true))) && !self.shown.contains(&SlotId::Pet) {
            self.shown.push(SlotId::Pet);
        }
        let needs_me = self.dock.view == RailView::NeedsMe;
        let numbered = needs_me && !tucked;
        // Grown, it has every ring in every view.
        let shown: Vec<_> = slots.iter().map(|slot| expanded || !needs_me || self.shown.contains(&slot.id)).collect();
        let mut places = std::mem::take(&mut self.places);
        for (slot, &shown) in slots.iter().zip(&shown) {
            let known = places.iter().position(|(id, _)| *id == slot.id);
            let motion = known.map_or_else(|| Motion::at(shown), |i| places.swap_remove(i).1);
            self.places.push((slot.id.clone(), motion));
        }
        let duration = ui.style().animation_time;
        // Keep the drawn capsule's size during flight. A collapse at impact can cancel the rebound.
        if duration == 0.0 || self.last_frame.is_none() {
            (self.growth, self.faces) = (Motion::at(expanded), Motion::at(!tucked));
            self.numbers = Motion::at(numbered);
            for ((_, place), &shown) in self.places.iter_mut().zip(&shown) {
                *place = Motion::at(shown);
            }
            (self.captions, self.ticks) = (u8::from(expanded && !tucked) as f32, u8::from(tucked) as f32);
        } else if self.glide.is_none() && release.is_none() && !(flight_press && drag.is_some()) {
            // The Mac's times: numbers come as the growth ends and go before it shrinks; ticks come once the rings are out.
            let grown = expanded && !tucked;
            let dt = self.growth.step(expanded, time, 0.3).max(self.faces.step(!tucked, time, 0.35));
            let since = self.growth.since.max(self.faces.since);
            let (captions, ticks) = (&mut self.captions, &mut self.ticks);
            fade(captions, grown, since, time, dt, [0.195, 0.105, 0.075]);
            fade(ticks, tucked, self.faces.since, time, dt, [0.18, 0.16, 0.1]);
            self.numbers.step(numbered, time, 0.3);
            for ((_, place), &shown) in self.places.iter_mut().zip(&shown) {
                place.step(shown, time, 0.3);
            }
            let resting = |m: &Motion| m.value == m.goal();
            if !resting(&self.numbers) || !self.places.iter().all(|(_, place)| resting(place)) {
                ctx.request_repaint();
            }
            if !resting(&self.growth) || !resting(&self.faces) {
                ctx.request_repaint();
            } else {
                (*captions, *ticks) = (u8::from(grown) as f32, u8::from(tucked) as f32);
            }
        } else {
            (self.growth.last, self.faces.last, self.numbers.last) = (time, time, time);
            self.places.iter_mut().for_each(|(_, place)| place.last = time);
        }
        let (expansion, faces) = (self.growth.value, self.faces.value);
        let numbered_slot = |i: usize| matches!(slots[i].caption, Caption::Number(..));
        let metrics = |shape, presence: &dyn Fn(usize) -> f32| {
            let place = |i| Place { presence: presence(i), number: numbered_slot(i) };
            let rings: Vec<_> = (0..count).map(place).collect();
            rail_metrics(area, vertical, &rings, if cup { presence(count) } else { 0.0 }, shape)
        };
        let presence = |i: usize| self.places[i].1.value;
        // Stack by the final width so the layout doesn't switch halfway through growing.
        let full_stride = metrics(Shape::GROWN, &|_| 1.0).stride;
        let stacked = vertical || full_stride < 111.0;
        let shape = Shape { expansion, faces, numbers: self.numbers.value };
        let Metrics { size, cross, end, strides, cup: cup_length, .. } = metrics(shape, &presence);
        let docked = |size| {
            if self.fixed_window {
                pixel_aligned_frame(&self.dock, area_px, size, scale)
            } else {
                Rect::from_min_size(self.dock.origin(area, size), size)
            }
        };
        let capsule = docked(size);
        let full_size = whole_rail(area, vertical, count, cup);
        let host = if self.fixed_window { docked(full_size) } else { capsule };
        let min = area.min - host.min;
        let max = (area.max - host.max).max(min);
        let mut displacement = drag.map_or(Vec2::ZERO, |p| {
            (pos2(p.last.x / scale, p.last.y / scale) - p.offset - capsule.min).clamp(min, max)
        });
        if let Some((center, velocity)) = release {
            self.glide = Some(Glide {
                offset: (center - capsule.center()).clamp(min, max),
                velocity: velocity * (3200.0 / velocity.length().max(1.0)).min(1.0),
                started: time,
                last: time,
            });
        }
        let flying = self.glide.is_some();
        if let Some(glide) = &mut self.glide {
            if duration > 0.0 && !glide.step(time, self.dock.tucked, min, max) {
                displacement = glide.offset;
                ctx.request_repaint();
            } else {
                self.glide = None;
                ctx.request_repaint(); // Recheck a stationary pointer after landing.
            }
        }
        let desired = capsule.translate(displacement);
        let moving = drag.is_some() || flying;
        let settled = Shape {
            expansion: u8::from(expanded) as f32,
            faces: u8::from(!tucked) as f32,
            numbers: u8::from(numbered) as f32,
        };
        let target = metrics(settled, &|i| u8::from(shown[i]) as f32).size;
        // Some compositors coalesce native resizes. Animate the capsule inside a stable transparent window.
        let window = if self.fixed_window {
            // Windows can present the previous swap-chain frame after moving or resizing its window.
            host.translate(displacement)
        } else if size != target && drag.is_none() && self.glide.is_none() {
            let room = self.window_frame.unwrap_or(desired).size().max(target).max(size);
            Rect::from_min_size(self.dock.origin(area, room), room)
        } else {
            desired
        };
        let wrong_size = self.fixed_window && (actual.size() * scale).round() != (window.size() * scale).round();
        if wrong_size || self.window_frame.is_none_or(|r| (r.size() - window.size()).length() > 0.05) {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(window.size()));
        }
        let wrong_position = self.fixed_window && (frame.min * scale).round() != (window.min * scale).round();
        if wrong_position || self.window_frame.map(|r| r.min) != Some(window.min) {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(window.min));
        }
        self.window_frame = Some(window);
        let offset = if self.fixed_window {
            // The reported frame can still have the old DPI's dimensions while the resize is pending.
            // During flight the host and its contents travel together, even if the reported frame lags a move.
            let offset =
                if flying { capsule.min - host.min } else { desired.min - (frame.min * scale).round() / scale };
            offset.clamp(Vec2::ZERO, (actual.size() - capsule.size()).max(Vec2::ZERO))
        } else {
            capsule.min - docked(actual.size()).min
        };
        let bounds = Rect::from_min_size(actual.min + offset, capsule.size());
        let surface = bounds.intersect(actual);
        #[cfg(windows)]
        {
            let shown = if tucked { sliver_handle(self.dock.edge, bounds).intersect(actual) } else { surface };
            let clip = resting_clip(drag.is_some() || flying, size, target, full_size, shown, actual, scale);
            let presented = self.settled.presented(clip, ctx.cumulative_frame_nr());
            self.region.apply(if presented { clip } else { None });
            if clip.is_some() && !presented {
                ctx.request_repaint();
            }
            if !self.revealed {
                // A DPI hop can leave the real frame one or two physical pixels off after a resize.
                let near_dock = ((frame.min - window.min) * scale).round().abs().max_elem() <= 2.0
                    && ((actual.size() - window.size()) * scale).round().abs().max_elem() <= 2.0;
                if !near_dock || (clip.is_some() && !presented) {
                    ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
                    ctx.request_repaint();
                } else {
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    self.revealed = true;
                }
            }
        }
        self.last_frame = Some(desired);
        let radius = surface.size().min_elem() / 2.0;
        if !tucked && !moving {
            crate::themes::note_rail(&ctx, surface.size());
        }
        if let Some(dress) = palette.dress {
            crate::themes::surface(ui, surface, radius, None, dress);
        } else {
            ui.painter().rect_filled(surface, radius, palette.surface);
        }
        let letters = crate::themes::before_letters(ui);
        let mut anchors = Vec::with_capacity(slots.len());
        let mut open_card = None;
        let mut clicked = None;
        let ctrl = ctx.input(|i| i.modifiers.ctrl);
        // The rail never has the keyboard, so Windows doesn't tell it which keys are down.
        #[cfg(all(windows, not(test)))]
        let ctrl = ctrl || crate::platform::ctrl_down();
        let caption_opacity = self.captions.max(shape.numbers);
        // The cup is on the rail, or on its way.
        let cup_shown = cup && !tucked && (expanded || needs_me) && shown[count];
        let drawn = |i: usize| {
            let extent = strides.get(i).copied().unwrap_or(cup_length);
            extent > 0.0 && (i < count || caption_opacity * presence(count) > 0.0)
        };
        let ends = (0..slots.len()).filter(|&i| drawn(i)).fold((usize::MAX, 0), |(a, b), i| (a.min(i), b.max(i)));
        let mut start = end;
        for (index, slot) in slots.iter().enumerate() {
            let is_cup = slot.id == SlotId::Cup;
            let extent = strides.get(index).copied().unwrap_or(cup_length);
            let along = start + extent / 2.0;
            start += extent;
            let center = bounds.min + if vertical { vec2(cross / 2.0, along) } else { vec2(along, cross / 2.0) };
            if !drawn(index) {
                // One on its way already has its place, for a card or the countdown that comes with it.
                if if is_cup { cup_shown } else { shown[index] } {
                    anchors.push((slot.id.clone(), desired.min + (center - bounds.min)));
                }
                continue;
            }
            let (stride, presence) = (extent, presence(index));
            let mut anchor = center;
            let cell = if vertical { vec2(cross, extent) } else { vec2(extent, cross) };
            let mut rect = Rect::from_center_size(center, cell);
            let axis = usize::from(vertical);
            if index == ends.0 {
                rect.min[axis] = bounds.min[axis];
            }
            if index == ends.1 {
                rect.max[axis] = bounds.max[axis];
            }
            if tucked {
                rect = sliver_handle(self.dock.edge, rect);
            }
            let response = ui.interact(rect, ui.scope_id().with(&slot.id), Sense::click_and_drag());
            let action = if tucked { "Restore rings" } else { slot.action };
            let label = format!("{} · {action}. {}", slot.name, slot.value);
            response.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, &label));
            if response.has_focus() {
                ui.painter().rect_stroke(rect.shrink(1.0), 4, ui.visuals().selection.stroke, egui::StrokeKind::Inside);
            }
            if self.ticks > 0.0
                && let Some(Tick { length, color, dot }) = slot.tick
            {
                let axis = if vertical { Vec2::Y } else { Vec2::X };
                let tick = axis * (length.min(stride) / 2.0);
                let mut painter = ui.painter().clone();
                if slot.stale {
                    painter.set_opacity(palette.stale);
                }
                painter.multiply_opacity(self.ticks * presence);
                painter.line_segment([center - tick, center + tick], Stroke::new(3.0, color));
                if dot {
                    painter.circle_filled(center - tick - axis * 4.0, 2.0, palette.alert);
                }
            }
            if is_cup {
                let mut painter = ui.painter().clone();
                painter.multiply_opacity(caption_opacity * presence);
                (slot.paint)(&painter, center, shape.mix(CUP, SMALL_CUP, CUP).min(cross), &ink);
            } else if faces > 0.0 {
                let caption_fits = expansion > 0.0 && (vertical || full_stride >= 42.0);
                let offset = if !caption_fits {
                    Vec2::ZERO
                } else if stacked {
                    vec2(0.0, if vertical { -12.5 } else { -9.5 })
                } else {
                    vec2(-21.5, 0.0)
                };
                let diameter = egui::lerp(28.0..=if !vertical && stacked { 38.0 } else { 52.0 }, expansion);
                let mut painter = ui.painter().clone();
                painter.multiply_opacity(faces * presence);
                // Beside a small ring the number is as much closer as it's smaller, and only a number has that place.
                let number_at_rest = if numbered_slot(index) { shape.numbers * (1.0 - expansion) } else { 0.0 };
                let (small_offset, small_caption) =
                    if vertical { (vec2(0.0, -7.95), vec2(0.0, 15.6)) } else { (vec2(-13.75, 0.0), vec2(5.1, 0.0)) };
                let ring_center = center + offset * expansion + small_offset * number_at_rest;
                anchor = ring_center;
                let diameter = diameter.min(stride).min(cross);
                let swell = match slot.pulse {
                    Some((since, color)) if duration > 0.0 => {
                        let since = since.elapsed();
                        let swell = crate::plug::swell(since);
                        if since < Duration::from_secs(15) {
                            ctx.request_repaint_after(Duration::from_millis(33));
                        }
                        let glow = egui::Shadow {
                            offset: [0, 0],
                            blur: (diameter * 0.4 * swell) as u8,
                            spread: 0,
                            color: color.gamma_multiply(0.8 * swell),
                        };
                        let face = Rect::from_center_size(ring_center, Vec2::splat(diameter * 1.12));
                        painter.add(glow.as_shape(face, egui::CornerRadius::same((diameter * 0.56) as u8)));
                        swell
                    }
                    _ => 0.0,
                };
                (slot.paint)(&painter, ring_center, diameter * (1.0 + 0.08 * swell), &ink);
                let (caption_offset, align) = if stacked {
                    (vec2(0.0, if vertical { 29.0 } else { 19.0 }), Align2::CENTER_CENTER)
                } else {
                    (vec2(13.5, 0.0), Align2::LEFT_CENTER)
                };
                if let Caption::Button(name, paint) = &slot.caption
                    && caption_fits
                    && self.captions > 0.0
                {
                    let center = center + caption_offset + if stacked { Vec2::ZERO } else { vec2(12.0, 0.0) };
                    let hit = if stacked { vec2(52.0, 24.0) } else { vec2(24.0, 52.0) };
                    let hit = Rect::from_center_size(center, hit).intersect(rect);
                    let button = ui.interact(hit, response.id.with("caption"), Sense::click_and_drag());
                    button.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, *name));
                    painter.multiply_opacity(self.captions);
                    paint(&painter, center, 15.0, &ink);
                    if button.clicked() && release.is_none() && !flying && !flight_press {
                        clicked = Some((slot.id.clone(), Click::Caption));
                    }
                } else if let Caption::Number(text, color) = &slot.caption
                    && (caption_fits || number_at_rest > 0.0)
                    && caption_opacity > 0.0
                {
                    let color = if slot.stale { color.gamma_multiply(palette.stale) } else { *color };
                    // 10 points at rest, 15 grown; whole points between, so growing adds only a few sizes to the atlas.
                    let size = (self.caption_font.size - 5.0 * number_at_rest).round();
                    let font = FontId::new(size, self.caption_font.family.clone());
                    let label = painter.layout_no_wrap(text.clone(), font, color);
                    // On a full flat rail it goes from beside its small ring to below its large one.
                    let small_align = if vertical { Align2::CENTER_CENTER } else { Align2::LEFT_CENTER };
                    let at = |align: Align2, offset| align.anchor_size(center + offset, label.size()).min;
                    let pos = at(align, caption_offset).lerp(at(small_align, small_caption), number_at_rest);
                    let ink = label.mesh_bounds.translate(pos.to_vec2());
                    let next = ring_center + if vertical { vec2(0.0, stride) } else { vec2(stride, 0.0) };
                    let clearance = ink.distance_to_pos(ring_center).min(ink.distance_to_pos(next)) - diameter * 0.56;
                    let caption_bounds = if stacked { rect } else { bounds };
                    if caption_bounds.contains_rect(ink) && clearance > 0.0 {
                        painter.multiply_opacity(caption_opacity * clearance.min(1.0));
                        painter.galley(pos, label, color);
                    }
                }
            }
            if response.clicked() && release.is_none() && !flying && !flight_press {
                if tucked {
                    self.dock.tucked = false;
                    ctx.request_repaint();
                } else if let SlotId::Usage(id, pool) = &slot.id {
                    if response.clicked_by(egui::PointerButton::Primary) {
                        answer(Some(CardAsk::Toggle(slot.id.clone())), &mut self.selected);
                        ctx.request_repaint();
                    } else {
                        self.selected = None;
                        open_card = Some(Action::OpenCard(*id, pool.clone()));
                    }
                } else {
                    clicked = Some((slot.id.clone(), if ctrl { Click::Ctrl } else { Click::Primary }));
                }
            }
            anchors.push((slot.id.clone(), desired.min + (anchor - bounds.min)));
        }
        drop(slots);
        if let Some((slot, click)) = clicked
            && let Some((feature, host)) = plugs.owner(&slot, &ink)
        {
            feature.click(&slot, click, host);
            answer(host.card.take(), &mut self.selected);
            ctx.request_repaint();
        }
        // Anywhere on the rail opens its menu there, the cup and the ends included. A tucked rail only comes back out.
        let right = ctx.input(|i| i.pointer.interact_pos().filter(|_| i.pointer.secondary_clicked()));
        if let Some(at) = right.filter(|at| surface.contains(*at) && !tucked && !moving) {
            self.selected = None;
            self.menu = Some(RailMenu::new(desired.min + (at - bounds.min)));
            ctx.request_repaint();
        } else if self.selected.is_some() || moving {
            self.menu = None;
        }
        crate::themes::letters(ui, letters, palette);
        if palette.gloss {
            classic::finish(ui, surface, radius, &self.marks.gloss, true, None);
        } else {
            ui.painter().rect_stroke(surface, radius, Stroke::new(1.0, palette.border), egui::StrokeKind::Inside);
        }
        self.drop_pending |= self.dock != before;
        ctx.request_repaint_after(Duration::from_secs(60));
        if open_card.is_some() {
            return open_card;
        }
        let anchor_of = |id: &SlotId| anchors.iter().find(|(slot, _)| slot == id).map(|(_, anchor)| *anchor);
        let edge = self.dock.edge;
        let placement = |anchor: Pos2, neighbour| CardPlacement {
            area_px,
            rail_px: desired * scale,
            anchor_px: anchor * scale,
            edge,
            neighbour,
        };
        let axis = usize::from(vertical);
        // The other window as it was last drawn. One that is just opening has no length yet.
        let neighbour = |id: ViewportId, anchor: Pos2, countdown| {
            let length_px = ctx.input(|i| Some(i.raw.viewports.get(&id)?.inner_rect?.size()[axis] * scale))?;
            Some(Neighbour { length_px, anchor_px: anchor * scale, countdown })
        };
        let card = self.selected.as_ref().and_then(|s| Some((s.slot.clone(), anchor_of(&s.slot)?)));
        let Plugs { features, host, .. } = &mut *plugs;
        let card_like = match (&self.menu, &card) {
            (Some(menu), _) => Some((ViewportId::from_hash_of(MENU), menu.at)),
            (_, Some((_, anchor))) => Some((crate::usage::card_id(), *anchor)),
            _ => features.iter().find_map(|feature| match feature.popup()?.at {
                Spot::Slot(slot) => Some((popup_id(&slot), anchor_of(&slot)?)),
                Spot::Rail => None,
            }),
        };
        // Mid-air, on a tucked or peeking rail and with Reduce Motion it comes and goes at once.
        let animate = duration > 0.0 && !moving && !self.dock.tucked;
        let popup = rail_popup(features).map(|(i, popup)| (i, popup.width));
        let pill = Countdown::follow(&mut self.countdown, popup, time, animate);
        // It points at the cup, which the Mac puts it at too, or at the rail's middle while there's none.
        let middle = desired.center();
        let mut countdown_at = middle;
        if let Some(countdown) = &mut self.countdown {
            let cup = anchor_of(&SlotId::Cup).filter(|_| cup_shown);
            let target = cup.map_or(0.0, |cup| cup[axis] - middle[axis]);
            countdown_at[axis] += countdown.steer(target, time, animate);
            if countdown.shown && countdown_at[axis] != middle[axis] + target {
                ctx.request_repaint();
            }
        }
        let countdown_id = ViewportId::from_hash_of(COUNTDOWN);
        let countdown_beside = || neighbour(countdown_id, countdown_at, true).filter(|_| pill.is_some());
        if !moving {
            let mut show = |feature: &mut dyn Feature, window: Beside, anchor, neighbour| {
                crate::usage::beside(
                    ui,
                    placement(anchor, neighbour),
                    window,
                    #[cfg(windows)]
                    None,
                    &mut |ui| (false, feature.draw_popup(ui, host).ceil()),
                );
            };
            if let Some((countdown, pill)) = self.countdown.as_ref().zip(pill) {
                let window = countdown_window(&self.marks, self.dock, countdown.width, pill);
                let beside = card_like.and_then(|(id, anchor)| neighbour(id, anchor, false));
                show(features[countdown.feature].as_mut(), window, countdown_at, beside);
                if countdown.moving(time) {
                    ctx.request_repaint();
                }
            }
            for feature in features.iter_mut().filter(|_| card.is_none() && self.menu.is_none()) {
                if let Some(Popup { at: Spot::Slot(slot), width }) = feature.popup()
                    && let Some(anchor) = anchor_of(&slot)
                {
                    let window = Beside {
                        id: popup_id(&slot),
                        title: "Pulse pop-up",
                        width,
                        margin: 0,
                        ..Beside::card(&self.marks, self.dock)
                    };
                    show(feature.as_mut(), window, anchor, countdown_beside());
                }
            }
        }
        if let Some(menu) = &mut self.menu {
            let window = menu_window(&self.marks, self.dock);
            let margin = f32::from(window.margin);
            let mut view = self.dock.view;
            let mut quit = false;
            let close = crate::usage::beside(
                ui,
                placement(menu.at, countdown_beside()),
                window,
                #[cfg(windows)]
                Some(&mut menu.dismiss),
                &mut |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let mut done = false;
                    for (choice, title) in RailView::CHOICES {
                        if menu_item(ui, title, Some(choice == self.dock.view)) {
                            (view, done) = (choice, true);
                        }
                    }
                    for feature in features.iter_mut() {
                        done |= feature.rail_menu(ui, host);
                    }
                    ui.separator();
                    quit = menu_item(ui, "Quit Pulse", None);
                    (done || quit, (ui.min_rect().bottom() + margin).ceil())
                },
            );
            if close {
                self.menu = None;
                ctx.request_repaint();
            }
            if view != self.dock.view {
                self.dock.view = view;
                self.drop_pending = true;
            }
            if quit {
                return Some(Action::Quit);
            }
        }
        let Some((slot, anchor)) = card else {
            self.selected = None;
            return None;
        };
        let place = placement(anchor, countdown_beside());
        #[cfg(windows)]
        let dismiss = match self.preview.and_then(|preview| preview.card_index(count)) {
            None => self.selected.as_mut().map(|s| &mut s.dismiss),
            Some(_) => None,
        };
        let mut refresh = false;
        let mut close = true;
        if let SlotId::Usage(id, pool) = &slot {
            let provider = report.providers.iter().find(|p| p.id == *id);
            if let Some((provider, ring)) = provider.and_then(|p| Some((p, p.rings.iter().find(|r| r.pool == *pool)?)))
            {
                (close, refresh) = crate::usage::card(
                    ui,
                    Reading { provider, ring, remaining: self.dock.remaining },
                    plugs,
                    place,
                    &self.marks,
                    report.refreshing,
                    self.dock,
                    #[cfg(windows)]
                    dismiss,
                );
            }
        } else if let Some((feature, host)) = plugs.owner(&slot, &ink) {
            let window = Beside {
                width: feature.card_width(&slot),
                types: feature.card_types(&slot),
                ..Beside::card(&self.marks, self.dock)
            };
            let margin = f32::from(window.margin);
            close = crate::usage::beside(
                ui,
                place,
                window,
                #[cfg(windows)]
                dismiss,
                &mut |ui| (false, (feature.card(&slot, ui, host) + margin).ceil()),
            );
        }
        if close {
            self.selected = None;
            ctx.request_repaint();
        }
        refresh.then_some(Action::Refresh)
    }

    /// Tells the features which card is open now, and gives the keyboard back once no open card holds it. Run after
    /// `draw`, and after `hide`.
    pub fn settle(&mut self, plugs: &mut Plugs, dark: bool) {
        let ink = self.ink(dark);
        let open = self.open_card();
        plugs.card_is(open, &ink);
        let types = open.is_some_and(|slot| plugs.owner(slot, &ink).is_some_and(|(f, _)| f.card_types(slot)));
        #[cfg(windows)]
        if self.typing && !types {
            crate::platform::return_keyboard(crate::usage::CARD_TITLE);
        }
        self.typing = types;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plug::{Wake, tests::Sample};
    use egui::{Event, Modifiers, PointerButton, RawInput};
    use pulse_core::{Scenario, StubService, UsageService};
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;
    use std::time::SystemTime;

    #[test]
    fn first_flight_step_matches_the_mac_springs_at_release_speed() {
        // Spring.update on macOS, starting 130 points out at -2900 points per second.
        for (tucked, offset, velocity) in [(false, 85.67407, -2424.191), (true, 89.3865, -2024.4836)] {
            let mut flight = Glide { offset: vec2(130.0, 0.0), velocity: vec2(-2900.0, 0.0), started: 0.0, last: 0.0 };
            assert!(!flight.step(1.0 / 60.0, tucked, Vec2::ZERO, vec2(1000.0, 1000.0)));
            assert!((flight.offset.x - offset).abs() < 0.001);
            assert!((flight.velocity.x - velocity).abs() < 0.01);
        }
    }

    #[test]
    fn release_velocity_ignores_jitter_and_a_paused_throw() {
        let mut press = Press {
            start: Pos2::ZERO,
            last: Pos2::ZERO,
            offset: Vec2::ZERO,
            started_peeking: false,
            samples: Default::default(),
            dragged: true,
            started_in_flight: false,
        };
        press.sample(1.0, pos2(150.0, 0.0));
        press.sample(1.001, pos2(152.0, 0.0));
        assert_eq!(press.velocity(1.001, 1.0), Vec2::ZERO);
        press.sample(1.051, pos2(72.0, 0.0));
        let moving = press.velocity(1.051, 1.0);
        assert!(moving.x < -500.0);
        press.sample(1.151, pos2(72.0, 0.0));
        assert_eq!(press.velocity(1.151, 1.0), moving);
        press.sample(1.3, pos2(72.0, 0.0));
        assert_eq!(press.velocity(1.3, 1.0), Vec2::ZERO);

        press.sample(1.41, pos2(120.0, 0.0));
        press.sample(1.51, pos2(20.0, 0.0));
        assert!((press.velocity(1.51, 1.0).x + 1000.0).abs() < 0.01);

        press.samples.clear();
        press.sample(2.0, pos2(150.0, 0.0));
        press.sample(2.13, pos2(20.0, 0.0));
        assert_eq!(press.velocity(2.13, 1.0), Vec2::ZERO);
    }

    macro_rules! test_both_windows {
        ($($test:ident),+ $(,)?) => {
            mod fixed { $(#[test] fn $test() { super::$test(true); })+ }
            mod resizing { $(#[test] fn $test() { super::$test(false); })+ }
        };
    }

    #[test]
    fn clipping_waits_for_a_new_frame_even_with_multiple_layout_passes() {
        let compact = Some([26, 130, 66, 308]);
        let mut settled = SettledFrame::default();
        assert!(!settled.presented(compact, 20));
        assert!(!settled.presented(compact, 20));
        assert!(settled.presented(compact, 21));
        assert!(!settled.presented(None, 22));
        assert!(!settled.presented(compact, 23));
        assert!(settled.presented(compact, 24));
    }

    #[test]
    fn compact_capsules_are_clipped_only_at_rest() {
        let compact = vec2(44.0, 208.0);
        let expanded = vec2(76.0, 465.0);
        let surface = Rect::from_min_size(pos2(0.0, 128.5), compact);
        let host = Rect::from_min_size(Pos2::ZERO, expanded);
        assert_eq!(resting_clip(true, compact, compact, expanded, surface, host, 2.0), None);
        assert_eq!(resting_clip(false, compact, compact, expanded, surface, host, 2.0), Some([0, 257, 88, 673]));
    }

    #[test]
    fn capsule_has_the_mac_end_and_side_insets_for_one_or_many_rings() {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(1710.0, 1107.0));
        for count in [1, 5, 8] {
            for vertical in [true, false] {
                for expanded in [false, true] {
                    let shape = Shape { expansion: u8::from(expanded) as f32, ..Shape::GROWN };
                    let rings = vec![Place { presence: 1.0, number: true }; count];
                    let Metrics { size, stride, cross, .. } = rail_metrics(area, vertical, &rings, 0.0, shape);
                    let (item, diameter, end, side) = match (expanded, vertical) {
                        (false, _) => (28.0, 28.0, 14.0, 8.0),
                        (true, true) => (77.0, 52.0, 16.0, 12.0),
                        (true, false) => (95.0, 52.0, 20.0, 12.0),
                    };
                    let along = if vertical { size.y } else { size.x };
                    assert_eq!(along - (count - 1) as f32 * stride - item, 2.0 * end);
                    assert_eq!(cross - diameter, 2.0 * side);
                }
            }
        }
    }

    #[test]
    fn initial_window_uses_expanded_geometry_on_the_saved_monitor() {
        let screens = [
            Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1040.0)),
            Rect::from_min_size(pos2(-1600.0, 0.0), vec2(1600.0, 900.0)),
        ];
        let mut rail = Rail::new(&egui::Context::default(), Some(screens[1].center()), Dock::default());
        let frame = rail.initial_window(&screens, 1.25, (5, false)).unwrap() * 1.25;
        assert_eq!(frame.round(), Rect::from_min_size(pos2(-115.0, 160.0), vec2(95.0, 581.0)));
        rail.revealed = true;
        assert!(rail.initial_window(&screens, 1.25, (5, false)).is_none());
    }

    #[test]
    fn docked_capsules_and_regions_fit_the_work_area_in_physical_pixels() {
        use dock::Edge::*;
        for scale in [1.0, 1.25, 1.5, 2.25] {
            for edge in [Left, Right, Top, Bottom] {
                for origin in [Pos2::ZERO, pos2(-1920.0, -1040.0)] {
                    let area = Rect::from_min_size(origin, vec2(1920.0, 1040.0));
                    let full = whole_rail(area / scale, edge.vertical(), 5, false);
                    for fraction in [0.0, 0.5, 1.0] {
                        let dock = Dock { edge, fraction, ..Dock::default() };
                        let host = pixel_aligned_frame(&dock, area, full, scale);
                        let host_px = Rect::from_min_size((host.min * scale).round(), (host.size() * scale).round());
                        assert!(area.contains_rect(host_px));
                        for (cross, length) in [(44.0, 208.0), (9.0, 128.0)] {
                            let size = if edge.vertical() { vec2(cross, length) } else { vec2(length, cross) };
                            let capsule = pixel_aligned_frame(&dock, area, size, scale);
                            let px = (capsule * scale).round();
                            assert!(host_px.contains_rect(px));
                            let gap = match edge {
                                Left => px.left() - area.left(),
                                Right => area.right() - px.right(),
                                Top => px.top() - area.top(),
                                Bottom => area.bottom() - px.bottom(),
                            };
                            assert_eq!(gap, (16.0 * scale).round());
                            let actual = Rect::from_min_size(Pos2::ZERO, host.size());
                            let surface = capsule.translate(-host.min.to_vec2());
                            let [l, t, r, b] = resting_clip(false, size, size, full, surface, actual, scale).unwrap();
                            let clip = Rect::from_min_max(pos2(l as f32, t as f32), pos2(r as f32, b as f32))
                                .translate(host_px.min.to_vec2());
                            assert!(host_px.contains_rect(clip) && clip.contains_rect(px));
                            if scale == 1.0 && edge == Right && fraction == 0.5 && origin == Pos2::ZERO {
                                assert_eq!(
                                    [l, t, r, b],
                                    if cross == 44.0 { [32, 128, 76, 336] } else { [67, 168, 76, 296] }
                                );
                            }
                            assert_eq!(resting_clip(false, size, full, full, surface, actual, scale), None);
                            assert_eq!(resting_clip(false, full, full, full, actual, actual, scale), None);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn dpi_hops_repair_actual_size_and_clip_while_the_resize_is_pending() {
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let full = vec2(76.0, 465.0);
        let area = Rect::from_min_size(Pos2::ZERO, vec2(3840.0, 2160.0));
        for hops in [&[1.25, 2.50][..], &[1.25, 1.50, 1.75], &[1.10, 1.50, 2.25]] {
            let mut physical = (full * hops[0]).round();
            for pair in hops.windows(2) {
                physical = (physical / pair[0] * pair[1]).round();
            }
            let scale = *hops.last().unwrap();
            let expected = (full * scale).round();
            assert_ne!(physical, expected);
            for tucked in [false, true] {
                let size = if tucked { vec2(9.0, 128.0) } else { vec2(44.0, 208.0) };
                let ctx = egui::Context::default();
                let mut rail = Rail::new(&ctx, None, Dock { tucked, ..Dock::default() });
                rail.fixed_window = true;
                let host = pixel_aligned_frame(&rail.dock, area, full, scale);
                rail.window_frame = Some(host);
                for (physical, drift_px) in
                    [(physical, Vec2::ZERO), (expected, vec2(1.0, -2.0)), (expected, Vec2::ZERO)]
                {
                    let actual = Rect::from_min_size(Pos2::ZERO, physical / scale);
                    let host_origin = host.min + drift_px / scale;
                    let mut input = RawInput { screen_rect: Some(actual), ..Default::default() };
                    let vp = input.viewports.get_mut(&ViewportId::ROOT).unwrap();
                    vp.native_pixels_per_point = Some(scale);
                    vp.inner_rect = Some(actual.translate(host_origin.to_vec2()));
                    let mut out = ctx.run_ui(input, |ui| {
                        rail.show(ui, &report, &[area]);
                    });
                    out.textures_delta.clear();
                    let cmds = &out.viewport_output[&ViewportId::ROOT].commands;
                    assert_eq!(cmds.contains(&ViewportCommand::OuterPosition(host.min)), drift_px != Vec2::ZERO);
                    assert_eq!(
                        cmds.iter().any(
                            |cmd| matches!(cmd, ViewportCommand::InnerSize(v) if (*v * scale).round() == expected)
                        ),
                        physical != expected,
                        "{scale}x physical={physical:?} expected={expected:?} cmds={cmds:?} window={:?}",
                        rail.window_frame
                    );
                    let surface = out
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Rect(r)
                                if r.fill == Palette::of(rail.dock.look, ctx.theme() == egui::Theme::Dark).surface =>
                            {
                                Some(r.rect)
                            }
                            _ => None,
                        })
                        .unwrap();
                    let [l, t, r, b] = resting_clip(false, size, size, full, surface, actual, scale).unwrap();
                    assert!(l > 0 && t > 0 && r <= physical.x as i32 && b <= physical.y as i32);
                    let gap = if tucked { 0.0 } else { (16.0 * scale).round() };
                    assert_eq!((surface.right() * scale).round() + (host_origin.x * scale).round(), area.right() - gap);
                }
            }
        }
    }

    test_both_windows!(
        a_thrown_rail_rebounds_but_a_tuck_or_reduced_motion_does_not,
        a_midrange_throw_presses_into_the_dock_gap_before_collapsing,
        it_takes_a_drag_to_catch_the_flight,
        flight_click_leaves_the_rail_moving_and_the_card_closed,
        a_pressed_ring_defers_the_landed_dock_save,
        expanding_and_collapsing_keep_each_docked_edge_fixed,
        click_during_expansion_opens_the_ring_on_each_edge,
        stationary_hover_survives_resize_without_another_pointer_event,
        slow_push_to_retuck_starts_a_fresh_hover_delay,
        fast_drag_keeps_a_peeked_rail_under_the_pointer_until_release,
        dragging_low_on_a_vertical_rail_keeps_the_window_on_the_destination_screen,
        hover_expansion_rounds_the_current_frame_while_waiting_for_the_resize,
        desktop_ring_buttons_expose_each_pools_core_sentence_and_health,
        tucked_rail_draws_only_known_ticks_and_only_distinct_limit_badges,
        hover_push_to_tuck_and_click_to_restore,
    );

    #[test]
    fn expanded_horizontal_rail_shows_all_five_full_percentages() {
        let mut report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        for provider in &mut report.providers {
            for window in &mut provider.windows {
                window.percent_used = Some(0.0);
            }
        }
        let area = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        for edge in [dock::Edge::Top, dock::Edge::Bottom] {
            let ctx = egui::Context::default();
            let mut rail = Rail::new(&ctx, None, Dock { edge, remaining: true, ..Dock::default() });
            rail.set_preview(Some(crate::preview::Preview::Expanded), &report);
            let frame = rail.initial_window(&[area], 1.0, (5, false)).unwrap();
            let local = Rect::from_min_size(Pos2::ZERO, frame.size());
            let mut input = RawInput { screen_rect: Some(local), ..Default::default() };
            input.viewports.get_mut(&ViewportId::ROOT).unwrap().inner_rect = Some(frame);
            let mut out = ctx.run_ui(input, |ui| {
                rail.show(ui, &report, &[area]);
            });
            out.textures_delta.clear();
            let captions: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == "100%" => Some(t.visual_bounding_rect()),
                    _ => None,
                })
                .collect();
            assert_eq!(captions.len(), 5, "{edge:?}");
            assert!(captions.iter().all(|r| local.contains_rect(*r)));
            let outer_rings: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Path(arc) if arc.closed && arc.stroke.width == 52.0 * 0.12 => {
                        Some(arc.visual_bounding_rect())
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(outer_rings.len(), 5);
            assert!(captions.iter().all(|c| outer_rings.iter().all(|r| !c.intersects(*r))));
        }
    }

    fn expanding_and_collapsing_keep_each_docked_edge_fixed(fixed_window: bool) {
        use dock::Edge::*;
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        for (edge, width) in [(Left, 1200.0), (Right, 1200.0), (Top, 1200.0), (Bottom, 1200.0), (Top, 420.0)] {
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(width, 900.0));
            let ctx = egui::Context::default();
            let mut rail = Rail::new(&ctx, None, Dock { edge, ..Dock::default() });
            rail.fixed_window = fixed_window;
            let mut widths = Vec::new();
            for step in 0..80 {
                let expanded = (1..40).contains(&step);
                rail.set_preview(
                    Some(if expanded { crate::preview::Preview::Expanded } else { crate::preview::Preview::Collapsed }),
                    &report,
                );
                let time = f64::from(step) / 60.0 + if step > 0 { 60.0 } else { 0.0 };
                let compact = if edge.vertical() { vec2(44.0, 208.0) } else { vec2(208.0, 44.0) };
                let host = rail.window_frame.unwrap_or(Rect::from_min_size(rail.dock.origin(screen, compact), compact));
                let mut input = RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, host.size())),
                    ..Default::default()
                };
                input.viewports.get_mut(&ViewportId::ROOT).unwrap().inner_rect = Some(host);
                let mut out = ctx.run_ui(input, |ui| {
                    rail.show(ui, &report, &[screen]);
                });
                out.textures_delta.clear();
                let frame = rail.last_frame.unwrap();
                let palette = Palette::of(rail.dock.look, ctx.theme() == egui::Theme::Dark);
                let tracks: Vec<_> = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Path(p)
                            if p.closed
                                && matches!(p.stroke.color, egui::epaint::ColorMode::Solid(color) if color == palette.track) =>
                        {
                            Some(p.visual_bounding_rect())
                        }
                        _ => None,
                    })
                    .collect();
                let captions: Vec<_> = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.job.text.ends_with('%') => Some(t.visual_bounding_rect()),
                        _ => None,
                    })
                    .collect();
                assert_eq!(tracks.len(), 5);
                assert!(captions.iter().all(|c| tracks.iter().all(|r| !c.intersects(*r))));
                if step == 39 {
                    assert_eq!(captions.len(), 5);
                } else if frame.size().min_elem() < 55.0 {
                    assert!(captions.is_empty());
                }
                if step > 0 && fixed_window {
                    assert_eq!(rail.window_frame, Some(host), "{edge:?} frame {step}");
                    assert!(!out.viewport_output[&ViewportId::ROOT].commands.iter().any(|command| matches!(
                        command,
                        ViewportCommand::InnerSize(_) | ViewportCommand::OuterPosition(_)
                    )));
                }
                if step > 0 && (fixed_window || step == 6 || step == 46) {
                    let surface = out
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Rect(rect) if rect.fill == palette.surface => {
                                Some(rect.rect.translate(host.min.to_vec2()))
                            }
                            _ => None,
                        })
                        .unwrap();
                    assert!((surface.min - frame.min).length() < 0.001);
                    assert!((surface.max - frame.max).length() < 0.001);
                }
                let gap = match edge {
                    Left => frame.left() - screen.left(),
                    Right => screen.right() - frame.right(),
                    Top => frame.top() - screen.top(),
                    Bottom => screen.bottom() - frame.bottom(),
                };
                assert!((gap - 16.0).abs() < 0.001);
                widths.push(if edge.vertical() { frame.width() } else { frame.height() });
            }
            assert_eq!(widths[0], widths[79]);
            assert_eq!(widths[39], 76.0);
            assert!(widths[0] < widths[6] && widths[6] < widths[39]);
            assert!(widths[79] < widths[46] && widths[46] < widths[39]);
        }
    }

    #[test]
    fn growth_and_its_numbers_keep_the_macs_times() {
        // SwiftUI's smooth(0.3) has gone 1 - (1 + w t) exp(-w t) of the way, w = 2 pi / 0.3, however the frames fall.
        for frames in [1, 7, 60] {
            let mut growth = Motion::at(false);
            let mut captions = 0.0;
            assert_eq!(growth.step(true, 100.0, 0.3), 0.0, "the time at rest doesn't count");
            for i in 1..=frames {
                let now = 100.0 + 0.15 * f64::from(i) / f64::from(frames);
                let dt = growth.step(true, now, 0.3);
                fade(&mut captions, true, growth.since, now, dt, [0.195, 0.105, 0.075]);
            }
            assert!((growth.value - 0.8210).abs() < 0.001, "{} in {frames}", growth.value);
            assert_eq!(captions, 0.0);
            for (now, expected) in [(100.195, 0.0), (100.2475, 0.5), (100.3, 1.0)] {
                let dt = growth.step(true, now, 0.3);
                fade(&mut captions, true, growth.since, now, dt, [0.195, 0.105, 0.075]);
                assert!((captions - expected).abs() < 0.001, "{captions} at {now}");
            }
            growth.step(true, 100.5, 0.3);
            assert_eq!(growth.value, 1.0);
            growth.step(false, 200.0, 0.3);
            let dt = growth.step(false, 200.075, 0.3);
            fade(&mut captions, false, growth.since, 200.075, dt, [0.195, 0.105, 0.075]);
            assert!(captions < 0.001 && growth.value > 0.5, "the numbers are gone before the rail has shrunk");
        }
    }

    #[test]
    fn the_countdown_springs_out_of_the_rail_and_fades_back_into_it() {
        let mut state = None;
        let mut at = |popup: Option<(usize, f32)>, now| Countdown::follow(&mut state, popup, now, true);
        let there = Some((0, 160.0));
        assert_eq!(at(None, 0.0), None);
        assert_eq!(at(there, 1.0), Some(Pill { scale: 0.5, opacity: 1.0 }));
        // The spring is at its furthest half a turn in, 4.6% past its end: exp(-pi * 0.7 / sqrt(1 - 0.7²)).
        let peak = 1.0 + 0.45 / 2.0 / (1.0_f64 - 0.49).sqrt();
        assert!((at(there, peak).unwrap().scale - 1.023).abs() < 0.0005);
        assert_eq!(at(there, 1.8), Some(Pill::FULL));
        assert_eq!(at(None, 30.0), Some(Pill::FULL));
        let leaving = at(None, 30.1).unwrap();
        assert!((0.5..1.0).contains(&leaving.scale) && (leaving.scale - 0.5 - leaving.opacity / 2.0).abs() < 1e-6);
        let back = at(there, 30.1).unwrap();
        assert!((back.scale - leaving.scale).abs() < 1e-6, "one that returns grows from where it was");
        at(None, 40.0);
        assert_eq!(at(None, 40.9), None);

        assert_eq!(Countdown::follow(&mut state, there, 50.0, false), Some(Pill::FULL), "at once");
        assert_eq!(Countdown::follow(&mut state, None, 51.0, false), None);
    }

    #[test]
    fn the_countdown_stands_at_the_right_edge_while_the_rings_are_hidden() {
        use crate::plug::tests::Sample;
        let ctx = egui::Context::default();
        let rail = Rail::new(&ctx, None, Dock { edge: dock::Edge::Left, ..Dock::default() });
        let area = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        let quiet = crate::plug::tests::plugs(&ctx, vec![Box::new(Sample::new(SlotId::Cup))]);
        assert!(rail.detached_popup(&quiet, area, 1.0).is_none());
        let countdown = Sample { popup: Some(Spot::Rail), ..Sample::new(SlotId::Cup) };
        let mut plugs = crate::plug::tests::plugs(&ctx, vec![Box::new(countdown)]);
        let (i, place, width) = rail.detached_popup(&plugs, area, 1.0).unwrap();
        let mut window = None;
        ctx.run_ui(Default::default(), |ui| {
            let mut draw = |ui: &mut Ui| (false, plugs.features[i].draw_popup(ui, &mut plugs.host));
            window = Some(crate::usage::beside_window(ui, &place, &rail.detached_window(width), &mut draw).0);
        })
        .textures_delta
        .clear();
        let window = window.unwrap();
        let frame = Rect::from_min_size(window.position.unwrap(), window.inner_size.unwrap());
        assert_eq!(frame.right(), 1200.0 - 16.0);
        assert!((frame.center().y - 450.0).abs() < 0.01);
    }

    #[test]
    fn features_rings_take_their_places_around_the_usage_rings_and_open_their_cards() {
        use crate::plug::tests::Sample;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::set_reduced_motion(&ctx, true);
        let mut rail = Rail::new(&ctx, None, Dock::default());
        let battery = Sample { popup: Some(Spot::Slot(SlotId::Battery)), ..Sample::new(SlotId::Battery) };
        let log = battery.log.clone();
        let countdown = Sample { popup: Some(Spot::Rail), ..Sample::new(SlotId::Cup) };
        let mut plugs = crate::plug::tests::plugs(
            &ctx,
            vec![Box::new(countdown), Box::new(battery), Box::new(Sample::new(SlotId::Agents))],
        );
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        assert_eq!(rail.count(true, &report, &plugs), (7, true));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        let mut time = 0.0;
        // The rail's buttons from the top, and how many cards and pop-ups there are.
        let mut frame = |rail: &mut Rail, plugs: &mut Plugs, inside: bool, event: Option<Event>| {
            time += 0.1;
            let window = rail.window_frame.unwrap_or(screen);
            let mut input = RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, window.size())),
                ..Default::default()
            };
            input.viewports.get_mut(&ViewportId::ROOT).unwrap().inner_rect = Some(window);
            if inside {
                input.events.push(Event::PointerMoved(rail.last_frame.unwrap().center() - window.min.to_vec2()));
            }
            input.events.extend(event);
            let mut out = ctx.run_ui(input, |ui| {
                rail.draw(ui, &report, plugs, &[screen]);
                rail.settle(plugs, true);
            });
            out.textures_delta.clear();
            let shown = |text: &str| {
                let shapes = crate::palette::tests::painted_shapes(&out);
                shapes.iter().filter(|s| matches!(s, egui::Shape::Text(t) if t.galley.text() == text)).count()
            };
            let shown = (shown("Sample card"), shown("Sample pop-up"));
            let tree = out.platform_output.accesskit_update.unwrap();
            let mut rings: Vec<_> = tree
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == Role::Button && n.label().is_some_and(|l| l.contains(" · ")))
                .map(|(id, n)| (*id, n.label().unwrap().to_owned(), n.bounds().unwrap()))
                .collect();
            rings.sort_by(|a, b| a.2.y0.total_cmp(&b.2.y0));
            (rings, shown)
        };
        frame(&mut rail, &mut plugs, false, None);
        let (rest, _) = frame(&mut rail, &mut plugs, false, None);
        assert_eq!(rest.len(), 7, "the cup waits for the rail to grow");
        frame(&mut rail, &mut plugs, true, None);
        let (grown, shown) = frame(&mut rail, &mut plugs, true, None);
        let samples: Vec<_> = grown.iter().map(|(_, label, _)| label.starts_with("Sample")).collect();
        assert_eq!(samples, [true, false, false, false, false, false, true, true]);
        assert_eq!(shown, (0, 2));
        assert!(grown.windows(2).all(|w| w[0].2.y1 <= w[1].2.y0 + 0.01), "{grown:?}");

        frame(&mut rail, &mut plugs, true, Some(crate::tests::click(grown[6].0)));
        let (_, shown) = frame(&mut rail, &mut plugs, true, None);
        assert_eq!(rail.open_card(), Some(&SlotId::Battery));
        assert_eq!(shown, (1, 1), "the ring's own pop-up gives way to the card, the rail's stays");
        frame(&mut rail, &mut plugs, true, Some(crate::tests::click(grown[6].0)));
        assert_eq!(rail.open_card(), None);
        assert_eq!(*log.lock().unwrap(), ["Primary", "card true", "Primary", "card false"]);
    }

    #[test]
    fn a_rail_of_only_what_needs_the_user_keeps_its_first_ring_and_adds_what_does() {
        use SlotId::*;
        let claude = || Usage(ProviderId::Claude, None);
        let shown = |rail: &[(SlotId, Option<bool>)], before: &[SlotId]| needing(rail, before);
        let three = |agents, inbox, usage| [(Agents, agents), (Inbox, inbox), (claude(), usage)];
        let (no, yes) = (Some(false), Some(true));
        // The Mac's own cases (Checks/InboxChecks.swift).
        assert_eq!(shown(&three(no, no, no), &[]), [Agents]);
        assert_eq!(shown(&three(yes, no, no), &[]), [Agents]);
        assert_eq!(shown(&three(no, yes, no), &[]), [Agents, Inbox]);
        assert_eq!(shown(&three(yes, yes, yes), &[]), [Agents, Inbox, claude()]);
        assert_eq!(shown(&three(yes, no, yes), &[Agents, Inbox, claude()]), [Agents, claude()], "answered: it leaves");
        assert_eq!(shown(&three(no, None, no), &[Agents, Inbox]), [Agents, Inbox], "can't be read: as it was");
        assert_eq!(shown(&three(no, None, no), &[Agents]), [Agents]);
        assert_eq!(shown(&[(Inbox, no), (claude(), no)], &[Agents]), [Inbox], "no agents ring: the next one stays");
        assert!(shown(&[], &[Agents]).is_empty());
        // The pet leads this rail, but it isn't the one that stays while another ring is there.
        assert_eq!(shown(&[(Pet, no), (Agents, no), (Battery, no)], &[]), [Agents]);
        assert_eq!(shown(&[(Pet, no), (Battery, no), (Cup, no)], &[]), [Battery]);
        assert_eq!(shown(&[(Pet, no), (Cup, no)], &[]), [Pet]);
        assert_eq!(shown(&[(Pet, yes), (Agents, no), (Cup, yes)], &[]), [Pet, Agents, Cup]);
    }

    /// The rail on a made-up screen, with a feature for each ring named and the accounts of a report.
    struct Bench {
        ctx: egui::Context,
        rail: Rail,
        plugs: Plugs,
        report: UsageReport,
        time: f64,
        screen: Rect,
        cursor: Option<Pos2>,
        /// Where the windows last heard it was: they hear of moves only.
        heard: Option<Pos2>,
        out: egui::FullOutput,
        windows: Rc<RefCell<HashMap<ViewportId, Window>>>,
    }

    /// A window beside the rail, as the screen has it.
    #[derive(Clone)]
    struct Window {
        frame: Rect,
        texts: Vec<String>,
        /// The corners of its outline and tail, on the screen.
        corners: Vec<Pos2>,
        buttons: Vec<(egui::accesskit::NodeId, egui::accesskit::Node)>,
        /// For its next frame.
        events: Vec<Event>,
    }

    /// Runs the windows beside the rail as the screen would, at the size and place they ask for.
    fn run_windows(ctx: &egui::Context) -> Rc<RefCell<HashMap<ViewportId, Window>>> {
        let windows = Rc::new(RefCell::new(HashMap::<_, Window>::new()));
        let kept = windows.clone();
        ctx.set_embed_viewports(false);
        egui::Context::set_immediate_viewport_renderer(move |ctx, mut viewport| {
            let id = viewport.ids.this;
            let before = kept.borrow_mut().remove(&id);
            let builder = &viewport.builder;
            let placed = builder.position.zip(builder.inner_size).map(|(at, size)| Rect::from_min_size(at, size));
            let frame = before.as_ref().map(|w| w.frame).or(placed).unwrap();
            let mut input = RawInput {
                viewport_id: id,
                time: Some(ctx.input(|i| i.time)),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, frame.size())),
                events: before.map(|w| w.events).unwrap_or_default(),
                ..Default::default()
            };
            let info =
                egui::ViewportInfo { parent: Some(viewport.ids.parent), inner_rect: Some(frame), ..Default::default() };
            input.viewports.insert(id, info);
            let mut out = ctx.run_ui(input, |ui| (viewport.viewport_ui_cb)(ui));
            out.textures_delta.clear();
            let shapes = crate::palette::tests::painted_shapes(&out);
            let text = |s: &&egui::Shape| match s {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            };
            let texts = shapes.iter().filter_map(text).collect();
            let corners =
                shapes.iter().filter_map(|s| if let egui::Shape::Path(p) = s { Some(&p.points) } else { None });
            let corners = corners.flatten().map(|p| *p + frame.min.to_vec2()).collect();
            let nodes = out.platform_output.accesskit_update.map(|tree| tree.nodes).unwrap_or_default();
            let buttons = nodes.into_iter().filter(|(_, n)| n.label().is_some()).collect();
            kept.borrow_mut().insert(id, Window { frame, texts, corners, buttons, events: Vec::new() });
        });
        windows
    }

    const SCREEN: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1600.0, 1200.0));

    impl Bench {
        fn new(dock: Dock, scenario: Scenario) -> Self {
            let ctx = egui::Context::default();
            crate::set_reduced_motion(&ctx, true);
            let mut rail = Rail::new(&ctx, None, dock);
            rail.fixed_window = true;
            let plugs = crate::plug::tests::plugs(&ctx, Vec::new());
            let report = StubService::new(scenario, Duration::ZERO).report(SystemTime::now());
            ctx.enable_accesskit();
            let windows = run_windows(&ctx);
            let (cursor, heard) = (None, None);
            let out = Default::default();
            Self { ctx, rail, plugs, report, time: 0.0, screen: SCREEN, cursor, heard, out, windows }
        }

        fn at(edge: dock::Edge, fraction: f32, view: RailView) -> Self {
            Self::new(Dock { edge, fraction, view, ..Dock::default() }, Scenario::Typical)
        }

        fn plug(&mut self, samples: Vec<Sample>) -> &mut Self {
            self.plugs.features = samples.into_iter().map(|s| Box::new(s) as Box<dyn Feature>).collect();
            self
        }

        /// A rail of the samples alone, which stays short when it's grown.
        fn no_accounts(&mut self) -> &mut Self {
            self.report.providers.clear();
            self
        }

        fn window(&self, id: ViewportId) -> Option<Window> {
            self.windows.borrow().get(&id).cloned()
        }

        fn countdown(&self) -> Option<Window> {
            self.window(ViewportId::from_hash_of(COUNTDOWN))
        }

        /// Where the cup is drawn, along the rail.
        fn cup(&self) -> f32 {
            let axis = usize::from(self.rail.dock.edge.vertical());
            let window = self.rail.window_frame.unwrap().min;
            self.samples().last().unwrap().center()[axis] + window[axis]
        }

        /// What needs the user now.
        fn needs(&mut self, needs: &[(SlotId, Option<bool>)]) -> &mut Self {
            let sample = |(id, needs_you): &(SlotId, Option<bool>)| {
                let sample = crate::plug::tests::Sample { needs_you: *needs_you, ..Sample::new(id.clone()) };
                Box::new(sample) as Box<dyn Feature>
            };
            self.plugs.features = needs.iter().map(sample).collect();
            self
        }

        fn frame(&mut self, mut events: Vec<Event>) {
            self.time += 1.0 / 60.0;
            let window = self.rail.window_frame.unwrap_or(SCREEN);
            let moved = std::mem::replace(&mut self.heard, self.cursor) != self.cursor;
            if moved {
                let at = self.cursor.map(|p| p - window.min.to_vec2());
                events.insert(0, at.map_or(Event::PointerGone, Event::PointerMoved));
            }
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, window.size()));
            let mut input = RawInput { time: Some(self.time), screen_rect, events, ..Default::default() };
            input.viewports.get_mut(&ViewportId::ROOT).unwrap().inner_rect = Some(window);
            for (id, window) in self.windows.borrow_mut().iter_mut() {
                if moved {
                    let on = self.cursor.filter(|p| window.frame.contains(*p));
                    let event = on.map_or(Event::PointerGone, |p| Event::PointerMoved(p - window.frame.min.to_vec2()));
                    window.events.insert(0, event);
                }
                let info = egui::ViewportInfo { inner_rect: Some(window.frame), ..Default::default() };
                input.viewports.insert(*id, info);
            }
            let (rail, plugs, report, screen) = (&mut self.rail, &mut self.plugs, &self.report, self.screen);
            self.out = self.ctx.run_ui(input, |ui| {
                rail.draw(ui, report, plugs, &[screen]);
                rail.settle(plugs, true);
            });
            self.out.textures_delta.clear();
            let output = &self.out.viewport_output;
            self.windows.borrow_mut().retain(|id, window| {
                for command in output.get(id).map(|o| &o.commands).into_iter().flatten() {
                    match command {
                        ViewportCommand::InnerSize(size) => window.frame.max = window.frame.min + *size,
                        ViewportCommand::OuterPosition(at) => {
                            window.frame = Rect::from_min_size(*at, window.frame.size());
                        }
                        _ => {}
                    }
                }
                output.contains_key(id)
            });
        }

        /// Two frames: what the first one opens or resizes, the second one draws.
        fn settle(&mut self) -> &mut Self {
            self.frame(vec![]);
            self.frame(vec![]);
            self
        }

        fn point(&mut self, at: Option<Pos2>) -> &mut Self {
            self.cursor = at;
            self.settle()
        }

        fn on_rail(&mut self) -> &mut Self {
            let at = self.rail.last_frame.unwrap().center();
            self.point(Some(at))
        }

        fn button(&mut self, button: PointerButton, pressed: bool) {
            let pos = self.cursor.unwrap() - self.rail.window_frame.unwrap().min.to_vec2();
            self.frame(vec![Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }]);
        }

        fn click(&mut self, button: PointerButton) -> &mut Self {
            self.button(button, true);
            self.button(button, false);
            self.settle()
        }

        fn shown(&self) -> Vec<SlotId> {
            self.rail.places.iter().filter(|(_, place)| place.value > 0.0).map(|(id, _)| id.clone()).collect()
        }

        fn length(&self) -> f32 {
            self.rail.last_frame.unwrap().size().max_elem()
        }

        /// The numbers drawn on the rail: their font size and where they are in its window.
        fn numbers(&self) -> Vec<(f32, Rect)> {
            let shapes = crate::palette::tests::painted_shapes(&self.out);
            let number = |s: &&egui::Shape| match s {
                egui::Shape::Text(t) if t.galley.text() == "7" || t.galley.text().ends_with('%') => {
                    Some((t.galley.job.sections[0].format.font_id.size, t.visual_bounding_rect()))
                }
                _ => None,
            };
            shapes.iter().filter_map(number).collect()
        }

        /// The samples' rings, and their cup.
        fn samples(&self) -> Vec<Rect> {
            let shapes = crate::palette::tests::painted_shapes(&self.out);
            let alert = Palette::of(self.rail.dock.look, self.ctx.theme() == egui::Theme::Dark).alert;
            let ring = |s: &&egui::Shape| match s {
                egui::Shape::Circle(c) if c.fill == alert && c.radius >= 14.0 => {
                    Some(Rect::from_center_size(c.center, Vec2::splat(2.0 * c.radius)))
                }
                _ => None,
            };
            shapes.iter().filter_map(ring).collect()
        }
    }

    fn only_what_needs_me() -> Dock {
        Dock { view: RailView::NeedsMe, ..Dock::default() }
    }

    const NO: Option<bool> = Some(false);
    const YES: Option<bool> = Some(true);

    #[test]
    fn rings_join_while_they_need_the_user_and_leave_after() {
        use SlotId::*;
        let mut bench = Bench::new(only_what_needs_me(), Scenario::Typical);
        let rail =
            |inbox, battery, pet, cup| [(Pet, pet), (Agents, NO), (Inbox, inbox), (Battery, battery), (Cup, cup)];
        assert_eq!(bench.needs(&rail(NO, NO, NO, NO)).settle().shown(), [Agents]);
        let one = bench.length();
        assert_eq!(bench.needs(&rail(YES, NO, NO, NO)).settle().shown(), [Agents, Inbox]);
        assert!(bench.length() > one + 28.0);
        assert_eq!(bench.needs(&rail(None, YES, NO, NO)).settle().shown(), [Agents, Inbox, Battery]);
        assert_eq!(bench.needs(&rail(NO, NO, YES, YES)).settle().shown(), [Pet, Agents, Cup]);
        assert_eq!(bench.needs(&rail(NO, NO, NO, NO)).settle().shown(), [Agents]);
        assert_eq!(bench.length(), one);

        let mut bench = Bench::new(only_what_needs_me(), Scenario::NearLimit);
        let near = |r: &UsageReport| r.providers.iter().flat_map(|p| &p.rings).filter(|r| r.near_limit).count();
        let (near, all) = (near(&bench.report), bench.report.providers.iter().flat_map(|p| &p.rings).count());
        assert!(0 < near && near < all);
        assert_eq!(bench.needs(&[(Agents, NO)]).settle().shown().len(), 1 + near, "a usage ring near a limit");
    }

    #[test]
    fn a_grown_rail_of_only_what_needs_the_user_has_every_ring_and_goes_back_at_rest() {
        use SlotId::*;
        let rail = |inbox, battery| [(Pet, NO), (Agents, NO), (Inbox, inbox), (Battery, battery), (Cup, NO)];
        for edge in EDGES {
            let mut hovered = Bench::at(edge, 0.5, RailView::Hover);
            hovered.needs(&rail(YES, NO)).settle().on_rail();
            let mut bench = Bench::at(edge, 0.5, RailView::NeedsMe);
            bench.needs(&rail(YES, NO)).settle();
            let rest = bench.rail.last_frame;
            bench.on_rail();
            assert_eq!(bench.shown(), hovered.shown(), "{edge:?}");
            assert_eq!(bench.shown().len(), 10);
            assert_eq!(bench.rail.last_frame, hovered.rail.last_frame, "as Grow on hover");
            assert_eq!((bench.numbers(), bench.samples()), (hovered.numbers(), hovered.samples()));
            assert_eq!(bench.needs(&rail(NO, YES)).settle().shown(), hovered.shown(), "answered under the pointer");
            assert_eq!(bench.rail.last_frame, hovered.rail.last_frame);
            assert_eq!(bench.point(None).shown(), [Agents, Battery], "what came and went shows once it's gone");
            assert_eq!(bench.rail.last_frame, rest);

            bench.on_rail().click(PointerButton::Primary).point(None);
            assert!(bench.rail.open_card().is_some());
            assert_eq!(bench.needs(&rail(YES, NO)).settle().shown(), hovered.shown(), "a card is open");
            bench.plugs.host.close_card();
            assert_eq!(bench.settle().shown(), [Agents, Inbox], "and closes with the pointer elsewhere");

            bench.on_rail().click(PointerButton::Secondary).point(None);
            assert!(bench.menu().is_some());
            assert_eq!(bench.shown(), hovered.shown(), "its menu is open");
        }
    }

    #[test]
    fn a_minimized_rail_of_only_what_needs_the_user_has_every_ring_once_it_peeks_out() {
        use SlotId::*;
        for edge in EDGES {
            let mut bench = Bench::at(edge, 0.5, RailView::NeedsMe);
            bench.rail.dock.tucked = true;
            bench.needs(&[(Agents, NO), (Inbox, YES), (Battery, NO), (Cup, NO)]).settle();
            let sliver = bench.rail.last_frame;
            for (peek, count) in [(false, 2), (true, 9)] {
                bench.rail.dock.peek = peek;
                bench.on_rail();
                (0..40).for_each(|_| bench.frame(vec![]));
                assert_eq!(bench.shown().len(), count, "{edge:?}, peeks: {peek}");
                assert_eq!(bench.point(None).shown(), [Agents, Inbox]);
                assert_eq!(bench.rail.last_frame, sliver);
            }
        }
    }

    #[test]
    fn the_rings_come_and_go_as_the_rail_grows_and_shrinks_with_no_jump_on_a_full_one() {
        use SlotId::*;
        for (edge, width) in [(dock::Edge::Right, 1600.0), (dock::Edge::Top, 1600.0), (dock::Edge::Top, 900.0)] {
            let mut bench = Bench::at(edge, 0.5, RailView::NeedsMe);
            bench.screen.max.x = width;
            bench.needs(&[(Agents, NO), (Inbox, YES), (Battery, NO), (Cup, NO)]).settle();
            crate::set_reduced_motion(&bench.ctx, false);
            // Where the first ring's number is, from that ring: none while there's no room for it.
            let axis = usize::from(edge.vertical());
            let number = |bench: &Bench| {
                let (numbers, rings) = (bench.numbers(), bench.samples());
                let its = numbers.iter().map(|(_, n)| n.center()).find(|n| n[axis] < rings[1].center()[axis]);
                its.map(|n| n - rings[0].center())
            };
            let (window, rest) = (bench.rail.window_frame, bench.settle().length());
            assert_eq!(bench.numbers().len(), 2, "{edge:?} {width}: the few at rest have their numbers beside them");
            let beside = number(&bench).unwrap();
            assert!(beside[axis] > 20.0 && beside[1 - axis].abs() < 3.0, "{edge:?} {width}: {beside:?}");
            for grows in [true, false] {
                bench.cursor = grows.then(|| bench.rail.last_frame.unwrap().center());
                let mut lengths = vec![bench.length()];
                let mut at = number(&bench);
                for _ in 0..60 {
                    bench.frame(vec![]);
                    lengths.push(bench.length());
                    let before = std::mem::replace(&mut at, number(&bench));
                    if let Some((before, at)) = before.zip(at) {
                        assert!((at - before).length() < 8.0, "{edge:?} {width}: from {before:?} to {at:?}");
                    }
                    assert_eq!(bench.rail.window_frame, window);
                    let comes = &bench.rail.places.iter().find(|(id, _)| *id == Battery).unwrap().1;
                    assert_eq!(comes.value, bench.rail.growth.value, "{edge:?} {width}: one movement");
                }
                assert!(lengths.is_sorted_by(|a, b| if grows { a <= b } else { a >= b }), "{edge:?}: {lengths:?}");
                let way = (lengths[60] - lengths[0]).abs();
                let step = lengths.windows(2).map(|l| (l[1] - l[0]).abs()).fold(0.0, f32::max);
                assert!(way > 100.0 && step < way / 5.0, "{edge:?} {width}: {step} of {way} at once");
                if grows {
                    // Below the rings on the full flat rail, and beside them on one with room.
                    let ring = bench.samples()[0].center().y;
                    let below = bench.numbers().iter().all(|(_, number)| number.center().y > ring + 15.0);
                    assert_eq!(below, width == 900.0 || edge.vertical(), "{edge:?} {width}");
                }
            }
            assert_eq!(bench.length(), rest);
        }
    }

    #[test]
    fn a_call_keeps_the_pet_and_a_card_leaves_no_ring_behind() {
        use SlotId::*;
        let mut bench = Bench::new(only_what_needs_me(), Scenario::Typical);
        let rail = |pet| [(Pet, pet), (Agents, NO), (Inbox, None), (Battery, NO)];
        bench.needs(&rail(NO)).settle();
        for card in [Pet, Inbox] {
            bench.plugs.host.open_card(card.clone()); // its shortcut
            assert!(bench.settle().shown().contains(&card));
            assert_eq!(bench.rail.open_card(), Some(&card));
            bench.plugs.host.close_card();
            assert_eq!(bench.settle().shown(), [Agents], "{card:?}");
        }
        assert_eq!(bench.needs(&rail(YES)).settle().shown(), [Pet, Agents]);
        assert_eq!(bench.needs(&rail(NO)).settle().shown(), [Agents], "the call ended");

        let calls = |needs_you| {
            let agents = Sample { popup: Some(Spot::Slot(Agents)), ..Sample::new(Agents) };
            vec![agents, Sample { needs_you, ..Sample::new(Pet) }]
        };
        let popup = bench.plug(calls(NO)).settle().window(popup_id(&Agents)).unwrap().frame;
        assert_eq!(bench.point(Some(popup.center())).shown(), [Agents]);
        assert_eq!(bench.plug(calls(YES)).settle().shown(), [Pet, Agents], "a call that starts beside the pop-up");
    }

    #[test]
    fn a_compact_rail_keeps_its_numbers_and_cup_when_only_the_grown_rings_need_to_stack() {
        use SlotId::*;
        for edge in [dock::Edge::Top, dock::Edge::Bottom] {
            let mut bench = Bench::at(edge, 0.5, RailView::NeedsMe);
            bench.screen.max.x = 720.0;
            for ring in bench.report.providers.iter_mut().flat_map(|p| &mut p.rings).take(3) {
                ring.near_limit = true;
            }
            let waiting = |id| Sample { needs_you: YES, ..Sample::new(id) };
            bench.plug(vec![waiting(Agents), waiting(Inbox), waiting(Battery), counting_down()]).settle();
            assert_eq!(bench.shown().len(), 7);
            assert_eq!((bench.numbers().len(), bench.samples().len()), (6, 4), "{edge:?}");
            assert!((bench.countdown().unwrap().frame.center().x - bench.cup()).abs() < 0.6);
        }
    }

    #[test]
    fn numbers_show_at_rest_on_a_rail_of_only_what_needs_the_user() {
        use dock::Edge::*;
        for edge in [Left, Right, Top, Bottom] {
            let mut bench = Bench::new(Dock { edge, ..only_what_needs_me() }, Scenario::Typical);
            bench.no_accounts().needs(&[(SlotId::Agents, NO), (SlotId::Inbox, YES)]).settle();
            for (hover, font, ring) in [(false, 10.0, 28.0), (true, 15.0, 52.0)] {
                if hover {
                    bench.on_rail();
                }
                let (numbers, rings) = (bench.numbers(), bench.samples());
                assert_eq!((numbers.len(), rings.len()), (2, 2), "{edge:?}");
                let capsule = bench.rail.last_frame.unwrap();
                let capsule = capsule.translate(-bench.rail.window_frame.unwrap().min.to_vec2());
                for ((size, number), circle) in numbers.iter().zip(&rings) {
                    assert_eq!((*size, circle.width()), (font, ring), "{edge:?}");
                    assert!(capsule.contains_rect(*number) && capsule.contains_rect(*circle));
                    assert!(rings.iter().all(|r| !r.intersects(*number)));
                    if edge.vertical() {
                        assert!(number.top() > circle.bottom() && (number.center().x - circle.center().x).abs() < 1.0);
                    } else {
                        assert!(number.left() > circle.right() && (number.center().y - circle.center().y).abs() < 3.0);
                    }
                }
            }
        }
        let mut bench = Bench::new(Dock::default(), Scenario::Typical);
        assert_eq!(bench.needs(&[(SlotId::Agents, NO)]).settle().numbers(), [], "only on that rail");
    }

    #[test]
    fn an_always_expanded_rail_rests_as_it_is_under_the_pointer_but_can_be_tucked() {
        let needs = [(SlotId::Agents, NO), (SlotId::Battery, NO), (SlotId::Cup, NO)];
        let mut hovered = Bench::new(Dock::default(), Scenario::Typical);
        hovered.needs(&needs).settle().on_rail();
        let mut bench = Bench::new(Dock { view: RailView::Expanded, ..Dock::default() }, Scenario::Typical);
        bench.needs(&needs).settle();
        assert_eq!(bench.rail.last_frame, hovered.rail.last_frame);
        assert_eq!((bench.numbers(), bench.samples()), (hovered.numbers(), hovered.samples()));
        assert_eq!(bench.samples().len(), 3, "the cup too");
        assert_eq!(bench.on_rail().rail.last_frame, hovered.rail.last_frame);
        bench.point(None).rail.dock.tucked = true;
        assert_eq!(bench.settle().rail.last_frame.unwrap().width(), 7.0);
    }

    const VIEWS: [&str; 3] = ["Only what needs me", "Grow on hover", "Always expanded"];

    impl Bench {
        fn menu(&self) -> Option<Window> {
            self.window(ViewportId::from_hash_of(MENU))
        }

        fn menu_event(&mut self, event: Event) -> &mut Self {
            self.windows.borrow_mut().get_mut(&ViewportId::from_hash_of(MENU)).unwrap().events.push(event);
            self.settle()
        }

        fn choose(&mut self, title: &str) -> &mut Self {
            let buttons = self.menu().unwrap().buttons;
            let line = buttons.iter().find(|(_, n)| n.label() == Some(title)).unwrap().0;
            self.menu_event(crate::tests::click(line))
        }

        /// The view with a check mark.
        fn checked(&self) -> Vec<String> {
            let buttons = self.menu().unwrap().buttons;
            let on = buttons.iter().filter(|(_, n)| n.toggled() == Some(egui::accesskit::Toggled::True));
            on.map(|(_, n)| n.label().unwrap().to_owned()).collect()
        }
    }

    #[test]
    fn a_right_click_anywhere_on_the_rail_opens_its_menu_there_inside_the_screen() {
        for edge in EDGES {
            for fraction in [0.0, 0.5, 1.0] {
                for view in [RailView::NeedsMe, RailView::Hover, RailView::Expanded] {
                    let mut bench = Bench::at(edge, fraction, view);
                    let agents = Sample { popup: Some(Spot::Slot(SlotId::Agents)), ..Sample::new(SlotId::Agents) };
                    bench.plug(vec![agents, counting_down()]).settle().on_rail();
                    let rail = bench.rail.last_frame.unwrap();
                    let axis = usize::from(edge.vertical());
                    // Its first ring, the gap after that, the cup and the padding past it.
                    let length = rail.size()[axis];
                    for along in [40.0, 90.0, length - 40.0, length - 3.0] {
                        let mut at = rail.center();
                        at[axis] = rail.min[axis] + along;
                        bench.point(Some(at)).click(PointerButton::Secondary);
                        let menu = bench.menu().unwrap_or_else(|| panic!("{edge:?} {view:?} at {along}")).frame;
                        assert!(SCREEN.expand(0.6).contains_rect(menu), "{menu:?}");
                        assert!(!menu.intersects(rail), "beside it");
                        let gap = if edge.vertical() {
                            (menu.left() - rail.right()).max(rail.left() - menu.right())
                        } else {
                            (menu.top() - rail.bottom()).max(rail.top() - menu.bottom())
                        };
                        assert!((gap - 4.0).abs() < 1.1, "{gap}");
                        assert!(!menu.intersects(bench.countdown().unwrap().frame));
                        assert!(bench.window(ViewportId::from_hash_of(("pop-up", &SlotId::Agents))).is_none());
                        assert_eq!(bench.rail.last_frame, Some(rail), "the rail stays grown");
                        assert_eq!(bench.rail.open_card(), None, "a right-click on a ring opens no card");
                    }
                }
            }
        }
    }

    #[test]
    fn the_menu_changes_the_rails_view_and_checks_the_one_in_use() {
        let mut bench = Bench::at(dock::Edge::Right, 0.5, RailView::Hover);
        bench.plug(vec![Sample::new(SlotId::Agents)]).settle();
        let views = [RailView::NeedsMe, RailView::Expanded, RailView::Hover];
        for (view, title, before) in [(views[0], VIEWS[0], 1), (views[1], VIEWS[2], 0), (views[2], VIEWS[1], 2)] {
            bench.on_rail().click(PointerButton::Secondary);
            let menu = bench.menu().unwrap();
            assert_eq!(
                menu.texts.iter().filter(|t| !t.is_empty()).collect::<Vec<_>>(),
                [&VIEWS[..], &["Quit Pulse"]].concat()
            );
            assert_eq!(bench.checked(), [VIEWS[before]]);
            assert!(!bench.rail.take_settled_drop());
            assert_eq!(bench.choose(title).rail.dock.view, view);
            assert!(bench.menu().is_none(), "a choice closes it");
            assert!(bench.rail.take_settled_drop(), "and is saved");
        }
        bench.on_rail().click(PointerButton::Secondary).choose(VIEWS[1]);
        assert!(bench.menu().is_none() && !bench.rail.take_settled_drop(), "the one in use changes nothing");
    }

    #[test]
    fn the_menu_stays_while_the_pointer_is_elsewhere_and_closes_on_a_press_or_escape() {
        let mut bench = Bench::at(dock::Edge::Left, 0.5, RailView::NeedsMe);
        bench.plug(vec![Sample::new(SlotId::Agents), Sample::new(SlotId::Inbox), Sample::new(SlotId::Cup)]).settle();
        let small = bench.rail.last_frame.unwrap();
        let open = |bench: &mut Bench| {
            bench.on_rail().click(PointerButton::Secondary);
            assert!(bench.menu().is_some());
        };
        open(&mut bench);
        let menu = bench.menu().unwrap().frame;
        assert!((menu.center().y - bench.cursor.unwrap().y).abs() < 1.1, "beside the click");
        bench.point(Some(menu.center()));
        assert!(bench.menu().is_some() && bench.rail.last_frame.unwrap().width() == 76.0, "on the way to it");
        bench.menu_event(crate::tests::key(egui::Key::Escape, Modifiers::NONE).events.remove(0));
        assert!(bench.menu().is_none());
        assert_eq!(bench.point(None).rail.last_frame, Some(small));

        open(&mut bench);
        bench.button(PointerButton::Primary, true);
        assert!(bench.menu().is_none(), "a press on the rail");
        bench.button(PointerButton::Primary, false);
        bench.settle();
        assert!(bench.rail.open_card().is_some());
        open(&mut bench);
        assert_eq!(bench.rail.open_card(), None, "the menu takes the card's place");
        bench.plugs.host.open_card(SlotId::Inbox);
        assert!(bench.settle().menu().is_none(), "and a card the menu's");
        assert_eq!(bench.rail.open_card(), Some(&SlotId::Inbox));

        bench.plugs.host.close_card();
        bench.settle();
        open(&mut bench);
        bench.rail.hide();
        assert!(bench.rail.menu.is_none());
    }

    #[test]
    fn a_tucked_rail_has_no_menu_until_it_peeks_out() {
        let mut bench = Bench::at(dock::Edge::Right, 0.5, RailView::Expanded);
        bench.rail.dock.tucked = true;
        bench.plug(vec![Sample::new(SlotId::Agents)]).settle().on_rail().click(PointerButton::Secondary);
        assert!(bench.menu().is_none() && bench.rail.dock.tucked);
        bench.rail.dock.peek = true;
        (0..40).for_each(|_| bench.frame(vec![]));
        bench.on_rail().click(PointerButton::Secondary);
        assert!(bench.menu().is_some());
        bench.point(None);
        assert_eq!(bench.rail.last_frame.unwrap().width(), 76.0, "it stays out for its menu");
    }

    #[test]
    fn the_rails_menu_pauses_breaks_and_the_cups_own_opens_with_a_plain_click() {
        let mut bench = Bench::at(dock::Edge::Right, 0.5, RailView::Expanded);
        bench.plugs.host.prefs.set("breaks", "enabled", true);
        let breaks = crate::breaks::Breaks::new(pulse_core::signals::Signals::new(), &Wake::new(&bench.ctx), None);
        bench.plugs.features = vec![Box::new(Sample::new(SlotId::Agents)), Box::new(breaks)];
        bench.plugs.features[1].tick(&mut bench.plugs.host);
        bench.settle();
        let rail = bench.rail.last_frame.unwrap();
        let cup = pos2(rail.center().x, rail.bottom() - 35.0);
        let texts = |window: Option<Window>| -> Vec<_> {
            window.unwrap().texts.into_iter().filter(|text| !text.is_empty()).collect()
        };
        bench.point(Some(cup)).click(PointerButton::Secondary);
        let pauses = ["Pause breaks", "30 minutes", "1 hour", "2 hours", "Indefinitely"];
        assert_eq!(texts(bench.menu()), [&VIEWS[..], &pauses, &["Quit Pulse"]].concat());
        bench.choose("Indefinitely");
        assert!(bench.menu().is_none());
        bench.click(PointerButton::Secondary);
        let paused = ["Breaks paused until you resume", "Resume breaks", "Quit Pulse"];
        assert_eq!(texts(bench.menu()), [&VIEWS[..], &paused].concat());
        bench.choose("Resume breaks");
        assert!(bench.menu().is_none());
        bench.click(PointerButton::Primary);
        assert_eq!(bench.rail.open_card(), Some(&SlotId::Cup));
        assert_eq!(texts(bench.window(crate::usage::card_id()))[..5], pauses);
    }

    /// The app with its rail's window.
    struct App {
        ctx: egui::Context,
        app: crate::Pulse,
        time: f64,
        step: f64,
        root: std::sync::mpsc::Receiver<ViewportId>,
    }

    impl App {
        fn new(dock: Dock) -> Self {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            ctx.set_embed_viewports(false);
            let (requests, root) = std::sync::mpsc::channel();
            let app = crate::tests::pulse(&ctx, dock, Vec::new());
            ctx.set_repaint_observer(move |request| {
                if request.viewport_id == ViewportId::ROOT {
                    let _ = requests.send(request.viewport_id);
                }
            });
            Self { ctx, app, time: 0.0, step: 0.25, root }
        }

        /// A pass of the rail's window, then one of the root if it was asked for, as on the desktop.
        fn frame(&mut self, events: Vec<Event>) {
            self.rail(events);
            if self.root.try_iter().count() > 0 {
                let app = &mut self.app;
                let mut frame = eframe::Frame::_new_kittest();
                let _ = self.ctx.run_logic(&RawInput::default(), |ctx| eframe::App::logic(app, ctx, &mut frame));
            }
        }

        /// The events are where the pointer is on the screen.
        fn rail(&mut self, mut events: Vec<Event>) {
            self.time += self.step;
            let window = self.app.rail.lock().unwrap().window_frame.unwrap_or(SCREEN);
            for event in &mut events {
                if let Event::PointerMoved(pos) | Event::PointerButton { pos, .. } = event {
                    *pos -= window.min.to_vec2();
                }
            }
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, window.size()));
            let mut input =
                RawInput { viewport_id: id(), time: Some(self.time), screen_rect, events, ..Default::default() };
            let info =
                egui::ViewportInfo { parent: Some(ViewportId::ROOT), inner_rect: Some(window), ..Default::default() };
            input.viewports.insert(id(), info);
            let app = &self.app;
            let mut out = self.ctx.run_ui(input, |ui| {
                crate::draw_rail(ui, &app.rail, &app.plugs, app.service.as_ref(), &app.dispatch, &[SCREEN]);
            });
            out.textures_delta.clear();
        }

        fn button(&mut self, pos: Pos2, button: PointerButton, pressed: bool) {
            let press = Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE };
            self.frame(vec![Event::PointerMoved(pos), press]);
        }

        fn frame_on_screen(&self) -> Rect {
            self.app.rail.lock().unwrap().last_frame.unwrap()
        }
    }

    #[test]
    fn the_icons_menu_follows_a_rail_tucked_by_dragging_it_and_brought_back_by_a_click() {
        let mut app = App::new(Dock::default());
        let minimize = |app: &App| crate::icon_menu::tests::lines(&app.app.icon_menu)[3].clone();
        app.frame(vec![]);
        app.frame(vec![]);
        assert_eq!(minimize(&app), "Minimize rings to edge");
        let grip = app.frame_on_screen().center();
        app.button(grip, PointerButton::Primary, true);
        for (step, x) in [(0.25, 140.0), (0.25, 140.0), (1.0 / 60.0, 140.0), (1.0 / 60.0, 100.0)] {
            app.step = step;
            app.frame(vec![Event::PointerMoved(grip - vec2(x, 0.0))]);
        }
        app.button(grip - vec2(60.0, 0.0), PointerButton::Primary, false);
        assert!(app.app.rail.lock().unwrap().glide.is_some(), "thrown at the edge and still on its way");
        assert_eq!(minimize(&app), "✓ Minimize rings to edge", "from the moment it is let go");
        app.step = 0.25;
        for _ in 0..12 {
            app.frame(vec![Event::PointerGone]);
        }
        assert_eq!(app.frame_on_screen().width(), 7.0);
        assert!(app.app.rail.lock().unwrap().saved.unwrap().tucked);
        let sliver = app.frame_on_screen().min + vec2(3.5, 16.0);
        app.frame(vec![Event::PointerMoved(sliver)]);
        app.button(sliver, PointerButton::Primary, true);
        app.button(sliver, PointerButton::Primary, false);
        assert!(!app.app.rail.lock().unwrap().dock.tucked);
        assert_eq!(minimize(&app), "Minimize rings to edge");
    }

    #[test]
    fn quit_ends_the_rails_menu_in_every_view_and_does_what_the_icons_quit_does() {
        for (view, _) in RailView::CHOICES {
            let mut app = App::new(Dock { view, ..Dock::default() });
            let windows = run_windows(&app.ctx);
            app.frame(vec![]);
            app.frame(vec![]);
            let at = app.frame_on_screen().center();
            for _ in 0..4 {
                app.frame(vec![Event::PointerMoved(at)]); // it grows first
            }
            app.button(at, PointerButton::Secondary, true);
            app.button(at, PointerButton::Secondary, false);
            app.frame(vec![Event::PointerMoved(at)]);
            let menu = ViewportId::from_hash_of(MENU);
            {
                let mut windows = windows.borrow_mut();
                let window = windows.get_mut(&menu).unwrap();
                assert_eq!(window.texts.iter().rfind(|text| !text.is_empty()).unwrap(), "Quit Pulse", "{view:?}");
                let quit = window.buttons.iter().find(|(_, node)| node.label() == Some("Quit Pulse")).unwrap().0;
                window.events.push(crate::tests::click(quit));
            }
            assert!(app.app.events.try_recv().is_err());
            let before = app.app.rail.lock().unwrap().dock;
            app.rail(vec![Event::PointerMoved(at)]); // the root's own pass would take the action
            assert!(matches!(app.app.events.try_recv(), Ok(crate::Action::Quit)), "{view:?}");
            let rail = app.app.rail.lock().unwrap();
            assert!(rail.menu.is_none() && rail.dock == before && rail.saved.is_none());
        }
    }

    fn counting_down() -> Sample {
        Sample { popup: Some(Spot::Rail), needs_you: YES, ..Sample::new(SlotId::Cup) }
    }

    const EDGES: [dock::Edge; 4] = [dock::Edge::Left, dock::Edge::Right, dock::Edge::Top, dock::Edge::Bottom];

    #[test]
    fn the_countdown_points_at_the_cup_wherever_the_cup_is_and_at_the_middle_without_one() {
        for edge in EDGES {
            let axis = usize::from(edge.vertical());
            for view in [RailView::NeedsMe, RailView::Hover, RailView::Expanded] {
                let mut bench = Bench::at(edge, 0.5, view);
                bench.plug(vec![Sample::new(SlotId::Agents), counting_down()]).settle();
                let middle = bench.rail.last_frame.unwrap().center()[axis];
                for hover in [false, true] {
                    if hover {
                        bench.on_rail();
                    }
                    let at = bench.countdown().unwrap().frame.center()[axis];
                    if view == RailView::Hover && !hover {
                        assert!((at - middle).abs() < 0.6, "{edge:?}: {at}, the rail's middle is {middle}");
                    } else {
                        let cup = bench.cup();
                        assert!(cup > middle + 10.0);
                        assert!((at - cup).abs() < 0.6, "{edge:?} {view:?} {hover}: {at}, the cup is at {cup}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_countdowns_tail_follows_the_cup_into_a_corner() {
        // Flat on the top edge near the screen's end the capsule can't centre on the cup, but its tail still points there.
        let mut bench = Bench::at(dock::Edge::Top, 1.0, RailView::Expanded);
        bench.plug(vec![Sample::new(SlotId::Agents), counting_down()]).settle();
        let countdown = bench.countdown().unwrap();
        assert_eq!(countdown.frame.right(), SCREEN.right());
        assert!(countdown.frame.center().x < bench.cup() - 10.0);
        let body = Rect::from_min_size(pos2(4.0, 7.0), vec2(200.0, 40.0));
        for (anchor, base) in [(90.0, 90.0), (0.0, 24.0), (300.0, 184.0)] {
            let at = Pill::tail_base(body, dock::Edge::Top, pos2(anchor, 0.0));
            assert_eq!(at, pos2(base, 7.0), "along the flat side, not the round ends");
        }
        assert_eq!(Pill::tail_base(body, dock::Edge::Left, pos2(0.0, 90.0)), body.left_center());
    }

    /// The tip of a window's tail: what it draws in the row of pixels nearest the rail.
    fn tail(window: &Window, edge: dock::Edge) -> Option<Pos2> {
        let near = |p: &&Pos2| match edge {
            dock::Edge::Left => p.x < window.frame.left() + 0.5,
            dock::Edge::Right => p.x > window.frame.right() - 0.5,
            dock::Edge::Top => p.y < window.frame.top() + 0.5,
            dock::Edge::Bottom => p.y > window.frame.bottom() - 0.5,
        };
        window.corners.iter().find(near).copied()
    }

    #[test]
    fn a_tail_points_at_the_rail_or_is_not_drawn() {
        for look in [dock::Look::Windows, dock::Look::Classic, crate::themes::wearing("classic-solid")] {
            // The countdown takes the corner over a short rail, and moves the menu out past the rail's other end.
            let mut bench = Bench::at(dock::Edge::Bottom, 1.0, RailView::NeedsMe);
            bench.rail.dock.look = look;
            let agents = Sample { popup: Some(Spot::Slot(SlotId::Agents)), ..Sample::new(SlotId::Agents) };
            bench.no_accounts().plug(vec![agents, counting_down()]).settle().on_rail();
            let rail = bench.rail.last_frame.unwrap();
            bench.point(Some(rail.right_center() - vec2(3.0, 0.0))).click(PointerButton::Secondary).settle();
            let menu = bench.menu().unwrap();
            assert!(menu.frame.right() < rail.left() + 30.0, "{:?} beside {rail:?}", menu.frame);
            assert_eq!(tail(&menu, dock::Edge::Bottom), None, "{look:?}: the rail is at {rail:?}");
            let gap = rail.top() - menu.frame.bottom();
            assert!((gap - 4.0).abs() < 1.1, "the body keeps its place: {gap}");
        }
        for edge in EDGES {
            let axis = usize::from(edge.vertical());
            for position in [0.0, 0.5, 1.0] {
                for counts in [false, true] {
                    let mut bench = Bench::at(edge, position, RailView::NeedsMe);
                    let agents = Sample { popup: Some(Spot::Slot(SlotId::Agents)), ..Sample::new(SlotId::Agents) };
                    let cup = if counts { counting_down() } else { Sample::new(SlotId::Cup) };
                    bench.plug(vec![agents, cup]).settle();
                    let pop_up = bench.window(ViewportId::from_hash_of(("pop-up", &SlotId::Agents))).unwrap();
                    let at_rest = bench.rail.last_frame.unwrap();
                    bench.plugs.host.open_card(SlotId::Agents);
                    bench.settle().settle();
                    let card = bench.window(crate::usage::card_id()).unwrap();
                    for (window, rail) in [(pop_up, at_rest), (card, bench.rail.last_frame.unwrap())] {
                        let tip = tail(&window, edge).map(|tip| tip[axis]);
                        let on = |at: f32| (rail.min[axis] - 0.6..=rail.max[axis] + 0.6).contains(&at);
                        assert!(tip.is_none_or(on), "{edge:?} at {position}: {tip:?} beside {rail:?}");
                        // A sample's one line is all round corners along the side, too low for a tail.
                        let low = window.frame.size()[axis] < 36.0;
                        assert!(counts || low || tip.is_some(), "{edge:?} at {position}: {:?}", window.frame);
                    }
                }
            }
        }
    }

    #[test]
    fn a_countdown_and_a_card_or_pop_up_beside_the_rail_never_overlap() {
        for edge in EDGES {
            let axis = usize::from(edge.vertical());
            for position in [0.0, 0.5, 1.0] {
                for card in [false, true] {
                    let agents = Sample { popup: Some(Spot::Slot(SlotId::Agents)), ..Sample::new(SlotId::Agents) };
                    let mut bench = Bench::at(edge, position, RailView::NeedsMe);
                    bench.no_accounts().plug(vec![agents, counting_down()]).settle();
                    let mut id = ViewportId::from_hash_of(("pop-up", &SlotId::Agents));
                    if card {
                        bench.plugs.host.open_card(SlotId::Agents);
                        bench.settle().settle();
                        id = crate::usage::card_id();
                    }
                    let (card, countdown) = (bench.window(id).unwrap().frame, bench.countdown().unwrap().frame);
                    let gap = (countdown.min[axis] - card.max[axis]).max(card.min[axis] - countdown.max[axis]);
                    assert!(gap > 9.4, "{edge:?} at {position}: {gap} between {card:?} and {countdown:?}");
                    assert!(SCREEN.expand(0.6).contains_rect(card) && SCREEN.expand(0.6).contains_rect(countdown));
                    assert!(gap < 60.0, "next to each other");
                }
            }
        }
    }

    #[test]
    fn the_rail_grows_under_the_pointer_and_not_under_one_heading_for_the_countdown() {
        for edge in EDGES {
            let mut bench = Bench::at(edge, 0.5, RailView::NeedsMe);
            bench.plug(vec![Sample::new(SlotId::Agents), counting_down()]).settle();
            let rest = bench.rail.last_frame.unwrap();
            let countdown = bench.countdown().unwrap().frame;
            // Over the gap between them, the countdown and the rail's window around the small capsule.
            let out = (countdown.center() - rest.center()).normalized();
            let out = if edge.vertical() { vec2(out.x.signum(), 0.0) } else { vec2(0.0, out.y.signum()) };
            let beside = rest.center() + out * (rest.size().min_elem() / 2.0 + 2.0);
            assert!(bench.rail.window_frame.unwrap().contains(beside));
            for at in [beside, countdown.center()] {
                assert_eq!(bench.point(Some(at)).rail.last_frame, Some(rest), "{edge:?}");
                assert_eq!(bench.countdown().unwrap().frame, countdown);
            }
            assert!(bench.point(Some(rest.center())).rail.last_frame.unwrap().size().min_elem() > 70.0);
        }
    }

    #[test]
    fn a_grown_rail_stays_grown_and_in_place_while_the_pointer_goes_to_the_pop_up_or_the_countdown() {
        use SlotId::*;
        let cases =
            |edge| [(RailView::NeedsMe, false), (RailView::Hover, false), (RailView::Hover, true)].map(|c| (edge, c));
        for (edge, (view, tucked)) in EDGES.into_iter().flat_map(cases) {
            for counts in [false, true] {
                let what = format!("{edge:?}, {view:?}, countdown: {counts}, tucked: {tucked}");
                let id = if counts { ViewportId::from_hash_of(COUNTDOWN) } else { popup_id(&Agents) };
                let rail = |open: bool, inbox| {
                    let popup = |on: bool, at| (open && on).then_some(at);
                    vec![
                        Sample { popup: popup(!counts, Spot::Slot(Agents)), needs_you: YES, ..Sample::new(Agents) },
                        Sample { needs_you: inbox, ..Sample::new(Inbox) },
                        Sample { popup: popup(counts, Spot::Rail), needs_you: YES, ..Sample::new(Cup) },
                    ]
                };
                let place = |bench: &Bench| (bench.window(id).unwrap().frame, bench.rail.last_frame.unwrap());
                // From the rail straight across to the pop-up, a pixel at a time.
                let cross = || {
                    let mut bench = Bench::at(edge, 0.5, view);
                    (bench.rail.dock.tucked, bench.rail.dock.peek) = (tucked, true);
                    bench.plug(rail(true, NO)).settle().settle();
                    bench.on_rail();
                    (0..40).for_each(|_| bench.frame(vec![]));
                    let still = place(&bench);
                    let (popup, grown) = still;
                    assert!(grown.size().min_elem() > 70.0, "{what}: {grown:?}");
                    let to = popup.center();
                    let from = grown.clamp(to);
                    assert!((to - from).length() > 15.0);
                    bench.plug(rail(true, YES));
                    let steps = (to - from).length().ceil() as usize;
                    let way: Vec<_> = (0..=steps).map(|i| from.lerp(to, i as f32 / steps as f32)).collect();
                    for at in way.iter().chain(way.iter().rev()).chain(&way) {
                        bench.point(Some(*at));
                        assert_eq!(place(&bench), still, "{what}: the pointer is at {at:?}, the pop-up at {popup:?}");
                    }
                    (0..60).for_each(|_| bench.frame(vec![]));
                    assert_eq!(place(&bench), still, "{what}: however long it stays");
                    assert_eq!(bench.shown().len(), 8, "{what}: every ring");
                    let again = bench.out.viewport_output[&ViewportId::ROOT].repaint_delay;
                    assert!(again <= Duration::from_millis(33), "{what}: no window may hear it leave");
                    bench
                };
                let small = |bench: &Bench| {
                    let size = bench.rail.last_frame.unwrap().size().min_elem();
                    size < if tucked { 8.0 } else { 45.0 } && bench.shown().contains(&Inbox)
                };
                let mut bench = cross();
                let popup = place(&bench).0;
                assert!(small(bench.point(None)), "{what}: the pointer left");
                bench.point(Some(place(&bench).0.center()));
                assert!(small(&bench), "{what}: a small rail doesn't grow from it");

                let mut bench = cross();
                assert!(small(bench.plug(rail(false, YES)).settle()), "{what}: it closed under a still pointer");

                if tucked {
                    continue; // the 12 points beside it are its own
                }
                // Between the rail and the pop-up, but past the pop-up's end.
                let mut bench = cross();
                let grown = place(&bench).1;
                let mut past = grown.clamp(popup.center()).lerp(popup.clamp(grown.center()), 0.5);
                let axis = usize::from(edge.vertical());
                past[axis] = popup.max[axis] + 1.0;
                assert!(small(bench.point(Some(past))), "{what}: beside the pop-up");
            }
        }
    }

    #[test]
    fn nothing_joins_or_leaves_while_the_pointer_is_on_the_pop_up_or_the_countdown() {
        use SlotId::*;
        let both = |edge| [false, true].map(|joins| (edge, joins));
        for (edge, joins) in EDGES.into_iter().flat_map(both) {
            for counts in [false, true] {
                let what = format!("{edge:?}, countdown: {counts}, joins: {joins}");
                let (id, tail) = if counts {
                    (ViewportId::from_hash_of(COUNTDOWN), Pill::margin(edge))
                } else {
                    (popup_id(&Agents), classic::tail_margin(edge))
                };
                // The pop-up or the countdown, and an Inbox thread that arrives or is answered.
                let rail = |open: bool, waiting: bool| {
                    let popup = |on: bool, at| (open && on).then_some(at);
                    vec![
                        Sample { popup: popup(!counts, Spot::Slot(Agents)), needs_you: YES, ..Sample::new(Agents) },
                        Sample { needs_you: Some(waiting), ..Sample::new(Inbox) },
                        Sample { popup: popup(counts, Spot::Rail), needs_you: YES, ..Sample::new(Cup) },
                    ]
                };
                let shown = |waiting| if waiting { vec![Agents, Inbox, Cup] } else { vec![Agents, Cup] };
                let place = |bench: &Bench| (bench.window(id).unwrap().frame, bench.rail.last_frame);
                let looks_again = |bench: &Bench| {
                    bench.out.viewport_output[&ViewportId::ROOT].repaint_delay <= Duration::from_millis(33)
                };
                let start = || {
                    let mut bench = Bench::at(edge, 0.5, RailView::NeedsMe);
                    bench.plug(rail(true, !joins)).settle().settle();
                    let still = place(&bench);
                    let body = still.0 - tail;
                    let far = if edge == dock::Edge::Bottom { body.center_top() } else { body.center_bottom() };
                    bench.point(Some(far.lerp(body.center(), 0.1))).settle();
                    assert!(!looks_again(&bench), "{what}: nothing waits");
                    bench.plug(rail(true, joins)).settle();
                    assert_eq!(bench.shown(), shown(!joins), "{what}");
                    assert_eq!(place(&bench), still, "{what}: it stays under the pointer");
                    assert!(looks_again(&bench), "{what}");
                    bench
                };
                let mut bench = start();
                assert_eq!(bench.point(None).shown(), shown(joins), "{what}: the pointer left");

                // The pointer keeps still, so the window never hears that it left.
                let mut bench = start();
                assert_eq!(bench.plug(rail(false, joins)).settle().shown(), shown(joins), "{what}: it closed");

                let mut bench = start();
                let shorter = |frame: &mut Rect| match edge {
                    dock::Edge::Bottom => frame.min.y += 6.0,
                    _ => frame.max.y -= 6.0,
                };
                shorter(&mut bench.windows.borrow_mut().get_mut(&id).unwrap().frame);
                bench.frame(vec![]);
                assert_eq!(bench.shown(), shown(joins), "{what}: it got shorter");
            }
        }
    }

    #[test]
    fn the_countdown_glides_to_the_cup_and_leaves_from_where_it_stood() {
        let mut bench = Bench::at(dock::Edge::Right, 0.5, RailView::Hover);
        bench.plug(vec![Sample::new(SlotId::Agents), counting_down()]).settle();
        crate::set_reduced_motion(&bench.ctx, false);
        let at = |bench: &Bench| bench.countdown().unwrap().frame.center().y;
        let middle = bench.rail.last_frame.unwrap().center();
        bench.cursor = Some(middle);
        let mut way = vec![middle.y];
        for _ in 0..90 {
            bench.frame(vec![]);
            way.push(at(&bench));
        }
        let last = way[90];
        assert!((last - bench.cup()).abs() < 1.1);
        assert!(way.is_sorted() && way[3] < middle.y.midpoint(last), "it takes a moment: {way:?}");
        bench.plug(vec![Sample::new(SlotId::Agents), Sample::new(SlotId::Cup)]);
        bench.cursor = None;
        for _ in 0..20 {
            bench.frame(vec![]);
            assert!((at(&bench) - last).abs() < 1.1, "it shrinks back where it stood");
        }
        (0..60).for_each(|_| bench.frame(vec![]));
        assert!(bench.countdown().is_none());
    }

    #[test]
    fn a_ring_slides_in_and_out_inside_a_window_that_keeps_its_size() {
        let mut bench = Bench::new(only_what_needs_me(), Scenario::Typical);
        bench.needs(&[(SlotId::Agents, NO), (SlotId::Inbox, NO)]).settle();
        crate::set_reduced_motion(&bench.ctx, false);
        let window = bench.rail.window_frame;
        let one = bench.settle().length();
        for (needs, more) in [(YES, true), (NO, false)] {
            bench.needs(&[(SlotId::Agents, NO), (SlotId::Inbox, needs)]);
            let mut lengths = vec![bench.length()];
            for _ in 0..60 {
                bench.frame(vec![]);
                lengths.push(bench.length());
                assert_eq!(bench.rail.window_frame, window);
            }
            assert!(lengths.is_sorted_by(|a, b| if more { a <= b } else { a >= b }));
            assert!(lengths[5] != lengths[0] && lengths[5] != lengths[60], "it takes a moment");
            assert_eq!(lengths[60] > one, more);
        }
    }

    fn click_during_expansion_opens_the_ring_on_each_edge(fixed_window: bool) {
        for edge in [dock::Edge::Left, dock::Edge::Right, dock::Edge::Top, dock::Edge::Bottom] {
            let ctx = egui::Context::default();
            let mut rail = Rail::new(&ctx, None, Dock { edge, ..Dock::default() });
            rail.fixed_window = fixed_window;
            let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
            pointer_frame(&mut rail, &ctx, &report, 0.0, None, None);
            let cursor = rail.last_frame.unwrap().center();
            let paint = |rail: &mut Rail, time, button| pointer_frame(rail, &ctx, &report, time, Some(cursor), button);
            paint(&mut rail, 0.02, None);
            paint(&mut rail, 0.05, None);
            let expanded_host = rail.window_frame.unwrap();
            assert!(rail.last_frame.unwrap().size().length() < expanded_host.size().length());
            paint(&mut rail, 0.07, Some(true));
            paint(&mut rail, 0.09, Some(false));
            assert!(matches!(rail.open_card(), Some(SlotId::Usage(ProviderId::Grok, _))), "{edge:?}");
            assert_eq!(rail.window_frame, Some(expanded_host));
        }
    }

    fn pointer_frame(
        rail: &mut Rail,
        ctx: &egui::Context,
        report: &UsageReport,
        time: f64,
        cursor: Option<Pos2>,
        button: Option<bool>,
    ) {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        pointer_frame_on(rail, ctx, report, time, cursor, button, &[screen]);
    }

    fn pointer_frame_on(
        rail: &mut Rail,
        ctx: &egui::Context,
        report: &UsageReport,
        time: f64,
        cursor: Option<Pos2>,
        button: Option<bool>,
        screens: &[Rect],
    ) {
        let frame = rail.window_frame.unwrap_or(screens[0]);
        let mut input = RawInput {
            time: Some(time),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, frame.size())),
            ..Default::default()
        };
        input.viewports.get_mut(&ViewportId::ROOT).unwrap().inner_rect = Some(frame);
        if let Some(point) = cursor {
            let pos = point - frame.min.to_vec2();
            input.events.push(Event::PointerMoved(pos));
            if let Some(pressed) = button {
                input.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
        }
        ctx.run_ui(input, |ui| {
            rail.show(ui, report, screens);
        })
        .textures_delta
        .clear();
    }

    fn a_thrown_rail_rebounds_but_a_tuck_or_reduced_motion_does_not(fixed_window: bool) {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        for (tuck, reduced) in [(false, false), (true, false), (false, true)] {
            let ctx = egui::Context::default();
            crate::set_reduced_motion(&ctx, reduced);
            let mut rail = Rail::new(&ctx, None, Dock::default());
            rail.fixed_window = fixed_window;
            pointer_frame(&mut rail, &ctx, &report, 0.0, None, None);
            let grab = rail.last_frame.unwrap().center();
            pointer_frame(&mut rail, &ctx, &report, 0.1, Some(grab), Some(true));
            let points = if tuck { [1045.0, 1090.0, 1140.0] } else { [290.0, 210.0, 130.0] };
            for (i, x) in points.into_iter().enumerate() {
                pointer_frame(
                    &mut rail,
                    &ctx,
                    &report,
                    0.3 + i as f64 / 60.0,
                    Some(pos2(x, grab.y)),
                    (i == 2).then_some(false),
                );
            }
            assert_eq!(rail.dock.tucked, tuck);
            assert_eq!(rail.dock.edge, if tuck { dock::Edge::Right } else { dock::Edge::Left });
            let gap = |r: Rect| if tuck { screen.right() - r.right() } else { r.left() };
            let mut previous = gap(rail.last_frame.unwrap());
            if reduced {
                assert_eq!(previous, 16.0);
                assert!(rail.glide.is_none());
            } else {
                assert!(previous > 0.0, "the flight must start away from its wall");
                assert!(!rail.take_settled_drop(), "the release frame must not save the dock");
                if !tuck {
                    assert!((rail.glide.as_ref().unwrap().velocity.length() - 3200.0).abs() < 0.01);
                }
            }
            let mut hit_wall = false;
            let mut rebounded = false;
            for i in 1..=120 {
                pointer_frame(&mut rail, &ctx, &report, 0.3 + (i + 2) as f64 / 60.0, None, None);
                let frame = rail.last_frame.unwrap();
                assert!(screen.contains_rect(frame) && screen.contains_rect(rail.window_frame.unwrap()));
                let distance = gap(frame);
                if tuck {
                    assert!(distance <= previous + 0.001, "tuck moved back out");
                }
                rebounded |= hit_wall && distance > 1.0;
                hit_wall |= distance < 0.001;
                previous = distance;
            }
            assert_eq!(rebounded, !tuck && !reduced);
            assert_eq!(hit_wall, !reduced);
            assert!(rail.glide.is_none());
            assert_eq!(previous, if tuck { 0.0 } else { 16.0 });
            assert!(rail.take_settled_drop());
            assert!(!rail.take_settled_drop());
        }
    }

    fn midrange_release(rail: &mut Rail, ctx: &egui::Context, report: &UsageReport, end: f32, speed: f32) -> Rect {
        let frame = |rail: &mut Rail, tick: u32, cursor, button| {
            pointer_frame(rail, ctx, report, f64::from(tick) / 60.0, cursor, button);
            rail.last_frame.unwrap()
        };
        let center = frame(rail, 0, None, None).center();
        frame(rail, 1, Some(center), None);
        let grab = frame(rail, 15, Some(center), None).center();
        frame(rail, 16, Some(grab), Some(true));
        for step in 0..2 {
            frame(rail, 24 + step, Some(pos2(end + (2 - step) as f32 * speed / 60.0, grab.y)), None);
        }
        let cursor = pos2(end, grab.y);
        let before = frame(rail, 26, Some(cursor), None);
        let released = frame(rail, 27, Some(cursor), Some(false));
        assert!((released.min - before.min).length() <= 0.5, "releasing moved the capsule: {before:?} to {released:?}");
        assert!((released.size() - before.size()).length() < 0.001);
        assert_eq!(rail.dock.edge, dock::Edge::Left);
        before
    }

    fn a_midrange_throw_presses_into_the_dock_gap_before_collapsing(fixed_window: bool) {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        for (end, speed) in [(250.0, 1000.0), (330.0, 1500.0), (430.0, 2000.0)] {
            let ctx = egui::Context::default();
            let mut rail = Rail::new(&ctx, None, Dock::default());
            rail.fixed_window = fixed_window;
            let release = midrange_release(&mut rail, &ctx, &report, end, speed);
            let mut closest = release.left();
            for tick in 28..100 {
                pointer_frame(&mut rail, &ctx, &report, f64::from(tick) / 60.0, None, None);
                let capsule = rail.last_frame.unwrap();
                assert!(screen.contains_rect(capsule) && screen.contains_rect(rail.window_frame.unwrap()));
                assert!(capsule.left() < release.left(), "the flight moved behind the release position");
                if rail.glide.is_some() {
                    assert!((capsule.size() - release.size()).length() < 0.001);
                }
                closest = closest.min(capsule.left());
            }
            assert!(closest < 7.0, "the throw pressed only {} points into the gap", 16.0 - closest);
            assert!(rail.glide.is_none());
            assert_eq!(rail.last_frame.unwrap().left(), 16.0);
            assert!(rail.last_frame.unwrap().width() < release.width());
        }
    }

    fn it_takes_a_drag_to_catch_the_flight(fixed_window: bool) {
        let ctx = egui::Context::default();
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let mut rail = Rail::new(&ctx, None, Dock::default());
        rail.fixed_window = fixed_window;
        midrange_release(&mut rail, &ctx, &report, 250.0, 1000.0);
        pointer_frame(&mut rail, &ctx, &report, 28.0 / 60.0, None, None);
        let moving = rail.last_frame.unwrap();
        let grab = moving.center();
        pointer_frame(&mut rail, &ctx, &report, 29.0 / 60.0, Some(grab), Some(true));
        assert!(rail.last_frame.unwrap().left() < moving.left() && rail.glide.is_some());
        pointer_frame(&mut rail, &ctx, &report, 30.0 / 60.0, Some(grab + vec2(3.0, 0.0)), None);
        let caught = rail.last_frame.unwrap();
        let moved = grab + vec2(4.0, 0.0);
        pointer_frame(&mut rail, &ctx, &report, 31.0 / 60.0, Some(moved), None);
        assert!(rail.glide.is_none());
        assert!((rail.last_frame.unwrap().min - caught.min).length() < 0.001);
        assert!(!rail.take_settled_drop());
        pointer_frame(&mut rail, &ctx, &report, 32.0 / 60.0, Some(moved + vec2(10.0, 0.0)), None);
        assert!((rail.last_frame.unwrap().left() - caught.left() - 10.0).abs() < 0.001);
    }

    fn flight_click_leaves_the_rail_moving_and_the_card_closed(fixed_window: bool) {
        let ctx = egui::Context::default();
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let mut rail = Rail::new(&ctx, None, Dock::default());
        rail.fixed_window = fixed_window;
        midrange_release(&mut rail, &ctx, &report, 250.0, 1000.0);
        pointer_frame(&mut rail, &ctx, &report, 28.0 / 60.0, None, None);
        let moving = rail.last_frame.unwrap();
        let grab = moving.center() + vec2(-16.0, -12.5);
        pointer_frame(&mut rail, &ctx, &report, 28.0 / 60.0 + 1.0 / 120.0, Some(grab), Some(true));
        let pressed = rail.last_frame.unwrap();
        assert!(pressed.left() < moving.left());
        pointer_frame(&mut rail, &ctx, &report, 29.0 / 60.0, Some(grab), Some(false));
        assert!(rail.last_frame.unwrap().contains(grab), "tap must still hit the moving capsule");
        assert!(rail.last_frame.unwrap().left() < pressed.left() && rail.glide.is_some());
        assert!(rail.selected.is_none());
    }

    fn a_pressed_ring_defers_the_landed_dock_save(fixed_window: bool) {
        let ctx = egui::Context::default();
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let mut rail = Rail::new(&ctx, None, Dock::default());
        rail.fixed_window = fixed_window;
        midrange_release(&mut rail, &ctx, &report, 250.0, 1000.0);
        let grab = rail.last_frame.unwrap().center();
        pointer_frame(&mut rail, &ctx, &report, 28.0 / 60.0, Some(grab), Some(true));
        for tick in 29..110 {
            pointer_frame(&mut rail, &ctx, &report, f64::from(tick) / 60.0, Some(grab), None);
        }
        assert!(rail.glide.is_none());
        assert!(!rail.take_settled_drop());
        pointer_frame(&mut rail, &ctx, &report, 110.0 / 60.0, Some(grab), Some(false));
        assert!(rail.selected.is_none());
        assert!(rail.take_settled_drop());
    }

    #[test]
    fn an_unsettled_flight_expires_after_two_seconds() {
        let mut flight = Glide { offset: vec2(130.0, 0.0), velocity: Vec2::ZERO, started: 0.0, last: 1.99 };
        assert!(!flight.step(1.99, false, Vec2::ZERO, vec2(1000.0, 1000.0)));
        assert!(flight.step(2.0, false, Vec2::ZERO, vec2(1000.0, 1000.0)));
    }

    fn dragging_low_on_a_vertical_rail_keeps_the_window_on_the_destination_screen(fixed_window: bool) {
        let screens = [
            Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0)),
            Rect::from_min_size(pos2(-800.0, -160.0), vec2(800.0, 650.0)),
        ];
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        for target in screens {
            for tucked in [false, true] {
                let ctx = egui::Context::default();
                let mut rail = Rail::new(&ctx, Some(screens[0].center()), Dock { tucked, ..Dock::default() });
                rail.fixed_window = fixed_window;
                pointer_frame_on(&mut rail, &ctx, &report, 0.0, None, None, &screens);
                let grab = rail.last_frame.unwrap().center_bottom() - vec2(0.0, 6.0);
                pointer_frame_on(&mut rail, &ctx, &report, 0.1, Some(grab), Some(true), &screens);
                let end = target.center_top();
                for i in 0..=122 {
                    let button = (i == 2).then_some(false);
                    pointer_frame_on(
                        &mut rail,
                        &ctx,
                        &report,
                        0.12 + f64::from(i) / 60.0,
                        (i <= 2).then_some(end),
                        button,
                        &screens,
                    );
                    assert!(target.contains_rect(rail.window_frame.unwrap()), "host on frame {i}");
                    assert!(target.contains_rect(rail.last_frame.unwrap()), "rail on frame {i}");
                }
                assert_eq!(rail.dock.edge, dock::Edge::Top);
                assert_eq!(rail.dock.monitor, Some(target.center()));
                assert_eq!(rail.last_frame.unwrap().top(), target.top() + 16.0);
                assert!(rail.glide.is_none());
            }
        }
    }

    fn stationary_hover_survives_resize_without_another_pointer_event(fixed_window: bool) {
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        for edge in [dock::Edge::Left, dock::Edge::Right, dock::Edge::Top, dock::Edge::Bottom] {
            for tucked in [false, true] {
                let ctx = egui::Context::default();
                let mut rail = Rail::new(&ctx, None, Dock { edge, tucked, peek: true, ..Dock::default() });
                rail.fixed_window = fixed_window;
                pointer_frame(&mut rail, &ctx, &report, 0.0, None, None);
                let cursor = rail.last_frame.unwrap().center();
                let initial_host = rail.window_frame.unwrap();
                pointer_frame(&mut rail, &ctx, &report, 0.1, Some(cursor), None);
                let mut thickness = rail.last_frame.unwrap().size().min_elem();
                for i in 1..=90 {
                    pointer_frame(&mut rail, &ctx, &report, 0.1 + f64::from(i) / 60.0, None, None);
                    let current = rail.last_frame.unwrap().size().min_elem();
                    assert!(current >= thickness, "{edge:?}, tucked={tucked}");
                    thickness = current;
                }
                assert_eq!(rail.window_frame == Some(initial_host), fixed_window);
                assert_eq!(thickness, 76.0);
            }
        }
    }

    fn slow_push_to_retuck_starts_a_fresh_hover_delay(fixed_window: bool) {
        let ctx = egui::Context::default();
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let mut rail = Rail::new(&ctx, None, Dock { tucked: true, peek: true, ..Dock::default() });
        rail.fixed_window = fixed_window;
        pointer_frame(&mut rail, &ctx, &report, 0.0, None, None);
        let tick = rail.last_frame.unwrap().center();
        pointer_frame(&mut rail, &ctx, &report, 0.02, Some(tick), None);
        pointer_frame(&mut rail, &ctx, &report, 0.44, None, None);
        pointer_frame(&mut rail, &ctx, &report, 0.96, None, None);
        let peek = rail.last_frame.unwrap();
        assert_eq!(peek.width(), 76.0);
        let grab = peek.center();
        pointer_frame(&mut rail, &ctx, &report, 1.0, Some(grab), Some(true));
        for i in 1..=8 {
            let point = grab + vec2(4.0 * i as f32, 0.0);
            pointer_frame(&mut rail, &ctx, &report, 1.0 + f64::from(i) * 0.05, Some(point), None);
        }
        let edge = peek.right_center() - vec2(1.0, 0.0);
        pointer_frame(&mut rail, &ctx, &report, 1.42, Some(edge), Some(false));
        assert!(rail.dock.tucked);
        for i in 1..=20 {
            pointer_frame(&mut rail, &ctx, &report, 1.42 + f64::from(i) / 60.0, None, None);
        }
        assert!(rail.last_frame.unwrap().width() < 44.0, "the pointer hasn't rested on it for long enough yet");
        pointer_frame(&mut rail, &ctx, &report, 2.20, None, None);
        pointer_frame(&mut rail, &ctx, &report, 3.00, None, None);
        assert_eq!(rail.last_frame.unwrap().width(), peek.width());
    }

    fn fast_drag_keeps_a_peeked_rail_under_the_pointer_until_release(fixed_window: bool) {
        use dock::Edge::*;
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        for (edge, step) in
            [(Right, vec2(-80.0, 0.0)), (Left, vec2(80.0, 0.0)), (Top, vec2(0.0, 80.0)), (Bottom, vec2(0.0, -80.0))]
        {
            let ctx = egui::Context::default();
            let mut rail = Rail::new(&ctx, None, Dock { edge, tucked: true, peek: true, ..Dock::default() });
            rail.fixed_window = fixed_window;
            pointer_frame(&mut rail, &ctx, &report, 0.0, None, None);
            let start = rail.last_frame.unwrap().center();
            pointer_frame(&mut rail, &ctx, &report, 0.1, Some(start), None);
            for i in 1..=60 {
                pointer_frame(&mut rail, &ctx, &report, 0.1 + f64::from(i) / 60.0, None, None);
            }
            let peeked = rail.last_frame.unwrap();
            assert_eq!(peeked.size().min_elem(), 76.0);
            let grab = peeked.center();
            pointer_frame(&mut rail, &ctx, &report, 1.2, Some(grab), Some(true));
            for i in 1..=8 {
                let delta = step * i as f32;
                pointer_frame(&mut rail, &ctx, &report, 1.2 + f64::from(i) / 60.0, Some(grab + delta), None);
                assert_eq!(rail.last_frame.unwrap(), peeked.translate(delta), "{edge:?}, drag frame {i}");
            }
            pointer_frame(&mut rail, &ctx, &report, 1.35, Some(grab + step * 8.0), Some(false));
            assert!(rail.press.is_none() && !rail.dock.tucked);
        }
    }

    fn hover_expansion_rounds_the_current_frame_while_waiting_for_the_resize(fixed_window: bool) {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        let collapsed = Rect::from_min_size(Pos2::ZERO, vec2(44.0, 208.0));
        let mut rail = Rail::new(&ctx, None, Dock::default());
        rail.fixed_window = fixed_window;
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let input = RawInput {
            screen_rect: Some(collapsed),
            events: vec![Event::PointerMoved(collapsed.center())],
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            rail.show(ui, &report, &[screen]);
        });
        output.textures_delta.clear();
        assert!(rail.last_frame.unwrap().width() > collapsed.width());
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Rect(rect)
            if rect.rect == collapsed && rect.corner_radius == egui::CornerRadius::same(22))));
    }

    fn desktop_ring_buttons_expose_each_pools_core_sentence_and_health(fixed_window: bool) {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        for scenario in [Scenario::Typical, Scenario::Trouble, Scenario::NearLimit, Scenario::FirstLaunch] {
            for remaining in [true, false] {
                let ctx = egui::Context::default();
                ctx.enable_accesskit();
                let mut rail = Rail::new(&ctx, None, Dock { remaining, ..Dock::default() });
                rail.fixed_window = fixed_window;
                let report = StubService::new(scenario, Duration::ZERO).report(SystemTime::now());
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    rail.show(ui, &report, &[screen]);
                });
                out.textures_delta.clear();
                let tree = out.platform_output.accesskit_update.unwrap();
                for p in &report.providers {
                    for r in &p.rings {
                        let reading = Reading { provider: p, ring: r, remaining };
                        let prefix = format!("{} · Open usage card.", reading.name());
                        let (_, node) = tree
                            .nodes
                            .iter()
                            .find(|(_, n)| n.label().is_some_and(|name| name.starts_with(&prefix)))
                            .unwrap();
                        assert_eq!(node.role(), egui::accesskit::Role::Button);
                        assert!(node.supports_action(egui::accesskit::Action::Click));
                        let label = node.label().unwrap();
                        let sentence = if remaining { &r.spoken_left } else { &r.spoken_used };
                        assert!(label.contains(if sentence.is_empty() { "usage unavailable" } else { sentence }));
                        if let Some(message) = &p.health_message {
                            assert!(label.contains(message));
                        }
                    }
                }
                let (target, _) = tree
                    .nodes
                    .iter()
                    .find(|(_, n)| n.label().is_some_and(|s| s.starts_with("Claude · Open usage card.")))
                    .unwrap();
                let mut action = None;
                let mut out = ctx.run_ui(
                    egui::RawInput { events: vec![crate::tests::click(*target)], ..Default::default() },
                    |ui| {
                        action = rail.show(ui, &report, &[screen]);
                    },
                );
                out.textures_delta.clear();
                assert!(matches!(action, Some(Action::OpenCard(ProviderId::Claude, None))));
                let click_tree = out.platform_output.accesskit_update.unwrap();
                for (id, button) in tree.nodes.iter().filter(|(_, n)| n.role() == egui::accesskit::Role::Button) {
                    assert!(
                        click_tree.nodes.iter().any(|(other, n)| {
                            id == other && n.role() == button.role() && n.label() == button.label()
                        }),
                        "missing ring on the activation frame: {:?}",
                        button.label()
                    );
                }
            }
        }
    }

    fn tucked_rail_draws_only_known_ticks_and_only_distinct_limit_badges(fixed_window: bool) {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        for scenario in [Scenario::FirstLaunch, Scenario::NearLimit, Scenario::Trouble] {
            let ctx = egui::Context::default();
            let mut rail = Rail::new(&ctx, None, Dock { tucked: true, ..Dock::default() });
            rail.fixed_window = fixed_window;
            let report = StubService::new(scenario, Duration::ZERO).report(SystemTime::now());
            let mut out = ctx.run_ui(Default::default(), |ui| {
                rail.show(ui, &report, &[screen]);
            });
            out.textures_delta.clear();
            let mut ticks = 0;
            let mut dots = 0;
            for p in &report.providers {
                for r in &p.rings {
                    if r.outer.and_then(|i| p.windows[i].percent_used).is_some() {
                        ticks += 1;
                        dots += usize::from(r.near_limit && !r.longest_limit_spent);
                    }
                }
            }
            assert_eq!(out.shapes.iter().filter(|s| matches!(s.shape, egui::Shape::LineSegment { .. })).count(), ticks);
            assert_eq!(out.shapes.iter().filter(|s| matches!(s.shape, egui::Shape::Circle(_))).count(), dots);
        }
    }

    fn hover_push_to_tuck_and_click_to_restore(fixed_window: bool) {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0));
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report(SystemTime::now());
        let mut rail = Rail::new(&ctx, Some(screen.center()), Dock::default());
        rail.fixed_window = fixed_window;
        let mut frame = Rect::from_min_size(pos2(1156.0, 346.0), vec2(44.0, 208.0));
        let mut time = 0.0;
        let mut stationary = None;
        let mut paint = |rail: &mut Rail, mut events: Vec<Event>| {
            if events.is_empty()
                && let Some(point) = stationary
            {
                events.push(Event::PointerMoved(point));
            }
            for event in &mut events {
                match event {
                    Event::PointerMoved(p) => {
                        stationary = Some(*p);
                        *p -= frame.min.to_vec2();
                    }
                    Event::PointerButton { pos, .. } => *pos -= frame.min.to_vec2(),
                    Event::PointerGone => stationary = None,
                    _ => {}
                }
            }
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, frame.size())),
                time: Some(time),
                events,
                ..Default::default()
            };
            input.viewports.get_mut(&ViewportId::ROOT).unwrap().inner_rect = Some(frame);
            let mut output = ctx.run_ui(input, |ui| {
                rail.show(ui, &report, &[screen]);
            });
            output.textures_delta.clear();
            frame = rail.window_frame.unwrap();
            time += 0.25;
            rail.last_frame.unwrap()
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let compact = paint(&mut rail, vec![]);
        assert_eq!(compact.right(), screen.right() - 16.0);
        paint(&mut rail, vec![Event::PointerMoved(compact.center())]);
        let expanded = paint(&mut rail, vec![]);
        assert!(expanded.width() > compact.width() && expanded.height() > compact.height());
        let press = expanded.min + vec2(38.0, 40.0);
        paint(&mut rail, vec![Event::PointerMoved(press), button(press, true)]);
        let end = pos2(screen.right() - 1.0, press.y);
        paint(&mut rail, vec![Event::PointerMoved(end), button(end, false)]);
        assert!(rail.dock.tucked);
        paint(&mut rail, vec![Event::PointerGone]);
        for _ in 0..8 {
            if rail.glide.is_none() {
                break;
            }
            paint(&mut rail, vec![]);
        }
        assert!(rail.glide.is_none());
        assert!(rail.take_settled_drop());
        paint(&mut rail, vec![]);
        paint(&mut rail, vec![]);
        let tucked = paint(&mut rail, vec![]);
        assert_eq!((tucked.width(), tucked.height()), (7.0, compact.height()));
        assert_eq!(tucked.right(), screen.right());
        let tick = tucked.min + vec2(tucked.width() / 2.0, 16.0);
        let beside = tick - vec2(tucked.width() / 2.0 + 11.0, 0.0);
        assert!(sliver_handle(rail.dock.edge, tucked).contains(beside), "11 points beside it still takes hold");
        assert!(!sliver_handle(rail.dock.edge, tucked).contains(beside - vec2(2.0, 0.0)));
        rail.dock.peek = true;
        assert_eq!(paint(&mut rail, vec![Event::PointerMoved(tick)]).width(), tucked.width());
        paint(&mut rail, vec![]);
        paint(&mut rail, vec![]);
        assert!(paint(&mut rail, vec![]).width() > compact.width());
        assert!(rail.dock.tucked);
        paint(&mut rail, vec![Event::PointerGone]);
        paint(&mut rail, vec![]);
        assert_eq!(paint(&mut rail, vec![]).width(), tucked.width());
        paint(&mut rail, vec![]);
        paint(&mut rail, vec![Event::PointerMoved(tick), button(tick, true)]);
        paint(&mut rail, vec![button(tick, false)]);
        assert!(!rail.dock.tucked);
        assert!(rail.take_settled_drop(), "click-to-untuck must persist");
    }
}
