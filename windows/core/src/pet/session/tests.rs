//! The session against a stand-in app-server that answers as the Mac's checks do (`Checks/CodexSessionChecks.swift`), on
//! a clock that only moves when a test says so.

mod catch_up;
mod helpers;
mod lifecycle;
mod recovery;
mod voice;
mod work_model;

use super::*;
use crate::pet::wire;
use crate::storage::tests::TempDir;

const MS: Duration = Duration::from_millis(1);
const MINUTE: Duration = Duration::from_secs(60);

fn json(text: &str) -> Json {
    Json::parse(text).unwrap()
}

fn list(items: impl IntoIterator<Item = Json>) -> Json {
    Json::Array(items.into_iter().collect())
}

fn with(mut object: Json, key: &str, value: impl Into<Json>) -> Json {
    object.set(key, value.into());
    object
}

fn agent(id: &str, text: &str, phase: Option<&str>) -> Json {
    obj([("id", id.into()), ("type", "agentMessage".into()), ("text", text.into()), ("phase", phase.into())])
}

fn final_item(id: &str, text: &str) -> Json {
    agent(id, text, Some("final_answer"))
}

fn user(id: &str, text: &str) -> Json {
    let content = obj([("type", "text".into()), ("text", text.into())]);
    obj([("id", id.into()), ("type", "userMessage".into()), ("content", list([content]))])
}

fn delegation(asked: &str) -> String {
    format!("<realtime_delegation>\n  <input>{asked}</input>\n</realtime_delegation>")
}

fn flush(said: &str) -> String {
    format!(
        "<realtime_delegation>\n  <source>transcript_tail_flush</source>\n  <input>{said}</input>\n</realtime_delegation>"
    )
}

#[derive(Clone, Debug)]
enum Event {
    Up,
    Line(Json),
    Log(String),
    Offer(u64),
    Ready(u64),
    Died(u64),
}

/// How the stand-in answers next; a test sets what it needs.
#[derive(Default)]
struct Fake {
    slow_start: Duration,
    /// One reply each, in order: a delay and the `config` (or an error).
    configs: VecDeque<(Duration, Result<Json, &'static str>)>,
    threads: VecDeque<Result<Json, &'static str>>,
    silent_reads: bool,
    next_thread: Option<&'static str>,
    start_model: Option<&'static str>,
    opened: Option<(&'static str, &'static str)>,
    start_delay: Duration,
    team_default: Option<&'static str>,
    team_saved: Option<String>,
    catalog: Option<&'static str>,
    model_switching: bool,
    refuse_effort: bool,
    reject_call: bool,
    silent_call: bool,
    die_next: bool,
    /// The voice host never answers by itself: its offer, or its devices.
    hold_offer: bool,
    hold_devices: bool,
    keep_calls_open: bool,
    hold_report: bool,
    early_end: bool,
    /// Work that arrives before the reply to its own `turn/start`: items, another turn's item, its end.
    before_reply: Option<(bool, bool, bool)>,
    hold_recovery: bool,
    join_turn: Option<&'static str>,
    helper_errors: HashMap<String, bool>,
    hold_interrupt: HashSet<String>,
    reports: u32,
    recoveries: u32,
    held: Vec<Event>,
}

struct Rig {
    s: Session,
    f: Fake,
    log: Vec<String>,
    cues: Vec<Cue>,
    now: Duration,
    due: Vec<(Duration, u64, Event)>,
    order: u64,
    running: bool,
    items: HashMap<String, Vec<Json>>,
    utterances: u32,
    _home: TempDir,
}

impl Rig {
    fn new() -> Rig {
        Rig::with(Saved::default())
    }

    fn with(saved: Saved) -> Rig {
        let home = TempDir::new("pet");
        Rig {
            s: Session::new(saved, home.0.join("codex-pet"), "1.0", || true),
            f: Fake::default(),
            log: Vec::new(),
            cues: Vec::new(),
            now: Duration::ZERO,
            due: Vec::new(),
            order: 0,
            running: false,
            items: HashMap::new(),
            utterances: 0,
            _home: home,
        }
    }

