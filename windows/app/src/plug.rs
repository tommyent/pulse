//! Where a feature plugs into the app. Write a type that implements `Feature`, add it to `features()`, and the shell
//! draws its ring, opens its card, lists its pane, holds its alert and registers its shortcut.

use crate::{
    dock::{Dock, Edge},
    palette::Palette,
    prefs::Prefs,
    ring::Marks,
    shortcut::{Shortcut, Shortcuts},
    sound::Sounds,
};
use eframe::egui::{Color32, Context, Painter, Pos2, Rect, Ui, ViewportId};
use pulse_core::{Provider, ProviderId, UsageService};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

/// Every feature of the app. Each adds its own line; the order here means nothing. Ask the service for a refresh only
/// after a click or a result, never while drawing.
pub fn features(wake: &Wake, service: &Arc<dyn UsageService>) -> Vec<Box<dyn Feature>> {
    // The lock, sleep, idle time and calls: clone it into any feature that holds back for them.
    let signals = pulse_core::signals::Signals::new();
    // A preview keeps nothing and hears nothing.
    let live = crate::preview::Preview::requested().is_none();
    if live {
        crate::platform::start_signals(&signals);
    }
    let folder = crate::dock::prefs_path().ok().filter(|_| live);
    let folder = folder.and_then(|rail| Some(rail.parent()?.to_owned()));
    let agents = crate::agents::Shared::default();
    vec![
        Box::new(crate::agents::Agents::from_system(wake, signals.clone(), agents.clone())),
        Box::new(crate::battery::Battery::new(wake)),
        Box::new(crate::breaks::Breaks::new(signals.clone(), wake, folder.clone()).with_agents(agents.clone())),
        Box::new(crate::pet::CodexPet::new(signals, wake).with_agents(agents)),
        Box::new(crate::themes::Themes::new(wake, folder, if live { Dock::load().look } else { Default::default() })),
        Box::new(crate::connect::Connect::new(service)),
        Box::new(crate::updates::Updates::new(wake)),
    ]
}

