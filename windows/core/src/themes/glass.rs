//! The finishes and the wallpaper under them: the Mac's `GlassLevels.swift` without the drawing. A picture reaches this as
//! pixels; the app decodes it.

use super::skin::{Skin, SkinColor, decode, encode};
use std::io;
use std::path::Path;

/// Settings › Appearance › Finish, from clear glass to regular glass with a frosted veil. No level: the theme's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GlassLevel {
    Liquid,
    Glass,
    Frosted,
}

impl GlassLevel {
    pub const ALL: [GlassLevel; 3] = [GlassLevel::Liquid, GlassLevel::Glass, GlassLevel::Frosted];

    pub fn name(self) -> &'static str {
        match self {
            GlassLevel::Liquid => "Liquid",
            GlassLevel::Glass => "Glass",
            GlassLevel::Frosted => "Frosted",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            GlassLevel::Liquid => "liquid",
            GlassLevel::Glass => "glass",
            GlassLevel::Frosted => "frosted",
        }
    }

    /// The white veil over the material.
    pub fn frost_opacity(self) -> f64 {
        if self == GlassLevel::Frosted { 0.14 } else { 0.0 }
    }
}

/// The visible part of a picture filling a panel. The focus is from the top left, 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallpaperCrop {
    pub focus: (f64, f64),
    zoom: f64,
    /// The selected part turned a quarter turn counterclockwise.
    pub rotated: bool,
}

impl Default for WallpaperCrop {
    fn default() -> Self {
        Self::new(Self::MIDDLE, 1.0, false)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl WallpaperCrop {
    pub const MIDDLE: (f64, f64) = (0.5, 0.5);
    pub const ZOOM: std::ops::RangeInclusive<f64> = 1.0..=4.0;

    pub fn new(focus: (f64, f64), zoom: f64, rotated: bool) -> Self {
        let zoom = if zoom.is_nan() { 1.0 } else { zoom.clamp(*Self::ZOOM.start(), *Self::ZOOM.end()) };
        Self { focus, zoom, rotated }
    }

    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    pub fn size_before_rotation(&self, (width, height): (f64, f64)) -> (f64, f64) {
        if self.rotated { (height, width) } else { (width, height) }
    }

    pub fn rect(&self, image: (f64, f64), panel: (f64, f64)) -> Rect {
        let panel = self.size_before_rotation(panel);
        if image.0 <= 0.0 || image.1 <= 0.0 || panel.0 <= 0.0 || panel.1 <= 0.0 {
            return Rect::default();
        }
        let aspect = panel.0 / panel.1;
        let width = image.0.min(image.1 * aspect) / self.zoom;
        let height = image.1.min(image.0 / aspect) / self.zoom;
        Rect {
            x: (image.0 * self.focus.0 - width / 2.0).max(0.0).min(image.0 - width),
            y: (image.1 * self.focus.1 - height / 2.0).max(0.0).min(image.1 - height),
            width,
            height,
        }
    }
}

/// How words read on the part of a picture a panel shows: light words if it's dark there, else dark ones, and a black (or
/// white) wash over it only if they'd still fall short of 4.5:1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallpaperReading {
    pub light: bool,
    pub wash: f64,
    pub contrast: f64,
}

const TARGET: f64 = 4.5;
const DARK_INK: &str = "#15171C";

fn colour(text: &str) -> SkinColor {
    SkinColor::parse(text).expect("a colour of Pulse's own")
}

/// A decoded picture: RGBA, 8 bits a channel, `width` pixels to a row, opaque.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// The blur under Glass and Frosted, in points: the standard deviation. Judged by eye, not measured from the Mac's.
const BLUR: f64 = 14.0;
/// Points to a pixel in a blurred picture: the GPU's smoothing as it enlarges it can't be told from more pixels.
const BLURRED_PIXEL: f64 = 4.0;

impl Picture {
    /// `None` if the pixels aren't `width` by `height`.
    pub fn new(width: usize, height: usize, rgba: Vec<u8>) -> Option<Self> {
        let bytes = width.checked_mul(height)?.checked_mul(4)?;
        (bytes > 0 && rgba.len() == bytes).then_some(Self { width, height, rgba })
    }

