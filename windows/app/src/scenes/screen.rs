//! The windows that cover every display during a break, and what they show: the background or a holiday's film, the
//! words, the three buttons, and on the main display the agents.

use super::art::Symbol;
use super::backdrops::{self, Ink, Layer};
use super::film::{self, Film};
use super::floor::{self, Art, Play};
use super::fonts;
use super::hats::Week;
use super::layout::{IdeaWidths, Layout, Line, Sizes, Widths, clock, scale};
use crate::dock::Look;
use crate::palette::Palette;
use eframe::egui::{
    self, Color32, ColorImage, Context, CornerRadius, FontId, Galley, Mesh, Painter, Pos2, Rect, Response, Sense,
    Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, ViewportId, WidgetInfo, pos2, vec2,
};
use pulse_core::agents::Agent;
use pulse_core::breaks::scene::whiten;
use pulse_core::breaks::{Backdrop, BreakAction, BreakScreen, Collection, Colors};
use pulse_core::themes::glass::{GlassLevel, Picture, WallpaperCrop, WallpaperReading};
use pulse_core::time::{Civil, LocalClock, SystemClock, try_from_unix, unix_secs};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

const IDEA: Color32 = Color32::from_gray(235);
const PAUSED: Color32 = Color32::from_gray(140);
const WHOLE: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));

/// What lies under the background: the look's surface, or at a finish Pulse's own dark picture.
#[derive(Clone, Default)]
pub struct Ground {
    pub palette: Option<Palette>,
}

/// The picture under a break's background, made off the UI thread for one size of screen.
struct Behind {
    level: GlassLevel,
    size: Vec2,
    made: Arc<Mutex<Option<ColorImage>>>,
    texture: Option<TextureHandle>,
}

/// Pulse's picture at a finish, with the wash that lets words be read on it.
fn behind(picture: &Picture, size: Vec2, scale: f32, level: GlassLevel) -> Option<ColorImage> {
    let (points, crop) = ((f64::from(size.x), f64::from(size.y)), WallpaperCrop::default());
    let reading = WallpaperReading::read(picture, points, &crop);
    let done = picture.finished(points, f64::from(scale), &crop, level, reading.as_ref())?;
    Some(ColorImage::from_rgba_unmultiplied([done.width, done.height], &done.rgba))
}

impl Ground {
    fn glass(&self) -> Option<GlassLevel> {
        Some(self.palette?.dress?.backdrop.as_ref()?.level)
    }

    /// The break's words are white, so a light look's break lies on Gloss's dark instead.
    fn color(&self) -> Color32 {
        let classic = Palette::of(Look::Classic, true).surface;
        let surface = self.palette.map_or(classic, |p| p.surface);
        if egui::Rgba::from(surface).intensity() > 0.18 { classic } else { surface }
    }

    fn accent(&self) -> (Color32, Color32) {
        let p = self.palette.filter(|p| !p.light()).unwrap_or(Palette::of(Look::Classic, true));
        (p.toggle_on, p.toggle_knob)
    }
}

/// Who is on the floor, besides the pet.
#[derive(Clone, Default)]
pub struct Company {
    pub agents: Vec<Agent>,
    /// The Codex pet's helpers at work.
    pub helpers: usize,
    /// The rail is on the left, so the pet comes in on that side.
    pub pet_on_left: bool,
}

type Act = Arc<dyn Fn(BreakAction) + Send + Sync>;

/// The break's windows. Call `show` at least once a second while a break is on, and `hide` when it is over.
#[derive(Default)]
pub struct Screens {
    views: Vec<Arc<Mutex<View>>>,
    started: f64,
}

fn title(display: usize) -> String {
    if display == 0 { "Pulse break".into() } else { format!("Pulse break {}", display + 1) }
}

fn window(display: usize) -> ViewportId {
    ViewportId::from_hash_of(("break", display))
}

