//! What the agents on the break screen wear, by the Mac's rules and in the Mac's pixels
//! (`Sources/Pulse/BreakHats.swift`): a hat, something over the body, something in the hand. Picked once a break, so
//! nobody changes clothes half way, except for the propeller cap while flying.

use super::raster::{Pen, lines, oval as oval_box, polygon, rgb};
use super::tricks::SplitMix;
use eframe::egui::{Color32, ColorImage, Pos2, Rect, pos2, vec2};
use pulse_core::time::Civil;
use std::f64::consts::PI;
use vello_cpu::kurbo::{Affine, BezPath, ParamCurve, Point, RoundedRect, Shape};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hat {
    Nightcap,
    Hard,
    Party,
    Propeller,
    Beret,
    Top,
    Cowboy,
    Chef,
    Headphones,
    Crown,
    Witch,
    Pilgrim,
    Santa,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Wear {
    Shades,
    Laptop,
    Ghost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Prop {
    Wrench,
    Wand,
    Phone,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Outfit {
    pub hat: Option<Hat>,
    pub wear: Option<Wear>,
    pub prop: Option<Prop>,
}

const fn hat(hat: Hat) -> Outfit {
    Outfit { hat: Some(hat), wear: None, prop: None }
}

const fn wear(wear: Wear) -> Outfit {
    Outfit { hat: None, wear: Some(wear), prop: None }
}

impl Outfit {
    pub const ASLEEP: Self = hat(Hat::Nightcap);
    pub const WORKING: Self = Self { prop: Some(Prop::Wrench), ..hat(Hat::Hard) };
    pub const FINISHED: Self = hat(Hat::Party);
    const WITCH: Self = Self { prop: Some(Prop::Wand), ..hat(Hat::Witch) };

    /// What a working agent may wear for fun instead of its hard hat; a holiday week has its own.
    pub fn dress_up(week: Option<Week>) -> Vec<Self> {
        match week {
            Some(Week::Halloween) => vec![Self::WITCH, wear(Wear::Ghost), wear(Wear::Shades)],
            Some(Week::Thanksgiving) => vec![hat(Hat::Pilgrim), hat(Hat::Chef)],
            Some(Week::December) => vec![hat(Hat::Santa)],
            None => vec![
                hat(Hat::Beret),
                hat(Hat::Top),
                hat(Hat::Cowboy),
                hat(Hat::Chef),
                hat(Hat::Headphones),
                wear(Wear::Shades),
                Self { wear: Some(Wear::Laptop), ..hat(Hat::Headphones) },
                Self { prop: Some(Prop::Phone), ..hat(Hat::Beret) },
            ],
        }
    }

    /// How many working agents dress up: about a third on a quiet floor, up to 70% in a crowd of 21 or more.
    fn dress_share(crowd: usize) -> f64 {
        (0.3 + 0.02 * crowd.saturating_sub(1) as f64).min(0.7)
    }

    /// The look an agent keeps for a whole break; `roll` is its own number for this break.
    pub fn pick(asleep: bool, finished: bool, crowd: usize, week: Option<Week>, roll: u64) -> Self {
        if finished {
            return Self::FINISHED;
        }
        if asleep {
            return Self::ASLEEP;
        }
        let mut random = SplitMix(roll);
        if (random.next() >> 11) as f64 / (1_u64 << 53) as f64 >= Self::dress_share(crowd) {
            return Self::WORKING;
        }
        let pool = Self::dress_up(week);
        pool[(random.next() % pool.len() as u64) as usize]
    }

    /// The big pet: a crown, or the holiday week's hat.
    pub fn pet(week: Option<Week>) -> Self {
        match week {
            Some(Week::Halloween) => Self::WITCH,
            Some(Week::Thanksgiving) => hat(Hat::Pilgrim),
            Some(Week::December) => hat(Hat::Santa),
            None => hat(Hat::Crown),
        }
    }

    pub fn flying(self) -> Self {
        Self { hat: Some(Hat::Propeller), ..self }
    }
}

/// A number per agent per break: FNV-1a over its id, mixed with the break's seed.
pub fn roll(id: &str, seed: u64) -> u64 {
    id.bytes().fold(0xCBF2_9CE4_8422_2325, |h: u64, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3)) ^ seed
}

/// The weeks the floor dresses up: Halloween's (October 25 to 31), Thanksgiving's (Monday to Sunday around the fourth
/// Thursday of November) and all of December. The holiday films run on fewer days.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Week {
    Halloween,
    Thanksgiving,
    December,
}

impl Week {
    /// `simulated`: a holiday's name, for testing on any day.
    pub fn on(date: &Civil, simulated: Option<&str>) -> Option<Self> {
        if let Some(name) = simulated {
            return match name {
                "halloween" => Some(Self::Halloween),
                "thanksgiving" => Some(Self::Thanksgiving),
                "christmas" | "december" => Some(Self::December),
                _ => None,
            };
        }
        let day = i64::from(date.day);
        match date.month {
            10 if day >= 25 => Some(Self::Halloween),
            11 => {
                let first = (i64::from(date.weekday) - (day - 1)).rem_euclid(7);
                let thursday = 1 + (4 - first).rem_euclid(7) + 21;
                ((day - thursday).abs() <= 3).then_some(Self::Thanksgiving)
            }
            12 => Some(Self::December),
            _ => None,
        }
    }
}

// The crab's chunky pixels.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Piece {
    Hat(Hat),
    Wear(Wear),
    Prop(Prop),
}

