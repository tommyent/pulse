//! How full an idle agent's context is, read from the agent's own session data on this PC, and the question a waiting
//! Codex agent asks. Ported from `Sources/Pulse/AgentContext.swift`. Rex's status carries neither, so each app is read its
//! own way, and only where the pane leads to one session with certainty:
//!
//! - Claude Code notes each running session under its process number (`sessions/<pid>.json`); the session's transcript
//!   ends with the tokens of its last reply. It doesn't say how large the model's context is, so Claude's shows as
//!   tokens, not as a percentage.
//! - Codex keeps its session file open while it runs; the file's token counts name the model's context size.
//! - Grok keeps its session's event log open; `signals.json` beside it holds the tokens and the context size.
//! - Antigravity: nothing known to read.
//!
//! Nothing is shown for an agent on another PC, for one whose process has gone (or whose process number now belongs to
//! something started later), or when the process leads to no session or to more than one.

use super::processes::Processes;
use super::{Agent, App, Kind};
use crate::json::Json;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The agents' own folders: `.claude`, `.codex` and `.grok`, wherever their settings put them (`ProviderEnv`).
#[derive(Clone, Debug)]
pub struct Homes {
    pub claude: PathBuf,
    pub codex: PathBuf,
    pub grok: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgentContext {
    pub tokens: u64,
    /// `None` when the session data doesn't say how large the model's context is.
    pub window: Option<u64>,
}

const SHORT: u64 = 512 << 10;
const LONG: u64 = 4 << 20;

impl AgentContext {
    /// "Context 71%", or "Context 719k tokens" where only the tokens are known. Rounded down, as Grok rounds its own.
    pub fn text(&self) -> String {
        let t = self.tokens;
        match self.window {
            Some(window) if window > 0 => format!("Context {}%", (t.saturating_mul(100) / window).min(100)),
            _ if t >= 1_000_000 => format!("Context {}.{}M tokens", t / 1_000_000, t % 1_000_000 / 100_000),
            _ if t >= 1000 => format!("Context {}k tokens", t / 1000),
            _ => format!("Context {t} tokens"),
        }
    }

    pub fn read(agent: &Agent, homes: &Homes, processes: &Processes) -> Option<AgentContext> {
        let pid = process(agent, processes)?;
        match agent.app {
            App::Claude => {
                let record = std::fs::read(homes.claude.join("sessions").join(format!("{pid}.json"))).ok()?;
                let transcript = claude_transcript(&claude_session(&record, pid)?, homes)?;
                // a reply's line is usually near the end; one long tool result can push it further back
                [SHORT, LONG].iter().find_map(|bytes| claude_context(&tail(&transcript, *bytes)?.0))
            }
            App::Codex => codex_context(&tail(&codex_session(pid, homes, processes)?, SHORT)?.0),
            App::Grok => {
                let logs = files_under(&homes.grok.join("sessions"), &|name| name == "events.jsonl");
                match (processes.open_files)(pid, &logs).as_slice() {
                    [log] => grok_context(&std::fs::read(log.with_file_name("signals.json")).ok()?),
                    _ => None,
                }
            }
            App::Antigravity => None,
        }
    }
}

/// Which idle agents' context has been looked for. Each is read once for its idle spell, found or not: at rest neither
/// its context nor the reason nothing was found changes, and a miss costs megabytes of transcript.
#[derive(Clone, Debug, Default)]
pub struct ContextReads {
    /// Block → local process and the idle spell already read.
    spells: HashMap<String, (App, u32, SystemTime)>,
}

impl ContextReads {
    fn spell(a: &Agent) -> Option<(App, u32, SystemTime)> {
        (a.host.is_empty() && a.since_known).then_some((a.app, a.pid?, a.since?))
    }

    /// Forgets the agents that are no longer idle, or went idle anew, and returns the ones still to read: on this PC,
    /// with a process and a time to check it by.
    pub fn wanted(&mut self, idle: &[Agent]) -> Vec<Agent> {
        self.spells.retain(|id, spell| idle.iter().any(|a| a.id == *id && Self::spell(a) == Some(*spell)));
        idle.iter().filter(|a| Self::spell(a).is_some() && !self.covers(&a.id)).cloned().collect()
    }

    /// Whether a number read earlier still belongs to the agent's idle spell.
    pub fn covers(&self, id: &str) -> bool {
        self.spells.contains_key(id)
    }