    fn continuing(thread: &str) -> Rig {
        Rig::with(Saved { thread: Some(thread.into()), ..Saved::default() })
    }

    /// A conversation with a call live in it.
    fn on_call() -> Rig {
        let mut r = Rig::new();
        r.call();
        r
    }

    fn call(&mut self) {
        self.settle(); // an ended call's close lands first
        self.s.start_voice();
        self.settle();
        assert_eq!(self.s.voice(), VoiceState::Live, "a call goes live ({:?})", self.s.status());
    }

    fn redial(&mut self) {
        self.s.stop_voice();
        self.call();
    }

    fn speaking(&mut self, on: bool) {
        self.s.voice_speaking(self.s.attempt, on);
    }

    // Time.

    fn settle(&mut self) {
        self.pass(150 * MS);
        self.pass(150 * MS);
    }

    fn pass(&mut self, wait: Duration) {
        let end = self.now + wait;
        loop {
            self.flush();
            let event = self.due.iter().map(|d| (d.0, d.1)).min();
            let next = event.map(|e| e.0).into_iter().chain(self.s.next_deadline()).min();
            let Some(next) = next.filter(|n| *n <= end) else { break };
            self.now = self.now.max(next);
            match event.filter(|e| e.0 <= self.now) {
                Some((_, order)) => {
                    let at = self.due.iter().position(|d| d.1 == order).unwrap();
                    let event = self.due.remove(at).2;
                    self.happen(event);
                }
                None => self.s.tick(self.now),
            }
        }
        self.now = end;
        self.s.tick(end);
        self.flush();
    }

    fn later(&mut self, wait: Duration, event: Event) {
        self.order += 1;
        self.due.push((self.now + wait, self.order, event));
    }

    fn happen(&mut self, event: Event) {
        match event {
            Event::Up => self.s.server_up(),
            Event::Line(line) => self.s.line(&wire(&line)),
            Event::Log(line) => self.log.push(line),
            Event::Offer(call) => self.s.voice_offer(call, Ok("fixture-offer".into())),
            Event::Ready(call) => self.s.voice_ready(call),
            Event::Died(call) => self.s.voice_failed(call, "The voice helper stopped.".into(), true),
        }
    }

    fn flush(&mut self) {
        for what in self.s.drain() {
            match what {
                Do::StartServer => {
                    self.log.push("spawn".into());
                    self.running = true;
                    self.later(Duration::ZERO, Event::Up);
                }
                Do::StopServer => self.server_gone(),
                Do::Write(frame) => {
                    assert!(self.running, "nothing is written to a stopped server");
                    self.serve(&frame);
                }
                Do::Save => self.log.push("save".into()),
                Do::Cue(cue) => self.cues.push(cue),
                Do::VoiceOffer { call, muted } => {
                    self.log.push(format!("voice:open:{muted}"));
                    if !self.f.hold_offer {
                        self.later(Duration::ZERO, Event::Offer(call));
                    }
                }
                Do::VoiceAnswer { call, sdp } => {
                    if !self.f.hold_devices {
                        self.later(Duration::ZERO, Event::Ready(call));
                    }
                    if sdp == "die-after-devices" {
                        self.later(20 * MS, Event::Died(call));
                    }
                }
                Do::VoiceMuted(muted) => self.log.push(format!("voice:muted:{muted}")),
                Do::VoiceClose => {
                    self.log.push("voice:close".into());
                    self.due.retain(|d| !matches!(d.2, Event::Offer(_) | Event::Ready(_) | Event::Died(_)));
                }
            }
        }
    }

    fn server_gone(&mut self) {
        self.running = false;
        self.due.retain(|d| matches!(d.2, Event::Offer(_) | Event::Ready(_) | Event::Died(_)));
        self.f.held.clear();
    }

    /// The app-server dies.
    fn lose_server(&mut self) {
        self.flush();
        self.server_gone();
        self.s.server_closed();
    }

    fn release(&mut self) {
        assert!(!self.f.held.is_empty(), "a reply is held");
        for event in std::mem::take(&mut self.f.held) {
            self.later(Duration::ZERO, event);
        }
        self.settle();
    }

