//! The break screen's small drawings, as pictures to tint and stretch: the Claude crab and the symbols beside words.

use super::raster::{Pen, circle, lines, polygon, rect, rgb, white};
use eframe::egui::ColorImage;
use vello_cpu::kurbo::{Affine, Arc, BezPath, Cap, Point, RoundedRect, Shape, Vec2};

/// How the crab holds itself in one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Crab {
    /// 0 and 2 stand; 1 and 3 lift a pair of legs.
    pub step: usize,
    pub eyes: Eyes,
    /// How far the left and the right arm are lifted, in tenths of the grid's units: flapping, waving, climbing.
    pub raise: (i8, i8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Eyes {
    #[default]
    Open,
    Blink,
    Sleepy,
}

pub const CRAB: u32 = 0xD97757;
/// The crab's grid, and the room around it for a raised claw.
pub const GRID: (f64, f64) = (24.0, 17.0);
pub const ROOM: f64 = 1.0;

impl Crab {
    /// How far the body has dropped in this frame (negative is up), and how far the arms swing.
    pub fn sway(step: usize) -> (f64, f64) {
        let bob = if step % 2 == 1 { -0.5 } else { 0.0 };
        let arm = [0.0, -0.6, 0.0, 0.6][step % 4];
        (bob, arm)
    }

    /// The Claude mark as rectangles (x, y, width, height), its last two the eyes, cut out of the body.
    pub fn rects(self) -> [[f64; 4]; 9] {
        let lift = [[0.0; 4], [1.3, 0.0, 1.3, 0.0], [0.0; 4], [0.0, 1.3, 0.0, 1.3]][self.step % 4];
        let (bob, arm) = Self::sway(self.step);
        let raise = [self.raise.0, self.raise.1].map(|r| f64::from(r) / 10.0);
        let (eye, drop) = match self.eyes {
            Eyes::Open => (2.847, 0.0),
            Eyes::Blink => (0.5, 1.8),
            Eyes::Sleepy => (0.9, 1.9),
        };
        let leg = |x: f64, i: usize| [x, 13.079 + bob, 1.513, 2.921 - lift[i]];
        // the mark's own grid starts 4 units lower
        [
            [3.0, 1.0 + bob, 18.0, 12.079],
            [0.0, 6.95 + bob + arm - raise[0], 3.0, 3.1],
            [21.0, 6.95 + bob - arm - raise[1], 3.0, 3.1],
            leg(4.487, 0),
            leg(7.488, 1),
            leg(15.0, 2),
            leg(18.0, 3),
            [6.0, 4.102 + bob + drop, 1.488, eye],
            [16.51, 4.102 + bob + drop, 1.49, eye],
        ]
    }

    /// `ROOM` units wider than the grid on every side, `unit` pixels to a unit.
    pub fn image(self, unit: usize) -> ColorImage {
        let side = |units: f64| ((units + 2.0 * ROOM) * unit as f64) as usize;
        let mut pen = Pen::new(side(GRID.0), side(GRID.1));
        let mut path = BezPath::new();
        for [x, y, w, h] in self.rects() {
            path.extend(rect(x, y, w, h).path_elements(0.1));
        }
        pen.fill_even_odd(Affine::scale(unit as f64) * Affine::translate((ROOM, ROOM)), &path, rgb(CRAB));
        pen.finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Symbol {
    Sparkle,
    Reroll,
    Dice,
    Pause,
    Play,
    Alert,
    /// A sleeper's Z.
    Snore,
}

impl Symbol {
    #[cfg(test)]
    pub const ALL: [Self; 7] =
        [Self::Sparkle, Self::Reroll, Self::Dice, Self::Pause, Self::Play, Self::Alert, Self::Snore];

    /// White on nothing, `side` pixels square.
    pub fn image(self, side: usize) -> ColorImage {
        let mut pen = Pen::new(side, side);
        let ink = white(1.0);
        // drawn in a box of 16
        let at = Affine::scale(side as f64 / 16.0);
        match self {
            Self::Sparkle => {
                let mut star = BezPath::new();
                star.move_to((8.0, 0.4));
                for (inner, tip) in [
                    ((9.0, 7.0), (15.6, 8.0)),
                    ((9.0, 9.0), (8.0, 15.6)),
                    ((7.0, 9.0), (0.4, 8.0)),
                    ((7.0, 7.0), (8.0, 0.4)),
                ] {
                    star.quad_to(inner, tip);
                }
                star.close_path();
                pen.fill(at, &star, ink);
            }
            Self::Reroll => {
                let turn = Arc::new(Point::new(8.0, 8.8), Vec2::new(5.4, 5.4), -0.9, 5.1, 0.0).to_path(0.02);
                pen.stroke_style(at, &turn, ink, 1.2, Cap::Round);
                let head = lines([Point::new(8.2, 0.9), Point::new(11.0, 3.9), Point::new(7.6, 5.9)]);
                pen.stroke_style(at, &head, ink, 1.2, Cap::Round);
            }
            Self::Dice => {
                let front = RoundedRect::new(4.4, 4.4, 15.0, 15.0, 2.4).to_path(0.02);
                pen.stroke(at, &front, ink, 1.2);
                // what shows of the die behind it
                let mut back = BezPath::new();
                back.move_to((2.6, 11.5));
                back.quad_to((1.0, 11.2), (1.0, 9.4));
                back.line_to((1.0, 3.4));
                back.quad_to((1.0, 1.0), (3.4, 1.0));
                back.line_to((9.4, 1.0));
                back.quad_to((11.2, 1.0), (11.5, 2.6));
                pen.stroke_style(at, &back, ink, 1.2, Cap::Round);
                for (x, y) in [(7.3, 7.3), (12.1, 7.3), (9.7, 9.7), (7.3, 12.1), (12.1, 12.1)] {
                    pen.fill(at, &circle(Point::new(x, y), 0.95), ink);
                }
            }
            Self::Pause => {
                for x in [3.2, 9.4] {
                    pen.fill(at, &RoundedRect::new(x, 2.0, x + 3.4, 14.0, 0.8).to_path(0.02), ink);
                }
            }
            Self::Play => pen.fill(at, &polygon(&[(3.6, 1.8), (14.0, 8.0), (3.6, 14.2)]), ink),
            Self::Alert => {
                pen.fill(at, &polygon(&[(6.5, 3.4), (9.5, 3.4), (9.0, 9.4), (7.0, 9.4)]), ink);
                pen.fill(at, &circle(Point::new(8.0, 11.7), 1.3), ink);
            }
            Self::Snore => {
                let z = [(3.9, 3.0), (11.9, 3.0), (3.9, 13.0), (12.1, 13.0)].map(Point::from);
                pen.stroke_style(at, &lines(z), ink, 2.8, Cap::Round);
            }
        }
        pen.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Color32;

    #[test]
    fn the_crab_is_the_marks_rectangles() {
        let near = |got: [f64; 4], mac: [f64; 4]| {
            assert!(got.iter().zip(mac).all(|(a, b)| (a - b).abs() < 1e-9), "{got:?} is not the Mac's {mac:?}");
        };
        let stands = Crab::default().rects();
        near(stands[0], [3.0, 1.0, 18.0, 12.079]);
        near(stands[1], [0.0, 6.95, 3.0, 3.1]);
        near(stands[3], [4.487, 13.079, 1.513, 2.921]);
        near(stands[7], [6.0, 4.102, 1.488, 2.847]);
        // one step: half a unit up, the first and third legs lifted, the arms apart, the right one raised to wave
        let steps = Crab { step: 1, eyes: Eyes::Blink, raise: (0, 65) }.rects();
        near(steps[0], [3.0, 0.5, 18.0, 12.079]);
        near(steps[1], [0.0, 5.85, 3.0, 3.1]);
        near(steps[2], [21.0, 0.55, 3.0, 3.1]);
        near(steps[3], [4.487, 12.579, 1.513, 1.621]);
        near(steps[4], [7.488, 12.579, 1.513, 2.921]);
        near(steps[8], [16.51, 5.402, 1.49, 0.5]);
        let sleeps = Crab { eyes: Eyes::Sleepy, ..Crab::default() }.rects();
        near(sleeps[7], [6.0, 6.002, 1.488, 0.9]);
        near(Crab { step: 3, ..Crab::default() }.rects()[2], [21.0, 5.85, 3.0, 3.1]);
    }

    #[test]
    fn its_eyes_are_holes() {
        let image = Crab::default().image(8);
        assert_eq!(image.resolution(), [208, 152]);
        let at = |x: f64, y: f64| image.pixels()[((y + ROOM) * 8.0) as usize * 208 + ((x + ROOM) * 8.0) as usize];
        assert_eq!(at(12.0, 6.0), Color32::from_rgb(0xD9, 0x77, 0x57));
        assert_eq!((at(6.7, 5.5).a(), at(17.2, 5.5).a(), at(-0.5, 2.0).a()), (0, 0, 0));
    }

    #[test]
    fn every_symbol_has_ink_and_room() {
        for symbol in Symbol::ALL {
            let image = symbol.image(64);
            let ink = image.pixels().iter().filter(|p| p.a() > 200).count();
            assert!((150..3000).contains(&ink), "{symbol:?}: {ink}");
            let edge = |i: usize| [i, 63 * 64 + i, i * 64, i * 64 + 63].iter().all(|p| image.pixels()[*p].a() < 128);
            assert!((0..64).all(edge), "{symbol:?} is cut off");
        }
    }
}
