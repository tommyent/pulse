use super::super::pictures::Sheet;
use super::*;
use pulse_core::breaks::scene::PRESETS;

const SCREEN: egui::Vec2 = egui::Vec2::new(1440.0, 900.0);
const GROUND: Color32 = Color32::from_rgb(6, 6, 8);

fn violet() -> Ink {
    Ink::new(PRESETS[2].colors)
}

fn hex(c: Color) -> u32 {
    let c = c.to_rgba8();
    u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b)
}

#[test]
fn a_seed_gives_the_macs_numbers() {
    // seed 337: 337 * 1664525 + 1013904223 = 1574849148 (mod 2^32), and again from there
    let mut random = Random(337);
    assert_eq!(
        random.unit(),
        f64::from(337_u32.wrapping_mul(1_664_525).wrapping_add(1_013_904_223)) / 2.0_f64.powi(32)
    );
    assert_eq!(random.0, 1_574_849_148);
    random.unit();
    assert_eq!(random.0, ((1_574_849_148_u64 * 1_664_525 + 1_013_904_223) % (1 << 32)) as u32);
}

#[test]
fn inks_are_mixed_as_on_the_mac() {
    assert_eq!(mix(0x000000, 0xFFFFFF, 0.5), 0x808080); // 127.5 rounds away from zero
    assert_eq!(mix(0x0B0C12, 0x6E52CF, 0.25), 0x241E41);
    // graphite's glow is too light to read on (luma 124.4 of at most 112), so it is taken down
    assert_eq!(violet().glow, 0x6E52CF);
    assert_eq!(Ink::new(PRESETS[5].colors).glow, 0x707075);
    // violet is hue 253.44°, saturation 0.604, brightness 0.812: 35° on and capped at 0.66 is a magenta
    assert_eq!(hex(violet().shifted(0.0, 0.0, 1.0)), 0x6E52CF);
    let warm = violet().shifted(35.0, 0.14, 0.66).components;
    assert!((warm[0] - 0.5832).abs() < 1e-3 && (warm[1] - 0.2614).abs() < 1e-3 && warm[2] == 0.66, "{warm:?}");
}

#[test]
fn the_ribbon_keeps_its_route() {
    let (a, b) = ribbon_edges(0.0);
    // at the start it heads (265, -69) from (-110, 90), 76 * cos(-0.18) to either side
    let half = 76.0 * 0.18_f64.cos();
    let long = 265.0_f64.hypot(69.0);
    assert!((a.x - (-110.0 - 69.0 / long * half)).abs() < 1e-9 && (a.y - (90.0 - 265.0 / long * half)).abs() < 1e-9);
    assert!(((a.x + b.x) / 2.0 + 110.0).abs() < 1e-9 && ((a.y + b.y) / 2.0 - 90.0).abs() < 1e-9);
    let (a, b) = ribbon_edges(6.0);
    assert!(((a.x + b.x) / 2.0 - 1532.0).abs() < 1e-9);
}

#[test]
fn a_plate_fits_any_screen() {
    for (size, scale) in [(vec2(1920.0, 1080.0), 1.5), (vec2(800.0, 1280.0), 1.0), (vec2(700.0, 200.0), 1.0)] {
        std::thread::scope(|threads| {
            for backdrop in [Backdrop::Eclipse, Backdrop::ThreeFolds, Backdrop::Dusk] {
                threads.spawn(move || {
                    let image = plate(backdrop, violet(), size, scale, GROUND, false);
                    assert_eq!(image.resolution(), [(size.x * scale) as usize, (size.y * scale) as usize]);
                    assert!(image.pixels().iter().all(|p| p.a() == 255), "{backdrop:?} leaves a hole");
                });
            }
        });
    }
}

#[test]
fn glass_lets_the_desktop_through() {
    let veil = Color32::from_black_alpha(166);
    let image = plate(Backdrop::Eclipse, violet(), vec2(64.0, 40.0), 1.0, veil, true);
    // 0.65 of black under 0.76 of colour: 1 - 0.35 * 0.24
    assert!(image.pixels().iter().all(|p| p.a().abs_diff(234) <= 1), "{:?}", image.pixels()[0]);
}

#[test]
fn dusk_fades_with_the_break() {
    let light = |progress| {
        let [sky, ground, _] = dusk(violet(), SCREEN, progress, 0.0, 600.0);
        assert_eq!((sky.rect.bottom(), ground.rect.top(), ground.rect.bottom()), (828.0, 828.0, 900.0));
        assert!(ground.image.pixels().iter().all(|p| p.a() == 255));
        let sum = |image: &ColorImage| image.pixels().iter().map(|p| u64::from(p.b())).sum::<u64>();
        (sum(&sky.image), sum(&ground.image))
    };
    let (full, half, gone) = (light(1.0), light(0.5), light(0.0));
    assert!(full.0 > half.0 && half.0 > gone.0 && full.1 > half.1 && half.1 > gone.1);
}

#[test]
fn the_corona_goes_round_with_the_time_left() {
    let at = |progress| corona(violet(), pos2(720.0, 450.0), 1.0, progress, 0.0);
    let half = at(0.5);
    assert_eq!(half.rect, egui::Rect::from_center_size(pos2(720.0, 450.0), vec2(1280.0, 1280.0)));
    let [w, h] = half.image.resolution();
    // lit clockwise from the top: at half time, right of the disc but not left of it
    let alpha = |x: f64| half.image.pixels()[h / 2 * w + (x * w as f64) as usize].a();
    let out = 440.0 / 1280.0;
    assert!(alpha(0.5 + out) > 60 && alpha(0.5 - out) < 5, "{} {}", alpha(0.5 + out), alpha(0.5 - out));
    assert!(at(0.0).image.pixels().iter().all(|p| p.a() == 0));
}

#[test]
fn the_reflection_repeats_every_sixteen_seconds() {
    let at = |elapsed| reflection(violet(), SCREEN, 1.0, elapsed);
    assert!((at(0.0).rect.width() - 1440.0 * 0.22).abs() < 0.001);
    assert_eq!(at(0.0).rect.top(), 545.0);
    assert_ne!(at(0.0).image, at(4.0).image);
    let (a, b) = (at(0.0).image, at(16.0).image);
    assert!(a.pixels().iter().zip(b.pixels()).all(|(p, q)| p.a().abs_diff(q.a()) <= 1));
}

/// Every background as the break shows it half way, in the folder `PULSE_PICTURES` names.
#[test]
#[ignore = "writes pictures to look at"]
fn pictures() {
    let ink = violet();
    for backdrop in Backdrop::ALL {
        let started = std::time::Instant::now();
        let mut sheet = Sheet::new(plate(backdrop, ink, SCREEN, 1.0, GROUND, false), 1.0);
        eprintln!("{}: {:?}", backdrop.key(), started.elapsed());
        match backdrop {
            Backdrop::Dusk => dusk(ink, SCREEN, 0.6, 0.0, 600.0).iter().for_each(|l| sheet.add(l)),
            Backdrop::Eclipse => {
                sheet.add(&corona(ink, pos2(720.0, 450.0), 1.0, 0.6, 3.0));
                sheet.add(&disc(ink, pos2(720.0, 450.0), 1.0, 1.0));
            }
            Backdrop::AfterTheFerry => sheet.add(&reflection(ink, SCREEN, 1.0, 0.0)),
            _ => {}
        }
        sheet.save(backdrop.key());
    }
}
