use super::*;
use crate::{palette::tests::painted_shapes, plug::Plugs, prefs::Prefs, themes::Dress};
use eframe::egui::{Event, Modifiers, PointerButton, RawInput};
use pulse_core::battery::sounds::Sound;

struct App {
    ctx: egui::Context,
    plugs: Plugs,
    signals: Signals,
}

type Draw = fn(&mut dyn Feature, &mut Ui, &mut Host);

const POPUP: Draw = |feature, ui, host| {
    feature.draw_popup(ui, host);
};
const MENU: Draw = |feature, ui, host| {
    feature.card(&SlotId::Cup, ui, host);
};
const PANE: Draw = |feature, ui, host| feature.pane(Pane::Breaks, ui, &mut Dock::default(), host);

impl App {
    /// Breaks with these settings, in memory only.
    fn new(settings: &[(&str, Json)]) -> App {
        let ctx = egui::Context::default();
        let (wake, signals) = (Wake::new(&ctx), Signals::new());
        let mut prefs = Prefs::in_memory();
        for (key, value) in settings {
            prefs.set(NAME, key, value.clone());
        }
        let feature = Breaks::new(signals.clone(), &wake, None);
        let mut app = App { ctx, plugs: Plugs::new(wake, prefs, vec![Box::new(feature)]), signals };
        app.tick();
        app
    }

    fn tick(&mut self) -> Option<Duration> {
        self.plugs.features[0].tick(&mut self.plugs.host)
    }

    fn frame(&mut self, draw: Draw, events: Vec<Event>) -> Vec<(String, Rect)> {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(420.0, 1400.0)));
        let Plugs { features, host, .. } = &mut self.plugs;
        let mut out = self.ctx.run_ui(RawInput { screen_rect, events, ..Default::default() }, |ui| {
            draw(features[0].as_mut(), ui, host);
        });
        out.textures_delta.clear();
        painted_shapes(&out)
            .into_iter()
            .filter_map(|shape| match shape {
                // A menu line's spacer is an empty text.
                Shape::Text(t) if !t.galley.text().is_empty() => {
                    Some((t.galley.text().to_owned(), t.visual_bounding_rect()))
                }
                _ => None,
            })
            .collect()
    }

    fn texts(&mut self, draw: Draw) -> Vec<String> {
        self.frame(draw, vec![]);
        self.frame(draw, vec![]).into_iter().map(|(text, _)| text).collect()
    }

    fn click_at(&mut self, draw: Draw, pos: Pos2) {
        self.frame(draw, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            let button = PointerButton::Primary;
            self.frame(draw, vec![Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }]);
        }
    }

    fn click(&mut self, draw: Draw, text: &str) {
        self.frame(draw, vec![]);
        let shown = self.frame(draw, vec![]);
        let at = shown.iter().find(|(t, _)| t == text).unwrap_or_else(|| panic!("no {text} in {shown:?}")).1;
        self.click_at(draw, at.center());
    }

    fn saved(&self, key: &str) -> Json {
        self.plugs.host.prefs.get(NAME, key).clone()
    }

    fn cup(&self) -> Option<String> {
        self.slot(|slot| slot.value.clone())
    }

    fn slot<T>(&self, of: impl Fn(&Slot) -> T) -> Option<T> {
        let marks = ring::Marks::load(&self.ctx);
        let palette = Palette::of(crate::dock::Look::Windows, true);
        let ink = Ink { marks: &marks, palette, remaining: false, in_use: false };
        self.plugs.features[0].slots(&ink).first().map(of)
    }
}

fn on() -> (&'static str, Json) {
    ("enabled", true.into())
}

