//! The Mac's cases for the agents' tricks (`tricks`, `sleepers`, `flights` and the ring spots in
//! `Checks/BreakChecks.swift`), against the same numbers.

use super::*;
use std::collections::HashSet;

const W: f64 = 1440.0;
const FLOOR: f64 = 882.0;
const GROUND: f64 = FLOOR - 10.0 / 208.0 * 108.0;
const SPEED: f64 = 0.08 * W;
const BUTTON: Area = Area::new(640.0, 700.0, 160.0, 52.0);
const ROW: Area = Area::new(600.0, 520.0, 240.0, 60.0);
const FOREVER: f64 = f64::INFINITY;
const KINDS: [ActorKind; 3] = [ActorKind::Pet, ActorKind::Crab, ActorKind::Codex];

fn actor(kind: ActorKind, home: f64) -> Actor {
    Actor {
        kind,
        home,
        span: -86.0,
        width: 100.0,
        height: 108.0,
        foot_margin: 10.0 / 208.0,
        delay: 0.0,
        phase: 0.0,
        still: false,
        idle: false,
    }
}

fn still(kind: ActorKind, home: f64) -> Actor {
    Actor { still: true, ..actor(kind, home) }
}

fn perch(kind: PerchKind, rect: Area) -> Perch {
    Perch { kind, rect }
}

fn both() -> [Perch; 2] {
    [perch(PerchKind::Button, BUTTON), perch(PerchKind::IdeaRow, ROW)]
}

fn stage(perches: &[Perch], seed: u64) -> Stage<'_> {
    Stage { floor: FLOOR, width: W, perches, seed }
}

fn one(a: &Actor, t: f64, perches: &[Perch], seed: u64) -> Pose {
    poses(std::slice::from_ref(a), t, FOREVER, stage(perches, seed)).remove(0)
}

fn way(ground: f64, row: Option<Area>) -> Way<'static> {
    Way { ground, speed: SPEED, button: BUTTON, row, footing: None, clear: &[], screen: FOREVER }
}

/// From `from` up to, not including, `to`.
fn stride(from: f64, to: f64, by: f64) -> impl Iterator<Item = f64> {
    (0..).map(move |i| from + f64::from(i) * by).take_while(move |v| *v < to)
}

fn lowest(values: impl Iterator<Item = f64>) -> f64 {
    values.fold(f64::INFINITY, f64::min)
}

/// The first cycle an actor alone near the button spends on `want`.
fn first(want: Trick, a: &Actor) -> f64 {
    let turn = turns(std::slice::from_ref(a), &both(), 0.28 * W)[0];
    (0..100).find(|&c| trick(a, 0, c, 7, turn, true) == Some(want)).unwrap() as f64
}

#[test]
fn shuffles_as_swift_does() {
    // printed by Swift's own `shuffled(using:)` under the same generator
    let order = |n: usize, seed| shuffled(&(0..n).collect::<Vec<_>>(), seed);
    assert_eq!(order(3, 0), [2, 1, 0]);
    assert_eq!(order(4, 1), [2, 3, 1, 0]);
    assert_eq!(order(10, 7), [3, 1, 9, 7, 6, 4, 0, 5, 8, 2]);
    assert_eq!(order(11, 0x9E37_79B9_7F4A_7C15), [4, 1, 10, 3, 6, 0, 9, 7, 2, 5, 8]);
}

#[test]
fn never_the_same_trick_twice_in_a_row() {
    for kind in KINDS {
        let a = actor(kind, 700.0);
        for seed in 0..20 {
            for list in [a.tricks(), a.flourishes()] {
                let picks: Vec<_> = (0..200).map(|c| pick(list, (seed % 3) as usize, c, seed).unwrap()).collect();
                assert!(picks.windows(2).all(|w| w[0] != w[1]), "{kind:?} {seed}");
                assert_eq!(picks[..list.len()].iter().collect::<HashSet<_>>().len(), list.len());
            }
        }
    }
}

#[test]
fn a_still_actor_stays_home() {
    assert_eq!(one(&still(ActorKind::Crab, 300.0), 50.0, &both(), 1), Pose::at(300.0, GROUND));
    // over a button it still lets clicks through
    let perches = both();
    let low = Stage { floor: 760.0, ..stage(&perches, 1) };
    assert!(poses(&[still(ActorKind::Pet, 720.0)], 9.0, FOREVER, low)[0].over_control);
}