/// Pixel art on the crab's 24-unit grid. A hat's `sink` is how many of its rows go below the head line; wear goes with
/// its top left at `at`; a prop's `grip` pixel goes in the right hand.
struct Art {
    rows: &'static [&'static str],
    colors: &'static [(u8, u32)],
    sink: f64,
    scale: f64,
    at: (f64, f64),
    grip: (f64, f64),
    /// A faint light edge, so dark pieces show on the dark screen.
    outline: bool,
}

const PLAIN: Art =
    Art { rows: &[], colors: &[], sink: 1.0, scale: 1.0, at: (0.0, 0.0), grip: (0.0, 0.0), outline: false };

fn art(piece: Piece) -> Art {
    match piece {
        Piece::Hat(Hat::Nightcap) => Art {
            rows: &[
                "...........WW.",
                "..........WWWW",
                ".........B.WW.",
                "........BB....",
                ".......BLB....",
                "......LBBL....",
                ".....BBLLBB...",
                "....LLBBLLBB..",
                "...BBLLBBLLBB.",
                "..WWWWWWWWWWW.",
                ".WWWWWWWWWWWWW",
            ],
            colors: &[(b'W', 0xF2F4FF), (b'B', 0x4F6BFF), (b'L', 0x9DB2FF)],
            sink: 1.5,
            ..PLAIN
        },
        Piece::Hat(Hat::Hard) => Art {
            rows: &[
                ".....YYYY.....",
                "...YYYYYYYY...",
                "..YYYYYyYYYYY.",
                ".YYYYYYyYYYYYY",
                ".YYYYYYyYYYYYY",
                "YYYYYYYYYYYYYY",
                "yyyyyyyyyyyyyy",
            ],
            colors: &[(b'Y', 0xFFC83D), (b'y', 0xD99A12)],
            ..PLAIN
        },
        Piece::Hat(Hat::Party) => Art {
            rows: &[
                "......WW......",
                ".....WWWW.....",
                "......WW......",
                "......MM......",
                ".....MMMM.....",
                ".....MYMM.....",
                "....MMMMCM....",
                "....MMMMMM....",
                "...MCMMMYMM...",
                "...MMMMMMMM...",
                "..MMYMMMMCMM..",
                "..MMMMMMMMMM..",
                ".YYYYYYYYYYYY.",
            ],
            colors: &[(b'W', 0xFFFFFF), (b'M', 0xE8459A), (b'Y', 0xFFD84A), (b'C', 0x4FE0E8)],
            ..PLAIN
        },
        Piece::Hat(Hat::Propeller) => Art {
            rows: &[
                "RRRRRRKKBBBBBB",
                "......KK......",
                "....RRYYBB....",
                "...RRRYYBBB...",
                "..GRRRYYBBBG..",
                ".GGRRRYYBBBGG.",
                ".GGRRRYYBBBGG.",
                "KKKKKKKKKKKKKK",
            ],
            colors: &[(b'R', 0xF0483E), (b'B', 0x3D7BFF), (b'Y', 0xFFD23F), (b'G', 0x3DCB6C), (b'K', 0x2B3A8C)],
            outline: true,
            ..PLAIN
        },
        Piece::Hat(Hat::Beret) => Art {
            rows: &["........K.....", "....RRRRRRRR..", "..RRRRRRRRRRRR", ".RRRRRRRRRRRRR", ".rrrrrrrrrrrr."],
            colors: &[(b'K', 0x5A1424), (b'R', 0xC22D45), (b'r', 0x861C2F)],
            sink: 1.5,
            ..PLAIN
        },
        Piece::Hat(Hat::Top) => Art {
            rows: &[
                "...KKKKKKKK...",
                "...KhKKKKKK...",
                "...KhKKKKKK...",
                "...KhKKKKKK...",
                "...RRRRRRRR...",
                "...KKKKKKKK...",
                "KKKKKKKKKKKKKK",
            ],
            colors: &[(b'K', 0x24222E), (b'h', 0x4A4760), (b'R', 0xD9384A)],
            outline: true,
            ..PLAIN
        },
        Piece::Hat(Hat::Cowboy) => Art {
            rows: &[
                "....NN..NN....",
                "....NNNNNN....",
                "....NNNNNN....",
                "...NNNNNNNN...",
                "...dddddddd...",
                "N.NNNNNNNNNN.N",
                "NNNNNNNNNNNNNN",
                ".NNNNNNNNNNNN.",
            ],
            colors: &[(b'N', 0xB9783E), (b'd', 0x6B3F1E)],
            sink: 1.5,
            ..PLAIN
        },
        Piece::Hat(Hat::Chef) => Art {
            rows: &[
                "..WW..WW..WW..",
                ".WWWWWWWWWWWW.",
                ".WWWWWWWWWWWW.",
                "..WWWWWWWWWW..",
                "...WWWWWWWW...",
                "...gggggggg...",
                "...WWWWWWWW...",
            ],
            colors: &[(b'W', 0xFAFAF7), (b'g', 0xC9CCD6)],
            ..PLAIN
        },
        Piece::Hat(Hat::Headphones) => Art {
            rows: &[
                "...KKKKKKKK...",
                "..K........K..",
                ".K..........K.",
                ".K..........K.",
                "RR..........RR",
                "RR..........RR",
                "RR..........RR",
            ],
            colors: &[(b'K', 0xDADDE8), (b'R', 0xFF5A5F)],
            sink: 4.5,
            scale: 1.25,
            ..PLAIN
        },
        Piece::Hat(Hat::Crown) => Art {
            rows: &[
                ".Y....YY....Y.",
                ".YY..YYYY..YY.",
                ".YYYYYYYYYYYY.",
                ".YYRYYBBYYRYY.",
                ".YYYYYYYYYYYY.",
                ".oooooooooooo.",
            ],
            colors: &[(b'Y', 0xFFCF3A), (b'o', 0xC98A10), (b'R', 0xE8344E), (b'B', 0x3FA9F5)],
            ..PLAIN
        },
        Piece::Hat(Hat::Witch) => Art {
            rows: &[
                "..........KK..",
                ".........KK...",
                "........KKK...",
                ".......KKKK...",
                "......KKKKK...",
                ".....KKKKKKK..",
                ".....OOOOOOO..",
                "....KKKKKKKKK.",
                "KKKKKKKKKKKKKK",
            ],
            colors: &[(b'K', 0x47286E), (b'O', 0xFF8C1A)],
            outline: true,
            ..PLAIN
        },
        Piece::Hat(Hat::Pilgrim) => Art {
            rows: &[
                "...KKKKKKKK...",
                "...KhKKKKKK...",
                "...KhKKKKKK...",
                "...NNYYYYNN...",
                "...NNYKKYNN...",
                "...NNYYYYNN...",
                "KKKKKKKKKKKKKK",
                ".KKKKKKKKKKKK.",
            ],
            colors: &[(b'K', 0x2A2630), (b'h', 0x4D4757), (b'N', 0x7A4A24), (b'Y', 0xE8B84A)],
            sink: 1.5,
            outline: true,
            ..PLAIN
        },
        Piece::Hat(Hat::Santa) => Art {
            rows: &[
                "..........WW..",
                ".........WWWW.",
                "........RR.WW.",
                ".......RRR....",
                "......RRRR....",
                ".....RRRRRR...",
                "....RRRRRRRR..",
                "..WWWWWWWWWWW.",
                ".WWWWWWWWWWWWW",
            ],
            colors: &[(b'W', 0xF7F7F7), (b'R', 0xE0303A)],
            sink: 1.5,
            ..PLAIN
        },
        Piece::Wear(Wear::Ghost) => Art {
            rows: &[
                "......WWWWWWWW......",
                "....WWWWWWWWWWWW....",
                "...WWWWWWWWWWWWWW...",
                "..WWWWWWWWWWWWWWWW..",
                "..WWWWWWWWWWWWWWWW..",
                ".WWWWWWWWWWWWWWWWWg.",
                ".WWWWWWWWWWWWWWWWWg.",
                ".WWWKKWWWWWWWWKKWWg.",
                ".WWWKKWWWWWWWWKKWWg.",
                ".WWWWWWWWWWWWWWWWWg.",
                "WWWWWWWWWKKWWWWWWWgg",
                "WWWWWWWWWWWWWWWWWWgg",
                "WWWWWWWWWWWWWWWWWWgg",
                "WWWWWWWWWWWWWWWWWWgg",
                "WWWWWWWWWWWWWWWWWWgg",
                "WW.WWWW..WWWWW.WWW.g",
                "W...WW....WW....W...",
            ],
            colors: &[(b'W', 0xF4F6FF), (b'g', 0xC9D0E8), (b'K', 0x14121C)],
            at: (2.0, -3.0),
            ..PLAIN
        },
        Piece::Wear(Wear::Shades) => Art {
            rows: &[
                ".KKKKKKKKKKKKKKKKKK...",
                "KKKK..KKKKKKKK..KKKKKK",
                "KKKK..KKKKKKKK..KKKK.K",
                "KKKK..KKKKKKKK..KKKK..",
                ".KKKKKKK...KKKKKKKK...",
            ],
            colors: &[(b'K', 0x24222E)],
            at: (2.0, 3.0),
            outline: true,
            ..PLAIN
        },
        Piece::Wear(Wear::Laptop) => Art {
            rows: &[
                "SSSSSSSSSSSS",
                "SSSSSSSSSSSS",
                "SSSSSOOSSSSS",
                "SSSSSSSSSSSS",
                "SSSSSSSSSSSS",
                "ssssssssssss",
                "kkkkkkkkkkkk",
            ],
            colors: &[(b'S', 0xC9CED8), (b's', 0x9DA3B0), (b'k', 0x6B7180), (b'O', 0xFF8C1A)],
            at: (6.0, 7.0),
            ..PLAIN
        },
        Piece::Prop(Prop::Wand) => Art {
            rows: &["..Y..", ".YYY.", "YYYYY", ".Y.Y.", "..N..", "..N..", "..N..", "..N.."],
            colors: &[(b'Y', 0xFFD84A), (b'N', 0x3A2A1A)],
            grip: (2.0, 7.0),
            outline: true,
            ..PLAIN
        },
        Piece::Prop(Prop::Wrench) => Art {
            rows: &["G.G", "GGG", ".G.", ".G.", ".G.", ".G."],
            colors: &[(b'G', 0xB8C0CC)],
            grip: (1.0, 5.0),
            ..PLAIN
        },
        Piece::Prop(Prop::Phone) => Art {
            rows: &["KKK", "KBK", "KBK", "KKK"],
            colors: &[(b'K', 0x24222E), (b'B', 0x6FA8FF)],
            grip: (1.0, 3.0),
            outline: true,
            ..PLAIN
        },
    }
}

