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

pub use draw::{Dial, bar, before_letters, bubble, dial, finish, letters, logo, second_bar, surface};
pub use feature::Themes;
#[cfg(any(windows, test))]
pub use look::Side;
#[cfg(test)]
pub use look::tests::finished;
pub use look::{Comfort, Dress, Worn};
pub use pane::note_rail;
pub use wallpaper::{own_dark, read};
