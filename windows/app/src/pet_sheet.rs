//! The Codex pet sheet: 8 columns by 11 rows of 192×208 cells. Each row is an animation; a state names its row and how
//! long each of its frames shows. The numbers are the Mac's (`Sources/Pulse/CodexPetSprite.swift`).

use eframe::egui::{self, ColorImage, Rect, TextureHandle, TextureOptions, pos2, vec2};
use std::sync::LazyLock;

pub const CELL: (usize, usize) = (192, 208);
const COLUMNS: usize = 8;
const ROWS: usize = 11;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    Idle,
    Waving,
    Waiting,
    Running,
    WalkRight,
    WalkLeft,
    Jump,
    Happy,
    Oops,
    Turn,
    TurnBack,
}

/// Asleep: the idle frame with its eyes shut.
pub const ASLEEP: usize = 1;
/// Its back, from the turn-around row: on a ladder.
pub const BACK: usize = 4;

/// A state's row on the sheet and its frames' lengths in seconds.
pub fn track(state: State) -> (usize, &'static [f64]) {
    match state {
        State::Idle => (0, &[0.28, 0.11, 0.11, 0.14, 0.14, 0.32]),
        State::Waving => (3, &[0.14, 0.14, 0.14, 0.28]),
        State::Waiting => (6, &[0.15, 0.15, 0.15, 0.15, 0.15, 0.26]),
        State::Running => (7, &[0.12, 0.12, 0.12, 0.12, 0.12, 0.22]),
        State::WalkRight => (1, &[0.1; 8]),
        State::WalkLeft => (2, &[0.1; 8]),
        State::Jump => (4, &[0.12, 0.12, 0.16, 0.12, 0.2]),
        State::Happy => (8, &[0.14, 0.14, 0.14, 0.14, 0.14, 0.2]),
        State::Oops => (5, &[0.12; 8]),
        State::Turn => (9, &[0.07; 8]),
        State::TurnBack => (10, &[0.07; 8]),
    }
}

/// The frame of `state` showing `elapsed` seconds in; the row repeats.
pub fn frame(state: State, elapsed: f64) -> usize {
    let lengths = track(state).1;
    let mut left = elapsed.max(0.0) % lengths.iter().sum::<f64>();
    for (i, length) in lengths.iter().enumerate() {
        if left < *length {
            return i;
        }
        left -= length;
    }
    0
}

/// The share of a cell's height below the feet.
pub fn foot_margin(state: State) -> f64 {
    if matches!(state, State::Turn | State::TurnBack) { 20.0 / 208.0 } else { 10.0 / 208.0 }
}

/// A turn-around at `progress` 0 to 1: one row's eight frames, then the next one's.
pub fn spin(progress: f64) -> (State, usize) {
    let i = ((progress * 16.0) as usize).min(15);
    if i < 8 { (State::Turn, i) } else { (State::TurnBack, i - 8) }
}

/// A leap at `progress` 0 to 1 along the jump row: crouch, rise, top, fall, land.
pub fn leap(progress: f64) -> usize {
    [0.12, 0.35, 0.65, 0.88].iter().position(|end| progress < *end).unwrap_or(4)
}

/// Flying, from the jump row: arms up with the wings up, arms out with them down.
pub fn flap(up: bool) -> usize {
    if up { 2 } else { 1 }
}

/// Where a frame sits on the sheet, 0 to 1 each way.
pub fn uv(state: State, frame: usize) -> Rect {
    let (row, lengths) = track(state);
    let size = vec2(1.0 / COLUMNS as f32, 1.0 / ROWS as f32);
    Rect::from_min_size(pos2((frame % lengths.len()) as f32 * size.x, row as f32 * size.y), size)
}

fn decode() -> ColorImage {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/codex-pet.png")).expect("bundled pet sheet");
    ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba)
}

/// The sheet's texture, decoded and uploaded the first time and kept for as long as `ctx`.
pub fn texture(ctx: &egui::Context) -> TextureHandle {
    let id = egui::Id::unique("codex pet sheet");
    if let Some(sheet) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return sheet;
    }
    let sheet = ctx.load_texture("codex-pet", decode(), TextureOptions::NEAREST);
    ctx.data_mut(|d| d.insert_temp(id, sheet.clone()));
    sheet
}

/// Where the head of idle frame 0 sits in its cell: the middle of the cloud and its top.
const HEAD: (f64, f64) = (97.5, 30.0);