/// What a feature gives the shell. Every method has a default, so a feature writes only what it has:
///
/// ```ignore
/// struct Battery { percent: u8 }
///
/// impl Feature for Battery {
///     fn slots(&self, ink: &Ink) -> Vec<Slot<'_>> {
///         vec![Slot {
///             value: format!("{}%", self.percent),
///             caption: Caption::Number(format!("{}%", self.percent), ink.palette.primary),
///             ..Slot::new(SlotId::Battery, "Battery", move |painter, center, size, ink| {
///                 ring::gauge(painter, center, size, f32::from(self.percent), ink.palette.toggle_on, ink.palette);
///             })
///         }]
///     }
///
///     fn card(&mut self, _: &SlotId, ui: &mut Ui, _: &mut Host) -> f32 {
///         ui.label("Battery");
///         ui.min_rect().bottom()
///     }
///
///     fn tick(&mut self, host: &mut Host) -> Option<Duration> {
///         self.percent = read();
///         host.changed();
///         Some(Duration::from_secs(60))
///     }
/// }
/// ```
///
/// All of it runs on the window thread. `card`, `popup` and `alert` also run once unseen as they open, to be measured, so
/// act there on clicks and keys, never on being drawn.
pub trait Feature: Send {
    /// The rings to show now, none when there is nothing to show.
    fn slots(&self, _ink: &Ink) -> Vec<Slot<'_>> {
        Vec::new()
    }

    /// One of this feature's rings was clicked. A plain click opens its card, or closes it.
    fn click(&mut self, slot: &SlotId, click: Click, host: &mut Host) {
        if click == Click::Primary {
            host.toggle_card(slot.clone());
        }
    }

    /// Draws the card beside `slot` and returns where its contents end (`ui.min_rect().bottom()`): the card takes that
    /// height, up to the screen's.
    fn card(&mut self, _slot: &SlotId, _ui: &mut Ui, _host: &mut Host) -> f32 {
        0.0
    }

    /// The card's width without its tail.
    fn card_width(&self, _slot: &SlotId) -> f32 {
        320.0
    }

    /// The open card takes the keyboard while this is true, and then stays open until a click elsewhere or Escape. The
    /// app that had the keyboard gets it back.
    fn card_types(&self, _slot: &SlotId) -> bool {
        false
    }

    /// The card beside `slot` has just opened or closed.
    fn card_moved(&mut self, _slot: &SlotId, _open: bool, _host: &mut Host) {}

    /// Something to show beside the rail unasked. It never takes the keyboard.
    fn popup(&self) -> Option<Popup> {
        None
    }

    /// Draws the pop-up, its margins included, and returns where its contents end. One at `Spot::Rail` shrinks back
    /// into the rail when it goes, so for 0.8 s after `popup` says `None` this still draws what it last had.
    fn draw_popup(&mut self, _ui: &mut Ui, _host: &mut Host) -> f32 {
        0.0
    }

    /// Its lines in the menu a right-click on the rail opens, under the rail's views, each a `settings::menu_item`.
    /// Returns whether one was chosen, which closes the menu.
    fn rail_menu(&mut self, _ui: &mut Ui, _host: &mut Host) -> bool {
        false
    }

    /// The Settings panes this feature draws, in place of any the shell has under the same name.
    fn panes(&self) -> &'static [Pane] {
        &[]
    }

    /// Draws a pane with `settings::section`, `toggle_row`, `choice` and `Shortcuts::recorder`.
    fn pane(&mut self, _pane: Pane, _ui: &mut Ui, _dock: &mut Dock, _host: &mut Host) {}

    /// A line in the Usage window, under its buttons: "Next: micro in 20 min". Asked again every 20 seconds.
    fn usage_line(&self) -> Option<String> {
        None
    }

    /// `Some` puts "Check for Updates…" in the icon's menu and under Settings' list, dimmed while it says `false`.
    fn updates(&self) -> Option<bool> {
        None
    }

    fn check_for_updates(&mut self, _host: &mut Host) {}

    /// What a feature can do about an account's sign-in: a button in Settings → Accounts, and "Connect Claude…" on its
    /// card while the account needs a sign-in. `None` leaves both out.
    fn sign_in(&self, _account: &Provider) -> Option<SignIn> {
        None
    }

    fn sign_in_pressed(&mut self, _account: ProviderId, _button: SignIn, _host: &mut Host) {}

    /// Whether this feature has something for the panel in the middle of the screen. The panel holds every feature's at
    /// once, over one Dismiss button that wakes up a second after the panel opens.
    fn alert_open(&self) -> bool {
        false
    }

    /// Draws its part of the panel. Play a sound in `tick`, when the alert starts.
    /// The layout is the Mac's `AlertCard`: centred, 264 points wide, 10 points apart, Dismiss below.
    fn alert(&mut self, _ui: &mut Ui, _host: &mut Host) {}

    fn alert_dismissed(&mut self, _host: &mut Host) {}

    /// Called on each full pass of the app's root window, to show windows of the feature's own with
    /// `ctx.show_viewport_deferred`. One that isn't shown again closes. `displays` are whole displays in pixels,
    /// taskbar included, the main one first. `host.changed()` brings on a pass.
    fn windows(&mut self, _ctx: &Context, _displays: &[Rect], _host: &mut Host) {}

    /// Pulse is about to quit.
    fn quit(&mut self) {}

    /// The system-wide shortcuts to hold now; one left out is given back to Windows.
    fn shortcuts(&self) -> Vec<Shortcut> {
        Vec::new()
    }

    /// Called as a shortcut goes down, and again as it comes up.
    fn shortcut(&mut self, _id: &str, _down: bool, _host: &mut Host) {}

    /// Time and events. Called as the app starts, after `Wake::now`, and after the time it last returned, sometimes
    /// sooner. Return how long the app may sleep, or `None` until something wakes it. Call `host.changed()` only when
    /// something on screen should change: otherwise nothing is redrawn.
    fn tick(&mut self, _host: &mut Host) -> Option<Duration> {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignIn {
    Connect,
    Disconnect,
}

/// A ring's name. The variants are in the rail's order, as on the Mac; the usage rings keep the accounts' order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SlotId {
    Pet,
    Agents,
    Inbox,
    Usage(ProviderId, Option<String>),
    Battery,
    /// The breaks cup: at the end, without a number. There while the rail is grown, or, on a rail of only what needs the
    /// user, while a break counts down.
    Cup,
}

impl SlotId {
    pub fn place(&self) -> u8 {
        match self {
            Self::Pet => 0,
            Self::Agents => 1,
            Self::Inbox => 2,
            Self::Usage(..) => 3,
            Self::Battery => 4,
            Self::Cup => 5,
        }
    }
}

/// What a ring is drawn with.
pub struct Ink<'a> {
    pub marks: &'a Marks,
    pub palette: Palette,
    /// "Show what's left" is on.
    pub remaining: bool,
    /// The pointer is on the rail, or a card is open. Otherwise nothing idles in motion: an always expanded rail would
    /// redraw all day.
    pub in_use: bool,
}

