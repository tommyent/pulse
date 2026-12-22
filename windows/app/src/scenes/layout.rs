//! Where the break screen's words and buttons go. The Mac's stack (`Sources/Pulse/BreakViews.swift`) as numbers: the
//! widths come from the caller, who has measured the words, and the heights from the Mac's own font, so everything
//! lies where it does there whatever face draws it.

use super::tricks::{Area, Perch, PerchKind};
use eframe::egui::{Rect, Vec2, pos2, vec2};

/// The Mac's system font: a line's height above its baseline and in all, times the font's size.
const ASCENT: f32 = 0.967;
const LINE: f32 = 1.178;
/// A borderless button's row (Reroll, Surprise me) and a large button.
const ROW: f32 = 18.0;
pub const BUTTON: f32 = 28.0;
pub const BAR: f32 = 8.0;

/// The mockup's sizes, scaled to this screen.
pub fn scale(width: f32) -> f32 {
    (width / 1440.0).clamp(0.7, 1.3)
}

/// "4:59": what is left, a started second counting whole.
pub fn clock(seconds: f64) -> String {
    let t = seconds.max(0.0).ceil() as u64;
    format!("{}:{:02}", t / 60, t % 60)
}

/// The words' sizes at this screen's scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizes {
    pub title: f32,
    pub digits: f32,
    pub bar: f32,
    pub label: f32,
    pub idea: f32,
    pub idea_width: f32,
    /// Between the three buttons.
    pub gap: f32,
}

impl Sizes {
    pub fn new(s: f32, eclipse: bool) -> Self {
        let idea_width = if eclipse { 640.0 } else { 760.0 } * s;
        Self {
            title: 50.0 * s,
            digits: 172.0 * s,
            bar: 368.0 * s,
            label: 17.0 * s,
            idea: 22.0 * s,
            idea_width,
            gap: 16.0 * s,
        }
    }

    /// A holiday's band along the bottom.
    pub fn band(s: f32) -> Self {
        Self {
            title: 22.0 * s,
            digits: 92.0 * s,
            bar: 240.0 * s,
            label: 17.0 * s,
            idea: 19.0 * s,
            idea_width: 480.0 * s,
            gap: 16.0 * 0.85 * s,
        }
    }
}

/// The words' measured widths.
#[derive(Clone, Debug, Default)]
pub struct Widths {
    pub title: f32,
    pub clock: f32,
    pub label: f32,
    pub idea: Option<IdeaWidths>,
    pub buttons: [f32; 3],
}

#[derive(Clone, Debug)]
pub struct IdeaWidths {
    /// One per line, the sparkle and its space counted in the first.
    pub lines: Vec<f32>,
    pub reroll: f32,
    pub surprise: f32,
}

/// A line of words: its box, and the baseline they stand on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub rect: Rect,
    pub baseline: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IdeaPlace {
    pub lines: Vec<Line>,
    pub reroll: Rect,
    pub surprise: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub title: Line,
    pub clock: Line,
    /// `None` on the eclipse, whose ring is the bar.
    pub bar: Option<Rect>,
    pub label: Line,
    pub idea: Option<IdeaPlace>,
    pub buttons: [Rect; 3],
    /// What the agents may stand on and must keep clear of.
    pub perches: Vec<Perch>,
}

fn line(left: f32, top: f32, width: f32, font: f32) -> Line {
    let rect = Rect::from_min_size(pos2(left, top), vec2(width, font * LINE));
    Line { rect, baseline: top + font * ASCENT }
}

fn perch(kind: PerchKind, r: Rect) -> Perch {
    let [x, y, width, height] = [r.left(), r.top(), r.width(), r.height()].map(f64::from);
    Perch { kind, rect: Area::new(x, y, width, height) }
}

fn idea(w: &IdeaWidths, sizes: &Sizes, s: f32, center: f32, top: f32) -> IdeaPlace {
    let height = sizes.idea * LINE;
    let lines = (0_u8..).zip(&w.lines);
    let lines =
        lines.map(|(i, &width)| line(center - width / 2.0, top + f32::from(i) * height, width, sizes.idea)).collect();
    let top = top + w.lines.len() as f32 * height + 14.0 * s;
    let left = center - (w.reroll + 26.0 * s + w.surprise) / 2.0;
    IdeaPlace {
        lines,
        reroll: Rect::from_min_size(pos2(left, top), vec2(w.reroll, ROW)),
        surprise: Rect::from_min_size(pos2(left + w.reroll + 26.0 * s, top), vec2(w.surprise, ROW)),
    }
}

