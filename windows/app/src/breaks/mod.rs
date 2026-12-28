//! Breaks in the app: the countdown beside the rail, the cup and its menu, the Breaks pane and the sounds. When a break
//! comes and goes is `pulse_core::breaks`; the break screen itself is drawn by `scenes`.

mod pane;

use crate::{
    agents::Shared,
    battery::all_sounds,
    dock::{Dock, Edge},
    palette::{self, Palette},
    platform,
    plug::{Click, Feature, Host, Ink, Pane, Popup, Slot, SlotId, Spot, Wake},
    ring,
    scenes::{Company, Ground, Screens},
    settings::{self, menu_item},
};
use eframe::egui::{self, Align2, Color32, Painter, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};
use pulse_core::battery::sounds::find;
use pulse_core::breaks::{self, BreakAction, BreakSettings, Phase, Simulated};
use pulse_core::json::{Json, obj};
use pulse_core::signals::{Change, Signals};
use pulse_core::time::{SystemClock, unix_secs};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, SystemTime};

/// Its section of the settings file, its name for the sounds, and the file names' prefix.
const NAME: &str = "breaks";
const PAUSES: [(&str, f64); 4] =
    [("30 minutes", 1800.0), ("1 hour", 3600.0), ("2 hours", 7200.0), ("Indefinitely", f64::INFINITY)];

pub struct Breaks {
    engine: breaks::Breaks,
    folder: Option<PathBuf>,
    /// The settings file is read at the first tick, which is the first time there is one.
    opened: bool,
    signals: Signals,
    changes: Receiver<(Change, SystemTime)>,
    wake: Wake,
    shown: Phase,
    /// The countdown last drawn: the shell still draws it while the pill shrinks back into the rail.
    last_countdown: Option<breaks::Countdown>,
    pill_width: f32,
    pane: pane::State,
    /// The agents in Rex, for the break screen. `None` in a test, which must never look for a real Rex.
    agents: Option<Shared>,
    screens: Screens,
    /// What the break screen's buttons ask for, from their windows to the next tick.
    asks: (Sender<BreakAction>, Receiver<BreakAction>),
}

fn now() -> f64 {
    unix_secs(SystemTime::now())
}

impl Breaks {
    /// `folder`: where the clocks and the history are kept. `None`, for a preview or a test, keeps them in memory.
    pub fn new(signals: Signals, wake: &Wake, folder: Option<PathBuf>) -> Self {
        let (heard, changes) = channel();
        let woken = wake.clone();
        signals.subscribe(move |change, at| {
            // A change breaks made themselves needs no second look.
            if change != Change::Break && heard.send((change, at)).is_ok() {
                woken.now();
            }
        });
        let engine = breaks::Breaks::open(None, Box::new(SystemClock), BreakSettings::default(), now(), None);
        Self {
            engine,
            folder,
            opened: false,
            signals,
            changes,
            wake: wake.clone(),
            shown: Phase::Working,
            last_countdown: None,
            pill_width: 150.0,
            pane: pane::State::default(),
            agents: None,
            screens: Screens::default(),
            asks: channel(),
        }
    }

    pub fn with_agents(self, agents: Shared) -> Self {
        Self { agents: Some(agents), ..self }
    }

    /// Who keeps the user company on the break screen.
    fn company(&self, host: &Host) -> Company {
        let shared = self.agents.as_ref();
        Company {
            agents: shared.map(|a| a.rex.agents()).unwrap_or_default(),
            helpers: shared.map_or(0, |a| a.helpers.load(Ordering::Relaxed)),
            pet_on_left: host.edge == Edge::Left,
        }
    }

    fn want_agents(&self, on: bool) {
        if let Some(agents) = &self.agents {
            agents.rex.want(on, NAME);
        }
    }

    fn open(&mut self, host: &mut Host) {
        self.opened = true;
        let signed_in = platform::signed_in_at().map(unix_secs);
        self.engine = breaks::Breaks::open(self.folder.take(), Box::new(SystemClock), read(host), now(), signed_in);
        let text = |key| host.prefs.get(NAME, key).as_str().map(str::to_owned);
        self.engine.simulated = Simulated {
            idea: text("simulatedIdea"),
            holiday: text("simulatedHoliday"),
            backdrop: text("simulatedBreakBackdrop").and_then(|key| breaks::Backdrop::from_key(&key)),
        };
        if let Some(name) = text("simulatedBreak")
            && self.engine.simulate(&name, now())
        {
            host.prefs.set(NAME, "simulatedBreak", Json::Null);
        }
    }