type Paint<'a> = Box<dyn Fn(&Painter, Pos2, f32, &Ink) + 'a>;

/// One ring on the rail. Start from `Slot::new` and set what differs.
pub struct Slot<'a> {
    pub id: SlotId,
    /// "Battery", "Claude".
    pub name: String,
    /// What a click does: "Open card".
    pub action: &'static str,
    /// The ring in words: "80%, charging".
    pub value: String,
    pub caption: Caption<'a>,
    /// The number and the tick are dimmed, as a stale reading's.
    pub stale: bool,
    pub tick: Option<Tick>,
    /// The ring swells and glows in this colour for 15 seconds from then: something new needs the user.
    pub pulse: Option<(Instant, Color32)>,
    /// Whether it needs the user, for a rail of only what does. `None` while that can't be read.
    pub needs_you: Option<bool>,
    /// Draws the ring around a centre at a diameter: 28 points at rest, 52 grown.
    pub paint: Paint<'a>,
}

impl<'a> Slot<'a> {
    pub fn new(id: SlotId, name: impl Into<String>, paint: impl Fn(&Painter, Pos2, f32, &Ink) + 'a) -> Self {
        Self {
            id,
            name: name.into(),
            action: "Open card",
            value: String::new(),
            caption: Caption::None,
            stale: false,
            tick: None,
            pulse: None,
            needs_you: Some(false),
            paint: Box::new(paint),
        }
    }
}

/// Under the grown ring, or beside it on a rail that lies flat.
pub enum Caption<'a> {
    None,
    Number(String, Color32),
    /// A small button with this name, drawn as the ring is, 15 points across. It sends `Click::Caption`.
    Button(&'static str, Paint<'a>),
}

/// A ring's mark on the minimized rail.
pub struct Tick {
    /// 4 to 20 points along the rail.
    pub length: f32,
    pub color: Color32,
    /// A red dot at its end: a limit near its end that the colour doesn't say.
    pub dot: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    Primary,
    Ctrl,
    Caption,
}

pub struct Popup {
    pub at: Spot,
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spot {
    /// Its tail points at this ring. It hides while a card is open.
    Slot(SlotId),
    /// A capsule beside the cup, or the middle of a rail without one. It's there beside an open card too, and with the
    /// rings hidden at the right edge of the main display. One at a time.
    Rail,
}

/// The Settings panes, in the sidebar's order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pane {
    #[default]
    Appearance,
    Accounts,
    Rings,
    Battery,
    CodexPet,
    Agents,
    Breaks,
}

impl Pane {
    pub const ALL: [Self; 7] =
        [Self::Appearance, Self::Accounts, Self::Rings, Self::Battery, Self::CodexPet, Self::Agents, Self::Breaks];

    pub fn title(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Accounts => "Accounts",
            Self::Rings => "Rings",
            Self::Battery => "Battery",
            Self::CodexPet => "Codex pet",
            Self::Agents => "Agents",
            Self::Breaks => "Breaks",
        }
    }
}

/// Has every feature's `tick` run soon, from any thread. A feature that watches something keeps a clone from
/// `features()`, sends itself what happened, and calls `now`.
#[derive(Clone)]
pub struct Wake {
    ctx: Context,
    asked: Arc<AtomicBool>,
}

impl Wake {
    pub fn new(ctx: &Context) -> Self {
        Self { ctx: ctx.clone(), asked: Arc::new(AtomicBool::new(true)) }
    }

    pub fn now(&self) {
        self.asked.store(true, Ordering::Release);
        self.look();
    }

    /// Has the shell look at what the host was asked, without running a tick.
    fn look(&self) {
        self.ctx.request_repaint_of(ViewportId::ROOT);
    }
}

pub(crate) enum CardAsk {
    Open(SlotId),
    Toggle(SlotId),
    Close,
}

/// What the shell does for a feature.
pub struct Host {
    pub prefs: Prefs,
    pub sounds: Sounds,
    pub shortcuts: Shortcuts,
    /// The colours of the look in use, for cards, pop-ups, panes and alerts.
    pub palette: Palette,
    /// "Show usage rings on desktop" is on. Every tick runs when it changes.
    pub rings: bool,
    /// The edge the rail is docked to.
    pub edge: Edge,
    /// The accounts switched on, in their order, for a card that offers `open_card` on one of their rings.
    pub accounts: Vec<ProviderId>,
    /// The look to change to, set in `tick` with `changed()`: a theme's file was edited, or its wallpaper is ready.
    pub look: Option<crate::dock::Look>,
    wake: Wake,
    pub(crate) card: Option<CardAsk>,
    pub(crate) pane: Option<Pane>,
    changed: bool,
}