/// A crab's piece, one pixel per art pixel with a pixel of room on each side for the outline.
pub fn crab_image(piece: Piece) -> ColorImage {
    let art = art(piece);
    let (w, h) = (art.rows[0].len() + 2, art.rows.len() + 2);
    let mut image = ColorImage::filled([w, h], Color32::TRANSPARENT);
    let letter = |x: usize, y: usize| match (x.checked_sub(1), y.checked_sub(1)) {
        (Some(x), Some(y)) => art.rows.get(y).and_then(|row| row.as_bytes().get(x)).copied().unwrap_or(b'.'),
        _ => b'.',
    };
    for (i, pixel) in image.pixels_mut().iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        let own = letter(x, y);
        if own != b'.' {
            let color = art.colors.iter().find(|c| c.0 == own).map_or(0xFF00FF, |c| c.1);
            *pixel = Color32::from_rgb((color >> 16) as u8, (color >> 8) as u8, color as u8);
        } else if art.outline && y <= art.rows.len() {
            // none below the last row: under a brim it would draw a light line across the crab
            let beside = [(x + 1, y), (x.wrapping_sub(1), y), (x, y + 1), (x, y.wrapping_sub(1))];
            // the Mac lays a pixel's edge once for each neighbour it has, so inner corners are brighter
            let clear = beside.into_iter().filter(|(x, y)| letter(*x, *y) != b'.').fold(1.0, |c, _| c * (1.0 - 0.28));
            *pixel = Color32::from_white_alpha(((1.0 - clear) * 255.0_f64).round() as u8);
        }
    }
    image
}

