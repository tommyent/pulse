//! What a chosen theme gives the rest of the app: a `dock::Look` whose palette carries the theme.

use super::wallpaper::Backdrop;
use crate::dock::Look;
use crate::palette::Palette;
use pulse_core::themes::{Appearance, ColorScheme, Skin, Theme};
use std::sync::Mutex;

/// A theme as it's drawn now, with Windows' own settings and the wallpaper's words worked in.
#[derive(Debug, PartialEq)]
pub struct Dress {
    pub skin: Skin,
    /// The wallpaper under the panels, at a finish. `None`: the theme's own surface.
    pub backdrop: Option<Backdrop>,
}

/// One mode's look.
#[derive(Clone, Copy, Debug)]
pub enum Side {
    Windows,
    Gloss,
    Theme(&'static Dress),
}

impl PartialEq for Side {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Side::Theme(a), Side::Theme(b)) => std::ptr::eq(*a, *b),
            (Side::Windows, Side::Windows) | (Side::Gloss, Side::Gloss) => true,
            _ => false,
        }
    }
}

impl Side {
    pub fn palette(self, dark: bool) -> Palette {
        match self {
            Side::Windows => Palette::of(Look::Windows, dark),
            Side::Gloss => Palette::of(Look::Classic, dark),
            Side::Theme(dress) => Palette::dressed(dress),
        }
    }
}

/// The light look and the dark one, each with its palette.
#[derive(Clone, Copy)]
pub struct Worn {
    sides: [Side; 2],
    pub light: Palette,
    pub dark: Palette,
}

impl std::fmt::Debug for Worn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.sides.fmt(f)
    }
}

impl PartialEq for Worn {
    fn eq(&self, other: &Self) -> bool {
        self.sides == other.sides
    }
}

/// Keeps one copy of each different value for as long as the app runs, so a `Look` stays a plain value to pass around.
// shortcut: never freed, about 3 KB for each version of a theme drawn; free them if themes are ever edited by the thousand.
fn keep<T: PartialEq>(all: &'static Mutex<Vec<&'static T>>, value: T) -> &'static T {
    let mut all = all.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(kept) = all.iter().find(|kept| ***kept == value) {
        return kept;
    }
    let kept = Box::leak(Box::new(value));
    all.push(kept);
    kept
}

/// What Windows' own settings ask of every look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Comfort {
    /// "Transparency effects" is on.
    pub transparency: bool,
    /// A contrast theme is in use.
    pub contrast: bool,
}

impl Default for Comfort {
    fn default() -> Self {
        Self { transparency: true, contrast: false }
    }
}

/// `backdrop` is what's known of the look's wallpaper; it isn't asked for a look without one.
pub fn side(
    chosen: &Appearance,
    scheme: ColorScheme,
    themes: &[Theme],
    comfort: Comfort,
    backdrop: &dyn Fn(ColorScheme) -> Option<Backdrop>,
) -> Side {
    let Some(theme) = chosen.theme(scheme, themes) else { return Side::Windows };
    if theme.id == "classic-solid" {
        return Side::Gloss;
    }
    let mut skin = theme.file.look.clone();
    let level = chosen.level_for(Some(theme));
    let backdrop = if level.is_some() && comfort.transparency { backdrop(scheme) } else { None };
    if level.is_some() {
        skin.groove = None; // a finish is flat
    }
    if !comfort.transparency || (level.is_some() && backdrop.is_none()) {
        skin.glass = None;
    }
    if let Some(backdrop) = &backdrop {
        skin = skin.reading(&backdrop.reading);
    }
    if comfort.contrast {
        skin = skin.increased_contrast();
    }
    static ALL: Mutex<Vec<&'static Dress>> = Mutex::new(Vec::new());
    Side::Theme(keep(&ALL, Dress { skin, backdrop }))
}

