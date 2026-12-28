use crate::dock::Look;
use crate::themes::Dress;
use eframe::egui::{self, Color32};
use pulse_core::ProviderId;
use pulse_core::themes::{ColorScheme, skin::Groove};

#[derive(Clone, Copy)]
pub struct Palette {
    pub surface: Color32,
    pub group: Color32,
    pub border: Color32,
    pub primary: Color32,
    pub secondary: Color32,
    pub track: Color32,
    pub alert: Color32,
    /// An agent or a thread waiting on the user.
    pub waiting: Color32,
    /// A thread holding up work.
    pub holding: Color32,
    accents: [Color32; 5],
    pub control: Color32,
    control_hover: Color32,
    pub toggle_on: Color32,
    pub toggle_knob: Color32,
    pub gloss: bool,
    pub stale: f32,
    /// The theme these colours are from.
    pub dress: Option<&'static Dress>,
    battery: Option<Color32>,
}

pub const CLEAR: Color32 = Color32::TRANSPARENT;
pub const TEXTURE_TINT: Color32 = Color32::WHITE;
pub const COPIED: Color32 = Color32::from_rgb(26, 128, 51);
/// A picture's tint under 42% black.
pub const DIMMED: Color32 = Color32::from_gray(148);
/// The strokes around the part of a wallpaper that shows, by width.
pub const CROP_OUTLINE: [(f32, Color32); 2] = [(4.0, Color32::from_black_alpha(179)), (2.0, Color32::WHITE)];
const ALERT_RED: Color32 = Color32::from_rgb(255, 66, 69);
/// The cup's badge while breaks are paused, and the mark on it.
pub const PAUSED: Color32 = Color32::from_rgb(255, 146, 48);
pub const ON_PAUSED: Color32 = Color32::BLACK;