/// Where a crab `width` wide wears each piece of `outfit`, from its top left. `body_top` is the body's top on the
/// 24-unit grid (1 standing, lower when it crouches), `hand` the right arm's tip.
pub fn on_crab(outfit: Outfit, width: f64, body_top: f64, hand: (f64, f64)) -> Vec<(Piece, Rect)> {
    let u = width / 24.0;
    let lift = body_top - 1.0;
    let place = |piece: Piece, px: f64, x: f64, y: f64| {
        let art = art(piece);
        let size = vec2(((art.rows[0].len() + 2) as f64 * px) as f32, ((art.rows.len() + 2) as f64 * px) as f32);
        (piece, Rect::from_min_size(pos2(x as f32, y as f32), size))
    };
    let mut worn = Vec::new();
    if let Some(piece) = outfit.wear.map(Piece::Wear) {
        let at = art(piece).at;
        worn.push(place(piece, u, (at.0 - 1.0) * u, (at.1 - 1.0 + lift) * u));
    }
    if let Some(piece) = outfit.hat.map(Piece::Hat) {
        let art = art(piece);
        let px = u * 1.05 * art.scale;
        let wide = (art.rows[0].len() + 2) as f64 * px;
        let top = body_top * u - (art.rows.len() as f64 - art.sink + 1.0) * px;
        worn.push(place(piece, px, 12.0 * u - wide / 2.0, top));
    }
    if let Some(piece) = outfit.prop.map(Piece::Prop) {
        let grip = art(piece).grip;
        worn.push(place(piece, u, (hand.0 - grip.0 - 1.5) * u, (hand.1 + lift - grip.1 - 1.5) * u));
    }
    worn
}

