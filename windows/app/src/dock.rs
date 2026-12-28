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

    /// How far `delta` goes toward this edge (negative: away from it).
    fn into(self, delta: Vec2) -> f32 {
        match self {
            Self::Left => -delta.x,
            Self::Right => delta.x,
            Self::Top => -delta.y,
            Self::Bottom => delta.y,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Look {
    #[default]
    Windows,
    Classic,
    /// A look for each mode, as Settings › Appearance has it. It's saved there; this file keeps the Windows look for it.
    Themes(&'static crate::themes::Worn),
}

/// How much of the rail shows. Where it's chosen it's in this order, as on the Mac.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RailView {
    /// The agents ring, and each other one while it needs the user.
    NeedsMe,
    /// Every ring, small until the pointer is over the rail.
    #[default]
    Hover,
    Expanded,
}

impl RailView {
    pub const CHOICES: [(Self, &'static str); 3] =
        [(Self::NeedsMe, "Only what needs me"), (Self::Hover, "Grow on hover"), (Self::Expanded, "Always expanded")];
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
    pub view: RailView,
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
            view: RailView::Hover,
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
    /// The landing rules are the Mac's `DockEdge.landing`: a pointer stopped by the `display`'s edge, or 8 points past
    /// the work area onto the taskbar, was pushed there, so its speed says nothing unless it already pulls away.
    pub fn drop_at(&mut self, area: Rect, display: Rect, released: Pos2, velocity: Vec2) {
        let point = area.clamp(released);
        let edges = [Edge::Right, Edge::Left, Edge::Top, Edge::Bottom];
        let share = |e: Edge| e.distance(area, point) / if e.vertical() { area.width() } else { area.height() };
        let nearest = edges.into_iter().min_by(|a, b| share(*a).total_cmp(&share(*b))).unwrap();
        let pinned = edges.map(|e| {
            (e.distance(display, released).abs() <= 2.0 || e.into(released - point) >= 8.0) && e.into(velocity) >= -50.0
        });
        let is_pinned = |edge| edges.into_iter().zip(pinned).any(|(e, pinned)| pinned && e == edge);
        let first = edges.into_iter().find(|e| is_pinned(*e));
        let corner = pinned.iter().filter(|pinned| **pinned).count() > 1;
        let coast = area.clamp(point + velocity * 0.1);
        let (across, sideways) = if self.edge.vertical() { (velocity.x, velocity.y) } else { (velocity.y, velocity.x) };
        let in_band = self.edge.distance(area, point) <= 160.0;
        let (edge, point, tuck) = if is_pinned(self.edge) {
            (self.edge, point, !corner)
        } else if let Some(first) = first {
            (first, point, false)
        } else if velocity.length() < 500.0 {
            (nearest, coast, false)
        } else if in_band && self.edge.into(velocity) > sideways.abs() {
            (self.edge, point, true)
        } else if in_band && sideways.abs() > across.abs() {
            (self.edge, coast, false)
        } else {
            let toward_x = if velocity.x < 0.0 { Edge::Left } else { Edge::Right };
            let toward_y = if velocity.y < 0.0 { Edge::Top } else { Edge::Bottom };
            let tx = toward_x.distance(area, point) / velocity.x.abs();
            let ty = toward_y.distance(area, point) / velocity.y.abs();
            let (edge, t) = if tx < ty { (toward_x, tx) } else { (toward_y, ty) };
            (edge, area.clamp(point + velocity * t), false)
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
        // Named and last: a version that doesn't know it stops reading before it.
        let view = match self.view {
            RailView::NeedsMe => " view=needsMe",
            RailView::Hover => "",
            RailView::Expanded => " view=expanded",
        };
        format!(
            "{:?} {} {} {} {} {} {} {:?}{monitor}{look}{view}\n",
            self.edge, self.fraction, self.tucked, self.remaining, self.show, self.topmost, self.peek, self.theme
        )
    }

    pub fn decode(text: &str) -> Option<Self> {
        let (views, fields): (Vec<_>, Vec<_>) = text.split_whitespace().partition(|s| s.starts_with("view="));
        let mut fields = fields.into_iter().peekable();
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
            view: match views.first() {
                Some(&"view=needsMe") => RailView::NeedsMe,
                Some(&"view=expanded") => RailView::Expanded,
                _ => RailView::Hover,
            },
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
        // The rail's view comes after all that. One this version doesn't know costs only itself.
        for (view, _) in RailView::CHOICES {
            for look in [Look::Windows, Look::Classic] {
                for monitor in [None, changed.monitor] {
                    let dock = Dock { view, look, monitor, ..changed };
                    assert_eq!(Dock::decode(&dock.encode()), Some(dock));
                }
            }
        }
        assert_eq!(Dock::decode(&saved_gloss.replace('\n', " view=sideways\n")), Some(changed));
        let plain = Dock { look: Look::Windows, ..no_monitor };
        assert_eq!(Dock::decode(&plain.encode().replace('\n', " view=sideways\n")), Some(plain));
        save(&path, changed).unwrap();
        assert_eq!(Dock::decode(&std::fs::read_to_string(&path).unwrap()), Some(changed));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn drops_throws_and_pushes_land_as_on_the_mac() {
        use Edge::*;
        // The Mac's own cases (Checks/OverlayChecks.swift), y turned over: 34 points of bar along the top.
        let display = Rect::from_min_size(Pos2::ZERO, vec2(1710.0, 1107.0));
        let area = Rect::from_min_max(pos2(0.0, 34.0), display.max);
        let cases = [
            ("a throw from mid-screen", Top, (855.0, 550.0), (1500.0, -200.0), Right, false),
            ("off its edge and across", Right, (1680.0, 550.0), (-900.0, -120.0), Left, false),
            ("a slow drop", Left, (1510.0, 550.0), (-150.0, 0.0), Right, false),
            ("30% in from its side", Right, (1197.0, 400.0), (40.0, 0.0), Right, false),
            ("60% in", Right, (684.0, 550.0), (0.0, 0.0), Left, false),
            ("a slide along its edge", Right, (1650.0, 550.0), (150.0, 1500.0), Right, false),
            ("the same throw near another", Top, (1650.0, 550.0), (150.0, 1500.0), Bottom, false),
            ("pulled out of its edge", Right, (1410.0, 550.0), (150.0, 1500.0), Bottom, false),
            ("a flick into its edge", Right, (1650.0, 500.0), (1500.0, 300.0), Right, true),
            ("a flick near a corner", Right, (1650.0, 1080.0), (1500.0, 1400.0), Right, true),
            ("an ordinary drop near it", Right, (1650.0, 500.0), (150.0, 0.0), Right, false),
            ("a flick from 300 points", Right, (1410.0, 500.0), (1500.0, 0.0), Right, false),
            // Recorded drags.
            ("thrown up off the right", Right, (1395.0, 318.0), (-1970.0, -1530.0), Top, false),
            ("pushed and slid", Top, (1060.0, 0.0), (448.0, -552.0), Top, true),
            ("slid down its edge", Left, (0.0, 514.0), (0.0, 333.0), Left, true),
            ("pushed into another", Left, (647.0, 1107.0), (-45.0, 0.0), Bottom, false),
            ("thrown into another", Top, (0.0, 489.0), (-1836.0, 1075.0), Left, false),
            ("short of the display's top", Top, (1118.0, 3.0), (0.0, 0.0), Top, true),
            ("onto the bar from elsewhere", Left, (900.0, 23.0), (0.0, 0.0), Top, false),
            ("5 points onto the bar", Top, (900.0, 29.0), (0.0, 0.0), Top, false),
            ("already pulling away", Right, (1710.0, 607.0), (-900.0, 0.0), Left, false),
            ("into a corner of its own", Top, (1710.0, 0.0), (1461.0, 0.0), Top, false),
            ("into a corner from elsewhere", Bottom, (0.0, 0.0), (0.0, 0.0), Left, false),
        ];
        for (name, from, at, velocity, edge, tucked) in cases {
            let mut dock = Dock { edge: from, ..Dock::default() };
            dock.drop_at(area, display, at.into(), velocity.into());
            assert_eq!((dock.edge, dock.tucked), (edge, tucked), "{name}");
        }
        let mut dock = Dock { edge: Bottom, ..Dock::default() };
        dock.drop_at(area, display, pos2(855.0, 957.0), vec2(120.0, -1500.0));
        assert_eq!(dock.edge, Top);
        let meets = 855.0 + 120.0 * (957.0 - 34.0) / 1500.0;
        assert!((dock.fraction * 1710.0 - meets).abs() < 0.5, "it lands where its path meets the edge");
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
        dock.drop_at(area, area, pos2(-1200.0, -79.0), Vec2::ZERO);
        assert_eq!(dock.edge, Edge::Top);
        assert_eq!(dock.origin(area, vec2(200.0, 42.0)), pos2(-1280.0, -64.0));
        assert!(!dock.tucked);
        dock.drop_at(area, area, area.center(), vec2(200.0, 1100.0));
        assert_eq!(dock.edge, Edge::Bottom);
        assert!(!dock.tucked);
        dock.drop_at(area, area, pos2(-400.0, area.bottom() - 1.0), Vec2::ZERO);
        assert!(dock.tucked);
        assert_eq!(Dock::decode(&dock.encode()), Some(dock));
        assert!(Dock::decode("Bottom NaN true false").is_none());
    }
}
