use eframe::egui::{Pos2, Rect, Vec2, pos2};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Edge {
    Left,
    #[default]
    Right,
    Top,
    Bottom,
}

impl Edge {
    pub fn vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    fn distance(self, area: Rect, point: Pos2) -> f32 {
        match self {
            Self::Left => point.x - area.left(),
            Self::Right => area.right() - point.x,
            Self::Top => point.y - area.top(),
            Self::Bottom => area.bottom() - point.y,
        }
    }

    fn toward(delta: Vec2) -> Self {
        if delta.x.abs() > delta.y.abs() {
            if delta.x < 0.0 { Self::Left } else { Self::Right }
        } else if delta.y < 0.0 {
            Self::Top
        } else {
            Self::Bottom
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    #[default]
    Windows,
    Classic,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dock {
    pub edge: Edge,
    pub fraction: f32,
    pub tucked: bool,
    pub remaining: bool,
    pub show: bool,
    pub topmost: bool,
    pub peek: bool,
    pub look: Look,
    pub theme: eframe::egui::ThemePreference,
    pub monitor: Option<Pos2>,
}

impl Default for Dock {
    fn default() -> Self {
        Self {
            edge: Edge::Right,
            fraction: 0.5,
            tucked: false,
            remaining: false,
            show: true,
            topmost: true,
            peek: false,
            look: Look::Windows,
            theme: Default::default(),
            monitor: None,
        }
    }
}

impl Dock {
    pub fn effective_theme(&self) -> eframe::egui::ThemePreference {
        if self.look == Look::Classic { eframe::egui::ThemePreference::Dark } else { self.theme }
    }

    pub fn load() -> Self {
        prefs_path().and_then(std::fs::read_to_string).ok().and_then(|text| Self::decode(&text)).unwrap_or_default()
    }
    pub fn origin(&self, area: Rect, size: Vec2) -> Pos2 {
        let free = (area.size() - size).max(Vec2::ZERO);
        // Leave room to press against the screen edge on impact. A tucked sliver rests flush.
        let slack = free.min(Vec2::splat(if self.tucked { 0.0 } else { 16.0 }));
        let along =
            |extent: f32, length: f32| (extent * self.fraction - length * 0.5).clamp(0.0, (extent - length).max(0.0));
        if self.edge.vertical() {
            area.min
                + Vec2::new(
                    if self.edge == Edge::Left { slack.x } else { free.x - slack.x },
                    along(area.height(), size.y),
                )
        } else {
            area.min
                + Vec2::new(
                    along(area.width(), size.x),
                    if self.edge == Edge::Top { slack.y } else { free.y - slack.y },
                )
        }
    }

    // Geometry and velocity here are logical points; the viewport boundary converts physical monitor coordinates.
    pub fn drop_at(&mut self, area: Rect, point: Pos2, delta: Vec2, velocity: Vec2, same_monitor: bool) {
        let point = area.clamp(point);
        let edges = [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom];
        let share = |e: Edge| e.distance(area, point) / if e.vertical() { area.width() } else { area.height() };
        let nearest = edges.into_iter().min_by(|a, b| share(*a).total_cmp(&share(*b))).unwrap();
        let mut pinned = edges.into_iter().filter(|e| e.distance(area, point) <= 3.0);
        let coast = area.clamp(point + velocity * 0.1);
        let along = Edge::toward(velocity).vertical() != self.edge.vertical();
        let in_band = same_monitor && self.edge.distance(area, point) <= 160.0;
        let (edge, point, tuck) = if let Some(first) = pinned.next() {
            let corner = pinned.next().is_some();
            let edge = if same_monitor && self.edge.distance(area, point) <= 3.0 { self.edge } else { first };
            (edge, point, !corner && same_monitor && edge == self.edge && Edge::toward(delta) == edge)
        } else if velocity.length() < 500.0 {
            (nearest, coast, false)
        } else if in_band && along {
            (self.edge, coast, false)
        } else {
            let toward_x = if velocity.x < 0.0 { Edge::Left } else { Edge::Right };
            let toward_y = if velocity.y < 0.0 { Edge::Top } else { Edge::Bottom };
            let tx = toward_x.distance(area, point) / velocity.x.abs();
            let ty = toward_y.distance(area, point) / velocity.y.abs();
            let (edge, t) = if tx < ty { (toward_x, tx) } else { (toward_y, ty) };
            (edge, area.clamp(point + velocity * t), in_band && edge == self.edge && !along)
        };
        self.tucked = tuck;
        self.edge = edge;
        self.fraction = if edge.vertical() {
            (point.y - area.top()) / area.height()
        } else {
            (point.x - area.left()) / area.width()
        }
        .clamp(0.0, 1.0);
    }

    pub fn encode(&self) -> String {
        let monitor = self.monitor.map_or_else(String::new, |p| format!(" {} {}", p.x, p.y));
        // The saved token predates the Gloss label.
        let look = if self.look == Look::Classic { " Classic" } else { "" };
        format!(
            "{:?} {} {} {} {} {} {} {:?}{monitor}{look}\n",
            self.edge, self.fraction, self.tucked, self.remaining, self.show, self.topmost, self.peek, self.theme
        )
    }

    pub fn decode(text: &str) -> Option<Self> {
        let mut fields = text.split_whitespace().peekable();
        let edge = match fields.next()? {
            "Left" => Edge::Left,
            "Right" => Edge::Right,
            "Top" => Edge::Top,
            "Bottom" => Edge::Bottom,
            _ => return None,
        };
        let fraction = fields.next()?.parse().ok()?;
        if !(0.0..=1.0).contains(&fraction) {
            return None;
        }
        let mut dock = Self {
            edge,
            fraction,
            tucked: fields.next()?.parse().ok()?,
            remaining: fields.next()?.parse().ok()?,
            ..Default::default()
        };
        if let Some(show) = fields.next() {
            dock.show = show.parse().ok()?;
            dock.topmost = fields.next()?.parse().ok()?;
            dock.peek = fields.next()?.parse().ok()?;
            dock.theme = match fields.next()? {
                "System" => eframe::egui::ThemePreference::System,
                "Light" => eframe::egui::ThemePreference::Light,
                "Dark" => eframe::egui::ThemePreference::Dark,
                _ => return None,
            };
            if fields.peek().is_some_and(|s| *s != "Classic") {
                let x = fields.next()?;
                let point = pos2(x.parse().ok()?, fields.next()?.parse().ok()?);
                if !point.is_finite() {
                    return None;
                }
                dock.monitor = Some(point);
            }
            if fields.next() == Some("Classic") {
                dock.look = Look::Classic;
            }
        }
        Some(dock)
    }
}

pub fn prefs_path() -> std::io::Result<PathBuf> {
    #[cfg(windows)]
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "LOCALAPPDATA is missing"))?
        .join("Pulse");
    #[cfg(not(windows))]
    let dir = std::env::current_exe()?.parent().expect("executable directory").to_owned();
    Ok(dir.join("rail.settings"))
}

pub fn save(path: &std::path::Path, dock: Dock) -> std::io::Result<()> {
    pulse_core::storage::write_atomic(path, dock.encode().as_bytes())
}

pub fn monitor_at(screens: &[Rect], point: Pos2) -> Option<Rect> {
    screens.iter().copied().min_by(|a, b| a.distance_sq_to_pos(point).total_cmp(&b.distance_sq_to_pos(point)))
}

#[cfg(windows)]
pub fn work_area(screen: Rect) -> Rect {
    // Query the work area of this physical monitor so the sliver stays clear of the taskbar.
    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct Bounds {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct MonitorInfo {
        size: u32,
        monitor: Bounds,
        work: Bounds,
        flags: u32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MonitorFromPoint(point: Point, flags: u32) -> *mut std::ffi::c_void;
        fn GetMonitorInfoW(monitor: *mut std::ffi::c_void, info: *mut MonitorInfo) -> i32;
    }
    let center = screen.center();
    let mut info = MonitorInfo { size: size_of::<MonitorInfo>() as u32, ..Default::default() };
    // Both calls are synchronous; info is writable for exactly the size declared in its header.
    unsafe {
        let monitor = MonitorFromPoint(Point { x: center.x as i32, y: center.y as i32 }, 2);
        if !monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0 {
            return Rect::from_min_max(
                pos2(info.work.left as f32, info.work.top as f32),
                pos2(info.work.right as f32, info.work.bottom as f32),
            );
        }
    }
    screen
}

pub fn logical_rect(rect: Rect, pixels_per_point: f32) -> Rect {
    Rect::from_min_max(
        pos2(rect.min.x / pixels_per_point, rect.min.y / pixels_per_point),
        pos2(rect.max.x / pixels_per_point, rect.max.y / pixels_per_point),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::vec2;

    #[test]
    fn replacing_saved_preferences_restores_the_new_selection() {
        let path = std::env::current_exe().unwrap().with_extension(format!("{}.test-settings", std::process::id()));
        save(&path, Dock::default()).unwrap();
        let changed = Dock { edge: Edge::Left, fraction: 0.75, tucked: true, remaining: true, ..Dock::default() };
        assert_eq!(Dock::decode("Left 0.75 true true"), Some(changed));
        let changed = Dock {
            show: false,
            topmost: false,
            peek: true,
            theme: eframe::egui::ThemePreference::Light,
            monitor: Some(pos2(-1240.0, 700.0)),
            ..changed
        };
        assert_eq!(Dock::decode("Left 0.75 true true false false true Light -1240 700"), Some(changed));
        let changed = Dock { look: Look::Classic, ..changed };
        let saved_gloss = "Left 0.75 true true false false true Light -1240 700 Classic\n";
        assert_eq!(Dock::decode(saved_gloss), Some(changed));
        assert_eq!(changed.encode(), saved_gloss);
        let no_monitor = Dock { monitor: None, ..changed };
        assert_eq!(Dock::decode(&no_monitor.encode()), Some(no_monitor));
        save(&path, changed).unwrap();
        assert_eq!(Dock::decode(&std::fs::read_to_string(&path).unwrap()), Some(changed));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn widescreen_drops_edge_slides_and_corner_pushes() {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(3000.0, 900.0));
        let mut dock = Dock::default();
        dock.drop_at(area, pos2(800.0, 450.0), Vec2::ZERO, Vec2::ZERO, true);
        assert_eq!(dock.edge, Edge::Left);
        dock.drop_at(area, pos2(20.0, 650.0), vec2(5.0, 250.0), vec2(20.0, 1200.0), true);
        assert_eq!(dock.edge, Edge::Left);
        assert!(!dock.tucked);
        dock.drop_at(area, pos2(1.0, 1.0), vec2(-150.0, -10.0), Vec2::ZERO, true);
        assert_eq!(dock.edge, Edge::Left);
        assert!(!dock.tucked);
    }

    #[test]
    fn a_failed_replacement_cleans_up_its_temporary_file() {
        let dir = std::env::current_exe().unwrap().with_extension(format!("{}.test-directory", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("rail.settings");
        std::fs::create_dir(&path).unwrap();
        assert!(save(&path, Dock::default()).is_err());
        std::fs::remove_dir(path).unwrap();
        std::fs::remove_dir(dir).unwrap(); // Fails if a temporary file was left behind.
    }

    #[test]
    fn dragging_and_flicking_across_displays_and_into_own_edge() {
        let main = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1040.0));
        let left = Rect::from_min_size(pos2(-2560.0, -160.0), vec2(2560.0, 1440.0));
        let target = monitor_at(&[main, left], pos2(-2400.0, -120.0)).unwrap();
        assert_eq!(target, left);
        let area = logical_rect(target, 2.0);
        let mut dock = Dock::default();
        dock.drop_at(area, pos2(-1200.0, -79.0), vec2(-300.0, -20.0), Vec2::ZERO, false);
        assert_eq!(dock.edge, Edge::Top);
        assert_eq!(dock.origin(area, vec2(200.0, 42.0)), pos2(-1280.0, -64.0));
        assert!(!dock.tucked);
        dock.drop_at(area, area.center(), vec2(15.0, 40.0), vec2(200.0, 1100.0), true);
        assert_eq!(dock.edge, Edge::Bottom);
        assert!(!dock.tucked);
        dock.drop_at(area, pos2(-400.0, area.bottom() - 1.0), vec2(1.0, 10.0), Vec2::ZERO, true);
        assert!(dock.tucked);
        assert_eq!(Dock::decode(&dock.encode()), Some(dock));
        assert!(Dock::decode("Bottom NaN true false").is_none());
    }
}
