//! The feature with stand-in agents (`simulatedAgents`), drawn unseen. Nothing here reads Rex, an Inbox or an agent's
//! files: a preview has none of them, and a click in one goes nowhere.

use super::*;
use crate::palette::{Palette, tests::painted_shapes};
use crate::plug::{Plugs, tests::plugs};
use crate::ring::Marks;
use crate::tests::{click, key};
use eframe::egui::{self, RawInput, Rect, Shape, accesskit::NodeId, vec2};
use pulse_core::agents::{App, Kind};
use pulse_core::signals::Session;
use pulse_core::themes::ColorScheme;
use std::cell::Cell;

fn add_secs(time: SystemTime, seconds: f64) -> SystemTime {
    time + Duration::from_secs_f64(seconds)
}

struct Scene {
    ctx: egui::Context,
    plugs: Plugs,
    agents: Agents,
    signals: Signals,
    time: Cell<f64>,
}

impl Scene {
    /// A preview with these stand-in agents, its ring on.
    fn new(simulated: &str) -> Scene {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut plugs = plugs(&ctx, Vec::new());
        plugs.host.prefs.set("agents", "simulatedAgents", simulated);
        plugs.host.prefs.set("agents", "showOnRail", true);
        let signals = Signals::new();
        let agents = Agents::new(&Wake::new(&ctx), true, None, signals.clone(), Shared::default());
        let mut scene = Scene { ctx, plugs, agents, signals, time: Cell::new(0.0) };
        scene.tick();
        scene
    }

    fn tick(&mut self) -> Option<Duration> {
        self.agents.tick(&mut self.plugs.host)
    }

    fn update(&mut self, now: SystemTime) -> bool {
        self.agents.update(now, &mut self.plugs.host)
    }

    /// One frame of a part, with what it painted and the names of what can be clicked.
    fn frame(&mut self, input: RawInput, draw: impl FnOnce(&mut Agents, &mut Ui, &mut Host)) -> Drawn {
        self.time.set(self.time.get() + 0.1);
        let screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(320.0, 2000.0)));
        let input = RawInput { time: Some(self.time.get()), screen_rect, ..input };
        let (agents, host) = (&mut self.agents, &mut self.plugs.host);
        let mut draw = Some(draw);
        let mut out = self.ctx.run_ui(input, |ui| {
            if let Some(draw) = draw.take() {
                draw(agents, ui, host);
            }
        });
        out.textures_delta.clear();
        let texts = painted_shapes(&out).into_iter().filter_map(|shape| match shape {
            Shape::Text(text) => Some((text.galley.text().to_owned(), text.galley.rows.len())),
            _ => None,
        });
        let texts = texts.collect();
        let nodes = out.platform_output.accesskit_update.map(|tree| tree.nodes).unwrap_or_default();
        let nodes = nodes.into_iter().filter_map(|(id, node)| Some((node.label()?.to_owned(), id))).collect();
        Drawn { texts, nodes }
    }

    fn draw(&mut self, draw: impl FnOnce(&mut Agents, &mut Ui, &mut Host)) -> Drawn {
        self.frame(RawInput::default(), draw)
    }

    fn click(&mut self, node: NodeId, draw: impl FnOnce(&mut Agents, &mut Ui, &mut Host)) {
        self.frame(RawInput { events: vec![click(node)], ..Default::default() }, draw);
    }
}

struct Drawn {
    texts: Vec<(String, usize)>,
    nodes: Vec<(String, NodeId)>,
}

impl Drawn {
    fn has(&self, text: &str) -> bool {
        self.texts.iter().any(|(t, _)| t == text)
    }

    fn node(&self, start: &str) -> NodeId {
        let found = self.nodes.iter().find(|(name, _)| name.starts_with(start));
        found.unwrap_or_else(|| panic!("nothing called {start:?} in {:?}", self.nodes)).1
    }
}