    /// Upright, from how its camera held it: Exif's orientation, 1 to 8.
    pub fn upright(self, orientation: u16) -> Self {
        let (w, h) = (self.width, self.height);
        let (width, height) = if orientation >= 5 { (h, w) } else { (w, h) };
        let from = |x: usize, y: usize| match orientation {
            2 => (w - 1 - x, y),
            3 => (w - 1 - x, h - 1 - y),
            4 => (x, h - 1 - y),
            5 => (y, x),
            6 => (y, h - 1 - x),
            7 => (w - 1 - y, h - 1 - x),
            _ => (w - 1 - y, x),
        };
        if !(2..=8).contains(&orientation) {
            return self;
        }
        let pixels = (0..width * height).flat_map(|i| {
            let (x, y) = from(i % width, i / width);
            let at = (y * w + x) * 4;
            self.rgba[at..at + 4].iter().copied()
        });
        Self { width, height, rgba: pixels.collect() }
    }

    /// A part of the picture as `cols` by `rows` colours, 0 to 255, each the average of the pixels it covers, at least one.
    fn sample(&self, part: &Rect, cols: usize, rows: usize) -> Vec<[f32; 3]> {
        let span = |start: f64, size: f64, i: usize, n: usize, end: usize| {
            let from = ((start + size * i as f64 / n as f64) as usize).min(end - 1);
            from..((start + size * (i + 1) as f64 / n as f64).ceil() as usize).clamp(from + 1, end)
        };
        let mut out = Vec::with_capacity(cols * rows);
        for row in 0..rows {
            let ys = span(part.y, part.height, row, rows, self.height);
            for col in 0..cols {
                let xs = span(part.x, part.width, col, cols, self.width);
                let mut sum = [0u64; 3];
                for y in ys.clone() {
                    let line = &self.rgba[(y * self.width + xs.start) * 4..(y * self.width + xs.end) * 4];
                    for pixel in line.as_chunks::<4>().0 {
                        for (total, v) in sum.iter_mut().zip(pixel) {
                            *total += *v as u64;
                        }
                    }
                }
                let count = (xs.len() * ys.len()) as f32;
                out.push(sum.map(|v| v as f32 / count));
            }
        }
        out
    }

    /// What a panel of `panel` points shows under its content at a finish: the crop, blurred for Glass and Frosted, the
    /// frost, and `wash`'s wash if it's given (breaks; a panel backs its letters instead). To be drawn over the whole
    /// panel with linear smoothing and clipped to its shape. It takes a while: call it off the UI thread and keep it.
    pub fn finished(
        &self,
        panel: (f64, f64),
        pixels_per_point: f64,
        crop: &WallpaperCrop,
        level: GlassLevel,
        wash: Option<&WallpaperReading>,
    ) -> Option<Picture> {
        if !(panel.0 >= 1.0 && panel.1 >= 1.0 && pixels_per_point > 0.0) {
            return None;
        }
        let part = crop.rect((self.width as f64, self.height as f64), panel);
        let size = crop.size_before_rotation(panel);
        let blurred = level != GlassLevel::Liquid;
        let density = if blurred { 1.0 / BLURRED_PIXEL } else { pixels_per_point };
        // No more pixels than the picture has there.
        let count = |points: f64, pixels: f64| (points * density).min(pixels).round().max(1.0) as usize;
        let (cols, rows) = (count(size.0, part.width), count(size.1, part.height));
        let mut colours = self.sample(&part, cols, rows);
        if blurred {
            blur(&mut colours, cols, BLUR * cols as f64 / size.0, BLUR * rows as f64 / size.1);
        }
        let frost = level.frost_opacity() as f32;
        let (over, wash) = wash.map_or((0.0, 0.0), |r| (if r.light { 0.0 } else { 255.0 }, r.wash as f32));
        let finish = |c: f32| {
            let frosted = c + (255.0 - c) * frost;
            (frosted + (over - frosted) * wash).round() as u8
        };
        let (width, height) = if crop.rotated { (rows, cols) } else { (cols, rows) };
        let mut rgba = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            for x in 0..width {
                // Turned counterclockwise, the part's right edge is the panel's top.
                let (col, row) = if crop.rotated { (cols - 1 - y, x) } else { (x, y) };
                rgba.extend(colours[row * cols + col].map(finish));
                rgba.push(255);
            }
        }
        Some(Picture { width, height, rgba })
    }
}

