//! The picture under the panels at a finish: found, decoded and finished off the window thread, and kept for the light
//! look and the dark one. The rules are `pulse_core::themes::glass`.

use crate::plug::Wake;
use eframe::egui::{self, TextureHandle, Vec2};
use pulse_core::themes::ColorScheme;
use pulse_core::themes::glass::{self, GlassLevel, Picture, WallpaperCrop, WallpaperReading};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

/// The panel whose part of the picture decides between light and dark words: a card's size. There is one palette for
/// the rail and the cards.
const READ_FOR: (f64, f64) = (332.0, 300.0);

const DEFAULTS: [&[u8]; 2] = [
    include_bytes!("../../../../Sources/Pulse/Resources/wallpapers/default-light.jpg"),
    include_bytes!("../../../../Sources/Pulse/Resources/wallpapers/default-dark.jpg"),
];

/// A picture, the part of it that shows, and its finish.
#[derive(Clone, Debug)]
pub struct Backdrop {
    /// `Wallpapers` holds the pixels: a look outlives its picture.
    picture: Weak<Picture>,
    pub crop: WallpaperCrop,
    pub level: GlassLevel,
    pub reading: WallpaperReading,
}

impl PartialEq for Backdrop {
    fn eq(&self, other: &Self) -> bool {
        self.picture.ptr_eq(&other.picture) && self.crop == other.crop && self.level == other.level
    }
}

impl Backdrop {
    pub fn new(picture: &Arc<Picture>, crop: WallpaperCrop, level: GlassLevel) -> Option<Self> {
        let reading = WallpaperReading::read(picture, READ_FOR, &crop)?;
        Some(Self { picture: Arc::downgrade(picture), crop, level, reading })
    }

    pub fn shows(&self, picture: &Arc<Picture>, crop: &WallpaperCrop) -> bool {
        self.picture.as_ptr() == Arc::as_ptr(picture) && self.crop == *crop
    }

    /// The finished picture for a panel, or the nearest one already finished while this one is made. A panel that is
    /// still changing size asks for none.
    pub fn texture(&self, ui: &egui::Ui, size: Vec2) -> Option<TextureHandle> {
        let ctx = ui.ctx();
        let points = (f64::from(size.x.round()), f64::from(size.y.round()));
        let scale = f64::from(ctx.pixels_per_point());
        let crop = [self.crop.focus.0, self.crop.focus.1, self.crop.zoom()].map(f64::to_bits);
        let look = (self.picture.as_ptr() as usize, crop, self.crop.rotated, self.level);
        let key = Key { look, size: (points.0 as u32, points.1 as u32), scale: scale.to_bits() };
        let now = ctx.input(|i| i.time);
        let window = egui::Id::unique(("wallpaper size", ctx.viewport_id(), ui.unique_id()));
        let (shelf, last) = ctx.data_mut(|d| {
            let last = d.get_temp_mut_or_insert_with(window, || size);
            let last = std::mem::replace(last, size);
            (d.get_temp_mut_or_default::<Shelf>(egui::Id::unique("wallpapers")).clone(), last)
        });
        let mut ready = shelf.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(Entry { texture: Some(texture), used }) = ready.get_mut(&key) {
            *used = now;
            return Some(texture.clone());
        }
        if (last - size).abs().max_elem() > 0.01 {
            ctx.request_repaint();
        } else if !ready.contains_key(&key)
            && let Some(picture) = self.picture.upgrade()
        {
            ready.retain(|_, e| now - e.used < 30.0); // the rail at rest and grown, and the last cards
            ready.insert(key, Entry { texture: None, used: now });
            let (crop, level) = (self.crop, self.level);
            let (ctx, shelf, id) = (ctx.clone(), shelf.clone(), ctx.viewport_id());
            std::thread::spawn(move || {
                let Some(done) = picture.finished(points, scale, &crop, level, None) else { return };
                let image = egui::ColorImage::from_rgba_unmultiplied([done.width, done.height], &done.rgba);
                let texture = ctx.load_texture("wallpaper", image, egui::TextureOptions::LINEAR);
                if let Some(entry) = shelf.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&key) {
                    entry.texture = Some(texture);
                }
                ctx.request_repaint_of(id);
            });
        }
        let shape = size.x / size.y.max(1.0);
        let off = |k: &Key| (k.size.0 as f32 / k.size.1.max(1) as f32 / shape).ln().abs();
        let near = ready.iter().filter(|(k, e)| k.look == look && e.texture.is_some());
        near.min_by(|a, b| off(a.0).total_cmp(&off(b.0))).and_then(|(_, e)| e.texture.clone())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    look: (usize, [u64; 3], bool, GlassLevel),
    size: (u32, u32),
    scale: u64,
}