impl Host {
    /// Redraws the rings, the open card and pop-ups, the alert and Settings.
    pub fn changed(&mut self) {
        self.changed = true;
        self.wake.look();
    }

    pub fn open_card(&mut self, slot: SlotId) {
        self.card = Some(CardAsk::Open(slot));
        self.changed();
    }

    pub fn toggle_card(&mut self, slot: SlotId) {
        self.card = Some(CardAsk::Toggle(slot));
        self.changed();
    }

    pub fn close_card(&mut self) {
        self.card = Some(CardAsk::Close);
        self.changed();
    }

    pub fn open_settings(&mut self, pane: Pane) {
        self.pane = Some(pane);
        self.wake.look();
    }
}

/// The features and what they share.
pub struct Plugs {
    pub features: Vec<Box<dyn Feature>>,
    pub host: Host,
    open_card: Option<SlotId>,
    due: Option<Instant>,
}

impl Plugs {
    /// `wake` is the one the features were made with.
    pub fn new(wake: Wake, prefs: Prefs, features: Vec<Box<dyn Feature>>) -> Self {
        Self {
            features,
            host: Host {
                prefs,
                sounds: Sounds::default(),
                shortcuts: Shortcuts::default(),
                palette: Palette::of(Default::default(), true),
                rings: true,
                edge: Dock::default().edge,
                accounts: Vec::new(),
                look: None,
                wake,
                card: None,
                pane: None,
                changed: false,
            },
            open_card: None,
            due: None,
        }
    }

    /// The feature with this ring on the rail, and what the features share.
    pub fn owner(&mut self, slot: &SlotId, ink: &Ink) -> Option<(&mut dyn Feature, &mut Host)> {
        let feature = self.features.iter_mut().find(|f| f.slots(ink).iter().any(|s| s.id == *slot))?;
        Some((feature.as_mut(), &mut self.host))
    }

    pub fn rings_shown(&mut self, shown: bool) {
        if std::mem::replace(&mut self.host.rings, shown) != shown {
            self.host.wake.now();
        }
    }

    /// Gives every feature its time once one is due or asked for it: a redraw alone doesn't, so a tick that changes
    /// something can't bring on the next. Returns how long the app may sleep, and whether to redraw.
    pub fn tick(&mut self, now: Instant) -> (Option<Duration>, bool) {
        if self.host.wake.asked.swap(false, Ordering::AcqRel) || self.due.is_some_and(|due| due <= now) {
            let next = self.features.iter_mut().filter_map(|f| f.tick(&mut self.host)).min();
            self.due = next.and_then(|next| now.checked_add(next));
        }
        (self.due.map(|due| due - now), std::mem::take(&mut self.host.changed))
    }

    pub fn windows(&mut self, ctx: &Context, displays: &[Rect]) {
        for feature in &mut self.features {
            feature.windows(ctx, displays, &mut self.host);
        }
    }

    pub fn quit(&mut self) {
        for feature in &mut self.features {
            feature.quit();
        }
    }

    pub fn shortcut(&mut self, number: usize, down: bool) {
        let Some(id) = self.host.shortcuts.id(number) else { return };
        if let Some(feature) = self.features.iter_mut().find(|f| f.shortcuts().iter().any(|s| s.id == id)) {
            feature.shortcut(id, down, &mut self.host);
        }
    }

    pub fn sync_shortcuts(&mut self, register: impl FnMut(usize, Option<crate::shortcut::Combo>) -> bool) {
        let wanted: Vec<_> = self.features.iter().flat_map(|f| f.shortcuts()).collect();
        self.host.shortcuts.sync(&wanted, &self.host.prefs, register);
    }

    /// Tells the features when the card beside one of their rings opens or closes.
    pub fn card_is(&mut self, open: Option<&SlotId>, ink: &Ink) {
        if self.open_card.as_ref() == open {
            return;
        }
        let closed = std::mem::replace(&mut self.open_card, open.cloned());
        for (slot, open) in [(closed.as_ref(), false), (open, true)] {
            if let Some((feature, host)) = slot.and_then(|slot| self.owner(slot, ink)) {
                feature.card_moved(slot.expect("a card's ring"), open, host);
            }
        }
    }

