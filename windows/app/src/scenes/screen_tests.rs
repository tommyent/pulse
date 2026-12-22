use super::super::pictures::Camera;
use super::*;
use pulse_core::agents::App;
use pulse_core::breaks::scene::{HOLIDAYS, STANDARD};
use pulse_core::breaks::{BreakIdea, BreakKind};

const SIZE: Vec2 = vec2(1440.0, 900.0);

fn screen(backdrop: Backdrop) -> BreakScreen {
    BreakScreen {
        kind: BreakKind::Micro,
        left: 299.2,
        total: 300.0,
        paused: false,
        started: 1_766_400_000.0,
        idea: Some(BreakIdea::own("Turn CAT into DOG by changing one letter at a time.")),
        backdrop,
        colors: STANDARD.colors,
        holiday: None,
        holiday_hats: false,
        simulated_holiday: None,
        show_agents: false,
        party_mode: true,
    }
}

#[test]
fn settings_shows_each_of_a_collections_backgrounds_and_draws_them_again_for_another_colour() {
    let ctx = Context::default();
    let input = || egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 100.0))),
        ..Default::default()
    };
    let mut small = Miniatures::default();
    let mut settle = |collection: Collection, colors| {
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            let mut out = ctx.run_ui(input(), |ui| small.draw(ui, collection, colors));
            out.textures_delta.clear();
            if small.shown() == 7 {
                return;
            }
            assert!(Instant::now() < until, "only {} of {collection:?} came", small.shown());
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    settle(Collection::V1, STANDARD.colors);
    settle(Collection::V2, STANDARD.colors);
    let mut out = ctx.run_ui(input(), |ui| small.draw(ui, Collection::V2, Colors::of("amber")));
    out.textures_delta.clear();
    assert_eq!(small.shown(), 0, "the old colour's are gone");
}

#[test]
fn a_background_gives_way_to_the_next_with_all_its_parts_at_once() {
    let ctx = Context::default();
    let mut canvas = Canvas::default();
    let mut before = (Vec::new(), Vec::new());
    for backdrop in [Backdrop::Eclipse, Backdrop::AfterTheFerry, Backdrop::Dusk] {
        let scenery = Scenery {
            backdrop,
            ink: Ink::new(STANDARD.colors),
            size: SIZE,
            scale: 1.0,
            ground: Color32::BLACK,
            glass: false,
        };
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            let mut shown = false;
            let input =
                egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SIZE)), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                shown = canvas.paint(ui.painter(), &scenery, tide(backdrop, 45.0, 60.0, false));
            });
            out.textures_delta.clear();
            let ids = |of: &[(Rect, TextureHandle)]| of.iter().map(|(_, t)| t.id()).collect::<Vec<_>>();
            let now = (ids(&canvas.plate), ids(&canvas.moving));
            if shown {
                assert!(now.0 != before.0 && now.1 != before.1 && !now.1.is_empty(), "{backdrop:?}: {now:?}");
                before = now;
                break;
            }
            assert_eq!(now, before, "{backdrop:?} came in parts");
            assert!(Instant::now() < until, "{backdrop:?} never came");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

/// One display's window with a pointer and a clock of its own.
struct Desk {
    ctx: Context,
    view: View,
    camera: Camera,
    size: Vec2,
    scale: f32,
    asked: Arc<Mutex<Vec<BreakAction>>>,
}

impl Desk {
    fn new(screen: &BreakScreen, company: &Company, films: Option<PathBuf>) -> Self {
        Self::sized(screen, company, films, SIZE, 1.0)
    }

    fn sized(screen: &BreakScreen, company: &Company, films: Option<PathBuf>, size: Vec2, scale: f32) -> Self {
        let ctx = Context::default();
        let mut desk =
            Self { view: View::new(0, films), camera: Camera::default(), size, scale, asked: Default::default(), ctx };
        desk.frame(Vec::new(), 0.0).textures_delta.clear();
        fonts::install(&desk.ctx);
        desk.give(screen, company);
        desk
    }

    fn give(&mut self, screen: &BreakScreen, company: &Company) {
        let asked = self.asked.clone();
        self.view.receive(screen, company, &Ground::default(), Arc::new(move |a| asked.lock().unwrap().push(a)));
    }

