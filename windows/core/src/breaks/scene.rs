//! The break's backgrounds, colours and holidays, and `BreakScreen`: all the break screen needs to draw a frame.

use super::{BreakIdea, BreakKind};
use crate::time::Civil;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Backdrop {
    Dusk,
    Eclipse,
    RibbonCable,
    AfterTheFerry,
    ThreeFolds,
    ListeningRoom,
    NightHerbarium,
    Aurora,
    TidalPools,
    PaperPeaks,
    Planetarium,
    Lanterns,
    KelpForest,
    StainedGlass,
}

impl Backdrop {
    pub const ALL: [Backdrop; 14] = {
        use Backdrop::*;
        [
            Dusk,
            Eclipse,
            RibbonCable,
            AfterTheFerry,
            ThreeFolds,
            ListeningRoom,
            NightHerbarium,
            Aurora,
            TidalPools,
            PaperPeaks,
            Planetarium,
            Lanterns,
            KelpForest,
            StainedGlass,
        ]
    };

    /// The Mac's name for it, in saved files and `simulatedBreakBackdrop`.
    pub fn key(self) -> &'static str {
        match self {
            Backdrop::Dusk => "dusk",
            Backdrop::Eclipse => "eclipse",
            Backdrop::RibbonCable => "ribbonCable",
            Backdrop::AfterTheFerry => "afterTheFerry",
            Backdrop::ThreeFolds => "threeFolds",
            Backdrop::ListeningRoom => "listeningRoom",
            Backdrop::NightHerbarium => "nightHerbarium",
            Backdrop::Aurora => "aurora",
            Backdrop::TidalPools => "tidalPools",
            Backdrop::PaperPeaks => "paperPeaks",
            Backdrop::Planetarium => "planetarium",
            Backdrop::Lanterns => "lanterns",
            Backdrop::KelpForest => "kelpForest",
            Backdrop::StainedGlass => "stainedGlass",
        }
    }

    pub fn from_key(key: &str) -> Option<Backdrop> {
        Self::ALL.into_iter().find(|b| b.key() == key)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Collection {
    #[default]
    V1,
    V2,
}

impl Collection {
    pub const ALL: [Collection; 2] = [Collection::V1, Collection::V2];

    pub fn key(self) -> &'static str {
        match self {
            Collection::V1 => "V1",
            Collection::V2 => "V2",
        }
    }

    pub fn from_key(key: &str) -> Option<Collection> {
        Self::ALL.into_iter().find(|c| c.key() == key)
    }

    pub fn backdrops(self) -> &'static [Backdrop] {
        match self {
            Collection::V1 => &Backdrop::ALL[..7],
            Collection::V2 => &Backdrop::ALL[7..],
        }
    }

    /// One at random, never `last`.
    pub fn pick(self, last: Option<Backdrop>, rng: &mut Rng) -> Backdrop {
        let others: Vec<Backdrop> = self.backdrops().iter().copied().filter(|b| Some(*b) != last).collect();
        others[rng.below(others.len())]
    }

    /// The `backdrops` test break shows each for five seconds.
    pub fn preview(self, elapsed: f64) -> Backdrop {
        let scenes = self.backdrops();
        scenes[(elapsed.max(0.0) / 5.0) as usize % scenes.len()]
    }
}

/// A preset's glow and bar, `0xRRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preset {
    pub name: &'static str,
    pub colors: Colors,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    pub glow: u32,
    pub bar: u32,
}

const fn preset(name: &'static str, glow: u32, bar: u32) -> Preset {
    Preset { name, colors: Colors { glow, bar } }
}

pub const PRESETS: [Preset; 6] = [
    preset("amber", 0xC27532, 0xEE9A4F),
    preset("rose", 0xB8435F, 0xF2809A),
    preset("violet", 0x6E52CF, 0xA993FF),
    preset("ocean", 0x2A6CC4, 0x62A8FF),
    preset("sage", 0x3F8F57, 0x7FD193),
    preset("graphite", 0x7C7C82, 0xE3E3E8),
];
pub const STANDARD: Preset = PRESETS[2];

impl Colors {
    /// For a setting: a preset's name, or "#RRGGBB", whose bar is a lighter shade of it. Anything else is the default.
    pub fn of(setting: &str) -> Colors {
        if let Some(p) = PRESETS.iter().find(|p| p.name == setting) {
            return p.colors;
        }
        rgb(setting).map_or(STANDARD.colors, |c| Colors { glow: c, bar: whiten(c, 0.35) })
    }
}

