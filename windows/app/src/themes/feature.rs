//! The themes' feature: what's chosen, the Themes folder, the wallpapers, and the look they come to.

use super::look::{self, Comfort, Side};
use super::pane;
use super::wallpaper::{self, Backdrop, Wallpapers};
use crate::{
    dock::{Dock, Look},
    palette::Palette,
    platform,
    plug::{Feature, Host, Pane, Wake},
};
use eframe::egui::Ui;
use pulse_core::themes::{self, Appearance, ColorScheme, ImportItem, Theme, ThemeStore, built_ins, glass, words};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SCHEMES: [ColorScheme; 2] = [ColorScheme::Light, ColorScheme::Dark];

/// How often Windows' own settings are looked at while a theme is on.
const SETTINGS_EVERY: Duration = Duration::from_secs(10);

/// What came of something that ran on another thread.
pub enum News {
    Imported(Vec<ImportItem>),
    /// A theme's id, and what the Recycle Bin said.
    Removed(String, Result<(), String>),
    /// A line for the browser.
    Said(String),
    /// The picture copied in for a look, or why it wasn't.
    Picture(ColorScheme, Result<String, String>),
}

pub struct Themes {
    /// Pulse's own folder; `None` keeps everything in memory (a preview, a test).
    base: Option<PathBuf>,
    pub store: Option<Arc<ThemeStore>>,
    /// The themes there are, as last published.
    pub themes: Arc<themes::Themes>,
    wake: Wake,
    pub chosen: Appearance,
    opened: bool,
    /// The look the app was last given.
    given: Look,
    pub comfort: Comfort,
    desktop: Option<String>,
    pub wallpapers: Wallpapers,
    backdrops: [Option<Backdrop>; 2],
    news: Arc<Mutex<Vec<News>>>,
    pub pane: pane::State,
}

impl Themes {
    /// `look` is the one in the rail's settings, where Gloss was kept before there were themes.
    pub fn new(wake: &Wake, base: Option<PathBuf>, look: Look) -> Self {
        let mut chosen = Appearance::default();
        if look == Look::Classic {
            for scheme in SCHEMES {
                chosen.choose(scheme, Some("classic-solid"));
            }
        }
        let own = themes::Themes { all: built_ins().to_vec(), problems: BTreeMap::new(), notice: None };
        Self {
            base,
            store: None,
            themes: Arc::new(own),
            wake: wake.clone(),
            chosen,
            opened: false,
            given: look,
            comfort: Comfort::default(),
            desktop: None,
            wallpapers: Wallpapers::default(),
            backdrops: [None, None],
            news: Arc::default(),
            pane: pane::State::default(),
        }
    }

    fn open(&mut self, host: &Host) {
        self.opened = true;
        let saved = host.prefs.get("appearance", "looks");
        if saved.members().is_some() {
            self.chosen = Appearance::from_json(saved);
        }
        if let Some(base) = &self.base {
            let folder = base.join("Themes");
            let wake = self.wake.clone();
            let store = ThemeStore::open(folder.clone(), Box::new(platform::recycle), Box::new(move || wake.now()));
            let store = Arc::new(store);
            self.store = Some(store.clone());
            platform::watch_folder(folder, move || store.folder_changed());
        }
    }

    /// Has every feature look at the settings again.
    pub fn wake(&self) {
        self.wake.now();
    }