#[test]
fn a_test_break_counts_down_starts_with_a_click_and_is_asked_for_once() {
    let mut app = App::new(&[on(), ("simulatedBreak", "long".into())]);
    assert!(app.saved("simulatedBreak").is_null());
    assert_eq!(app.plugs.features[0].popup().unwrap().at, Spot::Rail);
    assert_eq!(app.texts(POPUP), ["30", "5-min break"]);
    assert_eq!(app.slot(|slot| slot.needs_you), Some(Some(true)), "the cup is there while a break counts down");
    app.click(POPUP, "5-min break");
    assert_eq!(app.slot(|slot| slot.needs_you), Some(Some(false)));
    assert!(app.plugs.features[0].popup().is_none());
    assert!(app.signals.now().break_on_screen);
    app.signals.set_locked(true);
    app.tick();
    assert!(!app.signals.now().break_on_screen, "a lock takes the break off the screen");
}

#[test]
fn the_agents_are_read_while_a_break_is_on_screen_and_the_pane_knows_rex() {
    let mut app = App::new(&[on()]);
    assert!(app.texts(PANE).iter().any(|text| text == "Get Rex…"));
    let agents = Shared::default();
    agents.rex.simulate(Some("claude-code working".to_owned()));
    agents.found.store(true, Ordering::Relaxed);
    agents.helpers.store(2, Ordering::Relaxed);
    let breaks = Breaks::new(Signals::new(), &Wake::new(&app.ctx), None).with_agents(agents.clone());
    let company = breaks.company(&app.plugs.host);
    assert_eq!((company.helpers, company.pet_on_left), (2, false));
    app.plugs.host.edge = Edge::Left;
    assert!(breaks.company(&app.plugs.host).pet_on_left, "the pet comes in from the rail's side");
    let wake = Wake::new(&app.ctx);
    let feature = Breaks::new(app.signals.clone(), &wake, None).with_agents(agents.clone());
    app.plugs.features = vec![Box::new(feature)];
    app.plugs.host.prefs.set(NAME, "simulatedBreak", "long");
    app.tick();
    assert!(!app.texts(PANE).iter().any(|text| text == "Get Rex…"));
    assert!(agents.rex.agents().is_empty(), "not during the countdown");
    app.click(POPUP, "5-min break");
    assert_eq!(agents.rex.agents().len(), 1);
    app.plugs.host.prefs.set(NAME, "showAgents", false);
    app.tick();
    assert!(agents.rex.agents().is_empty(), "Show agents is off");
}

#[test]
fn the_break_screen_comes_with_the_break_and_its_buttons_reach_it() {
    let mut app = App::new(&[on(), ("simulatedBreak", "long".into())]);
    let mut breaks = Breaks::new(app.signals.clone(), &Wake::new(&app.ctx), None);
    app.plugs.host.prefs.set(NAME, "simulatedBreak", "long");
    let host = &mut app.plugs.host;
    breaks.tick(host);
    let displays = [Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0)); 2];
    let pass = |breaks: &mut Breaks, host: &mut Host| {
        let show = |ui: &mut Ui| breaks.windows(ui.ctx(), &displays, host);
        app.ctx.run_ui(RawInput { max_texture_side: Some(8192), ..Default::default() }, show).textures_delta.clear();
        breaks.screens.count()
    };
    assert_eq!(pass(&mut breaks, host), 0, "not during the countdown");
    breaks.engine.start_now(now());
    assert_eq!(pass(&mut breaks, host), 2, "one on each display");
    let ask = |breaks: &mut Breaks, host: &mut Host, action| {
        breaks.asks.0.send(action).unwrap();
        breaks.tick(host);
    };
    ask(&mut breaks, host, BreakAction::TogglePause);
    assert!(breaks.engine.screen(now()).unwrap().paused);
    ask(&mut breaks, host, BreakAction::BackToWork);
    assert!(breaks.engine.screen(now()).is_none());
    assert_eq!(pass(&mut breaks, host), 0);
}

#[test]
fn the_cross_skips_the_countdown() {
    let mut app = App::new(&[on(), ("simulatedBreak", "micro".into())]);
    app.texts(POPUP);
    let width = app.plugs.features[0].popup().unwrap().width;
    app.click_at(POPUP, pos2(width - 24.0, 26.0));
    assert!(app.plugs.features[0].popup().is_none());
    assert_eq!(app.texts(POPUP), ["30", "20-sec break"], "the pill keeps its words while it shrinks away");
    app.click(POPUP, "20-sec break");
    assert!(!app.signals.now().break_on_screen, "a click on the shrinking pill starts nothing");
}

