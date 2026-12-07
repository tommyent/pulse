use crate::dock::Look;
use eframe::egui::{self, Color32};
use pulse_core::ProviderId;

#[derive(Clone, Copy)]
pub struct Palette {
    pub surface: Color32,
    pub group: Color32,
    pub border: Color32,
    pub primary: Color32,
    pub secondary: Color32,
    pub track: Color32,
    pub alert: Color32,
    accents: [Color32; 5],
    pub control: Color32,
    control_hover: Color32,
    pub toggle_on: Color32,
    pub toggle_knob: Color32,
    pub gloss: bool,
    pub stale: f32,
}

pub const CLEAR: Color32 = Color32::TRANSPARENT;
pub const TEXTURE_TINT: Color32 = Color32::WHITE;
const ALERT_RED: Color32 = Color32::from_rgb(255, 66, 69);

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
};

const WINDOWS_LIGHT: Palette = Palette {
    surface: Color32::from_gray(243),
    group: Color32::from_gray(251),
    border: Color32::from_gray(229),
    primary: Color32::from_gray(26),
    secondary: Color32::from_gray(96),
    track: Color32::from_gray(218),
    alert: Color32::from_rgb(177, 33, 22),
    accents: [
        Color32::from_rgb(191, 71, 17),
        Color32::from_rgb(58, 102, 224),
        Color32::from_rgb(152, 99, 0),
        Color32::from_rgb(131, 84, 214),
        Color32::from_rgb(35, 115, 171),
    ],
    control: Color32::from_gray(251),
    control_hover: Color32::from_gray(246),
    toggle_on: Color32::from_rgb(0, 95, 184),
    toggle_knob: Color32::WHITE,
    gloss: false,
    stale: 0.5,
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
        }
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

    pub fn apply(self, ui: &mut egui::Ui) {
        let v = ui.visuals_mut();
        v.override_text_color = Some(self.primary);
        v.weak_text_color = Some(self.secondary);
        v.hyperlink_color = self.primary;
        v.panel_fill = self.surface;
        v.window_fill = self.control;
        v.window_stroke.color = self.border;
        v.faint_bg_color = self.group;
        v.extreme_bg_color = self.track;
        v.text_edit_bg_color = Some(self.group);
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
            widget.bg_stroke.color = outline;
            widget.fg_stroke.color = self.primary;
        }
    }

    pub fn light(self) -> bool {
        self.surface == WINDOWS_LIGHT.surface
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
mod tests {
    use std::{fs, path::Path};

    fn check_sources(dir: &Path, palette: &Path, violations: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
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