#[test]
fn takes_a_jump_a_ladder_and_a_climb_in_turn() {
    let pet = actor(ActorKind::Pet, 760.0);
    let turn = Some(Turn { button: BUTTON, place: 0, count: 1 });
    for c in 0..6 {
        let got = trick(&pet, 0, c, 7, turn, true);
        if c % 2 == 1 {
            assert!(!got.unwrap().uses_perch());
        } else {
            assert_eq!(got, Some([Trick::Perch, Trick::Ladder, Trick::Climb][c as usize / 2]));
        }
    }
    let run = (landing(760.0, &BUTTON, 100.0) - 760.0).abs() / SPEED;
    let top = one(&pet, first(Trick::Perch, &pet) * 12.0 + run + 0.6 + 1.0, &both(), 7);
    assert!(top.feet == 700.0 && top.over_control && (690.0..=750.0).contains(&top.x), "{top:?}");
    assert!((sprite_rect(&pet, &top).bottom() - (700.0 + 10.0 / 208.0 * 108.0)).abs() < 1e-9);

    // the climb ends up on the idea row; without one that turn is a ladder up the button
    let climb = first(Trick::Climb, &pet) * 12.0 + run + 0.6;
    let side = (ROW.right() + 54.0 - landing(760.0, &BUTTON, 100.0)).abs() / SPEED;
    let high = one(&pet, climb + 0.6 + side + 0.6 + 0.35 + 0.5, &both(), 7);
    assert!(high.feet == 520.0 && high.action == Move::Wave, "{high:?}");
    let no_row = one(&pet, climb + 1.0, &both()[..1], 7);
    assert!(no_row.action == Move::Ladder && no_row.ladder.is_some(), "{no_row:?}");
}

#[test]
fn out_of_reach_it_only_strolls() {
    let far = actor(ActorKind::Pet, 100.0);
    assert!(stride(0.0, 600.0, 0.25).all(|t| !one(&far, t, &both(), 7).over_control));
}

#[test]
fn takes_turns_on_a_button() {
    let line = turns(
        &[actor(ActorKind::Crab, 690.0), actor(ActorKind::Crab, 740.0), still(ActorKind::Crab, 720.0)],
        &both(),
        0.28 * W,
    );
    let at = |place, count| Some(Turn { button: BUTTON, place, count });
    assert_eq!(line, [at(1, 2), at(0, 2), None]);

    let crowd: Vec<Actor> =
        (0..5).map(f64::from).map(|i| Actor { phase: i * 3.1, ..actor(ActorKind::Crab, 560.0 + i * 70.0) }).collect();
    let mut went_up = HashSet::new();
    for t in stride(0.0, 400.0, 0.1) {
        let all = poses(&crowd, t, FOREVER, stage(&both()[..1], 3));
        let up: Vec<usize> =
            (0..5).filter(|&i| all[i].feet == 700.0 && (all[i].x - BUTTON.mid_x()).abs() < 80.0).collect();
        assert!(up.len() <= 1, "{t}: {up:?} on the button at once");
        went_up.extend(up);
    }
    assert_eq!(went_up.len(), 5);

    // each walker lines up at its nearest button
    let pause = Area::new(820.0, 700.0, 120.0, 52.0);
    let two = [perch(PerchKind::Button, BUTTON), perch(PerchKind::Button, pause)];
    let pair = turns(&[actor(ActorKind::Crab, 700.0), actor(ActorKind::Pet, 1100.0)], &two, 0.28 * W);
    assert_eq!(pair, [at(0, 1), Some(Turn { button: pause, place: 0, count: 1 })]);
}