    fn frame(&mut self, events: Vec<egui::Event>, elapsed: f64) -> egui::FullOutput {
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events,
            focused: true,
            max_texture_side: Some(8192),
            ..Default::default()
        };
        input.viewports.get_mut(&ViewportId::ROOT).unwrap().native_pixels_per_point = Some(self.scale);
        let now = try_from_unix(1_766_400_000.0 + elapsed).unwrap();
        self.ctx.run_ui(input, |ui| self.view.draw(ui, now))
    }

    /// Frames until the background is there.
    fn settle(&mut self, elapsed: f64) -> egui::FullOutput {
        let since = Instant::now();
        let mut all = self.frame(Vec::new(), elapsed);
        while self.view.canvas.plate.is_empty() || self.view.canvas.drawing {
            assert!(since.elapsed() < Duration::from_secs(120), "the background never came");
            std::thread::sleep(Duration::from_millis(5));
            all.append(self.frame(Vec::new(), elapsed));
        }
        // `append` keeps the last frame's shapes and every frame's pictures
        all.append(self.frame(Vec::new(), elapsed));
        all
    }

    fn click(&mut self, at: Pos2) {
        for pressed in [true, false] {
            let button = egui::PointerButton::Primary;
            let press = egui::Event::PointerButton { pos: at, button, pressed, modifiers: Default::default() };
            self.frame(vec![egui::Event::PointerMoved(at), press], 1.0).textures_delta.clear();
        }
    }

    fn layout(&self, screen: &BreakScreen) -> Layout {
        let eclipse = screen.backdrop == Backdrop::Eclipse;
        let words = Words::new(&self.ctx, screen, screen.left, self.size, eclipse, false);
        Layout::centered(self.size, &words.widths, eclipse)
    }
}

#[test]
fn each_button_asks_for_its_own_thing_and_escape_for_nothing() {
    let shown = screen(Backdrop::ThreeFolds);
    let mut desk = Desk::new(&shown, &Company::default(), None);
    desk.frame(Vec::new(), 1.0).textures_delta.clear();
    let l = desk.layout(&shown);
    let idea = l.idea.as_ref().unwrap();
    for at in [l.buttons[0], l.buttons[1], l.buttons[2], idea.reroll, idea.surprise] {
        desk.click(at.center());
    }
    use BreakAction::*;
    assert_eq!(*desk.asked.lock().unwrap(), [BackToWork, TogglePause, Snooze, Reroll, SurpriseMe]);
    desk.asked.lock().unwrap().clear();
    for pressed in [true, false] {
        let key = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Default::default(),
        };
        desk.frame(vec![key], 1.0).textures_delta.clear();
    }
    desk.click(pos2(20.0, 20.0));
    assert!(desk.asked.lock().unwrap().is_empty());
}

#[test]
fn an_agent_over_a_button_lets_the_click_through() {
    let shown = BreakScreen { show_agents: true, ..screen(Backdrop::ThreeFolds) };
    let company = Company { agents: vec![Agent::new("a", App::Claude); 1], ..Default::default() };
    let mut desk = Desk::new(&shown, &company, None);
    // every 5 seconds of a minute, wherever everyone is by then
    for i in 0..12 {
        desk.frame(Vec::new(), f64::from(i) * 5.0).textures_delta.clear();
        let l = desk.layout(&shown);
        desk.click(l.buttons[2].center());
    }
    assert_eq!(*desk.asked.lock().unwrap(), [BreakAction::Snooze; 12]);
}

#[test]
fn time_goes_on_between_two_reports_but_not_while_paused() {
    for (paused, mac) in [(false, 92.0), (true, 100.0)] {
        let shown = BreakScreen { left: 100.0, paused, ..screen(Backdrop::ThreeFolds) };
        let mut desk = Desk::new(&shown, &Company::default(), None);
        desk.view.now.as_mut().unwrap().at -= Duration::from_secs(8);
        let mut out = desk.frame(Vec::new(), 1.0);
        out.textures_delta.clear();
        let track = desk.layout(&shown).bar.unwrap();
        let bars: Vec<f32> = crate::palette::tests::painted_shapes(&out)
            .iter()
            .filter_map(|s| match s {
                Shape::Rect(r) if r.rect.left_top() == track.left_top() => Some(r.rect.width()),
                _ => None,
            })
            .collect();
        // 368 points for the whole 300 seconds, on the track
        let [whole, left] = bars[..] else { panic!("{bars:?}") };
        assert!((whole - 368.0).abs() < 0.01 && (left - 368.0 * mac / 300.0).abs() < 0.1, "{bars:?}");
    }
}