    /// After anything that can move a break along: its sound, its log lines, and a redraw if something shows.
    fn after(&mut self, host: &mut Host) {
        let output = self.engine.take_output();
        if let Some(file) = output.sound.and_then(|sound| find(Some(&sound), &all_sounds())) {
            host.sounds.play(NAME, &file.to_string_lossy());
        }
        for line in output.log {
            platform::debug_line(&format!("Pulse breaks: {line}"));
        }
        let phase = self.engine.phase();
        self.signals.set_break_on_screen(phase.on_screen());
        self.want_agents(phase.on_screen() && self.engine.settings().show_agents);
        // The time left moves on; at rest nothing on screen does.
        if phase != self.shown || phase != Phase::Working {
            self.shown = phase;
            host.changed();
        }
    }

    fn act(&mut self, host: &mut Host, what: impl FnOnce(&mut breaks::Breaks, f64)) {
        what(&mut self.engine, now());
        self.after(host);
        host.changed();
    }

    fn paused(&self) -> Option<String> {
        let until = self.engine.paused_until(now())?;
        Some(format!("Paused until {}", breaks::pause_end(until, &SystemClock)))
    }

    /// Until when breaks are paused, over the line that resumes them. Returns whether it was chosen.
    fn resume_line(&mut self, ui: &mut Ui, host: &mut Host, paused: &str) -> bool {
        ui.label(settings::caption(ui, &format!("Breaks p{}", &paused[1..])));
        let chosen = menu_item(ui, "Resume breaks", None);
        if chosen {
            self.act(host, |engine, now| engine.resume_breaks(now));
        }
        chosen
    }

    /// How long to pause for, under a heading. Returns whether one was chosen.
    fn pause_lines(&mut self, ui: &mut Ui, host: &mut Host, heading: &str) -> bool {
        ui.label(settings::caption(ui, heading));
        let mut done = false;
        for (title, seconds) in PAUSES {
            if menu_item(ui, title, None) {
                self.act(host, |engine, now| engine.pause_breaks(seconds, now));
                done = true;
            }
        }
        done
    }
}

/// The settings as the file has them.
fn read(host: &Host) -> BreakSettings {
    let mut saved = obj([]);
    for (key, _) in BreakSettings::default().to_json().members().unwrap_or_default() {
        saved.set(key, host.prefs.get(NAME, key).clone());
    }
    BreakSettings::from_json(&saved)
}

fn write(host: &mut Host, settings: &BreakSettings) {
    for (key, value) in settings.to_json().members().unwrap_or_default() {
        // One that is still the default and was never saved stays out of the file.
        if *value != *BreakSettings::default().to_json().get(key) || !host.prefs.get(NAME, key).is_null() {
            host.prefs.set(NAME, key, value.clone());
        }
    }
}

impl Feature for Breaks {
    fn tick(&mut self, host: &mut Host) -> Option<Duration> {
        if !self.opened {
            self.open(host);
        }
        // Break backgrounds are chosen in the Appearance pane.
        let (saved, signals) = (read(host), self.signals.now());
        self.engine.set_settings(saved, now(), &signals);
        while let Ok((change, at)) = self.changes.try_recv() {
            self.engine.signal(change, unix_secs(at), &signals);
        }
        while let Ok(action) = self.asks.1.try_recv() {
            self.engine.act(action, now());
        }
        if self.engine.needs_ticks() {
            self.engine.tick(now(), &signals);
        }
        self.after(host);
        let left = self.engine.countdown(now()).map(|c| c.left).or(self.engine.screen(now()).map(|s| s.left));
        let next = left.map_or(1.0, |left| left.clamp(0.02, 1.0));
        self.engine.needs_ticks().then(|| Duration::from_secs_f64(next))
    }

    fn popup(&self) -> Option<Popup> {
        self.engine.countdown(now()).map(|_| Popup { at: Spot::Rail, width: self.pill_width })
    }

