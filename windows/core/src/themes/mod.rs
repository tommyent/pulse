//! Themes: the file format, the built-ins, the Themes folder, wallpapers and the glass levels. The Mac's are in
//! `Themes.swift`, `ThemeFolder.swift`, `Skin.swift` and `GlassLevels.swift`; nothing here draws.

pub mod file;
pub mod folder;
pub mod glass;
pub mod guide;
pub mod paint;
mod reader;
pub mod saved;
pub mod skin;
pub mod store;
pub mod words;

pub use file::{ThemeFile, ThemeSlot};
pub use folder::{ImportItem, Outcome};
pub use saved::Appearance;
pub use skin::{Skin, SkinColor, SkinShadow};
pub use store::{ThemeStore, Themes};

use std::sync::LazyLock;

pub const MAX_FILE_BYTES: usize = 64 * 1024;
/// Files read from the folder, beyond the built-ins.
pub const MAX_THEMES: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorScheme {
    Light,
    Dark,
}

/// A theme Pulse can draw: a built-in, or a file in the Themes folder that passed every check.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// The file's name without ".json"; what the settings keep.
    pub id: String,
    pub file: ThemeFile,
    pub built_in: bool,
}

macro_rules! own {
    ($id:literal) => {
        ($id, include_bytes!(concat!("own/", $id, ".json")))
    };
}
macro_rules! pick {
    ($id:literal) => {
        ($id, include_bytes!(concat!("../../../../Sources/Pulse/Resources/themes/", $id, ".json")))
    };
}

/// The themes inside the app, in the order Settings lists them, as their files: Pulse's own six, which the Mac's
/// `checkSharedFiles` writes from `Skin.swift` and holds to it, then the Mac app's own copies of the ten picks.
pub const BUILT_IN_FILES: &[(&str, &[u8])] = &[
    own!("classic-glass"),
    own!("classic-solid"),
    own!("flat"),
    own!("groove"),
    own!("groove-white"),
    own!("groove-black"),
    pick!("glacier"),
    pick!("orchard"),
    pick!("matcha-washi"),
    pick!("linen"),
    pick!("abyss"),
    pick!("forest-canopy"),
    pick!("velvet"),
    pick!("synthwave-chrome"),
    pick!("espresso-brass"),
    pick!("newsprint"),
];

/// The guide's light example, from the same check.
pub const PAPER: &[u8] = include_bytes!("own/paper.json");

pub fn built_ins() -> &'static [Theme] {
    static ALL: LazyLock<Vec<Theme>> = LazyLock::new(|| {
        BUILT_IN_FILES
            .iter()
            .map(|(id, data)| Theme {
                id: (*id).to_owned(),
                file: ThemeFile::decode(data).unwrap_or_else(|e| panic!("{id}: {e}")),
                built_in: true,
            })
            .collect()
    });
    &ALL
}

pub fn built_in(id: &str) -> Option<&'static Theme> {
    built_ins().iter().find(|t| t.id == id)
}
