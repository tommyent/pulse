//! Themes on Windows: what's drawn with them, and Settings › Appearance. The files, the folder and the pictures' rules
//! are in `pulse_core::themes`.

mod draw;
mod look;
mod wallpaper;

pub use draw::{Dial, bar, before_letters, bubble, dial, finish, letters, logo, second_bar, surface};
pub use look::{Comfort, Dress, Side, Worn};
