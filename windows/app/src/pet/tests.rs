//! The pet's ring, card, windows and shortcut, over a made-up Codex that opens a conversation and starts turns.

use super::*;
use crate::ring::Marks;
use crate::tests::key;
use egui::{Event, Modifiers, RawInput, Shape, pos2, vec2};
use pulse_core::json::{Json, obj};
use pulse_core::pet::session::{Do, Session, VoiceState};
use std::path::PathBuf;

const HOME: &str = "C:\\Users\\me";

/// A pet with no Codex installed, and the host it plugs into.
struct Rig {
    ctx: egui::Context,
    pet: CodexPet,
    host: Host,
    signals: Signals,
    asked: Vec<Json>,
    folder: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Rig {
    fn new(name: &str) -> Self {
        let ctx = egui::Context::default();
        let wake = Wake::new(&ctx);
        let signals = Signals::new();
        let folder = std::env::temp_dir().join(format!("pulse-pet-{name}-{}", std::process::id()));
        let places = Places { folder: folder.clone(), home: HOME.into(), saved: None, voice_lock: Json::Null };
        let pet = CodexPet::with(places, || None, signals.clone(), &wake);
        let host = crate::plug::tests::plugs(&ctx, Vec::new()).host;
        Self { ctx, pet, host, signals, asked: Vec::new(), folder }
    }

    fn session(&mut self) -> &mut Session {
        &mut self.pet.pet.session
    }

    /// Answers all the session asks of Codex.
    fn serve(&mut self) {
        loop {
            let todo = self.session().drain();
            if todo.is_empty() {
                return;
            }
            for what in todo {
                match what {
                    Do::StartServer => self.session().server_up(),
                    Do::Write(message) => {
                        let id = message.get("id").clone();
                        let method = message.get("method").as_str().unwrap_or_default().to_owned();
                        self.asked.push(message);
                        let result = match method.as_str() {
                            "" => continue, // an answer of the session's own
                            "thread/start" | "thread/resume" => {
                                obj([("thread", obj([("id", "t1".into())])), ("model", "m".into())])
                            }
                            "turn/start" => obj([("turn", obj([("id", "u1".into())]))]),
                            _ => obj([]),
                        };
                        self.say(obj([("id", id), ("result", result)]));
                    }
                    _ => {}
                }
            }
        }
    }

    fn say(&mut self, message: Json) {
        self.session().line(&message.to_pretty().replace('\n', " "));
    }

    fn tell(&mut self, method: &str, params: &str) {
        self.session().line(&format!(r#"{{"method":"{method}","params":{params}}}"#));
    }

    /// One pass of the card in a window this tall. Returns the height it would like, and what it drew.
    fn card(&mut self, height: f32, mut input: RawInput) -> (f32, Vec<(String, Rect)>) {
        input.screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(340.0, height)));
        let (pet, host, mut wants) = (&mut self.pet, &mut self.host, 0.0);
        let mut out = self.ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(16)).show(ui, |ui| {
                wants = ui.scope(|ui| pet.card(&SlotId::Pet, ui, host)).inner + 16.0; // as `usage::beside_contents` does
            });
        });
        out.textures_delta.clear();
        let drawn = crate::palette::tests::painted_shapes(&out);
        let texts = drawn.iter().filter_map(|shape| match shape {
            Shape::Text(text) if !text.galley.text().is_empty() => {
                Some((text.galley.text().to_owned(), text.visual_bounding_rect()))
            }
            _ => None,
        });
        (wants, texts.collect())
    }

    /// Whether the pet needs the user, and how soon it wants to be drawn again on a grown rail.
    fn on_rail(&self, in_use: bool) -> (Option<bool>, Duration) {
        let marks = Marks::load(&self.ctx);
        let ink = Ink { marks: &marks, palette: self.host.palette, remaining: false, in_use };
        let slots = self.pet.slots(&ink);
        let paint = |ui: &mut Ui| (slots[0].paint)(ui.painter(), pos2(30.0, 30.0), 52.0, &ink);
        let input = || RawInput { max_texture_side: Some(8192), ..Default::default() };
        self.ctx.run_ui(input(), paint).textures_delta.clear(); // the pet's pictures load
        self.ctx.run_ui(input(), paint).textures_delta.clear();
        let mut out = self.ctx.run_ui(input(), paint);
        out.textures_delta.clear();
        (slots[0].needs_you, out.viewport_output[&egui::ViewportId::ROOT].repaint_delay)
    }

    fn slot(&self) -> Option<(String, bool)> {
        let marks = Marks::load(&self.ctx);
        let ink = Ink { marks: &marks, palette: self.host.palette, remaining: false, in_use: false };
        let slots = self.pet.slots(&ink);
        slots.first().map(|slot| (slot.value.clone(), matches!(slot.caption, Caption::Button("Start live voice", _))))
    }

    fn open(&mut self) {
        self.pet.card_moved(&SlotId::Pet, true, &mut self.host);
        self.serve();
        self.card(300.0, RawInput::default());
        self.card(300.0, RawInput::default());
    }
}

