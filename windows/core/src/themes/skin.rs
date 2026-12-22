//! A theme's look as its file holds it: the Mac's `Skin.swift` without the drawing. Colours are strings, shadows are
//! `[x, y, blur, colour, opacity]`, sizes are numbers.

use super::ColorScheme;

/// A colour as a string: hex ("#RRGGBB", "#RRGGBBAA"), or components from 0 to 1 ("r,g,b" or "r,g,b,a"). Either may
/// follow "srgb:" (the default) or "p3:" (Display P3).
#[derive(Clone, Debug)]
pub struct SkinColor {
    /// As written, hex or not.
    pub text: String,
    /// Red, green, blue and alpha, 0 to 1, in the colour's own space.
    pub components: [f64; 4],
    pub p3: bool,
}

impl PartialEq for SkinColor {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

/// sRGB's transfer curve, which Display P3 shares, carried on below 0 for colours outside sRGB.
pub(crate) fn decode(v: f64) -> f64 {
    if v < 0.0 {
        -decode(-v)
    } else if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub(crate) fn encode(v: f64) -> f64 {
    if v < 0.0 {
        -encode(-v)
    } else if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// Swift's `Double(String)` also reads C's hex floats ("0x1.8p-1"); Rust's parser reads the rest of what it reads.
fn number(text: &str) -> Option<f64> {
    let (negative, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let Some(hex) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) else { return text.parse().ok() };
    let (mantissa, power) = match hex.split_once(['p', 'P']) {
        Some((m, p)) => (m, p.parse::<i32>().ok()?),
        None => (hex, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if whole.len() + fraction.len() == 0 {
        return None;
    }
    let mut value = 0.0;
    for c in whole.chars().chain(fraction.chars()) {
        value = value * 16.0 + c.to_digit(16)? as f64;
    }
    value *= 2f64.powi(power.saturating_sub(4 * fraction.len() as i32));
    Some(if negative { -value } else { value })
}

impl SkinColor {
    pub fn parse(text: &str) -> Option<SkinColor> {
        let (p3, body) = match text.strip_prefix("p3:") {
            Some(body) => (true, body),
            None => (false, text.strip_prefix("srgb:").unwrap_or(text)),
        };
        let mut components = [0.0, 0.0, 0.0, 1.0];
        if let Some(digits) = body.strip_prefix('#') {
            if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            for (i, c) in components.iter_mut().enumerate().take(digits.len() / 2) {
                *c = u8::from_str_radix(&digits[2 * i..2 * i + 2], 16).ok()? as f64 / 255.0;
            }
        } else {
            let parts: Vec<&str> = body.split(',').collect();
            if !matches!(parts.len(), 3 | 4) {
                return None;
            }
            for (c, part) in components.iter_mut().zip(parts) {
                // Spaces, not line breaks.
                let part = part.trim_matches(|c: char| {
                    c.is_whitespace() && !matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
                });
                *c = number(part).filter(|v| (0.0..=1.0).contains(v))?;
            }
        }
        Some(SkinColor { text: text.to_owned(), components, p3 })
    }

    pub fn alpha(&self) -> f64 {
        self.components[3]
    }

    /// Linear light with sRGB's primaries, nothing clamped (a Display P3 red has a red past 1).
    pub fn linear(&self) -> [f64; 3] {
        let [r, g, b, _] = self.components;
        let [r, g, b] = [decode(r), decode(g), decode(b)];
        if !self.p3 {
            return [r, g, b];
        }
        [1.2249401 * r - 0.2249404 * g, -0.0420569 * r + 1.0420571 * g, -0.0196376 * r - 0.0786361 * g + 1.0982735 * b]
    }

    /// The nearest sRGB colour, 8 bits a channel, alpha last and not multiplied in: what the app draws with.
    pub fn srgb8(&self) -> [u8; 4] {
        let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let [r, g, b] = self.linear().map(|v| byte(encode(v)));
        [r, g, b, byte(self.alpha())]
    }

    /// WCAG's relative luminance, alpha left out.
    pub fn luminance(&self) -> f64 {
        let y = if self.p3 { [0.2290, 0.6917, 0.0793] } else { [0.2126, 0.7152, 0.0722] };
        (0..3).map(|i| decode(self.components[i]) * y[i]).sum()
    }
}

/// An offset, a CSS blur (twice a Gaussian's sigma) and a colour at an opacity.
#[derive(Clone, Debug, PartialEq)]
pub struct SkinShadow {
    pub x: f64,
    pub y: f64,
    pub blur: f64,
    /// `None` for "accent", the ring's own colour.
    pub colour: Option<SkinColor>,
    pub opacity: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Accents {
    pub claude: SkinColor,
    pub codex: SkinColor,
    pub grok: SkinColor,
    pub antigravity: SkinColor,
    /// An account's later pool of models (Antigravity's Claude and GPT).
    pub antigravity2: SkinColor,
    /// The battery ring at a normal charge; `None`: the system's green.
    pub battery: Option<SkinColor>,
    /// The countdown ring for the default break colour; `None`: the colour the break settings give.
    pub break_bar: Option<SkinColor>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ink {
    /// `None`: white on a dark theme, black on a light one.
    pub primary: Option<SkinColor>,
    pub secondary: SkinColor,
    /// Near a limit, a critical battery; `None`: the system's red.
    pub alert: Option<SkinColor>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Skin {
    pub accents: Accents,
    /// A flat panel.
    pub surface: SkinColor,
    /// A flat theme's empty ring.
    pub track: SkinColor,
    pub ink: Ink,
    /// The opacity of a ring and number from an earlier refresh.
    pub stale: f64,
    /// `Some(true)`: a flat look's panels are untinted dark glass instead of `surface` (Glass).
    pub glass: Option<bool>,
    /// `Some(false)`: no top-left gloss on a flat look (Flat).
    pub gloss: Option<bool>,
    /// An even 1 pt edge in this colour instead of the lit rim (Flat).
    pub border: Option<SkinColor>,
    /// `None`: a flat theme.
    pub groove: Option<Box<Groove>>,
}

/// The sculpted look. Ring values are in ring units, where 100 is the ring's size.
#[derive(Clone, Debug, PartialEq)]
pub struct Groove {
    pub slab: SkinColor,
    pub slab_top: SkinColor,
    pub slab_bottom: SkinColor,
    pub grain: f64,
    pub raise: Vec<SkinShadow>,
    pub drop: Vec<SkinShadow>,
    pub outer: Track,
    pub inner: Track,
    pub hub_single: f64,
    pub hub_double: f64,
    pub floor: SkinColor,
    pub face: SkinColor,
    pub face_top: SkinColor,
    pub face_bottom: SkinColor,
    pub press_lip: SkinShadow,
    pub press_inner: Vec<SkinShadow>,
    /// The colour's own glow up the channel's far wall.
    pub tube_bleed: SkinShadow,
    pub tube_inner: SkinShadow,
    /// The wall's shadow across the colour.
    pub wall: Option<SkinShadow>,
    pub dome: Vec<SkinShadow>,
    pub bubble_drop: SkinShadow,
    pub bubble_inner: Vec<SkinShadow>,
    pub logo_drop: Vec<SkinShadow>,
    pub logo_inner: Vec<SkinShadow>,
    /// Marks on a ring's hub.
    pub on_face: SkinColor,
    /// Embossed text, in ems of its size.
    pub type_: Vec<SkinShadow>,
    /// Raised icons, in points.
    pub glyph: Vec<SkinShadow>,
    pub bar_slot: f64,
    pub bar_fill: f64,
    pub bar_radius: f64,
    pub bar_floor: SkinColor,
    pub bar_press: Vec<SkinShadow>,
    pub bar_lip: SkinShadow,
    pub fill_inner: Vec<SkinShadow>,
    pub fill_drop: SkinShadow,
    /// A later window's bar is its colour halfway to this.
    pub second_bar_ground: SkinColor,
    /// A dark puck each ring sits in, pressed into a light slab.
    pub porthole: Option<Porthole>,
    /// The agents' discs; `None`: the hub's face lifted 9% toward white.
    pub bubble: Option<SkinColor>,
    /// "+3" on a disc; `None`: light grey.
    pub bubble_ink: Option<SkinColor>,
    /// The cap disc's well; `None`: the floor lifted 16% toward white.
    pub disc_well: Option<SkinColor>,
    /// The cap disc's level; `None`: white.
    pub disc_ink: Option<SkinColor>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Track {
    pub radius: f64,
    pub channel: f64,
    pub tube: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Porthole {
    pub radius: f64,
    pub lip: SkinShadow,
    pub inner: Vec<SkinShadow>,
}

impl Skin {
    /// The slab's colour, or a flat theme's surface.
    pub fn ground(&self) -> &SkinColor {
        self.groove.as_ref().map_or(&self.surface, |g| &g.slab)
    }

    /// Whether the panels read as light: the scheme of a theme for either mode.
    pub(crate) fn ground_scheme(&self) -> ColorScheme {
        if self.ground().luminance() > 0.18 { ColorScheme::Light } else { ColorScheme::Dark }
    }

    /// The look under a Windows contrast theme, the Mac's under Increase Contrast: black or white ink, no wall shadow,
    /// and Pulse's full colours on a dark floor. A flat theme stays as it is.
    pub fn increased_contrast(&self) -> Skin {
        let mut skin = self.clone();
        let Some(g) = skin.groove.as_mut() else { return skin };
        let on = |ground: &SkinColor| {
            SkinColor::parse(if ground.luminance() > 0.18 { "#000000" } else { "#FFFFFF" }).expect("black or white")
        };
        g.wall = None;
        g.on_face = on(&g.face);
        g.bubble_ink = g.bubble_ink.is_some().then(|| on(g.bubble.as_ref().unwrap_or(&g.face)));
        let text = on(&g.slab);
        if g.floor.luminance() < 0.18 {
            skin.accents = super::built_in("classic-solid").expect("Gloss is built in").file.look.accents.clone();
        }
        skin.ink = Ink { primary: Some(text.clone()), secondary: text, alert: skin.ink.alert };
        skin
    }

    /// The break screen's words are white, so a light theme's break lies on Gloss's dark ground instead.
    pub fn break_ground(&self) -> &Skin {
        if self.glass != Some(true) && self.ground_scheme() == ColorScheme::Light {
            &super::built_in("classic-solid").expect("Gloss is built in").file.look
        } else {
            self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn increased_contrast_is_black_or_white_on_the_same_slab() {
        let look = |id| super::super::built_in(id).unwrap().file.look.clone();
        for (id, ink) in [("groove", "#FFFFFF"), ("groove-black", "#000000"), ("groove-white", "#000000")] {
            let (plain, more) = (look(id), look(id).increased_contrast());
            let (before, after) = (plain.groove.as_ref().unwrap(), more.groove.as_ref().unwrap());
            assert_eq!((more.ink.primary.unwrap().text.as_str(), more.ink.secondary.text.as_str()), (ink, ink), "{id}");
            assert_eq!((&after.slab, &after.wall, &more.ink.alert), (&before.slab, &None, &plain.ink.alert), "{id}");
            assert_eq!(after.bubble_ink.is_some(), before.bubble_ink.is_some(), "{id}");
            let full = before.floor.luminance() < 0.18;
            assert_eq!(more.accents, if full { look("classic-solid").accents } else { plain.accents }, "{id}");
        }
        assert_eq!(look("flat").increased_contrast(), look("flat"));
    }

    #[test]
    fn display_p3_becomes_the_nearest_srgb() {
        assert_eq!(SkinColor::parse("#12345680").unwrap().srgb8(), [0x12, 0x34, 0x56, 0x80]);
        assert_eq!(SkinColor::parse("p3:1,1,1").unwrap().srgb8(), [255, 255, 255, 255]);
        // Claude's orange lies outside sRGB: red stops at full, green and blue move.
        let [r, g, b, _] = SkinColor::parse("p3:1,0.40,0.16").unwrap().srgb8();
        assert!(r == 255 && (80..100).contains(&g) && b < 40, "{r} {g} {b}");
        for v in [-0.2, 0.0, 0.02, 0.5, 1.0, 1.2] {
            assert!((decode(encode(v)) - v).abs() < 1e-6, "{v}");
        }
    }
}
