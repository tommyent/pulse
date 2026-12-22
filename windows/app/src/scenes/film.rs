//! A holiday's film behind the break: silent, looping, on the main display. It lies beside the app as
//! `<name>.mp4`, with `<name>-poster.jpg` for when animations are off. A film that isn't there or doesn't open leaves
//! the break as on any other day.

use eframe::egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions, Vec2, ViewportId};
use pulse_core::breaks::Holiday;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// A frame's time in the film, and its picture for when it is really shown.
pub type Frame<'a> = (f64, Box<dyn FnOnce() -> ColorImage + 'a>);

/// Windows' 32-bit pixels (blue, green, red, nothing) as a picture; `upturned` has its last row first. Rows are `stride`
/// bytes apart, and more of them may follow the picture's.
#[cfg(any(windows, test))]
pub fn from_rgb32(data: &[u8], stride: usize, width: usize, height: usize, upturned: bool) -> Option<ColorImage> {
    if width == 0 || height == 0 || stride < width * 4 || data.len() < stride * height {
        return None;
    }
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        let row = if upturned { height - 1 - y } else { y };
        let row = &data[row * stride..][..width * 4];
        pixels.extend(row.as_chunks().0.iter().map(|[b, g, r, _]| Color32::from_rgb(*r, *g, *b)));
    }
    Some(ColorImage::new([width, height], pixels))
}

/// Frames of a film, in order. Windows' own decoder in the app, a stand-in in the tests.
pub trait Source {
    /// Seconds.
    fn duration(&self) -> f64;
    fn seek(&mut self, to: f64) -> bool;
    /// The next frame and its time in the film; `None` at the end.
    fn next(&mut self) -> Result<Option<Frame<'_>>, ()>;
}

/// The folder the films lie in: beside the app.
pub fn folder() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join("films"))
}

fn file(folder: &Path, holiday: &Holiday, still: bool) -> Option<PathBuf> {
    let name = if still { format!("{}-poster.jpg", holiday.video) } else { format!("{}.mp4", holiday.video) };
    let path = folder.join(name);
    path.is_file().then_some(path)
}

#[derive(Default)]
struct Shared {
    /// The newest frame, taken by the window as it draws.
    frame: Mutex<Option<ColorImage>>,
    paused: Mutex<bool>,
    resumed: Condvar,
    stopped: AtomicBool,
    failed: AtomicBool,
}

impl Shared {
    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    /// Waits until `due` in time not spent paused; `lag` grows by any pause. False once stopped.
    fn wait(&self, due: Duration, start: Instant, lag: &mut Duration) -> bool {
        let mut paused = self.paused.lock().unwrap();
        loop {
            if self.stopped() {
                return false;
            }
            if *paused {
                let since = Instant::now();
                paused = self.resumed.wait(paused).unwrap();
                *lag += since.elapsed();
                continue;
            }
            let left = (due + *lag).saturating_sub(start.elapsed());
            if left.is_zero() {
                return true;
            }
            paused = self.resumed.wait_timeout(paused, left).unwrap().0;
        }
    }
}

/// Plays `source` from where `left` seconds of break should start, round and round, until stopped.
fn play(mut source: impl Source, left: f64, shared: &Shared, shown: impl Fn()) -> Result<(), ()> {
    let duration = source.duration();
    if !(duration.is_finite() && duration > 1.0) {
        return Err(());
    }
    let from = Holiday::start(duration, left);
    loop {
        // a round without a frame would spin
        let mut any = false;
        if !source.seek(from) {
            return Err(());
        }
        let (start, mut lag) = (Instant::now(), Duration::ZERO);
        while let Some((at, picture)) = source.next()? {
            // a seek lands on the key frame before
            if at < from {
                continue;
            }
            any = true;
            let due = Duration::from_secs_f64(at - from);
            // a frame that is already late is left out, so a slow decoder drops frames and not time
            if start.elapsed().saturating_sub(due + lag) > Duration::from_millis(80) {
                if shared.stopped() {
                    return Ok(());
                }
                continue;
            }
            let picture = picture();
            if !shared.wait(due, start, &mut lag) {
                return Ok(());
            }
            *shared.frame.lock().unwrap() = Some(picture);
            shown();
        }
        if !any {
            return Err(());
        }
    }
}

/// A film, or its still, on one window.
pub struct Film {
    shared: Arc<Shared>,
    texture: Option<TextureHandle>,
    since: Option<Instant>,
}