    pub fn read(&mut self, agent: &Agent) {
        if let Some(spell) = Self::spell(agent) {
            self.spells.insert(agent.id.clone(), spell);
        }
    }
}

/// The process that reported the agent's status, on this PC and still running: one started after the report only shares
/// its number. Only with a start the agent's time can vouch for (`since_known`): when Pulse first saw a state from a
/// snapshot without Rex's time, a process started between the report and that sighting would pass.
pub(super) fn process(agent: &Agent, processes: &Processes) -> Option<u32> {
    let (pid, since) = (agent.pid?, agent.since?);
    let vouched = agent.host.is_empty() && agent.since_known;
    (vouched && (processes.started)(pid)? <= since).then_some(pid)
}

// What a waiting Codex agent asks

/// The question a Codex agent on this PC waits on, which Codex doesn't tell Rex, read from its own session file and tied
/// to the pane as its context is. Only for a question: an approval's reason and its command are never read. `None`
/// whenever it can't be told with certainty.
pub fn codex_asks(agent: &Agent, homes: &Homes, processes: &Processes) -> Option<String> {
    if agent.app != App::Codex || !agent.blocked || agent.kind != Some(Kind::Question) {
        return None;
    }
    let file = codex_session(process(agent, processes)?, homes, processes)?;
    // the end of the file, and once more a longer one when the current turn began before it
    for bytes in [SHORT, LONG] {
        let (data, whole) = tail(&file, bytes)?;
        if whole || codex_turn_edge(&data) {
            return codex_pending(&data, agent.kind);
        }
    }
    None
}

/// From a Codex session file's tail, the question a question wait is for: `request_user_input`'s first question, only
/// when that is certain. The current turn has to be verified, read back from the end: every record of it readable (a
/// record still being written isn't), up to the `task_started` that opened it, with no end of a turn after that. In it,
/// a call with an output of its id is answered, and the question must be the only unanswered one. `None` in every other
/// case; it is never kept, so the wait reads again.
fn codex_pending(tail: &[u8], kind: Option<Kind>) -> Option<String> {
    if kind != Some(Kind::Question) {
        return None;
    }
    let (mut answered, mut requests) = (HashSet::new(), Vec::new());
    for line in lines_back(tail) {
        let entry = object(line)?;
        let item = entry.get("payload");
        let kind = item.get("type").as_str();
        match entry.get("type").as_str() {
            Some("event_msg") => match kind {
                Some("task_complete" | "turn_aborted") => return None, // the turn has ended
                Some("task_started") => {
                    // a helper's nested turn starts only in its own file; one here wouldn't be this turn's start
                    let (root, turn) = (item.get("root_turn_id").as_str(), item.get("turn_id").as_str());
                    if root.is_some() && turn.is_some() && root != turn {
                        return None;
                    }
                    return if requests.len() == 1 { requests.remove(0) } else { None };
                }
                _ => {}
            },
            Some("response_item") => {
                let Some(kind) = kind else { continue };
                let call = item.get("call_id").as_str().filter(|id| !id.is_empty());
                if kind.ends_with("_output") {
                    answered.insert(call?.to_owned()); // an answer that can't be paired tells nothing
                } else if matches!(kind, "function_call" | "custom_tool_call")
                    && item.get("name").as_str() == Some("request_user_input")
                    && !answered.contains(call?)
                {
                    requests.push(codex_question(item));
                }
            }
            _ => {}
        }
    }
    None // no turn start in the tail
}

/// Whether a tail holds a turn's start or end, so the current turn's calls are all in it.
fn codex_turn_edge(tail: &[u8]) -> bool {
    let marker = br#""event_msg""#;
    lines_back(tail).filter(|line| line.windows(marker.len()).any(|w| w == marker)).filter_map(object).any(|entry| {
        entry.get("type").as_str() == Some("event_msg")
            && matches!(
                entry.get("payload").get("type").as_str(),
                Some("task_started" | "task_complete" | "turn_aborted")
            )
    })
}

/// `request_user_input`'s first question, from its JSON arguments.
fn codex_question(call: &Json) -> Option<String> {
    if call.get("type").as_str() != Some("function_call") {
        return None;
    }
    let fields = Json::parse(call.get("arguments").as_str()?).ok()?;
    let question = fields.get("questions").items().first()?.get("question").as_str()?;
    (!question.is_empty()).then(|| question.to_owned())
}

// Claude Code

/// `sessions/<pid>.json`: the id of the session that process runs, when the record is that process's own.
fn claude_session(record: &[u8], pid: u32) -> Option<String> {
    let record = Json::parse_bytes(record).ok()?;
    let id = record.get("sessionId").as_str()?;
    let named = !id.is_empty() && id.chars().all(|c| c.is_alphanumeric() || c == '-'); // a file name, never a path
    (record.get("pid").as_f64() == Some(f64::from(pid)) && named).then(|| id.to_owned())
}

/// The session's transcript: `<session>.jsonl` in the one project folder that has it. `None` when it's in none, or in
/// several: an old copy left in another folder can't be told from the live one.
fn claude_transcript(session: &str, homes: &Homes) -> Option<PathBuf> {
    let folders = std::fs::read_dir(homes.claude.join("projects")).ok()?.flatten();
    let mut found = folders.map(|f| f.path().join(format!("{session}.jsonl"))).filter(|p| p.is_file());
    found.next().filter(|_| found.next().is_none())
}

/// The tokens of the last reply in the main conversation (a helper's replies are its own context): what was sent, read
/// from and written to the cache, and what came back.
fn claude_context(tail: &[u8]) -> Option<AgentContext> {
    lines_back(tail).filter_map(object).find_map(|entry| {
        if entry.get("type").as_str() != Some("assistant") || entry.get("isSidechain").as_bool() == Some(true) {
            return None;
        }
        let usage = entry.get("message").get("usage");
        let parts = ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens", "output_tokens"];
        let tokens = parts.iter().filter_map(|part| whole(usage.get(part))).fold(0, u64::saturating_add);
        (tokens > 0).then_some(AgentContext { tokens, window: None }) // Claude Code's own notices carry none
    })
}

// Codex

/// The conversation's own session file among those the process holds open; `None` with none, or more than one. A file
/// that can't be told apart might be a second conversation: then none either.
fn codex_session(pid: u32, homes: &Homes, processes: &Processes) -> Option<PathBuf> {
    let files = files_under(&homes.codex.join("sessions"), &|name| name.ends_with(".jsonl"));
    let mut own = Vec::new();
    for file in (processes.open_files)(pid, &files) {
        if codex_is_own_thread(&first_line(&file)?)? {
            own.push(file);
        }
    }
    if own.len() == 1 { own.pop() } else { None }
}

/// A session file's first line: true for a conversation started on its own (the terminal app's, an editor's or `codex
/// exec`'s, with no parent, whether the field is left out or null), false for a helper's thread, which the same process
/// also keeps open, and `None` for anything else.
fn codex_is_own_thread(first_line: &[u8]) -> Option<bool> {
    let entry = object(first_line)?;
    let meta = entry.get("payload");
    if entry.get("type").as_str() != Some("session_meta") || meta.get("id").as_str()?.is_empty() {
        return None;
    }
    let (parent, source) = (meta.get("parent_thread_id"), meta.get("source"));
    if parent.as_str().is_some_and(|p| !p.is_empty()) {
        return Some(false);
    }
    if let Some(members) = source.members() {
        return members.iter().any(|(key, _)| key == "subagent").then_some(false);
    }
    (parent.is_null() && matches!(source.as_str()?, "cli" | "vscode" | "exec")).then_some(true)
}

/// The last token count: the tokens of the latest request against the model's context size.
fn codex_context(tail: &[u8]) -> Option<AgentContext> {
    lines_back(tail).filter_map(object).find_map(|entry| {
        let payload = entry.get("payload");
        if entry.get("type").as_str() != Some("event_msg") || payload.get("type").as_str() != Some("token_count") {
            return None;
        }
        let info = payload.get("info");
        let tokens = whole(info.get("last_token_usage").get("total_tokens"))?;
        let window = whole(info.get("model_context_window")).filter(|w| *w > 0)?;
        Some(AgentContext { tokens, window: Some(window) })
    })
}

// Grok

/// `signals.json` in the session's folder.
fn grok_context(signals: &[u8]) -> Option<AgentContext> {
    let record = Json::parse_bytes(signals).ok()?;
    let window = whole(record.get("contextWindowTokens")).filter(|w| *w > 0)?;
    Some(AgentContext { tokens: whole(record.get("contextTokensUsed"))?, window: Some(window) })
}

// Files

fn whole(value: &Json) -> Option<u64> {
    value.as_f64().filter(|n| *n >= 0.0 && n.fract() == 0.0).map(|n| n as u64)
}

fn object(line: &[u8]) -> Option<Json> {
    Json::parse_bytes(line).ok().filter(|json| json.members().is_some())
}

/// The lines that aren't empty, last first.
fn lines_back(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    data.rsplit(|b| *b == b'\n').map(<[u8]>::trim_ascii).filter(|line| !line.is_empty())
}

/// The files with a wanted name in a folder and the folders in it. Links to folders aren't followed.
fn files_under(folder: &Path, wanted: &dyn Fn(&str) -> bool) -> Vec<PathBuf> {
    let (mut found, mut folders) = (Vec::new(), vec![folder.to_path_buf()]);
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(entry.path()),
                Ok(kind) if kind.is_file() && wanted(&entry.file_name().to_string_lossy()) => found.push(entry.path()),
                _ => {}
            }
        }
    }
    found
}

