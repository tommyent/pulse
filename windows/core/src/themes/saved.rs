//! What Settings › Appearance saves, and the theme it comes to: the Mac's `ThemeChoice` and the appearance part of
//! `AppState.Persisted`, under the same keys.

use super::glass::{GlassLevel, WallpaperCrop};
use super::{ColorScheme, Theme, built_in};
use crate::json::Json;

/// When Pulse is light or dark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Auto,
    Light,
    Dark,
}

/// One look: the light one or the dark one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    /// A theme's id. `None`: the Windows look, which only Pulse for Windows has and which is no theme file.
    pub theme: Option<String>,
    /// `None`: the desktop picture, or Pulse's; "pulse"; or a file in the Wallpapers folder.
    wallpaper: Option<String>,
    pub crop: WallpaperCrop,
}

impl Look {
    pub fn wallpaper(&self) -> Option<&str> {
        self.wallpaper.as_deref()
    }

    /// Another picture starts from its middle.
    pub fn set_wallpaper(&mut self, wallpaper: Option<String>) {
        if self.wallpaper != wallpaper {
            self.wallpaper = wallpaper;
            self.crop = WallpaperCrop::default();
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Appearance {
    pub mode: Mode,
    pub light: Look,
    pub dark: Look,
    /// The fallback is Glass, not Gloss: it draws in a look whose theme Pulse doesn't have or that doesn't fit it.
    pub glass_fallback: bool,
    /// The finish of both looks; `None`: each theme's own.
    pub level: Option<GlassLevel>,
}

impl Appearance {
    pub fn look(&self, scheme: ColorScheme) -> &Look {
        if scheme == ColorScheme::Light { &self.light } else { &self.dark }
    }

    pub fn look_mut(&mut self, scheme: ColorScheme) -> &mut Look {
        if scheme == ColorScheme::Light { &mut self.light } else { &mut self.dark }
    }

    /// The mode in effect: Windows' in Auto, else the one pinned.
    pub fn scheme(&self, system: ColorScheme) -> ColorScheme {
        match self.mode {
            Mode::Auto => system,
            Mode::Light => ColorScheme::Light,
            Mode::Dark => ColorScheme::Dark,
        }
    }

    fn fallback(&self) -> &'static Theme {
        built_in(if self.glass_fallback { "classic-glass" } else { "classic-solid" })
            .expect("Glass and Gloss are built in")
    }

    /// What a look draws: its theme if Pulse has it and it fits, else the fallback. `None`: the Windows look.
    pub fn theme<'a>(&self, scheme: ColorScheme, themes: &'a [Theme]) -> Option<&'a Theme> {
        let id = self.look(scheme).theme.as_ref()?;
        Some(themes.iter().find(|t| t.id == *id && t.file.appearance.fits(scheme)).unwrap_or_else(|| self.fallback()))
    }

    /// The finish a look draws with: none on the Windows look or on Gloss, which are opaque.
    pub fn level_for(&self, theme: Option<&Theme>) -> Option<GlassLevel> {
        self.level.filter(|_| theme.is_some_and(|t| t.id != "classic-solid"))
    }

    pub fn choose(&mut self, scheme: ColorScheme, theme: Option<&str>) {
        self.look_mut(scheme).theme = theme.map(str::to_owned);
        match theme {
            Some("classic-glass") => self.glass_fallback = true,
            Some("classic-solid") => self.glass_fallback = false,
            _ => {}
        }
    }