    pub fn alert_open(&self) -> bool {
        self.features.iter().any(|f| f.alert_open())
    }

    pub fn sign_in(&self, account: &Provider) -> Option<SignIn> {
        self.features.iter().find_map(|f| f.sign_in(account))
    }

    pub fn press_sign_in(&mut self, account: ProviderId, button: SignIn) {
        for feature in &mut self.features {
            feature.sign_in_pressed(account, button, &mut self.host);
        }
        self.host.wake.look();
    }

    /// Whether it can check for updates now, when a feature can do it at all.
    pub fn updates(&self) -> Option<bool> {
        self.features.iter().find_map(|f| f.updates())
    }

    pub fn check_for_updates(&mut self) {
        if let Some(feature) = self.features.iter_mut().find(|f| f.updates() == Some(true)) {
            feature.check_for_updates(&mut self.host);
            self.host.wake.look();
        }
    }

    /// "Check for Updates…", when a feature can do it.
    pub fn updates_button(&mut self, ui: &mut Ui) {
        if let Some(enabled) = self.updates()
            && ui.add_enabled(enabled, eframe::egui::Button::new("Check for Updates…")).clicked()
        {
            self.check_for_updates();
        }
    }

    /// Each feature's part of the alert panel, with a line above it when something is above it.
    pub fn draw_alerts(&mut self, ui: &mut Ui, mut below: bool) {
        for feature in self.features.iter_mut().filter(|f| f.alert_open()) {
            if std::mem::replace(&mut below, true) {
                ui.separator();
            }
            feature.alert(ui, &mut self.host);
        }
    }

    pub fn dismiss_alerts(&mut self) {
        for feature in self.features.iter_mut().filter(|f| f.alert_open()) {
            feature.alert_dismissed(&mut self.host);
        }
    }
}