// The Codex pet's fine pixels.

const LINE: u32 = 0x060B12;
/// Room around the pet's cell for what sticks out of it: left, top, and the whole picture's size.
const ROOM: (f64, f64) = (40.0, 120.0);
const PET_IMAGE: (usize, usize) = (272, 328);

/// Where `pet_image` goes on a pet `width` wide, from its top left, with the head `head` cell pixels off its rest.
pub fn on_pet(width: f64, head: (f64, f64)) -> Rect {
    let k = width / 192.0;
    let at = |x: f64, y: f64| Pos2::new((x * k) as f32, (y * k) as f32);
    let (x, y) = (head.0 - ROOM.0, head.1 - ROOM.1);
    Rect::from_min_max(at(x, y), at(x + PET_IMAGE.0 as f64, y + PET_IMAGE.1 as f64))
}

/// An outfit as one picture over the pet's 192 by 208 cell, hard-edged like the sprite.
pub fn pet_image(outfit: Outfit) -> ColorImage {
    let mut pen = Pen::new(PET_IMAGE.0, PET_IMAGE.1);
    pen.smooth(false);
    let mut cell = Cell(pen);
    if let Some(wear) = outfit.wear {
        cell.wear(wear);
    }
    if let Some(hat) = outfit.hat {
        cell.hat(hat);
    }
    if let Some(prop) = outfit.prop {
        cell.prop(prop);
    }
    let mut image = cell.0.finish();
    if outfit.prop == Some(Prop::Wrench) {
        // the jaw's gap goes through everything
        for y in 102..118 {
            let row = (y + ROOM.1 as usize) * PET_IMAGE.0 + ROOM.0 as usize;
            image.pixels_mut()[row + 170..row + 179].fill(Color32::TRANSPARENT);
        }
    }
    image
}

fn box_at(x0: f64, y0: f64, x1: f64, y1: f64, r: f64) -> BezPath {
    RoundedRect::new(x0, y0, x1, y1, r).to_path(0.01)
}

fn oval(cx: f64, cy: f64, rx: f64, ry: f64) -> BezPath {
    oval_box(cx - rx, cy - ry, 2.0 * rx, 2.0 * ry)
}

fn shape(start: (f64, f64), draw: impl FnOnce(&mut BezPath)) -> BezPath {
    let mut path = BezPath::new();
    path.move_to(start);
    draw(&mut path);
    path.close_path();
    path
}

/// The cell's coordinates, measured on idle frame 0: the cloud's middle is x 97, a brim belongs at y 45, the right
/// hand is near (150, 170).
struct Cell(Pen);

impl Cell {
    const AT: Affine = Affine::new([1.0, 0.0, 0.0, 1.0, ROOM.0, ROOM.1]);

    fn fill(&mut self, path: &BezPath, color: u32) {
        self.0.fill(Self::AT, path, rgb(color));
    }

    fn stroke(&mut self, path: &BezPath, color: u32, width: f64) {
        self.0.stroke_round_joins(Self::AT, path, rgb(color), width);
    }

    fn body(&mut self, path: &BezPath, base: u32, shade: Option<u32>) {
        let Some(shade) = shade else { return self.fill(path, base) };
        self.fill(path, shade);
        self.0.clipped(Self::AT, path, |g| g.fill(Self::AT * Affine::translate((-7.0, -5.0)), path, rgb(base)));
    }

    /// One shape the sprite's way: a colour, a darker crescent on the lower right, a near-black outline.
    fn part(&mut self, path: &BezPath, base: u32, shade: u32) {
        self.lined(path, base, Some(shade), LINE);
    }

    fn flat(&mut self, path: &BezPath, base: u32) {
        self.lined(path, base, None, LINE);
    }

    fn lined(&mut self, path: &BezPath, base: u32, shade: Option<u32>, line: u32) {
        self.body(path, base, shade);
        self.stroke(path, line, 3.0);
    }