fn card(agents: &mut Agents, ui: &mut Ui, host: &mut Host) {
    agents.card(&SlotId::Agents, ui, host);
}

fn popup(agents: &mut Agents, ui: &mut Ui, host: &mut Host) {
    agents.draw_popup(ui, host);
}

fn alert(agents: &mut Agents, ui: &mut Ui, host: &mut Host) {
    agents.alert(ui, host);
}

fn ids(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|r| r.agent.id.as_str()).collect()
}

#[test]
fn the_ring_shows_who_needs_you_and_only_while_it_is_wanted() {
    let mut scene = Scene::new("claude-code working, codex blocked permission 2, grok error 1");
    let marks = Marks::load(&scene.ctx);
    let palette = Palette::of(Default::default(), true);
    let ink = Ink { marks: &marks, palette, remaining: false, in_use: false };
    let ring = |scene: &Scene| {
        let slots = scene.agents.slots(&ink);
        let slot = slots.iter().find(|s| s.id == SlotId::Agents)?;
        let Caption::Number(number, _) = &slot.caption else { panic!("the ring has a number") };
        let tick = slot.tick.as_ref().map(|t| (t.length, t.color));
        Some((number.clone(), slot.value.clone(), tick, slot.pulse.map(|(_, color)| color)))
    };
    let red = palette.alert;
    let failed =
        Some(("2".to_owned(), "1 waiting for you, 1 failed, 1 working".to_owned(), Some((12.0, red)), Some(red)));
    assert_eq!(scene.agents.slots(&ink)[0].needs_you, Some(true));
    assert_eq!(ring(&scene), failed);
    assert_eq!(scene.tick(), Some(Duration::from_secs(5)), "waits are looked at every 5 seconds");

    scene.plugs.host.prefs.set("agents", "pulseRings", false);
    scene.tick();
    assert_eq!(ring(&scene).unwrap().3, None, "the pulse is switched off");
    scene.plugs.host.rings = false;
    scene.tick();
    assert_eq!(ring(&scene), None, "the rings are hidden");
    assert!(scene.agents.popup().is_none());
    scene.plugs.host.rings = true;
    scene.plugs.host.prefs.set("agents", "simulatedAgents", "claude-code working, codex working");
    assert_eq!(scene.tick(), None);
    assert_eq!(ring(&scene), Some(("2".into(), "2 working".into(), None, None)));
    scene.plugs.host.prefs.set("agents", "showOnRail", false);
    scene.tick();
    assert_eq!(ring(&scene), None);
}

#[test]
fn new_waits_do_not_restart_the_pulse_while_the_card_is_open() {
    let mut scene = Scene::new("claude-code working");
    scene.agents.card_moved(&SlotId::Agents, true, &mut scene.plugs.host);
    scene.plugs.host.prefs.set("agents", "simulatedAgents", "claude-code blocked");
    scene.tick();
    assert_eq!(scene.agents.view.arrived, None);
    scene.agents.card_moved(&SlotId::Agents, false, &mut scene.plugs.host);
    scene.tick();
    assert_eq!(scene.agents.view.arrived, None);
    scene.plugs.host.prefs.set("inbox", "showOnRail", true);
    scene.tick();
    scene.agents.card_moved(&SlotId::Inbox, true, &mut scene.plugs.host);
    scene.plugs.host.prefs.set("agents", "simulatedAgents", "claude-code blocked, grok error");
    scene.tick();
    assert!(scene.agents.view.arrived.is_some());
    scene.agents.card_moved(&SlotId::Inbox, false, &mut scene.plugs.host);
    scene.agents.card_moved(&SlotId::Agents, true, &mut scene.plugs.host);
    scene.plugs.host.rings = false;
    scene.tick();
    scene.plugs.host.rings = true;
    scene.tick();
    assert!(scene.agents.view.arrived.is_some(), "the card went away with the ring");
}