/// A colour the user chose: 0xRRGGBB.
pub fn rgb(hex: u32) -> Color32 {
    let [_, r, g, b] = hex.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

/// The disc under an agent's icon, the same in every look, its rim, and what is written on it.
pub const DISC: Color32 = Color32::from_gray(31);
pub const DISC_RIM: Color32 = Color32::from_rgba_premultiplied(77, 77, 77, 77);
const DISC_INK: Color32 = Color32::from_gray(222);
/// A ring's small badge, with a white mark on it.
pub const BADGE: Color32 = Color32::from_gray(77);

pub fn rgba([r, g, b, a]: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Black over the live desktop, from 0 to 1.
pub fn veil(strength: f32) -> Color32 {
    Color32::from_black_alpha((255.0 * strength).round() as u8)
}

pub fn tray_ink(light: bool) -> u8 {
    if light { 24 } else { TEXTURE_TINT.r() }
}

const WINDOWS_DARK: Palette = Palette {
    surface: Color32::from_gray(32),
    group: Color32::from_gray(43),
    border: Color32::from_gray(60),
    primary: Color32::WHITE,
    secondary: Color32::from_gray(204),
    track: Color32::from_gray(69),
    alert: ALERT_RED,
    waiting: Color32::from_rgb(255, 146, 48),
    holding: Color32::from_rgb(0, 210, 224),
    accents: [
        Color32::from_rgb(255, 87, 0),
        Color32::from_rgb(0, 83, 255),
        Color32::from_rgb(255, 180, 0),
        Color32::from_rgb(128, 33, 255),
        Color32::from_rgb(0, 208, 247),
    ],
    control: Color32::from_gray(55),
    control_hover: Color32::from_gray(64),
    toggle_on: Color32::from_rgb(107, 196, 243),
    toggle_knob: Color32::from_gray(26),
    gloss: false,
    stale: 0.5,
    dress: None,
    battery: None,
};

const WINDOWS_LIGHT: Palette = Palette {
    surface: Color32::from_gray(243),
    group: Color32::from_gray(251),
    border: Color32::from_gray(229),
    primary: Color32::from_gray(26),
    secondary: Color32::from_gray(96),
    track: Color32::from_gray(218),
    alert: Color32::from_rgb(177, 33, 22),
    waiting: Color32::from_rgb(157, 93, 0),
    holding: Color32::from_rgb(0, 105, 112),
    accents: WINDOWS_DARK.accents,
    control: Color32::from_gray(251),
    control_hover: Color32::from_gray(246),
    toggle_on: Color32::from_rgb(0, 95, 184),
    toggle_knob: Color32::WHITE,
    gloss: false,
    stale: 0.65,
    dress: None,
    battery: None,
};

const CLASSIC: Palette = Palette {
    surface: Color32::from_rgb(6, 6, 8),
    group: Color32::from_rgb(24, 24, 27),
    primary: Color32::from_gray(218),
    secondary: Color32::from_gray(230),
    track: Color32::from_rgb(48, 48, 51),
    control: Color32::from_gray(50),
    toggle_on: Color32::from_rgb(0, 122, 255),
    toggle_knob: Color32::WHITE,
    gloss: true,
    ..WINDOWS_DARK
};

impl Palette {
    pub const fn of(look: Look, dark: bool) -> Self {
        match (look, dark) {
            (Look::Classic, _) => CLASSIC,
            (Look::Windows, true) => WINDOWS_DARK,
            (Look::Windows, false) => WINDOWS_LIGHT,
            (Look::Themes(worn), true) => worn.dark,
            (Look::Themes(worn), false) => worn.light,
        }
    }

    /// A theme's colours. The controls between its surface and its ink are Pulse's.
    pub fn dressed(dress: &'static Dress) -> Self {
        let color = rgba;
        let skin = &dress.skin;
        // Settings, Usage and menus share the wallpaper's ink but draw a solid background.
        let ground = match &dress.backdrop {
            Some(b) if b.reading.light && skin.ground_scheme() == ColorScheme::Light => WINDOWS_DARK.surface,
            Some(b) if !b.reading.light && skin.ground_scheme() == ColorScheme::Dark => WINDOWS_LIGHT.surface,
            _ => color(skin.ground().srgb8()).to_opaque(),
        };
        let primary = skin.ink.primary.as_ref().map_or_else(
            || if skin.ground_scheme() == ColorScheme::Light { Color32::BLACK } else { Color32::WHITE },
            |ink| color(ink.srgb8()),
        );
        let toward_ink = |part| ground.lerp_to_gamma(primary.to_opaque(), part);
        let accents = &skin.accents;
        // macOS' orange and teal, which no theme changes.
        let (waiting, holding) = if skin.ground_scheme() == ColorScheme::Light {
            (Color32::from_rgb(255, 141, 40), Color32::from_rgb(0, 195, 208))
        } else {
            (CLASSIC.waiting, CLASSIC.holding)
        };
        Self {
            waiting,
            holding,
            surface: ground,
            group: toward_ink(0.07),
            border: skin.border.as_ref().map_or_else(|| toward_ink(0.17), |b| color(b.srgb8())),
            primary,
            secondary: color(skin.ink.secondary.srgb8()),
            track: if skin.groove.is_some() {
                toward_ink(0.16) // its rings and bars have floors of their own; this is for everything flat on its slab
            } else if skin.glass == Some(true) && dress.backdrop.is_none() {
                Color32::from_gray(80) // a bright desktop turns the veiled panel as grey as the Mac's track
            } else {
                color(skin.track.srgb8())
            },
            alert: skin.ink.alert.as_ref().map_or(CLASSIC.alert, |a| color(a.srgb8())),
            accents: [&accents.claude, &accents.codex, &accents.grok, &accents.antigravity, &accents.antigravity2]
                .map(|a| color(a.srgb8())),
            control: toward_ink(0.14),
            control_hover: toward_ink(0.2),
            stale: skin.stale as f32,
            dress: Some(dress),
            battery: accents.battery.as_ref().map(|b| color(b.srgb8())),
            ..CLASSIC
        }
    }

    pub fn groove(self) -> Option<&'static Groove> {
        self.dress.and_then(|dress| dress.skin.groove.as_deref())
    }

    /// The ink of a mark in the middle of a ring.
    pub fn on_ring(self) -> Color32 {
        self.groove().map_or(self.primary, |groove| rgba(groove.on_face.srgb8()))
    }

    /// The ink of words on an agent's disc.
    pub fn on_bubble(self) -> Color32 {
        self.groove().and_then(|groove| groove.bubble_ink.as_ref()).map_or(DISC_INK, |ink| rgba(ink.srgb8()))
    }

    /// The palette of the look in use, for a surface drawn without one at hand.
    pub fn worn(ui: &egui::Ui) -> Self {
        let look = ui.ctx().data(|d| d.get_temp(egui::Id::unique("look"))).unwrap_or_default();
        Self::of(look, ui.visuals().dark_mode)
    }

    pub fn install(ctx: &egui::Context, look: Look) {
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("look"), look));
        ctx.all_styles_mut(|style| Self::of(look, style.visuals.dark_mode).apply(&mut style.visuals));
    }

    #[cfg(any(windows, test))]
    pub fn inactive_caption_text(self, dark: bool) -> Color32 {
        // Windows blends the inactive button ink at 40% over the caption.
        let button_ink = if dark { 255 } else { 0 };
        let blend = |c| ((3 * u16::from(c) + 2 * button_ink + 2) / 5) as u8;
        Color32::from_rgb(blend(self.surface.r()), blend(self.surface.g()), blend(self.surface.b()))
    }

    pub fn accent(self, provider: ProviderId, pool: usize) -> Color32 {
        self.accents[match (provider, pool) {
            (ProviderId::Claude, _) => 0,
            (ProviderId::Codex, _) => 1,
            (ProviderId::Grok, _) => 2,
            (ProviderId::Antigravity, 0) => 3,
            (ProviderId::Antigravity, _) => 4,
        }]
    }

    pub fn apply(self, v: &mut egui::Visuals) {
        v.override_text_color = Some(self.primary);
        v.weak_text_color = Some(self.secondary);
        v.hyperlink_color = self.primary;
        v.panel_fill = self.surface;
        v.window_fill = self.control;
        v.window_stroke = egui::Stroke::new(1.0, self.border);
        v.faint_bg_color = self.group;
        v.extreme_bg_color = self.track;
        v.text_edit_bg_color = Some(self.surface);
        v.warn_fg_color = self.alert;
        v.error_fg_color = self.alert;
        v.selection.bg_fill = self.track;
        v.selection.stroke.color = self.primary;
        v.widgets.noninteractive.bg_fill = self.surface;
        v.widgets.noninteractive.weak_bg_fill = self.surface;
        v.widgets.noninteractive.fg_stroke.color = self.primary;
        v.widgets.noninteractive.bg_stroke.color = self.border;
        for (widget, fill, outline) in [
            (&mut v.widgets.inactive, self.control, self.border),
            (&mut v.widgets.open, self.control, self.border),
            (&mut v.widgets.hovered, self.control_hover, self.border),
            (&mut v.widgets.active, self.control_hover, self.primary),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = egui::Stroke::new(1.0, outline);
            widget.fg_stroke.color = self.primary;
        }
        if self.gloss {
            v.widgets.inactive.bg_stroke = egui::Stroke::NONE;
        }
    }

    pub fn light(self) -> bool {
        // Dark words.
        u16::from(self.primary.r()) + u16::from(self.primary.g()) + u16::from(self.primary.b()) < 384
    }

    /// The battery ring at a normal charge.
    pub fn battery(self) -> Color32 {
        let system = if self.light() { Color32::from_rgb(52, 199, 89) } else { Color32::from_rgb(48, 209, 88) };
        self.battery.unwrap_or(system)
    }

    /// A break's countdown while its colour is the default one; `None`: the colour the break settings give.
    pub fn break_bar(self) -> Option<Color32> {
        self.dress.and_then(|dress| dress.skin.accents.break_bar.as_ref()).map(|c| rgba(c.srgb8()))
    }

    /// What Codex says in the pet's card.
    pub fn bubble(self) -> Color32 {
        if self.light() { Color32::from_gray(230) } else { Color32::from_gray(41) }
    }

    /// The battery ring at a low charge, and the pet's while a call connects.
    pub fn low(self) -> Color32 {
        if self.light() { Color32::from_rgb(255, 204, 0) } else { Color32::from_rgb(255, 214, 10) }
    }

    /// The mark before a warning.
    pub fn warning(self) -> Color32 {
        if self.light() { Color32::from_rgb(179, 92, 0) } else { Color32::from_rgb(255, 159, 10) }
    }

    /// What lies behind words on a wallpaper.
    pub fn backing(self) -> Color32 {
        if self.light() { Color32::from_white_alpha(34) } else { Color32::from_black_alpha(40) }
    }

    pub fn cap_well(self) -> Color32 {
        if self.light() { Color32::from_rgb(198, 201, 209) } else { Color32::from_white_alpha(36) }
    }

    pub fn cap_edge(self) -> Color32 {
        if self.light() { Color32::from_rgba_unmultiplied(62, 67, 80, 42) } else { Color32::from_white_alpha(41) }
    }

    pub fn cap_ink(self) -> Color32 {
        if self.light() { Color32::from_rgb(42, 44, 49) } else { self.primary }
    }
}

