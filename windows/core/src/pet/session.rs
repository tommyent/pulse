//! The pet's session: one Codex conversation carrying typed turns, live voice, helpers and their reports. Ported from
//! `CodexPetSession` in `CodexChat.swift`.
//!
//! It does no work of its own: the server's lines, the voice host's events, the clock and the person's actions come in,
//! and what to do comes out as `Do`s (`drain`). So its tests replay a whole call without a process or a wait.

use super::approvals::{Approval, Approvals, Decision, Out};
use super::talk::{self, Message, Role};
use crate::json::{Json, obj};
use crate::time::try_from_unix;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

#[cfg(test)]
mod tests;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// For reads an open can do without: they never stall it.
const OPTIONAL_TIMEOUT: Duration = Duration::from_secs(3);
const IDLE_STOP: Duration = Duration::from_secs(5 * 60);
const QUIET: Duration = Duration::from_secs(2);

/// The one status line that is news, not a problem: shown without the error colour.
pub const RECONNECT_NOTE: &str = "Codex app-server stopped. Your next message reconnects to this conversation.";
/// The card offers Windows' microphone settings beside it.
pub const MICROPHONE_BLOCKED: &str = "Pulse can't use the microphone. Turn on microphone access for desktop apps in Settings → Privacy & security → Microphone, then start the call again.";

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    NotInstalled,
    NotRunning,
    /// Codex's own refusal.
    Remote(String),
    Transport,
    Timeout(&'static str),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::NotInstalled => f.write_str("Codex CLI not found (install codex, then sign in)"),
            Failure::NotRunning => f.write_str("Codex app-server is not running"),
            Failure::Remote(message) => f.write_str(message),
            Failure::Transport => f.write_str("Codex app-server connection closed"),
            Failure::Timeout(method) => write!(f, "Codex did not answer {method} in time"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceState {
    Off,
    Connecting,
    Live,
    Speaking,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    /// The microphone went live.
    Start,
    /// A call that was live ended.
    End,
    /// Codex asks for permission during a call.
    Attention,
}

/// What the session wants done, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// Start the app-server, then call `server_up` or `server_failed`.
    StartServer,
    StopServer,
    /// One frame for the server.
    Write(Json),
    /// `saved()` changed.
    Save,
    Cue(Cue),
    /// Start the voice host for this call and answer with `voice_offer`.
    VoiceOffer {
        call: u64,
        muted: bool,
    },
    VoiceAnswer {
        call: u64,
        sdp: String,
    },
    VoiceMuted(bool),
    VoiceClose,
}

/// What outlives Pulse: `pet.json`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Saved {
    pub thread: Option<String>,
    pub work_model: Option<String>,
    pub work_effort: Option<String>,
    /// A saved conversation and its own work effort, when no work choice was made.
    pub thread_work: Option<(String, String)>,
    /// Digests of what "Always allow" covers.
    pub remembered: Vec<String>,
}

impl Saved {
    pub fn from_json(json: &Json) -> Saved {
        let text = |j: &Json| j.as_str().map(str::to_owned);
        let work = json.get("threadWork");
        Saved {
            thread: text(json.get("thread")),
            work_model: text(json.get("workModel")),
            work_effort: text(json.get("workEffort")),
            thread_work: text(work.get("thread")).zip(text(work.get("effort"))),
            remembered: json.get("rememberedApprovals").items().iter().filter_map(text).collect(),
        }
    }

    pub fn to_json(&self) -> Json {
        let work = self
            .thread_work
            .as_ref()
            .map(|(thread, effort)| obj([("thread", thread.as_str().into()), ("effort", effort.as_str().into())]));
        obj([
            ("thread", self.thread.clone().into()),
            ("workModel", self.work_model.clone().into()),
            ("workEffort", self.work_effort.clone().into()),
            ("threadWork", work.into()),
            ("rememberedApprovals", Json::Array(self.remembered.iter().map(|k| k.as_str().into()).collect())),
        ])
    }
}

/// A model Codex offers for the work (`model/list`). The voice that talks is a separate model; choosing here never
/// changes it.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkModel {
    pub id: String,
    pub name: String,
    /// Lowest first, as Codex lists them.
    pub efforts: Vec<String>,
    helpers: bool,
    default_effort: Option<String>,
    hidden: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    id: String,
    pub label: String,
    pub done: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Server {
    Down,
    Starting,
    Ready,
}

/// What a reply is for.
enum Then {
    Initialize,
    Models {
        found: Vec<WorkModel>,
        defaults: Vec<String>,
    },
    /// A step of the open with this number; a reply for an older open is dropped.
    Open(u64),
    Typed(Typed),
    Report(ReportJob),
    Interrupt {
        turn: String,
        epoch: u64,
    },
    /// The interrupt that ends a stopped send or report: the next one waits for it.
    JobOver,
    StopHelper {
        thread: String,
        turn: String,
    },
    Choose {
        model: String,
        effort: String,
        epoch: u64,
    },
    Earlier {
        cursor: String,
        epoch: u64,
    },
    CallStart {
        attempt: u64,
        away: Vec<String>,
    },
    CallStop {
        epoch: u64,
    },
    Ignore,
}

struct Typed {
    text: String,
    bubble: u64,
    stop: u64,
    epoch: u64,
    send: u64,
}

struct ReportJob {
    seq: u64,
    input: String,
    jobs: Vec<String>,
    stop: u64,
    epoch: u64,
    /// Set for a catch-up, which more things end than a report.
    barrier: Option<u64>,
}

enum Job {
    Typed(Typed),
    Report(ReportJob),
}

/// Who waits for the conversation to be open.
enum Waiter {
    Card,
    Typed(Typed),
    Choose { model: String, effort: String },
    Earlier(String),
    Voice(u64),
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Server,
    Models,
    Settings,
    Start,
    Resume,
    Split,
}

/// A conversation being opened, shared by text, voice and the card.
struct Opening {
    number: u64,
    step: Step,
    waiters: Vec<Waiter>,
    /// The conversation to continue; `None` starts one.
    id: Option<String>,
    reconnecting: bool,
    model: Option<String>,
    work: Option<String>,
    /// Codex's default, named explicitly for a new conversation.
    named: Option<String>,
    opened: Opened,
}