    fn hat(&mut self, hat: Hat) {
        match hat {
            Hat::Nightcap => {
                let cap = shape((54.0, 48.0), |p| {
                    p.curve_to((56.0, 0.0), (112.0, -26.0), (150.0, -12.0));
                    p.curve_to((138.0, 8.0), (130.0, 30.0), (140.0, 48.0));
                });
                self.flat(&cap, 0x4F6BFF);
                self.0.clipped(Self::AT, &cap, |g| {
                    for y in [-30.0, -12.0, 6.0, 24.0, 42.0] {
                        g.fill(Self::AT, &box_at(0.0, y, 260.0, y + 8.0, 0.0), rgb(0x9DB2FF));
                    }
                });
                self.stroke(&cap, LINE, 3.0);
                self.part(&box_at(46.0, 38.0, 148.0, 56.0, 9.0), 0xF2F4FF, 0xC5CCE6);
                self.part(&oval(152.0, -14.0, 11.0, 11.0), 0xF2F4FF, 0xC5CCE6);
            }
            Hat::Hard => {
                let dome = shape((52.0, 46.0), |p| {
                    p.curve_to((52.0, 18.0), (70.0, 2.0), (97.0, 2.0));
                    p.curve_to((124.0, 2.0), (142.0, 18.0), (142.0, 46.0));
                });
                self.part(&dome, 0xFFC83D, 0xD99A12);
                self.fill(&box_at(91.0, 5.0, 103.0, 44.0, 0.0), 0xE8AE22);
                self.fill(&box_at(64.0, 16.0, 72.0, 32.0, 3.0), 0xFFE9A0);
                self.part(&box_at(36.0, 40.0, 158.0, 54.0, 7.0), 0xFFC83D, 0xD99A12);
            }
            Hat::Party => {
                self.part(&polygon(&[(60.0, 50.0), (134.0, 50.0), (97.0, -40.0)]), 0xE8459A, 0xB82F75);
                for (x, y, color) in [
                    (90.0, -6.0, 0xFFD84A),
                    (106.0, 14.0, 0x4FE0E8),
                    (80.0, 30.0, 0x4FE0E8),
                    (112.0, 36.0, 0xFFD84A),
                    (97.0, -24.0, 0xFFFFFF),
                ] {
                    self.fill(&oval(x, y, 4.0, 4.0), color);
                }
                self.part(&box_at(54.0, 42.0, 140.0, 56.0, 6.0), 0xFFD84A, 0xD9A92A);
                self.part(&oval(97.0, -44.0, 10.0, 10.0), 0xFFFFFF, 0xD6D9E4);
            }
            Hat::Propeller => {
                let dome = shape((58.0, 46.0), |p| {
                    p.curve_to((58.0, 22.0), (76.0, 8.0), (97.0, 8.0));
                    p.curve_to((118.0, 8.0), (136.0, 22.0), (136.0, 46.0));
                });
                self.0.clipped(Self::AT, &dome, |g| {
                    for (x, color) in [(0.0, 0x3DCB6C), (77.0, 0xF0483E), (97.0, 0xFFD23F), (117.0, 0x3D7BFF)] {
                        g.fill(Self::AT, &box_at(x, 0.0, 260.0, 60.0, 0.0), rgb(color));
                    }
                });
                self.stroke(&dome, LINE, 3.0);
                self.flat(&box_at(52.0, 40.0, 142.0, 52.0, 5.0), 0x2B3A8C);
                self.flat(&box_at(94.0, -8.0, 100.0, 10.0, 0.0), 0x5A6078);
                self.part(&oval(68.0, -10.0, 28.0, 6.0), 0xF0483E, 0xB8302A);
                self.part(&oval(126.0, -10.0, 28.0, 6.0), 0x3D7BFF, 0x2A58C8);
                self.flat(&oval(97.0, -10.0, 6.0, 6.0), 0xFFD23F);
            }
            Hat::Beret => {
                self.part(&oval(100.0, 38.0, 54.0, 16.0), 0xC22D45, 0x861C2F);
                self.flat(&oval(97.0, 50.0, 40.0, 6.0), 0x861C2F);
                self.flat(&box_at(98.0, 16.0, 106.0, 25.0, 2.0), 0x5A1424);
            }
            Hat::Top => {
                // lighter than the usual outline, so a dark hat shows on the dark screen
                let line = 0x6E6A86;
                let tube = polygon(&[(64.0, 46.0), (130.0, 46.0), (126.0, -34.0), (68.0, -34.0)]);
                self.lined(&tube, 0x2A2836, Some(0x15141C), line);
                self.fill(&box_at(73.0, -28.0, 78.0, 22.0, 0.0), 0x4A4760);
                self.lined(&box_at(65.0, 26.0, 129.0, 42.0, 0.0), 0xD9384A, None, line);
                self.lined(&oval(97.0, 47.0, 62.0, 9.0), 0x2A2836, Some(0x15141C), line);
            }
            Hat::Cowboy => {
                let crown = shape((66.0, 44.0), |p| {
                    p.line_to((70.0, 2.0));
                    p.curve_to((80.0, -10.0), (90.0, -8.0), (97.0, 4.0));
                    p.curve_to((104.0, -8.0), (114.0, -10.0), (124.0, 2.0));
                    p.line_to((128.0, 44.0));
                });
                self.part(&crown, 0xB9783E, 0x8A552A);
                self.fill(&box_at(67.0, 28.0, 127.0, 40.0, 0.0), 0x6B3F1E);
                let brim = shape((20.0, 26.0), |p| {
                    p.curve_to((34.0, 46.0), (70.0, 46.0), (97.0, 46.0));
                    p.curve_to((124.0, 46.0), (160.0, 46.0), (174.0, 26.0));
                    p.curve_to((166.0, 52.0), (130.0, 62.0), (97.0, 60.0));
                    p.curve_to((64.0, 62.0), (28.0, 52.0), (20.0, 26.0));
                });
                self.part(&brim, 0xB9783E, 0x8A552A);
            }
            Hat::Chef => {
                let puffs = [
                    box_at(66.0, -6.0, 128.0, 42.0, 0.0),
                    oval(72.0, -8.0, 22.0, 22.0),
                    oval(97.0, -18.0, 26.0, 26.0),
                    oval(122.0, -8.0, 22.0, 22.0),
                ];
                for puff in &puffs {
                    self.fill(puff, 0xD7DAE2);
                }
                for inside in &puffs {
                    self.0.clipped(Self::AT, inside, |g| {
                        for puff in &puffs {
                            g.fill(Self::AT * Affine::translate((-7.0, -5.0)), puff, rgb(0xFAFAF7));
                        }
                    });
                }
                self.stroke(&joined_edge(&puffs), LINE, 3.0);
                for x in [84.0, 110.0] {
                    self.fill(&box_at(x, 2.0, x + 3.0, 30.0, 0.0), 0xD7DAE2);
                }
                self.flat(&box_at(66.0, 34.0, 128.0, 48.0, 0.0), 0xC9CCD6);
            }
            Hat::Headphones => {
                let mut band = lines([Point::new(40.0, 64.0)]);
                band.curve_to((40.0, -6.0), (154.0, -6.0), (154.0, 64.0));
                self.stroke(&band, LINE, 14.0);
                self.stroke(&band, 0xDADDE8, 8.0);
                self.part(&box_at(26.0, 54.0, 50.0, 96.0, 9.0), 0xFF5A5F, 0xC23A40);
                self.part(&box_at(144.0, 54.0, 168.0, 96.0, 9.0), 0xFF5A5F, 0xC23A40);
            }
            Hat::Crown => {
                let points = [
                    (58.0, 46.0),
                    (58.0, -2.0),
                    (77.0, 22.0),
                    (97.0, -12.0),
                    (117.0, 22.0),
                    (136.0, -2.0),
                    (136.0, 46.0),
                ];
                self.part(&polygon(&points), 0xFFCF3A, 0xC98A10);
                self.fill(&oval(77.0, 34.0, 5.0, 5.0), 0xE8344E);
                self.fill(&oval(97.0, 33.0, 6.0, 6.0), 0x3FA9F5);
                self.fill(&oval(117.0, 34.0, 5.0, 5.0), 0xE8344E);
                for (x, y) in [(58.0, -4.0), (97.0, -14.0), (136.0, -4.0)] {
                    self.flat(&oval(x, y, 5.0, 5.0), 0xFFE58A);
                }
            }
            Hat::Witch => {
                self.part(&oval(97.0, 48.0, 74.0, 10.0), 0x5B3591, 0x3B2066);
                let cone = shape((64.0, 46.0), |p| {
                    p.curve_to((70.0, 8.0), (92.0, -22.0), (110.0, -50.0));
                    p.curve_to((124.0, -66.0), (144.0, -74.0), (156.0, -64.0));
                    p.curve_to((130.0, -30.0), (130.0, 10.0), (130.0, 46.0));
                });
                self.part(&cone, 0x5B3591, 0x3B2066);
                self.flat(&box_at(65.0, 28.0, 130.0, 42.0, 0.0), 0xFF8C1A);
                self.stroke(&box_at(90.0, 25.0, 106.0, 45.0, 0.0), 0xFFD84A, 4.0);
            }
            Hat::Pilgrim => {
                let line = 0x6A6478;
                let tube = polygon(&[(64.0, 46.0), (130.0, 46.0), (124.0, -28.0), (70.0, -28.0)]);
                self.lined(&tube, 0x2E2A36, Some(0x1A171F), line);
                self.fill(&box_at(75.0, -22.0, 80.0, 18.0, 0.0), 0x4D4757);
                self.lined(&box_at(65.0, 20.0, 129.0, 42.0, 0.0), 0x7A4A24, None, line);
                self.stroke(&box_at(86.0, 19.0, 108.0, 43.0, 0.0), 0xE8B84A, 5.0);
                self.lined(&oval(97.0, 47.0, 62.0, 9.0), 0x2E2A36, Some(0x1A171F), line);
            }
            Hat::Santa => {
                let cone = shape((52.0, 46.0), |p| {
                    p.curve_to((56.0, -6.0), (110.0, -32.0), (152.0, -14.0));
                    p.curve_to((140.0, 6.0), (138.0, 30.0), (142.0, 46.0));
                });
                self.part(&cone, 0xE0303A, 0xA81E26);
                self.part(&box_at(44.0, 36.0, 150.0, 56.0, 10.0), 0xF7F7F7, 0xD6D9E4);
                self.part(&oval(156.0, -16.0, 11.0, 11.0), 0xF7F7F7, 0xD6D9E4);
            }
        }
    }