#[test]
fn a_tick_that_changes_nothing_redraws_nothing() {
    let ctx = egui::Context::default();
    let agents = Agents::new(&Wake::new(&ctx), true, None, Signals::new(), Shared::default());
    let mut plugs = plugs(&ctx, vec![Box::new(agents)]);
    plugs.host.prefs.set("agents", "showOnRail", true);
    plugs.host.prefs.set("agents", "simulatedAgents", "claude-code blocked question 2");
    let start = Instant::now();
    assert_eq!(plugs.tick(start), (Some(Duration::from_secs(5)), true));
    assert_eq!(plugs.tick(start + Duration::from_secs(6)), (Some(Duration::from_secs(5)), false));
}

#[test]
fn a_click_in_the_popup_shows_that_agent_and_the_cross_closes_it_for_the_rest() {
    let mut scene = Scene::new("claude-code blocked permission 9, codex blocked permission 4, grok blocked 3");
    assert_eq!(scene.agents.popup().unwrap().at, Spot::Slot(SlotId::Agents));
    let drawn = scene.draw(popup);
    assert!(drawn.has("claude-code 1") && drawn.has("Stand-in agent 1"), "{:?}", drawn.texts);
    assert!(!drawn.has("Stand-in agent 2"), "what a Codex approval says is never shown");
    scene.click(drawn.node("claude-code 1"), popup);
    scene.tick();
    assert_eq!(ids(&scene.agents.view.popup), ["simulated-1", "simulated-2"]);
    assert_eq!(scene.agents.view.board.needs_you(), 3, "seen, but still waiting");

    let pointer = || vec![egui::Event::PointerMoved(egui::pos2(60.0, 60.0))];
    scene.frame(RawInput { events: pointer(), ..Default::default() }, popup);
    let drawn = scene.frame(RawInput { events: pointer(), ..Default::default() }, popup);
    let cross = drawn.node("Close the agents pop-up");
    scene.frame(RawInput { events: [pointer(), vec![click(cross)]].concat(), ..Default::default() }, popup);
    scene.tick();
    assert!(scene.agents.popup().is_none());
}

#[test]
fn the_shortcut_opens_the_card_and_the_keyboard_picks_a_row() {
    let mut scene = Scene::new("claude-code working, codex blocked question 4, grok idle 9");
    let host = &mut scene.plugs.host;
    scene.agents.shortcut("agents", false, host);
    assert!(!scene.agents.card_types(&SlotId::Agents), "letting go does nothing");
    scene.agents.shortcut("agents", true, host);
    assert!(matches!(host.card.take(), Some(crate::plug::CardAsk::Open(SlotId::Agents))));
    scene.agents.card_moved(&SlotId::Agents, true, host);
    assert!(scene.agents.card_types(&SlotId::Agents));
    assert_eq!(scene.agents.view.arrived, None, "opening the card stops the pulse");
    let drawn = scene.draw(card);
    for text in ["Agents", "1 needs you · 1 working", "codex 2", "claude-code 1", "Idle · 1"] {
        assert!(drawn.has(text), "no {text:?} in {:?}", drawn.texts);
    }
    scene.frame(key(Key::ArrowDown, Modifiers::NONE), card);
    let board = scene.agents.view.board.clone();
    assert_eq!(scene.agents.selection.row(&board).unwrap().agent.id, "simulated-0");
    assert!(scene.plugs.host.card.is_none());
    scene.frame(key(Key::Enter, Modifiers::NONE), card);
    assert!(matches!(scene.plugs.host.card.take(), Some(crate::plug::CardAsk::Close)));
    scene.agents.card_moved(&SlotId::Agents, false, &mut scene.plugs.host);
    assert!(!scene.agents.card_types(&SlotId::Agents));

    // opened by a click it never takes the keyboard, and the shortcut closes it
    scene.agents.click(&SlotId::Agents, Click::Primary, &mut scene.plugs.host);
    scene.agents.card_moved(&SlotId::Agents, true, &mut scene.plugs.host);
    assert!(!scene.agents.card_types(&SlotId::Agents));
    scene.agents.shortcut("agents", true, &mut scene.plugs.host);
    assert!(matches!(scene.plugs.host.card.take(), Some(crate::plug::CardAsk::Close)));
}

