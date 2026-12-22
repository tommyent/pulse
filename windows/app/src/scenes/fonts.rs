//! The break screen's faces: Windows' own at three weights, for words up to 220 points tall. Without them, as on a
//! system that lacks the files, the words use the app's face.

use eframe::egui::{Context, FontData, FontFamily, FontId};
use std::path::PathBuf;
use std::sync::Arc;

const TEXT: &str = "Break text";
const MEDIUM: &str = "Break medium";
const BOLD: &str = "Break bold";

/// Each face with its weight, and the file that has it where there is no variable face (Windows 10).
const FACES: [(&str, f32, &str); 3] =
    [(TEXT, 400.0, "segoeui.ttf"), (MEDIUM, 500.0, "seguisb.ttf"), (BOLD, 700.0, "segoeuib.ttf")];

#[cfg(windows)]
fn folder() -> Option<(PathBuf, &'static str)> {
    Some((PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts"), "SegUIVar.ttf"))
}

#[cfg(not(windows))]
fn folder() -> Option<(PathBuf, &'static str)> {
    Some(("/System/Library/Fonts".into(), "SFNS.ttf"))
}

/// Adds the faces the first time a break shows; they are there from the next pass on.
pub fn install(ctx: &Context) {
    let mut fonts = ctx.fonts(|f| f.definitions().clone());
    if fonts.families.contains_key(&FontFamily::Name(BOLD.into())) {
        return;
    }
    let Some((folder, variable)) = folder() else { return };
    let variable = std::fs::read(folder.join(variable)).ok();
    let others = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (name, weight, file) in FACES {
        let Some(bytes) = variable.clone().or_else(|| std::fs::read(folder.join(file)).ok()) else { return };
        let mut face = FontData::from_owned(bytes);
        if variable.is_some() {
            face.tweak.coords.push(b"wght", weight);
            // the cut for display sizes
            face.tweak.coords.push(b"opsz", if cfg!(windows) { 36.0 } else { 28.0 });
        }
        fonts.font_data.insert(name.into(), Arc::new(face));
        let mut family = vec![name.to_owned()];
        family.extend(others.iter().cloned());
        fonts.families.insert(FontFamily::Name(name.into()), family);
    }
    ctx.set_fonts(fonts);
}

fn face(ctx: &Context, name: &str, size: f32) -> FontId {
    let family = FontFamily::Name(name.into());
    let there = ctx.fonts(|f| f.definitions().families.contains_key(&family));
    FontId::new(size, if there { family } else { FontFamily::Proportional })
}

pub fn text(ctx: &Context, size: f32) -> FontId {
    face(ctx, TEXT, size)
}

pub fn medium(ctx: &Context, size: f32) -> FontId {
    face(ctx, MEDIUM, size)
}

pub fn bold(ctx: &Context, size: f32) -> FontId {
    face(ctx, BOLD, size)
}