    fn draw_popup(&mut self, ui: &mut Ui, host: &mut Host) -> f32 {
        self.last_countdown = self.engine.countdown(now()).or(self.last_countdown);
        let Some(countdown) = self.last_countdown else { return PILL };
        let color = &self.engine.settings().color;
        // A theme's own bar stands in for the default colour, never for one the person picked.
        let themed = host.palette.break_bar().filter(|_| *color == breaks::scene::STANDARD.name);
        let bar = themed.unwrap_or_else(|| palette::rgb(breaks::Colors::of(color).bar));
        let (click, width) = pill(ui, &countdown, host.palette, bar);
        self.pill_width = width;
        match click {
            Some(PillClick::Start) => self.act(host, |engine, now| engine.start_now(now)),
            Some(PillClick::Skip) => self.act(host, |engine, now| engine.dismiss_countdown(now)),
            None => {}
        }
        PILL
    }

    fn slots(&self, _: &Ink) -> Vec<Slot<'_>> {
        if !self.engine.settings().enabled {
            return Vec::new();
        }
        let paused = self.paused();
        let badge = paused.is_some();
        vec![Slot {
            action: "Pause or resume breaks",
            value: paused.unwrap_or_else(|| "On".into()),
            needs_you: Some(self.engine.countdown(now()).is_some()),
            ..Slot::new(SlotId::Cup, "Breaks", move |painter, center, size, ink| {
                cup(painter, center, size, ink.palette, badge);
            })
        }]
    }

    fn click(&mut self, slot: &SlotId, _: Click, host: &mut Host) {
        host.toggle_card(slot.clone());
    }

    fn card_width(&self, _: &SlotId) -> f32 {
        230.0
    }

    fn card(&mut self, _: &SlotId, ui: &mut Ui, host: &mut Host) -> f32 {
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut done = false;
        if let Some(paused) = self.paused() {
            done |= self.resume_line(ui, host, &paused);
            ui.separator();
            done |= self.pause_lines(ui, host, "Pause from now");
        } else {
            done |= self.pause_lines(ui, host, "Pause breaks");
        }
        ui.separator();
        if menu_item(ui, "Break settings…", None) {
            host.open_settings(Pane::Breaks);
            done = true;
        }
        if done {
            host.close_card();
        }
        ui.min_rect().bottom()
    }

    /// For when the cup isn't on the rail: pausing, or resuming while paused.
    fn rail_menu(&mut self, ui: &mut Ui, host: &mut Host) -> bool {
        if !self.engine.settings().enabled {
            return false;
        }
        ui.separator();
        match self.paused() {
            Some(paused) => self.resume_line(ui, host, &paused),
            None => self.pause_lines(ui, host, "Pause breaks"),
        }
    }

    fn panes(&self) -> &'static [Pane] {
        &[Pane::Breaks]
    }

    fn pane(&mut self, _: Pane, ui: &mut Ui, dock: &mut Dock, host: &mut Host) {
        let before = self.engine.settings().clone();
        let mut edited = before.clone();
        self.pane.rex_found = self.agents.as_ref().is_some_and(|a| a.found.load(Ordering::Relaxed));
        pane::draw(ui, dock.look, &mut edited, &self.engine, &mut self.pane, &mut host.sounds);
        if edited != before {
            write(host, &edited);
            let signals = self.signals.now();
            self.act(host, |engine, now| engine.set_settings(edited, now, &signals));
            self.wake.now(); // breaks just turned on have no tick yet
        }
    }

    fn usage_line(&self) -> Option<String> {
        self.engine.next_text(now())
    }

    fn windows(&mut self, ctx: &egui::Context, displays: &[Rect], host: &mut Host) {
        let Some(screen) = self.engine.screen(now()) else { return self.screens.hide() };
        let ground = Ground { palette: Some(host.palette) };
        let company = self.company(host);
        let (asks, wake) = (self.asks.0.clone(), self.wake.clone());
        self.screens.show(ctx, displays, &screen, &company, &ground, move |action| {
            if asks.send(action).is_ok() {
                wake.now();
            }
        });
    }

    fn quit(&mut self) {
        self.engine.quit(now());
        self.want_agents(false);
    }
}

const PILL: f32 = 52.0;

#[derive(Debug, PartialEq)]
enum PillClick {
    Start,
    Skip,
}