impl Film {
    /// `None` when its file isn't there. `still` shows the picture instead.
    pub fn open(
        ctx: &Context,
        window: ViewportId,
        folder: &Path,
        holiday: &Holiday,
        still: bool,
        left: f64,
    ) -> Option<Self> {
        let path = file(folder, holiday, still)?;
        let shared = Arc::new(Shared::default());
        let (worker, ctx) = (shared.clone(), ctx.clone());
        std::thread::Builder::new()
            .name("holiday film".into())
            .spawn(move || {
                let asked = Instant::now();
                let show = || ctx.request_repaint_of(window);
                let done = if still {
                    picture(&path).map(|picture| *worker.frame.lock().unwrap() = Some(picture)).ok_or(())
                } else {
                    // opening it took some of the break
                    let left = |asked: Instant| left - asked.elapsed().as_secs_f64();
                    decoder(&path).ok_or(()).and_then(|source| play(source, left(asked), &worker, show))
                };
                worker.failed.store(done.is_err(), Ordering::Release);
                show();
            })
            .ok()?;
        Some(Self { shared, texture: None, since: None })
    }

    /// It didn't open or broke off: the break goes on without it.
    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Acquire)
    }

    pub fn pause(&self, paused: bool) {
        let mut now = self.shared.paused.lock().unwrap();
        if *now != paused {
            *now = paused;
            self.shared.resumed.notify_all();
        }
    }

    /// The frame to draw, and how far it has faded in.
    pub fn frame(&mut self, ctx: &Context) -> Option<(&TextureHandle, f32)> {
        if let Some(frame) = self.shared.frame.lock().unwrap().take() {
            match &mut self.texture {
                Some(texture) => texture.set(frame, TextureOptions::LINEAR),
                None => self.texture = Some(ctx.load_texture("holiday film", frame, TextureOptions::LINEAR)),
            }
        }
        let texture = self.texture.as_ref()?;
        let t = (self.since.get_or_insert_with(Instant::now).elapsed().as_secs_f32() / 1.2).min(1.0);
        Some((texture, 1.0 - (1.0 - t) * (1.0 - t)))
    }
}

impl Drop for Film {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::Release);
        // under the lock, so a worker about to wait can't miss it
        let _paused = self.shared.paused.lock();
        self.shared.resumed.notify_all();
    }
}

#[cfg(windows)]
fn decoder(path: &Path) -> Option<impl Source + use<>> {
    crate::platform::film::Reader::open(path)
}

fn picture(path: &Path) -> Option<ColorImage> {
    let still = crate::themes::read(path)?;
    Some(ColorImage::from_rgba_unmultiplied([still.width, still.height], &still.rgba))
}

/// The films are Windows' to decode; elsewhere the app only runs for development.
#[cfg(not(windows))]
fn decoder(_: &Path) -> Option<impl Source + use<>> {
    struct Never;
    impl Source for Never {
        fn duration(&self) -> f64 {
            0.0
        }
        fn seek(&mut self, _: f64) -> bool {
            false
        }
        fn next(&mut self) -> Result<Option<Frame<'_>>, ()> {
            Err(())
        }
    }
    None::<Never>
}

