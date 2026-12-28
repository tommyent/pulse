//! The updater's window: the question on the second launch, a new version's notes, and how an install went. The rules are
//! in `pulse_core::updates`; without a feed and a key there, none of this shows and nothing is asked for.

#[cfg(windows)]
use crate::dock::{Dock, Look};
use crate::{
    plug::{Feature, Host, Wake},
    preview::Preview,
};
use eframe::egui::{self, Align, Context, Frame, Layout, Rect, RichText, Ui, ViewportId, vec2};
use pulse_core::updates::{self, Config, Due, Fetch, NOT_INSTALLED, Prefs, Setup, Update};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, SystemTime};

/// This feature's section in the settings file.
const NAME: &str = "updates";
const TITLE: &str = "Software Update";
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What the window shows.
#[derive(Debug, PartialEq)]
enum Stage {
    Question,
    Checking,
    Current,
    Offer(Update),
    Downloading(Update),
    Installing,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Choice {
    Automatic(bool),
    Install,
    Skip,
    Close,
}

enum News {
    Checked {
        asked: bool,
        result: Result<Option<Update>, String>,
    },
    Downloaded(Result<Setup, String>),
    /// Setup has ended and this Pulse is still here.
    Ended(String),
    Chosen(Choice),
}

fn config() -> Option<Config> {
    let here = || std::env::current_exe().is_ok_and(|exe| installed(&exe));
    updates::CONFIG.filter(|_| cfg!(windows) && Preview::requested().is_none() && here())
}

/// Whether Setup installed this copy: it leaves its uninstaller beside it. Setup replaces no other copy, so one from a
/// zip would stay as it is and get a second Pulse next to it.
fn installed(exe: &Path) -> bool {
    exe.with_file_name("unins000.exe").exists()
}

fn window_id() -> ViewportId {
    ViewportId::from_hash_of("software update")
}

pub struct Updates {
    wake: Wake,
    news: (Sender<News>, Receiver<News>),
    config: Option<Config>,
    net: Arc<dyn Fetch + Send + Sync>,
    /// Pulse's folder, for downloads.
    dir: Option<PathBuf>,
    loaded: bool,
    prefs: Prefs,
    first_launch: bool,
    questioned: bool,
    stage: Option<Arc<Stage>>,
    /// Bring the window to the front: the person asked for it.
    focus: bool,
}

impl Updates {
    pub fn new(wake: &Wake) -> Self {
        Self::with(wake, config(), Arc::new(pulse_core::UreqClient::new()), pulse_core::storage::data_dir())
    }

    fn with(wake: &Wake, config: Option<Config>, net: Arc<dyn Fetch + Send + Sync>, dir: Option<PathBuf>) -> Self {
        Self {
            wake: wake.clone(),
            news: channel(),
            config,
            net,
            dir,
            loaded: false,
            prefs: Prefs::default(),
            first_launch: false,
            questioned: false,
            stage: None,
            focus: false,
        }
    }

    /// Runs `work` on a thread of its own; its news arrives in the next `tick`.
    fn later(&self, work: impl FnOnce() -> News + Send + 'static) {
        let (news, wake) = (self.news.0.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let _ = news.send(work());
            wake.now();
        });
    }

    fn save(&self, host: &mut Host) {
        for (key, value) in self.prefs.saved() {
            host.prefs.set(NAME, key, value);
        }
    }

    fn show(&mut self, stage: Option<Stage>, host: &mut Host) {
        self.stage = stage.map(Arc::new);
        host.changed();
    }

    fn check(&mut self, asked: bool, host: &mut Host) {
        let Some(config) = self.config else { return };
        self.prefs.last_check = Some(SystemTime::now());
        self.save(host);
        if asked {
            self.show(Some(Stage::Checking), host);
        }
        let net = self.net.clone();
        self.later(move || News::Checked { asked, result: updates::check(&*net, &config, VERSION) });
    }