/// "#3FB8AF", "3fb8af" → 0x3FB8AF. Six hex digits only.
pub fn rgb(hex: &str) -> Option<u32> {
    let s = hex.trim_matches([' ', '\t']);
    let s = s.strip_prefix('#').unwrap_or(s);
    (s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u32::from_str_radix(s, 16).ok()).flatten()
}

pub fn hex(rgb: u32) -> String {
    format!("#{rgb:06X}")
}

/// `c` with `k` of the way to white.
pub fn whiten(c: u32, k: f64) -> u32 {
    [16, 8, 0].into_iter().fold(0, |out, shift| {
        let part = f64::from(c >> shift & 0xFF);
        out | ((part + (255.0 - part) * k).round() as u32) << shift
    })
}

/// A holiday that dresses the break screen: its video plays muted behind the countdown, its colours light the edges.
#[derive(Debug, PartialEq)]
pub struct Holiday {
    pub name: &'static str,
    /// `Resources/<video>.mp4`, and `<video>-poster.jpg` for Reduce Motion.
    pub video: &'static str,
    pub colors: Colors,
}

pub static HOLIDAYS: [Holiday; 2] = [
    Holiday { name: "thanksgiving", video: "holiday-thanksgiving", colors: Colors { glow: 0xC8553D, bar: 0xE8B04A } },
    Holiday { name: "christmas", video: "holiday-christmas", colors: Colors { glow: 0x526EA8, bar: 0xFFD68B } },
];

impl Holiday {
    /// The holiday on `day`, or the one named by `simulated` (for testing on any day).
    pub fn on(day: &Civil, simulated: Option<&str>) -> Option<&'static Holiday> {
        let name = simulated.or(match (day.month, day.day) {
            // US Thanksgiving: the fourth Thursday of November
            (11, 22..=28) if day.weekday == 4 => Some("thanksgiving"),
            (12, 24 | 25) => Some("christmas"),
            _ => None,
        })?;
        HOLIDAYS.iter().find(|h| h.name == name)
    }

    /// Where a break's video starts: with less time left than the video runs, its last part, so the ending is seen.
    pub fn start(duration: f64, left: f64) -> f64 {
        (duration - left).max(0.0)
    }
}

/// All the break screen draws, for one frame. Breaks decides when there is one; the scene draws it on every display
/// and hands back what was clicked. `None` from the controller means no break is on screen: close the windows.
#[derive(Clone, Debug, PartialEq)]
pub struct BreakScreen {
    pub kind: BreakKind,
    /// Seconds left now, and how long the whole break is. `left` stands still while `paused`.
    pub left: f64,
    pub total: f64,
    pub paused: bool,
    /// Unix seconds when it began, the same for the whole break: a new value is a new break. Seeds the tricks.
    pub started: f64,
    /// `None` hides the idea with its Reroll and Surprise me.
    pub idea: Option<BreakIdea>,
    /// The background on every display, except the main one on a holiday. Changes during a `backdrops` test break.
    pub backdrop: Backdrop,
    /// The break colour as set; a holiday's own colours are in `holiday`.
    pub colors: Colors,
    /// The main display's film, today or simulated.
    pub holiday: Option<&'static Holiday>,
    /// Holiday surprises is on: the walkers may wear the season's hats, also on days without a film.
    pub holiday_hats: bool,
    /// `simulatedHoliday`, for the hats' own calendar.
    pub simulated_holiday: Option<String>,
    /// Show agents: the pet and the agents, on the main display only. Who they are comes from the agents' own list.
    pub show_agents: bool,
    pub party_mode: bool,
}

/// What a click on the break screen asks for. Escape asks for nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BreakAction {
    BackToWork,
    /// Pause, or Resume while paused.
    TogglePause,
    Snooze,
    Reroll,
    SurpriseMe,
}

