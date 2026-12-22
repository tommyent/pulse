//! Expected values are worked out from `Sources/Pulse/BreakViews.swift` by hand, on a 1440 by 900 screen, where a
//! hundredth of the width and the sprites' unit are both 14.4 points.

use super::super::tricks::PerchKind;
use super::*;
use std::f64::consts::FRAC_PI_2;

fn play<'a>(agents: &'a [Agent], perches: &'a [Perch]) -> Play<'a> {
    Play {
        size: vec2(1440.0, 900.0),
        agents,
        helpers: 0,
        pet_on_right: true,
        perches,
        still: false,
        dressed: true,
        week: None,
        started: 1_766_400_000.0,
        elapsed: 60.0,
        left: 240.0,
    }
}

fn agent(id: &str, app: App) -> Agent {
    Agent::new(id, app)
}

#[track_caller]
fn near(got: f64, mac: f64) {
    assert!((got - mac).abs() < 1e-3, "{got} is not the Mac's {mac}");
}

#[test]
fn everyone_gets_the_macs_size_and_place() {
    let mut idle = agent("c", App::Claude);
    idle.idle = true;
    let agents = [agent("a", App::Claude), agent("b", App::Codex), idle];
    let actors = play(&agents, &[]).actors(&agents);
    let [pet, crab, codex, sleeper] = &actors[..] else { panic!("{actors:?}") };
    assert_eq!([pet.kind, crab.kind, codex.kind], [ActorKind::Pet, ActorKind::Crab, ActorKind::Codex]);
    for (got, mac) in [
        (pet.home, 1180.8),
        (pet.span, -86.4),
        (pet.width, 100.8),
        (pet.height, 109.2),
        (pet.delay, 4.8),
        (crab.home, 57.6),
        (crab.span, 115.2),
        (crab.width, 80.64),
        (crab.height, 57.12),
        (crab.foot_margin, 1.0 / 17.0),
        (codex.home, 244.8),
        (codex.width, 51.84),
        (codex.height, 56.16),
        (codex.phase, 3.1),
        (sleeper.home, 432.0),
        (sleeper.width, 69.3504),
    ] {
        near(got, mac);
    }
    assert!(sleeper.idle && sleeper.still && !crab.still && !codex.still);
    // the pet alone, without anyone's agents
    assert_eq!(play(&[], &[]).cast().actors.len(), 1);
}

#[test]
fn lanes_close_up_in_a_crowd_and_turn_round_with_the_pet() {
    let p = play(&[], &[]);
    near(p.lane(4, 5), 56.0);
    near(p.lane(5, 6), 64.0);
    near(p.lane(23, 24), 64.0);
    let left = Play { pet_on_right: false, ..play(&[], &[]) };
    near(left.lane(0, 5), 88.0);
    near(left.lane(4, 5), 36.0);
    near(left.actors(&[])[0].home, 259.2);
}

#[test]
fn sprites_grow_with_the_words_and_not_the_screen() {
    for (width, mac) in [(800.0, 10.08), (1440.0, 14.4), (3840.0, 18.72)] {
        near(unit(width), mac);
    }
}

#[test]
fn the_pet_walks_in_and_waves() {
    let at = |elapsed: f64| Play { elapsed, ..play(&[], &[]) };
    let pose = |elapsed: f64| {
        let p = at(elapsed);
        p.poses(&p.actors(&[])).remove(0)
    };
    near(pose(0.0).x, 1497.6);
    near(pose(1.6).x, (1497.6 + 1180.8) / 2.0);
    assert_eq!(pose(1.6).action, Move::Walk { right: false, fast: false });
    assert_eq!(pose(3.3).action, Move::Wave);
    // 10 of the picture's 208 rows are below its feet
    near(pose(3.3).feet, 882.72 - 109.2 * 10.0 / 208.0);
    let still = Play { still: true, elapsed: 1.0, ..play(&[], &[]) };
    let pose = still.poses(&still.actors(&[])).remove(0);
    assert_eq!((pose.action, pose.x), (Move::Stand, 82.0 * 14.4));
}