fn typed(text: &str) -> RawInput {
    RawInput { events: vec![Event::Text(text.into())], ..Default::default() }
}

#[test]
fn enter_sends_what_was_typed_and_shift_enter_starts_a_line() {
    let mut rig = Rig::new("send");
    rig.open();
    rig.card(300.0, typed("hello"));
    rig.card(300.0, key(Key::Enter, Modifiers::SHIFT));
    rig.card(300.0, typed("there"));
    assert_eq!(rig.session().draft, "hello\nthere", "the field has the keyboard as the card opens");
    rig.card(300.0, key(Key::Enter, Modifiers::NONE));
    assert_eq!(rig.session().draft, "");
    rig.serve();
    let sent = rig.asked.iter().find(|m| m.get("method").as_str() == Some("turn/start")).expect("a turn");
    assert!(sent.to_pretty().contains(r"hello\nthere"));
    rig.card(300.0, RawInput::default());
    let (_, texts) = rig.card(300.0, RawInput::default());
    assert!(texts.iter().any(|(text, _)| text == "hello\nthere"), "{texts:?}");

    rig.card(300.0, key(Key::Enter, Modifiers::NONE));
    rig.serve();
    let turns = rig.asked.iter().filter(|m| m.get("method").as_str() == Some("turn/start")).count();
    assert_eq!(turns, 1, "an empty field sends nothing");
}

#[test]
fn escape_in_the_card_ends_the_call() {
    let mut rig = Rig::new("escape");
    rig.open();
    rig.session().start_voice();
    rig.card(300.0, RawInput::default());
    assert_eq!(rig.session().voice(), VoiceState::Connecting);
    rig.card(300.0, key(Key::Escape, Modifiers::NONE));
    assert_eq!(rig.session().voice(), VoiceState::Off);
}