#[test]
fn stands_only_clear_of_the_words() {
    // a button too close under the idea is nobody's
    let cramped = [both()[0], perch(PerchKind::IdeaRow, Area::new(600.0, 610.0, 240.0, 24.0))];
    let crab = [actor(ActorKind::Crab, 720.0)];
    assert_eq!(turns(&crab, &cramped, 0.28 * W), [None]);
    assert!(turns(&crab, &cramped[..1], 0.28 * W)[0].is_some());

    let pet = actor(ActorKind::Pet, 760.0);
    let reroll = Area::new(600.0, 640.0, 60.0, 20.0);
    assert_eq!(footing(&BUTTON, &pet, &[reroll], 700.0), Some(710.0..=750.0));
    assert_eq!(footing(&BUTTON, &pet, &[], 700.0), Some(690.0..=750.0));
    assert_eq!(footing(&BUTTON, &pet, &[Area::new(600.0, 200.0, 400.0, 20.0)], 700.0), Some(690.0..=750.0));
    let some = Way { footing: Some(710.0..=750.0), ..way(FLOOR, None) };
    for k in stride(0.0, 12.0, 0.05) {
        let p = perch_pose(&pet, k, &some);
        if p.feet == 700.0 {
            assert!((710.0..=750.0).contains(&p.x) && !sprite_rect(&pet, &p).intersects(&reroll), "{k} {p:?}");
        }
    }
    let split = [both()[0], perch(PerchKind::Text, reroll)];
    assert!(one(&pet, first(Trick::Perch, &pet) * 12.0 + 1.5, &split, 7).over_control);
}

#[test]
fn jumps_land_where_they_should() {
    assert_eq!(arc(882.0, 700.0, 0.0, 80.0), 882.0);
    assert_eq!(arc(882.0, 700.0, 1.0, 80.0), 700.0);
    let apex = (882.0 - 700.0) / 4.0 + 0.08 * 108.0;
    let top = lowest(stride(0.0, 1.005, 0.01).map(|q| arc(882.0, 700.0, q, apex)));
    assert!(top < 700.0 && top > 696.0, "{top}");
    let pet = actor(ActorKind::Pet, 760.0);
    assert!(stride(0.0, 0.6 + 10.0 / SPEED, 0.01).all(|k| perch_pose(&pet, k, &way(FLOOR, None)).feet > 696.0));
    assert_eq!(landing(500.0, &BUTTON, 100.0), 690.0);
    assert_eq!(landing(900.0, &BUTTON, 100.0), 750.0);
    assert_eq!(landing(500.0, &Area::new(0.0, 0.0, 60.0, 10.0), 100.0), 30.0);
}

#[test]
fn a_climb_never_passes_through_the_words() {
    let pet = actor(ActorKind::Pet, 760.0);
    let run = 10.0 / SPEED;
    for k in stride(run + 0.6, 12.0, 0.02) {
        let r = sprite_rect(&pet, &perch_pose(&pet, k, &way(GROUND, Some(ROW))));
        if r.intersects(&ROW) {
            let deep = r.bottom().min(ROW.bottom()) - r.y.max(ROW.y);
            assert!(deep <= 10.0 / 208.0 * 108.0 + 0.01, "{k}: {deep}");
        }
    }
    // no room beside the idea, or words on the way there: a plain perch
    let narrow_row = [Area::new(54.0, 520.0, 532.0, 30.0)];
    let narrow = Way {
        ground: FLOOR,
        speed: 0.08 * 640.0,
        button: Area::new(420.0, 700.0, 160.0, 52.0),
        row: Some(narrow_row[0]),
        footing: None,
        clear: &narrow_row,
        screen: 640.0,
    };
    let squeezed = actor(ActorKind::Pet, 560.0);
    assert!(stride(0.0, 12.0, 0.02).all(|k| perch_pose(&squeezed, k, &narrow).feet != 520.0));
    let words = [Area::new(820.0, 640.0, 80.0, 20.0)];
    let blocked = Way { clear: &words, screen: W, ..way(FLOOR, Some(ROW)) };
    assert_eq!(perch_pose(&pet, 5.0, &blocked), perch_pose(&pet, 5.0, &way(FLOOR, None)));
}

#[test]
fn a_perch_fits_its_cycle() {
    let farthest = actor(ActorKind::Pet, BUTTON.mid_x() + 0.28 * W);
    let home = |row| {
        let p = perch_pose(&farthest, 11.99, &way(FLOOR, Some(row)));
        assert!(p.x == farthest.home && p.feet == FLOOR, "{p:?}");
    };
    home(ROW);
    // an idea far off to the side: the climb wouldn't fit, so it's a plain perch, home on time
    let wide = Area::new(0.0, 520.0, 100.0, 60.0);
    home(wide);
    assert_eq!(perch_pose(&farthest, 6.0, &way(FLOOR, Some(wide))), perch_pose(&farthest, 6.0, &way(FLOOR, None)));
}

