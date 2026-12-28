//! The agents in Rex and the Plannotator Inbox on screen: their rings, cards, pop-up and alert, and Settings › Agents.
//! Ported from `Sources/Pulse/AgentsMonitor.swift`; what decides lives in `pulse_core::agents` and `pulse_core::inbox`.

mod draw;
mod icons;
mod pane;
mod show;

use crate::dock::Dock;
use crate::plug::{Caption, Click, Feature, Host, Ink, Pane, Popup, Slot, SlotId, Spot, Tick, Wake};
use crate::prefs::Prefs;
use crate::shortcut::{Combo, Shortcut};
use draw::{Ask, Rows};
use eframe::egui::{Key, Modifiers, Ui};
use pulse_core::agents::context::{Homes, codex_asks};
use pulse_core::agents::processes::Processes;
use pulse_core::agents::{
    Agent, AgentAlert, AgentBoard, AgentContext, AgentHold, AgentNotifier, AgentPopup, AgentSettings, Arrivals,
    ContextReads, RexAgents, Wait,
    alert::AlertAction,
    board::{CardKey, CardOutcome, CardSelection, Row, RowState},
    rex,
};
use pulse_core::inbox::{InboxBoard, InboxMonitor};
use pulse_core::json::Json;
use pulse_core::signals::Signals;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc,
};
use std::time::{Duration, Instant, SystemTime};

const SHORTCUT: Shortcut =
    Shortcut { id: "agents", name: "agents card shortcut", default: Combo::ctrl_alt(Key::K), clearable: true };
/// What a preview shows: nobody who needs you, so nothing alerts.
const PREVIEW_AGENTS: &str = "claude-code working, codex working, claude-code idle";
/// The waits and idle times count up.
const COUNTS_UP: Duration = Duration::from_secs(30);

/// The app's one connection to Rex, for whoever shows its agents: `rex.want(true, "break")` while they are on screen.
#[derive(Clone, Default)]
pub struct Shared {
    pub rex: Arc<RexAgents>,
    /// Rex is on this PC. Known from the first tick on.
    pub found: Arc<AtomicBool>,
    /// The Codex pet's helpers at work, from the pet for the break screen.
    pub helpers: Arc<AtomicUsize>,
}

/// The alert in the middle of the screen.
#[derive(Clone, Debug, PartialEq)]
struct Alerting {
    rows: Vec<Row>,
    finished: Vec<Row>,
    after: Option<AgentHold>,
}

/// Everything that is drawn. A tick that leaves it as it was brings on no redraw.
#[derive(Clone, Default, PartialEq)]
struct View {
    settings: AgentSettings,
    rex_found: bool,
    on_rail: bool,
    /// The rings pulse for something new.
    pulses: bool,
    board: AgentBoard,
    hold: Option<AgentHold>,
    arrived: Option<Instant>,
    contexts: HashMap<String, AgentContext>,
    popup: Vec<Row>,
    /// What each waits on, by block.
    lines: HashMap<String, String>,
    alert: Option<Alerting>,
    inbox_found: bool,
    inbox_on: bool,
    /// `None` while it can't be read.
    inbox: Option<InboxBoard>,
    inbox_arrived: Option<Instant>,
}

/// Read from the agents' own files, off the window thread.
enum Read {
    Contexts(Vec<(Agent, Option<AgentContext>)>),
    Asks(Vec<(Agent, Option<String>)>),
}

pub struct Agents {
    wake: Wake,
    preview: bool,
    shared: Shared,
    /// `None` in a preview, which shows made-up threads.
    inbox: Option<InboxMonitor>,
    signals: Signals,
    /// When Rex and the Inbox were last looked for.
    looked: Option<Instant>,
    view: View,
    agents: Vec<Agent>,
    /// The failures whose × was clicked, by block.
    dismissed: HashMap<String, Wait>,
    notifier: AgentNotifier,
    arrivals: Arrivals<(String, Wait)>,
    alert: AgentAlert,
    popup: AgentPopup,
    context_reads: ContextReads,
    reading_contexts: bool,
    reading_asks: bool,
    results: (mpsc::Sender<Read>, mpsc::Receiver<Read>),
    card_open: Option<SlotId>,
    /// The shortcut opened the card: the keyboard goes through its rows.
    by_keyboard: bool,
    selection: CardSelection,
    /// The keyboard's row and its place when the card last scrolled to it.
    followed: Option<(String, usize)>,
    clicks: show::Clicks,
    icons: icons::Icons,
    sounds: Option<Vec<String>>,
    copied_until: f64,
    message: String,
}