fn idea_height(w: &IdeaWidths, sizes: &Sizes, s: f32) -> f32 {
    w.lines.len() as f32 * sizes.idea * LINE + 14.0 * s + ROW
}

fn buttons(widths: [f32; 3], gap: f32, left: f32, top: f32) -> [Rect; 3] {
    let mut x = left;
    widths.map(|width| {
        let r = Rect::from_min_size(pos2(x, top), vec2(width, BUTTON));
        x += width + gap;
        r
    })
}

fn row(widths: [f32; 3], gap: f32) -> f32 {
    widths.iter().sum::<f32>() + 2.0 * gap
}

fn idea_perches(place: &IdeaPlace) -> [Perch; 2] {
    let words = place.lines.iter().fold(Rect::NOTHING, |all, l| all.union(l.rect));
    [perch(PerchKind::IdeaRow, words), perch(PerchKind::Text, place.reroll.union(place.surprise))]
}

impl Layout {
    /// One column in the middle of the screen.
    pub fn centered(size: Vec2, w: &Widths, eclipse: bool) -> Self {
        let s = scale(size.x);
        let sizes = Sizes::new(s, eclipse);
        let center = size.x / 2.0;
        let progress = if eclipse { 0.0 } else { sizes.digits * 0.27 + BAR };
        let idea_part = w.idea.as_ref().map_or(0.0, |i| 46.0 * s + idea_height(i, &sizes, s));
        let height = (sizes.title + sizes.digits + sizes.label) * LINE
            + (34.0 + 20.0 + 72.0) * s
            + progress
            + idea_part
            + BUTTON;
        let top = (size.y - height) / 2.0;

        let title = line(center - w.title / 2.0, top, w.title, sizes.title);
        let clock_top = title.rect.bottom() + 34.0 * s;
        let clock = line(center - w.clock / 2.0, clock_top, w.clock, sizes.digits);
        let bar = (!eclipse).then(|| {
            let top = clock.rect.bottom() + sizes.digits * 0.27;
            Rect::from_min_size(pos2(center - sizes.bar / 2.0, top), vec2(sizes.bar, BAR))
        });
        let label_top = clock.rect.bottom() + progress + 20.0 * s;
        let label = line(center - w.label / 2.0, label_top, w.label, sizes.label);
        let place = w.idea.as_ref().map(|i| idea(i, &sizes, s, center, label.rect.bottom() + 46.0 * s));
        let buttons = buttons(w.buttons, sizes.gap, center - row(w.buttons, sizes.gap) / 2.0, top + height - BUTTON);

        let words = bar.map_or(clock.rect, |bar| clock.rect.union(bar));
        let mut perches = vec![perch(PerchKind::Text, title.rect), perch(PerchKind::Text, words)];
        perches.extend(place.iter().flat_map(idea_perches));
        perches.extend(buttons.map(|b| perch(PerchKind::Button, b)));
        Self { title, clock, bar, label, idea: place, buttons, perches }
    }