#[test]
fn stays_on_screen() {
    for home in [40.0, 1400.0] {
        for kind in KINDS {
            let a = Actor { span: if home < 700.0 { -86.0 } else { 86.0 }, ..actor(kind, home) };
            for t in stride(0.0, 240.0, 0.1) {
                let x = one(&a, t, &both(), 3).x;
                assert!((50.0..=W - 50.0).contains(&x), "{kind:?} {home} {t}: {x}");
            }
        }
    }
    // a flip at the edge keeps its turned box on screen
    let edge = Actor { span: 30.0, ..actor(ActorKind::Crab, 1400.0) };
    for t in stride(0.0, 600.0, 0.05) {
        let p = one(&edge, t, &[], 9);
        let half = (edge.width * p.turn.cos().abs() + edge.height * p.turn.sin().abs()) / 2.0;
        assert!(p.x + half <= W + 0.001 && p.x - half >= -0.001, "{t} {p:?}");
    }
}

#[test]
fn peeks_and_leapfrogs() {
    let crab = actor(ActorKind::Crab, 300.0);
    let cycle = |want| (0..100).find(|&c| pick(crab.tricks(), 0, c, 5) == Some(want)).unwrap() as f64 * 12.0 + 3.0;
    let at = |j: f64| one(&crab, cycle(Trick::Peek) + j, &[], 5);
    assert!(at(1.0).sunk > 100.0 && at(1.0).feet > at(0.0).feet && at(1.9).sunk == 0.0 && at(0.0).sunk == 0.0);

    let pair = [crab.clone(), still(ActorKind::Crab, 300.0 - 86.0 + 190.0)];
    let frog = |j: f64| poses(&pair, cycle(Trick::Leapfrog) + j, FOREVER, stage(&[], 5)).remove(0);
    let (mid, over) = (frog(0.45), frog(0.95));
    assert!(matches!(mid.action, Move::Jump(_)) && mid.feet < FLOOR - 108.0 && over.x > pair[1].home, "{mid:?}");
    let alone = one(&crab, cycle(Trick::Leapfrog) + 0.95, &[], 5);
    assert!(alone.action == Move::Stand && alone.x == 300.0 - 86.0);
}

#[test]
fn bounces_give_only_at_the_floor() {
    let a = actor(ActorKind::Crab, 300.0);
    let bouncing = |k| stroll_pose(&a, k, GROUND, Some(Trick::Bounce), None, None);
    let hops: Vec<Pose> = stride(0.0, 3.0, 0.01).map(bouncing).collect();
    assert!(hops.iter().all(|p| p.squash == 0.0 || p.feet > GROUND - 0.25 * 108.0));
    assert!((lowest(hops.iter().map(|p| p.feet)) - (GROUND - 54.0)).abs() < 1.0);
    let spot: Vec<Pose> = stride(3.0, 4.995, 0.01).map(bouncing).collect();
    assert!(spot.iter().all(|p| p.x == 214.0));
    assert!(lowest(spot.iter().map(|p| p.feet)) < GROUND - 0.85 * 108.0);
}

#[test]
fn climbs_a_ladder_and_takes_it_away() {
    let climber = actor(ActorKind::Codex, 560.0);
    let foot = BUTTON.x + 0.3 * BUTTON.height;
    let (mut on_top, mut ladder_up) = (false, false);
    for k in stride(0.0, 12.0, 0.02) {
        let p = ladder_pose(&climber, k, &way(GROUND, None));
        if let Some(l) = p.ladder {
            ladder_up = true;
            assert!((l.bottom() - GROUND).abs() < 0.001 && l.y >= 699.999 && (l.mid_x() - foot).abs() < 0.001);
        } else {
            assert_eq!(p.feet, GROUND, "off the ground with no ladder: {k}");
        }
        on_top |= p.feet == 700.0;
        assert!(p.feet >= 699.999 && p.feet <= GROUND + 0.001);
    }
    assert!(on_top && ladder_up);
    assert_eq!(ladder_pose(&climber, 11.99, &way(GROUND, None)), Pose::at(560.0, GROUND));
    let words = [Area::new(600.0, 640.0, 80.0, 20.0)];
    let blocked = Way { clear: &words, ..way(GROUND, None) };
    assert_eq!(ladder_pose(&climber, 3.0, &blocked), perch_pose(&climber, 3.0, &way(GROUND, None)));
}