#[test]
fn breaks_that_are_off_have_no_cup_and_no_ticks() {
    let mut app = App::new(&[]);
    assert_eq!((app.cup(), app.tick()), (None, None));
    app.click(PANE, "Remind me to take breaks");
    assert_eq!(app.saved("enabled").as_bool(), Some(true));
    assert!(app.saved("microEvery").is_null(), "a default nobody chose stays out of the file");
    assert_eq!(app.cup().as_deref(), Some("On"));
    assert_eq!(app.tick(), Some(Duration::from_secs(1)));
}

#[test]
fn the_cups_menu_pauses_and_resumes() {
    let mut app = App::new(&[on()]);
    let pauses = ["30 minutes", "1 hour", "2 hours", "Indefinitely", "Break settings…"];
    assert_eq!(app.texts(MENU), [&["Pause breaks"], &pauses[..]].concat());
    app.click(MENU, "Indefinitely");
    assert_eq!(app.cup().as_deref(), Some("Paused until you resume"));
    let paused = ["Breaks paused until you resume", "Resume breaks", "Pause from now"];
    assert_eq!(app.texts(MENU), [&paused[..], &pauses[..]].concat());
    app.click(MENU, "Resume breaks");
    assert_eq!(app.cup().as_deref(), Some("On"));
    app.click(MENU, "Break settings…");
    assert_eq!(app.plugs.host.pane, Some(Pane::Breaks));
}

#[test]
fn the_rails_menu_pauses_or_resumes_and_leaves_breaks_out_while_they_are_off() {
    const RAIL: Draw = |feature, ui, host| _ = feature.rail_menu(ui, host);
    let mut app = App::new(&[on()]);
    let pauses = ["Pause breaks", "30 minutes", "1 hour", "2 hours", "Indefinitely"];
    assert_eq!(app.texts(RAIL), pauses);
    app.click(RAIL, "Indefinitely");
    assert_eq!(app.texts(RAIL), ["Breaks paused until you resume", "Resume breaks"]);
    app.click(RAIL, "Resume breaks");
    assert_eq!(app.cup().as_deref(), Some("On"));
    let hour = || pulse_core::time::clock_label(SystemTime::now() + Duration::from_secs(3600), &SystemClock);
    let before = hour();
    app.click(RAIL, "1 hour");
    let ends = [before, hour()].map(|end| format!("Breaks paused until {end}"));
    assert!(ends.contains(&app.texts(RAIL)[0]), "one of {ends:?}");
    assert_eq!(App::new(&[]).texts(RAIL), [""; 0]);
}

#[test]
fn the_pane_has_the_macs_sections_and_saves_what_is_chosen() {
    let mut app = App::new(&[on(), ("color", "#3FB8AF".into())]);
    let texts = app.texts(PANE);
    let place = |text: &str| texts.iter().position(|t| t.starts_with(text)).unwrap_or_else(|| panic!("no {text}"));
    let order = ["Schedule", "Break screen", "Ideas", "History"].map(place);
    assert!(order.is_sorted());
    for text in ["20 min", "20 s", "60 min", "5 min", "Next: micro in 20 min", "#3FB8AF", "Get Rex…", "No breaks yet."]
    {
        place(text);
    }
    app.click(PANE, "Only when locked or asleep (fixed schedule)");
    assert_eq!(app.saved("awayMode").as_str(), Some("fixed"));
    assert_eq!(app.saved("color").as_str(), Some("#3FB8AF"), "looking at the pane changes nothing");
}

#[test]
fn a_choice_made_in_another_pane_is_picked_up() {
    let mut app = App::new(&[on()]);
    app.plugs.host.prefs.set(NAME, "microEvery", 600.0);
    app.tick();
    assert!(app.texts(PANE).contains(&"Next: micro in 10 min".into()));
}