impl Agents {
    pub fn from_system(wake: &Wake, signals: Signals, shared: Shared) -> Agents {
        let preview = crate::preview::Preview::requested().is_some();
        Agents::new(wake, preview, (!preview).then(InboxMonitor::new), signals, shared)
    }

    fn new(wake: &Wake, preview: bool, inbox: Option<InboxMonitor>, signals: Signals, shared: Shared) -> Agents {
        let woken = wake.clone();
        shared.rex.on_change(move || woken.now());
        let woken = wake.clone();
        signals.subscribe(move |_, _| woken.now()); // what was held may go now
        if let Some(inbox) = &inbox {
            inbox.refresh_on_wake(&signals);
            let woken = wake.clone();
            inbox.on_change(move || woken.now());
        }
        Agents {
            wake: wake.clone(),
            preview,
            shared,
            inbox,
            signals,
            looked: None,
            view: View::default(),
            agents: Vec::new(),
            dismissed: HashMap::new(),
            notifier: AgentNotifier::default(),
            arrivals: Arrivals::default(),
            alert: AgentAlert::default(),
            popup: AgentPopup::default(),
            context_reads: ContextReads::default(),
            reading_contexts: false,
            reading_asks: false,
            results: mpsc::channel(),
            card_open: None,
            by_keyboard: false,
            selection: CardSelection::default(),
            followed: None,
            clicks: show::Clicks::default(),
            icons: icons::Icons::default(),
            sounds: None,
            copied_until: 0.0,
            message: String::new(),
        }
    }

    /// The saved settings, into what is drawn.
    fn settle(&mut self, prefs: &Prefs) {
        let saved = AgentSettings::default().to_json();
        let read = |(key, _): &(String, Json)| (key.clone(), prefs.get("agents", key).clone());
        let saved = saved.members().unwrap_or_default().iter().map(read).collect();
        self.view.settings = AgentSettings::from_json(&Json::Object(saved));
        self.view.pulses = prefs.get("agents", "pulseRings").as_bool().unwrap_or(true);
        self.view.inbox_on = prefs.get("inbox", "showOnRail").as_bool().unwrap_or(false);
    }

    /// Takes in what changed. Returns whether the alert's own sound is due.
    fn update(&mut self, now: SystemTime, host: &mut Host) -> bool {
        let pc = self.signals.now();
        let agents = &self.agents;
        // an agent that ran again can fail again
        self.dismissed.retain(|id, wait| agents.iter().any(|a| a.id == *id && a.failed && a.wait() == *wait));
        let board = AgentBoard::new(agents, &self.dismissed, now);
        let needing = board.needing();
        if self.arrivals.update(Some(needing.iter().map(|a| (a.id.clone(), a.wait())).collect())) {
            self.view.arrived = (self.card_open != Some(SlotId::Agents)).then(Instant::now);
        } else if needing.is_empty() {
            self.view.arrived = None;
        }
        let settings = &self.view.settings;
        let on_break = AgentHold::break_holds(pc.break_on_screen, pc.break_ended, now);
        let rule = AgentHold::current(settings, pc.away(), on_break, pc.voice_call, || pc.call_active())
            .filter(|_| !needing.is_empty());
        self.view.hold = AgentHold::explained(rule, !settings.sound.is_empty());
        let notice = self.notifier.step(&needing, now, settings, rule);
        if notice.sound {
            host.sounds.play("agents", &settings.sound);
        }
        let mut beep = false;
        match self.alert.update(&board, notice.alert, notice.after) {
            AlertAction::None => {}
            AlertAction::Close => self.view.alert = None,
            AlertAction::Show { rows, finished, after, sound, .. } => {
                self.view.alert = Some(Alerting { rows, finished, after });
                beep = sound && !notice.quiet;
            }
        }
        self.view.popup = self.popup.rows(&board, rule.is_some_and(AgentHold::holds_all));
        self.view.lines = self.popup.lines(&self.view.popup);
        self.view.board = board;
        beep
    }

