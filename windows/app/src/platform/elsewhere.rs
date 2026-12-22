//! What Appearance asks of Windows, for the tests and the preview on another system: nothing is opened, asked or moved.

use pulse_core::themes::glass::Picture;
use std::{ffi::OsStr, path::Path, path::PathBuf};

/// PNGs only.
pub fn decode_picture(bytes: &[u8], _max_side: u32) -> Option<Picture> {
    let icon = eframe::icon_data::from_png_bytes(bytes).ok()?;
    Picture::new(icon.width as usize, icon.height as usize, icon.rgba)
}

pub fn comfort() -> crate::themes::Comfort {
    Default::default()
}

pub fn desktop_picture() -> Option<String> {
    None
}

pub fn explore(_what: impl AsRef<OsStr>) {}

pub fn reveal(_file: &Path) {}

pub fn recycle(_file: &Path) -> Result<(), String> {
    Err("There is no Recycle Bin here.".into())
}

pub fn pick_files(
    _title: &'static str,
    _filter: (&'static str, &'static str),
    _several: bool,
    _picked: impl FnOnce(Vec<PathBuf>) + Send + 'static,
) {
}

pub fn save_file(
    _title: &'static str,
    _filter: (&'static str, &'static str),
    _name: String,
    _picked: impl FnOnce(PathBuf) + Send + 'static,
) {
}

pub fn watch_folder(_folder: PathBuf, _changed: impl Fn() + Send + 'static) {}