#[test]
fn the_usage_window_says_when_the_next_break_comes() {
    assert_eq!(App::new(&[]).plugs.features[0].usage_line(), None);
    let line = App::new(&[on(), ("longEnabled", false.into())]).plugs.features[0].usage_line();
    assert_eq!(line.as_deref(), Some("Next: micro in 20 min"));
}

/// The colours of the countdown's round strokes in a built-in theme, and of its seconds.
fn countdown_in(theme: &str, color: Option<&str>) -> (Vec<Color32>, Color32, Palette) {
    let mut settings = vec![on(), ("simulatedBreak", "micro".into())];
    settings.extend(color.map(|color| ("color", color.into())));
    let mut app = App::new(&settings);
    let skin = pulse_core::themes::built_in(theme).unwrap().file.look.clone();
    let palette = Palette::dressed(Box::leak(Box::new(Dress { skin, backdrop: None })));
    app.plugs.host.palette = palette;
    let Plugs { features, host, .. } = &mut app.plugs;
    let mut out = app.ctx.run_ui(RawInput::default(), |ui| {
        features[0].draw_popup(ui, host);
    });
    out.textures_delta.clear();
    let (mut strokes, mut seconds) = (vec![], palette::CLEAR);
    for shape in painted_shapes(&out) {
        match shape {
            Shape::Path(path) => match path.stroke.color {
                egui::epaint::ColorMode::Solid(color) => strokes.push(color),
                _ => unreachable!("a gradient in the countdown"),
            },
            Shape::Text(text) if text.galley.text() == "30" => seconds = text.galley.job.sections[0].format.color,
            _ => {}
        }
    }
    (strokes, seconds, palette)
}

#[test]
fn a_themes_bar_stands_in_for_the_default_break_colour_only() {
    let (strokes, _, palette) = countdown_in("newsprint", None);
    assert_eq!(palette.break_bar(), Some(palette::rgb(0xC090E8)));
    assert_eq!(strokes, [palette.track, palette::rgb(0xC090E8)]);
    assert_eq!(countdown_in("newsprint", Some("rose")).0, [palette.track, palette::rgb(0xF2809A)]);
}

#[test]
fn a_sculpted_theme_has_its_own_ring_in_the_countdown() {
    let (strokes, seconds, palette) = countdown_in("espresso-brass", None);
    assert_eq!(strokes, [], "a groove is a picture, not a stroke");
    assert_ne!(palette.on_ring(), palette.primary);
    assert_eq!(seconds, palette.on_ring());
}

#[test]
fn backgrounds_chosen_in_appearance_are_the_next_breaks() {
    use breaks::Collection::{V1, V2};
    let ctx = egui::Context::default();
    let (wake, mut feature) = (Wake::new(&ctx), Breaks::new(Signals::new(), &Wake::new(&ctx), None));
    let mut plugs = Plugs::new(wake, Prefs::in_memory(), vec![]);
    plugs.host.prefs.set(NAME, "enabled", true);
    feature.tick(&mut plugs.host);
    for chosen in [V2, V1, V2] {
        plugs.host.prefs.set(NAME, "collection", chosen.key());
        feature.tick(&mut plugs.host);
        feature.engine.simulate("micro", now());
        feature.engine.start_now(now());
        let shown = feature.engine.screen(now()).unwrap().backdrop;
        assert!(chosen.backdrops().contains(&shown), "{shown:?} isn't in {chosen:?}");
        feature.engine.act(breaks::BreakAction::BackToWork, now());
    }
}

#[test]
fn an_imported_sound_can_be_chosen() {
    const PICKER: Draw = |_, ui, host| {
        let list = ["gong", "chimes"].map(|name| Sound { name: name.into(), path: format!("{name}.mp3").into() });
        let mut chosen = host.prefs.get(NAME, "startSound").as_str().unwrap_or("chimes").to_owned();
        pane::sound_row(ui, "Sound at start", &mut chosen, &list, &mut host.sounds);
        host.prefs.set(NAME, "startSound", chosen);
    };
    let mut app = App::new(&[on()]);
    app.click(PICKER, "chimes");
    app.click(PICKER, "gong");
    assert_eq!(app.saved("startSound").as_str(), Some("gong"));
}