#[test]
fn sleepers_wake_as_the_break_ends() {
    assert_eq!((CYCLE, TURN, WAKE, SWAY, FLOAT_DRIFT), (12.0, 24.0, 4.0, 0.08, 0.15), "the Mac's");
    let sleeper = Actor { idle: true, ..still(ActorKind::Codex, 300.0) };
    let drop = 16.0 / 208.0 * 108.0;
    let pose = |t, left| poses(std::slice::from_ref(&sleeper), t, left, stage(&[], 1)).remove(0);
    let asleep = pose(20.0, 100.0);
    assert!(asleep.action == Move::Sleep && asleep.sunk == drop && asleep.feet == GROUND + drop && asleep.x == 300.0);
    let breaths: HashSet<u64> = stride(0.0, 4.1, 0.5).map(|t| pose(t, 100.0).squash.to_bits()).collect();
    assert!(breaths.len() > 4);
    let seated = pose(20.0, WAKE - 0.3);
    assert_eq!(seated.action, Move::Sit);
    let rising: Vec<Pose> = (0..10).map(|i| pose(20.0, WAKE - 0.75 - f64::from(i) * 0.1)).collect();
    assert!(rising.windows(2).all(|w| w[0].sunk >= w[1].sunk));
    assert!(rising[0].sunk > 0.0 && rising[9].sunk < drop);
    let solid = |p: &Pose| sleeper_opacity(&sleeper, p);
    assert!(solid(&asleep) == 0.45 && solid(&seated) == 0.45);
    assert!(rising.windows(2).all(|w| solid(&w[0]) <= solid(&w[1])));
    assert!((solid(&pose(20.0, 0.0)) - 1.0).abs() < 1e-9);
    assert_eq!(pose(20.0, 1.0), Pose::at(300.0, GROUND));
    assert_eq!(pose(20.0, 0.0), Pose::at(300.0, GROUND));
    let crab = Actor { idle: true, ..still(ActorKind::Crab, 300.0) };
    assert_eq!(one(&crab, 5.0, &[], 1).sunk, 2.921 / 17.0 * 108.0);

    let standing = pose(20.0, 0.0);
    let top = head_top(&sleeper, &standing);
    assert!((top - (sprite_rect(&sleeper, &standing).y + 30.0 / 208.0 * 108.0)).abs() < 0.001);
    assert!((head_top(&sleeper, &asleep) - (top + drop)).abs() < 0.03 * 108.0);

    // three Zs a sleeper, clear of the hat's room and of controls above, staggered, gone once it's awake
    let above = [Area::new(250.0, 700.0, 200.0, 40.0)];
    for t in stride(0.0, 12.0, 0.05) {
        let p = pose(t, 100.0);
        let zs = snores(&sleeper, &p, 2, t, &above);
        assert_eq!(zs.len(), 3);
        for z in zs {
            let b = Area::around((z.x, z.y), 0.4 * z.size);
            assert!(!b.intersects(&hat_room(&sleeper, &p)) && b.y >= above[0].bottom() + 3.0, "{t} {z:?}");
            assert!((0.0..=0.8).contains(&z.opacity), "{t} {z:?}");
        }
    }
    assert_ne!(snores(&sleeper, &asleep, 0, 3.0, &[]), snores(&sleeper, &asleep, 1, 3.0, &[]));
    assert!(snores(&sleeper, &pose(20.0, 1.0), 0, 20.0, &[]).is_empty());
}