struct Entry {
    /// `None` while it's made.
    texture: Option<TextureHandle>,
    used: f64,
}

type Shelf = Arc<Mutex<HashMap<Key, Entry>>>;

/// Where a look's picture comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Source {
    /// Pulse's own for the mode.
    Own(bool),
    File(PathBuf),
}

/// The places to look for a look's picture, best first: the person's, the desktop's if Windows ships it, Pulse's.
fn sources(saved: Option<&str>, dark: bool, folder: Option<&Path>, desktop: Option<&str>, system: &str) -> Vec<Source> {
    let mut found = Vec::new();
    match saved {
        Some("pulse") => {}
        Some(name) => {
            found.extend(folder.filter(|_| glass::is_file_name(name)).map(|f| Source::File(f.join(name))));
        }
        None => {
            let own = desktop.filter(|p| glass::is_windows_own(p, system));
            found.extend(own.map(|p| Source::File(p.into())));
        }
    }
    found.push(Source::Own(dark));
    found
}

/// The rail reads a picture's file whole, so one over the limit isn't read at all.
pub fn read(path: &Path) -> Option<Picture> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > glass::MAX_PICTURE_BYTES {
        return None;
    }
    crate::platform::decode_picture(&std::fs::read(path).ok()?, glass::MAX_PICTURE_SIDE)
}

/// Pulse's own dark picture, which a break lies on at a finish. Decoded each time: call it off the UI thread.
pub fn own_dark() -> Option<Picture> {
    crate::platform::decode_picture(DEFAULTS[1], glass::MAX_PICTURE_SIDE)
}

struct Loaded {
    picture: Arc<Picture>,
    /// How far down the list of sources it was found: 0 for the one asked for.
    place: usize,
}

struct Slot {
    sources: Vec<Source>,
    /// `None` while it loads.
    result: Arc<Mutex<Option<Loaded>>>,
}

/// The pictures of the light look and the dark one, no others.
#[derive(Default)]
pub struct Wallpapers {
    slots: [Option<Slot>; 2],
}

impl Wallpapers {
    /// The look's picture once it's loaded. The first call for a picture starts loading it; `wake` tells when it's there.
    pub fn picture(
        &mut self,
        scheme: ColorScheme,
        saved: Option<&str>,
        folder: Option<&Path>,
        desktop: Option<&str>,
        wake: &Wake,
    ) -> Option<Arc<Picture>> {
        let dark = scheme == ColorScheme::Dark;
        let system = std::env::var("SystemRoot").unwrap_or_default();
        let sources = sources(saved, dark, folder, desktop, &system);
        let slot = &mut self.slots[usize::from(dark)];
        if slot.as_ref().is_none_or(|s| s.sources != sources) {
            let result = Arc::new(Mutex::new(None));
            *slot = Some(Slot { sources: sources.clone(), result: result.clone() });
            let wake = wake.clone();
            std::thread::spawn(move || {
                let load = |source: &Source| match source {
                    Source::Own(dark) => {
                        crate::platform::decode_picture(DEFAULTS[usize::from(*dark)], glass::MAX_PICTURE_SIDE)
                    }
                    Source::File(path) => read(path),
                };
                let found = sources.iter().enumerate().find_map(|(place, source)| Some((place, load(source)?)));
                let loaded = found.map(|(place, picture)| Loaded { picture: Arc::new(picture), place });
                *result.lock().unwrap_or_else(|e| e.into_inner()) = loaded;
                wake.now();
            });
        }
        let result = slot.as_ref()?.result.lock().unwrap_or_else(|e| e.into_inner());
        result.as_ref().map(|loaded| loaded.picture.clone())
    }