    // What the server heard.

    fn count(&self, prefix: &str) -> usize {
        self.log.iter().filter(|l| l.starts_with(prefix)).count()
    }

    fn has(&self, line: &str) -> bool {
        self.log.iter().any(|l| l == line)
    }

    fn last(&self, prefix: &str) -> &str {
        self.log.iter().rev().find_map(|l| l.strip_prefix(prefix)).unwrap_or("nothing")
    }

    fn all(&self, prefix: &str) -> Vec<String> {
        self.log.iter().filter_map(|l| l.strip_prefix(prefix)).map(str::to_owned).collect()
    }

    fn spoken(&self) -> Vec<String> {
        self.all("speech:")
    }

    fn reports(&self) -> usize {
        self.count("report:")
    }

    fn shown(&self, text: &str) -> Option<&Message> {
        self.s.messages().iter().rfind(|m| m.text == text)
    }

    fn caption(&self, text: &str) -> Option<&'static str> {
        self.shown(text).unwrap_or_else(|| panic!("{text:?} shows")).caption
    }

    fn texts(&self) -> Vec<&str> {
        self.s.messages().iter().map(|m| m.text.as_str()).collect()
    }

    // What the server says.

    fn on(&mut self, thread: &str, method: &str, params: Json) {
        let params = with(params, "threadId", thread);
        self.s.line(&wire(&obj([("method", method.into()), ("params", params)])));
    }

    fn notify(&mut self, method: &str, params: Json) {
        self.on("fixture-thread", method, params);
    }

    fn turn_starts(&mut self, turn: &str) {
        self.notify("turn/started", obj([("turn", obj([("id", turn.into())]))]));
    }

    fn item(&mut self, method: &str, turn: &str, item: Json) {
        self.notify(method, obj([("turnId", turn.into()), ("item", item)]));
    }

    fn delta(&mut self, turn: &str, item: &str, text: &str) {
        let params = obj([("turnId", turn.into()), ("itemId", item.into()), ("delta", text.into())]);
        self.notify("item/agentMessage/delta", params);
    }

    /// A public final reply arrives; `finish` carries it again, as the protocol does.
    fn result(&mut self, turn: &str, text: &str) {
        let item = final_item(&format!("f-{turn}"), text);
        self.items.insert(turn.into(), vec![item.clone()]);
        self.item("item/completed", turn, item);
    }

    fn finish(&mut self, turn: &str) {
        self.finish_as(turn, "completed");
    }

    fn finish_as(&mut self, turn: &str, status: &str) {
        let items = self.items.get(turn).cloned().unwrap_or_default();
        self.finish_with(turn, status, items);
    }

    fn finish_with(&mut self, turn: &str, status: &str, items: Vec<Json>) {
        let turn = obj([("id", turn.into()), ("status", status.into()), ("items", list(items))]);
        self.notify("turn/completed", obj([("turn", turn)]));
    }

    fn done(&mut self, turn: &str, text: &str) {
        self.result(turn, text);
        self.finish(turn);
    }

    /// One event of this call's transcript of the person.
    fn heard(&mut self, id: &str, text: &str, done: bool) {
        let method = if done { "thread/realtime/item/completed" } else { "thread/realtime/item/started" };
        let text = if done { text } else { "" };
        let item = obj([
            ("id", id.into()),
            ("type", "transcriptSegment".into()),
            ("role", "user".into()),
            ("text", text.into()),
        ]);
        self.notify(method, obj([("item", item)]));
    }

    /// Starts empty and streams its first word, as live speech does.
    fn begin(&mut self, text: &str) -> String {
        self.utterances += 1;
        let id = format!("said-{}", self.utterances);
        self.heard(&id, text, false);
        let first = text.split(' ').next().unwrap();
        let params = obj([("itemId", id.as_str().into()), ("delta", first.into())]);
        self.notify("thread/realtime/item/transcript/delta", params);
        id
    }

    fn said(&mut self, text: &str) -> String {
        let id = self.begin(text);
        self.heard(&id, text, true);
        id
    }