/// How far a frame's head sits from idle frame 0's, in cell pixels, so a hat can follow it: from its topmost opaque
/// row, and the middle of the cloud 16 rows below that.
pub fn head_offset(state: State, frame: usize) -> (f64, f64) {
    static HEADS: LazyLock<Vec<(f64, f64)>> = LazyLock::new(|| {
        let sheet = decode();
        (0..ROWS * COLUMNS).map(|cell| measure(&sheet, cell / COLUMNS, cell % COLUMNS)).collect()
    });
    let (row, lengths) = track(state);
    HEADS[row * COLUMNS + frame % lengths.len()]
}

fn measure(sheet: &ColorImage, row: usize, column: usize) -> (f64, f64) {
    let span = |y: usize| {
        let start = (row * CELL.1 + y) * sheet.resolution()[0] + column * CELL.0;
        let line = &sheet.pixels()[start..start + CELL.0];
        let solid = |p: &egui::Color32| p.a() > 128;
        Some((line.iter().position(solid)?, line.iter().rposition(solid)?))
    };
    let Some(top) = (0..CELL.1).find(|y| span(*y).is_some()) else { return (0.0, 0.0) };
    let Some((a, b)) = span((top + 16).min(CELL.1 - 1)) else { return (0.0, 0.0) };
    ((a + b) as f64 / 2.0 - HEAD.0, top as f64 - HEAD.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATES: [State; 11] = [
        State::Idle,
        State::Waving,
        State::Waiting,
        State::Running,
        State::WalkRight,
        State::WalkLeft,
        State::Jump,
        State::Happy,
        State::Oops,
        State::Turn,
        State::TurnBack,
    ];

    #[test]
    fn the_sheet_holds_every_frame() {
        let sheet = decode();
        assert_eq!(sheet.resolution(), [COLUMNS * CELL.0, ROWS * CELL.1]);
        for state in STATES {
            let (row, lengths) = track(state);
            for column in 0..lengths.len() {
                let drawn = (0..CELL.1).any(|y| {
                    let start = (row * CELL.1 + y) * sheet.resolution()[0] + column * CELL.0;
                    sheet.pixels()[start..start + CELL.0].iter().any(|p| p.a() > 128)
                });
                assert!(drawn, "{state:?} {column} is empty");
            }
        }
    }

    #[test]
    fn frames_follow_their_lengths() {
        // idle: 0.28, 0.11, 0.11, 0.14, 0.14, 0.32, so 1.10 s around
        for (at, want) in [(-1.0, 0), (0.0, 0), (0.279, 0), (0.281, 1), (0.40, 2), (0.51, 3), (0.79, 5), (1.09, 5)] {
            assert_eq!(frame(State::Idle, at), want, "{at}");
        }
        assert_eq!(frame(State::Idle, 1.1 * 3.0 + 0.3), 1);
        assert_eq!(frame(State::WalkLeft, 0.75), 7);
    }

    #[test]
    fn spins_and_leaps() {
        assert_eq!(spin(0.0), (State::Turn, 0));
        assert_eq!(spin(0.49), (State::Turn, 7));
        assert_eq!(spin(0.5), (State::TurnBack, 0));
        assert_eq!(spin(1.0), (State::TurnBack, 7));
        assert_eq!([0.0, 0.12, 0.35, 0.65, 0.88, 1.0].map(leap), [0, 1, 2, 3, 4, 4]);
        assert_eq!((flap(true), flap(false)), (2, 1));
        assert_eq!(foot_margin(State::Turn), 20.0 / 208.0);
        assert_eq!(foot_margin(State::Jump), 10.0 / 208.0);
    }

    #[test]
    fn a_frame_is_one_cell() {
        let r = uv(State::Jump, 2);
        assert_eq!((r.min.x, r.width()), (0.25, 0.125));
        assert!((r.min.y - 4.0 / 11.0).abs() < 1e-6 && (r.height() - 1.0 / 11.0).abs() < 1e-6);
        assert_eq!(uv(State::Jump, 5), uv(State::Jump, 0)); // five frames in the row
    }

    #[test]
    fn the_head_is_found_in_every_frame() {
        let (x, y) = head_offset(State::Idle, 0);
        assert!(x.abs() <= 1.0 && y.abs() <= 1.0, "{x} {y}");
        let highest = (0..5).map(|i| head_offset(State::Jump, i).1).fold(0.0, f64::min);
        assert!(highest < -10.0, "the jump row lifts the head: {highest}");
    }
}