#[test]
fn a_failed_mark_is_cleared_on_the_card_until_it_fails_again() {
    let mut scene = Scene::new("claude-code error 3, codex working");
    let drawn = scene.draw(card);
    scene.click(drawn.node("Clear the failed mark on claude-code 1"), card);
    scene.tick();
    assert_eq!(ids(&scene.agents.view.board.rows), ["simulated-1"]);
    scene.agents.agents[0].since = Some(SystemTime::now());
    scene.update(SystemTime::now());
    assert_eq!(scene.agents.view.board.needs_you(), 1);
}

#[test]
fn the_alert_comes_once_its_minutes_pass_and_waits_for_a_locked_screen() {
    let mut scene = Scene::new("claude-code blocked permission 0, codex working");
    let now = SystemTime::now();
    assert!(!scene.update(add_secs(now, 4.0 * 60.0)) && !scene.agents.alert_open());
    scene.signals.set_locked(true);
    assert!(!scene.update(add_secs(now, 6.0 * 60.0)) && !scene.agents.alert_open());
    assert!(scene.agents.view.popup.is_empty(), "the pop-up waits too");
    scene.signals.set_locked(false);
    assert!(scene.update(add_secs(now, 7.0 * 60.0)), "its sound");
    let drawn = scene.draw(alert);
    for text in ["1 agent needs you", "While the screen was locked", "claude-code 1"] {
        assert!(drawn.has(text), "no {text:?} in {:?}", drawn.texts);
    }
    scene.agents.alert_dismissed(&mut scene.plugs.host);
    assert!(!scene.update(add_secs(now, 8.0 * 60.0)) && !scene.agents.alert_open(), "once for each wait");
}

#[test]
fn a_break_on_screen_and_the_three_seconds_after_it_hold_the_popup() {
    let mut scene = Scene::new("claude-code blocked permission 1");
    assert!(scene.agents.popup().is_some());
    scene.signals.set_break_on_screen(true);
    scene.tick();
    assert!(scene.agents.popup().is_none());
    scene.signals.set_break_on_screen(false);
    let ended = scene.signals.now().break_ended.unwrap();
    scene.update(add_secs(ended, 2.0));
    assert!(scene.agents.popup().is_none());
    scene.update(add_secs(ended, 4.0));
    assert!(scene.agents.popup().is_some());
}

#[test]
fn a_call_keeps_the_alert_silent_and_the_card_says_what_waits() {
    let mut scene = Scene::new("claude-code blocked permission 0");
    scene.plugs.host.prefs.set("agents", "sound", "chimes");
    let session = Session { id: "1".into(), pid: 7, path: r"C:\Teams.exe".into() };
    let since = Instant::now() - Duration::from_secs(11);
    scene.signals.microphone(|m| m.sample(vec![session], true, since));
    scene.tick();
    assert!(scene.draw(card).has("The sound waits for your call to end"));
    assert!(!scene.update(add_secs(SystemTime::now(), 6.0 * 60.0)), "no sound");
    assert!(scene.agents.alert_open());
    let drawn = scene.draw(alert);
    scene.click(drawn.node("claude-code 1"), alert);
    scene.update(add_secs(SystemTime::now(), 6.0 * 60.0));
    assert!(!scene.agents.alert_open(), "everyone on it was clicked");
}