impl Screens {
    /// `displays` are whole displays in pixels, the main one first.
    pub fn show(
        &mut self,
        ctx: &Context,
        displays: &[Rect],
        screen: &BreakScreen,
        company: &Company,
        ground: &Ground,
        act: impl Fn(BreakAction) + Send + Sync + 'static,
    ) {
        fonts::install(ctx);
        if self.started != screen.started {
            self.views.clear();
            self.started = screen.started;
        }
        self.views.truncate(displays.len());
        let act: Act = Arc::new(act);
        for (i, display) in displays.iter().enumerate() {
            if i == self.views.len() {
                self.views.push(Arc::new(Mutex::new(View::new(i, film::folder()))));
            }
            let view = self.views[i].clone();
            let mut state = view.lock().unwrap();
            state.receive(screen, company, ground, act.clone());
            drop(state);
            let points = ctx.pixels_per_point();
            let builder = crate::overlay(&title(i))
                .with_transparent(false)
                .with_always_on_top()
                .with_position(display.min / points)
                .with_inner_size(display.size() / points);
            #[cfg(windows)]
            let display = *display;
            ctx.show_viewport_deferred(window(i), builder, move |ui, _| {
                #[cfg(windows)]
                {
                    crate::platform::cover(&title(i), display);
                    // so what is typed doesn't reach the app underneath
                    if i == 0 {
                        crate::platform::hold_keyboard(&title(i));
                    } else {
                        crate::platform::nonactivating(&title(i));
                    }
                }
                view.lock().unwrap().draw(ui, SystemTime::now());
            });
            ctx.request_repaint_of(window(i));
        }
    }

    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.views.len()
    }

    /// The break is over. The windows close as nobody shows them again; the keyboard goes back while there still is a
    /// window to give it.
    pub fn hide(&mut self) {
        if !self.views.is_empty() {
            #[cfg(windows)]
            crate::platform::release_keyboard(&title(0));
            self.views.clear();
        }
    }
}

/// What the background is made of; anything that changes needs a new drawing.
#[derive(Clone, PartialEq)]
struct Scenery {
    backdrop: Backdrop,
    ink: Ink,
    size: Vec2,
    scale: f32,
    ground: Color32,
    glass: bool,
}

/// The background's pictures. They are drawn on a thread of their own, once, with the moving parts of three of them
/// drawn again once or twice a second.
#[derive(Default)]
struct Canvas {
    wanted: Option<Scenery>,
    plate: Vec<(Rect, TextureHandle)>,
    moving: Vec<(Rect, TextureHandle)>,
    beat: Option<u64>,
    drawing: bool,
    /// What is painted is `wanted`, not the one before it.
    shown: bool,
    ready: Arc<Mutex<Vec<Drawn>>>,
}

struct Drawn {
    of: Scenery,
    /// Only the first time.
    still: Option<Vec<Layer>>,
    moving: Vec<Layer>,
}

/// The break's time as a background sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tide {
    progress: f64,
    elapsed: f64,
    total: f64,
}

/// How often a background's moving part is drawn, and with what: Reduce Motion holds dusk and the water still, and
/// lets the eclipse's ring go round without its breath.
fn tide(backdrop: Backdrop, left: f64, total: f64, still: bool) -> Option<(f64, Tide)> {
    let total = total.max(0.001);
    let now = Tide { progress: left / total, elapsed: (total - left).max(0.0), total };
    match (backdrop, still) {
        (Backdrop::Dusk, false) => Some((1.0, now)),
        (Backdrop::Dusk, true) => Some((f64::INFINITY, Tide { progress: 0.75, elapsed: 0.0, total: 1.0 })),
        (Backdrop::Eclipse, false) => Some((0.5, now)),
        (Backdrop::Eclipse, true) => Some((1.0, Tide { elapsed: 4.0, ..now })),
        (Backdrop::AfterTheFerry, false) => Some((0.5, now)),
        (Backdrop::AfterTheFerry, true) => Some((f64::INFINITY, Tide { elapsed: 0.0, ..now })),
        _ => None,
    }
}

impl Scenery {
    fn center(&self) -> Pos2 {
        pos2(self.size.x / 2.0, self.size.y / 2.0)
    }

    fn s(&self) -> f64 {
        scale(self.size.x).into()
    }

    fn still(&self) -> Vec<Layer> {
        let image = backdrops::plate(self.backdrop, self.ink, self.size, self.scale, self.ground, self.glass);
        vec![Layer { rect: Rect::from_min_size(Pos2::ZERO, self.size), image }]
    }

    fn moving(&self, t: Tide) -> Vec<Layer> {
        match self.backdrop {
            Backdrop::Dusk => backdrops::dusk(self.ink, self.size, t.progress, t.elapsed, t.total).into(),
            Backdrop::Eclipse => vec![
                backdrops::corona(self.ink, self.center(), self.s(), t.progress, t.elapsed),
                backdrops::disc(self.ink, self.center(), self.s(), self.scale),
            ],
            Backdrop::AfterTheFerry => vec![backdrops::reflection(self.ink, self.size, self.scale, t.elapsed)],
            _ => Vec::new(),
        }
    }
}