    /// The built-in that takes over from a removed theme, once it's gone.
    pub fn replacement(&self) -> &'static Theme {
        self.fallback()
    }

    pub fn replace_removed(&mut self, id: &str) {
        let replacement = self.replacement().id.clone();
        for look in [&mut self.light, &mut self.dark] {
            if look.theme.as_deref() == Some(id) {
                look.theme = Some(replacement.clone());
            }
        }
    }

    /// Lenient, as the Mac: a value this version can't read costs only that value.
    pub fn from_json(json: &Json) -> Self {
        let text = |key: &str| json.get(key).as_str().map(str::to_owned);
        let look = |name: &str| {
            let focus = json.get(&format!("railFocus{name}")).items();
            let focus = match (focus.first().and_then(Json::as_f64), focus.get(1).and_then(Json::as_f64)) {
                (Some(x), Some(y)) => (x, y),
                _ => WallpaperCrop::MIDDLE,
            };
            let zoom = json.get(&format!("railZoom{name}")).as_f64().unwrap_or(1.0);
            let rotated = json.get(&format!("railRotated{name}")).as_bool().unwrap_or(false);
            Look {
                theme: text(&format!("{}Theme", name.to_lowercase())),
                wallpaper: text(&format!("wallpaper{name}")),
                crop: WallpaperCrop::new(focus, zoom, rotated),
            }
        };
        Self {
            mode: match json.get("mode").as_str() {
                Some("light") => Mode::Light,
                Some("dark") => Mode::Dark,
                _ => Mode::Auto,
            },
            light: look("Light"),
            dark: look("Dark"),
            glass_fallback: json.get("appearance").as_str() == Some("glass"),
            level: GlassLevel::ALL.into_iter().find(|l| json.get("glassLevel").as_str() == Some(l.key())),
        }
    }

    pub fn to_json(&self) -> Json {
        let mut members: Vec<(String, Json)> = vec![
            (
                "mode".into(),
                match self.mode {
                    Mode::Auto => "auto",
                    Mode::Light => "light",
                    Mode::Dark => "dark",
                }
                .into(),
            ),
            ("appearance".into(), if self.glass_fallback { "glass" } else { "solid" }.into()),
        ];
        members.extend(self.level.map(|l| ("glassLevel".into(), l.key().into())));
        for (name, look) in [("Light", &self.light), ("Dark", &self.dark)] {
            members.extend(look.theme.as_deref().map(|t| (format!("{}Theme", name.to_lowercase()), t.into())));
            members.extend(look.wallpaper().map(|w| (format!("wallpaper{name}"), w.into())));
            let crop = &look.crop;
            if crop.focus != WallpaperCrop::MIDDLE {
                members.push((format!("railFocus{name}"), Json::Array(vec![crop.focus.0.into(), crop.focus.1.into()])));
            }
            if crop.zoom() != 1.0 {
                members.push((format!("railZoom{name}"), crop.zoom().into()));
            }
            if crop.rotated {
                members.push((format!("railRotated{name}"), true.into()));
            }
        }
        Json::Object(members)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themes::built_ins;
    use ColorScheme::{Dark, Light};

    fn drawn(a: &Appearance, scheme: ColorScheme) -> Option<&str> {
        a.theme(scheme, built_ins()).map(|t| t.id.as_str())
    }

    #[test]
    fn each_mode_draws_its_look() {
        let mut a = Appearance::default();
        assert_eq!((drawn(&a, Light), drawn(&a, Dark)), (None, None), "the Windows look until another is chosen");
        a.choose(Light, Some("groove-white"));
        a.choose(Dark, Some("groove"));
        assert_eq!((drawn(&a, Light), drawn(&a, Dark)), (Some("groove-white"), Some("groove")));
        assert_eq!((a.scheme(Light), a.scheme(Dark)), (Light, Dark));
        a.mode = Mode::Light;
        assert_eq!(a.scheme(Dark), Light);
    }

    #[test]
    fn a_theme_that_is_gone_or_does_not_fit_draws_the_fallback() {
        let mut a = Appearance::default();
        a.choose(Light, Some("groove"));
        a.choose(Dark, Some("gone"));
        assert_eq!((drawn(&a, Light), drawn(&a, Dark)), (Some("classic-solid"), Some("classic-solid")));
        a.choose(Dark, Some("classic-glass"));
        a.choose(Dark, Some("groove-white"));
        assert_eq!((drawn(&a, Light), drawn(&a, Dark)), (Some("classic-glass"), Some("classic-glass")));
        a.choose(Light, Some("mine"));
        a.choose(Dark, Some("mine"));
        a.replace_removed("mine");
        assert_eq!((a.light.theme.as_deref(), a.dark.theme.as_deref()), (Some("classic-glass"), Some("classic-glass")));
    }

    #[test]
    fn opaque_looks_take_no_finish() {
        let a = Appearance { level: Some(GlassLevel::Frosted), ..Default::default() };
        assert_eq!(a.level_for(None), None);
        assert_eq!(a.level_for(built_in("classic-solid")), None);
        assert_eq!(a.level_for(built_in("flat")), Some(GlassLevel::Frosted));
    }

    #[test]
    fn it_survives_a_save_and_a_value_from_a_newer_pulse() {
        let mut a = Appearance { mode: Mode::Dark, level: Some(GlassLevel::Liquid), ..Default::default() };
        a.choose(Light, Some("classic-glass"));
        a.light.set_wallpaper(Some("light-1.jpg".into()));
        a.light.crop = WallpaperCrop::new((0.25, 0.75), 2.0, true);
        assert_eq!(Appearance::from_json(&Json::parse(&a.to_json().to_pretty()).unwrap()), a);
        assert_eq!(Appearance::from_json(&Json::Null), Appearance::default());
        let newer =
            r#"{"mode": "dusk", "glassLevel": "fog", "lightTheme": 5, "darkTheme": "paper", "railFocusDark": "left"}"#;
        let read = Appearance::from_json(&Json::parse(newer).unwrap());
        let mut want = Appearance::default();
        want.dark.theme = Some("paper".into());
        assert_eq!(read, want);
        a.light.set_wallpaper(None);
        assert_eq!(a.light.crop, WallpaperCrop::default(), "another picture starts from its middle");
    }
}
