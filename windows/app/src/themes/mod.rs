//! Themes on Windows: what's drawn with them, and Settings › Appearance. The files, the folder and the pictures' rules
//! are in `pulse_core::themes`.

mod browser;
mod crop;
mod draw;
mod feature;
mod look;
mod pane;
mod sample;
mod wallpaper;

#[cfg(test)]
pub use draw::VEIL;
pub use draw::{Dial, bar, before_letters, bubble, dial, finish, letters, logo, raised, second_bar, surface};
pub use feature::Themes;
#[cfg(test)]
pub use look::tests::{finished, wearing};
pub use look::{Comfort, Dress, Worn};
pub use pane::note_rail;
pub use wallpaper::{own_dark, read};