    /// As if Pulse's own picture had been decoded.
    #[cfg(test)]
    pub fn hold(&mut self, scheme: ColorScheme, picture: Picture) {
        let dark = scheme == ColorScheme::Dark;
        let loaded = Loaded { picture: Arc::new(picture), place: 0 };
        let result = Arc::new(Mutex::new(Some(loaded)));
        self.slots[usize::from(dark)] = Some(Slot { sources: vec![Source::Own(dark)], result });
    }

    /// The Wallpaper row's value.
    pub fn label(&self, scheme: ColorScheme, saved: Option<&str>) -> &'static str {
        let slot = self.slots[usize::from(scheme == ColorScheme::Dark)].as_ref();
        let place = slot.and_then(|s| {
            let result = s.result.lock().unwrap_or_else(|e| e.into_inner());
            Some((result.as_ref()?.place, s.sources.len()))
        });
        match (saved, place) {
            (Some("pulse"), _) => "Pulse picture",
            (Some(_), Some((place, count))) if place + 1 == count => "Pulse picture · Custom file unavailable",
            (Some(_), _) => "Custom picture",
            (None, Some((0, 2))) => "Automatic · Desktop picture",
            (None, _) => "Automatic · Pulse picture",
        }
    }
}

/// A picture as a texture of `size` points, for Settings. It takes a moment: keep it.
pub fn small(ctx: &egui::Context, picture: &Picture, size: Vec2) -> Option<TextureHandle> {
    let (points, scale) = ((f64::from(size.x), f64::from(size.y)), f64::from(ctx.pixels_per_point()));
    let done = picture.finished(points, scale, &WallpaperCrop::default(), GlassLevel::Liquid, None)?;
    let image = egui::ColorImage::from_rgba_unmultiplied([done.width, done.height], &done.rgba);
    Some(ctx.load_texture("wallpaper in Settings", image, egui::TextureOptions::LINEAR))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_desktop_photo_of_ones_own_is_never_used_unasked() {
        let folder = Path::new("Wallpapers");
        let system = r"C:\Windows";
        let of = |saved, desktop| sources(saved, true, Some(folder), desktop, system);
        let shipped = r"C:\Windows\Web\Wallpaper\Windows\img0.jpg";
        assert_eq!(of(None, Some(shipped)), [Source::File(shipped.into()), Source::Own(true)]);
        assert_eq!(of(None, Some(r"C:\Users\me\Pictures\kids.jpg")), [Source::Own(true)]);
        assert_eq!(of(Some("pulse"), Some(shipped)), [Source::Own(true)]);
        assert_eq!(of(Some("dark-1.jpg"), Some(shipped)), [Source::File(folder.join("dark-1.jpg")), Source::Own(true)]);
        assert_eq!(of(Some(r"..\kids.jpg"), Some(shipped)), [Source::Own(true)], "a saved name stays in the folder");
    }

    #[test]
    fn a_panel_gets_its_finished_picture_and_a_growing_one_the_nearest() {
        let ctx = egui::Context::default();
        let grey = Arc::new(Picture::new(40, 40, [90, 90, 90, 255].repeat(1600)).unwrap());
        let backdrop = Backdrop::new(&grey, WallpaperCrop::default(), GlassLevel::Frosted).unwrap();
        assert_eq!(Arc::strong_count(&grey), 1, "a look that outlives its picture would keep its pixels");
        assert!(backdrop.reading.light, "light words on a dark grey");
        let ask = |size| {
            let mut found = None;
            let mut out = ctx.run_ui(Default::default(), |ui| found = backdrop.texture(ui, size));
            out.textures_delta.clear();
            found
        };
        let size = egui::vec2(76.0, 300.0);
        assert!(ask(size).is_none(), "nothing yet");
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let done = loop {
            if let Some(done) = ask(size) {
                break done;
            }
            assert!(std::time::Instant::now() < until, "never finished");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(done.resolution(), [10, 40], "76 by 300 of a 40 by 40 picture, not enlarged");
        assert_eq!(ask(egui::vec2(60.0, 280.0)).map(|t| t.id()), Some(done.id()), "stretched while the rail moves");
    }
}