#[test]
fn the_card_grows_with_the_conversation_and_keeps_the_field_in_sight() {
    let mut rig = Rig::new("grow");
    rig.open();
    let (short, _) = rig.card(200.0, RawInput::default());
    rig.session().send("first");
    rig.serve();
    let long = "A line of the answer.\\n".repeat(40);
    let item =
        format!(r#"{{"threadId":"t1","turnId":"u1","item":{{"type":"agentMessage","id":"a1","text":"{long}"}}}}"#);
    rig.tell("item/completed", &item);
    let mut height = short;
    let mut heights = Vec::new();
    for _ in 0..6 {
        height = rig.card(height, RawInput::default()).0.ceil();
        heights.push(height);
    }
    assert_eq!(heights[3], heights[5], "the height settles: {heights:?}");
    assert!(height > short + 150.0 && height < 460.0, "{short} then {heights:?}");

    // A window that can't be as tall as it would like still shows the field.
    for window in [height, 220.0] {
        for _ in 0..3 {
            rig.card(window, RawInput::default());
        }
        let (_, texts) = rig.card(window, RawInput::default());
        let (_, field) = texts.iter().find(|(text, _)| text == "Ask Codex…").expect("the field");
        assert!(field.bottom() <= window - 16.0, "{field:?} in {window}");
        assert!(texts.iter().all(|(_, r)| r.right() <= 341.0), "{texts:?}");
    }
}

#[test]
fn the_usage_button_shows_only_while_codex_usage_is_on() {
    let mut rig = Rig::new("usage");
    rig.open();
    let has = |rig: &mut Rig| {
        let (_, texts) = rig.card(300.0, RawInput::default());
        texts.into_iter().find(|(text, _)| text == "Usage").map(|(_, rect)| rect.center())
    };
    assert_eq!(has(&mut rig), None);
    rig.host.accounts = vec![pulse_core::ProviderId::Codex];
    let at = has(&mut rig).expect("the button");
    let press = |pressed| Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    for event in [Event::PointerMoved(at), press(true), press(false)] {
        rig.card(300.0, RawInput { events: vec![event], ..Default::default() });
    }
    let asked = rig.host.card.take();
    assert!(matches!(asked, Some(crate::plug::CardAsk::Open(SlotId::Usage(pulse_core::ProviderId::Codex, None)))));
}

#[test]
fn hidden_it_has_no_ring_and_no_shortcut() {
    let mut rig = Rig::new("hidden");
    assert!(rig.slot().is_none());
    rig.pet.tick(&mut rig.host);
    assert_eq!(rig.slot(), Some(("Voice off".into(), true)));
    assert_eq!(rig.pet.shortcuts(), [SHORTCUT]);
    assert_eq!(SHORTCUT.combo(&rig.host.prefs).unwrap().label(), "Ctrl+Alt+Space");
    rig.host.rings = false;
    rig.pet.tick(&mut rig.host);
    assert!(rig.slot().is_none() && rig.pet.shortcuts().is_empty(), "the rings take the pet with them");
    rig.host.rings = true;
    rig.host.prefs.set("pet", "show", false);
    rig.pet.tick(&mut rig.host);
    assert!(rig.slot().is_none() && rig.pet.shortcuts().is_empty());
}

#[test]
fn a_rail_call_without_opening_the_card_still_stops_codex_after_idle() {
    for hide in [false, true] {
        let mut rig = Rig::new("rail-call");
        rig.pet.tick(&mut rig.host);
        if hide {
            rig.open();
            rig.host.rings = false;
            rig.pet.tick(&mut rig.host);
            rig.host.rings = true;
            rig.pet.tick(&mut rig.host);
        }
        rig.pet.click(&SlotId::Pet, Click::Caption, &mut rig.host);
        rig.serve();
        rig.tell("turn/started", r#"{"threadId":"t1","turn":{"id":"u1"}}"#);
        rig.tell("turn/completed", r#"{"threadId":"t1","turn":{"id":"u1","status":"completed"}}"#);
        rig.pet.click(&SlotId::Pet, Click::Caption, &mut rig.host);
        rig.serve();
        rig.session().tick(Duration::from_secs(10));
        rig.session().tick(Duration::from_secs(310));
        assert!(rig.session().drain().contains(&Do::StopServer), "hidden and shown again: {hide}");
    }
}

#[test]
fn the_shortcut_starts_a_call_that_breaks_hear_of() {
    let mut rig = Rig::new("shortcut");
    rig.pet.tick(&mut rig.host);
    assert!(!rig.signals.now().voice_call);
    let tenth = Duration::from_millis(100);
    let idle = [false, true].map(|in_use| rig.on_rail(in_use));
    assert!(idle[0].1 > tenth, "an always expanded rail nobody points at doesn't redraw all day: {idle:?}");
    assert!(idle[1].1 <= tenth && idle[1].0 == Some(false));
    rig.pet.shortcut("pet", true, &mut rig.host);
    assert_eq!(rig.on_rail(false).0, Some(true), "on a call");
    assert!(matches!(rig.host.card.take(), Some(crate::plug::CardAsk::Open(SlotId::Pet))));
    assert_eq!(rig.session().voice(), VoiceState::Connecting);
    assert_eq!(rig.slot(), Some(("Connecting".into(), false)));
    rig.serve(); // takes what the missing Codex would have failed
    rig.pet.tick(&mut rig.host);
    assert!(rig.signals.now().voice_call);

    // The call ends while the keys are down: letting go is no longer about it.
    rig.session().stop_voice();
    rig.pet.tick(&mut rig.host);
    assert!(!rig.signals.now().voice_call);
    assert!(rig.session().muted(), "a held call that ended leaves the microphone closed");
    rig.pet.shortcut("pet", false, &mut rig.host);
    assert_eq!(rig.session().voice(), VoiceState::Off);
}

#[test]
fn a_request_opens_its_window_and_gets_the_answer_given_there() {
    let mut rig = Rig::new("ask");
    rig.pet.tick(&mut rig.host);
    rig.session().send("hi");
    rig.serve();
    let request = |id: u32| {
        format!(
            r#"{{"id":{id},"method":"item/commandExecution/requestApproval","params":{{"threadId":"t1","turnId":"u1","itemId":"x{id}","command":"echo hi","cwd":"C:\\work"}}}}"#
        )
    };
    rig.session().line(&request(90));
    rig.session().line(&request(91));
    assert!(rig.pet.ask());
    let first = rig.pet.ask.lock().unwrap().as_ref().expect("a window").serial;
    assert!(!rig.pet.ask(), "nothing new to show");

    rig.pet.ask.lock().unwrap().as_mut().unwrap().said = Some(Said::Decide(pulse_core::pet::approvals::Decision::Deny));
    assert!(rig.pet.ask());
    let second = rig.pet.ask.lock().unwrap().as_ref().expect("the next window").serial;
    assert_ne!(first, second);
    rig.serve();
    let answered = |rig: &Rig, id: f64| {
        let reply = rig.asked.iter().find(|m| m.get("id").as_f64() == Some(id) && m.get("method").is_null());
        reply.map(|m| m.get("result").get("decision").as_str().unwrap_or_default().to_owned())
    };
    assert_eq!(answered(&rig, 90.0).as_deref(), Some("decline"));
    assert_eq!(answered(&rig, 91.0), None);

    rig.session().interrupt();
    rig.pet.ask();
    assert!(rig.pet.ask.lock().unwrap().is_none(), "Stop closes the window");
}

#[test]
fn a_new_remembered_approval_replaces_the_old_reset_notice() {
    let mut rig = Rig::new("remember");
    rig.session().send("hi");
    rig.serve();
    rig.pet.reset.done = Some(cleared(2));
    rig.session().line(
        r#"{"id":90,"method":"item/commandExecution/requestApproval","params":{"threadId":"t1","command":"dir","cwd":"C:\\work"}}"#,
    );
    let serial = rig.session().prompt().unwrap().serial;
    rig.session().decide(serial, pulse_core::pet::approvals::Decision::Always);
    let mut out = rig.ctx.run_ui(RawInput::default(), |ui| rig.pet.approvals_row(ui));
    out.textures_delta.clear();
    let drawn = crate::palette::tests::painted_shapes(&out);
    assert!(drawn.iter().any(|s| matches!(s, Shape::Text(t) if t.galley.text().starts_with("1 saved"))));
}

#[test]
fn the_reset_says_what_it_clears() {
    assert_eq!(
        confirmation(1),
        "This clears 1 remembered command or folder approval. Pulse will ask again next time. Current task grants \
         expire when that task ends."
    );
    assert!(confirmation(3).starts_with("This clears 3 remembered command and folder approvals."));
    assert_eq!(cleared(1), "Cleared 1 remembered approval. Pulse will ask again next time.");
    assert_eq!(cleared(2), "Cleared 2 remembered approvals. Pulse will ask again next time.");
}

#[test]
fn the_pane_has_its_rows_inside_its_width() {
    let mut rig = Rig::new("pane");
    rig.pet.tick(&mut rig.host);
    let mut dock = Dock::default();
    let mut texts = String::new();
    let input =
        RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 900.0))), ..Default::default() };
    let mut out = rig.ctx.run_ui(input, |ui| rig.pet.pane(Pane::CodexPet, ui, &mut dock, &mut rig.host));
    out.textures_delta.clear();
    for shape in crate::palette::tests::painted_shapes(&out) {
        if let Shape::Text(text) = shape {
            assert!(text.visual_bounding_rect().right() <= 480.0, "{} is cut off", text.galley.text());
            texts += text.galley.text();
        }
    }
    for wanted in ["Show the Codex pet", "Shortcut", "Ctrl+Alt+Space", "None saved.", "No live voice: "] {
        assert!(texts.contains(wanted), "no {wanted} in {texts}");
    }
}