    /// Off the window thread, and only on Windows: a build on another system never opens the agents' own files.
    fn read(&self, work: impl FnOnce(&Homes, &Processes) -> Read + Send + 'static) -> bool {
        let Some(homes) = homes().filter(|_| cfg!(windows) && !self.preview) else { return false };
        let (results, wake) = (self.results.0.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let _ = results.send(work(&homes, &Processes::live()));
            wake.now();
        });
        true
    }

    /// While the card is open: each idle agent's context, once for its idle spell.
    fn read_contexts(&mut self) {
        let idle = self.view.board.rows.iter().filter(|r| r.state == RowState::Idle);
        let wanted = self.context_reads.wanted(&idle.map(|r| r.agent.clone()).collect::<Vec<_>>());
        self.view.contexts.retain(|id, _| self.context_reads.covers(id));
        if !self.reading_contexts && !wanted.is_empty() {
            self.reading_contexts = self.read(|homes, processes| {
                let read = |agent: Agent| {
                    let context = AgentContext::read(&agent, homes, processes);
                    (agent, context)
                };
                Read::Contexts(wanted.into_iter().map(read).collect())
            });
        }
    }

    /// While the pop-up is on screen: the question a Codex agent waits on, which Codex doesn't tell Rex.
    fn read_asks(&mut self, now: SystemTime) -> bool {
        if self.reading_asks {
            return false;
        }
        let wanted = self.popup.codex_reads(&self.view.popup, true, now);
        if wanted.is_empty() {
            return false;
        }
        self.reading_asks = self.read(|homes, processes| {
            let read = |agent: Agent| {
                let text = codex_asks(&agent, homes, processes);
                (agent, text)
            };
            Read::Asks(wanted.into_iter().map(read).collect())
        });
        true
    }

    fn take_results(&mut self) {
        while let Ok(read) = self.results.1.try_recv() {
            match read {
                Read::Contexts(read) => {
                    self.reading_contexts = false;
                    for (agent, context) in read {
                        self.context_reads.read(&agent);
                        if let Some(context) = context {
                            self.view.contexts.insert(agent.id, context);
                        }
                    }
                }
                Read::Asks(read) => {
                    self.reading_asks = false;
                    for (agent, text) in read {
                        self.popup.found(text.as_deref(), &agent, &self.view.board);
                    }
                }
            }
        }
    }

    fn answer(&mut self, ask: Option<Ask>, host: &mut Host) {
        match ask {
            None => return,
            Some(Ask::Show(agent)) => {
                host.close_card();
                self.alert.click(&agent); // leaves the open alert's list
                self.popup.close([&agent]); // seen: the pop-up doesn't list this wait again
                if !self.preview {
                    self.clicks.show(agent, rex::executable());
                }
            }
            Some(Ask::Clear(agent)) => {
                if agent.failed && agent.since.is_some() {
                    self.dismissed.insert(agent.id.clone(), agent.wait());
                }
            }
            Some(Ask::Close) => self.popup.close(self.view.popup.iter().map(|r| &r.agent)),
            Some(Ask::OpenCard) => {
                self.by_keyboard = false;
                host.open_card(SlotId::Agents);
            }
        }
        self.wake.now();
    }

    fn agents_card(&mut self, ui: &mut Ui, host: &mut Host) {
        let now = SystemTime::now();
        self.read_contexts();
        // as of now: a finished agent joins the idle ones after 15 minutes
        let board = AgentBoard::new(&self.agents, &self.dismissed, now);
        let mut ask = None;
        if self.by_keyboard {
            for (key, press) in
                [(Key::ArrowUp, CardKey::Up), (Key::ArrowDown, CardKey::Down), (Key::Enter, CardKey::Enter)]
            {
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key))
                    && let Some(CardOutcome::Show(agent)) = self.selection.press(press, &board)
                {
                    ask = Some(Ask::Show(*agent));
                }
            }
        }
        let selected = self.selection.row(&board).filter(|_| self.by_keyboard).map(|r| r.agent.id.clone());
        let spot = selected
            .as_ref()
            .and_then(|id| Some((id.clone(), board.card_rows().iter().position(|r| r.agent.id == *id)?)));
        // only drawing it counts: the first time through, unseen, nothing scrolls
        let follow = ui.is_visible() && self.followed != spot;
        if follow {
            self.followed = spot;
        }
        let rows = Rows {
            now,
            contexts: &self.view.contexts,
            selected: selected.as_deref(),
            follow,
            clears: true,
            icons: &self.icons,
            palette: host.palette,
        };
        ask = rows.card(ui, &board, self.view.hold.and_then(AgentHold::line)).or(ask);
        self.answer(ask, host);
    }

    fn inbox_card(&mut self, ui: &mut Ui, host: &mut Host) {
        let open = draw::inbox_card(ui, self.view.inbox.as_ref(), SystemTime::now(), host.palette);
        if let Some(thread) = open {
            host.close_card();
            if let Some(inbox) = &self.inbox {
                inbox.open(thread);
            }
        }
    }
}