    /// Hands something over from another thread.
    pub fn tell(&self) -> impl Fn(News) + Send + 'static {
        let (news, wake) = (self.news.clone(), self.wake.clone());
        move |item| {
            news.lock().unwrap_or_else(|e| e.into_inner()).push(item);
            wake.now();
        }
    }

    /// Whether anything happened.
    fn hear(&mut self, host: &mut Host) -> bool {
        let news = std::mem::take(&mut *self.news.lock().unwrap_or_else(|e| e.into_inner()));
        let any = !news.is_empty();
        for item in news {
            match item {
                News::Imported(items) => self.pane.imported(items, &self.chosen, &self.themes.all),
                News::Said(line) => self.pane.say(line),
                News::Removed(id, result) => {
                    let used = SCHEMES.iter().any(|s| self.chosen.look(*s).theme.as_ref() == Some(&id));
                    let next = used.then(|| self.chosen.replacement());
                    if result.is_ok() {
                        self.chosen.replace_removed(&id);
                        self.save(host);
                        self.pane.removed(&self.chosen);
                    }
                    self.pane.say(words::removal_result(&id, &result, next));
                }
                News::Picture(scheme, Ok(name)) => {
                    self.chosen.look_mut(scheme).set_wallpaper(Some(name));
                    self.pane.picture_error = None;
                    self.save(host);
                }
                News::Picture(_, Err(why)) => self.pane.picture_error = Some(why),
            }
        }
        any
    }

    fn save(&self, host: &mut Host) {
        host.prefs.set("appearance", "looks", self.chosen.to_json());
    }

    /// Both looks' pictures at a finish. One that isn't there yet starts loading. The Windows look and Gloss draw none,
    /// but the browser may be showing a theme that does.
    fn hang(&mut self) {
        let folder = self.base.as_ref().map(|base| base.join("Wallpapers"));
        for (i, scheme) in SCHEMES.into_iter().enumerate() {
            let look = self.chosen.look(scheme);
            let last = self.backdrops[i].take();
            let Some(level) = self.chosen.level.filter(|_| self.comfort.transparency) else { continue };
            let desktop = self.desktop.as_deref();
            let picture = self.wallpapers.picture(scheme, look.wallpaper(), folder.as_deref(), desktop, &self.wake);
            self.backdrops[i] = picture.and_then(|picture| {
                let same = last.filter(|b| b.shows(&picture, &look.crop));
                let mut backdrop = same.or_else(|| Backdrop::new(&picture, look.crop, level))?;
                backdrop.level = level;
                Some(backdrop)
            });
        }
    }

    /// Gives the app the look that draws what's chosen, if it isn't the one it has.
    fn settle(&mut self, host: &mut Host) {
        self.hang();
        let look = look::look(&self.chosen, &self.themes.all, self.comfort, &|scheme| self.backdrop(scheme).cloned());
        if look != self.given {
            self.given = look;
            host.look = Some(look);
            host.changed();
        }
    }

    /// A look's decoded picture, once it's loaded.
    pub fn picture(&mut self, scheme: ColorScheme) -> Option<Arc<glass::Picture>> {
        let folder = self.base.as_ref().map(|base| base.join("Wallpapers"));
        let (saved, desktop) = (self.chosen.look(scheme).wallpaper(), self.desktop.as_deref());
        self.wallpapers.picture(scheme, saved, folder.as_deref(), desktop, &self.wake)
    }

    pub fn backdrop(&self, scheme: ColorScheme) -> Option<&Backdrop> {
        self.backdrops[usize::from(scheme == ColorScheme::Dark)].as_ref()
    }

    /// How a look is drawn with a theme, or with the Windows look for `None`.
    pub fn side(&self, theme: Option<&Theme>, scheme: ColorScheme) -> Side {
        let mut chosen = self.chosen.clone();
        chosen.choose(scheme, theme.map(|t| t.id.as_str()));
        look::side(&chosen, scheme, &self.themes.all, self.comfort, &|scheme| self.backdrop(scheme).cloned())
    }

    pub fn choose_picture(&self, scheme: ColorScheme) {
        let Some(folder) = self.base.as_ref().map(|base| base.join("Wallpapers")) else { return };
        let tell = self.tell();
        let kinds = ("Pictures", "*.jpg;*.jpeg;*.png;*.bmp;*.gif;*.tif;*.tiff;*.webp;*.heic;*.heif;*.avif");
        platform::pick_files("Choose Picture", kinds, false, move |files| {
            let Some(file) = files.first() else { return };
            let copied = if wallpaper::read(file).is_some() {
                glass::copy_in(file, scheme == ColorScheme::Light, &folder).map_err(|e| e.to_string())
            } else {
                Err("Pulse can’t read this picture. Choose another one, up to 32 MB.".into())
            };
            tell(News::Picture(scheme, copied));
        });
    }
}