#[test]
fn flies_to_the_top_and_home() {
    let go = |a: &Actor, k, ground, trick| stroll_pose(a, k, ground, Some(trick), None, None);
    for home in [120.0, 1320.0] {
        for kind in KINDS {
            let a = Actor { span: if home < 700.0 { 86.0 } else { -86.0 }, ..actor(kind, home) };
            let lift = flight_lift(&a, GROUND).unwrap();
            assert!(GROUND - lift < 0.2 * FLOOR, "{kind:?} {lift}");
            for trick in [Trick::Fly, Trick::Helicopter, Trick::Rappel] {
                let (mut beats, mut high) = (HashSet::new(), GROUND);
                let (mut spun, mut roped) = (false, false);
                for k in stride(0.0, 8.0, 0.02) {
                    let p = go(&a, k, GROUND, trick);
                    let r = sprite_rect(&a, &p);
                    let inside = r.y - hat_height(&a) >= -0.001 && r.x >= 0.0 && r.right() <= W;
                    assert!(inside && p.feet <= GROUND + 0.001, "{trick:?} {kind:?} {k} {p:?}");
                    if let Move::Fly { up } = p.action {
                        beats.insert(up);
                    }
                    high = high.min(p.feet);
                    spun |= p.propeller;
                    if let Some(top) = p.rope.first() {
                        roped = true;
                        assert!(top.1 == 0.0 && p.rope.iter().all(|q| q.1 <= GROUND + 0.001), "{k}");
                    }
                }
                assert!(high < GROUND - 0.9 * lift, "{trick:?} {kind:?} {high}");
                assert_eq!((spun, roped), (trick == Trick::Helicopter, trick == Trick::Rappel));
                assert!(trick == Trick::Rappel || beats.len() == 2);
                assert!((go(&a, 7.99, GROUND, trick).x - home).abs() < 2.0);
                assert_eq!(go(&a, 8.0, GROUND, trick), Pose::at(home, GROUND));
            }
        }
    }
    let down = |kind| {
        let a = actor(kind, 300.0);
        stride(3.0, 6.8, 0.02).map(move |k| go(&a, k, GROUND, Trick::Helicopter)).collect::<Vec<_>>()
    };
    assert!(down(ActorKind::Codex).iter().any(|p| matches!(p.action, Move::Spin(_))));
    assert!(down(ActorKind::Crab).iter().any(|p| p.turn != 0.0));

    // too short a screen to fly: a flutter on the spot
    let low = actor(ActorKind::Codex, 760.0);
    assert_eq!(flight_lift(&low, 150.0), None);
    let flutter: Vec<Pose> = stride(3.0, 4.99, 0.02).map(|k| go(&low, k, 150.0, Trick::Fly)).collect();
    assert!(flutter.iter().any(|p| matches!(p.action, Move::Fly { .. })) && flutter.iter().all(|p| p.x == 674.0));
    assert!(lowest(flutter.iter().map(|p| p.feet)) < 150.0 - 0.85 * 108.0);
    assert_eq!(go(&low, 1.0, 150.0, Trick::Fly).action, Move::Walk { right: false, fast: false });
}

/// Poses worked out by hand from the Mac's formulas, away from the round moments the cases above look at.
#[test]
fn poses_between_the_marks() {
    let a = actor(ActorKind::Codex, 1000.0);
    let near = |got: f64, want: f64| assert!((got - want).abs() < 1e-3, "{got} is not {want}");
    // a flight's climb out at k = 1.7: q = 0.5, so half the span and three quarters of the way to the hover
    let lift = flight_lift(&a, GROUND).unwrap();
    near(lift, 882.0 - 5.192_308 - (102.807_692 + 32.4 + 6.0) - 8.64);
    let p = flight_pose(&a, 1.7, GROUND, lift);
    near(p.x, 957.0);
    near(p.feet, GROUND + (8.64 * (2.72 * PI).sin() - lift) * 0.75);
    // a rappel's second bound at its widest: q = 0.5, a third and a quarter of a third down
    let p = rappel_pose(&a, 1.0 + 0.35 + 2.65 + 0.5 + 1.25, GROUND, lift);
    near(p.x, 1000.0 - 86.0 - 50.0);
    near(p.feet, GROUND - lift + lift * 1.25 / 3.0);
    near(p.turn, 0.25);
    // a flip half way: upside down, at its highest
    let p = slot_pose(&a, 0.75, 914.0, false, GROUND, Some(Trick::Flip), None);
    near(p.turn, PI);
    near(p.feet, GROUND - 2.4 * 108.0);
    // a helicopter half way up, and a quarter of the way down at its widest sway
    let p = helicopter_pose(&a, 1.5, GROUND, lift);
    near(p.x, 957.0);
    near(p.feet, GROUND - 0.75 * lift);
    let p = helicopter_pose(&a, 3.95, GROUND, lift);
    near(p.x, 914.0 - 12.0);
    near(p.feet, GROUND - 0.75 * lift);
}