/// A Gaussian blur, a row then a column at a time; past an edge the edge's own colour goes on.
fn blur(colours: &mut [[f32; 3]], cols: usize, across: f64, down: f64) {
    let rows = colours.len() / cols;
    let mut pass = |sigma: f64, lines: usize, len: usize, at: &dyn Fn(usize, usize) -> usize| {
        let reach = (sigma * 3.0).ceil() as isize;
        let weights: Vec<f32> =
            (-reach..=reach).map(|d| (-((d * d) as f64) / (2.0 * sigma * sigma).max(1e-9)).exp() as f32).collect();
        let total: f32 = weights.iter().sum();
        for line in 0..lines {
            let old: Vec<[f32; 3]> = (0..len).map(|i| colours[at(line, i)]).collect();
            for i in 0..len {
                let mut sum = [0.0f32; 3];
                for (w, d) in weights.iter().zip(-reach..) {
                    let from = old[(i as isize + d).clamp(0, len as isize - 1) as usize];
                    for (s, v) in sum.iter_mut().zip(from) {
                        *s += w * v;
                    }
                }
                colours[at(line, i)] = sum.map(|v| v / total);
            }
        }
    };
    pass(across, rows, cols, &|row, col| row * cols + col);
    pass(down, cols, rows, &|col, row| row * cols + col);
}

impl WallpaperReading {
    /// Reads the visible crop about every six points in the panel.
    pub fn read(picture: &Picture, panel: (f64, f64), crop: &WallpaperCrop) -> Option<Self> {
        if !(panel.0 >= 1.0 && panel.1 >= 1.0) {
            return None;
        }
        let part = crop.rect((picture.width as f64, picture.height as f64), panel);
        let size = crop.size_before_rotation(panel);
        let (cols, rows) = (((size.0 / 6.0) as usize).max(2), ((size.1 / 6.0) as usize).max(2));
        let luminance = |colour: [f32; 3]| {
            let [r, g, b] = colour.map(|v| decode(v as f64 / 255.0));
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let mut lums: Vec<f64> = picture.sample(&part, cols, rows).into_iter().map(luminance).collect();
        lums.sort_by(f64::total_cmp);
        Some(Self::choose(lums[lums.len() / 10], lums[lums.len() * 9 / 10]))
    }

    /// The words and wash for a picture whose darkest and brightest tenths have these luminances.
    fn choose(dark: f64, bright: f64) -> Self {
        let ink = colour(DARK_INK).luminance();
        let ratio = |light: bool, wash: f64| {
            if light {
                1.05 / (decode(encode(bright) * (1.0 - wash)) + 0.05)
            } else {
                (decode(encode(dark) * (1.0 - wash) + wash) + 0.05) / (ink + 0.05)
            }
        };
        let light = ratio(true, 0.0) >= ratio(false, 0.0);
        let mut wash = 0.0;
        while ratio(light, wash) < TARGET && wash < 0.6 {
            wash += 0.02;
        }
        Self { light, wash, contrast: ratio(light, wash) }
    }
}

impl Skin {
    /// The theme's colours with the words and ring tracks a wallpaper asks for.
    pub fn reading(&self, r: &WallpaperReading) -> Skin {
        let mut skin = self.clone();
        let ink = colour(if r.light { "#FFFFFF" } else { DARK_INK });
        skin.ink.primary = Some(ink.clone());
        skin.ink.secondary = ink;
        skin.ink.alert = Some(colour(if r.light { "#FFB4AB" } else { "#B3261E" }));
        skin.track = colour(if r.light { "srgb:1,1,1,0.28" } else { "srgb:0,0,0,0.16" });
        skin
    }
}

// MARK: the pictures' files

pub const MAX_PICTURE_BYTES: u64 = 32 * 1024 * 1024;
/// The longest side a picture is decoded to.
pub const MAX_PICTURE_SIDE: u32 = 3200;

/// Whether a saved wallpaper's name is a file's in the Wallpapers folder, and nothing that leads out of it.
pub fn is_file_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= 80 && !name.starts_with('.') && !name.contains(['/', '\\', ':'])
}

/// Whether the desktop picture is one Windows ships, in `Web` of its own folder (`%SystemRoot%`). Any other may be a
/// person's own photo, which Pulse doesn't show unasked.
pub fn is_windows_own(picture: &str, system_root: &str) -> bool {
    let plain = |path: &str| path.replace('/', "\\").to_lowercase();
    let (picture, web) = (plain(picture), format!("{}\\web\\", plain(system_root).trim_end_matches('\\')));
    !system_root.is_empty() && picture.starts_with(&web) && !picture.split('\\').any(|part| part == "..")
}