    /// The voice hands a request to a turn that runs already.
    fn delegate_into(&mut self, turn: &str, asked: &str) {
        self.item("item/started", turn, user(&format!("u-{turn}-{}", asked.len()), &delegation(asked)));
    }

    fn delegate(&mut self, turn: &str, asked: &str) {
        self.turn_starts(turn);
        self.delegate_into(turn, asked);
    }

    /// Said, then handed over.
    fn ask(&mut self, turn: &str, asked: &str) {
        self.said(asked);
        self.delegate(turn, asked);
    }

    fn spawn_on(&mut self, thread: &str, turn: &str, child: &str, path: &str) {
        let item = obj([
            ("type", "subAgentActivity".into()),
            ("id", format!("spawn-{child}").into()),
            ("kind", "started".into()),
            ("agentThreadId", child.into()),
            ("agentPath", path.into()),
        ]);
        for method in ["item/started", "item/completed"] {
            self.on(thread, method, obj([("turnId", turn.into()), ("item", item.clone())]));
        }
    }

    fn spawn(&mut self, turn: &str, child: &str) {
        self.spawn_on("fixture-thread", turn, child, &format!("/root/{child}"));
    }

    fn child_starts(&mut self, child: &str, turn: &str) {
        self.on(child, "turn/started", obj([("turn", obj([("id", turn.into())]))]));
    }

    fn child_ends(&mut self, child: &str, turn: &str, status: &str, text: Option<&str>) {
        let items = list(text.map(|t| final_item(&format!("cf-{turn}"), t)));
        let turn = obj([("id", turn.into()), ("status", status.into()), ("items", items)]);
        self.on(child, "turn/completed", obj([("turn", turn)]));
    }

    /// A voice request whose helper starts; the pet is free again.
    fn helper_job(&mut self, turn: &str, child: &str, work: &str) {
        self.ask(turn, &format!("Please do {turn}"));
        self.spawn(turn, child);
        self.child_starts(child, work);
        self.finish(turn);
    }

    // The stand-in.

    fn send(&mut self, wait: Duration, line: Json) {
        self.later(wait, Event::Line(line));
    }

    fn reply(&mut self, wait: Duration, id: &Json, result: Json) {
        self.send(wait, obj([("id", id.clone()), ("result", result)]));
    }

    fn refuse(&mut self, id: &Json, why: &str) {
        self.send(Duration::ZERO, obj([("id", id.clone()), ("error", obj([("message", why.into())]))]));
    }

    fn tell(&mut self, wait: Duration, thread: &str, method: &str, params: Json) {
        let params = with(params, "threadId", thread);
        self.send(wait, obj([("method", method.into()), ("params", params)]));
    }

