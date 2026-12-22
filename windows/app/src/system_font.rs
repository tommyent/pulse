use eframe::egui::{Context, FontData, FontFamily};
use std::{path::Path, sync::Arc};

pub const NAME: &str = "Segoe UI Variable";

/// Windows' own font, for the words of every look, as the Mac app uses the Mac's.
pub struct SystemFont {
    face: Arc<FontData>,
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
        Some(Self { face: Arc::new(face) })
    }

    /// In front of the bundled fonts, which stay for what it lacks.
    pub fn apply(self, ctx: &Context) {
        let mut fonts = ctx.fonts(|f| f.definitions().clone());
        fonts.font_data.insert(NAME.into(), self.face);
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, NAME.into());
        ctx.set_fonts(fonts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;

    #[test]
    fn the_system_font_leads_and_keeps_the_bundled_fallbacks_and_the_rail_family() {
        let ctx = Context::default();
        let _rail = crate::rail::Rail::new(&ctx, None, crate::dock::Dock::default());
        let original = ctx.fonts(|f| f.definitions().clone());
        let family = FontFamily::Proportional;
        let font = SystemFont { face: original.font_data["Hack"].clone() };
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
        font.apply(&ctx);
        ctx.run_ui(Default::default(), |ui| {
            ui.label("Current session");
        })
        .textures_delta
        .clear();
        let fonts = ctx.fonts(|f| f.definitions().clone());
        assert_ne!(measure(&ctx), bundled_width);
        assert_eq!(fonts.families[&family][0], NAME);
        assert_eq!(fonts.families[&family][1..], original.families[&family]);
        for (other, names) in &original.families {
            if *other != family {
                assert_eq!(&fonts.families[other], names);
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