    fn wear(&mut self, wear: Wear) {
        match wear {
            Wear::Ghost => {
                let sheet = shape((20.0, 182.0), |p| {
                    p.line_to((22.0, 96.0));
                    p.curve_to((22.0, 36.0), (56.0, 16.0), (97.0, 18.0));
                    p.curve_to((138.0, 16.0), (172.0, 36.0), (172.0, 96.0));
                    p.line_to((174.0, 182.0));
                    for i in 0..5 {
                        let x = 174.0 - 30.8 * f64::from(i);
                        p.quad_to((x - 15.4, 204.0), (x - 30.8, 182.0));
                    }
                });
                self.part(&sheet, 0xF4F6FF, 0xC9D0E8);
                self.fill(&oval(76.0, 96.0, 9.0, 13.0), 0x14121C);
                self.fill(&oval(116.0, 96.0, 9.0, 13.0), 0x14121C);
                self.fill(&oval(96.0, 128.0, 6.0, 7.0), 0x14121C);
            }
            Wear::Shades => {
                let line = 0xC8C6E0;
                let mut frame = box_at(52.0, 84.0, 146.0, 116.0, 14.0);
                frame.extend(oval(80.0, 100.0, 13.0, 9.0));
                frame.extend(oval(113.0, 101.0, 13.0, 9.0));
                self.0.fill_even_odd(Self::AT, &frame, rgb(0x2B2B3A));
                self.stroke(&frame, line, 3.0);
                let arm = polygon(&[(146.0, 92.0), (170.0, 80.0), (172.0, 94.0), (146.0, 104.0)]);
                self.lined(&arm, 0x2B2B3A, None, line);
            }
            Wear::Laptop => {
                self.part(&box_at(58.0, 132.0, 136.0, 176.0, 4.0), 0xC9CED8, 0x9DA3B0);
                self.fill(&oval(97.0, 153.0, 5.0, 5.0), 0xFF8C1A);
                self.flat(&box_at(50.0, 174.0, 144.0, 182.0, 2.0), 0x8A90A0);
            }
        }
    }