/// SplitMix64: enough to pick an idea and a background.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn seeded(seed: u64) -> Rng {
        Rng(seed)
    }

    /// Seeded by the system, as every `HashMap` is.
    pub fn random() -> Rng {
        use std::hash::{BuildHasher, Hasher};
        Rng(std::hash::RandomState::new().build_hasher().finish())
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// `0..n`; `n` must not be 0.
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::from_unix;

    #[test]
    fn colours_read_presets_and_hex() {
        assert_eq!(rgb("#3FB8AF"), Some(0x3FB8AF));
        assert_eq!(rgb("3fb8af"), Some(0x3FB8AF));
        for bad in ["#3FB8A", "#3FB8AG", "", "+3FB8A", "##3FB8AF"] {
            assert_eq!(rgb(bad), None, "{bad}");
        }
        assert_eq!(hex(0x3FB8AF), "#3FB8AF");
        assert_eq!(hex(0x00000A), "#00000A");
        assert_eq!(Colors::of("amber").glow, 0xC27532);
        assert_eq!(Colors::of("ocean").bar, 0x62A8FF);
        assert_eq!(Colors::of("#000000"), Colors { glow: 0, bar: 0x595959 });
        assert_eq!(Colors::of("nonsense").glow, 0x6E52CF);
        assert_eq!(whiten(0xFFFFFF, 0.5), 0xFFFFFF);
        assert_eq!(whiten(0, 1.0), 0xFFFFFF);
    }

    #[test]
    fn backdrops_never_repeat_and_all_come_up() {
        assert_eq!(Collection::V1.backdrops().len() + Collection::V2.backdrops().len(), Backdrop::ALL.len());
        let mut rng = Rng::seeded(1);
        let mut last = None;
        for collection in Collection::ALL {
            let order = collection.backdrops();
            let mut seen = std::collections::HashSet::new();
            for _ in 0..256 {
                let next = collection.pick(last, &mut rng);
                assert_ne!(Some(next), last);
                assert!(order.contains(&next));
                seen.insert(next);
                last = Some(next);
            }
            assert_eq!(seen.len(), 7);
            assert_eq!(collection.preview(-1.0), order[0]);
            for i in 0..14 {
                let start = i as f64 * 5.0;
                assert_eq!(collection.preview(start), order[i % 7]);
                assert_eq!(collection.preview(start + 4.99), order[i % 7]);
            }
        }
        for b in Backdrop::ALL {
            assert_eq!(Backdrop::from_key(b.key()), Some(b));
        }
    }

    #[test]
    fn holidays_by_date() {
        // midnight UTC of a day, seconds after it
        let on = |y: i64, m: u32, d: u32, secs: f64, simulated: Option<&str>| {
            let day = crate::time::parse_iso8601(&format!("{y}-{m:02}-{d:02}T00:00:00Z")).unwrap();
            let at = from_unix(crate::time::unix_secs(day) + secs);
            Holiday::on(&Civil::at(at, 0), simulated).map(|h| h.name)
        };
        assert_eq!(on(2026, 10, 31, 0.0, None), None);
        assert_eq!(on(2026, 11, 26, 0.0, None), Some("thanksgiving"));
        assert_eq!(on(2025, 11, 27, 0.0, None), Some("thanksgiving"));
        // the latest and the earliest it can be
        assert_eq!(on(2024, 11, 28, 0.0, None), Some("thanksgiving"));
        assert_eq!(on(2024, 11, 21, 0.0, None), None);
        assert_eq!(on(2029, 11, 22, 0.0, None), Some("thanksgiving"));
        assert_eq!(on(2026, 11, 19, 0.0, None), None);
        assert_eq!(on(2026, 11, 27, 0.0, None), None);
        for year in [2026, 2027] {
            assert_eq!(on(year, 12, 24, -1.0, None), None);
            assert_eq!(on(year, 12, 24, 0.0, None), Some("christmas"));
            assert_eq!(on(year, 12, 26, -1.0, None), Some("christmas"));
            assert_eq!(on(year, 12, 26, 0.0, None), None);
        }
        assert_eq!(on(2026, 3, 3, 0.0, Some("thanksgiving")), Some("thanksgiving"));
        assert_eq!(on(2026, 3, 3, 0.0, Some("christmas")), Some("christmas"));
        assert_eq!(on(2026, 12, 25, 0.0, Some("nope")), None);
        // a short break plays the film's ending, also when the film loaded late
        assert_eq!(Holiday::start(25.8, 20.0), 25.8 - 20.0);
        assert_eq!(Holiday::start(25.8, 14.5), 25.8 - 14.5);
        assert_eq!(Holiday::start(25.8, 300.0), 0.0);
    }
}