/// Copies a picked picture into Pulse's folder under a new name (so nothing cached shows the old one), removes the mode's
/// earlier copy, and returns the new file's name. The caller has decoded the picture, so it's one Pulse can read.
pub fn copy_in(picture: &Path, light: bool, folder: &Path) -> io::Result<String> {
    if std::fs::metadata(picture)?.len() > MAX_PICTURE_BYTES {
        return Err(io::Error::other("That isn't a picture Pulse can read (or it's over 32 MB)."));
    }
    std::fs::create_dir_all(folder)?;
    let prefix = if light { "light-" } else { "dark-" };
    let extension: String = picture
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase().chars().filter(char::is_ascii_alphanumeric).take(5).collect())
        .unwrap_or_default();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let name = format!("{prefix}{stamp:x}.{extension}");
    std::fs::copy(picture, folder.join(&name))?;
    for old in std::fs::read_dir(folder)?.flatten() {
        let old_name = old.file_name();
        let old_name = old_name.to_string_lossy();
        if old_name.starts_with(prefix) && old_name != name.as_str() {
            let _ = std::fs::remove_file(old.path());
        }
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::TempDir;

    #[test]
    fn photos_are_turned_upright() {
        // What a camera stores for an upright "ab / cd / ef" at each orientation.
        let stored = [
            (1, 2, "abcdef"),
            (2, 2, "badcfe"),
            (3, 2, "fedcba"),
            (4, 2, "efcdab"),
            (5, 3, "acebdf"),
            (6, 3, "bdface"),
            (7, 3, "fdbeca"),
            (8, 3, "ecafdb"),
            (9, 2, "abcdef"),
        ];
        for (orientation, width, letters) in stored {
            let rgba = letters.bytes().flat_map(|b| [b, 0, 0, 255]).collect();
            let upright = Picture::new(width, 6 / width, rgba).unwrap().upright(orientation);
            let read: String = upright.rgba.chunks(4).map(|p| p[0] as char).collect();
            assert_eq!((upright.width, read.as_str()), (2, "abcdef"), "orientation {orientation}");
        }
    }

    #[test]
    fn a_crop_fills_the_panel_and_stays_in_the_picture() {
        let crop = WallpaperCrop::default();
        assert_eq!(crop.rect((1000.0, 500.0), (50.0, 100.0)), Rect { x: 375.0, y: 0.0, width: 250.0, height: 500.0 });
        let corner = WallpaperCrop::new((1.0, 0.0), 2.0, false);
        assert_eq!(corner.rect((1000.0, 500.0), (50.0, 100.0)), Rect { x: 875.0, y: 0.0, width: 125.0, height: 250.0 });
        let turned = WallpaperCrop::new(WallpaperCrop::MIDDLE, 1.0, true);
        assert_eq!(turned.rect((1000.0, 500.0), (50.0, 100.0)), Rect { x: 0.0, y: 0.0, width: 1000.0, height: 500.0 });
        assert_eq!(crop.rect((0.0, 500.0), (50.0, 100.0)), Rect::default());
        assert_eq!(
            (WallpaperCrop::new((0.5, 0.5), 9.0, false).zoom(), WallpaperCrop::new((0.5, 0.5), f64::NAN, false).zoom()),
            (4.0, 1.0)
        );
    }

    #[test]
    fn words_follow_the_part_of_the_picture_shown() {
        // Black on the left half, white on the right.
        let picture = halves();
        let read =
            |x: f64| WallpaperReading::read(&picture, (40.0, 80.0), &WallpaperCrop::new((x, 0.5), 1.0, false)).unwrap();
        assert_eq!((read(0.0).light, read(0.0).wash), (true, 0.0));
        assert_eq!((read(1.0).light, read(1.0).wash), (false, 0.0));
        assert!((read(0.0).contrast - 21.0).abs() < 0.01);
        // Mixed: a wash until the words reach 4.5:1, or as much as is allowed.
        let mixed = read(0.5);
        assert!(mixed.wash > 0.0 && (mixed.contrast >= TARGET || mixed.wash >= 0.6), "{mixed:?}");
        assert_eq!(WallpaperReading::read(&picture, (0.0, 80.0), &WallpaperCrop::default()), None);
    }

    /// 200 by 100: black on the left half, white on the right.
    fn halves() -> Picture {
        let rgba = (0..200 * 100).flat_map(|i| if i % 200 < 100 { [0, 0, 0, 255] } else { [255; 4] }).collect();
        Picture::new(200, 100, rgba).unwrap()
    }

    #[test]
    fn a_finish_blurs_frosts_and_washes() {
        let (picture, crop, panel) = (halves(), WallpaperCrop::default(), (200.0, 100.0));
        let red = |p: &Picture, x: usize, y: usize| p.rgba[(y * p.width + x) * 4];
        let finish = |level, wash| picture.finished(panel, 1.0, &crop, level, wash).unwrap();

        assert_eq!(finish(GlassLevel::Liquid, None), picture, "Liquid is the picture itself");
        let glass = finish(GlassLevel::Glass, None);
        assert_eq!((glass.width, glass.height, glass.rgba.len()), (50, 25, 5000));
        assert_eq!((red(&glass, 0, 12), red(&glass, 49, 12)), (0, 255), "far from the edge nothing changes");
        let edge = [red(&glass, 22, 12), red(&glass, 24, 12), red(&glass, 25, 12), red(&glass, 27, 12)];
        assert!(edge.is_sorted() && edge[0] > 0 && edge[3] < 255 && edge[1] < 128 && edge[2] > 127, "{edge:?}");
        assert_eq!(red(&finish(GlassLevel::Frosted, None), 0, 0), 36, "14% white over black");

        let [under_light, under_dark] = [true, false].map(|light| WallpaperReading { light, wash: 0.5, contrast: 1.0 });
        let washed = finish(GlassLevel::Liquid, Some(&under_light));
        assert_eq!((red(&washed, 0, 0), red(&washed, 199, 0)), (0, 128), "a black wash under light words");
        let washed = finish(GlassLevel::Liquid, Some(&under_dark));
        assert_eq!((red(&washed, 0, 0), red(&washed, 199, 0)), (128, 255), "a white one under dark words");
    }

    #[test]
    fn a_turned_picture_has_its_right_edge_on_top() {
        let crop = WallpaperCrop::new(WallpaperCrop::MIDDLE, 1.0, true);
        let turned = halves().finished((100.0, 200.0), 1.0, &crop, GlassLevel::Liquid, None).unwrap();
        assert_eq!((turned.width, turned.height), (100, 200));
        assert_eq!((turned.rgba[0], turned.rgba[199 * 100 * 4]), (255, 0));
    }

    #[test]
    fn pictures_are_whole_and_never_enlarged() {
        assert_eq!(Picture::new(2, 2, vec![0; 15]), None);
        assert_eq!(Picture::new(0, 0, Vec::new()), None);
        assert_eq!(Picture::new(usize::MAX, 2, Vec::new()), None);
        let crop = WallpaperCrop::default();
        let big = halves().finished((2000.0, 1000.0), 2.0, &crop, GlassLevel::Liquid, None).unwrap();
        assert_eq!((big.width, big.height), (200, 100));
        assert_eq!(halves().finished((f64::NAN, 10.0), 1.0, &crop, GlassLevel::Glass, None), None);
    }

    #[test]
    fn only_windows_own_desktop_pictures_show_unasked() {
        let own = |path| is_windows_own(path, "C:\\Windows");
        assert!(own("C:\\Windows\\Web\\Wallpaper\\Windows\\img0.jpg") && own("c:/windows/web/4K/img19.jpg"));
        for path in [
            "",
            "C:\\Users\\someone\\Pictures\\family.jpg",
            "C:\\Windows\\Website\\a.jpg",
            "C:\\Windows\\Web\\..\\..\\Users\\someone\\family.jpg",
            "C:\\Users\\someone\\AppData\\Roaming\\Microsoft\\Windows\\Themes\\TranscodedWallpaper",
        ] {
            assert!(!own(path), "{path}");
        }
        assert!(!is_windows_own("\\web\\a.jpg", ""));
    }

    #[test]
    fn a_picked_picture_replaces_that_modes_copy_only() {
        let (from, to) = (TempDir::new("wallpaper-from"), TempDir::new("wallpaper-to"));
        let picture = from.0.join("Sunset.JPEG");
        std::fs::write(&picture, "picture").unwrap();
        let light = copy_in(&picture, true, &to.0).unwrap();
        let first = copy_in(&picture, false, &to.0).unwrap();
        let second = copy_in(&picture, false, &to.0).unwrap();
        assert!(
            light.starts_with("light-")
                && second.starts_with("dark-")
                && second.ends_with(".jpeg")
                && is_file_name(&second)
        );
        assert_ne!(first, second);
        let mut left: Vec<_> =
            std::fs::read_dir(&to.0).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, [second, light]);
        for bad in ["", ".hidden", "../x.jpg", "a\\b.jpg", "C:x.jpg", &"a".repeat(81)] {
            assert!(!is_file_name(bad), "{bad}");
        }
    }
}
