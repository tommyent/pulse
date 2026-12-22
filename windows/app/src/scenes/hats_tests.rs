//! The Mac's cases for the hats (`Checks/BreakHatChecks.swift`), and its numbers for where they go.

use super::*;
use std::collections::HashSet;

const HATS: [Hat; 13] = [
    Hat::Nightcap,
    Hat::Hard,
    Hat::Party,
    Hat::Propeller,
    Hat::Beret,
    Hat::Top,
    Hat::Cowboy,
    Hat::Chef,
    Hat::Headphones,
    Hat::Crown,
    Hat::Witch,
    Hat::Pilgrim,
    Hat::Santa,
];
const WEARS: [Wear; 3] = [Wear::Shades, Wear::Laptop, Wear::Ghost];
const PROPS: [Prop; 3] = [Prop::Wrench, Prop::Wand, Prop::Phone];

fn prop(prop: Prop) -> Outfit {
    Outfit { prop: Some(prop), ..Outfit::default() }
}

fn everything() -> Vec<Outfit> {
    HATS.map(hat).into_iter().chain(WEARS.map(wear)).chain(PROPS.map(prop)).collect()
}

fn week(year: i64, month: u32, day: u32) -> Option<Week> {
    let midnight = pulse_core::time::parse_iso8601(&format!("{year}-{month:02}-{day:02}T12:00:00Z")).unwrap();
    Week::on(&Civil::at(midnight, 0), None)
}

#[test]
fn the_weeks_the_floor_dresses_up() {
    let (halloween, thanksgiving, december) = (Some(Week::Halloween), Some(Week::Thanksgiving), Some(Week::December));
    for (year, month, day, want) in [
        (2026, 10, 24, None),
        (2026, 10, 25, halloween),
        (2026, 10, 31, halloween),
        (2026, 11, 1, None),
        // Thanksgiving 2026 is November 26, 2027 is November 25: Monday to Sunday around it
        (2026, 11, 22, None),
        (2026, 11, 23, thanksgiving),
        (2026, 11, 29, thanksgiving),
        (2026, 11, 30, None),
        (2027, 11, 21, None),
        (2027, 11, 22, thanksgiving),
        (2027, 11, 28, thanksgiving),
        (2026, 12, 1, december),
        (2026, 12, 31, december),
        (2027, 1, 1, None),
    ] {
        assert_eq!(week(year, month, day), want, "{year}-{month}-{day}");
    }
    let may = Civil { year: 2026, month: 5, day: 5, weekday: 2, hour: 12, minute: 0, second: 0 };
    assert_eq!(Week::on(&may, Some("halloween")), halloween);
    assert_eq!(Week::on(&may, Some("christmas")), december);
    assert_eq!(Week::on(&may, Some("nope")), None);
}

#[test]
fn everyone_keeps_a_look_for_the_break() {
    assert_eq!(Outfit::pick(true, false, 5, None, 1), Outfit::ASLEEP);
    assert_eq!(Outfit::pick(true, true, 5, None, 1), Outfit::FINISHED);
    assert_eq!(roll("", 0), 0xCBF2_9CE4_8422_2325);
    assert_eq!(roll("a", 0), 0xAF63_DC4C_8601_EC8C); // FNV-1a's published value
    assert_eq!(roll("a", 7), 0xAF63_DC4C_8601_EC8C ^ 7);

    let dressed = |crowd, week| -> Vec<Outfit> {
        (0..2000)
            .map(|i| Outfit::pick(false, false, crowd, week, roll(&format!("a{i}"), 3)))
            .filter(|o| *o != Outfit::WORKING)
            .collect()
    };
    let (alone, crowd) = (dressed(1, None), dressed(21, None));
    assert!(alone.len().abs_diff(600) < 90 && crowd.len().abs_diff(1400) < 90, "{} {}", alone.len(), crowd.len());
    let looks = |week| Outfit::dress_up(week).into_iter().collect::<HashSet<_>>();
    assert_eq!(crowd.into_iter().collect::<HashSet<_>>(), looks(None)); // every look turns up
    for week in [Week::Halloween, Week::Thanksgiving, Week::December].map(Some) {
        assert_eq!(dressed(10, week).into_iter().collect::<HashSet<_>>(), looks(week));
    }
    assert_eq!(Outfit::pet(None), hat(Hat::Crown));
    assert_eq!(Outfit::pet(Some(Week::Halloween)), Outfit { prop: Some(Prop::Wand), ..hat(Hat::Witch) });
}

