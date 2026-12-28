//! The battery's ring, card, alerts and Settings pane. The rules and Windows' numbers are in `pulse_core::battery`.

#[cfg(windows)]
mod pick;

use crate::{
    dock::Dock,
    palette::Palette,
    plug::{Caption, Feature, Host, Ink, Pane, Slot, SlotId, Wake},
    preview::Preview,
    ring,
    settings::{caption, divider, row, section, toggle_row},
};
use eframe::egui::{self, Align, Color32, Layout, Painter, Pos2, Rect, RichText, Stroke, Ui, pos2, vec2};
use pulse_core::battery::{
    Alerts, Details, Level, Reading, Settings, alert_text, alert_title, push_text, pushover,
    sounds::{self, Sound},
};
use std::ops::RangeInclusive;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// This feature's section in the settings file and its name to the sound player.
const NAME: &str = "battery";
const SOUND_PREVIEW: &str = "battery preview";
/// How often the open card is read again.
const CARD_EVERY: Duration = Duration::from_secs(5);

/// What a thread of this feature's came back with.
enum News {
    Details(Details),
    #[cfg_attr(not(windows), allow(dead_code))]
    Imported(sounds::Import),
    Pushed(Result<(), String>),
}

pub struct Battery {
    wake: Wake,
    news: (Sender<News>, Receiver<News>),
    loaded: bool,
    settings: Settings,
    simulated: Option<Reading>,
    reading: Option<Reading>,
    alerts: Alerts,
    alert: Option<Level>,
    card_open: bool,
    details: Option<Details>,
    details_asked: Option<Instant>,
    pane_drawn: f64,
    sounds: Vec<Sound>,
    pushover_ready: bool,
    import_result: String,
    push_result: String,
}

impl Battery {
    pub fn new(wake: &Wake) -> Self {
        #[cfg(all(windows, not(test)))]
        {
            let wake = wake.clone();
            pulse_core::battery::watch(move || wake.now());
        }
        Self {
            wake: wake.clone(),
            news: channel(),
            loaded: false,
            settings: Settings::default(),
            simulated: None,
            reading: None,
            alerts: Alerts::default(),
            alert: None,
            card_open: false,
            details: None,
            details_asked: None,
            pane_drawn: f64::NEG_INFINITY,
            sounds: Vec::new(),
            pushover_ready: false,
            import_result: String::new(),
            push_result: String::new(),
        }
    }

    /// Runs `work` on a thread of its own; its news arrives in the next `tick`.
    fn later(&self, work: impl FnOnce() -> Option<News> + Send + 'static) {
        let (news, wake) = (self.news.0.clone(), self.wake.clone());
        std::thread::spawn(move || {
            if let Some(result) = work() {
                let _ = news.send(result);
                wake.now();
            }
        });
    }

    fn hear(&mut self, news: News) {
        match news {
            News::Details(details) => self.details = Some(details),
            News::Imported(result) => {
                self.import_result = result.message();
                self.sounds = all_sounds();
            }
            News::Pushed(result) => self.push_result = result.err().unwrap_or_else(|| "Sent".into()),
        }
    }

    /// Brings the alert in line with the reading and the settings.
    fn judge(&mut self, host: &mut Host) {
        let step = self.alerts.update(self.reading, &self.settings);
        if (step.close || step.show.is_some()) && self.alert.take().is_some() {
            host.sounds.stop(NAME);
            host.changed();
        }
        let (Some(level), Some(reading)) = (step.show, self.reading) else { return };
        self.alert = Some(level);
        host.changed();
        let critical = level == Level::Critical;
        let (sound, repeats) = if critical {
            (&self.settings.critical_sound, self.settings.critical_loops)
        } else {
            (&self.settings.low_sound, self.settings.low_loops)
        };
        if let Some(file) = sounds::find(sound.as_deref(), &all_sounds()) {
            let file = file.to_string_lossy();
            if repeats { host.sounds.repeat(NAME, &file) } else { host.sounds.play(NAME, &file) }
        }
        if critical && self.settings.pushover && !previewing() {
            let (title, message) = push_text(reading, std::env::var("COMPUTERNAME").ok().as_deref());
            self.later(move || {
                let env = pushover::read_env()?; // no keys, no push: Settings says so
                let _ = pushover::push(&pulse_core::UreqClient::new(), Some(&env), &title, &message);
                None
            });
        }
    }