#[test]
fn a_background_is_drawn_once_and_its_moving_part_again() {
    // paused, or its ring moves on faster than an unoptimized build draws it
    let shown = BreakScreen { paused: true, ..screen(Backdrop::Eclipse) };
    let mut desk = Desk::new(&shown, &Company::default(), None);
    desk.settle(1.0).textures_delta.clear();
    let (plate, moving) = (desk.view.canvas.plate[0].1.id(), desk.view.canvas.moving[0].1.id());
    desk.give(&BreakScreen { left: 290.0, ..shown.clone() }, &Company::default());
    desk.settle(10.0).textures_delta.clear();
    assert_eq!(desk.view.canvas.plate[0].1.id(), plate);
    assert_ne!(desk.view.canvas.moving[0].1.id(), moving);
    // another background, as the test break shows them, brings its own and leaves nothing behind
    desk.give(&screen(Backdrop::ThreeFolds), &Company::default());
    desk.frame(Vec::new(), 11.0).textures_delta.clear();
    assert_eq!(desk.view.canvas.plate[0].1.id(), plate, "the old one stays until the new one is there");
    let since = Instant::now();
    while desk.view.canvas.plate[0].1.id() == plate {
        assert!(since.elapsed() < Duration::from_secs(120), "the new background never came");
        std::thread::sleep(Duration::from_millis(5));
        desk.frame(Vec::new(), 11.0).textures_delta.clear();
    }
    assert!(desk.view.canvas.moving.is_empty());
}

#[test]
fn only_three_backgrounds_move_and_reduce_motion_holds_them() {
    let moves = |b, still| tide(b, 75.0, 300.0, still);
    let now = Tide { progress: 0.25, elapsed: 225.0, total: 300.0 };
    assert_eq!(moves(Backdrop::Dusk, false), Some((1.0, now)));
    assert_eq!(moves(Backdrop::Eclipse, false), Some((0.5, now)));
    assert_eq!(moves(Backdrop::AfterTheFerry, false), Some((0.5, now)));
    let dusk = Tide { progress: 0.75, elapsed: 0.0, total: 1.0 };
    assert_eq!(moves(Backdrop::Dusk, true), Some((f64::INFINITY, dusk)));
    assert_eq!(moves(Backdrop::Eclipse, true), Some((1.0, Tide { elapsed: 4.0, ..now })));
    assert_eq!(moves(Backdrop::AfterTheFerry, true).unwrap().1.elapsed, 0.0);
    assert_eq!(Backdrop::ALL.iter().filter(|b| moves(**b, false).is_some()).count(), 3);
}

#[test]
fn the_window_rests_between_frames() {
    assert_eq!(pace(true, false).as_millis(), 41);
    assert_eq!([pace(true, true), pace(false, false), pace(false, true)].map(|p| p.as_millis()), [500; 3]);
}

#[test]
fn a_holiday_without_its_film_is_any_other_day() {
    let holiday = BreakScreen { holiday: Some(&HOLIDAYS[1]), ..screen(Backdrop::ThreeFolds) };
    let mut desk = Desk::new(&holiday, &Company::default(), Some(PathBuf::from("no-such-folder")));
    let mut out = desk.settle(1.0);
    out.textures_delta.clear();
    assert!(desk.view.film.is_none() && !desk.view.canvas.plate.is_empty());
    // the words are in the middle, not in the film's band
    let clock = desk.layout(&holiday).clock.rect;
    assert!((clock.center().x - 720.0).abs() < 1.0);
}

#[test]
fn a_film_fills_the_screen_without_stretching() {
    let same = fill(vec2(1920.0, 1080.0), vec2(2560.0, 1440.0));
    assert!((same.min - Pos2::ZERO).length() < 1e-6 && (same.max - pos2(1.0, 1.0)).length() < 1e-6);
    let tall = fill(vec2(1920.0, 1080.0), vec2(1440.0, 900.0));
    assert!(
        (tall.width() - 0.9).abs() < 1e-6 && (tall.height() - 1.0).abs() < 1e-6 && (tall.left() - 0.05).abs() < 1e-6
    );
}

#[test]
fn a_light_look_lies_on_dark() {
    let classic = Palette::of(Look::Classic, true);
    let ground = |look, dark| Ground { palette: Some(Palette::of(look, dark)) };
    assert_eq!(ground(Look::Windows, false).color(), classic.surface);
    assert_eq!(ground(Look::Windows, true).color(), Color32::from_gray(32));
    assert_eq!(Ground::default().color(), classic.surface);
}