    fn hear(&mut self, news: News, host: &mut Host) {
        let failed = |what: &str, why: String| Some(Stage::Failed(format!("Pulse couldn't {what}: {why}.")));
        let stage = self.stage.clone();
        match (news, stage.as_deref()) {
            // An answer counts only while what asked for it is still there: closing the window cancels.
            (News::Checked { asked: true, result }, Some(Stage::Checking)) => {
                let next = match result {
                    Ok(Some(update)) => Some(Stage::Offer(update)),
                    Ok(None) => Some(Stage::Current),
                    Err(why) => failed("check for updates", why),
                };
                self.show(next, host);
            }
            // By itself, Pulse speaks up only about something new.
            (News::Checked { asked: false, result: Ok(Some(update)) }, None) if self.prefs.offers(&update, false) => {
                self.show(Some(Stage::Offer(update)), host);
            }
            (News::Checked { .. }, _) => {}
            (News::Downloaded(Ok(setup)), Some(Stage::Downloading(_))) => {
                self.show(Some(Stage::Installing), host);
                self.later(move || {
                    News::Ended(match setup.start().map(|mut child| child.wait()) {
                        Ok(_) => NOT_INSTALLED.into(),
                        Err(why) => format!("{NOT_INSTALLED} {why}."),
                    })
                });
            }
            (News::Downloaded(Err(why)), Some(Stage::Downloading(_))) => self.show(failed("update", why), host),
            (News::Downloaded(_), _) => {}
            (News::Ended(why), _) => self.show(Some(Stage::Failed(why)), host),
            (News::Chosen(Choice::Automatic(on)), Some(Stage::Question)) => {
                self.prefs.automatic = Some(on);
                self.save(host);
                self.show(None, host);
            }
            (News::Chosen(Choice::Install), Some(Stage::Offer(update))) => {
                let (Some(config), Some(dir)) = (self.config, self.dir.clone()) else { return };
                let (net, wanted) = (self.net.clone(), update.clone());
                self.show(Some(Stage::Downloading(update.clone())), host);
                self.later(move || News::Downloaded(updates::fetch_setup(&*net, &config, &wanted, &dir)));
            }
            (News::Chosen(Choice::Skip), Some(Stage::Offer(update))) => {
                self.prefs.skipped = Some(update.version.clone());
                self.save(host);
                self.show(None, host);
            }
            (News::Chosen(Choice::Close), _) => self.show(None, host),
            (News::Chosen(_), _) => {}
        }
    }
}

impl Feature for Updates {
    fn updates(&self) -> Option<bool> {
        self.config.map(|_| true)
    }

    /// The person asked. With an answer or an install already in the window, that comes to the front instead.
    fn check_for_updates(&mut self, host: &mut Host) {
        self.focus = true;
        if self.stage.as_deref().is_none_or(|s| matches!(s, Stage::Current | Stage::Failed(_))) {
            self.check(true, host);
        }
        host.changed();
    }

    fn tick(&mut self, host: &mut Host) -> Option<Duration> {
        self.config?;
        if !std::mem::replace(&mut self.loaded, true) {
            self.prefs = Prefs::read(|key| host.prefs.get(NAME, key));
            self.first_launch = !std::mem::replace(&mut self.prefs.launched_before, true);
            self.save(host);
            if let Some(dir) = &self.dir {
                updates::clear(dir);
            }
        }
        while let Ok(news) = self.news.1.try_recv() {
            self.hear(news, host);
        }
        if self.stage.is_none() {
            match self.prefs.due(self.first_launch, SystemTime::now()) {
                Due::Ask if !std::mem::replace(&mut self.questioned, true) => self.show(Some(Stage::Question), host),
                Due::Check => self.check(false, host),
                _ => {}
            }
        }
        (self.prefs.automatic == Some(true)).then_some(Duration::from_secs(3600))
    }