    fn prop(&mut self, prop: Prop) {
        match prop {
            Prop::Wand => {
                let stick = lines([Point::new(150.0, 172.0), Point::new(172.0, 120.0)]);
                self.stroke(&stick, LINE, 8.0);
                self.stroke(&stick, 0x5A3A22, 4.0);
                let mut star = lines((0..10).map(|i| {
                    let r = if i % 2 == 0 { 15.0 } else { 6.0 };
                    let a = -PI / 2.0 + f64::from(i) * PI / 5.0;
                    Point::new(175.0 + r * a.cos(), 112.0 + r * a.sin())
                }));
                star.close_path();
                self.part(&star, 0xFFD84A, 0xE0A82A);
                for (x, y) in [(196.0, 98.0), (160.0, 94.0), (194.0, 128.0)] {
                    self.fill(&box_at(x - 1.0, y - 4.0, x + 2.0, y + 5.0, 0.0), 0xFFFFFF);
                    self.fill(&box_at(x - 4.0, y - 1.0, x + 5.0, y + 2.0, 0.0), 0xFFFFFF);
                }
            }
            Prop::Wrench => {
                let handle = lines([Point::new(150.0, 174.0), Point::new(170.0, 130.0)]);
                self.stroke(&handle, LINE, 11.0);
                self.stroke(&handle, 0xB8C0CC, 6.0);
                self.part(&oval(174.0, 120.0, 13.0, 13.0), 0xB8C0CC, 0x8C95A6);
            }
            Prop::Phone => {
                self.lined(&box_at(148.0, 128.0, 168.0, 164.0, 4.0), 0x24222E, None, 0xC8C6E0);
                self.fill(&box_at(151.0, 132.0, 165.0, 158.0, 2.0), 0x6FA8FF);
            }
        }
    }
}

/// The outline of `shapes` put together: the bits of each edge that no other shape covers.
fn joined_edge(shapes: &[BezPath]) -> BezPath {
    let mut edge = BezPath::new();
    for (i, shape) in shapes.iter().enumerate() {
        for segment in shape.segments() {
            for step in 0..64 {
                let at = |s: i32| segment.eval(f64::from(s) / 64.0);
                let (a, b) = (at(step), at(step + 1));
                let covered = |p: Point| shapes.iter().enumerate().any(|(j, other)| j != i && other.winding(p) != 0);
                if !covered(a.midpoint(b)) {
                    if edge.elements().last().and_then(|e| e.end_point()) != Some(a) {
                        edge.move_to(a);
                    }
                    edge.line_to(b);
                }
            }
        }
    }
    edge
}

#[cfg(test)]
#[path = "hats_tests.rs"]
mod tests;
