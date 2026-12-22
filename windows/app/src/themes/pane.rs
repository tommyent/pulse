//! Settings › Appearance: when Pulse is light or dark, and for each what it looks like.

use super::browser::Browser;
use super::crop::{Answer, Editor};
use super::feature::{News, Themes};
use super::sample::Sample;
use super::wallpaper::small;
use crate::{
    dock::Dock,
    palette::TEXTURE_TINT,
    plug::Host,
    ring::Reading,
    scenes::Miniatures,
    settings::{caption, choice, divider, row, section},
};
use eframe::egui::{self, Align, Layout, RichText, Theme as System, ThemePreference, Ui, Vec2, pos2, vec2};
use pulse_core::breaks::{Collection, Colors};
use pulse_core::themes::glass::{GlassLevel, Picture};
use pulse_core::themes::saved::Mode;
use pulse_core::themes::words::{look_name, refuse_dropped};
use pulse_core::themes::{Appearance, ColorScheme, ImportItem, Theme};
use std::sync::{Arc, Weak};

/// What the pane shows, none of it saved.
#[derive(Default)]
pub struct State {
    /// The other look than the one in use, while it's edited.
    editing: Option<ColorScheme>,
    /// The mode and the look in use the last time: a change ends the editing.
    last: Option<(ThemePreference, ColorScheme)>,
    browser: Option<Browser>,
    pub picture_error: Option<String>,
    crop: Option<Editor>,
    /// The Wallpaper row's little picture, and what it's of.
    thumbnail: Option<(Weak<Picture>, egui::TextureHandle)>,
    sample: Option<Sample>,
    backgrounds: Miniatures,
}

pub fn scheme_name(theme: Option<&Theme>) -> &str {
    theme.map_or("Windows", |theme| theme.file.name.as_str())
}

/// Windows' mode in Auto, else the one pinned.
fn active(ctx: &egui::Context, dock: &Dock) -> ColorScheme {
    let light = match dock.theme {
        ThemePreference::System => ctx.system_theme() == Some(System::Light),
        pinned => pinned == ThemePreference::Light,
    };
    if light { ColorScheme::Light } else { ColorScheme::Dark }
}

impl State {
    pub fn imported(&mut self, items: Vec<ImportItem>, chosen: &Appearance, themes: &[Theme]) {
        // Dropped on the pane, before the browser was ever open.
        let slot = self.editing.or(self.last.map(|(_, active)| active)).unwrap_or(ColorScheme::Dark);
        self.browser
            .get_or_insert_with(|| Browser::new(slot, chosen.theme(slot, themes).map(|t| t.id.clone())))
            .imported(items);
    }

    pub fn say(&mut self, line: String) {
        if let Some(browser) = &mut self.browser {
            browser.message = Some(line);
        }
    }

    pub fn removed(&mut self, chosen: &Appearance) {
        if let Some(browser) = &mut self.browser {
            browser.removed(chosen);
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, themes: &mut Themes, dock: &mut Dock, host: &mut Host) {
        let before = dock.theme;
        section(ui, "", |ui| {
            let modes =
                [(ThemePreference::System, "Auto"), (ThemePreference::Light, "Light"), (ThemePreference::Dark, "Dark")];
            choice(ui, "Mode", "mode", &mut dock.theme, &modes);
            if dock.theme == ThemePreference::System {
                let light = active(ui.ctx(), dock) == ColorScheme::Light;
                note(ui, if light { "Following Windows · Light" } else { "Following Windows · Dark" });
            }
        });
        if dock.theme != before {
            ui.ctx().set_theme(dock.effective_theme());
        }
        themes.chosen.mode = match dock.theme {
            ThemePreference::System => Mode::Auto,
            ThemePreference::Light => Mode::Light,
            ThemePreference::Dark => Mode::Dark,
        };
        let active = active(ui.ctx(), dock);
        if self.last.replace((dock.theme, active)).is_some_and(|last| last != (dock.theme, active)) {
            self.editing = None;
            self.browser = None;
            self.crop = None;
            self.picture_error = None;
        }
        let slot = self.editing.unwrap_or(active);
        let name = look_name(slot);

        ui.add_space(14.0);
        row(ui, 28.0, |ui| {
            crate::semibold(ui, RichText::new(format!("{name} Look")).size(18.0), egui::Sense::hover());
            if slot != active {
                ui.label(caption(ui, &format!("Saved for {} mode", name.to_lowercase())));
            }
            if dock.theme == ThemePreference::System {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let other = if slot == ColorScheme::Light { ColorScheme::Dark } else { ColorScheme::Light };
                    if ui.link(format!("Edit {} Look", look_name(other))).clicked() {
                        self.editing = (other != active).then_some(other);
                        self.picture_error = None;
                    }
                });
            }
        });
        ui.add_space(6.0);
        let all = themes.themes.clone();
        let theme = themes.chosen.theme(slot, &all.all);
        self.sample(ui, themes, theme, slot, dock, 132.0);