    fn windows(&mut self, ctx: &Context, _: &[Rect], host: &mut Host) {
        let Some(stage) = self.stage.clone() else { return };
        let id = window_id();
        let height = if matches!(*stage, Stage::Offer(_)) { 340.0 } else { 170.0 };
        let builder = egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_inner_size(vec2(440.0, height))
            .with_resizable(false)
            .with_maximize_button(false)
            // Started in the background, Pulse would otherwise have Usage as its active window: Windows brings that
            // forward on the first click here, over the button that was clicked. The same in every frame, because a
            // change makes egui close the window and open another.
            .with_active(true);
        let (news, wake, palette) = (self.news.0.clone(), self.wake.clone(), host.palette);
        ctx.show_viewport_deferred(id, builder, move |ui, _| {
            #[cfg(windows)]
            {
                let theme = ui.ctx().options(|o| o.theme_preference);
                let look = if palette.gloss { Look::Classic } else { Look::Windows };
                crate::platform::sync_title_bar(ui.ctx(), TITLE, Dock { look, theme, ..Dock::default() });
            }
            let closed = ui.ctx().input(|i| i.viewport().close_requested());
            let frame = Frame::new().fill(palette.surface).inner_margin(20);
            let chosen = egui::CentralPanel::default().frame(frame).show(ui, |ui| draw(ui, &stage)).inner;
            if let Some(choice) = if closed { Some(Choice::Close) } else { chosen } {
                let _ = news.send(News::Chosen(choice));
                wake.now();
            }
        });
        if std::mem::take(&mut self.focus) {
            crate::focus_open_settings(ctx, id);
        }
        ctx.request_repaint_of(id);
    }
}