#[test]
fn each_move_has_its_row_on_the_sheet() {
    let row = |action| pet_state(action, false);
    assert_eq!(row(Move::Sleep), (State::Idle, Some(1), 1.0));
    assert_eq!(row(Move::Ladder), (State::Turn, Some(4), 1.0));
    assert_eq!(row(Move::Walk { right: true, fast: true }), (State::WalkRight, None, 2.0));
    assert_eq!(row(Move::Walk { right: false, fast: false }), (State::WalkLeft, None, 1.0));
    assert_eq!(row(Move::Fly { up: true }), (State::Jump, Some(2), 1.0));
    assert_eq!(row(Move::Type).0, State::Running);
    assert_eq!(row(Move::Spin(0.75)), (State::TurnBack, Some(4), 1.0));
    assert_eq!(pet_state(Move::Stand, true).0, State::Waiting);
    // fast feet are twice as far along
    let fast = Move::Walk { right: true, fast: true };
    assert_eq!(pet_frame(fast, 0.35, false, false), (State::WalkRight, 7));
    assert_eq!(pet_frame(fast, 0.35, false, true), (State::WalkRight, 0));
}

#[test]
fn the_crab_steps_waves_and_climbs() {
    let raise = |action, t| crab(action, t, 0.0, false).raise;
    let step = |action, t| crab(action, t, 0.0, false).step;
    assert_eq!(step(Move::Walk { right: true, fast: false }, 0.4), 3);
    assert_eq!(step(Move::Walk { right: true, fast: true }, 0.4), 2);
    assert_eq!(step(Move::Dance, 0.25), 2);
    assert_eq!(step(Move::Jump(0.5), 9.0), 1);
    assert_eq!((raise(Move::Fly { up: true }, 0.0), raise(Move::Fly { up: false }, 0.0)), ((65, 65), (-15, -15)));
    assert_eq!((raise(Move::Wave, 0.1), raise(Move::Wave, 0.2)), ((0, 65), (0, 48)));
    assert_eq!([0.05, 0.15, 0.25, 0.35].map(|t| raise(Move::Ladder, t)), [(20, 20), (40, 0), (20, 20), (0, 40)]);
    let eyes = |action, beat, blocked| crab(action, 0.0, beat, blocked).eyes;
    assert_eq!(eyes(Move::Stand, 7.5, false), Eyes::Blink);
    assert_eq!(eyes(Move::Stand, 7.7, false), Eyes::Open);
    assert_eq!(eyes(Move::Stand, 7.5, true), Eyes::Open);
    assert_eq!(eyes(Move::Sleep, 7.5, false), Eyes::Sleepy);
}

#[test]
fn a_flyer_puts_its_prop_away() {
    let busy = Outfit { wear: Some(hats::Wear::Shades), ..Outfit::WORKING };
    let mut pose = Pose::at(0.0, 0.0);
    assert_eq!(worn(busy, &pose), busy);
    let flying = Outfit { hat: Some(hats::Hat::Propeller), wear: busy.wear, prop: None };
    pose.propeller = true;
    assert_eq!(worn(busy, &pose), flying);
    let pose = Pose { action: Move::Fly { up: true }, ..Pose::at(0.0, 0.0) };
    assert_eq!(worn(busy, &pose), flying);
}

#[test]
fn a_body_turns_round_its_middle_and_gives_at_its_feet() {
    let body = Body { origin: (100.0, 200.0), size: (40.0, 20.0), squash: 0.0, turn: 0.0 };
    let at = |b: Body, x, y| {
        let p = b.at(x, y);
        (p.x.round(), p.y.round())
    };
    assert_eq!(at(body, 0.0, 0.0), (100.0, 200.0));
    // a quarter turn clockwise: the top left corner comes to the top right
    let turned = Body { turn: FRAC_PI_2, ..body };
    assert_eq!(at(turned, 0.0, 0.0), (130.0, 190.0));
    assert_eq!(at(turned, 20.0, 10.0), (120.0, 210.0));
    let squashed = Body { squash: 0.2, ..body };
    assert_eq!((at(squashed, 0.0, 20.0), at(squashed, 0.0, 0.0)), ((96.0, 220.0), (96.0, 204.0)));
}