impl Feature for Themes {
    fn tick(&mut self, host: &mut Host) -> Option<Duration> {
        if !self.opened {
            self.open(host);
        }
        self.comfort = platform::comfort();
        self.desktop = platform::desktop_picture();
        let published = self.store.as_ref().map(|store| store.themes());
        let republished = published.filter(|p| !Arc::ptr_eq(p, &self.themes)).map(|p| self.themes = p).is_some();
        if self.hear(host) || republished {
            host.changed();
        }
        self.settle(host);
        matches!(self.given, Look::Themes(_)).then_some(SETTINGS_EVERY)
    }

    fn panes(&self) -> &'static [Pane] {
        &[Pane::Appearance]
    }

    fn pane(&mut self, _: Pane, ui: &mut Ui, dock: &mut Dock, host: &mut Host) {
        if dock.look != self.given && dock.look != Look::default() {
            // A preview asked for Gloss. Nothing else sets a look but this feature.
            *self =
                Self { store: self.store.take(), opened: true, ..Self::new(&self.wake, self.base.take(), dock.look) };
        }
        let before = self.chosen.clone();
        let mut state = std::mem::take(&mut self.pane);
        state.draw(ui, self, dock, host);
        self.pane = state;
        if self.chosen != before {
            self.pane.picture_error = None;
            self.save(host);
            self.settle(host);
            if let Some(look) = host.look.take() {
                // Chosen here, so the window follows now and the rail's settings are saved.
                dock.look = look;
                ui.ctx().set_theme(dock.effective_theme());
                Palette::install(ui.ctx(), look);
            }
            host.changed();
            self.wake.now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plug::Plugs;
    use crate::prefs::Prefs;
    use crate::ring::Marks;
    use crate::scenes::pictures::Camera;
    use crate::settings::{MINIMUM, Settings};
    use crate::tests::click;
    use eframe::egui::{self, accesskit::TreeUpdate};
    use pulse_core::{Scenario, StubService};
    use std::path::Path;

    struct Window {
        ctx: egui::Context,
        plugs: Plugs,
        settings: Settings,
        dock: Dock,
        marks: Marks,
        service: StubService,
        size: egui::Vec2,
        /// For the pictures. It has to see every frame's textures, but only draws the one to `save`.
        camera: Option<Camera>,
        save: Option<String>,
    }

    impl Window {
        fn new(base: Option<PathBuf>, look: Look) -> Self {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let dock = Dock { look, ..Default::default() };
            ctx.set_theme(dock.effective_theme());
            Palette::install(&ctx, look);
            let wake = Wake::new(&ctx);
            let themes = Themes::new(&wake, base, look);
            let marks = Marks::load(&ctx);
            Self {
                plugs: Plugs::new(wake, Prefs::in_memory(), vec![Box::new(themes)]),
                settings: Settings::new(Pane::Appearance),
                dock,
                marks,
                service: StubService::new(Scenario::Typical, Duration::ZERO),
                size: MINIMUM,
                camera: None,
                save: None,
                ctx,
            }
        }

        fn frame(&mut self, input: egui::RawInput) -> TreeUpdate {
            self.plugs.tick(std::time::Instant::now());
            if let Some(look) = self.plugs.host.look.take() {
                self.dock.look = look;
            }
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                system_theme: Some(egui::Theme::Dark),
                ..input
            };
            let Self { settings, service, dock, marks, plugs, .. } = self;
            let mut out = self.ctx.run_ui(input, |ui| settings.draw(ui, service, dock, marks, plugs));
            if let Some(camera) = &mut self.camera {
                if self.save.is_none() {
                    out.shapes.clear();
                }
                let sheet = camera.take(&self.ctx, &mut out, self.size, 1.0);
                self.save.take().iter().for_each(|name| sheet.save(name));
            }
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap()
        }

        fn show(&mut self) -> TreeUpdate {
            self.frame(Default::default());
            self.frame(Default::default())
        }

        fn click(&mut self, name: &str) -> TreeUpdate {
            let tree = self.show();
            let labels: Vec<_> = tree.nodes.iter().filter_map(|(_, n)| n.label()).collect();
            let found = tree.nodes.iter().find(|(_, n)| n.label() == Some(name));
            let id = found.unwrap_or_else(|| panic!("no {name} in {labels:?}")).0;
            self.frame(egui::RawInput { events: vec![click(id)], ..Default::default() });
            self.show()
        }

        fn saved(&self) -> Appearance {
            Appearance::from_json(self.plugs.host.prefs.get("appearance", "looks"))
        }
    }

    fn says(tree: &TreeUpdate, text: &str) -> bool {
        tree.nodes.iter().any(|(_, n)| [n.label(), n.value()].into_iter().flatten().any(|t| t.contains(text)))
    }

    #[test]
    fn a_theme_is_browsed_and_used_for_the_look_being_edited() {
        let mut window = Window::new(None, Look::Windows);
        assert!(says(&window.show(), "Dark Look"));
        assert!(says(&window.click("Browse dark themes"), "Drop theme files here"));
        window.click("Synthwave Chrome");
        assert_eq!(window.dock.look, Look::Windows, "only looked at");
        let tree = window.click("Use Synthwave Chrome for Dark Look");
        assert!(!says(&tree, "Drop theme files here"), "the browser closed");
        assert_eq!(window.saved().dark.theme.as_deref(), Some("synthwave-chrome"));
        assert_eq!(window.saved().light.theme, None, "the light look is its own");
        let Look::Themes(worn) = window.dock.look else { panic!("no theme on") };
        assert!(worn.dark.dress.is_some() && worn.light.dress.is_none());

        let tree = window.click("Edit Light Look");
        assert!(says(&tree, "Saved for light mode"));
        window.click("Browse light themes");
        assert!(says(&window.click("Gloss"), "Use Gloss for Light Look"));
    }

    #[test]
    fn enter_uses_the_theme_previewed_with_the_arrows() {
        let mut window = Window::new(None, Look::Windows);
        window.click("Browse dark themes");
        window.click("Glass");
        window.frame(crate::tests::key(egui::Key::ArrowDown, egui::Modifiers::NONE));
        assert!(says(&window.show(), "Use Gloss for Dark Look"));
        assert_eq!(window.saved().dark.theme, None);
        window.frame(crate::tests::key(egui::Key::Enter, egui::Modifiers::NONE));
        assert_eq!(window.saved().dark.theme.as_deref(), Some("classic-solid"));
    }

    #[test]
    fn a_failed_drop_on_appearance_keeps_the_current_theme_selected() {
        let mut window = Window::new(None, Look::Classic);
        let wake = Wake::new(&window.ctx);
        let themes = Themes::new(&wake, None, Look::Classic);
        let item = words::refuse_dropped("notes.txt").unwrap();
        themes.tell()(News::Imported(vec![item]));
        window.plugs = Plugs::new(wake, Prefs::in_memory(), vec![Box::new(themes)]);
        let tree = window.show();
        assert!(says(&tree, "notes.txt"));
        assert!(says(&tree, "Use Gloss for Dark Look"));
    }

    #[test]
    fn gloss_from_before_there_were_themes_stays() {
        let mut window = Window::new(None, Look::Classic);
        assert!(says(&window.show(), "Gloss is opaque. Choose another theme to use a wallpaper."));
        assert_eq!(window.dock.look, Look::Classic);
        assert!(window.ctx.global_style().visuals.dark_mode);
    }

    #[derive(Debug)]
    struct Dropped(PathBuf);

    impl egui::DroppedFile for Dropped {
        fn path(&self) -> &Path {
            &self.0
        }

        fn bytes(&self) -> Result<Vec<u8>, String> {
            unreachable!("the store reads it")
        }
    }

    #[test]
    fn dropped_files_are_imported_or_refused_in_the_browser() {
        let base = std::env::temp_dir().join(format!("pulse-themes-feature-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let theme = themes::built_in("synthwave-chrome").unwrap();
        let (good, bad) = (base.join("my-own.json"), base.join("notes.txt"));
        std::fs::write(&good, theme.file.write()).unwrap();
        std::fs::write(&bad, "hello").unwrap();

        let mut window = Window::new(Some(base.join("Pulse")), Look::Windows);
        window.show();
        let dropped_files = [good, bad].map(|f| Arc::new(Dropped(f)) as egui::DroppedFileHandle).to_vec();
        window.frame(egui::RawInput { dropped_files, ..Default::default() });
        let until = std::time::Instant::now() + Duration::from_secs(20);
        let tree = loop {
            let tree = window.show();
            if says(&tree, "Drop theme files here") {
                break tree;
            }
            assert!(std::time::Instant::now() < until, "nothing came of the drop");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(says(&tree, "Imported · my-own.json"), "the new theme is selected");
        assert!(says(&tree, "notes.txt"), "and the other file named");
        assert!(base.join("Pulse/Themes/my-own.json").exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_finish_shows_the_wallpaper_row_and_its_crop_is_saved_only_when_done() {
        let mut window = Window::new(None, Look::Windows);
        let wake = Wake::new(&window.ctx);
        let mut themes = Themes::new(&wake, None, Look::Windows);
        // Pulse's own pictures are JPEGs, which only Windows decodes.
        let grey = glass::Picture::new(400, 200, [90, 90, 90, 255].repeat(80_000)).unwrap();
        themes.wallpapers.hold(ColorScheme::Dark, grey);
        let mut prefs = Prefs::in_memory();
        let mut chosen = Appearance::default();
        chosen.choose(ColorScheme::Dark, Some("synthwave-chrome"));
        chosen.level = Some(glass::GlassLevel::Liquid);
        // Automatic would take a Windows PC's own desktop picture before the one held.
        chosen.dark.set_wallpaper(Some("pulse".into()));
        prefs.set("appearance", "looks", chosen.to_json());
        window.plugs = Plugs::new(wake, prefs, vec![Box::new(themes)]);
        for (button, rotated) in [("Cancel", false), ("Done", true)] {
            window.click("Adjust dark wallpaper crop");
            window.click("Rotate crop 90°");
            let tree = window.click(button);
            assert!(!says(&tree, "Rotate crop"), "{button} closes it");
            assert_eq!(window.saved().dark.crop.rotated, rotated, "{button}");
        }
    }

    /// `PULSE_PICTURES=<folder> cargo test -p pulse-app themes::feature::tests::pictures -- --include-ignored`
    #[test]
    #[ignore = "writes pictures to look at"]
    fn pictures() {
        let shoot = |window: &mut Window, name: &str| {
            for _ in 0..40 {
                window.show();
                std::thread::sleep(Duration::from_millis(25));
            }
            window.save = Some(format!("appearance-{name}"));
            window.show();
        };
        let new = |size| {
            let mut window = Window::new(None, Look::Windows);
            (window.size, window.camera) = (size, Some(Default::default()));
            window
        };
        let tall = egui::vec2(650.0, 860.0);
        let mut window = new(tall);
        shoot(&mut window, "windows");
        window.click("Browse dark themes");
        window.click("Synthwave Chrome");
        shoot(&mut window, "browser");
        window.click("Use Synthwave Chrome for Dark Look");
        shoot(&mut window, "synthwave");

        let mut window = new(tall);
        let wake = Wake::new(&window.ctx);
        let mut themes = Themes::new(&wake, None, Look::Windows);
        let pixel = |i: usize| [(i % 400 * 255 / 400) as u8, (i / 400) as u8, (i / 20 % 2 * 80 + 40) as u8, 255];
        let picture = glass::Picture::new(400, 250, (0..100_000).flat_map(pixel).collect()).unwrap();
        themes.wallpapers.hold(ColorScheme::Dark, picture);
        let mut prefs = Prefs::in_memory();
        let mut chosen = Appearance::default();
        chosen.choose(ColorScheme::Dark, Some("synthwave-chrome"));
        chosen.level = Some(glass::GlassLevel::Glass);
        prefs.set("appearance", "looks", chosen.to_json());
        window.plugs = Plugs::new(wake, prefs, vec![Box::new(themes)]);
        shoot(&mut window, "finish");
        window.click("Adjust dark wallpaper crop");
        shoot(&mut window, "crop");

        let mut window = new(MINIMUM);
        window.click("Browse dark themes");
        shoot(&mut window, "browser-smallest");
        window.click("Done");
        window.click("Edit Light Look");
        shoot(&mut window, "light");
    }
}