    fn sound_row(
        ui: &mut Ui,
        host: &mut Host,
        sounds: &[Sound],
        title: &str,
        sound: &mut Option<String>,
        loops: &mut bool,
    ) {
        row(ui, 36.0, |ui| {
            ui.label(title);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let on = sound.is_some();
                let label = format!("Loop {}", title.to_lowercase());
                let check = ui.add_enabled(on, egui::Checkbox::new(loops, "Loop"));
                ui.ctx().accesskit_node_builder(check.id, |n| n.set_label(label));

                let play = ui.add_enabled(on, egui::Button::new("").min_size(vec2(28.0, 28.0)));
                let ink = if on { ui.visuals().text_color() } else { ui.visuals().weak_text_color() };
                let c = play.rect.center() + vec2(1.0, 0.0);
                let triangle = [vec2(-4.0, -5.0), vec2(5.0, 0.0), vec2(-4.0, 5.0)].map(|v| c + v);
                ui.painter().add(egui::Shape::convex_polygon(triangle.into(), ink, Stroke::NONE));
                ui.ctx().accesskit_node_builder(play.id, |n| n.set_label(format!("Play {}", title.to_lowercase())));
                if play.on_hover_text("Play this sound once; click again to stop").clicked() {
                    if host.sounds.is_playing(SOUND_PREVIEW) {
                        host.sounds.stop(SOUND_PREVIEW);
                    } else if let Some(file) = sounds::find(sound.as_deref(), sounds) {
                        host.sounds.play(SOUND_PREVIEW, &file.to_string_lossy());
                    }
                }

                let shown = sound.clone().unwrap_or_else(|| "None".into());
                let combo = egui::ComboBox::from_id_salt(title).width(150.0).truncate().selected_text(shown);
                let combo = combo.show_ui(ui, |ui| {
                    ui.selectable_value(sound, None, "None");
                    for known in sounds {
                        ui.selectable_value(sound, Some(known.name.clone()), &known.name);
                    }
                });
                ui.ctx().accesskit_node_builder(combo.response.id, |n| n.set_label(title));
            });
        });
    }
}

fn previewing() -> bool {
    cfg!(test) || Preview::requested().is_some()
}

/// The person's imported sounds, then Windows' own, for any sound picker. `sounds::find` gives a chosen one's file.
pub fn all_sounds() -> Vec<Sound> {
    if cfg!(test) {
        return Vec::new();
    }
    pulse_core::storage::data_dir().map(|dir| sounds::all(&sounds::folders(&dir))).unwrap_or_default()
}

fn read() -> Option<Reading> {
    #[cfg(all(windows, not(test)))]
    return pulse_core::battery::read();
    #[cfg(any(not(windows), test))]
    None
}

fn read_details() -> Details {
    #[cfg(all(windows, not(test)))]
    return pulse_core::battery::details();
    #[cfg(any(not(windows), test))]
    Details::default()
}

fn color(level: Level, palette: Palette) -> Color32 {
    match level {
        Level::Ok => palette.battery(),
        Level::Low => palette.low(),
        Level::Critical => palette.alert,
    }
}

fn bolt(painter: &Painter, center: Pos2, height: f32, ink: Color32) {
    // Two halves, since only convex shapes can be filled.
    let halves = [[(0.62, 0.0), (0.12, 0.58), (0.55, 0.58)], [(0.38, 1.0), (0.88, 0.42), (0.45, 0.42)]];
    for half in halves {
        let points = half.map(|(x, y)| center + vec2((x - 0.5) * 0.8, y - 0.5) * height);
        painter.add(egui::Shape::convex_polygon(points.into(), ink, Stroke::NONE));
    }
}

/// A battery filled to the nearest quarter.
fn cell(painter: &Painter, center: Pos2, width: f32, percent: u8, ink: Color32) {
    let line = (width * 0.07).max(1.0);
    let body = Rect::from_center_size(center - vec2(width * 0.04, 0.0), vec2(width * 0.9, width * 0.48));
    painter.rect_stroke(body, width * 0.12, Stroke::new(line, ink), egui::StrokeKind::Inside);
    let nub = Rect::from_center_size(pos2(body.right() + width * 0.06, center.y), vec2(width * 0.06, width * 0.18));
    painter.rect_filled(nub, width * 0.03, ink);
    let mut charge = body.shrink(line * 2.0);
    let quarters = (u16::from(percent) + 12) / 25;
    charge.set_width(charge.width() * f32::from(quarters.min(4)) / 4.0);
    if quarters > 0 {
        painter.rect_filled(charge, width * 0.05, ink);
    }
}