pub fn panel_edge(visuals: &egui::Visuals) -> egui::Stroke {
    if visuals.panel_fill == CLEAR { egui::Stroke::NONE } else { visuals.window_stroke }
}

pub fn cap_level() -> [Color32; 2] {
    [Color32::from_white_alpha(107), Color32::from_white_alpha(51)]
}

pub fn cap_glint(strength: f32, light: bool) -> Color32 {
    let peak = if light { 0.55 } else { 0.22 };
    Color32::from_white_alpha((255.0 * peak * strength).round() as u8)
}

pub fn gloss_highlight(alpha: f32) -> Color32 {
    Color32::from_white_alpha((255.0 * alpha).round() as u8)
}

pub fn gloss_rim(depth: f32) -> Color32 {
    if depth < 0.5 {
        Color32::from_white_alpha(107).lerp_to_gamma(CLASSIC.track, depth * 2.0)
    } else {
        CLASSIC.track.lerp_to_gamma(Color32::from_gray(28), depth * 2.0 - 1.0)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::plug::Pane;
    use egui::{Rect, Shape, Stroke, epaint::RectShape};
    use pulse_core::{Scenario, StubService};
    use std::{fs, path::Path};

    pub const LOOKS: [(Look, bool); 3] = [(Look::Windows, true), (Look::Windows, false), (Look::Classic, true)];

    pub fn contrast(a: Color32, b: Color32) -> f32 {
        let [a, b] = [a, b].map(|color| {
            let [r, g, b, _] = egui::Rgba::from(color).to_array();
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        });
        a.max(b) / a.min(b)
    }

    pub fn painted_shapes(out: &egui::FullOutput) -> Vec<&Shape> {
        fn visit<'a>(shape: &'a Shape, found: &mut Vec<&'a Shape>) {
            match shape {
                Shape::Vec(children) => children.iter().for_each(|child| visit(child, found)),
                _ => found.push(shape),
            }
        }
        let mut shapes = Vec::new();
        for shape in &out.shapes {
            visit(&shape.shape, &mut shapes);
        }
        shapes
    }

    fn smallest_frame_around<'a>(shapes: &[&'a Shape], text: Rect) -> &'a RectShape {
        shapes
            .iter()
            .filter_map(|shape| match shape {
                Shape::Rect(rect) if rect.fill.is_opaque() && rect.rect.contains_rect(text) => Some(rect),
                _ => None,
            })
            .min_by(|a, b| a.rect.area().total_cmp(&b.rect.area()))
            .expect("painted frame around text")
    }

    #[test]
    fn an_open_choice_paints_the_palette_in_all_three_looks() {
        for (look, dark) in LOOKS {
            let ctx = egui::Context::default();
            ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
            Palette::install(&ctx, look);
            let palette = Palette::of(look, dark);
            let marks = crate::ring::Marks::load(&ctx);
            ctx.enable_accesskit();
            let mut chosen = 0;
            let mut render = |time, events| {
                ctx.run_ui(egui::RawInput { time: Some(time), events, ..Default::default() }, |ui| {
                    if palette.gloss {
                        crate::classic::panel(ui, 0.0, &marks.gloss, false, None);
                    }
                    crate::settings::choice(ui, "Size", "size", &mut chosen, &[(0, "Small"), (1, "Large")]);
                })
            };
            let mut closed = render(0.0, vec![]);
            closed.textures_delta.clear();
            let tree = closed.platform_output.accesskit_update.unwrap();
            let menu = tree.nodes.iter().find(|(_, n)| n.role() == egui::Role::ComboBox).unwrap().0;
            render(0.25, vec![crate::tests::click(menu)]).textures_delta.clear();
            render(0.5, vec![]).textures_delta.clear();
            let mut out = render(0.75, vec![]);
            out.textures_delta.clear();
            let shapes = painted_shapes(&out);
            let menu_text = shapes
                .iter()
                .find_map(|shape| match shape {
                    Shape::Text(text) if text.galley.text() == "Large" => Some(text),
                    _ => None,
                })
                .expect("open choice text");
            let panel = smallest_frame_around(&shapes, menu_text.visual_bounding_rect());
            assert_eq!(panel.fill, palette.control, "popup fill for {look:?}, dark={dark}");
            assert_eq!(menu_text.fallback_color, palette.primary, "popup ink for {look:?}, dark={dark}");
            assert_eq!(panel.stroke, Stroke::new(1.0, palette.border), "popup edge for {look:?}, dark={dark}");
        }
    }

    #[test]
    fn settings_paints_resting_controls_and_an_inset_command_box_in_all_three_looks() {
        for (look, dark) in LOOKS {
            let ctx = egui::Context::default();
            ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
            Palette::install(&ctx, look);
            let palette = Palette::of(look, dark);
            let service = StubService::new(Scenario::Typical, std::time::Duration::ZERO);
            let marks = crate::ring::Marks::load(&ctx);
            let mut settings = crate::settings::Settings::new(Default::default());
            ctx.enable_accesskit();
            let mut plugs = crate::plug::tests::themed(&ctx, look);
            let theme = if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light };
            let mut dock = crate::dock::Dock { look, theme, ..Default::default() };
            let frame = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(650.0, 1050.0));
            let input = egui::RawInput { screen_rect: Some(frame), ..Default::default() };
            let mut paint = |pane| {
                settings.pane = pane;
                let mut out =
                    ctx.run_ui(input.clone(), |ui| settings.draw(ui, &service, &mut dock, &marks, &mut plugs));
                out.textures_delta.clear();
                out
            };
            let out = paint(Pane::Appearance);
            let shapes = painted_shapes(&out);
            let bounds = |shapes: &[&Shape], prefix: &str| {
                shapes
                    .iter()
                    .find_map(|shape| match shape {
                        Shape::Text(text) if text.galley.text().starts_with(prefix) => {
                            Some(text.visual_bounding_rect())
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("no painted {prefix}"))
            };
            let outline = Stroke::new(1.0, palette.border);
            let control_outline = if look == Look::Classic { Stroke::NONE } else { outline };
            let outer = shapes.iter().find_map(|shape| match shape {
                Shape::Rect(rect) if rect.rect == frame && rect.fill == palette.surface => Some(rect.stroke),
                _ => None,
            });
            assert_eq!(outer, Some(control_outline), "Settings outer edge for {look:?}, dark={dark}");
            let tree = out.platform_output.accesskit_update.as_ref().unwrap();
            let mode = tree.nodes.iter().find(|(_, n)| n.label() == Some("Mode")).unwrap();
            let (mode_id, mode_name) = (mode.0, mode.1.value().unwrap().to_owned());
            let control = smallest_frame_around(&shapes, bounds(&shapes, &mode_name));
            assert_eq!(control.fill, palette.control, "resting Mode control fill for {look:?}, dark={dark}");
            assert_eq!(control.stroke, control_outline, "resting Mode control edge for {look:?}, dark={dark}");
            assert!(shapes.iter().any(|shape| matches!(shape, Shape::Rect(rect)
                if rect.fill == palette.group && rect.rect.contains_rect(control.rect) && rect.rect != control.rect)));
            let out = paint(Pane::Agents);
            let shapes = painted_shapes(&out);
            let commands = smallest_frame_around(&shapes, bounds(&shapes, "- Pulse reports plan usage"));
            assert_eq!(commands.fill, palette.surface, "command box fill for {look:?}, dark={dark}");
            assert_eq!(commands.stroke, outline, "command box edge for {look:?}, dark={dark}");
            assert!(
                shapes.iter().any(|shape| matches!(shape, Shape::Rect(rect)
                if rect.fill == palette.group && rect.rect.contains_rect(commands.rect) && rect.fill != commands.fill))
            );
            let copy = smallest_frame_around(&shapes, bounds(&shapes, "Copy"));
            assert_eq!(copy.fill, palette.control, "resting Copy fill for {look:?}, dark={dark}");
            assert_eq!(copy.stroke, control_outline, "resting Copy edge for {look:?}, dark={dark}");

            settings.pane = Pane::Appearance;
            let mut render = |time, events| {
                ctx.run_ui(egui::RawInput { time: Some(time), events, ..input.clone() }, |ui| {
                    settings.draw(ui, &service, &mut dock, &marks, &mut plugs);
                })
            };
            render(0.25, vec![crate::tests::click(mode_id)]).textures_delta.clear();
            render(0.50, vec![]).textures_delta.clear();
            let mut out = render(0.75, vec![]);
            out.textures_delta.clear();
            let shapes = painted_shapes(&out);
            let labels: Vec<_> = shapes
                .iter()
                .filter_map(|shape| match shape {
                    Shape::Text(text) if text.galley.text() == mode_name => Some(text.visual_bounding_rect()),
                    _ => None,
                })
                .collect();
            assert_eq!(labels.len(), 2, "Mode control and selected popup row for {look:?}, dark={dark}");
            let selected = smallest_frame_around(&shapes, labels[1]);
            assert_eq!(selected.fill, palette.track, "selected Mode row fill for {look:?}, dark={dark}");
        }
    }

    #[test]
    fn every_look_carries_pulses_own_five_accents() {
        let own = [(255, 87, 0), (0, 83, 255), (255, 180, 0), (128, 33, 255), (0, 208, 247)]
            .map(|(r, g, b)| Color32::from_rgb(r, g, b));
        for (look, dark) in LOOKS {
            assert_eq!(Palette::of(look, dark).accents, own, "accents for {look:?}, dark={dark}");
        }
    }

    #[test]
    fn an_empty_ring_shows_on_glass_over_any_desktop() {
        let track = Palette::of(crate::themes::wearing("classic-glass"), true).track;
        for desktop in 0..=255 {
            let panel = Color32::from_gray(desktop).blend(veil(crate::themes::VEIL));
            assert!(track.r() >= panel.r() + 25, "{track:?} on {panel:?} over {desktop}");
        }
    }

    #[test]
    fn windows_light_keeps_the_stale_ring_visible() {
        assert_eq!(Palette::of(Look::Windows, false).stale, 0.65, "Windows Light stale opacity");
    }

    fn check_sources(dir: &Path, palette: &Path, violations: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                // The break screen is artwork with colors of its own; no look changes them.
                if path.ends_with("scenes") {
                    continue;
                }
                check_sources(&path, palette, violations);
            } else if path != palette && path.extension().is_some_and(|ext| ext == "rs") {
                let source = fs::read_to_string(&path).unwrap().replace(char::is_whitespace, "");
                for forbidden in ["Color32::", "Rgba::", "Hsva::", "HsvaGamma::", "hex_color!", "color32!"] {
                    if source.contains(forbidden) {
                        violations.push(format!("{} contains {forbidden}", path.display()));
                    }
                }
            }
        }
    }

    #[test]
    fn app_colors_come_from_the_palette() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut violations = Vec::new();
        check_sources(&source, &source.join("palette.rs"), &mut violations);
        assert!(violations.is_empty(), "Move color literals to the palette:\n{}", violations.join("\n"));
    }
}