/// The agents' own folders on this PC, wherever their settings put them.
fn homes() -> Option<Homes> {
    let home = std::env::home_dir()?;
    let folder = |name: &str, usual: &str| {
        let set = std::env::var_os(name).filter(|v| !v.is_empty());
        set.map_or_else(|| home.join(usual), PathBuf::from)
    };
    Some(Homes {
        claude: folder("CLAUDE_CONFIG_DIR", ".claude"),
        codex: folder("CODEX_HOME", ".codex"),
        grok: folder("GROK_HOME", ".grok"),
    })
}

impl Feature for Agents {
    fn slots(&self, ink: &Ink) -> Vec<Slot<'_>> {
        let view = &self.view;
        let pulse = |arrived: Option<Instant>, tone| Some((arrived.filter(|_| view.pulses)?, tone?));
        let mut slots = Vec::new();
        if view.on_rail {
            let tone = draw::agents_tone(&view.board, ink.palette);
            let hold = view.hold.and_then(AgentHold::line).map(|line| format!(". {line}")).unwrap_or_default();
            slots.push(Slot {
                value: view.board.spoken() + &hold,
                caption: Caption::Number(view.board.number().to_string(), ink.palette.primary),
                tick: tone.map(|color| Tick { length: view.board.tick(), color, dot: false }),
                pulse: pulse(view.arrived, tone),
                needs_you: Some(view.board.needs_you() > 0),
                ..Slot::new(SlotId::Agents, "Agents", |painter, center, size, ink| {
                    let held = view.hold.is_some();
                    draw::agents_ring(painter, center, size, &view.board, held, &self.icons, ink.palette);
                })
            });
        }
        if view.inbox_on && view.inbox_found {
            let board = view.inbox.as_ref();
            let tone = board.and_then(InboxBoard::tone).map(|tone| draw::thread_color(tone, ink.palette));
            slots.push(Slot {
                value: board.map_or_else(|| "Can't be read right now".to_owned(), InboxBoard::spoken),
                caption: Caption::Number(
                    board.map_or_else(|| "–".to_owned(), |b| b.number().to_string()),
                    ink.palette.primary,
                ),
                tick: board.zip(tone).map(|(board, color)| Tick { length: board.tick(), color, dot: false }),
                pulse: pulse(view.inbox_arrived, tone),
                needs_you: board.map(|b| b.number() > 0),
                ..Slot::new(SlotId::Inbox, "Plannotator Inbox", move |painter, center, size, ink| {
                    draw::inbox_ring(painter, center, size, board, &self.icons, ink.palette);
                })
            });
        }
        slots
    }

    fn click(&mut self, slot: &SlotId, click: Click, host: &mut Host) {
        if click == Click::Primary {
            self.by_keyboard = false;
            host.toggle_card(slot.clone());
        }
    }

    fn card(&mut self, slot: &SlotId, ui: &mut Ui, host: &mut Host) -> f32 {
        ui.ctx().request_repaint_after(COUNTS_UP);
        if *slot == SlotId::Agents {
            self.agents_card(ui, host);
        } else {
            self.inbox_card(ui, host);
        }
        ui.min_rect().bottom()
    }

    fn card_types(&self, slot: &SlotId) -> bool {
        *slot == SlotId::Agents && self.by_keyboard
    }

    fn card_moved(&mut self, slot: &SlotId, open: bool, host: &mut Host) {
        self.card_open = open.then(|| slot.clone());
        if *slot == SlotId::Agents {
            self.followed = None;
            if open {
                self.view.arrived = None;
            } else {
                self.by_keyboard = false;
            }
        } else if open {
            self.view.inbox_arrived = None;
            if let Some(inbox) = &self.inbox {
                inbox.seen();
            }
        }
        if open {
            host.changed(); // the pulse stops
        }
    }

    fn popup(&self) -> Option<Popup> {
        let shown = self.view.on_rail && !self.view.popup.is_empty();
        shown.then_some(Popup { at: Spot::Slot(SlotId::Agents), width: 272.0 })
    }

    fn draw_popup(&mut self, ui: &mut Ui, host: &mut Host) -> f32 {
        let now = SystemTime::now();
        // Codex may write its question a moment after it starts to wait: looked for again 2 seconds later
        let again = self.read_asks(now);
        ui.ctx().request_repaint_after(if again { Duration::from_millis(2100) } else { COUNTS_UP });
        let ask = draw::popup(ui, &self.view.popup, &self.view.lines, now, &self.icons, host.palette);
        self.answer(ask, host);
        ui.min_rect().bottom()
    }

    fn panes(&self) -> &'static [Pane] {
        &[Pane::Agents]
    }

    fn pane(&mut self, _: Pane, ui: &mut Ui, dock: &mut Dock, host: &mut Host) {
        self.draw_pane(ui, dock, host);
    }

    fn alert_open(&self) -> bool {
        self.view.alert.is_some()
    }

    fn alert(&mut self, ui: &mut Ui, host: &mut Host) {
        let Some(alert) = &self.view.alert else { return };
        ui.ctx().request_repaint_after(COUNTS_UP);
        let rows = Rows {
            now: SystemTime::now(),
            contexts: &HashMap::new(),
            selected: None,
            follow: false,
            clears: false,
            icons: &self.icons,
            palette: host.palette,
        };
        let ask = rows.alert(ui, &alert.rows, &alert.finished, alert.after.and_then(AgentHold::after));
        self.answer(ask, host);
    }

    fn alert_dismissed(&mut self, _: &mut Host) {
        self.alert.dismiss();
        self.view.alert = None;
    }

    fn shortcuts(&self) -> Vec<Shortcut> {
        if self.view.on_rail && !self.preview { vec![SHORTCUT] } else { Vec::new() }
    }

    fn shortcut(&mut self, _: &str, down: bool, host: &mut Host) {
        if !down {
            return;
        }
        if self.card_open == Some(SlotId::Agents) {
            host.close_card();
        } else {
            self.by_keyboard = true;
            self.selection = CardSelection::default();
            host.open_card(SlotId::Agents);
        }
    }

    fn tick(&mut self, host: &mut Host) -> Option<Duration> {
        let before = self.view.clone();
        self.settle(&host.prefs);
        let simulated = match host.prefs.get("agents", "simulatedAgents") {
            Json::String(text) => Some(text.clone()),
            _ => self.preview.then(|| PREVIEW_AGENTS.to_owned()),
        };
        if self.looked.is_none() {
            self.looked = Some(Instant::now());
            self.view.rex_found = self.preview || rex::executable().is_some();
            if let Some(inbox) = &self.inbox {
                inbox.find();
            }
        }
        self.view.rex_found |= simulated.is_some();
        self.shared.found.store(self.view.rex_found, Ordering::Relaxed);
        self.view.on_rail = host.rings && self.view.settings.on_rail(self.view.rex_found);
        let rex = &self.shared.rex;
        rex.simulate(simulated);
        rex.want(self.view.on_rail, "rail");
        self.agents = if self.view.on_rail { rex.agents() } else { Vec::new() };
        if let Some(inbox) = &self.inbox {
            self.view.inbox_found = inbox.found();
            inbox.want(host.rings && self.view.inbox_on);
            self.view.inbox = inbox.board();
            if self.card_open == Some(SlotId::Inbox) {
                inbox.seen();
            }
            self.view.inbox_arrived = inbox.arrived();
        } else if self.preview {
            self.view.inbox_found = true;
            self.view.inbox.get_or_insert_with(|| InboxBoard::sample(SystemTime::now(), true));
        }
        // Once a slot disappears the shell can no longer route its close to us.
        if self.card_open == Some(SlotId::Agents) && !self.view.on_rail {
            self.card_moved(&SlotId::Agents, false, host);
        } else if self.card_open == Some(SlotId::Inbox) && !(self.view.inbox_on && self.view.inbox_found) {
            self.card_moved(&SlotId::Inbox, false, host);
        }
        self.take_results();
        // never from a test, which would sound on the machine that runs it
        if self.update(SystemTime::now(), host) && !cfg!(test) {
            crate::platform::beep();
        }
        if self.view != before {
            host.changed();
        }
        if self.view.board.needs_you() > 0 {
            Some(Duration::from_secs(5))
        } else {
            self.view.board.just_finished().then_some(Duration::from_secs(30))
        }
    }

    fn quit(&mut self) {
        self.shared.rex.want(false, "rail");
        if let Some(inbox) = &self.inbox {
            inbox.want(false);
        }
    }
}

#[cfg(test)]
mod tests;