/// The seconds in a ring that empties, and the break's length beside it. A click starts the break, the × skips it.
/// Returns the width it needs.
fn pill(ui: &mut Ui, countdown: &breaks::Countdown, palette: Palette, bar: Color32) -> (Option<PillClick>, f32) {
    let bounds = Rect::from_min_size(ui.max_rect().min, vec2(ui.max_rect().width(), PILL));
    let center = bounds.left_center() + vec2(7.0 + 19.0, 0.0);
    let seconds = countdown.left.max(0.0).ceil();
    let text = |ui: &Ui, text: String, size, weight, color| {
        let text = RichText::new(text).size(size).variation(b"wght", weight).color(color);
        egui::WidgetText::from(text).into_galley(ui, None, f32::INFINITY, egui::TextStyle::Body)
    };
    let label = text(ui, breaks::length_label(countdown.length), 13.0, 500.0, palette.primary);
    let label_at = pos2(center.x + 19.0 + 9.0, center.y - label.size().y / 2.0);
    let start = Rect::from_min_max(bounds.min, pos2(label_at.x + label.size().x + 3.0, bounds.max.y));
    let skip = Rect::from_center_size(pos2(start.right() + 3.0 + 12.0, center.y), vec2(24.0, 24.0));
    let width = skip.right() + 12.0 - bounds.left();

    let start = ui.interact(start, ui.make_persistent_id("start break"), Sense::click());
    start.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Break in {seconds} seconds. Start the break now"))
    });
    let left = (countdown.left / countdown.total * 100.0) as f32;
    if palette.groove().is_some() {
        ring::gauge(ui.painter(), center, 38.0, left, bar, palette);
    } else {
        ring::arc(ui.painter(), center, 19.0, Stroke::new(4.0, palette.track), 100.0);
        ring::arc(ui.painter(), center, 19.0, Stroke::new(4.0, bar), left);
    }
    let number = text(ui, format!("{seconds}"), 15.0, 600.0, palette.on_ring());
    let at = Align2::CENTER_CENTER.anchor_size(center, number.size()).min;
    ui.painter().galley(at, number, palette.primary);
    ui.painter().galley(label_at, label, palette.primary);

    let cross = ui.interact(skip, ui.make_persistent_id("skip break"), Sense::click());
    cross.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Skip this break"));
    let visuals = ui.style().interact(&cross);
    ui.painter().circle(skip.center(), 11.0, visuals.weak_bg_fill, visuals.bg_stroke);
    for d in [vec2(3.5, 3.5), vec2(3.5, -3.5)] {
        ui.painter().line_segment([skip.center() - d, skip.center() + d], Stroke::new(1.5, palette.primary));
    }
    let click = if cross.clicked() {
        Some(PillClick::Skip)
    } else if start.clicked() {
        Some(PillClick::Start)
    } else {
        None
    };
    for (response, tip) in [
        (start, "Click to start the break now. It starts by itself when the ring is empty."),
        (cross, "Skip this break"),
    ] {
        response.on_hover_text(tip);
    }
    // The ring's end moves four points a second: this keeps each step under half a point.
    ui.ctx().request_repaint_after(Duration::from_millis(100));
    (click, width)
}

/// A cup on its saucer, with a pause badge while breaks are paused.
fn cup(painter: &Painter, center: Pos2, size: f32, palette: Palette, paused: bool) {
    let unit = size / 52.0;
    let at = |x: f32, y: f32| center + vec2(x, y) * unit;
    let stroke = Stroke::new(1.8 * unit, palette.primary);
    let quarter = |from: Pos2, corner: Pos2, to: Pos2| {
        egui::epaint::QuadraticBezierShape::from_points_stroke([from, corner, to], false, palette::CLEAR, stroke)
            .flatten(None)
    };
    let mut body = vec![at(-9.0, -7.0), at(-9.0, -1.0)];
    body.extend(quarter(at(-9.0, -1.0), at(-9.0, 5.0), at(-3.5, 5.0)));
    body.extend(quarter(at(1.5, 5.0), at(7.0, 5.0), at(7.0, -1.0)));
    body.push(at(7.0, -7.0));
    painter.add(Shape::closed_line(body, stroke));
    let mut handle = quarter(at(7.0, -5.0), at(12.0, -5.5), at(11.5, -2.0));
    handle.extend(quarter(at(11.5, -2.0), at(11.0, 1.5), at(6.5, 1.5)));
    painter.add(Shape::line(handle, stroke));
    painter.line_segment([at(-11.0, 9.0), at(10.0, 9.0)], stroke);
    if paused {
        let badge = at(10.5, 9.5);
        painter.circle_filled(badge, 7.5 * unit, palette::PAUSED);
        for x in [-1.8, 1.8] {
            let bar = Rect::from_center_size(badge + vec2(x, 0.0) * unit, vec2(2.0, 6.5) * unit);
            painter.rect_filled(bar, 0.5 * unit, palette::ON_PAUSED);
        }
    }
}

#[cfg(test)]
mod tests;