/// The look that draws what's chosen.
pub fn look(
    chosen: &Appearance,
    themes: &[Theme],
    comfort: Comfort,
    backdrop: &dyn Fn(ColorScheme) -> Option<Backdrop>,
) -> Look {
    let sides = [ColorScheme::Light, ColorScheme::Dark].map(|s| side(chosen, s, themes, comfort, backdrop));
    if sides == [Side::Windows; 2] {
        return Look::Windows;
    }
    if sides == [Side::Gloss; 2] {
        return Look::Classic; // as it was before there were themes
    }
    static ALL: Mutex<Vec<&'static Worn>> = Mutex::new(Vec::new());
    let worn = Worn { sides, light: sides[0].palette(false), dark: sides[1].palette(true) };
    Look::Themes(keep(&ALL, worn))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use pulse_core::themes::built_ins;
    use pulse_core::themes::glass::GlassLevel;

    /// A built-in worn in both modes, or in the one it fits with the Windows look in the other.
    pub fn wearing(id: &str) -> Look {
        let mut chosen = Appearance::default();
        for scheme in [ColorScheme::Light, ColorScheme::Dark] {
            if pulse_core::themes::built_in(id).unwrap().file.appearance.fits(scheme) {
                chosen.choose(scheme, Some(id));
            }
        }
        look(&chosen, built_ins(), Comfort::default(), &|_| None)
    }

    /// A dark theme at a finish, its wallpaper ready.
    pub fn finished(level: GlassLevel) -> Look {
        let grey = pulse_core::themes::glass::Picture::new(40, 40, [90, 90, 90, 255].repeat(1600)).unwrap();
        let backdrop = Backdrop::new(&std::sync::Arc::new(grey), Default::default(), level);
        let mut chosen = Appearance::default();
        chosen.choose(ColorScheme::Dark, Some("synthwave-chrome"));
        chosen.level = Some(level);
        look(&chosen, built_ins(), Comfort::default(), &|_| backdrop.clone())
    }

    #[test]
    fn each_mode_has_its_own_palette_and_the_windows_look_stays_itself() {
        let mut chosen = Appearance::default();
        let made = |chosen: &Appearance| look(chosen, built_ins(), Comfort::default(), &|_| None);
        assert_eq!(made(&chosen), Look::Windows);
        chosen.choose(ColorScheme::Dark, Some("synthwave-chrome"));
        let mixed = made(&chosen);
        assert_eq!(mixed, made(&chosen), "the same choice is the same look");
        let windows = Palette::of(Look::Windows, false);
        assert_eq!(Palette::of(mixed, false).surface, windows.surface);
        let theme = &pulse_core::themes::built_in("synthwave-chrome").unwrap().file.look;
        assert_eq!(Palette::of(mixed, true).surface, crate::palette::rgba(theme.ground().srgb8()).to_opaque());
        chosen.choose(ColorScheme::Dark, Some("classic-solid"));
        let gloss = Palette::of(made(&chosen), true);
        assert_eq!(gloss.surface, Palette::of(Look::Classic, true).surface);
        assert!(gloss.dress.is_none(), "Gloss is drawn as it was");
    }

    #[test]
    fn wallpaper_ink_stays_readable_on_solid_windows() {
        for (id, scheme, grey) in [("classic-glass", ColorScheme::Dark, 255), ("groove-white", ColorScheme::Light, 0)] {
            let picture =
                pulse_core::themes::glass::Picture::new(40, 40, [grey, grey, grey, 255].repeat(1600)).unwrap();
            let picture = std::sync::Arc::new(picture);
            let level = GlassLevel::Liquid;
            let mut chosen = Appearance { level: Some(level), ..Default::default() };
            chosen.choose(scheme, Some(id));
            let side = side(&chosen, scheme, built_ins(), Comfort::default(), &|_| {
                Backdrop::new(&picture, Default::default(), level)
            });
            let palette = side.palette(scheme == ColorScheme::Dark);
            assert_eq!(palette.light(), grey == 255, "ink follows the picture");
            for background in [palette.surface, palette.group, palette.control] {
                let contrast = crate::palette::tests::contrast(palette.primary, background);
                assert!(contrast >= 4.5, "{id}: {:?} on {background:?}", palette.primary);
            }
        }
    }

    #[test]
    fn windows_settings_make_glass_solid_and_words_plain() {
        let mut chosen = Appearance::default();
        chosen.choose(ColorScheme::Dark, Some("classic-glass"));
        let glass = |chosen: &Appearance, comfort| {
            Palette::of(look(chosen, built_ins(), comfort, &|_| None), true).dress.unwrap().skin.glass
        };
        assert_eq!(glass(&chosen, Comfort::default()), Some(true));
        assert_eq!(glass(&chosen, Comfort { transparency: false, contrast: false }), None);
        chosen.level = Some(GlassLevel::Frosted);
        assert_eq!(glass(&chosen, Comfort::default()), None, "solid until its wallpaper is ready");
        chosen.level = None;
        chosen.choose(ColorScheme::Dark, Some("groove"));
        let palette =
            Palette::of(look(&chosen, built_ins(), Comfort { transparency: true, contrast: true }, &|_| None), true);
        assert_eq!(palette.secondary, crate::palette::TEXTURE_TINT);
    }
}