/// The last `bytes` of a file, from the first whole line in them, and whether that is the whole file.
fn tail(path: &Path, bytes: u64) -> Option<(Vec<u8>, bool)> {
    let mut file = std::fs::File::open(path).ok()?;
    let from = file.seek(SeekFrom::End(0)).ok()?.saturating_sub(bytes);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut data = Vec::new();
    file.read_to_end(&mut data).ok()?;
    if from == 0 {
        return Some((data, true));
    }
    let end = data.iter().position(|b| *b == b'\n')?;
    Some((data.split_off(end + 1), false))
}

/// A file's first line, when it ends within the first megabyte (Codex's holds its whole instructions).
fn first_line(path: &Path) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    std::fs::File::open(path).ok()?.take(1 << 20).read_to_end(&mut data).ok()?;
    let end = data.iter().position(|b| *b == b'\n')?;
    data.truncate(end);
    Some(data)
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::*;
    use super::super::{AgentBoard, AgentPopup};
    use super::*;
    use crate::storage::tests::TempDir;
    use crate::time::add_secs;
    use std::cell::Cell;

    /// A made-up home folder, and the files the made-up process holds open.
    struct Home {
        dir: TempDir,
        homes: Homes,
        open: Vec<PathBuf>,
        files: Cell<u32>,
    }

    impl Home {
        fn new(tag: &str) -> Home {
            let dir = TempDir::new(tag);
            let homes = Homes { claude: dir.0.join(".claude"), codex: dir.0.join(".codex"), grok: dir.0.join(".grok") };
            Home { dir, homes, open: Vec::new(), files: Cell::new(0) }
        }

        fn write(&self, path: &str, text: &str) -> PathBuf {
            let path = self.dir.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            path
        }

        /// A new Codex session file of these lines.
        fn codex(&self, lines: &[&str]) -> PathBuf {
            self.files.set(self.files.get() + 1);
            let name = format!(".codex/sessions/2026/11/25/rollout-{}.jsonl", self.files.get());
            self.write(&name, &(lines.join("\n") + "\n"))
        }

        /// Runs `f` with a process that started at `started` and holds `open`.
        fn with<T>(&self, started: Option<f64>, f: impl FnOnce(&Homes, &Processes) -> T) -> T {
            let open_files = |_: u32, files: &[PathBuf]| -> Vec<PathBuf> {
                files.iter().filter(|f| self.open.contains(f)).cloned().collect()
            };
            f(&self.homes, &Processes { started: &|_| started.map(at), open_files: &open_files })
        }

        fn read(&self, agent: &Agent) -> Option<AgentContext> {
            self.with(Some(0.0), |homes, processes| AgentContext::read(agent, homes, processes))
        }

        fn asks(&self, agent: &Agent) -> Option<String> {
            self.with(Some(0.0), |homes, processes| codex_asks(agent, homes, processes))
        }
    }

    fn resting(app: App) -> Agent {
        Agent { pid: Some(4242), ..idle("b", app, Some(10.0)) }
    }

    fn some(tokens: u64, window: Option<u64>) -> Option<AgentContext> {
        Some(AgentContext { tokens, window })
    }

    #[test]
    fn what_the_card_says() {
        for (tokens, window, text) in [
            (73_060, Some(258_400), "Context 28%"),
            (184_187, Some(256_000), "Context 71%"),
            (300_000, Some(256_000), "Context 100%"),
            (113_400, None, "Context 113k tokens"),
            (1_250_000, None, "Context 1.2M tokens"),
            (900, None, "Context 900 tokens"),
            (5, Some(0), "Context 5 tokens"),
        ] {
            assert_eq!(AgentContext { tokens, window }.text(), text);
        }
    }

    const SESSION: &str = "0f0e0d0c-1111-2222-3333-444455556666";
    const TRANSCRIPT: &str = r#"{"type":"user","message":{"role":"user","content":"hello"}}
{"type":"assistant","isSidechain":false,"message":{"usage":{"input_tokens":9,"cache_read_input_tokens":1000,"cache_creation_input_tokens":0,"output_tokens":5}}}
{"type":"assistant","isSidechain":false,"message":{"usage":{"input_tokens":12,"cache_read_input_tokens":80000,"cache_creation_input_tokens":3000,"output_tokens":988}}}
{"type":"assistant","isSidechain":true,"message":{"usage":{"input_tokens":5,"cache_read_input_tokens":999999,"cache_creation_input_tokens":0,"output_tokens":1}}}
{"type":"assistant","isSidechain":false,"message":{"usage":{"input_tokens":0,"output_tokens":0}}}
{"type":"system","subtype":"turn_duration"}
"#;

    fn claude_home(tag: &str) -> Home {
        let home = Home::new(tag);
        home.write(".claude/sessions/4242.json", &format!(r#"{{"pid":4242,"sessionId":"{SESSION}","status":"idle"}}"#));
        home
    }

    #[test]
    fn claude_from_its_own_session_record() {
        let home = claude_home("claude");
        let agent = resting(App::Claude);
        assert_eq!(home.read(&agent), None, "no transcript");
        home.write(&format!(".claude/projects/C--code-app/{SESSION}.jsonl"), TRANSCRIPT);
        // the last reply of the main conversation: not a helper's, not a notice without tokens
        assert_eq!(home.read(&agent), some(84_000, None));
        let stray = home.write(&format!(".claude/projects/old-place/{SESSION}.jsonl"), TRANSCRIPT);
        assert_eq!(home.read(&agent), None, "in two folders: an old copy can't be told from the live one");
        std::fs::remove_file(stray).unwrap();

        // no certain match, nothing shown
        let started = |t| home.with(t, |homes, processes| AgentContext::read(&agent, homes, processes));
        assert_eq!(started(None), None, "the process is gone");
        assert_eq!(started(Some(10.5)), None, "its number belongs to something started after the status");
        for other in [
            on("studio", agent.clone()),
            Agent { pid: None, ..agent.clone() },
            Agent { since: None, ..agent.clone() },
            Agent { since_known: false, ..agent.clone() },
            Agent { pid: Some(4243), ..agent.clone() },
        ] {
            assert_eq!(home.read(&other), None, "{other:?}");
        }
        home.write(".claude/sessions/4243.json", &format!(r#"{{"pid":9999,"sessionId":"{SESSION}"}}"#));
        assert_eq!(home.read(&Agent { pid: Some(4243), ..agent }), None, "the record names another process");
    }

    #[test]
    fn a_long_tool_result_after_the_last_reply() {
        let home = claude_home("claude-long");
        let filler = format!("{{\"type\":\"user\",\"text\":\"{}\"}}\n", "a".repeat(600_000));
        home.write(&format!(".claude/projects/p/{SESSION}.jsonl"), &(TRANSCRIPT.to_owned() + &filler));
        assert_eq!(home.read(&resting(App::Claude)), some(84_000, None));
    }

    #[test]
    fn a_session_id_is_a_file_name_never_a_path() {
        let id = |id: &str| claude_session(format!(r#"{{"pid":7,"sessionId":"{id}"}}"#).as_bytes(), 7);
        assert_eq!(id("abc-1").as_deref(), Some("abc-1"));
        for bad in ["../../etc/x", r"..\\..\\x", "C:x", ""] {
            assert_eq!(id(bad), None, "{bad}");
        }
        assert!(claude_context(b"not json\n").is_none() && claude_context(b"").is_none());
    }

    const TOKENS: &str = r#"{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":67285554},"last_token_usage":{"input_tokens":72863,"total_tokens":73060},"model_context_window":258400}}}"#;
    const HELPER: &str =
        r#"{"type":"session_meta","payload":{"id":"t2","parent_thread_id":"t1","source":{"subagent":{}}}}"#;
    const META: &str = r#"{"type":"session_meta","payload":{"id":"t1","source":"cli"}}"#;

    #[test]
    fn codex_from_the_conversation_its_process_holds_open() {
        let mut home = Home::new("codex");
        let agent = resting(App::Codex);
        let earlier = TOKENS.replace("73060", "50000");
        let own = home.codex(&[META, &earlier, TOKENS, r#"{"type":"event_msg","payload":{"type":"task_complete"}}"#]);
        let helper = home.codex(&[HELPER, &TOKENS.replace("73060", "999")]);
        let second = home.codex(&[r#"{"type":"session_meta","payload":{"id":"t3","source":"cli"}}"#]);
        let unreadable = home.codex(&[&"x".repeat((1 << 20) + 64), TOKENS]);
        let not_meta = home.codex(&[r#"{"type":"something_else","payload":{}}"#]);
        home.open = vec![helper.clone(), own.clone()];
        assert_eq!(home.read(&agent), some(73_060, Some(258_400)));
        for open in [
            vec![own.clone(), second],
            vec![own.clone(), unreadable.clone()],
            vec![unreadable],
            vec![own, not_meta],
            vec![helper],
            vec![],
        ] {
            home.open = open;
            assert_eq!(home.read(&agent), None, "{:?}", home.open);
        }
        assert_eq!(codex_context(br#"{"type":"event_msg","payload":{"type":"token_count","info":null}}"#), None);
    }

    #[test]
    fn grok_from_the_signals_beside_its_open_log() {
        let mut home = Home::new("grok");
        let agent = resting(App::Grok);
        let log = |s: &str| home.write(&format!(".grok/sessions/C%3A%5Ccode%5Capp/{s}/events.jsonl"), "{}\n");
        let (first, second) = (log("s1"), log("s2"));
        home.write(
            ".grok/sessions/C%3A%5Ccode%5Capp/s1/signals.json",
            r#"{"turnCount":7,"contextWindowUsage":71,"contextTokensUsed":184187,"contextWindowTokens":256000}"#,
        );
        home.open = vec![first.clone()];
        assert_eq!(home.read(&agent), some(184_187, Some(256_000)));
        assert_eq!(home.read(&resting(App::Antigravity)), None, "nothing known to read");
        home.open = vec![first, second.clone()];
        assert_eq!(home.read(&agent), None, "two sessions open");
        home.open = vec![second];
        assert_eq!(home.read(&agent), None, "no signals file");
    }

    #[test]
    fn the_end_of_a_long_file_starts_at_a_whole_line() {
        let home = Home::new("tail");
        let long = home.write("long.txt", "first line\nsecond line\nthird line\n");
        assert_eq!(tail(&long, 15), Some((b"third line\n".to_vec(), false)));
        assert_eq!(tail(&long, 1000), Some((b"first line\nsecond line\nthird line\n".to_vec(), true)));
        assert_eq!(first_line(&long).as_deref(), Some(&b"first line"[..]));
        assert_eq!(tail(&home.dir.0.join("none"), 10), None);
    }

    #[test]
    fn each_idle_agent_is_looked_up_once_for_its_idle_spell() {
        let rest = |id: &str, since: f64| Agent { pid: Some(4242), ..idle(id, App::Claude, Some(since)) };
        let (a, b) = (rest("a", 10.0), rest("b", 10.0));
        let all = [
            a.clone(),
            b.clone(),
            on("studio", rest("far", 10.0)),
            Agent { pid: None, ..rest("no-pid", 10.0) },
            Agent { since: None, ..rest("no-time", 10.0) },
            Agent { since_known: false, ..rest("unsure", 10.0) },
        ];
        let mut reads = ContextReads::default();
        assert_eq!(reads.wanted(&all), [a.clone(), b.clone()]);
        reads.read(&a); // whether or not a number was found
        assert!(reads.covers("a") && !reads.covers("b"));
        assert_eq!(reads.wanted(&all), std::slice::from_ref(&b));
        reads.read(&b);
        assert!(reads.wanted(&all).is_empty());
        let anew = rest("a", 30.0);
        assert_eq!(reads.wanted(&[anew.clone(), b.clone()]), [anew], "it ran and went idle again");
        assert!(!reads.covers("a") && reads.covers("b"));
        assert!(reads.wanted(&[]).is_empty() && !reads.covers("b"));
        assert_eq!(reads.wanted(std::slice::from_ref(&b)), std::slice::from_ref(&b));
    }

    // What a waiting Codex agent asks

    const SECRET: &str = "sk-fake-0000TESTONLY";
    const QUESTION: &str = r#"{"type":"response_item","payload":{"type":"function_call","name":"request_user_input","call_id":"c2","arguments":"{\"questions\":[{\"header\":\"Database\",\"id\":\"db\",\"question\":\"Which database should the new table go in?\",\"options\":[{\"label\":\"Main\",\"description\":\"The main one.\"}]}]}"}}"#;
    const ANSWER: &str =
        r#"{"type":"response_item","payload":{"type":"function_call_output","call_id":"c2","output":"Main"}}"#;
    const NOTE: &str = r#"{"type":"response_item","payload":{"type":"function_call","name":"record_note","call_id":"n","arguments":"{\"justification\":\"Fixture note\"}"}}"#;
    const NOTED: &str =
        r#"{"type":"response_item","payload":{"type":"function_call_output","call_id":"n","output":"OK"}}"#;
    const STARTED: &str = r#"{"type":"event_msg","payload":{"type":"task_started","turn_id":"u1"}}"#;
    const COMPLETE: &str = r#"{"type":"event_msg","payload":{"type":"task_complete","turn_id":"u1"}}"#;
    const ABORTED: &str = r#"{"type":"event_msg","payload":{"type":"turn_aborted","turn_id":"u1"}}"#;
    const NOISE: [&str; 3] = [
        r#"{"type":"event_msg","payload":{"type":"item_completed"}}"#,
        r#"{"type":"response_item","payload":{"type":"message","status":"completed"}}"#,
        r#"{"type":"token_usage_record","payload":{}}"#,
    ];
    const ASKED: Option<&str> = Some("Which database should the new table go in?");
    const SCHEMA: Option<&str> = Some("Which schema should the new table go in?");

    fn second_question() -> String {
        QUESTION.replace(r#""call_id":"c2""#, r#""call_id":"c5""#).replace("Which database", "Which schema")
    }

    /// Approvals, which are never read: a script with its reason and a command that holds a secret, a plain call, and a
    /// command without a reason.
    fn approvals() -> [String; 3] {
        [
            r#"{"type":"response_item","payload":{"type":"custom_tool_call","status":"completed","call_id":"c1","name":"exec","input":"text(await tools.exec_command({cmd:\"printf 'API_TOKEN=SECRET' > probe.env\",justification:\"Do you approve?\"}))\n"}}"#,
            r#"{"type":"response_item","payload":{"type":"function_call","name":"exec_command","call_id":"c3","arguments":"{\"cmd\":\"curl -H 'Authorization: Bearer SECRET' https://example.invalid\",\"justification\":\"Needs the network\"}"}}"#,
            r#"{"type":"response_item","payload":{"type":"custom_tool_call","call_id":"c4","name":"exec","input":"text(await tools.exec_command({cmd:\"echo SECRET\"}))"}}"#,
        ]
        .map(|line| line.replace("SECRET", SECRET))
    }

    fn wait_for(kind: Option<Kind>) -> Agent {
        Agent { pid: Some(4242), ..waiting("b", App::Codex, 10.0, kind) }
    }

    fn question_wait() -> Agent {
        wait_for(Some(Kind::Question))
    }

    fn pending(lines: &[&str]) -> Option<String> {
        codex_pending(lines.join("\n").as_bytes(), Some(Kind::Question))
    }

    #[test]
    fn the_one_open_question_of_a_verified_turn() {
        let schema = second_question();
        let half_written = &schema[..schema.len() - 12];
        let nested = r#"{"type":"event_msg","payload":{"type":"task_started","turn_id":"n1","root_turn_id":"r1"}}"#;
        let root = r#"{"type":"event_msg","payload":{"type":"task_started","turn_id":"r1","root_turn_id":"r1"}}"#;
        let reasoning = r#"{"type":"response_item","payload":{"type":"reasoning","summary":[]}}"#;
        let no_id = schema.replace(r#""call_id":"c5","#, "");
        let empty_id = schema.replace(r#""call_id":"c5""#, r#""call_id":"""#);
        let idless = r#"{"type":"response_item","payload":{"type":"function_call_output","output":"Main"}}"#;
        let exec = &approvals()[0];
        let cases: &[(&[&str], Option<&str>, &str)] = &[
            (&[META, STARTED, QUESTION, ANSWER], None, "answered"),
            (&[META, STARTED, QUESTION, COMPLETE], None, "the turn has ended"),
            (&[META, STARTED, QUESTION, ABORTED], None, "or was stopped"),
            (&[META, STARTED, QUESTION, ABORTED, STARTED], None, "an older turn's question"),
            (&[META, STARTED, QUESTION, ABORTED, STARTED, &schema], SCHEMA, "this turn's"),
            (&[META, STARTED, QUESTION, NOTE, NOTED], ASKED, "other work beside it"),
            (&[META, STARTED, QUESTION, exec], ASKED, "an approval beside it"),
            (&[META, STARTED, QUESTION, &schema], None, "two open questions"),
            (&[QUESTION, NOTE, NOTED], None, "no turn start"),
            (&[META, QUESTION], None, "no turn start in a whole file"),
            (&[STARTED, QUESTION, NOTE, NOTED], ASKED, "a turn start is enough"),
            (&[META, STARTED, COMPLETE, QUESTION], None, "after a completed turn"),
            (&[META, STARTED, ABORTED, QUESTION], None, "after a stopped turn"),
            (&[META, STARTED, QUESTION, half_written], None, "a record still being written"),
            (&[META, STARTED, "not json", QUESTION], None, "a broken record in the turn"),
            (&["not json", STARTED, QUESTION], ASKED, "one before the turn doesn't matter"),
            (&[META, STARTED, QUESTION, &no_id], None, "a question that can't be paired"),
            (&[META, STARTED, &no_id], None, "nor alone"),
            (&[META, STARTED, QUESTION, &empty_id], None, "an empty id"),
            (&[META, STARTED, QUESTION, idless], None, "an answer that can't be paired"),
            (&[META, STARTED, reasoning, QUESTION, reasoning, NOISE[0], NOISE[1], NOISE[2]], ASKED, "no matter"),
            (&[META, nested, QUESTION], None, "a helper's nested turn"),
            (&[META, root, QUESTION], ASKED, "the root's own"),
            (&[], None, "nothing"),
            (&["not json"], None, "not json"),
        ];
        for (lines, expected, why) in cases {
            assert_eq!(pending(lines).as_deref(), *expected, "{why}");
        }
        let crlf = [META, STARTED, QUESTION].join("\r\n") + "\r\n";
        assert_eq!(codex_pending(crlf.as_bytes(), Some(Kind::Question)).as_deref(), ASKED);
        for kind in [Some(Kind::Permission), None] {
            assert_eq!(codex_pending([META, STARTED, QUESTION].join("\n").as_bytes(), kind), None);
        }
    }

    #[test]
    fn nothing_of_an_approval_ever_comes_out() {
        let mut home = Home::new("approvals");
        let [exec, plain, bare] = approvals();
        for lines in [
            &[META, STARTED, &exec][..],
            &[META, STARTED, &plain],
            &[META, STARTED, &bare],
            &[META, STARTED, QUESTION],
            &[META, STARTED, NOTE],
            &[META, STARTED, &exec, QUESTION],
            &[META, STARTED, &plain, QUESTION],
        ] {
            home.open = vec![home.codex(lines)];
            for kind in [Some(Kind::Permission), Some(Kind::Auth), None] {
                assert_eq!(home.asks(&wait_for(kind)), None, "{lines:?}");
            }
            let expected = if lines.contains(&QUESTION) { ASKED } else { None };
            assert_eq!(home.asks(&question_wait()).as_deref(), expected, "{lines:?}");
        }
    }

    #[test]
    fn a_turn_longer_than_the_first_read() {
        let mut home = Home::new("long-turn");
        let message = |n: usize| {
            format!(r#"{{"type":"response_item","payload":{{"type":"message","content":"{}"}}}}"#, "a".repeat(n))
        };
        let (filler, huge, schema) = (message(600_000), message(4_300_000), second_question());
        home.open = vec![home.codex(&[META, STARTED, QUESTION, &filler, &schema])];
        assert_eq!(home.asks(&question_wait()), None, "two questions, the first before the short read");
        home.open = vec![home.codex(&[META, STARTED, &filler, &schema])];
        assert_eq!(home.asks(&question_wait()).as_deref(), SCHEMA, "the longer read reaches the turn's start");
        home.open = vec![home.codex(&[META, STARTED, QUESTION, &huge, &schema])];
        assert_eq!(home.asks(&question_wait()), None, "the turn's start is past both reads");
    }

    #[test]
    fn a_question_is_tied_to_the_pane_as_the_context_is() {
        let mut home = Home::new("asks");
        let wait = question_wait();
        let own = home.codex(&[META, STARTED, QUESTION]);
        home.open = vec![own.clone()];
        assert_eq!(home.asks(&wait).as_deref(), ASKED);
        for other in [
            on("studio", wait.clone()),
            Agent { pid: None, ..wait.clone() },
            Agent { blocked: false, ..wait.clone() },
            Agent { app: App::Claude, ..wait.clone() },
        ] {
            assert_eq!(home.asks(&other), None, "{other:?}");
        }
        let later = home.with(Some(10.5), |homes, processes| codex_asks(&wait, homes, processes));
        assert_eq!(later, None, "a process started after the wait");
        let null_parent = r#"{"type":"session_meta","payload":{"id":"t3","source":"cli","parent_thread_id":null}}"#;
        let null_parent = home.codex(&[null_parent, STARTED, QUESTION]);
        let helper = home.codex(&[HELPER, STARTED, QUESTION]);
        let says_nothing = home.codex(&[r#"{"type":"session_meta","payload":{}}"#, STARTED, QUESTION]);
        let incomplete = home.codex(&[r#"{"type":"session_meta","payload":{"id":"t4"}}"#, STARTED, QUESTION]);
        for (open, expected, why) in [
            (vec![null_parent.clone()], ASKED, "a null parent is no parent"),
            (vec![own.clone(), null_parent], None, "two conversations"),
            (vec![helper], None, "a helper's thread only"),
            (vec![says_nothing], None, "a description that says nothing"),
            (vec![own, incomplete], None, "an incomplete one beside a known root"),
        ] {
            home.open = open;
            assert_eq!(home.asks(&wait).as_deref(), expected, "{why}");
        }
    }

    #[test]
    fn which_file_is_the_conversations_own() {
        let own =
            |payload: &str| codex_is_own_thread(format!(r#"{{"type":"session_meta","payload":{payload}}}"#).as_bytes());
        for (payload, expected) in [
            (r#"{"id":"t","source":"cli","parent_thread_id":null}"#, Some(true)),
            (r#"{"id":"t","source":"cli"}"#, Some(true)),
            (r#"{"id":"t","source":"vscode"}"#, Some(true)),
            (r#"{"id":"t","source":"exec"}"#, Some(true)),
            (r#"{"id":"t","source":{"subagent":{"thread_spawn":{}}},"parent_thread_id":"p"}"#, Some(false)),
            (r#"{"id":"t","source":"cli","parent_thread_id":"p"}"#, Some(false)),
            ("{}", None),
            (r#"{"id":"t"}"#, None),
            (r#"{"source":"cli"}"#, None),
            (r#"{"id":"t","source":"mcp"}"#, None),
            (r#"{"id":"t","source":{"other":{}}}"#, None),
            (r#"{"id":"t","source":"cli","parent_thread_id":""}"#, None),
        ] {
            assert_eq!(own(payload), expected, "{payload}");
        }
        assert_eq!(codex_is_own_thread(b"{}"), None);
    }

    #[test]
    fn a_question_that_cannot_be_told_is_not_kept_and_is_read_again() {
        let mut home = Home::new("read-again");
        let (schema, wait) = (second_question(), question_wait());
        let path = home.codex(&[META, STARTED, QUESTION, &schema[..schema.len() - 12]]);
        home.open = vec![path.clone()];
        let board = AgentBoard::new(std::slice::from_ref(&wait), &HashMap::new(), at(11.0));
        let mut popup = AgentPopup::default();
        let rows = popup.rows(&board, false);
        assert_eq!(popup.codex_reads(&rows, true, at(11.0)).len(), 1);
        popup.found(home.asks(&wait).as_deref(), &wait, &board);
        assert!(popup.lines(&rows).is_empty());
        assert_eq!(popup.codex_reads(&rows, true, add_secs(at(11.0), 2.0)).len(), 1);
        std::fs::write(&path, [META, STARTED, QUESTION].join("\n")).unwrap();
        popup.found(home.asks(&wait).as_deref(), &wait, &board);
        assert_eq!(popup.lines(&rows)["b"], ASKED.unwrap());
    }
}
