use crate::dock::Look;
use eframe::egui::{Context, FontData, FontFamily};
use std::{ffi::OsStr, path::Path, sync::Arc};

const NAME: &str = "Segoe UI Variable";

pub struct SystemFontTrial {
    face: Arc<FontData>,
    active: bool,
}

impl SystemFontTrial {
    #[cfg(windows)]
    pub fn from_environment() -> Option<Self> {
        let windows = std::env::var_os("WINDIR")?;
        let font = Path::new(&windows).join("Fonts").join("SegUIVar.ttf");
        Self::load(std::env::var_os("PULSE_SYSTEM_FONT").as_deref(), &font)
    }

    fn load(flag: Option<&OsStr>, path: &Path) -> Option<Self> {
        if flag != Some(OsStr::new("1")) {
            return None;
        }
        let bytes = std::fs::read(path).ok()?;
        let mut face = FontData::from_owned(bytes);
        if face.variation_axes().is_empty() {
            return None;
        }
        face.tweak.coords.push(b"wght", 400.0);
        // One shared proportional face uses the Windows body size (14 logical pixels at 96 DPI).
        face.tweak.coords.push(b"opsz", 10.5);
        Some(Self { face: Arc::new(face), active: false })
    }

    pub fn apply(&mut self, ctx: &Context, look: Look) {
        let active = look == Look::Windows;
        if self.active == active {
            return;
        }
        let mut fonts = ctx.fonts(|f| f.definitions().clone());
        let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
        if active {
            fonts.font_data.insert(NAME.into(), self.face.clone());
            proportional.insert(0, NAME.into());
        } else {
            proportional.retain(|name| name != NAME);
            fonts.font_data.remove(NAME);
        }
        ctx.set_fonts(fonts);
        self.active = active;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;

    #[test]
    fn changing_looks_preserves_all_bundled_fallbacks_and_the_rail_family() {
        let ctx = Context::default();
        let _rail = crate::rail::Rail::new(&ctx, None, crate::dock::Dock::default());
        let original = ctx.fonts(|f| f.definitions().clone());
        let family = FontFamily::Proportional;
        let mut trial = SystemFontTrial { face: original.font_data["Hack"].clone(), active: false };
        let measure = |ctx: &Context| {
            ctx.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap("Current session".into(), egui::FontId::proportional(16.0), egui::Color32::WHITE)
                    .size()
                    .x
            })
        };
        let bundled_width = measure(&ctx);
        for look in [Look::Classic, Look::Windows, Look::Windows, Look::Classic, Look::Windows] {
            ctx.run_ui(Default::default(), |ui| {
                trial.apply(ui.ctx(), look);
                ui.label("Current session");
            })
            .textures_delta
            .clear();
            let fonts = ctx.fonts(|f| f.definitions().clone());
            if look == Look::Windows {
                assert_ne!(measure(&ctx), bundled_width);
                assert_eq!(fonts.families[&family][0], NAME);
                assert_eq!(fonts.families[&family][1..], original.families[&family]);
                for (other, names) in &original.families {
                    if *other != family {
                        assert_eq!(&fonts.families[other], names);
                    }
                }
            } else {
                assert_eq!(measure(&ctx), bundled_width);
                assert_eq!(fonts, original);
            }
        }
    }

    #[test]
    fn missing_or_invalid_font_falls_back() {
        for file in ["Cargo.toml", "no-font-file.ttf"] {
            assert!(SystemFontTrial::load(Some(OsStr::new("1")), Path::new(file)).is_none());
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn runtime_variable_font_loads_only_for_an_exact_opt_in() {
        #[cfg(windows)]
        let path = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("Fonts/SegUIVar.ttf");
        #[cfg(target_os = "macos")]
        let path = std::path::PathBuf::from("/System/Library/Fonts/SFNS.ttf");
        for flag in [None, Some("0"), Some("true"), Some(""), Some("1")] {
            let trial = SystemFontTrial::load(flag.map(OsStr::new), &path);
            assert_eq!(trial.is_some(), flag == Some("1") && path.is_file());
            if let Some(trial) = trial {
                assert_eq!(
                    trial.face.tweak.coords,
                    egui::epaint::text::VariationCoords::new([(b"wght", 400.0), (b"opsz", 10.5)])
                );
            }
        }
    }
}