#[test]
fn idle_context_belongs_to_the_same_local_process_even_during_another_read() {
    let mut scene = Scene::new("codex idle 9");
    let agents = &mut scene.agents;
    let agent = &mut agents.view.board.rows[0].agent;
    agent.pid = Some(41);
    agents.context_reads.read(agent);
    agents.view.contexts.insert(agent.id.clone(), AgentContext { tokens: 42, window: None });
    agents.read_contexts();
    assert_eq!(agents.view.contexts.len(), 1);
    agents.reading_contexts = true;
    agents.view.board.rows[0].agent.pid = Some(42);
    agents.read_contexts();
    assert!(agents.view.contexts.is_empty());
    agents.reading_contexts = false;
    agents.read_contexts();
    assert!(!agents.context_reads.covers("simulated-0"));
}

#[test]
fn what_an_agent_says_stays_plain_and_on_its_line() {
    let mut scene = Scene::new("claude-code working");
    let long = "**bold** [link](https://example.com)\nsecond line ".repeat(20);
    let mut agent = Agent::new("a", App::Claude);
    (agent.label, agent.msg) = (long.clone(), long);
    (agent.blocked, agent.kind) = (true, Some(Kind::Question));
    agent.since = Some(SystemTime::now());
    scene.agents.agents = vec![agent];
    scene.update(add_secs(SystemTime::now(), 360.0));
    for (part, drawn) in [("card", scene.draw(card)), ("pop-up", scene.draw(popup)), ("alert", scene.draw(alert))] {
        let said: Vec<_> = drawn.texts.iter().filter(|(text, _)| text.starts_with("**bold** [link](")).collect();
        assert_eq!(said.len(), 2, "the label and the line in the {part}: {:?}", drawn.texts);
        assert!(said.iter().all(|(_, rows)| *rows == 1), "the {part} broke a line");
        assert!(drawn.has("**bold** [link](https://example.com)"), "the {part} kept the notes");
    }
    scene.agents.agents[0].msg = "x".repeat(201);
    assert!(scene.draw(card).has(&("x".repeat(199) + "…")));
}

#[test]
fn a_row_has_the_agents_name_and_folder_on_the_card_the_popup_and_the_alert() {
    let mut scene = Scene::new("claude-code working");
    let agent = |id: &str, label: &str, host: &str| Agent {
        label: label.into(),
        folder: "garden".into(),
        host: host.into(),
        blocked: true,
        kind: Some(Kind::Permission),
        since: Some(SystemTime::now()),
        ..Agent::new(id, App::Claude)
    };
    scene.agents.agents = vec![agent("a", "Water the plants", "studio"), agent("b", "garden", "studio")];
    scene.update(add_secs(SystemTime::now(), 360.0));
    for (part, drawn) in [("card", scene.draw(card)), ("pop-up", scene.draw(popup)), ("alert", scene.draw(alert))] {
        let count = |text: &str| drawn.texts.iter().filter(|(t, _)| t == text).count();
        assert_eq!([count("Water the plants"), count(" garden"), count("garden")], [1; 3], "{part}: {:?}", drawn.texts);
        assert_eq!(count(" on studio"), 2, "{part}");
        drawn.node("Water the plants garden on studio, ");
        drawn.node("garden on studio, ");
    }
}

#[test]
fn the_inbox_ring_shows_the_mascot_flat_and_raised_and_half_as_strong_with_nothing_waiting() {
    let scene = Scene::new("claude-code working");
    let board = scene.agents.view.inbox.clone();
    let center = egui::pos2(60.0, 60.0);
    let sculpted = pulse_core::themes::built_ins()
        .iter()
        .find(|t| t.file.look.groove.is_some() && t.file.appearance.fits(ColorScheme::Dark))
        .unwrap();
    for theme in ["classic-solid", &sculpted.id] {
        let palette = Palette::of(crate::themes::wearing(theme), true);
        assert_eq!(palette.groove().is_some(), theme == sculpted.id);
        for (board, alpha) in [(board.as_ref(), 255), (None, 128)] {
            let mut mascots = 0;
            let mut out = scene.ctx.run_ui(RawInput::default(), |ui| {
                draw::inbox_ring(ui.painter(), center, 52.0, board, &scene.agents.icons, palette);
            });
            out.textures_delta.clear();
            for shape in painted_shapes(&out) {
                if let Shape::Mesh(m) = shape
                    && m.texture_id != Default::default()
                    && m.calc_bounds().center().distance(center) < 0.01
                    && m.calc_bounds().height() < 45.0
                {
                    let color = m.vertices[0].color;
                    assert!(color.a().abs_diff(alpha) <= 1, "{theme}: {color:?}");
                    mascots += 1;
                }
            }
            assert_eq!(mascots, 1, "{theme}: one mascot in the middle");
        }
    }
}