/// The window's contents, and the button that was clicked.
fn draw(ui: &mut Ui, stage: &Stage) -> Option<Choice> {
    let (title, text, buttons): (&str, String, &[(&str, Choice)]) = match stage {
        Stage::Question => (
            "Check for updates automatically?",
            "Should Pulse automatically check for updates? You can always check for updates manually: right-click \
             Pulse's icon in the notification area."
                .into(),
            &[("Check Automatically", Choice::Automatic(true)), ("Don't Check", Choice::Automatic(false))],
        ),
        Stage::Checking => ("Checking for updates…", String::new(), &[("Cancel", Choice::Close)]),
        Stage::Current => (
            "You're up to date!",
            format!("Pulse {VERSION} is currently the newest version available."),
            &[("OK", Choice::Close)],
        ),
        Stage::Offer(update) => (
            "A new version of Pulse is available!",
            format!("Pulse {} is now available. You have {VERSION}. Would you like to install it now?", update.version),
            &[
                ("Install Update", Choice::Install),
                ("Remind Me Later", Choice::Close),
                ("Skip This Version", Choice::Skip),
            ],
        ),
        Stage::Downloading(update) => {
            ("Downloading update…", format!("Pulse {}", update.version), &[("Cancel", Choice::Close)])
        }
        Stage::Installing => ("Installing update…", "Pulse closes and starts again.".into(), &[]),
        Stage::Failed(why) => ("Update Error!", why.clone(), &[("OK", Choice::Close)]),
    };
    crate::semibold(ui, RichText::new(title).size(16.0), egui::Sense::hover());
    ui.add_space(6.0);
    ui.label(text);
    if let Stage::Offer(update) = stage {
        ui.add_space(10.0);
        egui::ScrollArea::vertical().max_height(170.0).auto_shrink([false, false]).show(ui, |ui| {
            ui.label(&update.notes);
        });
    }
    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
        ui.with_layout(Layout::right_to_left(Align::Max), |ui| {
            buttons.iter().filter(|(name, _)| ui.button(*name).clicked()).map(|(_, choice)| *choice).next_back()
        })
        .inner
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plug::{Plugs, tests::plugs};
    use pulse_core::updates::Fetched;

    struct Offline;

    impl Fetch for Offline {
        fn fetch(&self, _: &str, _: u64, _: Duration) -> Result<Fetched, String> {
            Err("offline".into())
        }
    }

    const TEST: Config = Config { feed: "https://pulse.test/feed.json", file_host: "files.test", public_key: [7; 32] };

    fn update(version: &str) -> Update {
        Update {
            version: version.into(),
            notes: "Better rings".into(),
            url: String::new(),
            size: 1,
            signature: [0; 64],
        }
    }

    /// A run of Pulse with these answers saved, ticked once.
    fn run(config: Option<Config>, saved: &Prefs) -> (Updates, Plugs) {
        let ctx = Context::default();
        let mut plugs = plugs(&ctx, Vec::new());
        for (key, value) in saved.saved() {
            plugs.host.prefs.set(NAME, key, value);
        }
        let mut updates = Updates::with(&Wake::new(&ctx), config, Arc::new(Offline), None);
        updates.tick(&mut plugs.host);
        (updates, plugs)
    }

    fn quiet() -> Prefs {
        Prefs { automatic: Some(false), launched_before: true, ..Prefs::default() }
    }

    /// Waits for the thread's news, as a tick would be woken for it.
    fn settle(updates: &mut Updates, host: &mut Host) {
        let news = updates.news.1.recv_timeout(Duration::from_secs(5)).expect("news");
        updates.hear(news, host);
    }

    #[test]
    fn only_the_copy_setup_installed_updates_itself() {
        let dir = std::env::temp_dir().join(format!("pulse-installed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("pulse-app.exe");
        assert!(!installed(&exe), "from a zip");
        std::fs::write(dir.join("unins000.exe"), "").unwrap();
        assert!(installed(&exe));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn off_without_a_feed_and_a_key() {
        assert!(config().is_none(), "tests don't run from Setup's folder");
        let (mut updates, mut plugs) = run(None, &Prefs { launched_before: true, ..Prefs::default() });
        assert_eq!(updates.tick(&mut plugs.host), None);
        updates.check_for_updates(&mut plugs.host);
        assert!(updates.stage.is_none());
        assert_eq!(updates.updates(), None, "no button either");
    }

    #[test]
    fn the_question_waits_for_the_second_launch_and_is_asked_once_a_run() {
        let (updates, plugs) = run(Some(TEST), &Prefs::default());
        assert!(updates.stage.is_none(), "first launch");
        let saved = Prefs::read(|key| plugs.host.prefs.get(NAME, key));
        assert!(saved.launched_before);

        let (mut updates, mut plugs) = run(Some(TEST), &saved);
        assert_eq!(updates.stage.as_deref(), Some(&Stage::Question));
        updates.hear(News::Chosen(Choice::Close), &mut plugs.host);
        updates.tick(&mut plugs.host);
        assert!(updates.stage.is_none(), "closed without an answer");

        let (mut updates, mut plugs) = run(Some(TEST), &saved);
        updates.hear(News::Chosen(Choice::Automatic(false)), &mut plugs.host);
        assert_eq!(plugs.host.prefs.get(NAME, "automatic").as_bool(), Some(false));
        assert_eq!(updates.tick(&mut plugs.host), None, "nothing to wake for");
        assert!(updates.stage.is_none() && updates.prefs.last_check.is_none());
    }

    #[test]
    fn the_question_names_the_icons_menu_and_fits_its_window() {
        let ctx = Context::default();
        let window = Rect::from_min_size(egui::Pos2::ZERO, vec2(440.0, 170.0));
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(window), ..Default::default() }, |ui| {
            egui::CentralPanel::default().frame(Frame::new().inner_margin(20)).show(ui, |ui| {
                draw(ui, &Stage::Question);
            });
        });
        out.textures_delta.clear();
        let shapes = crate::palette::tests::painted_shapes(&out);
        let place = |words: &str| {
            let text = shapes.iter().find_map(|shape| match shape {
                egui::Shape::Text(t) if t.galley.text().contains(words) => Some(t.visual_bounding_rect()),
                _ => None,
            });
            text.unwrap_or_else(|| panic!("no {words}"))
        };
        let text = place("right-click Pulse's icon in the notification area.");
        assert!(text.bottom() + 8.0 < place("Check Automatically").top() && window.contains_rect(text));
    }

    #[test]
    fn the_window_is_the_active_one_from_its_first_frame_on() {
        let asked = Prefs { launched_before: true, ..Prefs::default() };
        for focus in [false, true] {
            let (mut updates, mut plugs) = run(Some(TEST), &asked);
            updates.focus = focus;
            let ctx = Context::default();
            ctx.set_embed_viewports(false);
            for _ in 0..2 {
                let mut out = ctx.run_ui(Default::default(), |ui| updates.windows(ui.ctx(), &[], &mut plugs.host));
                out.textures_delta.clear();
                let window = &out.viewport_output[&window_id()].builder;
                assert_eq!((window.active, window.maximize_button), (Some(true), Some(false)), "asked for: {focus}");
            }
        }
    }

    #[test]
    fn a_check_by_itself_is_silent_until_there_is_something_new() {
        let daily = Prefs { automatic: Some(true), launched_before: true, ..Prefs::default() };
        let (mut updates, mut plugs) = run(Some(TEST), &daily);
        assert!(updates.prefs.last_check.is_some(), "it checked");
        settle(&mut updates, &mut plugs.host);
        assert!(updates.stage.is_none(), "offline says nothing");
        let mut found = |version: &str| {
            let news = News::Checked { asked: false, result: Ok(Some(update(version))) };
            updates.hear(news, &mut plugs.host);
            let shown = updates.stage.is_some();
            updates.hear(News::Chosen(Choice::Skip), &mut plugs.host);
            shown
        };
        assert_eq!(["9.0.0", "9.0.0", "9.0.1"].map(&mut found), [true, false, true], "a skipped version stays quiet");
    }

    #[test]
    fn a_check_the_person_asks_for_always_answers_unless_cancelled() {
        let (mut updates, mut plugs) = run(Some(TEST), &quiet());
        assert_eq!(updates.updates(), Some(true));
        updates.check_for_updates(&mut plugs.host);
        assert_eq!(updates.stage.as_deref(), Some(&Stage::Checking));
        settle(&mut updates, &mut plugs.host);
        assert_eq!(updates.stage.as_deref(), Some(&Stage::Failed("Pulse couldn't check for updates: offline.".into())));

        for (result, shown) in [(Ok(None), Stage::Current), (Ok(Some(update("9.0.0"))), Stage::Offer(update("9.0.0")))]
        {
            updates.stage = Some(Arc::new(Stage::Checking));
            updates.hear(News::Checked { asked: true, result }, &mut plugs.host);
            assert_eq!(updates.stage.as_deref(), Some(&shown));
        }
        updates.stage = None; // cancelled while checking
        updates.hear(News::Checked { asked: true, result: Ok(None) }, &mut plugs.host);
        assert!(updates.stage.is_none());
    }

    #[test]
    fn a_setup_that_ends_with_pulse_still_running_says_nothing_was_installed() {
        let (mut updates, mut plugs) = run(Some(TEST), &quiet());
        updates.stage = Some(Arc::new(Stage::Installing));
        updates.hear(News::Chosen(Choice::Close), &mut plugs.host);
        updates.hear(News::Ended(NOT_INSTALLED.into()), &mut plugs.host);
        let expected = Stage::Failed("The update wasn't installed. Pulse is unchanged.".into());
        assert_eq!(updates.stage.as_deref(), Some(&expected), "even with the window closed");

        updates.stage = Some(Arc::new(Stage::Downloading(update("9.0.0"))));
        updates.hear(News::Downloaded(Err("the download isn't signed by Pulse".into())), &mut plugs.host);
        let expected = Stage::Failed("Pulse couldn't update: the download isn't signed by Pulse.".into());
        assert_eq!(updates.stage.as_deref(), Some(&expected));
    }

    #[test]
    fn the_offer_shows_the_notes_and_three_choices_that_fit() {
        let ctx = Context::default();
        let size = vec2(440.0, 340.0);
        let window = Rect::from_min_size(egui::Pos2::ZERO, size);
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(window), ..Default::default() }, |ui| {
            egui::CentralPanel::default().frame(Frame::new().inner_margin(20)).show(ui, |ui| {
                draw(ui, &Stage::Offer(update("9.0.0")));
            });
        });
        out.textures_delta.clear();
        let shapes = crate::palette::tests::painted_shapes(&out);
        for text in ["Better rings", "Install Update", "Remind Me Later", "Skip This Version"] {
            let place = shapes.iter().find_map(|shape| match shape {
                egui::Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect()),
                _ => None,
            });
            let place = place.unwrap_or_else(|| panic!("no {text}"));
            assert!(window.contains_rect(place), "{text} at {place:?}");
        }
    }
}