impl Canvas {
    fn draw(&mut self, of: &Scenery, still: bool, moving: Option<Tide>, ctx: &Context) {
        self.drawing = true;
        let (of, ready, ctx, id) = (of.clone(), self.ready.clone(), ctx.clone(), ctx.viewport_id());
        std::thread::spawn(move || {
            let still = still.then(|| of.still());
            let moving = moving.map_or_else(Vec::new, |t| of.moving(t));
            ready.lock().unwrap().push(Drawn { of, still, moving });
            ctx.request_repaint_of(id);
        });
    }

    /// Paints `scenery` once all of it is drawn, and the one before until then. True when it is `scenery`.
    fn paint(&mut self, painter: &Painter, scenery: &Scenery, tide: Option<(f64, Tide)>) -> bool {
        let beat = tide.map(|(every, tide)| (tide.elapsed / every) as u64);
        let moving = tide.map(|(_, tide)| tide);
        if self.wanted.as_ref() != Some(scenery) {
            self.wanted = Some(scenery.clone());
            self.beat = beat;
            self.shown = false;
            self.draw(scenery, true, moving, painter.ctx());
        }
        for drawn in std::mem::take(&mut *self.ready.lock().unwrap()) {
            if drawn.of != *scenery {
                continue;
            }
            self.drawing = false;
            let load = |l: Layer| (l.rect, painter.ctx().load_texture("break", l.image, TextureOptions::LINEAR));
            if let Some(still) = drawn.still {
                self.plate = still.into_iter().map(load).collect();
                self.shown = true;
            }
            self.moving = drawn.moving.into_iter().map(load).collect();
        }
        if self.beat != beat && !self.drawing {
            self.beat = beat;
            self.draw(scenery, false, moving, painter.ctx());
        }
        for (area, picture) in self.plate.iter().chain(&self.moving) {
            painter.image(picture.id(), *area, WHOLE, Color32::WHITE);
        }
        self.shown
    }
}

/// A collection's backgrounds side by side, for Settings: 15 seconds into a minute's break, held still.
#[derive(Default)]
pub struct Miniatures {
    of: Option<(Collection, Colors, f32)>,
    ready: Arc<Mutex<Vec<Vec<Layer>>>>,
    shown: Vec<Vec<(Rect, TextureHandle)>>,
}

impl Miniatures {
    pub fn draw(&mut self, ui: &mut Ui, collection: Collection, colors: Colors) {
        const SCREEN: Vec2 = vec2(1440.0, 900.0);
        const GAP: f32 = 5.0;
        let backdrops = collection.backdrops();
        let count = backdrops.len() as f32;
        let width = ((ui.available_width() - GAP * (count - 1.0)) / count).floor().max(1.0);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), width / 1.6), Sense::hover());
        let scale = width / SCREEN.x;
        let of = (collection, colors, scale * ui.ctx().pixels_per_point());
        if self.of != Some(of) {
            *self = Self { of: Some(of), ..Self::default() };
            let (ready, ctx, id) = (self.ready.clone(), ui.ctx().clone(), ui.ctx().viewport_id());
            std::thread::spawn(move || {
                for &backdrop in backdrops {
                    let (ink, ground) = (Ink::new(colors), Color32::BLACK);
                    let scenery = Scenery { backdrop, ink, size: SCREEN, scale: of.2, ground, glass: false };
                    let mut layers = scenery.still();
                    if let Some((_, tide)) = tide(backdrop, 45.0, 60.0, false) {
                        layers.extend(scenery.moving(tide));
                    }
                    ready.lock().unwrap().push(layers);
                    ctx.request_repaint_of(id);
                }
            });
        }
        for layers in std::mem::take(&mut *self.ready.lock().unwrap()) {
            let load = |l: Layer| (l.rect, ui.ctx().load_texture("break preview", l.image, TextureOptions::LINEAR));
            self.shown.push(layers.into_iter().map(load).collect());
        }
        for i in 0..backdrops.len() {
            let at = row.min + vec2(i as f32 * (width + GAP), 0.0);
            let frame = Rect::from_min_size(at, vec2(width, width / 1.6));
            let painter = ui.painter().with_clip_rect(frame.intersect(ui.clip_rect()));
            painter.rect_filled(frame, 5, Color32::BLACK);
            for (area, picture) in self.shown.get(i).into_iter().flatten() {
                let area = Rect::from_min_size(at + area.min.to_vec2() * scale, area.size() * scale);
                if area.contains_rect(frame.shrink(0.5)) {
                    let uv = |p: Pos2| ((p - area.min) / area.size()).to_pos2();
                    let part = Rect::from_min_max(uv(frame.min), uv(frame.max));
                    let whole = egui::epaint::RectShape::filled(frame, 5, Color32::WHITE);
                    painter.add(whole.with_texture(picture.id(), part));
                } else {
                    painter.image(picture.id(), area, WHOLE, Color32::WHITE);
                }
            }
        }
    }

    #[cfg(test)]
    pub fn shown(&self) -> usize {
        self.shown.len()
    }
}