/// The share of a normal curve below `x` standard deviations.
fn below(x: f64) -> f64 {
    // Abramowitz and Stegun 26.2.17, good to seven places
    let t = 1.0 / (1.0 + 0.231_641_9 * x.abs());
    let tail = [0.319_381_530, -0.356_563_782, 1.781_477_937, -1.821_255_978, 1.330_274_429];
    let sum = tail.iter().rev().fold(0.0, |sum, c| (sum + c) * t);
    let over = (-x * x / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt() * sum;
    if x < 0.0 { over } else { 1.0 - over }
}

/// The glow at the edges of a film: three bands, each blurred inward from just outside the screen. A quarter of the
/// screen's size, to stretch over it.
pub fn edges(glow: u32, size: Vec2) -> ColorImage {
    let (width, height) = (f64::from(size.x), f64::from(size.y));
    let u = width / 100.0;
    let bands = [(0.16, 3.0 * u, 10.0 * u), (0.48, 1.2 * u, 3.5 * u), (0.9, 0.25 * u, 0.8 * u)];
    let (w, h) = ((width / 4.0).ceil().max(1.0) as usize, (height / 4.0).ceil().max(1.0) as usize);
    // the bands' hole is a box, so its blur is one profile across times one down
    let profile = |n: usize, length: f64| -> Vec<[f64; 3]> {
        (0..n)
            .map(|i| {
                let x = (i as f64 + 0.5) / n as f64 * length;
                bands.map(|(_, inset, blur)| below((x - inset) / blur) - below((x - (length - inset)) / blur))
            })
            .collect()
    };
    let (across, down) = (profile(w, width), profile(h, height));
    let pixels = down
        .iter()
        .flat_map(|y| across.iter().map(move |x| (x, y)))
        .map(|(x, y)| {
            let clear: f64 = (0..3).map(|i| 1.0 - bands[i].0 * (1.0 - x[i] * y[i])).product();
            let alpha = ((1.0 - clear) * 255.0).round() as u8;
            Color32::from_rgba_unmultiplied((glow >> 16) as u8, (glow >> 8) as u8, glow as u8, alpha)
        })
        .collect();
    ColorImage::new([w, h], pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_core::breaks::scene::HOLIDAYS;
    use std::sync::atomic::AtomicUsize;

    /// Ten frames a second for `duration`, each a pixel that names it.
    struct Reel {
        duration: f64,
        next: usize,
        rounds: Arc<AtomicUsize>,
    }

    impl Source for Reel {
        fn duration(&self) -> f64 {
            self.duration
        }
        fn seek(&mut self, to: f64) -> bool {
            self.rounds.fetch_add(1, Ordering::Relaxed);
            self.next = ((to * 10.0) as usize).saturating_sub(3); // the key frame before
            true
        }
        fn next(&mut self) -> Result<Option<Frame<'_>>, ()> {
            let at = self.next as f64 / 10.0;
            let shade = self.next as u8;
            self.next += 1;
            let picture = move || ColorImage::filled([1, 1], Color32::from_gray(shade));
            Ok((at < self.duration).then(|| (at, Box::new(picture) as Box<dyn FnOnce() -> ColorImage>)))
        }
    }

    fn run(duration: f64, left: f64, frames: usize) -> (Result<(), ()>, Vec<u8>, usize) {
        let shared = Shared::default();
        let rounds = Arc::new(AtomicUsize::new(0));
        let seen = Mutex::new(Vec::new());
        let reel = Reel { duration, next: 0, rounds: rounds.clone() };
        let done = play(reel, left, &shared, || {
            let mut seen = seen.lock().unwrap();
            seen.push(shared.frame.lock().unwrap().take().unwrap().pixels()[0].r());
            shared.stopped.store(seen.len() >= frames, Ordering::Release);
        });
        (done, seen.into_inner().unwrap(), rounds.load(Ordering::Relaxed))
    }

    #[test]
    fn a_short_break_plays_the_ending_and_goes_round() {
        // 0.3 s left of a 2 s film: its last three frames, never the ones before, then again
        let (done, seen, rounds) = run(2.0, 0.3, 4);
        assert_eq!(done, Ok(()));
        assert!(seen.iter().all(|f| (17..20).contains(f)), "{seen:?}");
        assert!(rounds >= 2);
        assert_eq!(run(2.0, 60.0, 1).1, [0]);
    }

    #[test]
    fn a_film_without_length_or_frames_fails() {
        for duration in [0.0, 1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(run(duration, 60.0, 1).0, Err(()), "{duration}");
        }
    }

    #[test]
    fn windows_pixels_become_a_picture() {
        // two by two, each row with a pixel of padding
        let (blue, green, red, white) = ([255, 0, 0, 0], [0, 255, 0, 0], [0, 0, 255, 0], [255; 4]);
        let data = [blue, green, [9; 4], red, white, [9; 4]].concat();
        let top = [Color32::BLUE, Color32::GREEN];
        let bottom = [Color32::RED, Color32::WHITE];
        assert_eq!(from_rgb32(&data, 12, 2, 2, false).unwrap().pixels(), [top, bottom].concat());
        assert_eq!(from_rgb32(&data, 12, 2, 2, true).unwrap().pixels(), [bottom, top].concat());
        let longer = [&data[..], &[9; 12]].concat();
        assert_eq!(from_rgb32(&longer, 12, 2, 2, false).unwrap().pixels(), [top, bottom].concat());
        assert!(from_rgb32(&data[..23], 12, 2, 2, false).is_none());
        assert!(from_rgb32(&data, 4, 2, 2, false).is_none());
        assert!(from_rgb32(&data, 12, 2, 0, false).is_none());
    }

    #[test]
    fn a_paused_film_waits() {
        let shared = Arc::new(Shared::default());
        *shared.paused.lock().unwrap() = true;
        let film = Film { shared: shared.clone(), texture: None, since: None };
        let shown = Arc::new(AtomicUsize::new(0));
        let (worker, count) = (shared.clone(), shown.clone());
        let thread = std::thread::spawn(move || {
            let reel = Reel { duration: 2.0, next: 0, rounds: Default::default() };
            play(reel, 60.0, &worker, || {
                count.fetch_add(1, Ordering::Relaxed);
            })
        });
        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(shown.load(Ordering::Relaxed), 0);
        film.pause(false);
        std::thread::sleep(Duration::from_millis(350));
        assert!((1..=5).contains(&shown.load(Ordering::Relaxed)), "it carries on where it was, without a rush");
        drop(film);
        assert_eq!(thread.join().unwrap(), Ok(()));
    }

    #[test]
    fn no_file_no_film() {
        let folder = std::env::temp_dir().join(format!("pulse-films-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let christmas = &HOLIDAYS[1];
        let ctx = Context::default();
        for still in [false, true] {
            assert!(Film::open(&ctx, ViewportId::ROOT, &folder, christmas, still, 60.0).is_none());
        }
        // one that is there but isn't a film: it opens, fails, and the break carries on
        std::fs::write(folder.join("holiday-christmas.mp4"), b"not a film").unwrap();
        assert!(file(&folder, christmas, true).is_none());
        let film = Film::open(&ctx, ViewportId::ROOT, &folder, christmas, false, 60.0).unwrap();
        let since = Instant::now();
        while !film.failed() && since.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(film.failed());
        std::fs::remove_file(folder.join("holiday-christmas.mp4")).unwrap();
        std::fs::remove_dir(&folder).unwrap();
    }

    #[test]
    fn with_animations_off_the_still_shows_instead() {
        let folder = std::env::temp_dir().join(format!("pulse-still-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let poster = folder.join("holiday-christmas-poster.jpg");
        // off Windows only PNGs are read, and they are known by their contents
        std::fs::write(&poster, include_bytes!("../../../../docs/screenshots/rail-collapsed.png")).unwrap();
        let ctx = Context::default();
        let mut film = Film::open(&ctx, ViewportId::ROOT, &folder, &HOLIDAYS[1], true, 60.0).unwrap();
        let since = Instant::now();
        while film.frame(&ctx).is_none() && since.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!film.failed());
        let want = crate::themes::read(&poster).unwrap();
        assert_eq!(film.frame(&ctx).unwrap().0.resolution(), [want.width, want.height]);
        std::fs::remove_file(&poster).unwrap();
        std::fs::remove_dir(&folder).unwrap();
    }

    #[test]
    fn the_edges_glow_inward() {
        let image = edges(0x526EA8, eframe::egui::vec2(1440.0, 900.0));
        assert_eq!(image.resolution(), [360, 225]);
        let alpha = |x: usize, y: usize| image.pixels()[y * 360 + x].a();
        // at the very edge: the bands' shares of 0.16, 0.48 and 0.9 with 0.62, 0.63 and 0.62 of them there
        // the first pixel's middle is 2 points in, and a hundredth of the width is 14.4
        let share = |inset: f64, blur: f64| below((inset - 2.0 / 14.4) / blur);
        let clear = (1.0 - 0.16 * share(3.0, 10.0)) * (1.0 - 0.48 * share(1.2, 3.5)) * (1.0 - 0.9 * share(0.25, 0.8));
        assert!((f64::from(alpha(0, 112)) / 255.0 - (1.0 - clear)).abs() < 0.03, "{}", alpha(0, 112));
        assert!(alpha(0, 112) > alpha(10, 112) && alpha(10, 112) > alpha(40, 112) && alpha(180, 112) <= 1);
        assert_eq!((alpha(3, 50), alpha(60, 2)), (alpha(356, 174), alpha(299, 222)));
        assert!((below(0.0) - 0.5).abs() < 1e-6 && (below(1.0) - 0.841_345).abs() < 1e-5);
        assert!((below(-1.0) - 0.158_655).abs() < 1e-5);
    }
}
