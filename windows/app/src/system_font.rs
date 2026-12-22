use crate::dock::Look;
use eframe::egui::{Context, FontData, FontFamily};
use std::{path::Path, sync::Arc};

pub const NAME: &str = "Segoe UI Variable";

pub struct SystemFont {
    face: Arc<FontData>,
    active: bool,
}

impl SystemFont {
    #[cfg(windows)]
    pub fn from_system() -> Option<Self> {
        let windows = std::env::var_os("WINDIR")?;
        let font = Path::new(&windows).join("Fonts").join("SegUIVar.ttf");
        Self::load(&font)
    }

    fn load(path: &Path) -> Option<Self> {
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
        let active = match look {
            Look::Windows => true,
            Look::Classic => false,
            Look::Themes(worn) => worn.side(ctx.theme() == eframe::egui::Theme::Dark) == crate::themes::Side::Windows,
        };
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
        let mut font = SystemFont { face: original.font_data["Hack"].clone(), active: false };
        let measure = |ctx: &Context| {
            ctx.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(
                        "Current session".into(),
                        egui::FontId::proportional(16.0),
                        crate::palette::TEXTURE_TINT,
                    )
                    .size()
                    .x
            })
        };
        let bundled_width = measure(&ctx);
        for look in [Look::Classic, Look::Windows, Look::Windows, Look::Classic, Look::Windows] {
            ctx.run_ui(Default::default(), |ui| {
                font.apply(ui.ctx(), look);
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
                assert!(fonts == original, "switching to Gloss must restore the complete font set");
            }
        }
    }

    #[test]
    fn missing_or_invalid_font_falls_back() {
        for file in ["Cargo.toml", "no-font-file.ttf"] {
            assert!(SystemFont::load(Path::new(file)).is_none());
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn installed_variable_font_loads_with_windows_body_axes() {
        #[cfg(windows)]
        let font = {
            let path = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("Fonts/SegUIVar.ttf");
            let font = SystemFont::from_system();
            if !path.is_file() {
                assert!(font.is_none());
                return;
            }
            font
        };
        #[cfg(target_os = "macos")]
        let font = SystemFont::load(Path::new("/System/Library/Fonts/SFNS.ttf"));
        assert_eq!(
            font.expect("installed variable font").face.tweak.coords,
            egui::epaint::text::VariationCoords::new([(b"wght", 400.0), (b"opsz", 10.5)])
        );
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn a_readable_static_font_falls_back() {
        #[cfg(windows)]
        let path = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("Fonts/segoeui.ttf");
        #[cfg(target_os = "macos")]
        let path = std::path::PathBuf::from("/System/Library/Fonts/Monaco.ttf");
        assert!(path.is_file());
        assert!(SystemFont::load(&path).is_none());
    }
}