/// How far a ring's pulse has swelled, 0 to 1, `t` after something new needed the user: up and back every 1.5 seconds
/// for 15 seconds, then at rest.
pub fn swell(t: Duration) -> f32 {
    let t = t.as_secs_f32();
    if t >= 15.0 { 0.0 } else { (1.0 - (std::f32::consts::TAU * t / 1.5).cos()) / 2.0 }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::shortcut::Combo;
    use eframe::egui::{self, Key};
    use pulse_core::Health;

    /// A feature with one of everything, for the shell's own tests. It writes what happened to it in `log`.
    pub struct Sample {
        pub id: SlotId,
        pub popup: Option<Spot>,
        pub alert: bool,
        pub types: bool,
        pub needs_you: Option<bool>,
        pub log: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl Sample {
        pub fn new(id: SlotId) -> Self {
            Self { id, popup: None, alert: false, types: false, needs_you: Some(false), log: Default::default() }
        }

        fn note(&self, what: String) {
            self.log.lock().unwrap().push(what);
        }
    }

    impl Feature for Sample {
        fn slots(&self, ink: &Ink) -> Vec<Slot<'_>> {
            let caption =
                if self.id == SlotId::Cup { Caption::None } else { Caption::Number("7".into(), ink.palette.primary) };
            vec![Slot {
                value: "Sample value".into(),
                caption,
                tick: Some(Tick { length: 8.0, color: ink.palette.alert, dot: false }),
                needs_you: self.needs_you,
                ..Slot::new(self.id.clone(), "Sample", |painter, center, size, ink| {
                    painter.circle_filled(center, size / 2.0, ink.palette.alert);
                })
            }]
        }

        fn click(&mut self, slot: &SlotId, click: Click, host: &mut Host) {
            self.note(format!("{click:?}"));
            if click == Click::Primary {
                host.toggle_card(slot.clone());
            }
        }

        fn card(&mut self, _: &SlotId, ui: &mut Ui, _: &mut Host) -> f32 {
            ui.label("Sample card");
            ui.min_rect().bottom()
        }

        fn card_types(&self, _: &SlotId) -> bool {
            self.types
        }

        fn card_moved(&mut self, _: &SlotId, open: bool, _: &mut Host) {
            self.note(format!("card {open}"));
        }

        fn popup(&self) -> Option<Popup> {
            self.popup.clone().map(|at| Popup { at, width: 200.0 })
        }

        fn draw_popup(&mut self, ui: &mut Ui, _: &mut Host) -> f32 {
            ui.label("Sample pop-up");
            ui.min_rect().bottom()
        }

        fn panes(&self) -> &'static [Pane] {
            &[Pane::Battery]
        }

        fn pane(&mut self, _: Pane, ui: &mut Ui, _: &mut Dock, _: &mut Host) {
            ui.label("Sample pane");
        }

        fn usage_line(&self) -> Option<String> {
            Some("Sample line".into())
        }

        fn updates(&self) -> Option<bool> {
            Some(true)
        }

        fn check_for_updates(&mut self, _: &mut Host) {
            self.note("updates".into());
        }

        fn sign_in(&self, account: &Provider) -> Option<SignIn> {
            match (account.id, account.health) {
                (ProviderId::Claude, Health::Ok) => Some(SignIn::Disconnect),
                (ProviderId::Claude | ProviderId::Grok, _) => Some(SignIn::Connect),
                _ => None,
            }
        }

        fn sign_in_pressed(&mut self, account: ProviderId, button: SignIn, _: &mut Host) {
            self.note(format!("{button:?} {}", account.key()));
        }

        fn alert_open(&self) -> bool {
            self.alert
        }

        fn alert(&mut self, ui: &mut Ui, _: &mut Host) {
            ui.label("Sample alert");
        }

        fn alert_dismissed(&mut self, _: &mut Host) {
            self.alert = false;
        }

        fn shortcuts(&self) -> Vec<Shortcut> {
            vec![Shortcut { id: "sample", name: "sample shortcut", default: Combo::ctrl_alt(Key::K), clearable: true }]
        }

        fn shortcut(&mut self, id: &str, down: bool, _: &mut Host) {
            self.note(format!("{id} {down}"));
        }

        fn tick(&mut self, host: &mut Host) -> Option<Duration> {
            self.note("tick".into());
            if self.alert {
                host.changed();
            }
            Some(Duration::from_secs(if self.alert { 1 } else { 60 }))
        }
    }

    pub fn plugs(ctx: &egui::Context, features: Vec<Box<dyn Feature>>) -> Plugs {
        Plugs::new(Wake::new(ctx), Prefs::in_memory(), features)
    }

    /// With the Appearance pane.
    pub fn themed(ctx: &egui::Context, look: crate::dock::Look) -> Plugs {
        plugs(ctx, vec![Box::new(crate::themes::Themes::new(&Wake::new(ctx), None, look))])
    }

    #[test]
    fn features_share_the_soonest_tick_and_ask_for_a_redraw_only_when_something_changed() {
        let ctx = egui::Context::default();
        let quiet = Sample::new(SlotId::Agents);
        let log = quiet.log.clone();
        let mut plugs = plugs(&ctx, vec![Box::new(quiet)]);
        let start = Instant::now();
        let seconds = Duration::from_secs;
        assert_eq!(plugs.tick(start), (Some(seconds(60)), false));
        plugs.features.push(Box::new(Sample { alert: true, ..Sample::new(SlotId::Battery) }));
        assert_eq!(plugs.tick(start + seconds(20)), (Some(seconds(40)), false), "nothing was due");
        plugs.host.wake.now();
        assert_eq!(plugs.tick(start + seconds(20)), (Some(seconds(1)), true));
        assert_eq!(plugs.tick(start + seconds(20)), (Some(seconds(1)), false), "a redraw brought on a tick");
        plugs.dismiss_alerts();
        assert_eq!(plugs.tick(start + seconds(21)), (Some(seconds(60)), false));

        plugs.rings_shown(true);
        assert_eq!(plugs.tick(start + seconds(21)).0, Some(seconds(60)));
        assert_eq!(log.lock().unwrap().len(), 3);
        plugs.rings_shown(false);
        plugs.tick(start + seconds(21));
        assert_eq!(log.lock().unwrap().len(), 4, "hiding the rings brings on a tick");

        plugs.sync_shortcuts(|_, _| true);
        plugs.shortcut(0, true);
        plugs.shortcut(0, false);
        plugs.shortcut(9, true);
        assert_eq!(log.lock().unwrap()[4..], ["sample true", "sample false"]);
    }

    #[test]
    fn a_ring_pulses_in_whole_beats_for_fifteen_seconds() {
        let at = |t| swell(Duration::from_secs_f32(t));
        assert_eq!(at(0.0), 0.0);
        assert!((at(0.75) - 1.0).abs() < 1e-6);
        assert!(at(1.5) < 1e-6 && at(14.25) > 0.99);
        assert_eq!(at(15.0), 0.0);
        assert_eq!(at(15.75), 0.0);
    }
}