#[test]
fn at_a_finish_the_break_lies_on_pulses_picture_washed_for_white_words() {
    assert_eq!(Ground::default().glass(), None);
    let grey = Picture::new(64, 40, [120, 120, 120, 255].repeat(64 * 40)).unwrap();
    let reading = WallpaperReading::read(&grey, (640.0, 400.0), &WallpaperCrop::default()).unwrap();
    assert!(reading.wash > 0.0, "neither black nor white words can be read on this grey as it is");
    for level in GlassLevel::ALL {
        let worn = Ground { palette: Some(Palette::of(crate::themes::finished(level), true)) };
        assert_eq!(worn.glass(), Some(level));
        let done = behind(&grey, vec2(640.0, 400.0), 1.0, level).unwrap();
        let frosted = 120.0 + 135.0 * level.frost_opacity();
        let over = if reading.light { 0.0 } else { 255.0 };
        let want = frosted + (over - frosted) * reading.wash;
        assert!((f64::from(done.pixels()[0].r()) - want).abs() <= 1.0, "{level:?}: {:?}, not {want}", done.pixels()[0]);
    }
}

#[test]
fn long_ideas_break_into_lines() {
    let ctx = Context::default();
    ctx.run_ui(Default::default(), |ui| {
        let font = FontId::proportional(22.0);
        let text =
            "Name a country for as many letters of the alphabet as you can before the break is over, then start again";
        let lines = broken(ui.ctx(), text, &font, 34.0, 400.0);
        assert!(lines.len() > 1);
        assert_eq!(lines.join(" "), text);
        let width = |line: &String| word(ui.ctx(), line, font.clone(), 0.0, IDEA).size().x;
        assert!(width(&lines[0]) + 34.0 <= 400.0 && lines.iter().all(|l| width(l) <= 400.0));
        assert_eq!(broken(ui.ctx(), "Stretch", &font, 34.0, 400.0), ["Stretch"]);
    })
    .textures_delta
    .clear();
}

/// Everyone the floor can show, in every state.
fn crowd() -> Company {
    let agent = |id: &str, app, label: &str| Agent { label: label.into(), ..Agent::new(id, app) };
    let mut agents = vec![
        agent("a", App::Claude, "Rail"),
        agent("b", App::Codex, "Docs"),
        Agent { idle: true, ..agent("c", App::Claude, "Site") },
        Agent { blocked: true, ..agent("d", App::Claude, "Tests") },
        Agent { failed: true, ..agent("e", App::Codex, "Build") },
        Agent { idle: true, done: true, ..agent("f", App::Claude, "Release") },
        agent("g", App::Antigravity, "Research"),
        Agent { blocked: true, ..agent("h", App::Grok, "Search") },
        Agent { idle: true, ..agent("i", App::Grok, "Notes") },
    ];
    agents.push(agent("j", App::Codex, "Icons"));
    Company { agents, helpers: 1, pet_on_left: false }
}

/// `PULSE_PICTURES=<folder> cargo test -p pulse-app screen::tests::pictures -- --include-ignored`
#[test]
#[ignore = "writes pictures to look at"]
fn pictures() {
    // the Mac's own picture is of this display
    let size = vec2(1710.0, 1107.0);
    let same = BreakScreen { left: 19.3, total: 20.0, show_agents: true, ..screen(Backdrop::ListeningRoom) };
    let mut shots = vec![("mac-preview", same.clone(), 20.0)];
    shots.push(("paused", BreakScreen { paused: true, ..screen(Backdrop::Dusk) }, 1.0));
    shots.push(("eclipse", BreakScreen { left: 200.0, ..screen(Backdrop::Eclipse) }, 1.0));
    shots.push(("no-idea", BreakScreen { idea: None, ..screen(Backdrop::AfterTheFerry) }, 1.0));
    for t in [2.0, 30.0, 45.0, 75.0] {
        let shown = BreakScreen { show_agents: true, left: 300.0 - t, ..screen(Backdrop::Lanterns) };
        shots.push((["floor-2", "floor-30", "floor-45", "floor-75"][shots.len() - 4], shown, t));
    }
    std::thread::scope(|threads| {
        for (name, shown, elapsed) in shots {
            threads.spawn(move || {
                let mut desk = Desk::sized(&shown, &crowd(), None, size, 1.0);
                let mut out = desk.settle(elapsed);
                let ctx = desk.ctx.clone();
                desk.camera.take(&ctx, &mut out, size, 1.0).save(&format!("screen-{name}"));
            });
        }
    });
}