#[test]
fn the_card_opens_in_a_window_with_a_size() {
    let mut rig = Rig::new("size");
    rig.open();
    let marks = Marks::load(&rig.ctx);
    let rail = Rect::from_min_size(pos2(1364.0, 20.0), vec2(76.0, 800.0));
    let place = crate::usage::CardPlacement {
        area_px: Rect::from_min_size(egui::Pos2::ZERO, vec2(1440.0, 850.0)),
        rail_px: rail,
        anchor_px: pos2(1400.0, 80.0),
        edge: crate::dock::Edge::Right,
        clear_of_px: None,
    };
    let window =
        crate::usage::Beside { width: 340.0, types: true, ..crate::usage::Beside::card(&marks, Dock::default()) };
    let mut size = None;
    let (pet, host) = (&mut rig.pet, &mut rig.host);
    let mut out = rig.ctx.run_ui(RawInput::default(), |ui| {
        let mut draw = |ui: &mut Ui| (false, (pet.card(&SlotId::Pet, ui, host) + 16.0).ceil());
        size = crate::usage::beside_window(ui, &place, &window, &mut draw).0.inner_size.or(size);
    });
    out.textures_delta.clear();
    let size = size.expect("measured");
    assert!(size.x > 300.0 && (100.0..850.0).contains(&size.y), "{size:?}");
}

#[test]
fn the_field_and_its_buttons_share_one_line_under_the_words() {
    let mut rig = Rig::new("row");
    rig.pet.card_moved(&SlotId::Pet, true, &mut rig.host);
    rig.serve();
    let mut wants = 300.0;
    let mut look = |rig: &mut Rig, input: RawInput| {
        rig.card(wants, input);
        let (height, texts) = rig.card(wants, RawInput::default());
        wants = height;
        let at = |words: &str| texts.iter().find(|(t, _)| t.starts_with(words)).map(|(_, r)| *r);
        (height, at("Type, or tap"), at("Ask Codex…").or(at("one")).expect("the field"))
    };
    look(&mut rig, RawInput::default());
    let (height, words, field) = look(&mut rig, RawInput::default());
    let words = words.expect("the first words");
    assert!(field.top() - words.bottom() < 30.0, "a gap over the field: {words} {field}");
    assert!(height - field.bottom() < 30.0, "a gap under the field: {field} in {height}");
    let one = height;
    look(&mut rig, typed("one\ntwo\nthree"));
    let (three, ..) = look(&mut rig, RawInput::default());
    assert!(three > one + 15.0, "three lines need more room: {one} {three}");
}