/// One display's window.
struct View {
    display: usize,
    films: Option<PathBuf>,
    now: Option<Given>,
    canvas: Canvas,
    glass: Option<Behind>,
    art: Art,
    film: Option<Film>,
    /// Whether this break's film has been looked for.
    sought: bool,
    edges: Option<TextureHandle>,
}

struct Given {
    screen: BreakScreen,
    at: Instant,
    company: Company,
    ground: Ground,
    act: Act,
}

impl View {
    fn new(display: usize, films: Option<PathBuf>) -> Self {
        Self {
            display,
            films,
            now: None,
            canvas: Canvas::default(),
            glass: None,
            art: Art::default(),
            film: None,
            sought: false,
            edges: None,
        }
    }

    fn receive(&mut self, screen: &BreakScreen, company: &Company, ground: &Ground, act: Act) {
        self.now = Some(Given {
            screen: screen.clone(),
            at: Instant::now(),
            company: company.clone(),
            ground: ground.clone(),
            act,
        });
    }

    fn draw(&mut self, ui: &mut Ui, now: SystemTime) {
        let Some(given) = self.now.take() else { return };
        let screen = &given.screen;
        let size = ui.ctx().content_rect().size();
        let still = ui.ctx().global_style().animation_time == 0.0;
        let gone = if screen.paused { 0.0 } else { given.at.elapsed().as_secs_f64() };
        let left = (screen.left - gone).max(0.0);
        let main = self.display == 0;
        ui.set_clip_rect(Rect::from_min_size(Pos2::ZERO, size));
        ui.painter().rect_filled(Rect::from_min_size(Pos2::ZERO, size), 0.0, given.ground.color());

        let film = main && self.film(ui, screen, size, still, left);
        let (colors, eclipse) = match screen.holiday.filter(|_| film) {
            Some(holiday) => (holiday.colors, false),
            None => {
                self.backdrop(ui, &given, size, still, left);
                (screen.colors, screen.backdrop == Backdrop::Eclipse)
            }
        };
        let words = Words::new(ui.ctx(), screen, left, size, eclipse, film);
        let layout =
            if film { Layout::band(size, &words.widths) } else { Layout::centered(size, &words.widths, eclipse) };
        let shadow = film.then(|| scale(size.x) * 10.0);
        words.paint(ui, &mut self.art, &layout, &given, hex(colors.bar), left, shadow);
        if main && screen.show_agents {
            let day = try_from_unix(screen.started).unwrap_or(now);
            let day = Civil::at(day, SystemClock.offset_secs(day));
            let week = || Week::on(&day, screen.simulated_holiday.as_deref());
            let play = Play {
                size,
                agents: &given.company.agents,
                helpers: given.company.helpers,
                pet_on_right: !given.company.pet_on_left,
                perches: &layout.perches,
                still,
                dressed: screen.party_mode,
                week: screen.holiday_hats.then(week).flatten(),
                started: screen.started,
                elapsed: unix_secs(now) - screen.started,
                left,
            };
            floor::paint(ui, &mut self.art, &play);
        }
        ui.ctx().request_repaint_after(pace(main && screen.show_agents, still));
        self.now = Some(given);
    }