    fn serve(&mut self, m: &Json) {
        const NOW: Duration = Duration::ZERO;
        let (id, p) = (m.get("id"), m.get("params"));
        let text = |key: &str| p.get(key).as_str().unwrap_or_default().to_owned();
        let Some(method) = m.get("method").as_str() else {
            let what = if m.get("error").is_null() { m.get("result") } else { m.get("error") };
            self.log.push(format!("answer:{}:{}", wire(id), wire(what)));
            return;
        };
        let thread = text("threadId");
        match method {
            "initialize" => {
                assert_eq!(p.get("clientInfo").get("name").as_str(), Some("pulse"));
                assert_eq!(p.get("capabilities").get("experimentalApi").as_bool(), Some(true));
                self.reply(self.f.slow_start, id, obj([]));
            }
            "initialized" => {}
            "model/list" => self.models(id, p),
            "config/read" => {
                self.log.push("config-read".into());
                if self.f.silent_reads {
                    return;
                }
                match self.f.configs.pop_front().unwrap_or((NOW, Ok(obj([])))) {
                    (wait, Ok(config)) => self.reply(wait, id, obj([("config", config)])),
                    (_, Err(why)) => self.refuse(id, why),
                }
            }
            "thread/read" => {
                self.log.push(format!("read:{thread}"));
                if self.f.silent_reads {
                    return;
                }
                let team = thread == "saved-team-thread";
                let effort = self.f.team_saved.clone().unwrap_or("high".into());
                let own = obj([
                    ("model", team.then_some("team-model").into()),
                    ("reasoningEffort", team.then_some(effort).into()),
                ]);
                match self.f.threads.pop_front().unwrap_or(Ok(own)) {
                    Ok(read) => self.reply(NOW, id, obj([("thread", read)])),
                    Err(why) => self.refuse(id, why),
                }
            }
            "thread/start" | "thread/resume" => self.open(method, id, p),
            "thread/turns/list" => {
                self.log.push(format!("turns:{}", text("cursor")));
                let turn = obj([
                    ("id", "t0".into()),
                    ("items", list([user("u0", "First thing today"), agent("a0", "Noted.", None)])),
                ]);
                self.reply(NOW, id, obj([("data", list([turn])), ("nextCursor", Json::Null)]));
            }
            "thread/settings/update" => {
                let (model, effort) = (text("model"), text("effort"));
                self.log.push(format!("settings:{model}:{effort}"));
                if model.is_empty() && self.f.refuse_effort || model == "fixture-model" && effort == "low" {
                    return self.refuse(id, "fixture refusal");
                }
                let model = if model.is_empty() { self.f.start_model.unwrap_or("fixture-model").into() } else { model };
                self.reply(NOW, id, obj([]));
                let settings = obj([("model", model.into()), ("effort", effort.into())]);
                self.tell(NOW, &thread, "thread/settings/updated", obj([("threadSettings", settings)]));
            }
            "turn/start" => self.turn(id, &thread, p),
            "turn/interrupt" => self.interrupted(id, &thread, &text("turnId")),
            "thread/realtime/appendSpeech" => {
                self.log.push(format!("speech:{}", text("text")));
                if text("text") == "Refuse this." {
                    return self.refuse(id, "fixture refusal");
                }
                self.reply(NOW, id, obj([]));
            }
            "thread/realtime/start" => self.start_call(id, &thread, p),
            "thread/realtime/stop" => {
                self.log.push("realtime/stop".into());
                self.reply(NOW, id, obj([]));
                if !self.f.keep_calls_open {
                    self.later(150 * MS, Event::Log("realtime/closed".into()));
                    self.tell(150 * MS, &thread, "thread/realtime/closed", obj([("reason", "requested".into())]));
                }
            }
            _ => panic!("the pet never asks for {method}"),
        }
    }

    fn models(&mut self, id: &Json, p: &Json) {
        let cursor = p.get("cursor").as_str();
        assert_eq!(p.get("includeHidden").as_bool(), Some(true));
        self.log.push(format!("models:{}", cursor.unwrap_or("first")));
        let mode = self.f.catalog;
        let model = |id: &str, name: &str, efforts: &[&str], default: Option<&str>, helpers: bool, hidden: bool| {
            let is_default = match mode {
                None => id == "fixture-model",
                Some("ambiguous") => matches!(id, "fixture-model" | "team-model"),
                Some("none") => false,
                Some(_) => id == "team-model",
            };
            let efforts = list(efforts.iter().map(|e| obj([("reasoningEffort", (*e).into())])));
            obj([
                ("model", id.into()),
                ("displayName", name.into()),
                ("hidden", (hidden || mode == Some("hidden") && id == "team-model").into()),
                ("isDefault", is_default.into()),
                ("defaultReasoningEffort", default.into()),
                ("supportedReasoningEfforts", efforts),
                ("multiAgentVersion", helpers.then_some("v2").into()),
            ])
        };
        let mut efforts = vec!["low", "medium", "high"];
        if self.f.model_switching {
            efforts.push("ultra");
        }
        if mode == Some("unsupported-effort") {
            efforts.retain(|e| *e != "high");
        }
        let default = (mode != Some("missing-effort")).then_some(self.f.team_default.unwrap_or("low"));
        let two = &["low", "high"];
        let mut data = vec![
            model("fixture-model", "Fixture", two, Some("low"), false, false),
            model("fast-model", "Fast", two, Some("low"), false, false),
            model("secret-model", "Hidden", two, Some("low"), false, true),
            model("team-model", "Team", &efforts, default, true, false),
            model("plain-model", "Plain", &efforts, Some("low"), false, false),
        ];
        if self.f.model_switching {
            data.push(model("small-team", "Small team", &efforts[..3], default, true, false));
            data.push(model("compatible-team", "Compatible team", &efforts, default, true, false));
        }
        let mut next = None;
        if mode.is_some() {
            let rest = data.split_off(2);
            match cursor {
                None => next = Some("catalog-page-2"),
                Some(_) => data = rest,
            }
        }
        self.reply(Duration::ZERO, id, obj([("data", list(data)), ("nextCursor", next.into())]));
    }