        section(ui, "", |ui| {
            row(ui, 44.0, |ui| {
                ui.vertical(|ui| {
                    ui.add_space(5.0);
                    ui.label("Theme");
                    ui.label(caption(ui, scheme_name(theme)));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let browse = ui.add(egui::Button::new("Browse").min_size(vec2(72.0, 28.0)));
                    ui.ctx().accesskit_node_builder(browse.id, |n| {
                        n.set_label(format!("Browse {} themes", name.to_lowercase()));
                        n.set_value(scheme_name(theme));
                    });
                    if browse.on_hover_text("Browse, import and remove themes").clicked() {
                        self.browser = Some(Browser::new(slot, theme.map(|t| t.id.clone())));
                    }
                });
            });
            divider(ui);
            finish(ui, themes, theme);
            divider(ui);
            if let Some(level) = themes.chosen.level_for(theme) {
                self.wallpaper(ui, themes, slot, level, dock);
                divider(ui);
            }
            let saved = host.prefs.get("breaks", "collection").as_str().and_then(Collection::from_key);
            let mut backgrounds = saved.unwrap_or_default();
            let was = backgrounds;
            let collections = Collection::ALL.map(|c| (c, c.key()));
            choice(ui, "Break backgrounds", "break backgrounds", &mut backgrounds, &collections);
            note(ui, "Applies to light and dark looks.");
            let color = host.prefs.get("breaks", "color").as_str().unwrap_or_default();
            self.backgrounds.draw(ui, backgrounds, Colors::of(color));
            ui.add_space(10.0);
            if backgrounds != was {
                host.prefs.set("breaks", "collection", backgrounds.key());
                host.changed();
                themes.wake();
            }
        });
        if let Some(error) = &self.picture_error {
            ui.add_space(8.0);
            ui.label(RichText::new(error).color(ui.visuals().error_fg_color));
        }

        self.dropped(ui, themes);
        if let Some(mut browser) = self.browser.take()
            && browser.draw(ui, self, themes, dock)
        {
            self.browser = Some(browser);
        }
        if let Some(editor) = &mut self.crop {
            let sample = self.sample.get_or_insert_with(|| Sample::new(ui.ctx()));
            let palette = themes.side(theme, slot).palette(slot == ColorScheme::Dark);
            let provider = &sample.cropped;
            let reading = Reading { provider, ring: &provider.rings[0], remaining: dock.remaining };
            if let Some(answer) = editor.draw(ui, &sample.marks, &reading, palette) {
                if matches!(answer, Answer::Done) {
                    themes.chosen.look_mut(editor.slot).crop = editor.draft;
                }
                self.crop = None;
            }
        }
    }

    fn wallpaper(&mut self, ui: &mut Ui, themes: &mut Themes, slot: ColorScheme, level: GlassLevel, dock: &Dock) {
        let name = look_name(slot).to_lowercase();
        let picture = themes.picture(slot);
        let saved = themes.chosen.look(slot).wallpaper().map(str::to_owned);
        let source =
            if picture.is_some() { themes.wallpapers.label(slot, saved.as_deref()) } else { "Picture unavailable" };
        row(ui, 66.0, |ui| {
            if let Some(picture) = picture {
                let (at, adjust) = ui.allocate_exact_size(vec2(72.0, 54.0), egui::Sense::click());
                adjust.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Adjust {name} wallpaper crop"))
                });
                let of = Arc::downgrade(&picture);
                if self.thumbnail.as_ref().is_none_or(|(shown, _)| !shown.ptr_eq(&of)) {
                    self.thumbnail = small(ui.ctx(), &picture, vec2(54.0, 36.0)).map(|texture| (of, texture));
                }
                if let Some((_, texture)) = &self.thumbnail {
                    let place = egui::Rect::from_min_size(pos2(at.center().x - 27.0, at.top()), vec2(54.0, 36.0));
                    let whole = egui::Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0));
                    let shape = egui::epaint::RectShape::filled(place, 6, TEXTURE_TINT);
                    ui.painter().add(shape.with_texture(texture.id(), whole));
                }
                let ink = ui.visuals().text_color();
                let font = egui::FontId::proportional(11.0);
                let under = at.center_bottom() - vec2(0.0, 1.0);
                ui.painter().text(under, egui::Align2::CENTER_BOTTOM, "Adjust crop…", font, ink);
                if adjust.has_focus() {
                    let ring = ui.visuals().selection.stroke;
                    ui.painter().rect_stroke(at.expand(2.0), 6, ring, egui::StrokeKind::Inside);
                }
                if adjust.clicked() {
                    let rest = if dock.edge.vertical() { vec2(44.0, 94.0) } else { vec2(94.0, 44.0) };
                    let rail = ui.data(|d| d.get_temp::<Vec2>(rail_size())).unwrap_or(rest);
                    self.crop = Some(Editor::new(slot, themes.chosen.look(slot).crop, level, picture, rail));
                }
                ui.add_space(4.0);
            }
            ui.vertical(|ui| {
                ui.add_space(14.0);
                ui.label("Wallpaper");
                ui.label(caption(ui, source));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut chosen = None;
                let change = ui.menu_button("Change…", |ui| {
                    if ui.button("Automatic").clicked() {
                        chosen = Some(None);
                    }
                    if ui.button("Pulse Picture").clicked() {
                        chosen = Some(Some("pulse".to_owned()));
                    }
                    ui.separator();
                    if ui.button("Choose Picture…").clicked() {
                        themes.choose_picture(slot);
                    }
                });
                ui.ctx().accesskit_node_builder(change.response.id, |n| {
                    n.set_label(format!("Change {name} wallpaper"));
                    n.set_value(source);
                });
                if let Some(chosen) = chosen {
                    themes.chosen.look_mut(slot).set_wallpaper(chosen);
                    self.picture_error = None;
                }
            });
        });
    }

    pub fn sample(
        &mut self,
        ui: &mut Ui,
        themes: &Themes,
        theme: Option<&Theme>,
        slot: ColorScheme,
        dock: &Dock,
        least: f32,
    ) {
        let side = themes.side(theme, slot);
        let finish = themes.chosen.level_for(theme).map_or("theme default", GlassLevel::name);
        let sample = self.sample.get_or_insert_with(|| Sample::new(ui.ctx()));
        let about = format!("Theme {}, Finish {finish}", scheme_name(theme));
        sample.draw(ui, side, slot == ColorScheme::Dark, dock, least, about);
    }

    /// Theme files let go over the window are imported; the pane shows that they would be.
    fn dropped(&mut self, ui: &Ui, themes: &Themes) {
        let (over, files) = ui.input(|i| {
            let files: Vec<_> = i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect();
            (!i.raw.hovered_files.is_empty(), files)
        });
        if over {
            let rim = egui::Stroke::new(2.0, ui.visuals().text_color());
            let top = egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("drop here"));
            let window = ui.ctx().content_rect().shrink(2.0);
            ui.ctx().layer_painter(top).rect_stroke(window, 8, rim, egui::StrokeKind::Inside);
        }
        if !files.is_empty() {
            import(themes, files);
        }
    }
}