    fn backdrop(&mut self, ui: &Ui, given: &Given, size: Vec2, still: bool, left: f64) {
        let screen = &given.screen;
        let glass = given.ground.glass();
        if let Some(level) = glass {
            if self.glass.as_ref().is_none_or(|b| b.level != level || b.size != size) {
                let made = Arc::new(Mutex::new(None));
                self.glass = Some(Behind { level, size, made: made.clone(), texture: None });
                let (ctx, window, scale) = (ui.ctx().clone(), ui.ctx().viewport_id(), ui.ctx().pixels_per_point());
                std::thread::spawn(move || {
                    let picture = crate::themes::own_dark();
                    *made.lock().unwrap() = picture.and_then(|p| behind(&p, size, scale, level));
                    ctx.request_repaint_of(window);
                });
            }
            if let Some(Behind { made, texture, .. }) = &mut self.glass {
                if let Some(image) = made.lock().unwrap().take() {
                    *texture = Some(ui.ctx().load_texture("break glass", image, TextureOptions::LINEAR));
                }
                if let Some(texture) = texture {
                    let all = Rect::from_min_size(Pos2::ZERO, size);
                    ui.painter().image(texture.id(), all, WHOLE, Color32::WHITE);
                }
            }
        }
        let scenery = Scenery {
            backdrop: screen.backdrop,
            ink: Ink::new(screen.colors),
            size,
            scale: ui.ctx().pixels_per_point(),
            ground: if glass.is_some() { Color32::from_black_alpha(166) } else { given.ground.color() },
            glass: glass.is_some(),
        };
        let tide = tide(screen.backdrop, left, screen.total, still);
        let shown = self.canvas.paint(ui.painter(), &scenery, tide);
        if let (true, Backdrop::Eclipse, Some((_, tide))) = (shown, screen.backdrop, tide) {
            rim(ui.painter(), &scenery, tide.progress as f32);
        }
    }

    /// Paints the holiday's film. False without one, or when it can't play.
    fn film(&mut self, ui: &Ui, screen: &BreakScreen, size: Vec2, still: bool, left: f64) -> bool {
        let Some(holiday) = screen.holiday else {
            self.film = None;
            return false;
        };
        if !std::mem::replace(&mut self.sought, true) {
            let open = |folder: &PathBuf| Film::open(ui.ctx(), ui.ctx().viewport_id(), folder, holiday, still, left);
            self.film = self.films.as_ref().and_then(open);
        }
        if self.film.as_ref().is_some_and(Film::failed) {
            self.film = None;
        }
        let Some(film) = &mut self.film else { return false };
        film.pause(screen.paused);
        let painter = ui.painter();
        let all = Rect::from_min_size(Pos2::ZERO, size);
        if let Some((picture, shown)) = film.frame(ui.ctx()) {
            let uv = fill(picture.resolution_vec2(), size);
            painter.image(picture.id(), all, uv, Color32::from_white_alpha((shown * 255.0).round() as u8));
        }
        // keeps the band at the bottom readable over a bright frame
        let dark = |alpha: f32| Color32::from_rgba_unmultiplied(5, 5, 5, (alpha * 255.0).round() as u8);
        wash(painter, size, &[(1.0, dark(0.88)), (0.72, dark(0.55)), (0.5, dark(0.0))]);
        let glow = self.edges.get_or_insert_with(|| {
            let image = film::edges(holiday.colors.glow, size);
            ui.ctx().load_texture("break edges", image, TextureOptions::LINEAR)
        });
        painter.image(glow.id(), all, WHOLE, Color32::WHITE);
        let line = Stroke::new(1.0, hex(whiten(holiday.colors.glow, 0.3)).gamma_multiply(0.7));
        painter.rect_stroke(all, 0.0, line, StrokeKind::Inside);
        true
    }
}

/// How long the window rests after a frame: the agents move at the Mac's 24 a second; without them, or with
/// animations off, only the clock does.
fn pace(agents: bool, still: bool) -> Duration {
    match (agents, still) {
        (true, false) => Duration::from_millis(1000 / 24),
        (true, true) | (false, _) => Duration::from_millis(500),
    }
}

/// The part of a picture that fills the screen without stretching it.
fn fill(picture: Vec2, screen: Vec2) -> Rect {
    let k = (screen.x / picture.x).max(screen.y / picture.y);
    Rect::from_center_size(pos2(0.5, 0.5), vec2(screen.x / (picture.x * k), screen.y / (picture.y * k)))
}