fn stepper(ui: &mut Ui, label: &str, name: &str, value: &mut u8, range: RangeInclusive<u8>) {
    row(ui, 36.0, |ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            for (sign, what, to) in [
                ("+", "Raise", value.saturating_add(Settings::STEP)),
                ("−", "Lower", value.saturating_sub(Settings::STEP)),
            ] {
                let button = egui::Button::new(sign).min_size(vec2(28.0, 28.0));
                let button = ui.add_enabled(range.contains(&to), button);
                ui.ctx().accesskit_node_builder(button.id, |n| {
                    n.set_label(format!("{what} {name}"));
                    n.set_value(format!("{value} percent"));
                });
                if button.clicked() {
                    *value = to;
                }
            }
            ui.label(format!("{value}%"));
        });
    });
}

impl Feature for Battery {
    fn slots(&self, ink: &Ink) -> Vec<Slot<'_>> {
        let Some(reading) = self.reading.filter(|_| self.settings.show_in_rail) else { return Vec::new() };
        let level = self.settings.level(reading.percent);
        let ink = if level == Level::Critical { ink.palette.alert } else { ink.palette.primary };
        vec![Slot {
            value: reading.summary(),
            caption: Caption::Number(format!("{}%", reading.percent), ink),
            needs_you: Some(!reading.on_ac && level != Level::Ok),
            ..Slot::new(SlotId::Battery, "Battery", move |painter, center, size, ink| {
                let palette = ink.palette;
                ring::gauge(painter, center, size, f32::from(reading.percent.max(1)), color(level, palette), palette);
                if reading.on_ac {
                    bolt(painter, center, size * 0.38, palette.on_ring());
                } else {
                    cell(painter, center, size * 0.42, reading.percent, palette.on_ring());
                }
            })
        }]
    }

    fn card(&mut self, _: &SlotId, ui: &mut Ui, _: &mut Host) -> f32 {
        let Some(reading) = self.reading else { return ui.min_rect().bottom() };
        ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), egui::Sense::hover());
            let ink = ui.visuals().text_color();
            if reading.on_ac {
                bolt(ui.painter(), rect.center(), 17.0, ink);
            } else {
                cell(ui.painter(), rect.center(), 22.0, 75, ink);
            }
            crate::heading(ui, "Battery");
        });
        ui.add_space(8.0);
        // Until the first read only the charge: a default would claim "not charging" for a moment.
        let status = self.details.as_ref().map_or_else(|| format!("{}%", reading.percent), |d| d.status(reading));
        ui.label(status);
        let lines = self.details.as_ref().map(|d| d.lines(reading)).unwrap_or_default();
        if !lines.is_empty() {
            ui.add_space(8.0);
        }
        for line in lines {
            ui.label(caption(ui, &line));
        }
        ui.min_rect().bottom()
    }

    fn card_moved(&mut self, _: &SlotId, open: bool, _: &mut Host) {
        self.card_open = open;
        self.details = None;
        self.details_asked = None;
        self.wake.now();
    }

    fn panes(&self) -> &'static [Pane] {
        &[Pane::Battery]
    }

    fn pane(&mut self, _: Pane, ui: &mut Ui, dock: &mut Dock, host: &mut Host) {
        let Some(reading) = self.reading else {
            section(ui, "", |ui| {
                row(ui, 36.0, |ui| ui.label("This PC has no battery."));
            });
            return;
        };
        let now = ui.input(|i| i.time);
        if now - self.pane_drawn > 1.0 {
            self.sounds = all_sounds();
            self.pushover_ready =
                !previewing() && pushover::read_env().is_some_and(|env| pushover::Keys::parse(&env).is_some());
        }
        self.pane_drawn = now;
        let mut s = self.settings.clone();
        let look = dock.look;
        section(ui, "", |ui| {
            toggle_row(ui, look, "Show the battery in the rail", "", &mut s.show_in_rail);
            divider(ui);
            toggle_row(ui, look, "Alert when the battery is low", "", &mut s.alerts);
            divider(ui);
            // Usable with the alerts off too: the ring's colour follows them.
            let (low, critical) = (s.low_range(), s.critical_range());
            stepper(ui, "Yellow and low alert at", "yellow and low battery alert threshold", &mut s.low_percent, low);
            divider(ui);
            let name = "red and critical battery alert threshold";
            stepper(ui, "Red and critical alert at", name, &mut s.critical_percent, critical);
            divider(ui);
            ui.add_enabled_ui(s.alerts, |ui| {
                Self::sound_row(ui, host, &self.sounds, "Low sound", &mut s.low_sound, &mut s.low_loops);
                divider(ui);
                Self::sound_row(ui, host, &self.sounds, "Critical sound", &mut s.critical_sound, &mut s.critical_loops);
            });
            divider(ui);
            row(ui, 60.0, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Import Sounds…").clicked() {
                        #[cfg(windows)]
                        if let Some(dir) = pulse_core::storage::data_dir() {
                            let owner = pick::owner();
                            self.later(move || {
                                let files = pick::sounds(owner)?;
                                Some(News::Imported(sounds::import(&files, &sounds::folder(&dir), pick::playable)))
                            });
                        }
                    }
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.add_space(6.0);
                        ui.label("Your own sounds");
                        let hint = "Any audio file Windows plays. Copied into Pulse's folder.";
                        let text = if self.import_result.is_empty() { hint } else { &self.import_result };
                        ui.label(caption(ui, text));
                    });
                });
            });
            divider(ui);
            let hint = if previewing() {
                "Off in a preview (never reads pushover.env)".to_owned()
            } else if self.pushover_ready {
                format!("Through Pushover, with the keys in {}", pushover::FILE)
            } else {
                format!("Needs Pushover's PUSHOVER_USER and PUSHOVER_TOKEN in {}", pushover::FILE)
            };
            ui.add_enabled_ui(s.alerts && self.pushover_ready, |ui| {
                let mut on = self.pushover_ready && s.pushover;
                if toggle_row(ui, look, "Push to your phone when critical", &hint, &mut on) {
                    s.pushover = on;
                }
                if self.pushover_ready {
                    divider(ui);
                    row(ui, 36.0, |ui| {
                        ui.label(&self.push_result);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Send Test Push").clicked() {
                                self.push_result = "Sending…".into();
                                self.later(|| {
                                    let http = pulse_core::UreqClient::new();
                                    let env = pushover::read_env();
                                    let text = "Battery alerts will reach you here.";
                                    Some(News::Pushed(pushover::push(&http, env.as_deref(), "Pulse test", text)))
                                });
                            }
                        });
                    });
                }
            });
        });
        ui.add_space(8.0);
        ui.label(caption(
            ui,
            "An alert stays on screen with its sound until you click Dismiss or plug in. It never goes to Windows' notifications.",
        ));
        if reading.simulated {
            let text = "Simulated battery. Take simulatedBattery out of settings.json to return to the real one.";
            ui.label(RichText::new(text).size(12.0).color(host.palette.alert));
        }
        if s != self.settings {
            for (key, value) in s.saved() {
                host.prefs.set(NAME, key, value);
            }
            self.settings = s;
            self.judge(host);
            host.changed();
        }
    }

    fn alert_open(&self) -> bool {
        self.alert.is_some()
    }

    fn alert(&mut self, ui: &mut Ui, host: &mut Host) {
        let Some(level) = self.alert else { return };
        let palette = host.palette;
        ui.vertical_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(56.0, 40.0), egui::Sense::hover());
            let charge = if level == Level::Critical { 0 } else { 25 };
            cell(ui.painter(), rect.center(), 56.0, charge, color(level, palette));
            let title = crate::heading(ui, alert_title(level));
            let percent = self.reading.map_or_else(|| "—".into(), |r| format!("{}%", r.percent));
            ui.ctx().accesskit_node_builder(title, |n| {
                n.set_live(egui::accesskit::Live::Assertive);
                n.set_label(format!("{}: {percent}", alert_title(level)));
            });
            let ink = if level == Level::Critical { palette.alert } else { ui.visuals().text_color() };
            crate::semibold(ui, RichText::new(percent).size(44.0).color(ink), egui::Sense::hover());
            ui.weak(alert_text(self.reading));
        });
    }

    fn alert_dismissed(&mut self, host: &mut Host) {
        self.alert = None;
        host.sounds.stop(NAME);
    }

    fn tick(&mut self, host: &mut Host) -> Option<Duration> {
        if !std::mem::replace(&mut self.loaded, true) {
            self.settings = Settings::read(|key| host.prefs.get(NAME, key));
            self.simulated = host.prefs.get(NAME, "simulatedBattery").as_str().and_then(Reading::simulated);
        }
        while let Ok(news) = self.news.1.try_recv() {
            self.hear(news);
            host.changed();
        }
        let reading = self.simulated.or_else(read);
        if reading != self.reading {
            self.reading = reading;
            host.changed();
        }
        self.judge(host);
        reading?; // `watch` wakes this feature when a battery appears
        if !self.card_open {
            return Some(Duration::from_secs(60)); // the time left changes between percents
        }
        if self.details_asked.is_none_or(|asked| asked.elapsed() >= CARD_EVERY) {
            self.details_asked = Some(Instant::now());
            self.later(|| Some(News::Details(read_details())));
        }
        Some(CARD_EVERY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plug::{Plugs, tests::plugs};

    /// The feature on a made-up battery, ticked once. Tests use no real battery, sounds or push keys.
    fn on(spec: &str, settings: &[(&str, pulse_core::json::Json)]) -> (egui::Context, Battery, Plugs) {
        let ctx = egui::Context::default();
        let mut plugs = plugs(&ctx, Vec::new());
        plugs.host.prefs.set(NAME, "simulatedBattery", spec);
        for (key, value) in settings {
            plugs.host.prefs.set(NAME, key, value.clone());
        }
        let mut battery = Battery::new(&Wake::new(&ctx));
        battery.tick(&mut plugs.host);
        (ctx, battery, plugs)
    }

    fn texts(ctx: &egui::Context, mut draw: impl FnMut(&mut Ui)) -> Vec<String> {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(520.0, 900.0)));
        let mut out = ctx.run_ui(egui::RawInput { screen_rect, ..Default::default() }, |ui| draw(ui));
        out.textures_delta.clear();
        crate::palette::tests::painted_shapes(&out)
            .iter()
            .filter_map(|shape| match shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    fn slots(ctx: &egui::Context, battery: &Battery) -> Vec<(String, String)> {
        let palette = Palette::of(crate::dock::Look::Windows, true);
        let ink = Ink { marks: &ring::Marks::load(ctx), palette, remaining: true, in_use: false };
        let caption = |slot: &Slot| match &slot.caption {
            Caption::Number(text, color) => format!("{text}{}", if *color == palette.alert { " red" } else { "" }),
            _ => panic!("no number"),
        };
        battery.slots(&ink).iter().map(|slot| (slot.value.clone(), caption(slot))).collect()
    }

    #[test]
    fn the_ring_shows_the_charge_and_a_pc_without_a_battery_has_none() {
        let ring = |spec: &str, settings: &[_]| {
            let (ctx, battery, _) = on(spec, settings);
            slots(&ctx, &battery)
        };
        assert_eq!(ring("64 180", &[]), [("64%, about 3 hr left (simulated)".into(), "64%".into())]);
        assert_eq!(ring("10", &[]), [("10% (simulated)".into(), "10% red".into())], "\"what's left\" changes nothing");
        assert_eq!(ring("64", &[("showInRail", false.into())]), []);
        let (ctx, mut battery, mut plugs) = on("not a battery", &[]);
        assert_eq!(slots(&ctx, &battery), []);
        assert_eq!(battery.tick(&mut plugs.host), None, "nothing to wake for");
        let pane = texts(&ctx, |ui| battery.pane(Pane::Battery, ui, &mut Dock::default(), &mut plugs.host));
        assert_eq!(pane, ["This PC has no battery."]);
    }

    #[test]
    fn it_needs_the_user_while_low_and_not_charging() {
        for (spec, needs) in [("64", false), ("21", false), ("20", true), ("8", true), ("8 ac", false)] {
            let (ctx, battery, _) = on(spec, &[]);
            let palette = Palette::of(crate::dock::Look::Windows, true);
            let ink = Ink { marks: &ring::Marks::load(&ctx), palette, remaining: false, in_use: false };
            assert_eq!(battery.slots(&ink)[0].needs_you, Some(needs), "{spec}");
        }
    }

    #[test]
    fn a_low_battery_alerts_until_dismissed_plugged_in_or_switched_off() {
        let (ctx, mut battery, mut plugs) = on("8 25", &[]);
        let shown = texts(&ctx, |ui| battery.alert(ui, &mut plugs.host));
        for text in ["Battery critical", "8%", "About 25 min left. Plug in your PC before it goes to sleep."] {
            assert!(shown.iter().any(|t| t == text), "{text}: {shown:?}");
        }
        battery.alert_dismissed(&mut plugs.host);
        battery.tick(&mut plugs.host);
        assert!(!battery.alert_open(), "once per discharge");

        let (_, mut battery, mut plugs) = on("15", &[]);
        assert_eq!(battery.alert, Some(Level::Low));
        battery.simulated = Reading::simulated("9");
        battery.tick(&mut plugs.host);
        assert_eq!(battery.alert, Some(Level::Critical), "in place of the low one");
        battery.simulated = Reading::simulated("9 ac");
        battery.tick(&mut plugs.host);
        assert!(!battery.alert_open(), "plugged in");

        assert!(!on("8", &[("alerts", false.into())]).1.alert_open());
        assert!(!on("8 ac", &[]).1.alert_open());
    }

    #[test]
    fn the_card_says_only_the_charge_until_the_battery_has_been_read() {
        let (ctx, mut battery, mut plugs) = on("64 180", &[]);
        let mut card =
            |battery: &mut Battery| texts(&ctx, |ui| _ = battery.card(&SlotId::Battery, ui, &mut plugs.host));
        assert_eq!(card(&mut battery).last().unwrap(), "64%");
        battery.hear(News::Details(Details { cycles: Some(234), battery_watts: Some(-8.0), ..Details::default() }));
        let shown = card(&mut battery);
        for text in ["64% · On battery, about 3 hr left (simulated)", "The PC is using 8.0\u{a0}W", "234 cycles"] {
            assert!(shown.iter().any(|t| t == text), "{text}: {shown:?}");
        }
    }

    #[test]
    fn the_open_card_is_read_every_five_seconds_not_on_every_tick() {
        let (_, mut battery, mut plugs) = on("64", &[]);
        assert_eq!(battery.tick(&mut plugs.host), Some(Duration::from_secs(60)));
        battery.card_moved(&SlotId::Battery, true, &mut plugs.host);
        assert_eq!(battery.tick(&mut plugs.host), Some(CARD_EVERY));
        let asked = battery.details_asked;
        assert!(asked.is_some());
        battery.tick(&mut plugs.host);
        assert_eq!(battery.details_asked, asked);
        battery.card_moved(&SlotId::Battery, false, &mut plugs.host);
        assert_eq!(battery.tick(&mut plugs.host), Some(Duration::from_secs(60)));
    }

    #[test]
    fn the_pane_has_the_macs_rows() {
        let (ctx, mut battery, mut plugs) = on("64", &[("lowSound", "Ding".into())]);
        let mut dock = Dock::default();
        let shown = texts(&ctx, |ui| battery.pane(Pane::Battery, ui, &mut dock, &mut plugs.host));
        for text in [
            "Show the battery in the rail",
            "Alert when the battery is low",
            "Yellow and low alert at",
            "20%",
            "Red and critical alert at",
            "10%",
            "Low sound",
            "Ding",
            "Critical sound",
            "Windows Battery Critical",
            "Loop",
            "Import Sounds…",
            "Any audio file Windows plays. Copied into Pulse's folder.",
        ] {
            assert!(shown.iter().any(|t| t == text), "{text}: {shown:?}");
        }
        assert!(shown.iter().any(|t| t.starts_with("Push to your phone when critical\nOff in a preview")));
        assert!(!shown.iter().any(|t| t == "Send Test Push"), "no keys to test");
        assert!(shown.iter().any(|t| t.starts_with("Simulated battery.")));
    }
}