#[test]
fn a_thread_that_waits_is_listed_with_its_ring_in_the_strongest_colour() {
    let mut scene = Scene::new("claude-code working");
    let marks = Marks::load(&scene.ctx);
    let palette = Palette::of(Default::default(), true);
    let ink = Ink { marks: &marks, palette, remaining: false, in_use: false };
    assert_eq!(scene.agents.slots(&ink).len(), 1, "the Inbox ring is off by default");
    scene.plugs.host.prefs.set("inbox", "showOnRail", true);
    scene.tick();
    let slots = scene.agents.slots(&ink);
    assert_eq!(slots[1].id, SlotId::Inbox);
    assert_eq!(slots[1].tick.as_ref().map(|t| (t.length, t.color)), Some((16.0, palette.holding)));
    assert_eq!((slots[0].needs_you, slots[1].needs_you), (Some(false), Some(true)), "a working agent and a thread");
    drop(slots);
    let board = scene.agents.view.inbox.take();
    assert_eq!(scene.agents.slots(&ink)[1].needs_you, None, "it can't be read");
    scene.agents.view.inbox = Some(InboxBoard::default());
    assert_eq!(scene.agents.slots(&ink)[1].needs_you, Some(false), "nothing waits");
    scene.agents.view.inbox = board;
    let drawn = scene.draw(|agents, ui, host| {
        agents.card(&SlotId::Inbox, ui, host);
    });
    for text in ["Plannotator Inbox", "3 waiting", "Ship the new icon in this build?", "Open the Inbox"] {
        assert!(drawn.has(text), "no {text:?} in {:?}", drawn.texts);
    }
    scene.agents.view.inbox = None;
    let drawn = scene.draw(|agents, ui, host| {
        agents.card(&SlotId::Inbox, ui, host);
    });
    assert!(drawn.has("Pulse can't read the Inbox right now."));
}

#[test]
fn the_pane_saves_a_switch_at_once_and_speaks_of_this_pc() {
    let mut scene = Scene::new("claude-code working");
    scene.agents.preview = false; // as with Rex on this PC
    let mut dock = Dock::default();
    let mut draw = |agents: &mut Agents, ui: &mut Ui, host: &mut Host| agents.pane(Pane::Agents, ui, &mut dock, host);
    let drawn = scene.draw(&mut draw);
    for name in ["Shortcut for the agents card", "Sound when an agent needs you", "Hold the pop-up, sounds and alerts"]
    {
        assert!(drawn.texts.iter().any(|(text, _)| text.starts_with(name)), "no {name:?}");
    }
    assert!(drawn.texts.iter().any(|(text, _)| text.contains("- Pulse reports plan usage")), "the usage command");
    let mac = |text: &&(String, usize)| text.0.split(|c: char| !c.is_alphanumeric()).any(|w| w == "Mac" || w == "Macs");
    assert_eq!(drawn.texts.iter().find(mac), None);
    let toggle = drawn.nodes.iter().rfind(|(name, _)| name == "While the screen is locked").unwrap().1;
    scene.click(toggle, &mut draw);
    assert_eq!(scene.plugs.host.prefs.get("agents", "holdWhileLocked").as_bool(), Some(false));
    assert!(!scene.agents.view.settings.hold_while_locked);
    assert_eq!(scene.plugs.host.prefs.get("agents", "simulatedAgents").as_str(), Some("claude-code working"));
}