    /// On a holiday: a band along the bottom, above the pets' floor, so the film's story plays uncovered over it.
    pub fn band(size: Vec2, w: &Widths) -> Self {
        let s = scale(size.x);
        let sizes = Sizes::band(s);
        let (left, right) = (60.0 * s, size.x - 60.0 * s);
        let bottom = size.y - size.x * 0.095;
        let progress = sizes.digits * 0.27 + BAR;
        let height = (sizes.title + sizes.digits + sizes.label) * LINE + (6.0 + 12.0) * s + progress;

        let title = line(left, bottom - height, w.title, sizes.title);
        let clock = line(left, title.rect.bottom() + 6.0 * s, w.clock, sizes.digits);
        let bar = Rect::from_min_size(pos2(left, clock.rect.bottom() + sizes.digits * 0.27), vec2(sizes.bar, BAR));
        let label = line(left, bar.bottom() + 12.0 * s, w.label, sizes.label);
        let place = w.idea.as_ref().map(|i| idea(i, &sizes, s, size.x / 2.0, bottom - idea_height(i, &sizes, s)));
        let buttons = buttons(w.buttons, sizes.gap, right - row(w.buttons, sizes.gap), bottom - BUTTON);

        let words = title.rect.union(clock.rect).union(bar).union(label.rect);
        let mut perches = vec![perch(PerchKind::Text, words)];
        perches.extend(place.iter().flat_map(idea_perches));
        perches.extend(buttons.map(|b| perch(PerchKind::Button, b)));
        Self { title, clock, bar: Some(bar), label, idea: place, buttons, perches }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Mac's break screen on a 1710 by 1107 point display, with the widths its words have there.
    fn mac() -> (Vec2, Widths) {
        let idea = IdeaWidths { lines: vec![612.0], reroll: 55.0, surprise: 96.0 };
        let widths =
            Widths { title: 498.0, clock: 412.0, label: 162.0, idea: Some(idea), buttons: [108.5, 84.0, 110.0] };
        (vec2(1710.0, 1107.0), widths)
    }

    #[track_caller]
    fn near(got: f32, mac: f32) {
        assert!((got - mac).abs() <= 1.0, "{got} is not the Mac's {mac}");
    }

    /// Measured, to half a point, in a picture of the Mac's screen.
    #[test]
    fn everything_lies_where_the_mac_has_it() {
        let (size, widths) = mac();
        let l = Layout::centered(size, &widths, false);
        near(l.title.baseline, 262.6);
        near(l.clock.baseline, 513.0);
        let bar = l.bar.unwrap();
        near(bar.top(), 611.5);
        near(bar.left(), 636.5);
        near(bar.right(), 1073.5);
        near(l.label.baseline, 664.0);
        let idea = l.idea.unwrap();
        near(idea.lines[0].baseline, 747.5);
        near(idea.reroll.center().y, 779.0);
        let left_edges = [685.0, 812.5, 915.5];
        for (button, left) in l.buttons.iter().zip(left_edges) {
            near(button.top(), 873.0);
            near(button.bottom(), 901.0);
            near(button.left(), left);
        }
    }

    #[test]
    fn a_hidden_idea_or_bar_takes_its_space_with_it() {
        let (size, mut widths) = mac();
        let s = scale(size.x);
        let gap = |l: &Layout| l.buttons[0].top() - l.label.rect.bottom();
        let shown = Layout::centered(size, &widths, false);
        let eclipse = Layout::centered(size, &widths, true);
        assert_eq!(eclipse.bar, None);
        near(eclipse.label.rect.top() - eclipse.clock.rect.bottom(), 20.0 * s);
        widths.idea = None;
        let hidden = Layout::centered(size, &widths, false);
        near(gap(&hidden), 72.0 * s);
        assert!(gap(&shown) > gap(&hidden) + 46.0 * s);
        for l in [&shown, &eclipse, &hidden] {
            near(l.title.rect.top(), size.y - l.buttons[0].bottom());
        }
    }

    #[test]
    fn a_holidays_band_stays_low_and_clear_of_the_floor() {
        let (_, mut widths) = mac();
        widths.clock = 220.0;
        let size = vec2(1440.0, 900.0);
        let l = Layout::band(size, &widths);
        let bottom = 900.0 - 136.8;
        near(l.label.rect.bottom(), bottom);
        near(l.idea.as_ref().unwrap().reroll.bottom(), bottom);
        assert_eq!(l.buttons.map(|b| b.bottom()), [bottom; 3]);
        near(l.buttons[2].right(), 1380.0);
        near(l.title.rect.left(), 60.0);
        near(l.bar.unwrap().right(), 300.0);
        // 22, 92 and 17 point lines, the bar and the gaps
        near(l.title.rect.top(), bottom - (131.0 * 1.178 + 18.0 + 24.84 + 8.0));
        assert!(l.title.rect.top() > 450.0, "the film's upper half stays uncovered");
    }

    #[test]
    fn the_agents_know_buttons_from_words() {
        let (size, widths) = mac();
        let kinds = |l: Layout| l.perches.iter().map(|p| p.kind).collect::<Vec<_>>();
        use PerchKind::*;
        let below = [IdeaRow, Text, Button, Button, Button];
        assert_eq!(kinds(Layout::centered(size, &widths, false)), [&[Text, Text][..], &below].concat());
        assert_eq!(kinds(Layout::band(size, &widths)), [&[Text][..], &below].concat());
    }

    #[test]
    fn sizes_follow_the_screen_within_bounds() {
        assert_eq!([800.0, 1440.0, 1728.0, 3840.0].map(scale), [0.7, 1.0, 1.2, 1.3]);
        assert_eq!([299.2, 60.0, 9.01, 0.0, -1.0].map(clock), ["5:00", "1:00", "0:10", "0:00", "0:00"]);
    }
}