#[test]
fn only_what_is_under_the_floor_is_hidden() {
    let actor = &play(&[], &[]).actors(&[agent("a", App::Claude)])[1];
    let mut pose = Pose::at(500.0, 882.72);
    let body = Body::new(actor, &pose, actor.foot_margin);
    let height = 57.12;
    near(body.origin.1, 882.72 + height / 17.0 - height);
    assert_eq!(shown(actor, &pose, actor.foot_margin, &body).bottom(), (body.origin.1 + height) as f32);
    pose.sunk = 20.0;
    let cut = shown(actor, &pose, actor.foot_margin, &body);
    near(cut.bottom().into(), 882.72 + height / 17.0 - height + height * 16.0 / 17.0 - 20.0);
    near(cut.width().into(), 161.28);
}

#[test]
fn a_ladder_is_two_rails_and_rungs_from_the_floor_up() {
    let actors = play(&[], &[]).actors(&[agent("a", App::Claude), agent("b", App::Codex)]);
    let ladder = Area::new(100.0, 600.0, 40.0, 200.0);
    let bars = rungs(&actors[1], ladder);
    near(bars[0].width, 5.04);
    near(bars[1].x, 134.96);
    let pitch = tricks::rung_pitch(&actors[1]);
    near(bars[2].bottom(), 800.0 - pitch / 2.0);
    near(bars[2].y - bars[3].y, pitch);
    assert!(bars.iter().all(|b| b.y >= 600.0 - 1e-9 && b.bottom() <= 800.0 + 1e-9));
    near(rungs(&actors[2], ladder)[0].width, 0.05 * 51.84);
    near(rungs(&actors[2], ladder)[2].height, 0.025 * 56.16);
}

#[test]
fn rings_drift_inside_their_spot() {
    let spot = (300.0, 200.0);
    let reach = 0.15 * 72.0;
    near(drift(spot, 0, 0.0, 72.0).0, 300.0);
    near(drift(spot, 0, 1.0, 72.0).0, 300.0 + reach * 0.34_f64.sin());
    near(drift(spot, 3, 2.0, 72.0).1, 200.0 + reach * (0.23 * 2.0 * 1.3 + 5.1 * 1.7_f64).sin());
    for t in 0..500 {
        let (x, y) = drift(spot, 5, f64::from(t), 72.0);
        assert!((x - 300.0).abs() <= reach && (y - 200.0).abs() <= reach);
    }
}

#[test]
fn the_name_under_the_pointer_says_who_where_and_what() {
    let mut a = agent("x", App::Claude);
    assert_eq!(tip(&a), "claude-code");
    a.label = "Rail".into();
    a.host = "studio".into();
    a.blocked = true;
    a.msg = "Run the tests?".into();
    assert_eq!(tip(&a), "Rail on studio · waiting for you · Run the tests?");
    a.blocked = false;
    a.failed = true;
    assert_eq!(tip(&a), "Rail on studio · failed · Run the tests?");
    a.failed = false;
    (a.idle, a.done) = (true, true);
    assert_eq!(tip(&a), "Rail on studio · finished · Run the tests?");
    a.done = false;
    assert_eq!(tip(&a), "Rail on studio · idle · Run the tests?");
    let tips = [0, 1, 2].map(pet_tip);
    assert_eq!(tips, ["Codex pet", "Codex pet · 1 helper working", "Codex pet · 2 helpers working"]);
}

#[test]
fn no_name_over_a_button_or_words() {
    let perches = [Perch { kind: PerchKind::Text, rect: Area::new(500.0, 300.0, 200.0, 50.0) }];
    let p = play(&[], &perches);
    assert!(over_words(&p, (480.0, 320.0), 72.0));
    assert!(!over_words(&p, (440.0, 320.0), 72.0));
}

/// The Mac's `UInt64(bitPattern: Int64(timeIntervalSinceReferenceDate * 1000))`.
#[test]
fn the_seed_counts_from_2001() {
    assert_eq!(seed(978_307_200.0), 0);
    assert_eq!(seed(1_766_400_000.5), 788_092_800_500);
    assert_eq!(seed(978_307_199.0), (-1000_i64) as u64);
}