#[derive(Default)]
struct Opened {
    id: String,
    history: Vec<Message>,
    earlier: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    folder: Option<String>,
    started: Option<SystemTime>,
    helper_effort: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum Timer {
    Reply(u64),
    Watch,
    NextJob,
    CatchUp,
    Report,
    CallRetry(u64),
    LastCallClosing(u64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum HelperState {
    Running,
    Finished,
    Reporting,
    Reported,
}

/// A Codex sub-agent the pet started. Its own turns are its jobs and each turn's end its outcome. A finished helper
/// doesn't wake the pet, so Pulse asks the pet to report it, once the pet is free.
struct Helper {
    path: String,
    spawn_turn: String,
    epoch: u64,
    /// The call that asked for it; `None` when typed or never proven: shown, not spoken.
    owner: Option<u64>,
    /// A voice request not yet tied to its words: the call live when it started.
    owner_call: Option<u64>,
    /// Set for a helper's own helper, which Pulse stops on sight.
    parent: Option<String>,
    current_turn: Option<String>,
    /// Turns already ended or replaced, so each reports at most once.
    completed_turns: HashSet<String>,
    outcome: Option<(String, Option<String>)>,
    state: HelperState,
    failed_reports: u32,
    stopping: bool,
}

impl Helper {
    fn name(&self) -> &str {
        self.path.split('/').rfind(|p| !p.is_empty()).unwrap_or(&self.path)
    }

    fn is_working(&self) -> bool {
        self.outcome.is_none() || self.current_turn.is_some()
    }
}

struct Report {
    seq: u64,
    jobs: Vec<String>,
    owner: Option<u64>,
    epoch: u64,
    speak: bool,
    sent: bool,
    turn: Option<String>,
    superseded: bool,
    stopped: bool,
    /// A catch-up's requests; empty for a helper report.
    asks: Vec<u64>,
}

/// A voice request whose answer hasn't reached the voice.
#[derive(Clone)]
struct VoiceAsk {
    input: u64,
    turn: String,
    words: String,
    delegation: String,
}

struct Delegation {
    turn: String,
    words: String,
    text: String,
    order: u64,
    input: Option<u64>,
    answered: bool,
}

struct HeldItem {
    text: String,
    item: String,
    turn: String,
    completed: bool,
    phase: Option<String>,
    asks: bool,
}

pub struct Session {
    /// The host can sleep between ticks. Stand-in sessions advance only by explicit ticks.
    pub(super) began: Option<Instant>,
    now: Duration,
    out: Vec<Do>,
    timers: Vec<(Duration, Timer)>,
    version: String,
    home: PathBuf,
    microphone_allowed: Box<dyn Fn() -> bool + Send>,
    saved: Saved,

    server: Server,
    next_id: u64,
    pending: BTreeMap<u64, (&'static str, Then)>,
    approvals: Approvals,
    prompt: u64,
    hidden: bool,
    card_open: bool,
    idle_since: Option<Duration>,

    messages: Vec<Message>,
    next_message: u64,
    activity: Vec<Activity>,
    thinking: bool,
    status: Option<String>,
    waiting_on_you: bool,
    /// Unsent text survives closing the card.
    pub draft: String,

    model: Option<String>,
    effort: Option<String>,
    folder: Option<String>,
    conversation_started: Option<SystemTime>,
    hint_effort: Option<String>,
    work_models: Vec<WorkModel>,
    catalog: Vec<WorkModel>,
    catalog_default: Option<String>,
    loading_models: bool,
    choosing_work: bool,
    switch_error: Option<String>,

    thread: Option<String>,
    resume_id: Option<String>,
    opening: Option<Opening>,
    openings: u64,
    /// A new conversation with no turn yet isn't on disk, so no new server could reopen it.
    unwritten: bool,
    recovery_message: Option<String>,
    earlier_cursor: Option<String>,

    turn: Option<String>,
    interrupted_turn: Option<String>,
    queue: VecDeque<Job>,
    job_running: bool,
    /// Bumped by Stop: a send that began before it never starts its turn.
    stops: u64,
    sends: u64,
    /// Bumped by New conversation: the old one's work stands down.
    epoch: u64,
    retrying: bool,
    completed_turns: HashSet<String>,

    voice: VoiceState,
    muted: bool,
    /// Bumped by each start and end, so an ended call's late events reach nobody.
    attempt: u64,
    offer: Option<String>,
    voice_may_retry: bool,
    realtime_active: bool,
    /// This call sent `thread/realtime/start`.
    realtime_requested: bool,
    /// Each stop Codex accepts is answered by one close; the next call starts only once those arrived.
    closes_expected: u32,

    voice_turns: HashSet<String>,
    flush_turns: HashSet<String>,
    call_number: u64,
    /// The place in line of the newest input: an utterance with words, or typing.
    input_number: u64,
    inputs_seen: u64,
    /// A turn → the call and input it answers, and the delegation that says so.
    asked_at: HashMap<String, (u64, u64, String)>,
    voice_inputs: HashMap<String, u64>,
    /// A turn → its result's text key, and whether it asks something.
    voice_results: HashMap<String, (String, bool)>,
    spoken_turns: HashSet<String>,
    agent_text: HashMap<String, String>,
    away_results: Vec<String>,
    away_seen: HashSet<String>,

    delegations: HashMap<String, Delegation>,
    delegation_order: u64,
    heard: BTreeMap<u64, String>,
    paired_by: HashMap<u64, String>,
    repeat_of: HashMap<u64, String>,
    answered_inputs: HashSet<u64>,
    assembling: HashSet<String>,
    heard_out: HashSet<String>,
    voice_asks: Vec<VoiceAsk>,
    answered: Vec<String>,
    settled_voice_turns: HashSet<String>,
    catch_up_turns: HashSet<String>,
    catch_up_tried_at: Option<u64>,
    /// Bumped by everything that ends this call's catch-ups.
    barriers: u64,
    /// A delegation → the barrier count at its first sight; a replay keeps it.
    delegated_in: HashMap<String, u64>,

    helpers: BTreeMap<String, Helper>,
    /// A few events that beat their helper's registration.
    unclaimed: HashMap<String, Vec<(String, Json)>>,
    report: Option<Report>,
    report_seq: u64,
    report_turns: HashSet<String>,
    early_report_end: Option<Json>,
    held_items: Vec<HeldItem>,
    cancelled_reports: HashSet<String>,
    reports_held: bool,
    /// A turn → the call whose voice first asked into it: a helper's only possible owner.
    first_asked: HashMap<String, u64>,
    /// Turns typed input was accepted into: their later helpers are chat only.
    typed_into: HashSet<String>,
    typed_pending: u32,
    stopped_turns: HashSet<String>,
    /// Previous conversations' threads → their epoch, for their late helpers.
    retired_roots: HashMap<String, u64>,
}

fn str_of(json: &Json) -> Option<String> {
    json.as_str().map(str::to_owned)
}

/// A settings read Pulse can rely on: each field a string, or unset. Anything else, like a failed read, leaves the
/// settings unknown rather than unset, so no default stands in for them.
fn decoded(read: &Json, fields: [&str; 2]) -> Option<[Option<String>; 2]> {
    read.members()?;
    let fields = fields.map(|f| read.get(f));
    fields.iter().all(|v| matches!(v, Json::Null | Json::String(_))).then(|| fields.map(str_of))
}

/// How every Pulse conversation opens.
fn thread_params(cwd: &str) -> Json {
    obj([
        ("cwd", cwd.into()),
        ("approvalPolicy", "on-request".into()),
        ("approvalsReviewer", "auto_review".into()),
        ("sandbox", "workspace-write".into()),
    ])
}

fn text_input(text: &str) -> Json {
    Json::Array(vec![obj([("type", "text".into()), ("text", text.into()), ("text_elements", Json::Array(vec![]))])])
}

fn activity_label(kind: &str, item: &Json) -> Option<String> {
    Some(match kind {
        "commandExecution" => {
            let command: String = item.get("command").as_str().unwrap_or("command").chars().take(40).collect();
            format!("Running: {command}")
        }
        "fileChange" => "Editing files".into(),
        "mcpToolCall" => format!("Tool: {}", item.get("tool").as_str().unwrap_or("call")),
        "webSearch" => "Searching the web".into(),
        "reasoning" => "Thinking".into(),
        _ => return None,
    })
}

impl Session {
    /// `home` is the pet's folder; `microphone_allowed` says whether Windows lets desktop apps use the microphone.
    pub fn new(
        saved: Saved,
        home: PathBuf,
        version: &str,
        microphone_allowed: impl Fn() -> bool + Send + 'static,
    ) -> Session {
        Session {
            began: None,
            now: Duration::ZERO,
            out: Vec::new(),
            timers: Vec::new(),
            version: version.to_owned(),
            home,
            microphone_allowed: Box::new(microphone_allowed),
            approvals: Approvals::new(saved.remembered.iter().cloned()),
            saved,
            server: Server::Down,
            next_id: 1,
            pending: BTreeMap::new(),
            prompt: 0,
            hidden: false,
            card_open: true,
            idle_since: None,
            messages: Vec::new(),
            next_message: 1,
            activity: Vec::new(),
            thinking: false,
            status: None,
            waiting_on_you: false,
            draft: String::new(),
            model: None,
            effort: None,
            folder: None,
            conversation_started: None,
            hint_effort: None,
            work_models: Vec::new(),
            catalog: Vec::new(),
            catalog_default: None,
            loading_models: false,
            choosing_work: false,
            switch_error: None,
            thread: None,
            resume_id: None,
            opening: None,
            openings: 0,
            unwritten: false,
            recovery_message: None,
            earlier_cursor: None,
            turn: None,
            interrupted_turn: None,
            queue: VecDeque::new(),
            job_running: false,
            stops: 0,
            sends: 0,
            epoch: 0,
            retrying: false,
            completed_turns: HashSet::new(),
            voice: VoiceState::Off,
            muted: false,
            attempt: 0,
            offer: None,
            voice_may_retry: true,
            realtime_active: false,
            realtime_requested: false,
            closes_expected: 0,
            voice_turns: HashSet::new(),
            flush_turns: HashSet::new(),
            call_number: 0,
            input_number: 0,
            inputs_seen: 0,
            asked_at: HashMap::new(),
            voice_inputs: HashMap::new(),
            voice_results: HashMap::new(),
            spoken_turns: HashSet::new(),
            agent_text: HashMap::new(),
            away_results: Vec::new(),
            away_seen: HashSet::new(),
            delegations: HashMap::new(),
            delegation_order: 0,
            heard: BTreeMap::new(),
            paired_by: HashMap::new(),
            repeat_of: HashMap::new(),
            answered_inputs: HashSet::new(),
            assembling: HashSet::new(),
            heard_out: HashSet::new(),
            voice_asks: Vec::new(),
            answered: Vec::new(),
            settled_voice_turns: HashSet::new(),
            catch_up_turns: HashSet::new(),
            catch_up_tried_at: None,
            barriers: 0,
            delegated_in: HashMap::new(),
            helpers: BTreeMap::new(),
            unclaimed: HashMap::new(),
            report: None,
            report_seq: 0,
            report_turns: HashSet::new(),
            early_report_end: None,
            held_items: Vec::new(),
            cancelled_reports: HashSet::new(),
            reports_held: false,
            first_asked: HashMap::new(),
            typed_into: HashSet::new(),
            typed_pending: 0,
            stopped_turns: HashSet::new(),
            retired_roots: HashMap::new(),
        }
    }

    // What the card and the ring show.

    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    pub fn activity(&self) -> &[Activity] {
        &self.activity
    }

    pub fn thinking(&self) -> bool {
        self.thinking
    }

    /// The connection or error line under the field.
    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    /// Codex is paused on an approval or a question.
    pub fn waiting_on_you(&self) -> bool {
        self.waiting_on_you
    }

    pub fn voice(&self) -> VoiceState {
        self.voice
    }

    pub fn muted(&self) -> bool {
        self.muted
    }

    fn on_call(&self) -> bool {
        matches!(self.voice, VoiceState::Live | VoiceState::Speaking)
    }

    pub fn is_recording(&self) -> bool {
        self.on_call() && !self.muted
    }

    pub fn microphone_paused(&self) -> bool {
        self.on_call() && self.muted
    }

    pub fn helpers_working(&self) -> usize {
        self.helpers.values().filter(|h| h.epoch == self.epoch && h.parent.is_none() && h.is_working()).count()
    }

    pub fn can_load_earlier(&self) -> bool {
        self.earlier_cursor.is_some()
    }

    pub fn folder(&self) -> Option<&str> {
        self.folder.as_deref()
    }

    pub fn link_target(&self, link: &str, user_home: &str) -> Option<super::links::Link> {
        super::links::target(link, self.home.to_str().unwrap_or_default(), user_home)
    }

    pub fn conversation_started(&self) -> Option<SystemTime> {
        self.conversation_started
    }

    /// The models offered in the menu.
    pub fn work_models(&self) -> &[WorkModel] {
        &self.work_models
    }

    /// One switch at a time; the menu waits for it.
    pub fn choosing_work(&self) -> bool {
        self.choosing_work
    }

    /// The header's model: the open conversation's, else the saved choice.
    pub fn shown_model(&self) -> Option<&str> {
        self.model.as_deref().or(self.saved.work_model.as_deref())
    }

    pub fn shown_effort(&self) -> Option<&str> {
        if self.model.is_some() { self.effort.as_deref() } else { self.saved.work_effort.as_deref() }
    }

    /// The helpers' effort when it isn't the pet's own: the one this conversation's rule names since it opened. A newer
    /// pick applies from the next open.
    pub fn helper_effort(&self) -> Option<&str> {
        self.hint_effort.as_deref().filter(|h| Some(*h) != self.shown_effort() && self.has_helpers(self.shown_model()))
    }

    pub fn pending_helper_effort(&self) -> Option<&str> {
        self.model.as_ref()?;
        let pick = self.saved.work_effort.as_deref()?;
        (Some(pick) != self.hint_effort.as_deref() && self.has_helpers(self.shown_model())).then_some(pick)
    }

    /// Before a conversation opens: the pet's and the helpers' efforts the next one gets from the person's pick. A
    /// preview, never applied state.
    pub fn next_split(&self) -> Option<(String, String)> {
        let pick = self.saved.work_effort.clone().filter(|_| self.model.is_none())?;
        let talk = self.talk_effort(self.saved.work_model.as_deref(), Some(&pick))?;
        (talk != pick).then_some((talk, pick))
    }

    /// A model the person picked that this conversation can't switch to until it next opens.
    pub fn pending_model(&self) -> Option<&str> {
        self.saved.work_model.as_deref().filter(|pick| self.model.as_deref().is_some_and(|m| m != *pick))
    }

    /// The menu's checkmark: what the person picked.
    pub fn chosen_effort(&self) -> Option<&str> {
        self.saved.work_effort.as_deref().or(self.helper_effort()).or(self.shown_effort())
    }

    fn has_helpers(&self, model: Option<&str>) -> bool {
        self.catalog.iter().any(|m| Some(m.id.as_str()) == model && m.helpers)
    }

    /// Typing joins the pet's own running turn (Codex steers it in). A turn the voice or a report started stays theirs,
    /// so Send waits for it to end; the field stays editable meanwhile.
    pub fn can_send(&self) -> bool {
        // A report Codex hasn't answered may already have started, or even ended, under an ID not yet known as a
        // report's.
        if self.unanswered_report() {
            return false;
        }
        match &self.turn {
            Some(turn) if self.thinking => !self.voice_turns.contains(turn) && !self.report_turns.contains(turn),
            _ => true,
        }
    }

    fn unanswered_report(&self) -> bool {
        self.report.as_ref().is_some_and(|r| r.sent && r.turn.is_none())
    }

    /// The request to show, if any. The dialog closes when it changes or goes away.
    pub fn prompt(&self) -> Option<&Approval> {
        self.approvals.active()
    }

    pub fn saved(&self) -> &Saved {
        &self.saved
    }

    // The clock.

    /// What to do since the last call, in order.
    pub fn drain(&mut self) -> Vec<Do> {
        std::mem::take(&mut self.out)
    }

    /// When `tick` is next needed, on the clock `tick` is given.
    pub fn next_deadline(&self) -> Option<Duration> {
        self.timers.iter().map(|t| t.0).min()
    }

    /// Moves the clock, which only goes forward, and runs what is due.
    pub fn tick(&mut self, now: Duration) {
        self.now = self.now.max(now);
        while let Some(next) =
            (0..self.timers.len()).filter(|i| self.timers[*i].0 <= self.now).min_by_key(|i| self.timers[*i].0)
        {
            match self.timers.remove(next).1 {
                Timer::Reply(id) => {
                    if let Some(method) = self.pending.get(&id).map(|p| p.0) {
                        self.reply(id, Err(Failure::Timeout(method)));
                    }
                }
                Timer::Watch => self.watch(),
                Timer::NextJob => self.next_job(),
                Timer::CatchUp => self.report_if_idle(true),
                Timer::Report => self.report_if_idle(false),
                Timer::CallRetry(attempt) if attempt == self.attempt => self.begin_voice(false),
                Timer::LastCallClosing(attempt) if attempt == self.attempt && self.offer.is_some() => {
                    self.call_failed("The last call is still closing. Try again in a moment.".into());
                }
                Timer::CallRetry(_) | Timer::LastCallClosing(_) => {}
            }
        }
    }

    pub(super) fn elapsed(&self) -> Duration {
        self.began.map_or(self.now, |start| start.elapsed().max(self.now))
    }

    fn after(&mut self, wait: Duration, timer: Timer) {
        self.timers.retain(|t| t.1 != timer);
        self.timers.push((self.elapsed() + wait, timer));
    }

    // The server's life.

    /// Hidden, the pet starts nothing: the call ends, and work already running finishes (the report of its helpers
    /// included, or their results would be lost); then Codex's app-server stops. The next open reconnects.
    pub fn set_hidden(&mut self, hidden: bool) {
        if hidden == self.hidden {
            return;
        }
        self.hidden = hidden;
        if hidden {
            self.stop_voice();
        }
        self.start_watch();
    }

    /// With the card closed, an idle app-server (and the MCP servers Codex runs under it) stops once nothing has been
    /// left to finish for five minutes.
    pub fn set_card_open(&mut self, open: bool) {
        if open != self.card_open {
            self.card_open = open;
            self.start_watch();
        }
    }

    fn start_watch(&mut self) {
        self.idle_since = None;
        self.timers.retain(|t| t.1 != Timer::Watch);
        self.watch();
    }

    // shortcut: a poll while a server runs (2 s hidden, 10 s closed), since work ends on many paths; one completion
    // hook per path if the poll ever matters
    fn watch(&mut self) {
        if !self.hidden && self.card_open {
            return;
        }
        let now = self.elapsed();
        if self.hidden {
            self.stop_if_drained();
        } else if !self.drained() || self.unwritten {
            self.idle_since = None;
        } else if now.saturating_sub(*self.idle_since.get_or_insert(now)) >= IDLE_STOP {
            self.stop_if_drained();
        }
        if self.server != Server::Down {
            self.after(Duration::from_secs(if self.hidden { 2 } else { 10 }), Timer::Watch);
        }
    }

    /// A ready server with nothing left to finish. A helper's result held after Stop waits for the person's return.
    fn drained(&self) -> bool {
        self.server == Server::Ready
            && !self.thinking
            && self.turn.is_none()
            && !self.job_running
            && self.queue.is_empty()
            && self.report.is_none()
            && self.voice == VoiceState::Off
            && self.opening.is_none()
            && !self.loading_models
            && self.helpers.values().all(|h| {
                h.epoch != self.epoch || h.parent.is_some() || (!h.is_working() && h.state == HelperState::Reported)
            })
    }

    fn stop_if_drained(&mut self) {
        if self.drained() {
            self.out.push(Do::StopServer);
            self.server_lost(true); // not news for the status line
        }
    }

    fn want_server(&mut self) {
        if self.server == Server::Down {
            self.server = Server::Starting;
            self.out.push(Do::StartServer);
            if self.hidden || !self.card_open {
                self.after(Duration::from_secs(2), Timer::Watch);
            }
        }
    }

    /// The process runs and its pipes are open.
    pub fn server_up(&mut self) {
        if self.server != Server::Starting {
            return;
        }
        let client =
            obj([("name", "pulse".into()), ("title", "Pulse".into()), ("version", self.version.as_str().into())]);
        let params = obj([("clientInfo", client), ("capabilities", obj([("experimentalApi", true.into())]))]);
        self.request("initialize", params, Then::Initialize);
    }

    /// The process couldn't be started.
    pub fn server_failed(&mut self, why: Failure) {
        self.server = Server::Down;
        self.pending.clear();
        self.models_loaded(None);
        self.open_failed(why);
    }

    /// The process ended, or its pipe did.
    pub fn server_closed(&mut self) {
        match self.server {
            Server::Ready => self.server_lost(false),
            Server::Starting => self.server_failed(Failure::Transport),
            Server::Down => {}
        }
    }

    fn server_lost(&mut self, quiet: bool) {
        self.server = Server::Down;
        self.approvals.drop_all();
        self.cancel_voice_work();
        self.catalog.clear(); // the next server's is read again; the menu keeps showing this one until then
        self.catalog_default = None;
        self.realtime_active = false;
        self.realtime_requested = false;
        self.closes_expected = 0;
        self.finish_live();
        self.turn = None;
        self.interrupted_turn = None;
        self.thinking = false;
        self.waiting_on_you = false;
        if self.voice != VoiceState::Off {
            self.set_voice(VoiceState::Off);
            self.out.push(Do::VoiceClose);
        }
        self.resume_id = self.thread.take().or(self.resume_id.take()); // the next message reconnects to it
        let lost = self.helpers_working();
        self.helpers.clear();
        self.unclaimed.clear();
        self.report = None;
        self.report_turns.clear();
        self.early_report_end = None;
        self.held_items.clear();
        self.cancelled_reports.clear();
        self.retired_roots.clear();
        self.forget_asks();
        if lost > 0 {
            let which = if lost == 1 { "a helper".into() } else { format!("{lost} helpers") };
            self.note(format!(
                "Pulse lost track of {which} when Codex's app-server stopped; that work may be unfinished."
            ));
        }
        if !quiet {
            self.status = Some(RECONNECT_NOTE.into());
            self.recovery_message = self.status.clone();
        }
        let waiting = std::mem::take(&mut self.pending);
        self.models_loaded(None);
        self.open_failed(Failure::Transport);
        for (_, then) in waiting.into_values() {
            self.answered_with(then, Err(Failure::Transport));
        }
    }

    // Requests, replies and the server's own messages.

    fn request(&mut self, method: &'static str, params: Json, then: Then) {
        self.request_within(REQUEST_TIMEOUT, method, params, then);
    }

    /// The timeout bounds the acknowledgement only; a turn's work arrives later as notifications.
    fn request_within(&mut self, timeout: Duration, method: &'static str, params: Json, then: Then) {
        let id = self.next_id;
        self.next_id += 1;
        self.out.push(Do::Write(obj([
            ("jsonrpc", "2.0".into()),
            ("id", (id as f64).into()),
            ("method", method.into()),
            ("params", params),
        ])));
        if !matches!(then, Then::Ignore) {
            self.pending.insert(id, (method, then));
            self.after(timeout, Timer::Reply(id));
        }
    }

    /// One line from the server.
    pub fn line(&mut self, text: &str) {
        let Ok(message) = Json::parse(text) else { return };
        let (id, params) = (message.get("id"), message.get("params"));
        let Some(method) = message.get("method").as_str() else {
            if let Some(id) = id.as_f64() {
                let error = message.get("error");
                let result = if error.members().is_some() {
                    Err(Failure::Remote(error.get("message").as_str().unwrap_or("Codex error").to_owned()))
                } else {
                    Ok(message.get("result").clone())
                };
                self.reply(id as u64, result);
            }
            return;
        };
        if id.is_null() {
            let outs = self.approvals.observe(method, params);
            self.approvals_said(outs);
            self.handle(method, params);
            return;
        }
        let (thread, helpers) = (&self.thread, &self.helpers);
        let outs = self.approvals.receive(id.clone(), method, params, |asking| {
            // "a helper" until its name is known; `None` for the pet's own conversation.
            (thread.as_deref() != Some(asking)).then(|| helpers.get(asking).map_or("a helper", Helper::name).to_owned())
        });
        self.approvals_said(outs);
    }

    fn approvals_said(&mut self, outs: Vec<Out>) {
        for out in outs {
            match out {
                Out::Reply { id, result } => {
                    self.out.push(Do::Write(obj([("jsonrpc", "2.0".into()), ("id", id), ("result", result)])));
                }
                Out::Refuse { id, message } => {
                    let error = obj([("code", (-32000.0).into()), ("message", message.into())]);
                    self.out.push(Do::Write(obj([("jsonrpc", "2.0".into()), ("id", id), ("error", error)])));
                }
                Out::Note(text) => self.note(text),
                Out::Save => {
                    self.saved.remembered = self.approvals.remembered().iter().cloned().collect();
                    self.out.push(Do::Save);
                }
            }
        }
        let Some(open) = self.approvals.active().filter(|a| a.serial != self.prompt) else { return };
        self.prompt = open.serial;
        // Mid-call, a prompt is a window the person may not be looking at: a sound, and the voice says so. Answering
        // stays a click in that window; nothing said in the call answers it.
        let what = if open.questions.is_empty() { "is asking for your OK" } else { "has a question for you" };
        if self.on_call() && self.realtime_requested && self.thread.is_some() {
            self.out.push(Do::Cue(Cue::Attention));
            self.append_speech(format!("Codex {what} in a window on your screen."));
        }
    }

    /// Never retried: it could speak twice.
    fn append_speech(&mut self, text: String) {
        let params = obj([("threadId", self.thread.clone().into()), ("text", text.into())]);
        self.request("thread/realtime/appendSpeech", params, Then::Ignore);
    }

    /// The person's answer to the prompt with this serial.
    pub fn decide(&mut self, serial: u64, decision: Decision) {
        let outs = self.approvals.decide(serial, decision);
        self.approvals_said(outs);
    }

    pub fn answer(&mut self, serial: u64, picks: &[(String, String)]) {
        let outs = self.approvals.answer(serial, picks);
        self.approvals_said(outs);
    }

    pub fn reset_remembered(&mut self) {
        let outs = self.approvals.reset_remembered();
        self.approvals_said(outs);
    }

    fn reply(&mut self, id: u64, result: Result<Json, Failure>) {
        if let Some((_, then)) = self.pending.remove(&id) {
            self.timers.retain(|t| t.1 != Timer::Reply(id));
            self.answered_with(then, result);
        }
    }

    fn answered_with(&mut self, then: Then, result: Result<Json, Failure>) {
        match then {
            Then::Ignore => {}
            Then::Initialize => match result {
                Ok(_) => {
                    self.out.push(Do::Write(obj([
                        ("jsonrpc", "2.0".into()),
                        ("method", "initialized".into()),
                        ("params", obj([])),
                    ])));
                    self.server = Server::Ready;
                    if self.loading_models {
                        self.ask_models(Vec::new(), Vec::new(), None);
                    }
                    self.open_step(Step::Server);
                }
                Err(why) => {
                    self.out.push(Do::StopServer);
                    self.server_failed(why);
                }
            },
            Then::Models { mut found, mut defaults } => {
                let Ok(page) = result else { return self.models_loaded(None) };
                for m in page.get("data").items() {
                    let Some(id) = str_of(m.get("model")) else { continue };
                    if m.get("isDefault").as_bool() == Some(true) {
                        defaults.push(id.clone());
                    }
                    let efforts = m.get("supportedReasoningEfforts").items();
                    found.push(WorkModel {
                        name: str_of(m.get("displayName")).unwrap_or_else(|| id.clone()),
                        efforts: efforts.iter().filter_map(|e| str_of(e.get("reasoningEffort"))).collect(),
                        helpers: m.get("multiAgentVersion").as_str() == Some("v2"),
                        default_effort: str_of(m.get("defaultReasoningEffort")),
                        hidden: m.get("hidden").as_bool() == Some(true),
                        id,
                    });
                }
                match str_of(page.get("nextCursor")) {
                    Some(cursor) => self.ask_models(found, defaults, Some(cursor)),
                    None => self.models_loaded(Some((found, defaults))),
                }
            }
            Then::Open(number) => {
                if self.opening.as_ref().is_some_and(|o| o.number == number) {
                    self.open_answered(result);
                }
            }
            Then::Typed(job) => self.typed_answered(job, result),
            Then::Report(job) => self.report_answered(job, result),
            Then::JobOver => self.job_over(),
            Then::Interrupt { turn, epoch } => {
                if let Err(why) = result
                    && epoch == self.epoch
                    && self.interrupted_turn.as_ref() == Some(&turn)
                {
                    self.interrupted_turn = None;
                    self.status = Some(why.to_string());
                }
            }
            Then::StopHelper { thread, turn } => {
                if let Err(why) = result {
                    self.helper_not_stopped(&thread, &turn, &why.to_string());
                }
            }
            Then::Choose { model, effort, epoch } => {
                self.choosing_work = false;
                if epoch != self.epoch {
                    return;
                }
                match result {
                    Ok(_) => self.chose(model, effort), // the header follows Codex's own thread/settings/updated
                    Err(why) => self.not_switched(&why),
                }
            }
            Then::Earlier { cursor, epoch } => {
                if epoch != self.epoch {
                    return;
                }
                match result {
                    Ok(page) => {
                        self.insert_history(talk::history(page.get("data").items().iter().rev()));
                        self.earlier_cursor = str_of(page.get("nextCursor"));
                    }
                    Err(why) => {
                        self.earlier_cursor = Some(cursor);
                        self.failed(&why);
                    }
                }
            }
            Then::CallStart { attempt, mut away } => {
                let Err(why) = result else { return }; // the answer arrives as thread/realtime/sdp
                if attempt != self.attempt {
                    return;
                }
                // Only Codex refusing the start proves no call opened. A timeout may still open one, so stopping it goes
                // through the close barrier, and what it was told may have been heard.
                if matches!(why, Failure::Remote(_)) {
                    self.realtime_requested = false;
                    away.append(&mut self.away_results);
                    self.away_results = away;
                }
                self.call_failed(why.to_string());
            }
            Then::CallStop { epoch } => {
                // Codex rejected the stop, so no close will come. No answer proves nothing: the close stays expected.
                if matches!(result, Err(Failure::Remote(_))) && epoch == self.epoch {
                    self.one_call_closed();
                }
            }
        }
    }

    /// The reconnect note already says what a lost connection means.
    fn failed(&mut self, why: &Failure) {
        if !(*why == Failure::Transport && self.status.as_deref() == Some(RECONNECT_NOTE)) {
            self.status = Some(why.to_string());
        }
    }

    // Models and the work choice.

    /// Loads the models Codex offers for the work, when the card opens.
    pub fn load_work_models(&mut self) {
        if !self.catalog.is_empty() || self.loading_models {
            return;
        }
        self.loading_models = true;
        self.want_server();
        if self.server == Server::Ready {
            self.ask_models(Vec::new(), Vec::new(), None);
        }
    }

    fn ask_models(&mut self, found: Vec<WorkModel>, defaults: Vec<String>, cursor: Option<String>) {
        let mut params = obj([("limit", 50.0.into()), ("includeHidden", true.into())]);
        if let Some(cursor) = cursor {
            params.set("cursor", cursor.into());
        }
        self.request("model/list", params, Then::Models { found, defaults });
    }

    /// `None`: the list couldn't be read, and the menu stays a label. Chat reports a missing Codex itself.
    fn models_loaded(&mut self, list: Option<(Vec<WorkModel>, Vec<String>)>) {
        if !std::mem::take(&mut self.loading_models) {
            return;
        }
        if let Some((found, defaults)) = list {
            // Codex's own pick for a conversation that names no model; only an unambiguous one counts.
            self.catalog_default = <[String; 1]>::try_from(defaults).ok().map(|[only]| only);
            self.work_models = found.iter().filter(|m| !m.hidden).cloned().collect();
            self.catalog = found;
        }
        self.open_step(Step::Models);
    }

    /// The pet's own effort: medium when helpers do work above it, else the work effort itself. Medium is a ceiling,
    /// never a floor.
    fn talk_effort(&self, model: Option<&str>, work: Option<&str>) -> Option<String> {
        let work = work?;
        let place = |m: &WorkModel, effort: &str| m.efforts.iter().position(|e| e == effort);
        let lowered = self.catalog.iter().find(|m| Some(m.id.as_str()) == model).is_some_and(|m| {
            m.helpers && matches!((place(m, "medium"), place(m, work)), (Some(medium), Some(level)) if level > medium)
        });
        Some(if lowered { "medium" } else { work }.to_owned())
    }

    /// Switches the work model and effort. A conversation to continue is reopened if needed and switched there first;
    /// the choice is kept for new conversations only once Codex accepted it.
    pub fn choose_work(&mut self, model: &str, effort: &str) {
        let offered = self.work_models.iter().any(|m| m.id == model && m.efforts.iter().any(|e| e == effort));
        if self.choosing_work || !offered {
            return;
        }
        let (model, effort) = (model.to_owned(), effort.to_owned());
        // One already being opened (a first message's start still unanswered) counts too.
        if self.thread.is_none() && self.opening.is_none() && self.to_continue().is_none() {
            return self.save_choice(model, effort);
        }
        self.choosing_work = true;
        self.need_thread(Waiter::Choose { model, effort });
    }

    fn switch_work(&mut self, model: String, effort: String) {
        // Helpers get the model the pet runs and the effort its rule names. A model that can't run that effort waits for
        // the next open, as a new helper effort does, so no helper is ever asked for a pair Codex refuses.
        let refused_pair = self.hint_effort.as_ref().is_some_and(|hint| {
            self.work_models.iter().any(|m| m.id == model && m.helpers && !m.efforts.contains(hint))
        });
        if refused_pair {
            self.choosing_work = false;
            return self.chose(model, effort);
        }
        let talk = self.talk_effort(Some(&model), Some(&effort));
        let params =
            obj([("threadId", self.thread.clone().into()), ("model", model.as_str().into()), ("effort", talk.into())]);
        self.request("thread/settings/update", params, Then::Choose { model, effort, epoch: self.epoch });
    }

    fn chose(&mut self, model: String, effort: String) {
        self.save_choice(model, effort);
        if self.switch_error.is_some() && self.status == self.switch_error {
            self.status = None;
        }
        self.switch_error = None;
    }

    fn not_switched(&mut self, why: &Failure) {
        self.switch_error = Some(format!("Couldn't switch the work model ({why})."));
        self.status = self.switch_error.clone();
    }

    fn save_choice(&mut self, model: String, effort: String) {
        self.saved.work_model = Some(model);
        self.saved.work_effort = Some(effort);
        self.out.push(Do::Save);
    }

    // Opening the conversation.

    fn to_continue(&self) -> Option<String> {
        self.resume_id.clone().or(self.saved.thread.clone())
    }

    /// Opening the card shows the conversation to continue, without starting a turn or the microphone. With nothing
    /// saved it starts nothing.
    pub fn reopen(&mut self) {
        if self.thread.is_none() && self.opening.is_none() && self.to_continue().is_some() {
            self.need_thread(Waiter::Card);
        }
    }

    /// Text, voice and the card share one open.
    fn need_thread(&mut self, waiter: Waiter) {
        if self.thread.is_some() {
            return self.opened_for(waiter);
        }
        if let Some(opening) = &mut self.opening {
            return opening.waiters.push(waiter);
        }
        self.openings += 1;
        self.opening = Some(Opening {
            number: self.openings,
            step: Step::Server,
            waiters: vec![waiter],
            id: None,
            reconnecting: false,
            model: None,
            work: None,
            named: None,
            opened: Opened::default(),
        });
        self.want_server();
        self.open_step(Step::Server);
    }

    fn opened_for(&mut self, waiter: Waiter) {
        match waiter {
            Waiter::Card => {}
            Waiter::Typed(job) => self.typed_ready(job),
            Waiter::Choose { model, effort } => self.switch_work(model, effort),
            Waiter::Earlier(cursor) => {
                let params = obj([
                    ("threadId", self.thread.clone().into()),
                    ("cursor", cursor.as_str().into()),
                    ("limit", 20.0.into()),
                    ("itemsView", "full".into()),
                    ("sortDirection", "desc".into()),
                ]);
                self.request("thread/turns/list", params, Then::Earlier { cursor, epoch: self.epoch });
            }
            Waiter::Voice(attempt) => {
                if attempt == self.attempt {
                    self.out.push(Do::VoiceOffer { call: attempt, muted: self.muted });
                }
            }
        }
    }

    /// `done` just finished: goes on with the open that waited for it.
    fn open_step(&mut self, done: Step) {
        if self.server != Server::Ready || self.opening.as_ref().is_none_or(|o| o.step != done) {
            return;
        }
        if done == Step::Server {
            if let Some(opening) = &mut self.opening {
                opening.step = Step::Models; // which models have helpers
            }
            self.load_work_models();
            if self.loading_models {
                return;
            }
        }
        let (id, reconnecting) = (self.to_continue(), self.resume_id.is_some());
        if let Err(why) = self.make_home() {
            return self.open_failed(Failure::Remote(format!("Couldn't open the pet's folder ({why}).")));
        }
        let cwd = self.home.to_string_lossy().into_owned();
        let kept = self.saved.thread_work.clone().filter(|(thread, _)| Some(thread) == id.as_ref()).map(|w| w.1);
        let Some(opening) = &mut self.opening else { return };
        opening.step = Step::Settings;
        opening.reconnecting = reconnecting;
        opening.model = self.saved.work_model.clone();
        opening.work = self.saved.work_effort.clone();
        opening.id = id.clone();
        let then = Then::Open(opening.number);
        match id {
            // The person's pick; without one, a saved conversation's own, read without reopening it.
            Some(id) if opening.work.is_none() => {
                opening.work = kept;
                let params = obj([("threadId", id.into()), ("includeTurns", false.into())]);
                self.request_within(OPTIONAL_TIMEOUT, "thread/read", params, then);
            }
            _ if opening.work.is_none() || opening.model.is_none() => {
                self.request_within(OPTIONAL_TIMEOUT, "config/read", obj([("cwd", cwd.into())]), then);
            }
            _ => self.open_with_settings(None),
        }
    }

    /// The folder and, once, its instructions.
    fn make_home(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.home)?;
        match std::fs::OpenOptions::new().write(true).create_new(true).open(self.home.join("AGENTS.md")) {
            Ok(mut file) => std::io::Write::write_all(&mut file, talk::AGENTS_MD.as_bytes()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            Err(e) => Err(e),
        }
    }

    fn open_answered(&mut self, result: Result<Json, Failure>) {
        let Some(opening) = &mut self.opening else { return };
        match opening.step {
            Step::Server | Step::Models => {}
            Step::Settings => {
                let read = result.unwrap_or(Json::Null);
                let read = if opening.id.is_some() && self.saved.work_effort.is_none() {
                    decoded(read.get("thread"), ["model", "reasoningEffort"])
                } else {
                    decoded(read.get("config"), ["model", "model_reasoning_effort"])
                };
                self.open_with_settings(Some(read));
            }
            Step::Start => match result {
                Ok(reply) => match str_of(reply.get("thread").get("id")) {
                    Some(id) => self.opened(id, &reply),
                    None => self.open_failed(Failure::Remote("thread/start returned no id".into())),
                },
                Err(why) => self.open_failed(why),
            },
            Step::Resume => {
                let problem = match &result {
                    Ok(reply) if str_of(reply.get("thread").get("id")) == opening.id => None,
                    Ok(_) => Some(String::new()),
                    Err(why) => Some(format!(" ({why})")),
                };
                match (problem, result, opening.id.clone()) {
                    (None, Ok(reply), Some(id)) => self.opened(id, &reply),
                    (why, ..) => self.not_reopened(&why.unwrap_or_default()),
                }
            }
            Step::Split => {
                if result.is_ok() {
                    opening.opened.effort = Some("medium".into());
                    opening.opened.helper_effort = opening.work.clone();
                }
                self.open_done();
            }
        }
    }

    /// A conversation that can't be reopened stays saved and fails visibly: it never silently becomes a new one.
    fn not_reopened(&mut self, why: &str) {
        let message = format!("Couldn't reopen your last conversation{why}. Start a New conversation to continue.");
        self.recovery_message = Some(message.clone());
        self.open_failed(Failure::Remote(message));
    }

    /// The settings a conversation opens with: the helper rule naming the helpers' effort, and the pet's own effort.
    /// `read`: what Codex said is set, `Some(None)` when it didn't answer usably. With no effort anywhere Codex runs the
    /// model's own default, so that is the work effort; an unanswered read leaves both unknown, and no split is claimed.
    fn open_with_settings(&mut self, read: Option<Option<[Option<String>; 2]>>) {
        let Some(mut opening) = self.opening.take() else { return };
        let known = !matches!(read, Some(None));
        if let Some(Some([model, effort])) = read {
            opening.model = opening.model.or(model);
            opening.work = opening.work.or(effort);
        }
        if opening.model.is_none() && opening.id.is_none() && known {
            // Named explicitly, so it is the model the rule was written for. A saved conversation keeps its own.
            opening.model = self.catalog_default.clone();
            opening.named = opening.model.clone();
        }
        if opening.work.is_none() && known {
            // Only if the model offers it: otherwise the effort stays unknown rather than invented.
            opening.work = self
                .catalog
                .iter()
                .find(|m| Some(&m.id) == opening.model.as_ref())
                .and_then(|m| m.default_effort.clone().filter(|e| m.efforts.contains(e)));
        }
        let hint = opening.work.as_ref().map(|w| format!(" Pass reasoning_effort \"{w}\" to spawn_agent."));
        // Left out of Pulse's conversations, and so of their helpers: the skills catalogue (a skill can still be read
        // when asked for), tools the pet has no use for, and the Ponytail plugin's per-turn text (harmless if it isn't
        // installed). Web search, hooks such as a command guard, and the approval rules stay. In memory only: Codex's
        // own settings are never changed.
        let mut config = obj([
            (
                "features.multi_agent_v2.multi_agent_mode_hint_text",
                format!("{}{}", talk::HELPER_RULE, hint.unwrap_or_default()).into(),
            ),
            ("skills.include_instructions", false.into()),
            ("features.goals", false.into()),
            ("features.image_generation", false.into()),
            ("features.sleep_tool", false.into()),
            ("plugins.ponytail@ponytail.enabled", false.into()),
        ]);
        // The person's pick, or the pet lowered for its helpers; an effort that's Codex's own anyway isn't pinned.
        let talk = self.talk_effort(opening.model.as_deref(), opening.work.as_deref());
        if talk.is_some() && (talk != opening.work || self.saved.work_effort.is_some()) {
            config.set("model_reasoning_effort", talk.into());
        }
        let mut params = thread_params(&self.home.to_string_lossy());
        params.set("config", config);
        // The person's model, or the default the rule was written for. Another model a read found is Codex's to apply.
        if let Some(model) = self.saved.work_model.clone().or(opening.named.clone()) {
            params.set("model", model.into());
        }
        let then = Then::Open(opening.number);
        opening.step = if opening.id.is_some() { Step::Resume } else { Step::Start };
        let id = opening.id.clone();
        let reconnecting = opening.reconnecting; // its messages are still on screen
        self.opening = Some(opening);
        let Some(id) = id else { return self.request("thread/start", params, then) };
        params.set("threadId", id.into());
        if reconnecting {
            params.set("excludeTurns", true.into());
        } else {
            let page = obj([("limit", 20.0.into()), ("itemsView", "full".into()), ("sortDirection", "desc".into())]);
            params.set("initialTurnsPage", page);
        }
        self.request("thread/resume", params, then);
    }

    /// Codex opened it. The split counts as applied only when the opened model has helpers and the pet really runs at
    /// the lower effort; if the model was only known once opened, the pet is lowered now.
    fn opened(&mut self, id: String, reply: &Json) {
        let Some(mut opening) = self.opening.take() else { return };
        let page = reply.get("initialTurnsPage");
        opening.opened = Opened {
            id,
            history: talk::history(page.get("data").items().iter().rev()),
            earlier: str_of(page.get("nextCursor")),
            model: str_of(reply.get("model")),
            effort: str_of(reply.get("reasoningEffort")),
            folder: reply
                .get("cwd")
                .as_str()
                .and_then(|cwd| cwd.split(['/', '\\']).rfind(|p| !p.is_empty()))
                .map(str::to_owned),
            started: reply.get("thread").get("createdAt").as_f64().and_then(try_from_unix),
            helper_effort: None,
        };
        let model = opening.opened.model.clone();
        let talk = self.talk_effort(model.as_deref(), opening.work.as_deref());
        // A model Pulse named as Codex's default must be the one that opened; otherwise no split is claimed.
        let as_named = opening.named.is_none() || opening.named == model;
        let split = as_named && talk.is_some() && talk != opening.work;
        if split && opening.opened.effort == talk {
            opening.opened.helper_effort = opening.work.clone();
        } else if split {
            opening.step = Step::Split;
            let params = obj([("threadId", opening.opened.id.as_str().into()), ("effort", talk.into())]);
            let then = Then::Open(opening.number);
            self.opening = Some(opening);
            return self.request("thread/settings/update", params, then);
        }
        self.opening = Some(opening);
        self.open_done();
    }

    fn open_done(&mut self) {
        let Some(opening) = self.opening.take() else { return };
        let opened = opening.opened;
        self.thread = Some(opened.id.clone());
        self.resume_id = None;
        self.unwritten = opening.id.is_none();
        self.saved.thread = Some(opened.id.clone());
        // Without the person's pick a split's work effort is remembered for this conversation, so reopening it never
        // mistakes the pet's own medium for it.
        if self.saved.work_effort.is_none()
            && let Some(work) = opened.helper_effort
        {
            self.saved.thread_work = Some((opened.id, work));
        }
        self.out.push(Do::Save);
        let mut history = opened.history;
        if !history.is_empty() {
            history.push(Message {
                id: 0,
                role: Role::Note,
                text: "Shown: typed messages, requests Codex acted on and its replies. The rest of a voice call isn't shown here.".into(),
                live: false,
                source: None,
                caption: None,
            });
        }
        self.insert_history(history); // above anything typed while it loaded
        if !opening.reconnecting {
            self.earlier_cursor = opened.earlier; // a reconnect keeps the history still to page
        }
        self.model = opened.model;
        self.effort = opened.effort;
        self.folder = opened.folder;
        self.conversation_started = opened.started;
        self.hint_effort = opening.work;
        if self.recovery_message.is_some() && self.status == self.recovery_message {
            self.status = None; // that problem is over; a newer one stays
        }
        self.recovery_message = None;
        for waiter in opening.waiters {
            self.opened_for(waiter);
        }
    }

    fn open_failed(&mut self, why: Failure) {
        let Some(opening) = self.opening.take() else { return };
        for waiter in opening.waiters {
            match waiter {
                Waiter::Card => self.failed(&why),
                Waiter::Typed(job) => self.typed_failed(job, &why, false),
                Waiter::Choose { .. } => {
                    self.choosing_work = false;
                    self.not_switched(&why);
                }
                Waiter::Earlier(cursor) => {
                    self.earlier_cursor = Some(cursor);
                    self.failed(&why);
                }
                Waiter::Voice(attempt) if attempt == self.attempt => self.call_failed(why.to_string()),
                Waiter::Voice(_) => {}
            }
        }
    }

    pub fn load_earlier(&mut self) {
        if let Some(cursor) = self.earlier_cursor.take() {
            self.need_thread(Waiter::Earlier(cursor)); // one page at a time
        }
    }

    // Typed messages.

    pub fn send(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let bubble = self.add(Role::User, text.to_owned());
        self.thinking = true;
        self.status = None;
        self.inputs_seen += 1;
        self.input_number = self.inputs_seen; // typing supersedes any voice answer not yet spoken
        self.supersede_report();
        self.reports_held = false;
        self.forget_asks(); // typing moves on: earlier spoken requests aren't caught up
        self.sends += 1;
        self.queue.push_back(Job::Typed(Typed {
            text: text.to_owned(),
            bubble,
            stop: self.stops,
            epoch: self.epoch,
            send: self.sends,
        }));
        self.next_job();
    }

    /// Typed messages and reports reach Codex one at a time: a stopped send finishes interrupting before the next
    /// turn starts.
    fn next_job(&mut self) {
        while !self.job_running
            && let Some(job) = self.queue.pop_front()
        {
            self.job_running = true;
            match job {
                Job::Typed(job) if self.typed_current(&job) => self.need_thread(Waiter::Typed(job)),
                Job::Typed(job) => self.typed_stood_down(&job),
                Job::Report(job) => self.start_report(job),
            }
        }
    }

    fn job_over(&mut self) {
        self.job_running = false;
        self.next_job();
    }

    fn typed_current(&self, job: &Typed) -> bool {
        job.stop == self.stops && job.epoch == self.epoch
    }

    /// Stopped before reaching Codex: nothing is sent and newer work is left alone.
    fn typed_stood_down(&mut self, job: &Typed) {
        if job.epoch == self.epoch && job.send == self.sends && self.turn.is_none() {
            self.thinking = false;
        }
        self.job_over();
    }

    fn typed_ready(&mut self, job: Typed) {
        if !self.typed_current(&job) {
            return self.typed_stood_down(&job);
        }
        self.typed_pending += 1;
        if let Some(joined) = &self.turn {
            self.typed_into.insert(joined.clone()); // Codex steers it into the running turn
        }
        let params = obj([("threadId", self.thread.clone().into()), ("input", text_input(&job.text))]);
        self.request("turn/start", params, Then::Typed(job));
    }

    fn typed_answered(&mut self, job: Typed, result: Result<Json, Failure>) {
        self.typed_pending -= 1;
        let reply = match result {
            Ok(reply) => reply,
            Err(why) => return self.typed_failed(job, &why, true),
        };
        let Some(accepted) = str_of(reply.get("turn").get("id")) else { return self.job_over() };
        if job.epoch == self.epoch {
            self.typed_into.insert(accepted.clone()); // maybe a voice turn it joined
        }
        // Stop while Codex was accepting the turn: interrupt it, and helpers it started, now its ID is known.
        if !self.typed_current(&job) {
            if job.epoch == self.epoch {
                self.stop_helpers(Some(&accepted));
            }
            if self.interrupted_turn.as_ref() != Some(&accepted) {
                let thread = if job.epoch == self.epoch {
                    self.interrupted_turn = Some(accepted.clone());
                    self.thread.clone()
                } else {
                    self.retired_roots.iter().find(|r| *r.1 == job.epoch).map(|r| r.0.clone())
                };
                if let Some(thread) = thread {
                    return self.interrupt_turn(&thread, &accepted, Then::JobOver);
                }
            }
        }
        self.job_over();
    }

    fn typed_failed(&mut self, job: Typed, why: &Failure, written: bool) {
        if !self.typed_current(&job) {
            return self.typed_stood_down(&job);
        }
        if job.send == self.sends {
            self.thinking = false;
        }
        self.failed(why);
        // Never delivered: the text goes back in an empty field rather than sitting there looking sent. A timeout or a
        // lost connection may have delivered it, so that bubble stays.
        let refused = matches!(why, Failure::Remote(_) | Failure::NotRunning | Failure::NotInstalled);
        if (!written || refused) && self.draft.is_empty() {
            self.messages.retain(|m| m.id != job.bubble);
            self.draft = job.text;
        }
        self.job_over();
    }

    fn interrupt_turn(&mut self, thread: &str, turn: &str, then: Then) {
        let params = obj([("threadId", thread.into()), ("turnId", turn.into())]);
        self.request("turn/interrupt", params, then);
    }

    /// Stop: the pet's current work and this conversation's running helpers. Queued reports wait until the person asks
    /// for something again, so stopping never immediately starts a report.
    pub fn interrupt(&mut self) {
        let outs = self.approvals.cancel_all();
        self.approvals_said(outs);
        self.stops += 1;
        self.stop_helpers(None);
        if self.report.as_ref().is_some_and(|r| !r.sent) {
            let jobs = self.report.take().map(|r| r.jobs).unwrap_or_default();
            self.jobs_wait_again(&jobs);
        }
        if let Some(report) = &mut self.report {
            report.stopped = true; // never spoken, even if it finishes before the interrupt lands
        }
        self.forget_asks();
        self.reports_held = true;
        let Some(turn) = self.turn.clone() else { return };
        self.stopped_turns.insert(turn.clone());
        if let Some(thread) = self.thread.clone()
            && self.thinking
            && self.interrupted_turn.as_ref() != Some(&turn)
        {
            self.interrupted_turn = Some(turn.clone());
            let then = Then::Interrupt { turn: turn.clone(), epoch: self.epoch };
            self.interrupt_turn(&thread, &turn, then);
        }
    }

    /// New conversation. The draft stays: it may be for the new one.
    pub fn clear(&mut self) {
        self.interrupt();
        self.stop_voice();
        if let Some(old) = self.thread.take() {
            self.retired_roots.insert(old, self.epoch); // any of them can still report a late helper
        }
        self.epoch += 1;
        self.messages.clear();
        self.activity.clear();
        self.status = None;
        self.realtime_active = false;
        self.voice_turns.clear();
        self.flush_turns.clear();
        self.away_results.clear();
        self.away_seen.clear();
        self.asked_at.clear();
        self.voice_results.clear();
        self.spoken_turns.clear();
        self.agent_text.clear();
        // Running helpers were just asked to stop: keep them until their own end confirms it.
        self.helpers.retain(|_, h| h.is_working());
        self.unclaimed.clear();
        self.report = None;
        self.report_turns.clear();
        self.early_report_end = None;
        self.held_items.clear();
        self.cancelled_reports.clear();
        self.reports_held = false;
        self.first_asked.clear();
        self.typed_into.clear();
        self.stopped_turns.clear();
        self.hint_effort = None;
        self.catch_up_turns.clear();
        self.completed_turns.clear();
        self.catch_up_tried_at = None;
        self.delegated_in.clear();
        self.closes_expected = 0; // the old thread's closes no longer reach this conversation
        self.unwritten = false;
        self.resume_id = None;
        self.earlier_cursor = None;
        self.recovery_message = None;
        self.model = None;
        self.effort = None;
        self.folder = None;
        self.conversation_started = None;
        self.saved.thread = None;
        self.out.push(Do::Save);
        self.turn = None;
        self.interrupted_turn = None;
        self.thinking = false;
        self.waiting_on_you = false;
        self.retrying = false;
        // An open in flight never becomes the new conversation.
        for waiter in self.opening.take().map(|o| o.waiters).unwrap_or_default() {
            match waiter {
                Waiter::Typed(job) => self.typed_stood_down(&job),
                Waiter::Choose { .. } => self.choosing_work = false,
                Waiter::Card | Waiter::Earlier(_) | Waiter::Voice(_) => {}
            }
        }
    }

    // Voice.

    /// The waveform button. Starting a call here always listens, even if push-to-talk last left it muted.
    pub fn toggle_voice(&mut self) {
        if self.voice == VoiceState::Off {
            self.set_muted(false);
            self.start_voice();
        } else {
            self.stop_voice();
        }
    }

    pub fn set_muted(&mut self, muted: bool) {
        if muted != self.muted {
            self.muted = muted;
            self.out.push(Do::VoiceMuted(muted));
        }
    }

    /// Keeps whatever mute the caller set.
    pub fn start_voice(&mut self) {
        self.begin_voice(true);
    }

    /// `may_retry` is false only for the one automatic retry, so it can never loop.
    fn begin_voice(&mut self, may_retry: bool) {
        if self.voice != VoiceState::Off {
            return;
        }
        self.voice_may_retry = may_retry;
        self.call_number += 1;
        self.attempt += 1;
        self.voice_inputs.clear();
        self.delegations.clear();
        self.heard.clear();
        self.paired_by.clear();
        self.repeat_of.clear();
        self.answered_inputs.clear();
        self.forget_asks();
        self.answered.clear();
        self.assembling.clear();
        self.heard_out.clear();
        self.set_voice(VoiceState::Connecting);
        self.status = None;
        // Without the permission the voice host hears only silence, with no error: say so before a call starts.
        if !(self.microphone_allowed)() {
            return self.call_failed(MICROPHONE_BLOCKED.into());
        }
        self.need_thread(Waiter::Voice(self.attempt));
    }

    /// The voice host's offer for this call, or why it couldn't make one.
    pub fn voice_offer(&mut self, call: u64, offer: Result<String, String>) {
        if call != self.attempt || self.voice != VoiceState::Connecting {
            return;
        }
        match offer {
            Ok(sdp) => {
                self.offer = Some(sdp);
                if self.closes_expected > 0 {
                    self.after(Duration::from_secs(3), Timer::LastCallClosing(call));
                } else {
                    self.open_call();
                }
            }
            Err(why) => self.call_failed(why),
        }
    }

    fn open_call(&mut self) {
        if self.thread.is_none() {
            return;
        }
        let Some(sdp) = self.offer.take() else { return };
        self.realtime_requested = true;
        // Taken only as the start is sent: a call that ends before this leaves them waiting.
        let mut away = std::mem::take(&mut self.away_results);
        away.drain(..away.len().saturating_sub(5));
        let said = |role: &str, text: String| obj([("role", role.into()), ("text", text.into())]);
        let mut first = vec![said("developer", talk::VOICE_NOTE.into())];
        if !away.is_empty() {
            // It quotes work results, which may carry text from the web: the user's authority, never a developer's.
            first.push(said("user", talk::away_note(&away)));
        }
        let params = obj([
            ("threadId", self.thread.clone().into()),
            ("transport", obj([("type", "webrtc".into()), ("sdp", sdp.into())])),
            ("version", "v3".into()), // the subscription's session; v1 and v2 need an API key
            ("voice", "cove".into()),
            ("outputModality", "audio".into()),
            // As Codex's CLI: progress notes never reach the voice, which read them as "done" too early.
            ("clientManagedHandoffs", true.into()),
            ("includeStartupContext", true.into()),
            // The reply to a flushed transcript tail was read out by the next call.
            ("flushTranscriptTailOnSessionEnd", false.into()),
            ("initialItems", Json::Array(first)),
        ]);
        self.request("thread/realtime/start", params, Then::CallStart { attempt: self.attempt, away });
    }

    fn call_failed(&mut self, why: String) {
        self.stop_voice();
        self.status = Some(why);
    }

    pub fn stop_voice(&mut self) {
        self.cancel_voice_work(); // even when already off: a pending retry must not restart a call
        if self.voice == VoiceState::Off {
            return;
        }
        self.set_voice(VoiceState::Off);
        self.realtime_active = false; // results finishing from now on were never heard
        self.forget_asks();
        self.assembling.clear();
        self.out.push(Do::VoiceClose);
        self.finish_live();
        // Tear down only a call that reached Codex.
        if std::mem::take(&mut self.realtime_requested) && self.thread.is_some() {
            self.closes_expected += 1;
            let params = obj([("threadId", self.thread.clone().into())]);
            self.request("thread/realtime/stop", params, Then::CallStop { epoch: self.epoch });
        }
    }

    fn cancel_voice_work(&mut self) {
        self.attempt += 1;
        self.offer = None;
    }

    fn one_call_closed(&mut self) {
        self.closes_expected = self.closes_expected.saturating_sub(1);
        if self.closes_expected == 0 {
            self.open_call(); // a call that waited for it
        }
    }

    /// The voice host's devices are open.
    pub fn voice_ready(&mut self, call: u64) {
        if call == self.attempt && self.voice == VoiceState::Connecting {
            self.set_voice(VoiceState::Live);
        }
    }

    pub fn voice_speaking(&mut self, call: u64, speaking: bool) {
        if call != self.attempt || self.voice == VoiceState::Off {
            return;
        }
        let next = if speaking { VoiceState::Speaking } else { VoiceState::Live };
        if self.voice != next {
            self.set_voice(next);
            if next == VoiceState::Live {
                self.schedule_catch_up(); // it stopped speaking
            }
        }
    }

    /// The voice host failed. `early`: it died moments after its devices opened, which means an audio device changed
    /// under it, and one quiet retry usually survives that.
    pub fn voice_failed(&mut self, call: u64, message: String, early: bool) {
        if call == self.attempt {
            self.call_error(Some(message), early);
        }
    }

    fn call_error(&mut self, message: Option<String>, early: bool) {
        self.realtime_active = false;
        let retry = self.voice_may_retry && self.voice != VoiceState::Off && early;
        self.stop_voice();
        if retry {
            self.after(Duration::from_millis(300), Timer::CallRetry(self.attempt)); // ending the call cancels it
        } else {
            self.status = message;
        }
    }

    fn set_voice(&mut self, next: VoiceState) {
        let was_live = self.on_call();
        // A call that connects with the microphone already paused has no live microphone to announce.
        if self.voice == VoiceState::Connecting && next == VoiceState::Live && !self.muted {
            self.out.push(Do::Cue(Cue::Start));
        } else if was_live && next == VoiceState::Off {
            self.out.push(Do::Cue(Cue::End));
        }
        self.voice = next;
    }

    // What Codex reports.

    fn handle(&mut self, method: &str, p: &Json) {
        // Another thread's events are a helper's, or an old conversation's: never this conversation's state.
        if let Some(thread) = p.get("threadId").as_str()
            && self.thread.as_deref() != Some(thread)
        {
            return self.helper_event(thread, method, p);
        }
        let item = p.get("item");
        let kind = item.get("type").as_str().unwrap_or_default();
        let in_turn = || str_of(p.get("turnId")).or(self.turn.clone());
        match method {
            "turn/started" => {
                self.turn = str_of(p.get("turn").get("id"));
                self.unwritten = false;
                self.thinking = true; // also work the voice delegated, so Stop can interrupt it
            }
            "item/agentMessage/delta" => {
                if let (Some(delta), Some(item)) = (p.get("delta").as_str(), p.get("itemId").as_str()) {
                    let turn = in_turn().unwrap_or_default();
                    self.update_agent(delta, item, &turn, false, None, false);
                }
            }
            "item/started" => {
                let Some(id) = item.get("id").as_str() else { return };
                let turn = in_turn();
                if let Some(label) = activity_label(kind, item) {
                    self.activity.push(Activity { id: id.to_owned(), label, done: false });
                }
                if kind == "subAgentActivity" {
                    self.note_helper(item, turn.as_deref(), None, None);
                }
                if kind == "userMessage"
                    && let Some(turn) = turn
                {
                    self.voice_asked(id, &talk::text_of(item), &turn);
                }
            }
            "item/completed" => {
                let Some(id) = item.get("id").as_str() else { return };
                let turn = in_turn();
                if let Some(pill) = self.activity.iter_mut().find(|a| a.id == id) {
                    pill.done = true;
                }
                if kind == "subAgentActivity" {
                    self.note_helper(item, turn.as_deref(), None, None);
                }
                if kind == "agentMessage"
                    && let Some(text) = item.get("text").as_str()
                {
                    let asks = !item.get("questions").items().is_empty();
                    self.update_agent(text, id, &turn.unwrap_or_default(), true, item.get("phase").as_str(), asks);
                }
            }
            "turn/completed" => self.turn_completed(p.get("turn")),
            "thread/settings/updated" => {
                let settings = p.get("threadSettings"); // Codex's own word on what is now in use
                if settings.members().is_some() {
                    self.model = str_of(settings.get("model")).or(self.model.take());
                    self.effort = str_of(settings.get("effort"));
                }
            }
            "model/rerouted" => {
                if let (Some(from), Some(to)) = (p.get("fromModel").as_str(), p.get("toModel").as_str()) {
                    self.note(format!("Codex used {to} instead of {from} for this request."));
                }
            }
            "thread/status/changed" => {
                let state = p.get("status");
                let was = self.waiting_on_you;
                self.waiting_on_you =
                    state.get("type").as_str() == Some("active") && !state.get("activeFlags").items().is_empty();
                if was && !self.waiting_on_you {
                    self.report_if_idle(false); // a report or catch-up held by a prompt goes now
                    self.schedule_catch_up();
                }
            }
            "error" => {
                // A retried turn is still running, so Stop stays available; only a final error ends it.
                self.retrying = p.get("willRetry").as_bool() == Some(true);
                if !self.retrying {
                    self.thinking = false;
                }
                self.status = Some(p.get("error").get("message").as_str().unwrap_or("Codex error").to_owned());
            }
            "thread/realtime/sdp" => {
                // Only the current call's answer; an ended call's is late.
                if self.realtime_requested
                    && let Some(sdp) = str_of(p.get("sdp"))
                {
                    self.out.push(Do::VoiceAnswer { call: self.attempt, sdp });
                }
            }
            // While a close is expected this is a call that was already ended.
            "thread/realtime/started" => self.realtime_active |= self.closes_expected == 0,
            "thread/realtime/item/started" | "thread/realtime/item/completed" => {
                let completed = method == "thread/realtime/item/completed";
                let role = match item.get("role").as_str() {
                    Some("user") => Role::User,
                    Some("assistant") => Role::Assistant,
                    _ => return,
                };
                let (Some(id), Some(text), "transcriptSegment") =
                    (item.get("id").as_str(), item.get("text").as_str(), kind)
                else {
                    return;
                };
                let key = format!("voice:{id}");
                // A repeated start must not erase text that has already arrived.
                if completed || !self.messages.iter().any(|m| m.source.as_ref() == Some(&key)) {
                    self.set_message(text, role, &key, !completed, None);
                }
                if role == Role::User && self.realtime_active {
                    self.note_voice_input(id, text, completed);
                }
            }
            "thread/realtime/item/transcript/delta" => {
                let (Some(id), Some(delta)) = (p.get("itemId").as_str(), p.get("delta").as_str()) else { return };
                let key = format!("voice:{id}");
                let Some(m) = self.messages.iter_mut().find(|m| m.source.as_ref() == Some(&key) && m.live) else {
                    return;
                };
                m.text.push_str(delta);
                if m.role == Role::User && self.realtime_active {
                    let sofar = m.text.clone();
                    self.note_voice_input(id, &sofar, false);
                }
            }
            "thread/realtime/error" => {
                if self.realtime_requested {
                    self.call_error(str_of(p.get("message")), false);
                }
            }
            "thread/realtime/closed" => {
                self.realtime_active = false;
                if p.get("reason").as_str() == Some("requested") && self.closes_expected > 0 {
                    return self.one_call_closed(); // a call Pulse ended
                }
                if !std::mem::take(&mut self.realtime_requested) {
                    return; // the server's end of a call already ended here
                }
                self.forget_asks();
                self.assembling.clear();
                self.finish_live();
                self.cancel_voice_work();
                if self.voice != VoiceState::Off {
                    self.set_voice(VoiceState::Off);
                    self.out.push(Do::VoiceClose);
                }
            }
            _ => {}
        }
    }

    /// The voice handed a request to Codex.
    fn voice_asked(&mut self, id: &str, asked: &str, turn: &str) {
        if !talk::is_delegation(asked) {
            return;
        }
        self.voice_turns.insert(turn.to_owned()); // even if the call has since ended
        if talk::is_transcript_flush(asked) {
            self.flush_turns.insert(turn.to_owned());
            return;
        }
        // An exact repeat of a delegation already seen asks nothing new: it supersedes and pairs nothing.
        if !self.realtime_active {
            return;
        }
        let seen = self.delegated_in.contains_key(id);
        if !seen {
            self.supersede_report();
            self.reports_held = false;
            self.delegated_in.insert(id.to_owned(), self.barriers);
        }
        self.first_asked.entry(turn.to_owned()).or_insert(self.call_number);
        if seen {
            return;
        }
        // It answers the utterance this call transcribed with its words: the newest one not yet paired or answered, or
        // the next one to finish. One never transcribed here is only shown.
        let text = talk::spoken_request(asked).to_owned();
        let words = talk::words(&text);
        let free = self
            .heard
            .iter()
            .rfind(|(n, w)| **w == words && !self.paired_by.contains_key(n) && !self.answered_inputs.contains(n))
            .map(|(n, _)| *n);
        self.delegation_order += 1;
        self.delegations.insert(
            id.to_owned(),
            Delegation {
                turn: turn.to_owned(),
                words,
                text,
                order: self.delegation_order,
                input: None,
                answered: false,
            },
        );
        if let Some(input) = free {
            self.pair(id, input);
        }
    }

    fn turn_completed(&mut self, turn: &Json) {
        let ended = str_of(turn.get("id"));
        let status = turn.get("status").as_str().unwrap_or_default();
        // An older turn's end, or a repeat of one while nothing is known to run, never ends newer work.
        let stale = ended.as_ref().is_some_and(|ended| match &self.turn {
            Some(turn) => turn != ended,
            None => self.completed_turns.contains(ended),
        });
        if !stale {
            self.turn = None;
            self.interrupted_turn = None;
            self.thinking = false;
        }
        if status == "failed" {
            let why = turn.get("error").get("message").as_str().unwrap_or("Codex couldn't finish that.");
            self.status = Some(why.to_owned());
        } else if self.retrying {
            self.status = None; // the retry worked
        }
        if let Some(ended) = ended {
            let its = format!("agent:{ended}:");
            for m in self.messages.iter_mut().filter(|m| m.source.as_ref().is_some_and(|s| s.starts_with(&its))) {
                m.live = false;
            }
            // A report's end can beat Codex's reply to its start: it's settled when that reply names it.
            if self.unanswered_report() && !self.voice_turns.contains(&ended) {
                self.early_report_end = Some(turn.clone());
            } else {
                self.settle_turn(turn);
            }
            self.completed_turns.insert(ended);
        }
        self.retrying = false;
        self.activity.retain(|a| !a.done);
        self.activity.drain(..self.activity.len().saturating_sub(6));
        self.report_if_idle(false);
        self.schedule_catch_up();
    }

    /// Voice work and reports end here: the finished turn's own items are the authority on its result. One only they
    /// carry still shows, a changed one replaces what arrived, and none means nothing to say.
    fn settle_turn(&mut self, turn: &Json) {
        let Some(done) = str_of(turn.get("id")) else { return };
        if !self.voice_turns.contains(&done) && !self.report_turns.contains(&done) {
            return;
        }
        self.voice_results.remove(&done);
        if let Some(last) = talk::final_reply(turn)
            && let (Some(id), Some(text)) = (last.get("id").as_str(), last.get("text").as_str())
        {
            let asks = !last.get("questions").items().is_empty();
            self.update_agent(text, id, &done, true, last.get("phase").as_str(), asks);
        }
        if turn.get("status").as_str() == Some("completed") {
            // Failed or stopped work is never caught up.
            if self.voice_turns.contains(&done) {
                self.settled_voice_turns.insert(done.clone());
            }
            self.speak_result(&done);
            self.note_away(&done);
        }
        if self.report.as_ref().is_some_and(|r| r.turn.as_ref() == Some(&done)) {
            self.report_ended(&done, turn.get("status").as_str() == Some("completed"));
        }
    }

    /// A completed turn's result that no call heard waits for the next call's opening line, once per turn. One that
    /// completed during a call was that call's to speak. Neither an end-of-call handoff nor a catch-up is ever news.
    fn note_away(&mut self, turn: &str) {
        let first = self.away_seen.insert(turn.to_owned());
        if !first || self.realtime_active || self.flush_turns.contains(turn) || self.catch_up_turns.contains(turn) {
            return;
        }
        if let Some((key, _)) = self.voice_results.get(turn)
            && let Some(text) = self.agent_text.get(key).map(|t| t.trim()).filter(|t| !t.is_empty())
        {
            self.away_results.push(text.to_owned());
        }
    }

    fn update_agent(&mut self, text: &str, item: &str, turn: &str, completed: bool, phase: Option<&str>, asks: bool) {
        let voice = self.voice_turns.contains(turn);
        let report = self.report_turns.contains(turn);
        if self.cancelled_reports.contains(turn) && !voice {
            return;
        }
        // While a report's start is unanswered, an unknown turn's items may be the report's: held until the reply says.
        if self.unanswered_report() && !voice && !report {
            self.held_items.push(HeldItem {
                text: text.to_owned(),
                item: item.to_owned(),
                turn: turn.to_owned(),
                completed,
                phase: phase.map(str::to_owned),
                asks,
            });
            return;
        }
        let key = format!("agent:{turn}:{item}");
        let sofar = self.agent_text.entry(key.clone()).or_default();
        if completed {
            sofar.clear();
        }
        sofar.push_str(text);
        let shown = sofar.clone();
        if !voice && !report {
            return self.set_message(&shown, Role::Assistant, &key, !completed, None);
        }
        // Work the voice handed over shows its results once each, never its progress notes. A result shows whether or
        // not the voice speaks it, so nothing depends on being heard.
        if !completed || talk::is_private_note(text, phase) {
            return;
        }
        self.voice_results.insert(turn.to_owned(), (key.clone(), asks));
        let caption = if self.catch_up_turns.contains(turn) {
            "Catch-up"
        } else if !voice {
            "Helper result"
        } else if self.realtime_active {
            "Work result"
        } else {
            "After the call"
        };
        self.set_message(&shown, Role::Assistant, &key, false, Some(caption));
    }

    /// Whether something said now would reach the live call.
    fn can_speak(&self) -> bool {
        self.realtime_active && self.realtime_requested && self.on_call() && self.thread.is_some()
    }

    /// Speaks a finished turn's result once, into the call whose voice asked for it, if nothing was said or typed since.
    /// Otherwise it is only shown.
    fn speak_result(&mut self, turn: &str) {
        let Some((call, input, via)) = self.asked_at.get(turn).cloned() else { return };
        if call == self.call_number && input == self.input_number && self.can_speak() && self.submit_speech(turn) {
            // The newest request it answers is answered now; earlier ones in the turn wait for a catch-up.
            self.answered_by(&via);
        }
    }

    /// Hands a finished result to the voice, once per turn. True once something went to it.
    fn submit_speech(&mut self, turn: &str) -> bool {
        if self.spoken_turns.contains(turn) {
            return false;
        }
        let Some((key, asks)) = self.voice_results.get(turn) else { return false };
        let speech = talk::speech(self.agent_text.get(key).map_or("", String::as_str), *asks);
        self.spoken_turns.insert(turn.to_owned());
        let Some(speech) = speech else { return false };
        self.append_speech(speech);
        true
    }

    /// A new utterance supersedes any answer not yet spoken, from its first words; a transcript that stays empty (a
    /// cough, a noise) never does. Each keeps its place in line from when it first appeared, so one whose words come
    /// late never jumps ahead of newer speech or typing.
    fn note_voice_input(&mut self, id: &str, sofar: &str, complete: bool) {
        let has_words = !sofar.trim().is_empty();
        let first_end = complete && !self.heard_out.contains(id); // only the first completion pairs it
        if complete {
            self.assembling.remove(id);
            self.heard_out.insert(id.to_owned());
            self.schedule_catch_up();
        } else if has_words && !self.heard_out.contains(id) {
            self.assembling.insert(id.to_owned());
        }
        let input = *self.voice_inputs.entry(id.to_owned()).or_insert_with(|| {
            self.inputs_seen += 1;
            self.inputs_seen
        });
        if input > self.input_number && has_words {
            self.input_number = input;
            self.supersede_report();
        }
        let words = talk::words(sofar);
        if !first_end || words.is_empty() {
            return;
        }
        let current = self
            .delegations
            .iter()
            .filter(|(id, d)| d.words == words && !d.answered && self.delegated_in.get(*id) == Some(&self.barriers));
        let waiting = current.clone().filter(|(_, d)| d.input.is_none()).min_by_key(|(_, d)| d.order);
        // The person repeating a question still unanswered: its answer is current for this too.
        let repeated = current.filter(|(_, d)| d.input.is_some_and(|n| n < input)).max_by_key(|(_, d)| d.order);
        let (waiting, repeated) = (waiting.map(|w| w.0.clone()), repeated.map(|(id, d)| (id.clone(), d.turn.clone())));
        self.heard.insert(input, words);
        if let Some(waiting) = waiting {
            self.pair(&waiting, input);
        } else if let Some((delegation, turn)) = repeated {
            self.repeat_of.insert(input, delegation);
            self.rebind(&turn);
        }
    }

    // A request the voice hands over pairs with one finished utterance of this call with the same words, and an
    // utterance with one request. Words and order are a matching policy, not proof: a leftover same-word utterance can
    // be claimed later, and then only a catch-up can answer it. Once an answer covered an utterance, nothing else
    // claims it.
    fn pair(&mut self, delegation: &str, input: u64) {
        let Some(d) = self.delegations.get_mut(delegation) else { return };
        d.input = Some(input);
        let turn = d.turn.clone();
        self.paired_by.insert(input, delegation.to_owned());
        if let Some(old) = self.repeat_of.remove(&input).and_then(|c| self.delegations.get(&c)).map(|d| d.turn.clone())
            && old != turn
        {
            self.rebind(&old);
        }
        self.rebind(&turn);
        self.record(delegation);
    }

    /// The input a turn's answer is current for: the newest utterance one of its current requests is paired with, or
    /// that repeats one still unanswered. Derived each time, so it can move back, and requests from before a barrier
    /// (Stop, typing, a call ending) never count.
    fn rebind(&mut self, turn: &str) {
        let current = |id: &str| {
            self.delegations.get(id).filter(|d| d.turn == turn && self.delegated_in.get(id) == Some(&self.barriers))
        };
        let paired = self.delegations.keys().filter_map(|id| Some((current(id)?.input?, id)));
        let repeats = self.repeat_of.iter().filter(|(_, id)| current(id).is_some_and(|d| !d.answered));
        let best = paired.chain(repeats.map(|(n, id)| (*n, id))).max().map(|(n, id)| (n, id.clone()));
        let call = self.call_number;
        let Some((input, via)) = best else {
            if self.asked_at.get(turn).is_some_and(|a| a.0 == call) {
                self.asked_at.remove(turn);
            }
            return;
        };
        // A binding in the call that was live when a helper started proves that helper's owner; any other never does.
        for helper in self.helpers.values_mut() {
            if helper.spawn_turn == turn && helper.owner.is_none() && helper.owner_call == Some(call) {
                helper.owner = helper.owner_call.take();
            }
        }
        self.asked_at.insert(turn.to_owned(), (call, input, via));
    }

    // Helpers and their reports.

    /// A helper started: by the pet, or by a helper, which Pulse stops on sight. Its owner is fixed now, or later by a
    /// binding of its request in the call that was live when it started; never borrowed from another call.
    fn note_helper(&mut self, item: &Json, turn: Option<&str>, parent: Option<&str>, retired: Option<u64>) {
        let (Some("started"), Some(child), Some(turn)) =
            (item.get("kind").as_str(), item.get("agentThreadId").as_str(), turn)
        else {
            return;
        };
        if self.helpers.contains_key(child) {
            return;
        }
        let mut helper = Helper {
            path: item.get("agentPath").as_str().unwrap_or("helper").to_owned(),
            spawn_turn: turn.to_owned(),
            epoch: retired.unwrap_or(self.epoch),
            owner: None,
            owner_call: None,
            parent: parent.map(str::to_owned),
            current_turn: None,
            completed_turns: HashSet::new(),
            outcome: None,
            state: HelperState::Running,
            failed_reports: 0,
            stopping: parent.is_some() || retired.is_some() || self.stopped_turns.contains(turn),
        };
        // Once typed input joined the turn (or is joining), later helpers are chat only: which request they serve can't
        // be proven.
        if parent.is_none()
            && retired.is_none()
            && self.typed_pending == 0
            && !self.typed_into.contains(turn)
            && let Some(call) = self.first_asked.get(turn).copied()
        {
            let proven = self.asked_at.get(turn).is_some_and(|a| a.0 == call);
            *(if proven { &mut helper.owner } else { &mut helper.owner_call }) = Some(call);
        }
        self.helpers.insert(child.to_owned(), helper);
        for (method, p) in self.unclaimed.remove(child).unwrap_or_default() {
            self.helper_event(child, &method, &p);
        }
    }

    /// A helper's turn starts and ends, and helpers it starts: nothing else of a helper's reaches this conversation.
    fn helper_event(&mut self, thread: &str, method: &str, p: &Json) {
        let item = p.get("item");
        let starts_helper = item.get("type").as_str() == Some("subAgentActivity");
        let Some(helper) = self.helpers.get_mut(thread) else {
            if let Some(epoch) = self.retired_roots.get(thread).copied() {
                if starts_helper {
                    self.note_helper(item, p.get("turnId").as_str(), None, Some(epoch));
                }
            } else if (method.starts_with("turn/") || starts_helper)
                && (self.unclaimed.contains_key(thread) || self.unclaimed.len() < 4)
            {
                // A helper's first events can beat its registration on the pet's thread: keep a few, briefly.
                let events = self.unclaimed.entry(thread.to_owned()).or_default();
                events.push((method.to_owned(), p.clone()));
                events.drain(..events.len().saturating_sub(6));
            }
            return;
        };
        let turn = p.get("turn");
        match (method, turn.get("id").as_str()) {
            ("turn/started", Some(id)) => {
                if helper.completed_turns.contains(id) {
                    return;
                }
                if let Some(old) = helper.current_turn.replace(id.to_owned()).filter(|old| old != id) {
                    helper.completed_turns.insert(old);
                }
                if helper.stopping {
                    self.stop_helper_turn(thread, id);
                }
            }
            ("turn/completed", Some(id)) => {
                let first = helper.completed_turns.insert(id.to_owned());
                if !first || helper.current_turn.as_ref().is_some_and(|t| t != id) {
                    return;
                }
                helper.current_turn = None;
                let status = turn.get("status").as_str().unwrap_or("unknown");
                let last = talk::final_reply(turn).and_then(|i| str_of(i.get("text")));
                helper.outcome = Some((status.to_owned(), last));
                helper.failed_reports = 0;
                let (own, current) = (helper.parent.is_none(), helper.epoch == self.epoch);
                let stopped = helper.stopping && status == "interrupted";
                helper.state = if stopped || !own || !current { HelperState::Reported } else { HelperState::Finished };
                let name = helper.name().to_owned();
                if own {
                    helper.stopping = false;
                }
                if stopped && own {
                    // "Stopped" is said only when the helper's own end confirms it.
                    self.note(if current {
                        format!("Stopped helper {name}.")
                    } else {
                        format!("Stopped helper {name} from the previous conversation. (This note isn't saved.)")
                    });
                }
                if !current {
                    self.helpers.remove(thread);
                }
                self.report_if_idle(false);
            }
            ("item/started" | "item/completed", _) if starts_helper => {
                self.note_helper(item, p.get("turnId").as_str(), Some(thread), None);
            }
            _ => {}
        }
    }

    /// Asks every working helper to stop, or those a stopped turn of the pet's started, which also stops the ones it
    /// starts later. Work whose turn isn't known yet is stopped as soon as it is.
    fn stop_helpers(&mut self, started_in: Option<&str>) {
        if let Some(turn) = started_in {
            self.stopped_turns.insert(turn.to_owned());
        }
        let mut turns = Vec::new();
        for (thread, helper) in &mut self.helpers {
            if helper.is_working() && !helper.stopping && started_in.is_none_or(|t| t == helper.spawn_turn) {
                helper.stopping = true;
                turns.extend(helper.current_turn.clone().map(|turn| (thread.clone(), turn)));
            }
        }
        for (thread, turn) in turns {
            self.stop_helper_turn(&thread, &turn);
        }
    }

    fn stop_helper_turn(&mut self, thread: &str, turn: &str) {
        self.interrupt_turn(thread, turn, Then::StopHelper { thread: thread.to_owned(), turn: turn.to_owned() });
    }

    fn helper_not_stopped(&mut self, thread: &str, turn: &str, why: &str) {
        // Already ended: its own end settles it, as does work that has since ended or moved on.
        let Some(helper) = self.helpers.get_mut(thread).filter(|h| h.current_turn.as_deref() == Some(turn)) else {
            return;
        };
        if why.contains("no active turn") {
            return;
        }
        // A real failure, which Stop may try again. (A helper's own helper stays marked.)
        if helper.parent.is_none() {
            helper.stopping = false;
        }
        let name = helper.name().to_owned();
        if helper.epoch == self.epoch {
            self.status = Some(format!("Couldn't stop helper {name}: {why}"));
        } else {
            self.note(format!(
                "Couldn't stop helper {name} from the previous conversation ({why}); it may still be running. (This note isn't saved.)"
            ));
        }
    }

    /// Asks the pet to tell the person how finished helpers went, once the pet is free. One owner per report, so a call
    /// never hears a typed request's or another call's result; the live call's helpers go first.
    fn report_if_idle(&mut self, catch_up: bool) {
        if self.report_hold().is_some() {
            return;
        }
        let new = Report {
            seq: self.report_seq + 1,
            jobs: Vec::new(),
            owner: None,
            epoch: self.epoch,
            speak: true,
            sent: false,
            turn: None,
            superseded: false,
            stopped: false,
            asks: Vec::new(),
        };
        let due: Vec<VoiceAsk> =
            self.voice_asks.iter().filter(|a| self.settled_voice_turns.contains(&a.turn)).cloned().collect();
        if catch_up && !due.is_empty() && self.catch_up_hold().is_none() {
            self.report_seq += 1;
            self.catch_up_tried_at = Some(self.input_number);
            let asks = due.iter().map(|a| a.input).collect();
            self.report = Some(Report { owner: Some(self.call_number), asks, ..new });
            let words: Vec<String> = due.into_iter().map(|a| a.words).collect();
            return self.send_report(talk::catch_up_request(&words, &self.answered));
        }
        let ready = self
            .helpers
            .iter()
            .filter(|(_, h)| h.state == HelperState::Finished && h.epoch == self.epoch && h.parent.is_none());
        let Some((_, first)) = ready.clone().next() else { return };
        let live = self.realtime_active.then_some(self.call_number);
        let owner = if live.is_some() && ready.clone().any(|(_, h)| h.owner == live) { live } else { first.owner };
        let jobs: Vec<String> = ready.filter(|(_, h)| h.owner == owner).map(|(id, _)| id.clone()).collect();
        // Superseded or cut short once: one more spoken try, then the chat only.
        let speak = owner.is_some() && jobs.iter().all(|j| self.helpers[j].failed_reports <= 1);
        let input = talk::report_request(jobs.iter().map(|j| {
            let helper = &self.helpers[j];
            let (status, last) = helper.outcome.as_ref().map_or(("unknown", None), |(s, l)| (s, l.as_deref()));
            (helper.path.as_str(), status, last)
        }));
        for job in &jobs {
            if let Some(helper) = self.helpers.get_mut(job) {
                helper.state = HelperState::Reporting;
            }
        }
        self.report_seq += 1;
        self.report = Some(Report { jobs, owner, speak, ..new });
        self.send_report(input);
    }

    /// What holds back any report turn; `None` once the pet is free for one.
    fn report_hold(&self) -> Option<&'static str> {
        if self.report.is_some() {
            Some("a helper report is running")
        } else if self.reports_held {
            Some("held after Stop")
        } else if self.turn.is_some() || self.thinking {
            Some("work is running")
        } else if self.waiting_on_you {
            Some("a prompt is waiting")
        } else if self.thread.is_none() {
            Some("no conversation")
        } else {
            None
        }
    }

    fn call_quiet(&self) -> bool {
        self.realtime_active && self.realtime_requested && self.voice == VoiceState::Live && self.assembling.is_empty()
    }

    /// What else holds back a due catch-up; `None` once this input hasn't had its try and the call is quiet.
    fn catch_up_hold(&self) -> Option<&'static str> {
        if self.catch_up_tried_at == Some(self.input_number) {
            Some("already tried at this input")
        } else if self.call_quiet() {
            None
        } else if !(self.realtime_active && self.realtime_requested) {
            Some("no live call")
        } else if self.voice == VoiceState::Speaking {
            Some("the voice is speaking")
        } else if self.voice != VoiceState::Live {
            Some("the call isn't live")
        } else {
            Some("the owner is talking")
        }
    }

    /// Why a due catch-up isn't running, without a word of what was said; `None` when nothing is waiting.
    pub fn catch_up_blocker(&self) -> Option<&'static str> {
        let due = self.voice_asks.iter().any(|a| self.settled_voice_turns.contains(&a.turn));
        let running = self.report.as_ref().is_some_and(|r| !r.asks.is_empty());
        if due && !running { self.report_hold().or(self.catch_up_hold()) } else { None }
    }

    /// A catch-up waits for quiet after the last thing that happened, so it doesn't start as the person speaks.
    fn schedule_catch_up(&mut self) {
        if !self.voice_asks.is_empty() {
            self.after(QUIET, Timer::CatchUp);
        }
    }

    /// A paired, current request that hasn't been answered becomes one to catch up.
    fn record(&mut self, id: &str) {
        let Some(d) = self.delegations.get(id) else { return };
        let Some(input) = d.input else { return };
        if d.answered
            || self.delegated_in.get(id) != Some(&self.barriers)
            || self.voice_asks.iter().any(|a| a.delegation == id)
        {
            return;
        }
        let ask = VoiceAsk { input, turn: d.turn.clone(), words: d.text.clone(), delegation: id.to_owned() };
        self.voice_asks.push(ask);
        self.schedule_catch_up(); // its work may have finished already, with the call quiet
    }

    /// An answer went to the voice through this request: it, its utterance and every repeat of it are answered.
    fn answered_by(&mut self, id: &str) {
        if let Some(d) = self.delegations.get_mut(id) {
            d.answered = true;
            self.answered_inputs.extend(d.input);
        }
        self.answered_inputs.extend(self.repeat_of.iter().filter(|(_, d)| *d == id).map(|(n, _)| *n));
        let (done, left) = std::mem::take(&mut self.voice_asks).into_iter().partition(|a| a.delegation == id);
        self.voice_asks = left;
        let done: Vec<VoiceAsk> = done;
        self.answered.extend(done.into_iter().map(|a| a.words));
    }

    /// Everything that ends this call's catch-ups also ends what earlier requests the current turns answer.
    fn forget_asks(&mut self) {
        self.voice_asks.clear();
        self.settled_voice_turns.clear();
        self.barriers += 1;
        let turns: HashSet<String> = self.delegations.values().map(|d| d.turn.clone()).collect();
        for turn in turns {
            self.rebind(&turn);
        }
    }

    fn send_report(&mut self, input: String) {
        let Some(report) = &self.report else { return };
        let job = ReportJob {
            seq: report.seq,
            input,
            jobs: report.jobs.clone(),
            stop: self.stops,
            epoch: self.epoch,
            barrier: (!report.asks.is_empty()).then_some(self.barriers),
        };
        self.queue.push_back(Job::Report(job)); // the same queue as typed messages
        // At the next tick, after the lines already read: a turn that starts in the same instant wins.
        self.after(Duration::ZERO, Timer::NextJob);
    }

    fn report_current(&self, job: &ReportJob) -> bool {
        job.stop == self.stops && job.epoch == self.epoch && job.barrier.is_none_or(|b| b == self.barriers)
    }

    /// Checked again after waiting in line: anything newer wins, and the report waits for the next idle moment.
    fn start_report(&mut self, job: ReportJob) {
        let mine = self.report.as_ref().filter(|r| r.seq == job.seq && !r.superseded);
        let free = mine.is_some_and(|r| r.asks.is_empty() || (r.owner == Some(self.call_number) && self.call_quiet()))
            && self.report_current(&job)
            && self.turn.is_none()
            && !self.thinking
            && !self.waiting_on_you
            && self.thread.is_some();
        if !free {
            self.report_did_not_run(job.seq);
            return self.job_over();
        }
        if let Some(report) = &mut self.report {
            report.sent = true;
        }
        self.thinking = true;
        let params = obj([("threadId", self.thread.clone().into()), ("input", text_input(&job.input))]);
        self.request("turn/start", params, Then::Report(job));
    }

    fn report_answered(&mut self, job: ReportJob, result: Result<Json, Failure>) {
        let Some(accepted) = result.ok().and_then(|r| str_of(r.get("turn").get("id"))) else {
            if job.epoch == self.epoch {
                self.thinking = false;
            }
            self.report_did_not_run(job.seq);
            return self.job_over();
        };
        let mine = self.report.as_ref().is_some_and(|r| r.seq == job.seq);
        // Stop, New conversation, or for a catch-up any of its barriers, while Codex accepted it: stop that turn; it is
        // never shown (after Stop its helpers wait, held, for the person's next input).
        if !self.report_current(&job) {
            let thread = if job.epoch == self.epoch {
                if self.early_report_end.as_ref().is_some_and(|t| t.get("id").as_str() == Some(&accepted)) {
                    self.early_report_end = None;
                }
                if mine {
                    self.report = None;
                    self.jobs_wait_again(&job.jobs);
                }
                self.cancelled_reports.insert(accepted.clone());
                self.release_held_items();
                self.stop_helpers(Some(&accepted));
                self.thread.clone()
            } else {
                self.retired_roots.iter().find(|r| *r.1 == job.epoch).map(|r| r.0.clone())
            };
            return match thread {
                Some(thread) => self.interrupt_turn(&thread, &accepted, Then::JobOver),
                None => self.job_over(),
            };
        }
        self.report_turns.insert(accepted.clone());
        if let Some(report) = self.report.as_mut().filter(|_| mine) {
            report.turn = Some(accepted.clone());
            if !report.asks.is_empty() {
                self.catch_up_turns.insert(accepted.clone());
            }
        }
        self.release_held_items();
        self.job_over();
        // It may have ended already: settled now, and the next batch of finished helpers reports.
        if mine && let Some(early) = self.early_report_end.take_if(|t| t.get("id").as_str() == Some(&accepted)) {
            self.settle_turn(&early);
            self.report_if_idle(false);
        }
    }

    /// The report's start was answered, or never will be: held items show, the report's own through its filter; a
    /// cancelled report's, never.
    fn release_held_items(&mut self) {
        for held in std::mem::take(&mut self.held_items) {
            self.update_agent(&held.text, &held.item, &held.turn, held.completed, held.phase.as_deref(), held.asks);
        }
    }

    fn jobs_wait_again(&mut self, jobs: &[String]) {
        for job in jobs {
            if let Some(helper) = self.helpers.get_mut(job).filter(|h| h.state == HelperState::Reporting) {
                helper.state = HelperState::Finished;
            }
        }
    }

    /// A report that never started costs no try. A busy pet retries when its turn ends; one something newer superseded
    /// tries again after a moment, in case that never became a turn.
    fn report_did_not_run(&mut self, seq: u64) {
        let Some(mine) = self.report.take_if(|r| r.seq == seq) else { return };
        if !mine.sent && !mine.asks.is_empty() {
            self.catch_up_tried_at = None;
        }
        self.release_held_items();
        self.jobs_wait_again(&mine.jobs);
        if mine.superseded {
            self.after(Duration::from_secs(5), Timer::Report);
        }
    }

    /// A report turn ended. Spoken only if nothing newer came in, Stop wasn't pressed, the turn completed and its call
    /// is still live. One that didn't finish tries again: once more spoken, then in the chat; a third failure gives up.
    /// Stop costs no try.
    fn report_ended(&mut self, turn: &str, completed: bool) {
        let Some(mine) = self.report.take() else { return };
        if completed && !mine.superseded {
            for job in &mine.jobs {
                if let Some(helper) = self.helpers.get_mut(job).filter(|h| h.state == HelperState::Reporting) {
                    helper.state = HelperState::Reported;
                }
            }
            let this_call = mine.owner == Some(self.call_number) && mine.epoch == self.epoch;
            if !mine.stopped && mine.speak && this_call && self.can_speak() && self.submit_speech(turn) {
                let answered: Vec<String> = self
                    .voice_asks
                    .iter()
                    .filter(|a| mine.asks.contains(&a.input))
                    .map(|a| a.delegation.clone())
                    .collect();
                for delegation in answered {
                    self.answered_by(&delegation);
                }
            }
        } else if mine.stopped {
            self.jobs_wait_again(&mine.jobs);
        } else {
            for job in &mine.jobs {
                if let Some(helper) = self.helpers.get_mut(job).filter(|h| h.state == HelperState::Reporting) {
                    helper.failed_reports += 1;
                    helper.state =
                        if helper.failed_reports > 2 { HelperState::Reported } else { HelperState::Finished };
                }
            }
        }
    }

    /// Something new was said or typed: a report not yet spoken stands down, before its words reach Codex.
    fn supersede_report(&mut self) {
        if let Some(report) = self.report.as_mut().filter(|r| !r.superseded) {
            report.superseded = true;
            if !report.asks.is_empty() {
                self.catch_up_tried_at = None; // not a try: it goes again later
            }
        }
    }

    // Bubbles.

    fn add(&mut self, role: Role, text: String) -> u64 {
        let id = self.next_message;
        self.next_message += 1;
        self.messages.push(Message { id, role, text, live: false, source: None, caption: None });
        id
    }

    fn note(&mut self, text: String) {
        self.add(Role::Note, text);
    }

    fn insert_history(&mut self, mut history: Vec<Message>) {
        for message in &mut history {
            message.id = self.next_message;
            self.next_message += 1;
        }
        self.messages.splice(0..0, history);
    }

    fn set_message(&mut self, text: &str, role: Role, key: &str, live: bool, caption: Option<&'static str>) {
        if let Some(m) = self.messages.iter_mut().find(|m| m.source.as_deref() == Some(key)) {
            m.text = text.to_owned();
            m.live = live;
            m.caption = m.caption.or(caption); // a bubble that became a result keeps its first mark
            return;
        }
        self.add(role, text.to_owned());
        if let Some(m) = self.messages.last_mut() {
            m.live = live;
            m.source = Some(key.to_owned());
            m.caption = caption;
        }
    }

    fn finish_live(&mut self) {
        for m in &mut self.messages {
            m.live = false;
        }
    }
}