    fn open(&mut self, method: &str, id: &Json, p: &Json) {
        let config = p.get("config");
        for off in [
            "skills.include_instructions",
            "features.goals",
            "features.image_generation",
            "features.sleep_tool",
            "plugins.ponytail@ponytail.enabled",
        ] {
            assert_eq!(config.get(off).as_bool(), Some(false), "every open carries the trim {off}");
        }
        let hint = config.get("features.multi_agent_v2.multi_agent_mode_hint_text").as_str().unwrap();
        assert!(hint.starts_with(talk::HELPER_RULE), "every open carries the helper rule");
        let effort = str_of(config.get("model_reasoning_effort"));
        let keys = config.members().unwrap().len();
        assert_eq!(
            keys,
            6 + usize::from(effort.is_some()),
            "and overrides nothing else, web search and hooks included"
        );
        assert_eq!(p.get("approvalPolicy").as_str(), Some("on-request"));
        assert_eq!(p.get("approvalsReviewer").as_str(), Some("auto_review"));
        assert_eq!(p.get("sandbox").as_str(), Some("workspace-write"));
        assert!(p.get("runtimeWorkspaceRoots").is_null(), "no extra folder is granted");
        let helpers = hint.split_once("Pass reasoning_effort \"").map_or("", |h| h.1.split('"').next().unwrap());
        let model = p.get("model").as_str();
        let talk = effort.clone().unwrap_or_default();
        let created = ("createdAt", 1_790_000_000.0.into());
        if method == "thread/start" {
            self.log.push("thread".into());
            self.log.push(format!("start:{}:{talk}:{helpers}", model.unwrap_or_default()));
            if talk == "refused" {
                return self.refuse(id, "fixture refusal");
            }
            let mut runs = model.or(self.f.start_model).unwrap_or("fixture-model").to_owned();
            let own = self.f.team_default.filter(|_| runs == "team-model").unwrap_or("medium");
            let mut at = effort.unwrap_or(own.to_owned());
            if let Some((model, effort)) = self.f.opened {
                (runs, at) = (model.into(), effort.into());
            }
            let thread = obj([("id", self.f.next_thread.unwrap_or("fixture-thread").into()), created]);
            let opened = obj([
                ("thread", thread),
                ("model", runs.into()),
                ("reasoningEffort", at.into()),
                ("cwd", p.get("cwd").clone()),
            ]);
            let wait = std::mem::take(&mut self.f.start_delay);
            return self.reply(wait, id, opened);
        }
        let saved = p.get("threadId").as_str().unwrap();
        let reconnect = p.get("excludeTurns").as_bool() == Some(true);
        self.log.push(format!("resume:{saved}:{}", if reconnect { "reconnect" } else { "history" }));
        self.log.push(format!("resume-as:{}:{talk}:{helpers}", model.unwrap_or_default()));
        let mut opened = obj([("thread", obj([("id", saved.into()), created])), ("cwd", p.get("cwd").clone())]);
        match saved {
            "missing-thread" => return self.refuse(id, "no rollout found"),
            "other-thread" => opened.set("thread", obj([("id", "someone-elses".into())])),
            "saved-team-thread" => {
                // The thread saves the effort it runs at.
                let runs = effort.or(self.f.team_saved.take()).unwrap_or("high".into());
                self.f.team_saved = Some(runs.clone());
                opened.set("model", model.unwrap_or("team-model").into());
                opened.set("reasoningEffort", runs.into());
            }
            "tools-only" => opened.set(
                "initialTurnsPage",
                json(
                    r#"{"data":[{"id":"t9","items":[{"type":"commandExecution","id":"c9"}]}],"nextCursor":"earlier"}"#,
                ),
            ),
            _ => {
                opened.set("model", "resumed-model".into());
                let turn = |id: &str, items: Vec<Json>| obj([("id", id.into()), ("items", list(items))]);
                let newest = turn(
                    "t2",
                    vec![
                        user("q2", &delegation("Open my inbox")),
                        json(r#"{"type":"commandExecution","id":"c"}"#),
                        agent("a2", "Opening it now", Some("commentary")),
                        agent("a3", "[ANALYSIS] private check", None),
                        agent("a4", "Done.", None),
                    ],
                );
                let handoff =
                    turn("t1b", vec![user("q1b", &flush("The call ended.")), agent("a1b", "Talk soon.", None)]);
                let older = turn(
                    "t1",
                    vec![
                        user("q1", "What's due today?"),
                        agent("a0", "Let me look", Some("commentary")),
                        agent("a1", "Two bills.", None),
                    ],
                );
                if !reconnect {
                    let page = obj([("data", list([newest, handoff, older])), ("nextCursor", "earlier".into())]);
                    opened.set("initialTurnsPage", page);
                }
            }
        }
        self.reply(Duration::ZERO, id, opened);
    }

    fn turn(&mut self, id: &Json, thread: &str, p: &Json) {
        const NOW: Duration = Duration::ZERO;
        let text = p.get("input").items()[0].get("text").as_str().unwrap().to_owned();
        if text == "fixture refuses this" {
            return self.refuse(id, "fixture refusal");
        }
        let report = text.starts_with("<pulse_helper_report>");
        let recovery = text.starts_with("<pulse_voice_recovery>");
        let turn = if report {
            self.f.reports += 1;
            self.log.push(format!("report:{text}"));
            format!("report-{}", self.f.reports)
        } else if recovery {
            self.f.recoveries += 1;
            self.log.push(format!("recovery:{text}"));
            format!("recovery-{}", self.f.recoveries)
        } else {
            self.log.push(format!("turn/start:{text}"));
            if let Some(joined) = self.f.join_turn.take() {
                return self.reply(NOW, id, obj([("turn", obj([("id", joined.into())]))]));
            }
            "fixture-turn".into()
        };
        let named = || obj([("turn", obj([("id", turn.as_str().into())])), ("turnId", turn.as_str().into())]);
        let in_turn = |item: Json| obj([("turnId", turn.as_str().into()), ("item", item)]);
        let accepted = obj([("id", id.clone()), ("result", named())]);
        let ended = |items: Vec<Json>| {
            let ended = obj([("id", turn.as_str().into()), ("status", "completed".into()), ("items", list(items))]);
            obj([("turn", ended)])
        };
        if text == "review held predecessor" {
            self.tell(NOW, thread, "turn/started", named());
            self.tell(NOW, thread, "turn/completed", ended(vec![]));
            return self.f.held.push(Event::Line(accepted));
        }
        if !report && !recovery {
            let wait = if text == "slow acknowledgement" { 300 * MS } else { NOW };
            self.send(wait, accepted);
            self.tell(wait, thread, "turn/started", named());
            return self.tell(
                wait,
                thread,
                "item/started",
                json(r#"{"item":{"id":"fixture-item","type":"reasoning"}}"#),
            );
        }
        if let Some((items, other, end)) = self.f.before_reply.take() {
            // Its work beats the reply to its start, which stays held.
            let result = final_item("early-result", "Early result.");
            self.tell(NOW, thread, "turn/started", named());
            if items {
                let private = "PRIVATE COMMENTARY";
                let delta =
                    obj([("turnId", turn.as_str().into()), ("itemId", "private".into()), ("delta", private.into())]);
                self.tell(NOW, thread, "item/agentMessage/delta", delta);
                self.tell(NOW, thread, "item/completed", in_turn(agent("private", private, Some("commentary"))));
                self.tell(NOW, thread, "item/completed", in_turn(result.clone()));
            }
            if other {
                let item = final_item("other-result", "Other turn text.");
                self.tell(NOW, thread, "item/completed", obj([("turnId", "other-early".into()), ("item", item)]));
            }
            if end {
                self.tell(NOW, thread, "turn/completed", ended(vec![result]));
            }
            self.f.held.push(Event::Line(accepted));
        } else if std::mem::take(if report { &mut self.f.hold_report } else { &mut self.f.hold_recovery }) {
            let started = with(named(), "threadId", thread);
            let started = obj([("method", "turn/started".into()), ("params", started)]);
            self.f.held.extend([Event::Line(accepted), Event::Line(started)]);
        } else if report && std::mem::take(&mut self.f.early_end) {
            self.tell(NOW, thread, "turn/started", named());
            self.tell(NOW, thread, "turn/completed", ended(vec![final_item("early-final", "Reported early.")]));
            self.send(NOW, accepted);
        } else {
            self.send(NOW, accepted);
            self.tell(NOW, thread, "turn/started", named());
        }
    }

    fn interrupted(&mut self, id: &Json, thread: &str, turn: &str) {
        self.log.push(format!("interrupt:{thread}:{turn}"));
        let interrupted = json(&format!(r#"{{"turn":{{"id":"{turn}","status":"interrupted","items":[]}}}}"#));
        if thread.starts_with("helper-") {
            if let Some(hold) = self.f.helper_errors.remove(thread) {
                let error = obj([("message", "fixture transient failure".into())]);
                let error = Event::Line(obj([("id", id.clone()), ("error", error)]));
                if hold {
                    return self.f.held.push(error);
                }
                return self.later(Duration::ZERO, error);
            }
            if thread == "helper-ended" {
                return self.refuse(id, "no active turn to interrupt");
            }
            self.reply(Duration::ZERO, id, obj([]));
            return self.tell(30 * MS, thread, "turn/completed", interrupted);
        }
        if self.f.hold_interrupt.remove(turn) {
            return self.reply(Duration::ZERO, id, obj([]));
        }
        if !["fixture-turn", "report-", "recovery-"].iter().any(|known| turn.starts_with(known)) {
            return self.refuse(id, "missing or incorrect turn identity");
        }
        self.reply(Duration::ZERO, id, obj([]));
        self.tell(Duration::ZERO, thread, "turn/completed", interrupted);
    }

    fn start_call(&mut self, id: &Json, thread: &str, p: &Json) {
        const NOW: Duration = Duration::ZERO;
        assert_eq!(p.get("clientManagedHandoffs").as_bool(), Some(true), "Pulse hands the voice its results");
        assert_eq!(p.get("includeStartupContext").as_bool(), Some(true));
        assert_eq!(p.get("flushTranscriptTailOnSessionEnd").as_bool(), Some(false));
        assert_eq!(p.get("version").as_str(), Some("v3"));
        assert_eq!(p.get("voice").as_str(), Some("cove"));
        assert!(p.get("prompt").is_null(), "Codex's own voice prompt stays");
        let first = p.get("initialItems").items();
        assert_eq!(first[0].get("role").as_str(), Some("developer"));
        assert_eq!(first[0].get("text").as_str(), Some(talk::VOICE_NOTE));
        if let Some(away) = first.get(1) {
            assert_eq!(away.get("role").as_str(), Some("user"), "quoted results never get a developer's authority");
        }
        let away = first.get(1).and_then(|i| i.get("text").as_str()).unwrap_or_default();
        self.log.push(format!("away:{away}"));
        if std::mem::take(&mut self.f.reject_call) {
            self.log.push("realtime/rejected".into());
            return self.refuse(id, "fixture rejection");
        }
        self.log.push("realtime/start".into());
        if std::mem::take(&mut self.f.silent_call) {
            return;
        }
        let sdp = if std::mem::take(&mut self.f.die_next) { "die-after-devices" } else { "fixture-answer" };
        self.reply(NOW, id, obj([]));
        self.tell(NOW, thread, "thread/realtime/started", obj([]));
        self.tell(NOW, thread, "thread/realtime/sdp", obj([("sdp", sdp.into())]));
    }
}