#[test]
fn every_piece_has_art() {
    let pieces = HATS.map(Piece::Hat).into_iter().chain(WEARS.map(Piece::Wear)).chain(PROPS.map(Piece::Prop));
    for piece in pieces {
        let art = art(piece);
        let letters: HashSet<u8> = art.rows.iter().flat_map(|r| r.bytes()).filter(|b| *b != b'.').collect();
        assert_eq!(letters, art.colors.iter().map(|c| c.0).collect(), "{piece:?}");
        assert!(art.rows.iter().all(|r| r.len() == art.rows[0].len()), "{piece:?}");
    }
    for outfit in everything() {
        let image = pet_image(outfit);
        assert_eq!(image.resolution(), [272, 328]);
        assert!(image.pixels().iter().filter(|p| p.a() == 255).count() > 100, "{outfit:?}");
        // hard edges only, like the sprite's
        assert!(image.pixels().iter().all(|p| matches!(p.a(), 0 | 255)), "{outfit:?}");
    }
}

#[test]
fn dark_pieces_get_a_light_edge() {
    let hat = crab_image(Piece::Hat(Hat::Top));
    assert_eq!(hat.resolution(), [16, 9]);
    let at = |x: usize, y: usize| hat.pixels()[y * 16 + x];
    assert_eq!(at(4, 1), Color32::from_rgb(0x24, 0x22, 0x2E));
    assert_eq!(at(3, 1), Color32::from_white_alpha(71)); // 0.28 of white
    assert_eq!(at(3, 6), Color32::from_white_alpha(123)); // beside the tube and above the brim
    assert_eq!(at(4, 8), Color32::TRANSPARENT); // none under the brim
    assert_eq!(crab_image(Piece::Hat(Hat::Chef)).pixels()[0], Color32::TRANSPARENT);
}

#[test]
fn the_crab_wears_them_in_the_right_place() {
    let near = |got: Rect, want: [f64; 4]| {
        let got = [got.left(), got.top(), got.width(), got.height()].map(f64::from);
        assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-4), "{got:?} is not {want:?}");
    };
    // on a crab 48 wide a grid unit is 2 points, a hat's pixel 2.1
    let worn = on_crab(Outfit::WORKING, 48.0, 1.0, (22.5, 7.5));
    assert_eq!((worn[0].0, worn[1].0), (Piece::Hat(Hat::Hard), Piece::Prop(Prop::Wrench)));
    near(worn[0].1, [24.0 - 16.0 * 2.1 / 2.0, 2.0 - 7.0 * 2.1, 16.0 * 2.1, 9.0 * 2.1]);
    near(worn[1].1, [(22.5 - 2.5) * 2.0, (7.5 - 6.5) * 2.0, 10.0, 16.0]);
    // crouched 2.921 down, everything goes with the body
    let low = on_crab(Outfit { wear: Some(Wear::Laptop), ..hat(Hat::Headphones) }, 48.0, 3.921, (22.5, 7.5));
    near(low[0].1, [10.0, (6.0 + 2.921) * 2.0, 28.0, 18.0]);
    near(low[1].1, [24.0 - 16.0 * 2.625 / 2.0, 3.921 * 2.0 - 3.5 * 2.625, 16.0 * 2.625, 9.0 * 2.625]);
}

#[test]
fn the_pets_hat_follows_its_head() {
    assert_eq!(on_pet(192.0, (0.0, 0.0)), Rect::from_min_max(pos2(-40.0, -120.0), pos2(232.0, 208.0)));
    assert_eq!(on_pet(96.0, (4.0, -10.0)).min, pos2(-18.0, -65.0));
    // measured on the Mac's own drawing: the wrench's jaw is open, the shades' lenses are holes
    let solid = |outfit, x: usize, y: usize| pet_image(outfit).pixels()[(y + 120) * 272 + x + 40].a() == 255;
    assert!(!solid(prop(Prop::Wrench), 174, 110) && solid(prop(Prop::Wrench), 174, 125));
    assert!(!solid(wear(Wear::Shades), 80, 100) && solid(wear(Wear::Shades), 97, 100));
}

/// Every piece on the pet and on the crab's grid, in the folder `PULSE_PICTURES` names.
#[test]
#[ignore = "writes pictures to look at"]
fn pictures() {
    use super::super::backdrops::Layer;
    use super::super::pictures::Sheet;
    let mut sheet = Sheet::new(ColorImage::filled([1520, 760], Color32::from_rgb(22, 20, 32)), 1.0);
    let cell = |i: usize| vec2((i % 10) as f32 * 152.0, (i / 10) as f32 * 190.0);
    for (i, outfit) in everything().into_iter().enumerate() {
        let rect = on_pet(96.0, (0.0, 0.0)).translate(vec2(28.0, 64.0) + cell(i));
        sheet.add(&Layer { rect, image: pet_image(outfit) });
        for (piece, rect) in on_crab(outfit, 96.0, 1.0, (22.5, 7.5)) {
            sheet.add(&Layer { rect: rect.translate(vec2(28.0, 70.0) + cell(i + 20)), image: crab_image(piece) });
        }
    }
    sheet.save("hats");
}