/// A gradient down the screen: shares of its height with their colours, bottom first.
fn wash(painter: &Painter, size: Vec2, stops: &[(f32, Color32)]) {
    let mut mesh = Mesh::default();
    for (i, (y, color)) in (0_u32..).zip(stops) {
        mesh.colored_vertex(pos2(0.0, y * size.y), *color);
        mesh.colored_vertex(pos2(size.x, y * size.y), *color);
        if i > 0 {
            mesh.add_triangle(2 * i - 2, 2 * i - 1, 2 * i);
            mesh.add_triangle(2 * i - 1, 2 * i, 2 * i + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// The eclipse's ring, as long as the break has left, with a white dot at its end.
fn rim(painter: &Painter, scenery: &Scenery, progress: f32) {
    let angle = progress.clamp(0.0, 1.0) * TAU;
    if angle <= 0.0 {
        return;
    }
    let s = scenery.s() as f32;
    let radius = backdrops::ECLIPSE as f32 * s;
    let point = |a: f32| scenery.center() + Vec2::angled(a - FRAC_PI_2) * radius;
    let steps = (angle * 60.0).ceil().max(2.0);
    let points = (0..=steps as usize).map(|i| point(angle * i as f32 / steps)).collect();
    let light = scenery.ink.bar();
    painter.add(Shape::line(points, Stroke::new(2.5 * s, light)));
    painter.circle_filled(point(0.0), 1.25 * s, light);
    painter.circle_filled(point(angle), 4.0 * s, Color32::WHITE);
}

fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// The words measured, ready to lay out.
struct Words {
    title: Arc<Galley>,
    digits: Vec<(Arc<Galley>, f32)>,
    /// The widest digit's width.
    cell: f32,
    label: Arc<Galley>,
    idea: Vec<Arc<Galley>>,
    sparkle: f32,
    small: FontId,
    widths: Widths,
}

fn word(ctx: &Context, text: &str, font: FontId, tracking: f32, ink: Color32) -> Arc<Galley> {
    let format = egui::TextFormat { extra_letter_spacing: tracking, ..egui::TextFormat::simple(font, ink) };
    ctx.fonts_mut(|f| f.layout_job(egui::text::LayoutJob::simple_format(text.into(), format)))
}

/// `text` broken into lines, `first` points of the first one taken.
fn broken(ctx: &Context, text: &str, font: &FontId, first: f32, width: f32) -> Vec<String> {
    let mut job = egui::text::LayoutJob::default();
    job.append(text, first, egui::TextFormat::simple(font.clone(), Color32::WHITE));
    job.wrap.max_width = width;
    let galley = ctx.fonts_mut(|f| f.layout_job(job));
    galley.rows.iter().map(|row| row.text().trim_end().to_owned()).collect()
}

/// A small button's icon with the room after it.
const ICON: f32 = 14.0;
const AFTER_ICON: f32 = 7.0;
const PADDING: f32 = 14.0;

impl Words {
    fn new(ctx: &Context, screen: &BreakScreen, left: f64, size: Vec2, eclipse: bool, band: bool) -> Self {
        let s = scale(size.x);
        let sizes = if band { Sizes::band(s) } else { Sizes::new(s, eclipse) };
        let title_font = fonts::medium(ctx, sizes.title);
        let title = word(ctx, "Time to take a break", title_font, -0.014 * sizes.title, Color32::WHITE);
        let ink = if screen.paused { PAUSED } else { Color32::WHITE };
        let face = fonts::bold(ctx, sizes.digits);
        let measure = |c: char| word(ctx, &c.to_string(), face.clone(), 0.0, ink);
        // every digit as wide as the widest, so the clock stands still as it counts
        let cell = ('0'..='9').map(|c| measure(c).size().x).fold(0.0, f32::max);
        let tracking = -0.029 * sizes.digits;
        let digits: Vec<_> = clock(left)
            .chars()
            .map(|c| {
                let galley = measure(c);
                let width = if c == ':' { galley.size().x } else { cell };
                (galley, width + tracking)
            })
            .collect();
        let label = if screen.paused { "paused" } else { "left in your break" };
        let secondary = Palette::of(Look::Classic, true).secondary;
        let label = word(ctx, label, fonts::text(ctx, sizes.label), 0.8 * s, secondary);
        let small = fonts::text(ctx, 13.0);
        let plain = |text: &str| word(ctx, text, small.clone(), 0.0, Color32::WHITE).size().x;
        let with_icon = |text: &str| ICON + AFTER_ICON + plain(text);
        let font = fonts::text(ctx, sizes.idea);
        let sparkle = sizes.idea * 1.55;
        let idea: Vec<_> =
            screen.idea.iter().flat_map(|i| broken(ctx, &i.text, &font, sparkle, sizes.idea_width)).collect();
        let idea: Vec<_> = idea.iter().map(|line| word(ctx, line, font.clone(), 0.0, IDEA)).collect();
        let lines = idea.iter().enumerate().map(|(i, g)| g.size().x + if i == 0 { sparkle } else { 0.0 }).collect();
        let widths = Widths {
            title: title.size().x,
            clock: digits.iter().map(|d| d.1).sum(),
            label: label.size().x,
            idea: (!idea.is_empty()).then(|| IdeaWidths {
                lines,
                reroll: with_icon("Reroll"),
                surprise: with_icon("Surprise me"),
            }),
            buttons: [
                plain("Back to Work") + 2.0 * PADDING,
                with_icon(pause(screen.paused).0) + 2.0 * PADDING,
                plain("Snooze 5 min") + 2.0 * PADDING,
            ],
        };
        Self { title, digits, cell, label, idea, sparkle, small, widths }
    }

    #[expect(clippy::too_many_arguments)]
    fn paint(&self, ui: &Ui, art: &mut Art, l: &Layout, given: &Given, bar: Color32, left: f64, shadow: Option<f32>) {
        let painter = ui.painter();
        let screen = &given.screen;
        let place = |galley: &Arc<Galley>, x: f32, baseline: f32| {
            if let Some(radius) = shadow {
                shade(painter, galley, stand(galley, x, baseline), radius);
            }
            painter.galley(stand(galley, x, baseline), galley.clone(), Color32::WHITE);
        };
        let line = |galley: &Arc<Galley>, l: Line| place(galley, l.rect.left(), l.baseline);
        line(&self.title, l.title);
        let mut x = l.clock.rect.left();
        // the Mac's font lifts a colon between digits to their middle, and puts a narrow digit in the middle of its cell
        let middle = |galley: &Galley| galley.mesh_bounds.center().y;
        let lift = |galley: &Galley| self.digits.first().map_or(0.0, |(digit, _)| middle(galley) - middle(digit));
        for (digit, width) in &self.digits {
            let colon = digit.text() == ":";
            let up = if colon { lift(digit) } else { 0.0 };
            let aside = if colon { 0.0 } else { (self.cell - digit.size().x) / 2.0 };
            place(digit, x + aside, l.clock.baseline - up);
            x += width;
        }
        if let Some(track) = l.bar {
            let round = CornerRadius::same((track.height() / 2.0) as u8);
            painter.rect_filled(track, round, Color32::from_white_alpha(20));
            let mut filled = track;
            filled.set_width(track.width() * (left / screen.total.max(0.001)).clamp(0.0, 1.0) as f32);
            let color = if screen.paused { Palette::of(Look::Classic, true).secondary } else { bar };
            // too short for two round ends, it is the start of the track's own
            let whole = if filled.width() < track.height() { track } else { filled };
            painter.with_clip_rect(filled).rect_filled(whole, round, color);
        }
        line(&self.label, l.label);
        let act = |action: BreakAction, response: Response| {
            if response.clicked() {
                (given.act)(action);
            }
        };
        if let Some(idea) = &l.idea {
            for (i, (galley, place_at)) in self.idea.iter().zip(&idea.lines).enumerate() {
                let start = if i == 0 { self.sparkle } else { 0.0 };
                place(galley, place_at.rect.left() + start, place_at.baseline);
            }
            if let Some(first) = idea.lines.first() {
                let size = first.rect.height() * 0.84;
                let center = pos2(first.rect.left() + size / 2.0, first.rect.center().y);
                art.symbol(painter, Symbol::Sparkle, center, size, bar);
            }
            let plain = |art: &mut Art, area, symbol, name, tip| {
                small_button(ui, art, area, symbol, name, &self.small).on_hover_text(tip)
            };
            act(BreakAction::Reroll, plain(art, idea.reroll, Symbol::Reroll, "Reroll", "Another idea at your level"));
            let surprise = plain(art, idea.surprise, Symbol::Dice, "Surprise me", "An idea from any level");
            act(BreakAction::SurpriseMe, surprise);
        }
        let (name, symbol) = pause(screen.paused);
        let accent = given.ground.accent();
        let buttons = [
            (BreakAction::BackToWork, "Back to Work", None, Some(accent)),
            (BreakAction::TogglePause, name, Some(symbol), None),
            (BreakAction::Snooze, "Snooze 5 min", None, None),
        ];
        for (area, (action, name, symbol, accent)) in l.buttons.iter().zip(buttons) {
            let mut response = big_button(ui, art, *area, name, symbol, accent, &self.small);
            if action == BreakAction::BackToWork {
                response = response.on_hover_text("End the break early");
            }
            act(action, response);
        }
    }
}

fn pause(paused: bool) -> (&'static str, Symbol) {
    if paused { ("Resume", Symbol::Play) } else { ("Pause", Symbol::Pause) }
}

/// Where a galley goes for its words to stand on `baseline`.
fn stand(galley: &Galley, x: f32, baseline: f32) -> Pos2 {
    let own = galley.rows.first().and_then(|r| Some(r.pos.y + r.glyphs.first()?.pos.y)).unwrap_or(0.0);
    pos2(x, baseline - own)
}

/// Soft black under words over a film: copies around them, each faint, standing in for the Mac's blur.
fn shade(painter: &Painter, galley: &Arc<Galley>, at: Pos2, radius: f32) {
    for (reach, count, alpha) in [(0.35, 6, 14), (0.8, 10, 7)] {
        for i in 0..count {
            let away = Vec2::angled(TAU * i as f32 / count as f32) * radius * reach;
            painter.galley_with_override_text_color(at + away, galley.clone(), Color32::from_black_alpha(alpha));
        }
    }
}

fn press(ui: &Ui, area: Rect, name: &'static str) -> Response {
    let response = ui.interact(area, ui.scope_id().with(name), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, name));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn small_word(ui: &Ui, area: Rect, x: f32, name: &str, font: &FontId, ink: Color32) {
    let galley = word(ui.ctx(), name, font.clone(), 0.0, ink);
    // the middle of the capitals on the button's middle
    let at = stand(&galley, x, area.center().y + font.size * 0.352);
    ui.painter().galley(at, galley, ink);
}

/// An icon and a word without a frame.
fn small_button(ui: &Ui, art: &mut Art, area: Rect, symbol: Symbol, name: &'static str, font: &FontId) -> Response {
    let response = press(ui, area.expand2(vec2(6.0, 4.0)), name);
    let ink = if response.is_pointer_button_down_on() { Color32::from_gray(170) } else { Color32::WHITE };
    art.symbol(ui.painter(), symbol, pos2(area.left() + ICON / 2.0, area.center().y), ICON, ink);
    small_word(ui, area, area.left() + ICON + AFTER_ICON, name, font, ink);
    if response.has_focus() {
        focus_ring(ui, response.rect);
    }
    response
}

fn focus_ring(ui: &Ui, area: Rect) {
    let round = CornerRadius::same((area.height() / 2.0) as u8);
    ui.painter().rect_stroke(area.expand(2.0), round, Stroke::new(2.0, Color32::WHITE), StrokeKind::Outside);
}

fn big_button(
    ui: &Ui,
    art: &mut Art,
    area: Rect,
    name: &'static str,
    symbol: Option<Symbol>,
    accent: Option<(Color32, Color32)>,
    font: &FontId,
) -> Response {
    let response = press(ui, area, name);
    let (fill, ink) = accent.unwrap_or((Color32::from_white_alpha(52), Color32::WHITE));
    let fill = if response.is_pointer_button_down_on() {
        fill.gamma_multiply(0.75)
    } else if response.hovered() {
        fill.gamma_multiply(if accent.is_some() { 0.9 } else { 1.35 })
    } else {
        fill
    };
    ui.painter().rect_filled(area, CornerRadius::same((area.height() / 2.0) as u8), fill);
    let mut x = area.left() + PADDING;
    if let Some(symbol) = symbol {
        art.symbol(ui.painter(), symbol, pos2(x + ICON / 2.0, area.center().y), ICON * 0.8, ink);
        x += ICON + AFTER_ICON;
    }
    small_word(ui, area, x, name, font, ink);
    if response.has_focus() {
        focus_ring(ui, area);
    }
    response
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod tests;