/// Imports what are theme files and says why the others aren't, in one go.
pub fn import(themes: &Themes, files: Vec<std::path::PathBuf>) {
    let Some(store) = &themes.store else { return };
    let refused: Vec<_> = files.iter().filter_map(|f| refuse_dropped(&f.to_string_lossy())).collect();
    let files = files.into_iter().filter(|f| refuse_dropped(&f.to_string_lossy()).is_none()).collect();
    let tell = themes.tell();
    store.import(files, move |mut items| {
        items.extend(refused);
        tell(News::Imported(items));
    });
}

/// A small line under a row.
fn note(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(caption(ui, text)).wrap());
    ui.add_space(8.0);
}

fn finish(ui: &mut Ui, themes: &mut Themes, theme: Option<&Theme>) {
    if theme.is_none_or(|t| t.id == "classic-solid") {
        row(ui, 36.0, |ui| ui.label("Finish"));
        let opaque = if theme.is_none() { "The Windows look" } else { "Gloss" };
        note(ui, &format!("Beta · {opaque} is opaque. Choose another theme to use a wallpaper."));
        return;
    }
    let mut level = themes.chosen.level;
    let mut levels = vec![(None, "Default")];
    levels.extend(GlassLevel::ALL.map(|l| (Some(l), l.name())));
    choice(ui, "Finish", "finish", &mut level, &levels);
    themes.chosen.level = level;
    let applies =
        if level.is_none() { "Both looks use their theme’s finish." } else { "Applies to light and dark looks." };
    note(ui, &format!("Beta · {applies}"));
    let clear = theme.is_some_and(|t| t.file.look.glass == Some(true)) && level.is_none();
    if (clear || level.is_some()) && !themes.comfort.transparency {
        note(ui, "Transparency effects are off in Windows, so panels are solid.");
    } else if clear {
        note(ui, "On Windows, Glass darkens what’s behind it without blurring it.");
    }
}

fn rail_size() -> egui::Id {
    egui::Id::unique("the rail at rest")
}

/// The rail's size at rest, for the crop editor's outline.
pub fn note_rail(ctx: &egui::Context, size: Vec2) {
    ctx.data_mut(|d| d.insert_temp(rail_size(), size));
}