/// The two seconds at the far end, 43 points either way for a walk of 86, by the Mac's formulas.
#[test]
fn tricks_on_the_spot() {
    let a = actor(ActorKind::Codex, 1000.0);
    let at = |trick, j| slot_pose(&a, j, 914.0, false, GROUND, Some(trick), None);
    let near = |got: f64, want: f64| assert!((got - want).abs() < 1e-3, "{got} is not {want}");
    near(at(Trick::Hop, 0.9).feet, GROUND - 1.4 * 108.0);
    // sin 36° out, going right, and back at the same place 0.3 s later
    for (j, right) in [(0.1, true), (0.4, false)] {
        let p = at(Trick::Scuttle, j);
        near(p.x, 914.0 + 43.0 * 0.587_785);
        assert_eq!(p.action, Move::Walk { right, fast: true });
    }
    // half of the 43 points further out, facing home: slowly there, quickly back
    for (j, fast) in [(0.7, false), (1.6, true)] {
        let p = at(Trick::Moonwalk, j);
        near(p.x, 914.0 - 21.5);
        assert_eq!(p.action, Move::Walk { right: true, fast });
    }
    let Move::Spin(turned) = at(Trick::Spin, 0.86).action else { panic!("it doesn't spin") };
    near(turned, 0.5);
    let doing = |trick, times: [f64; 4]| times.map(|j| at(trick, j).action);
    use Move::{Dance, Dizzy, Stand, Type, Wave};
    assert_eq!(doing(Trick::Spin, [0.29, 1.43, 1.9, 0.0]), [Stand; 4]);
    assert_eq!(doing(Trick::Dance, [0.0, 0.5, 1.0, 1.99]), [Dance; 4]);
    assert_eq!(doing(Trick::Type, [0.09, 0.11, 1.89, 1.91]), [Stand, Type, Type, Stand]);
    assert_eq!(doing(Trick::Wave, [0.19, 0.21, 1.79, 1.81]), [Stand, Wave, Wave, Stand]);
    assert_eq!(doing(Trick::Oops, [0.1, 1.31, 1.6, 1.99]), [Stand, Dizzy, Dizzy, Dizzy]);
}

#[test]
fn rings_float_clear_of_the_words() {
    for (w, h, s) in [
        (1024.0, 640.0, 0.711),
        (1440.0, 900.0, 1.0),
        (2560.0, 1080.0, 1.3),
        (3440.0, 1440.0, 1.3),
        (1280.0, 1600.0, 0.889),
    ] {
        let d = 5.0 * 14.4 * s;
        let floor_top = h - 1.2 * w / 100.0 - 8.0 * 14.4 * s;
        let words = [
            Area::new(w / 2.0 - 380.0 * s, h * 0.55, 760.0 * s, 30.0 * s),
            Area::new(w / 2.0 - 260.0 * s, h * 0.75, 520.0 * s, 52.0 * s),
            Area::new(w / 2.0 - 250.0 * s, h * 0.15, 500.0 * s, 200.0 * s),
        ];
        let spots = float_spots(w, d, &words, floor_top);
        assert!(!spots.is_empty(), "{w}x{h}");
        for (i, p) in spots.iter().enumerate() {
            let b = Area::around(*p, d / 2.0 + FLOAT_DRIFT * d + 0.18 * d);
            assert!(b.x >= 0.0 && b.right() <= w && b.y >= 0.0 && b.bottom() <= floor_top, "{w}x{h} {p:?}");
            assert!(!words.iter().any(|o| o.intersects(&b)), "{w}x{h} {p:?}");
            for q in &spots[i + 1..] {
                assert!((p.0 - q.0).hypot(p.1 - q.1) >= d * (1.0 + 2.0 * FLOAT_DRIFT) - 0.001);
            }
        }
    }
    assert!(float_spots(1440.0, 72.0, &[], 100.0).is_empty()); // a 250-point-tall screen
    let wide = float_spots(1440.0, 72.0, &[], 800.0);
    assert!(wide[0].0 < 200.0 && wide[1].0 > 1240.0 && wide[2].1 < wide[0].1); // a side, the other, then the top
}
