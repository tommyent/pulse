//! Finding and calling the `rex` command, and reading what it prints. Ported from `Sources/Pulse/RexAgents.swift`; the
//! reader that keeps up with it is `reader.rs`.
//!
//! Text from Rex is untrusted: whatever runs in a pane can set it. It's only ever shown, as `plain` leaves it, and an id
//! or a label that starts with "-" never reaches the command, where it would be read as an option.

use super::{Agent, App, CELEBRATION_SECS, Kind};
use crate::json::Json;
use crate::time::{parse_iso8601, secs_between, try_add_secs};
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

/// Where a pane is: its label ("" when nobody named it), its session and its tab, from the snapshot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub label: String,
    pub session: String,
    pub window: String,
}

/// What an agent's process says of itself: its terminal's title, which is its session's name, and its folder.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Own {
    pub title: String,
    pub folder: String,
    pub pid: Option<u32>,
}

/// Each terminal pane's place, by block id.
pub type Places = HashMap<String, Place>;

// Finding rex

/// The `rex` command on this PC. The Mac and Linux builds are for development and never find one.
pub fn executable() -> Option<PathBuf> {
    if cfg!(windows) { find(|name| std::env::var_os(name).filter(|v| !v.is_empty())) } else { None }
}

/// Where Pulse looks for `rex.exe`: the one the Rex app's own setting names, PATH, the Rex Server installer's folder,
/// WinGet's, then the copy inside the Rex app. A Pulse started before Rex was installed has the old PATH, so the usual
/// folders are looked in too.
fn find(env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let folder = |name: &str| env(name).map(PathBuf::from);
    let local = folder("LOCALAPPDATA");
    let mut candidates = Vec::new();
    if let Some(local) = &local {
        let config = std::fs::read_to_string(local.join("Superlogical/Rex/config.ini")).unwrap_or_default();
        candidates.extend(configured(&config));
    }
    if let Some(path) = env("PATH") {
        candidates.extend(std::env::split_paths(&path).filter(|d| d.is_absolute()).map(|d| d.join("rex.exe")));
    }
    if let Some(programs) = folder("ProgramFiles") {
        candidates.push(programs.join("Rex Server/rex.exe"));
        candidates.push(programs.join("Rex/bin/rex.exe"));
    }
    if let Some(local) = &local {
        candidates.push(local.join("Microsoft/WinGet/Links/rex.exe"));
        let packages = std::fs::read_dir(local.join("Microsoft/WinGet/Packages")).into_iter().flatten().flatten();
        let mut packages: Vec<PathBuf> = packages
            .filter(|e| e.file_name().to_string_lossy().starts_with("Superlogical.RexServer"))
            .map(|e| e.path().join("rex.exe"))
            .collect();
        packages.sort();
        candidates.extend(packages);
        candidates.push(local.join("Superlogical/Rex/bin/rex.exe"));
    }
    candidates.into_iter().find(|p| is_console_program(p))
}

/// `exe_path` under `[server]` in the Rex app's config.ini.
fn configured(ini: &str) -> Option<PathBuf> {
    let mut section = "";
    for line in ini.lines().map(|l| l.trim_start_matches('\u{FEFF}').trim()) {
        if line.starts_with('[') {
            section = line;
        } else if let Some((key, value)) = line.split_once('=') {
            let value = value.trim().trim_matches('"');
            if section.eq_ignore_ascii_case("[server]") && key.trim() == "exe_path" && !value.is_empty() {
                return Some(PathBuf::from(value));
            }
        }
    }
    None
}

/// Whether a file is a Windows command-line program. In older releases the Rex app itself was called rex.exe, and
/// running that opens a window: it's marked as a windowed program, so it's never taken for the command.
fn is_console_program(path: &Path) -> bool {
    let mut head = Vec::new();
    let read = std::fs::File::open(path).and_then(|f| f.take(4096).read_to_end(&mut head));
    if read.is_err() || !head.starts_with(b"MZ") {
        return false;
    }
    let bytes = |at: usize, n: usize| head.get(at..at.checked_add(n)?);
    let Some(pe) = bytes(0x3C, 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize) else { return false };
    // the header's "Subsystem" field: 3 is a console program, 2 a windowed one
    bytes(pe, 4) == Some(b"PE\0\0") && bytes(pe + 24 + 68, 2) == Some(&[3, 0])
}

// Calling rex

/// The variables `rex` gets: what a program needs to start and find the user's folders, the proxy and certificate
/// settings, the SSH agent for ssh hosts, and Rex's own. Windows names are case-insensitive.
const ENV: [&str; 23] = [
    "HOME",
    "PATH",
    "TMPDIR",
    "LANG",
    "USER",
    "LOGNAME",
    "SSH_AUTH_SOCK",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "REQUESTS_CA_BUNDLE",
    "CURL_CA_BUNDLE",
    "NODE_EXTRA_CA_CERTS",
    "REX_SERVER",
    "REX_HOME",
    "REX_RUNTIME_DIR",
];
const ENV_WINDOWS: [&str; 18] = [
    "SystemRoot",
    "SystemDrive",
    "windir",
    "ComSpec",
    "PATHEXT",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "USERNAME",
    "USERDOMAIN",
    "COMPUTERNAME",
    "APPDATA",
    "LOCALAPPDATA",
    "ProgramData",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "HOMEDRIVE",
    "HOMEPATH",
];

fn env_allowed(name: &str, windows: bool) -> bool {
    if windows {
        let name = name.to_ascii_uppercase();
        name.starts_with("LC_") || ENV.iter().chain(&ENV_WINDOWS).any(|a| a.eq_ignore_ascii_case(&name))
    } else {
        name.starts_with("LC_") || ENV.contains(&name)
    }
}

/// This process's variables that a command Pulse runs may have, and `also`.
pub(crate) fn allowed_env(also: &[&str]) -> Vec<(OsString, OsString)> {
    let allowed = |name: &str| env_allowed(name, cfg!(windows)) || also.contains(&name);
    std::env::vars_os().filter(|(name, _)| allowed(&name.to_string_lossy())).collect()
}

/// The `rex` command. It never starts a server: with Rex not running, every call just fails.
#[derive(Clone, Debug)]
pub struct Rex {
    exe: PathBuf,
}

impl Rex {
    pub fn new(exe: PathBuf) -> Rex {
        Rex { exe }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(&self.exe);
        cmd.arg("--autostart=false").args(args);
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).env_clear();
        cmd.envs(allowed_env(&[]));
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // CREATE_NO_WINDOW
        cmd
    }

    /// `server`'s event stream, with its output piped. `server`: a host as `-S` takes it, "" for this PC.
    pub(super) fn events(&self, server: &str) -> Option<Child> {
        let mut args = target(server);
        args.extend(["events", "--all", "--json"]);
        self.command(&args).spawn().ok()
    }

    /// One short call to `server`: its output, or `None` on failure or after 5 s.
    fn run(&self, args: &[&str], server: &str) -> Option<Vec<u8>> {
        let mut all = vec!["--timeout", "3s"];
        all.extend(target(server));
        all.extend(args);
        let mut child = self.command(&all).spawn().ok()?;
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut out = child.stdout.take()?;
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let mut data = Vec::new();
            let _ = send.send(out.read_to_end(&mut data).ok().map(|_| data));
        });
        let data = receive.recv_timeout(Duration::from_secs(5)).ok().flatten();
        while data.is_some() && Instant::now() < deadline {
            match child.try_wait() {
                Ok(Some(status)) => return data.filter(|_| status.success()),
                Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                Err(_) => break,
            }
        }
        end(&mut child);
        None
    }

    fn call(&self, args: &[&str], server: &str) -> Option<Json> {
        Json::parse_bytes(&self.run(args, server)?).ok()
    }

    /// The hosts Rex connects to, by the label `-S` takes. `None` when the list couldn't be read.
    pub(super) fn hosts(&self) -> Option<Vec<String>> {
        self.run(&["hosts", "list", "--json"], "").map(|out| hosts(&String::from_utf8_lossy(&out)))
    }

    /// Session ids on `server`. `None` when that server can't be reached.
    fn session_ids(&self, server: &str) -> Option<Vec<String>> {
        let list = self.call(&["api", "call", "session.list"], server)?;
        let Json::Array(sessions) = list.get("sessions") else { return None };
        Some(sessions.iter().filter_map(|s| argument_id(s.get("session_id"))).collect())
    }

    /// One session's terminal panes. `None` when the call failed or didn't parse.
    pub(super) fn session_places(&self, session: &str, server: &str) -> Option<Places> {
        let list = self.call(&["block", "ls", "-s", session, "--json"], server)?;
        let Json::Array(blocks) = list.get("blocks") else { return None };
        let text = |v: &Json| v.as_str().unwrap_or_default().to_owned();
        let place = |block: &Json| {
            let flavor = block.get("flavor").as_str().filter(|f| f.starts_with("com.superlogical.terminal"))?;
            let id = argument_id(block.get("block_id"))?;
            let (mut label, window) = (text(block.get("label")), text(block.get("window_id")));
            if flavor.ends_with(&format!(".{label}")) {
                label.clear(); // Rex calls a new pane by its kind, "shell": nobody's name for it
            }
            Some((id, Place { label, session: session.to_owned(), window }))
        };
        Some(blocks.iter().filter_map(place).collect())
    }

    /// Every session's terminal panes on `server` and the agent status each reports. `None` when that server isn't
    /// running or can't be reached. A host's panes carry its name in `host`, apart from their label. The agents have no
    /// name yet: the reader gives them theirs.
    pub(super) fn snapshot(&self, server: &str) -> Option<(Vec<Agent>, Places)> {
        let (mut found, mut places) = (Vec::new(), Places::new());
        for session in self.session_ids(server)? {
            let Some(panes) = self.session_places(&session, server) else { continue };
            let mut panes: Vec<(String, Place)> = panes.into_iter().collect();
            panes.sort_by(|a, b| a.0.cmp(&b.0));
            for (id, place) in panes {
                let status = self.run(&["block", "call", "-s", &session, "-b", &id, "program_status"], server);
                let agent = status.and_then(|out| from_status(&String::from_utf8_lossy(&out), &id, SystemTime::now()));
                if let Some(agent) = agent {
                    found.push(Agent {
                        host: server.to_owned(),
                        session: session.clone(),
                        window: place.window.clone(),
                        ..agent
                    });
                }
                places.insert(id, place);
            }
        }
        Some((found, places))
    }

    /// What the agent says of itself, from its pane's title and its process's folder. A part that can't be read stays as
    /// it was.
    pub(super) fn own(&self, agent: &Agent, mut own: Own) -> Own {
        let call = |method| self.call(&["block", "call", "-s", &agent.session, "-b", &agent.id, method], &agent.host);
        if let Some(title) = call("title")
            && pid(title.get("owner")) == agent.pid
        {
            own.title = title.get("title").as_str().unwrap_or_default().to_owned();
        }
        if let Some(running) = call("process") {
            let mut all = [running.get("foreground"), running.get("child")]
                .into_iter()
                .chain(running.get("ancestors").items())
                .filter(|p| p.members().is_some());
            if let Some(cwd) = all.find(|p| pid(p) == agent.pid).and_then(|p| p.get("cwd").as_str()) {
                let last = cwd.split(['/', '\\']).rfind(|part| !part.is_empty()).unwrap_or(cwd);
                let home = running.get("home").as_str() == Some(cwd);
                own.folder = if home { "~".to_owned() } else { plain(last) };
            }
        }
        own
    }

    /// An agent's current session and tab, looked up right before showing it, so a pane moved since the last snapshot
    /// doesn't land on its old tab. Its known session first; if the pane isn't there, the server's other sessions.
    /// `None` when the pane is gone or `current` turns false.
    fn resolve(&self, agent: &Agent, current: &dyn Fn() -> bool) -> Option<Agent> {
        let place_in = |session: &str| {
            let place = self.session_places(session, &agent.host)?.remove(&agent.id)?;
            Some(Agent { session: place.session, window: place.window, ..agent.clone() })
        };
        if let Some(found) = place_in(&agent.session) {
            return Some(found);
        }
        if !current() {
            return None;
        }
        for session in self.session_ids(&agent.host)?.iter().filter(|s| **s != agent.session) {
            if !current() {
                return None;
            }
            if let Some(found) = place_in(session) {
                return Some(found);
            }
        }
        None
    }

    /// Brings an agent's pane forward as far as the `rex` command can: the pane gets the focus in its session, and the
    /// Rex app on this PC is asked to go to that session and tab, which it does only with its Remote Control setting
    /// on. The caller brings Rex to the front. `current` is asked before each request: once it says no (a newer
    /// click), nothing more is sent.
    pub fn show(&self, agent: &Agent, this_pc: &str, current: &dyn Fn() -> bool) {
        let _ = self.try_show(agent, this_pc, current);
    }

    fn try_show(&self, agent: &Agent, this_pc: &str, current: &dyn Fn() -> bool) -> Option<()> {
        let safe = |id: &str| !id.is_empty() && !id.starts_with('-');
        if !safe(&agent.session) || !safe(&agent.id) || agent.host.starts_with('-') || !current() {
            return None;
        }
        let fresh = self.resolve(agent, current)?;
        let still = || current().then_some(());
        still()?;
        self.run(&["block", "focus", "-s", &fresh.session, &fresh.id], &agent.host)?;
        still()?;
        let clients = |server: &str| {
            self.run(&["client", "ls", "--json"], server).map(|out| String::from_utf8_lossy(&out).into_owned())
        };
        let here = clients("").and_then(|list| local_app(&list));
        // a pane on another host is shown by this PC's app too: it's asked through that host's server, where it is one
        // of the network clients
        let client = if agent.host.is_empty() {
            here?.0
        } else {
            still()?;
            remote_app(&clients(&agent.host)?, here.as_ref().map_or(this_pc, |app| &app.1))?
        };
        still()?;
        let select = select_arguments(&fresh);
        let mut args = vec!["-C", client.as_str()];
        args.extend(select.iter().map(String::as_str));
        self.run(&args, &agent.host).map(|_| ())
    }
}

/// Ends a child and collects it, so none is left behind.
pub(super) fn end(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn target(server: &str) -> Vec<&str> {
    if server.is_empty() { Vec::new() } else { vec!["-S", server] }
}

/// The Rex app's own action for going to a session, and to the pane's tab when the snapshot knew it.
fn select_arguments(agent: &Agent) -> Vec<String> {
    let mut args = vec!["do".to_owned(), "session.select".to_owned(), format!("session_id={}", agent.session)];
    if !agent.window.is_empty() {
        args.push(format!("window_id={}", agent.window));
    }
    args
}

struct Client {
    id: String,
    label: String,
    /// Connected on the server's own machine: over a Unix socket, or the named pipe Rex uses on Windows.
    on_servers_machine: bool,
}

/// The Rex apps in `rex client ls --json`.
fn apps(list: &str) -> Vec<Client> {
    let list = Json::parse(list).unwrap_or(Json::Null);
    let app = |client: &Json| {
        let (info, principal) = (client.get("info"), client.get("principal"));
        if info.get("kind").as_str() != Some("app") {
            return None;
        }
        Some(Client {
            id: argument_id(client.get("client_id"))?,
            label: info.get("label").as_str().unwrap_or_default().to_owned(),
            on_servers_machine: principal.get("transport").as_str() == Some("unix")
                || matches!(principal.get("kind").as_str(), Some("peer" | "windows_peer")),
        })
    };
    list.get("clients").items().iter().filter_map(app).collect()
}

/// This PC's Rex app in the client list of this PC's own server, as (id, label).
fn local_app(list: &str) -> Option<(String, String)> {
    apps(list).into_iter().find(|c| c.on_servers_machine).map(|c| (c.id, c.label))
}

/// This PC's Rex app in the client list of another host's server. There it's a network client: the app on that server's
/// own machine is never asked. `label` is the one this PC's app has on its own server (or this PC's name); with no app
/// under it, the only network app there is, and with several, none.
fn remote_app(list: &str, label: &str) -> Option<String> {
    let network: Vec<Client> = apps(list).into_iter().filter(|c| !c.on_servers_machine).collect();
    let named = network.iter().find(|c| !label.is_empty() && c.label == label);
    named.or(if network.len() == 1 { network.first() } else { None }).map(|c| c.id.clone())
}

// Reading what rex prints

fn argument_id(value: &Json) -> Option<String> {
    value.as_str().filter(|id| !id.is_empty() && !id.starts_with('-')).map(str::to_owned)
}

/// `rex hosts list --json`: the other Rex servers this PC connects to, by the label `-S` takes.
fn hosts(list: &str) -> Vec<String> {
    let list = Json::parse(list).unwrap_or(Json::Null);
    list.get("hosts").items().iter().filter_map(|h| argument_id(h.get("host").get("label"))).collect()
}

/// `program_status`'s reply: its root record, the one without an id.
fn from_status(reply: &str, block: &str, now: SystemTime) -> Option<Agent> {
    let reply = Json::parse(reply).ok()?;
    let root = reply.get("records").items().iter().find(|r| is_root(r.get("id")))?;
    from_record(root, block, now, false)
}

fn is_root(id: &Json) -> bool {
    id.as_str().unwrap_or_default().is_empty()
}

/// `live`: the record comes with a change Pulse saw happen (an event), so without Rex's time its state began `now`. From
/// a snapshot, a state without Rex's time began some time before: `since` is `now`, but not known.
pub(super) fn from_record(record: &Json, block: &str, now: SystemTime, live: bool) -> Option<Agent> {
    let app = App::from_rex(record.get("app").as_str().or(record.get("effective_app").as_str())?)?;
    let msg = plain(record.get("msg").as_str().unwrap_or_default());
    let at = record.get("updated_at").as_str().and_then(parse_iso8601);
    let since = Some(at.unwrap_or(now));
    let base = Agent::new(block, app);
    let agent = match record.get("state").as_str()? {
        "working" => Agent { msg, ..base },
        "blocked" => {
            Agent { blocked: true, msg, kind: record.get("kind").as_str().and_then(Kind::from_rex), since, ..base }
        }
        "error" => Agent { failed: true, msg, since, ..base },
        "idle" => Agent { idle: true, since, ..base },
        "done" => {
            Agent { idle: true, done: at.is_none_or(|t| secs_between(t, now) < CELEBRATION_SECS), msg, since, ..base }
        }
        _ => return None, // states Rex adds later
    };
    Some(Agent {
        // the process that reported the status, which the idle rows' context is found through
        pid: pid(record.get("owner")),
        since_known: agent.since.is_none() || at.is_some() || live,
        since_seen: agent.since.is_some() && at.is_none() && live,
        ..agent
    })
}

/// The process number in a record's owner, or in a process's own entry.
fn pid(entry: &Json) -> Option<u32> {
    let whole = |p: &f64| (1.0..=f64::from(u32::MAX)).contains(p) && p.fract() == 0.0;
    entry.get("pid").as_f64().filter(whole).map(|p| p as u32)
}

/// A terminal's title as a name: without the mark a program turns in front of it while it works ("✳ ", "⠋ "), and
/// without the folder Codex can put at its end, which the row shows on its own.
pub(super) fn name_from_title(title: &str, folder: &str) -> String {
    let title = plain(title);
    let mut words: Vec<&str> = title.split_whitespace().collect();
    if words.len() > 1 && !words[0].contains(char::is_alphanumeric) {
        words.remove(0);
    }
    let name = words.join(" ");
    match name.strip_suffix(&format!(" | {folder}")) {
        Some(rest) if !folder.is_empty() => rest.to_owned(),
        _ => name,
    }
}

/// A status line as plain text, without the invisible formatting characters (direction overrides and the like) that
/// could reorder the words around it. A line break stays one ("\n"), so the first line can still be told from the rest,
/// and a tab is a space.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if is_newline(c) {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else if c.is_whitespace() {
            out.push(' ');
        } else if !c.is_control() && !is_format(c) {
            out.push(c);
        }
    }
    out
}

pub fn is_newline(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{B}' | '\u{C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// Unicode's format characters (general category Cf, Unicode 16).
fn is_format(c: char) -> bool {
    matches!(c,
        '\u{AD}' | '\u{600}'..='\u{605}' | '\u{61C}' | '\u{6DD}' | '\u{70F}' | '\u{890}'..='\u{891}' | '\u{8E2}'
        | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}'
        | '\u{2066}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}' | '\u{110BD}' | '\u{110CD}'
        | '\u{13430}'..='\u{1343F}' | '\u{1BCA0}'..='\u{1BCA3}' | '\u{1D173}'..='\u{1D17A}' | '\u{E0001}'
        | '\u{E0020}'..='\u{E007F}')
}

/// A `session_view_changed` line of `rex events --all --json`: the session whose panes or tabs changed.
pub(super) fn view_changed_session(line: &str) -> Option<String> {
    let top = Json::parse(line).ok()?;
    let session = top.get("payload");
    let changed = top.get("type").as_str() == Some("session_event")
        && session.get("event").get("type").as_str() == Some("session_view_changed");
    argument_id(session.get("session_id")).filter(|_| changed)
}

/// A `title_changed` line of `rex events --all --json`: the pane, its new title and the process that set it. `None` for
/// every other event.
pub(super) fn retitled(line: &str) -> Option<(String, String, Option<u32>)> {
    let top = Json::parse(line).ok()?;
    let event = top.get("payload").get("event").get("payload");
    let block = argument_id(event.get("block_id")).filter(|_| event.get("name").as_str() == Some("title_changed"))?;
    let payload = event.get("payload");
    Some((block, payload.get("title").as_str()?.to_owned(), pid(payload.get("owner"))))
}

/// A line of `rex events --all --json`: (block, its agent now, or `None` when its program stopped reporting or its pane
/// closed). `None` for every other event.
pub fn update(line: &str, now: SystemTime) -> Option<(String, Option<Agent>)> {
    let top = Json::parse(line).ok()?;
    if top.get("type").as_str() != Some("session_event") {
        return None;
    }
    let session = top.get("payload");
    let (event, session) = (session.get("event"), session.get("session_id").as_str().unwrap_or_default());
    let block_event = event.get("payload");
    let block = argument_id(block_event.get("block_id"))?;
    if session.starts_with('-') {
        return None;
    }
    match event.get("type").as_str()? {
        "block_closed" => return Some((block, None)),
        "block_event" => {}
        _ => return None,
    }
    let payload = block_event.get("payload");
    payload.members()?;
    match block_event.get("name").as_str()? {
        "program_status_changed" => {
            let record = payload.get("record");
            record.members().filter(|_| is_root(payload.get("id")))?;
            let agent = from_record(record, &block, now, true);
            let agent = agent.map(|a| Agent { session: session.to_owned(), ..a });
            Some((block, agent))
        }
        "program_status_removed" => {
            let ids = payload.get("ids");
            let root = !matches!(ids, Json::Array(_)) || ids.items().iter().any(|id| id.as_str() == Some(""));
            root.then_some((block, None))
        }
        _ => None,
    }
}

/// "claude-code working, codex blocked permission 12" → stand-in agents labelled with their position. After the app and
/// the state come, in either order, what a blocked one waits for and how many minutes ago its state began.
pub fn simulated(text: &str, now: SystemTime) -> Vec<Agent> {
    let agent = |(i, item): (usize, &str)| {
        let mut parts = item.split_whitespace();
        let app = parts.next()?;
        let state = parts.next().unwrap_or("working");
        let extras: Vec<&str> = parts.collect();
        let kind = extras.iter().find(|e| Kind::from_rex(e).is_some()).copied();
        let minutes = extras.iter().find_map(|e| e.parse::<f64>().ok()).unwrap_or(0.0);
        let record = crate::json::obj([
            ("app", app.into()),
            ("state", state.into()),
            ("msg", format!("Stand-in agent {}", i + 1).into()),
            ("kind", kind.into()),
        ]);
        let agent = from_record(&record, &format!("simulated-{i}"), try_add_secs(now, -minutes * 60.0)?, true)?;
        Some(Agent { label: format!("{app} {}", i + 1), folder: "sample".to_owned(), ..agent })
    };
    text.split(',').filter(|item| !item.is_empty()).enumerate().filter_map(agent).collect()
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::fixtures::*;
    use super::*;
    use crate::storage::tests::TempDir;
    use crate::time::add_secs;

    const STAMP: &str = "2026-10-26T01:35:14.24817-04:00";

    fn began() -> SystemTime {
        parse_iso8601(STAMP).unwrap()
    }

    /// A claude-code record with Rex's time and `more` fields.
    fn record(state: &str, more: &str) -> Json {
        let text = format!(r#"{{"app":"claude-code","state":"{state}","updated_at":"{STAMP}"{more}}}"#);
        Json::parse(&text).unwrap()
    }

    fn read(record: &Json, now: SystemTime) -> Option<Agent> {
        from_record(record, "b", now, false)
    }

    #[test]
    fn records_of_every_state() {
        let error = read(&record("error", r#","msg":"Stopped: rate limit""#), add_secs(began(), 600.0)).unwrap();
        let expected = Agent {
            failed: true,
            msg: "Stopped: rate limit".into(),
            since: Some(began()),
            ..Agent::new("b", App::Claude)
        };
        assert_eq!(error, expected);
        assert!(error.needs_you() && error.rank() == 0);
        for (kind, expected) in [
            ("permission", Some(Kind::Permission)),
            ("question", Some(Kind::Question)),
            ("auth", Some(Kind::Auth)),
            ("someday", None),
        ] {
            let more = format!(r#","kind":"{kind}""#);
            let blocked = read(&record("blocked", &more), began()).unwrap();
            assert!(blocked.blocked && blocked.kind == expected && blocked.since == Some(began()), "{kind}");
            for state in ["working", "error"] {
                assert_eq!(read(&record(state, &more), began()).unwrap().kind, None, "only a blocked one waits");
            }
        }
        assert_eq!(read(&record("blocked", ""), began()).unwrap().kind, None);
        for state in ["blocked", "error"] {
            let timeless = Json::parse(&format!(r#"{{"app":"codex","state":"{state}"}}"#)).unwrap();
            assert_eq!(read(&timeless, at(3.0)).unwrap().since, Some(at(3.0)));
        }
        let done = read(&record("done", r#","msg":"All checks pass""#), add_secs(began(), 60.0)).unwrap();
        assert!(done.done && done.idle && done.msg == "All checks pass" && done.since == Some(began()));
        let old = read(&record("done", ""), add_secs(began(), 16.0 * 60.0)).unwrap();
        assert_eq!(old, Agent { idle: true, since: Some(began()), ..Agent::new("b", App::Claude) });
        assert_eq!(read(&record("someday", ""), began()), None);
        assert_eq!(read(&record("blocked", r#","msg":"Approve\u202E?""#), began()).unwrap().msg, "Approve?");
    }

    #[test]
    fn the_process_id_is_a_whole_positive_number() {
        for (pid, expected) in
            [("41", Some(41)), ("-1", None), ("0", None), ("4.5", None), ("99999999999", None), ("\"41\"", None)]
        {
            let agent = read(&record("idle", &format!(r#","owner":{{"pid":{pid}}}"#)), began()).unwrap();
            assert_eq!(agent.pid, expected, "{pid}");
        }
    }

    #[test]
    fn a_status_line_is_plain_text() {
        assert_eq!(plain("Run \u{202E}txt.exe\u{202C} now\u{200B}?\u{7}"), "Run txt.exe now?");
        assert_eq!(plain("Reading 14 files — 60%"), "Reading 14 files — 60%");
        assert_eq!(plain("a\r\nb\rc\td\u{2028}e"), "a\nb\nc d\ne");
    }

    #[test]
    fn the_root_record_of_a_status() {
        let status = |text: &str| from_status(text, "b1", at(0.0));
        let working = status(
            r#"{"records":[{"app":"claude-code","state":"working","msg":"Reading","updated_at":"x"},{"id":"build","state":"blocked","updated_at":"x"}]}"#,
        );
        assert_eq!(working, Some(Agent { msg: "Reading".into(), ..Agent::new("b1", App::Claude) }));
        let one = |app: &str, state: &str| {
            status(&format!(r#"{{"records":[{{"app":"{app}","state":"{state}","updated_at":"x"}}]}}"#))
        };
        let done = one("claude-code", "done").unwrap();
        assert!(done.idle && done.done && !done.blocked && done.since.is_some());
        let idle = one("codex", "idle").unwrap();
        assert!(idle.idle && !idle.done);
        assert_eq!(one("grok-build", "working").unwrap().app, App::Grok);
        assert!(one("cargo", "working").is_none() && status(r#"{"records":[]}"#).is_none() && status("nope").is_none());
    }

    #[test]
    fn stand_ins() {
        let fake = simulated(
            "claude-code blocked permission 12, codex blocked 4 question, grok error 9, codex done 20, claude-code",
            at(30.0),
        );
        let kinds: Vec<Option<Kind>> = fake.iter().map(|a| a.kind).collect();
        assert_eq!(kinds, [Some(Kind::Permission), Some(Kind::Question), None, None, None]);
        let since: Vec<Option<SystemTime>> = fake.iter().map(|a| a.since).collect();
        assert_eq!(since, [Some(at(18.0)), Some(at(26.0)), Some(at(21.0)), Some(at(10.0)), None]);
        assert!(fake[2].failed && fake[3].done && !fake[4].needs_you());
        let labels: Vec<&str> = fake.iter().map(|a| a.label.as_str()).collect();
        assert_eq!(labels, ["claude-code 1", "codex 2", "grok 3", "codex 4", "claude-code 5"]);
        assert!(fake.iter().all(|a| a.folder == "sample"));
    }

    #[test]
    fn a_terminals_title_as_a_name() {
        assert_eq!(name_from_title("✳ fix-tests", "site"), "fix-tests");
        assert_eq!(name_from_title("⠋ Water the plants | site", "site"), "Water the plants");
        assert_eq!(name_from_title("Water | plants", "site"), "Water | plants");
        assert_eq!(name_from_title("Water | ", ""), "Water |");
        assert_eq!(name_from_title("(draft) a\nb", ""), "(draft) a b");
        assert_eq!(name_from_title("", "site"), "");
        assert_eq!(name_from_title("✳", "site"), "✳", "all there is");
    }

    #[test]
    fn a_title_that_changed() {
        let changed = |payload: &str| retitled(&block_event("title_changed", payload));
        let title = |pid| Some(("b9".to_owned(), "fix-tests".to_owned(), pid));
        assert_eq!(changed(r#"{"title":"fix-tests","owner":{"pid":7}}"#), title(Some(7)));
        assert_eq!(changed(r#"{"title":"fix-tests"}"#), title(None));
        assert_eq!(changed(r#"{"owner":{"pid":7}}"#), None);
        assert_eq!(retitled(&block_event("bell", r#"{"title":"fix-tests"}"#)), None);
        assert_eq!(retitled("not json"), None);
    }

    fn event(kind: &str, payload: &str) -> String {
        format!(
            r#"{{"type":"session_event","payload":{{"session_id":"session:s1","event":{{"type":"{kind}","payload":{payload}}}}}}}"#
        )
    }

    fn block_event(name: &str, payload: &str) -> String {
        event("block_event", &format!(r#"{{"block_id":"b9","name":"{name}","payload":{payload}}}"#))
    }

    fn heard(line: &str) -> Option<(String, Option<Agent>)> {
        update(line, at(0.0))
    }

    #[test]
    fn events_that_change_an_agent() {
        let changed = |record: &str| {
            let (block, agent) =
                heard(&block_event("program_status_changed", &format!(r#"{{"id":"","record":{record}}}"#))).unwrap();
            assert_eq!(block, "b9");
            agent.unwrap()
        };
        let errored = changed(r#"{"state":"error","app":"grok-build","msg":"Stopped"}"#);
        assert!(errored.failed && errored.app == App::Grok && errored.msg == "Stopped");
        let asks = changed(r#"{"state":"blocked","kind":"question","app":"codex","msg":"Which URL?"}"#);
        assert!(asks.blocked && asks.kind == Some(Kind::Question));
        assert_eq!([&asks.session, &errored.session], ["session:s1"; 2]);
        assert_eq!(changed(r#"{"state":"working","app":"antigravity","msg":"m"}"#).app, App::Antigravity);
        assert!(changed(r#"{"state":"idle","app":"codex"}"#).idle);

        let gone = Some(("b9".to_owned(), None));
        assert_eq!(heard(&event("block_closed", r#"{"block_id":"b9"}"#)), gone);
        assert_eq!(heard(&block_event("program_status_removed", r#"{"ids":[""],"reason":"exit"}"#)), gone);
        assert_eq!(heard(&block_event("program_status_removed", r#"{"ids":["child"]}"#)), None);
        let child = r#"{"id":"child","record":{"state":"working","app":"codex"}}"#;
        assert_eq!(heard(&block_event("program_status_changed", child)), None);
        assert_eq!(heard(&block_event("title_changed", r#"{"title":"x"}"#)), None, "`retitled` reads it");
        assert_eq!(heard(&event("block_created", r#"{"block_id":"b9"}"#)), None);
        assert_eq!(heard(&event("window_closed", r#"{"window_id":"w1"}"#)), None);
        assert_eq!(heard(&event("block_closed", r#"{"block_id":"-invalid"}"#)), None);
        assert_eq!(heard(r#"{"type":"client_connected","payload":{}}"#), None);
    }

    #[test]
    fn lines_as_rex_printed_them() {
        let real = |state: &str| {
            heard(&format!(
                r#"{{"type":"session_event","payload":{{"session_id":"session:01a1d08f-f035-71cc-865a-c065e08b8e11","event":{{"type":"block_event","payload":{{"block_id":"block:01a1d08f-f035-76ae-814a-7f77abff4755","creator_name":"com.superlogical.terminal","name":"program_status_changed","payload":{{"id":"","record":{{{state},"app":"claude-code","effective_app":"claude-code","owner":{{"pid":34906,"name":"bash"}}}},"reason":"report"}}}}}}}}}}"#
            ))
            .unwrap()
        };
        let block = "block:01a1d08f-f035-76ae-814a-7f77abff4755";
        let time = "2026-11-12T11:20:59.735235-05:00";
        let (id, ask) =
            real(&format!(r#""state":"blocked","kind":"question","msg":"Which URL?","updated_at":"{time}""#));
        let ask = ask.unwrap();
        assert_eq!((id.as_str(), ask.kind, ask.pid), (block, Some(Kind::Question), Some(34906)));
        assert_eq!(ask.since, parse_iso8601(time));
        let error = real(r#""state":"error","msg":"Stopped: rate limit""#).1.unwrap();
        assert!(error.failed && error.msg == "Stopped: rate limit");
        assert_eq!(error.session, "session:01a1d08f-f035-71cc-865a-c065e08b8e11");
        let whole = parse_iso8601("2026-10-26T05:35:14Z").unwrap();
        assert!((secs_between(whole, began()) - 0.24817).abs() < 0.001);
    }

    #[test]
    fn a_session_whose_layout_changed() {
        let changed = event("session_view_changed", r#"{"revision":6}"#);
        assert_eq!(view_changed_session(&changed).as_deref(), Some("session:s1"));
        assert_eq!(view_changed_session(&event("block_closed", r#"{"block_id":"b9"}"#)), None);
        assert_eq!(view_changed_session(r#"{"type":"hosts_changed"}"#), None);
        assert_eq!(view_changed_session(&changed.replace("session:s1", "-invalid")), None);
    }

    #[test]
    fn hosts_by_the_label_rex_takes() {
        let list = r#"{"home":{"label":"","this_machine":true},"hosts":[{"host":{"id":"host:1","label":"studio","endpoints":["https://studio.example.ts.net"]},"from":"home"},{"host":{"label":""}},{"host":{"label":"--exec"}}],"warnings":[]}"#;
        assert_eq!(hosts(list), ["studio"]);
        assert!(hosts(r#"{"hosts":[]}"#).is_empty() && hosts("not json").is_empty());
    }

    /// A client list: (id, kind, label, principal).
    fn clients(list: &[(&str, &str, &str, &str)]) -> String {
        let one = |(id, kind, label, principal): &(&str, &str, &str, &str)| {
            format!(r#"{{"client_id":"{id}","info":{{"kind":"{kind}","label":"{label}"}},"principal":{principal}}}"#)
        };
        format!(r#"{{"clients":[{}]}}"#, list.iter().map(one).collect::<Vec<_>>().join(","))
    }

    const UNIX: &str = r#"{"kind":"peer","transport":"unix"}"#;
    const PIPE: &str = r#"{"kind":"windows_peer","sid":"S-1-5-21-1"}"#;
    const NETWORK: &str = r#"{"kind":"tailscale","transport":"tailscale"}"#;

    #[test]
    fn it_is_always_this_pcs_rex_app_that_is_asked() {
        for own in [UNIX, PIPE] {
            let here = clients(&[
                ("client:studio-app", "app", "Studio PC", NETWORK),
                ("client:desk-app", "app", "Desk PC", own),
                ("client:cli", "cli", "", own),
            ]);
            assert_eq!(local_app(&here), Some(("client:desk-app".into(), "Desk PC".into())));
            let there = clients(&[
                ("client:studio-own", "app", "Studio PC", own),
                ("client:desk-visiting", "app", "Desk PC", NETWORK),
                ("client:cli", "cli", "", own),
            ]);
            for label in ["Desk PC", "Studio PC", "Unknown", ""] {
                assert_eq!(remote_app(&there, label).as_deref(), Some("client:desk-visiting"), "{label}");
            }
            let only_theirs = clients(&[("client:studio-own", "app", "Studio PC", own)]);
            assert_eq!(remote_app(&only_theirs, "Studio PC"), None);
            let three = clients(&[
                ("client:own", "app", "Studio PC", own),
                ("client:a", "app", "Travel PC", NETWORK),
                ("client:b", "app", "Desk PC", NETWORK),
            ]);
            assert_eq!(remote_app(&three, "Desk PC").as_deref(), Some("client:b"));
            assert_eq!(remote_app(&three, "Unknown"), None, "several and no way to tell");
            let no_app = clients(&[("client:cli", "cli", "", own), ("-invalid", "app", "", own)]);
            assert!(local_app(&no_app).is_none() && remote_app(&no_app, "Desk PC").is_none());
        }
        assert!(local_app("not json").is_none() && remote_app("not json", "x").is_none());
    }

    #[test]
    fn the_command_gets_only_the_variables_it_needs() {
        for name in ["PATH", "SSH_AUTH_SOCK", "LC_ALL", "REX_SERVER"] {
            assert!(env_allowed(name, false) && env_allowed(name, true), "{name}");
        }
        assert!(env_allowed("Path", true) && env_allowed("LOCALAPPDATA", true) && !env_allowed("Path", false));
        for name in ["ANTHROPIC_API_KEY", "PULSE_REX_TEST_SECRET", "REX_TOKEN", "é"] {
            assert!(!env_allowed(name, false) && !env_allowed(name, true), "{name}");
        }
    }

    /// The start of a Windows program: 3 is a command-line one, 2 a windowed one.
    fn program(subsystem: u8) -> Vec<u8> {
        let mut bytes = vec![0; 512];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x3C] = 0x80;
        bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
        bytes[0x80 + 24 + 68] = subsystem;
        bytes
    }

    fn put(dir: &Path, path: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn finding_rex() {
        let dir = TempDir::new("rex-find");
        let look = || {
            find(|name| match name {
                "LOCALAPPDATA" => Some(dir.0.join("local").into()),
                "ProgramFiles" => Some(dir.0.join("programs").into()),
                "PATH" => Some(dir.0.join("on-path").into()),
                _ => None,
            })
        };
        assert_eq!(look(), None);
        let in_app = put(&dir.0, "local/Superlogical/Rex/bin/rex.exe", &program(3));
        assert_eq!(look(), Some(in_app));
        let winget = "local/Microsoft/WinGet/Packages/Superlogical.RexServer.Preview_Microsoft.Winget.Source_x/rex.exe";
        let winget = put(&dir.0, winget, &program(3));
        assert_eq!(look(), Some(winget));
        let installed = put(&dir.0, "programs/Rex Server/rex.exe", &program(3));
        assert_eq!(look(), Some(installed.clone()));
        put(&dir.0, "on-path/rex.exe", &program(2));
        assert_eq!(look(), Some(installed), "the app itself, which older releases called rex.exe, is never run");
        let on_path = put(&dir.0, "on-path/rex.exe", &program(3));
        assert_eq!(look(), Some(on_path));
        let chosen = put(&dir.0, "elsewhere/rex.exe", &program(3));
        let config = format!("[ui]\nexe_path = no\n[server]\nexe_path = \"{}\"\n", chosen.display());
        put(&dir.0, "local/Superlogical/Rex/config.ini", config.as_bytes());
        assert_eq!(look(), Some(chosen));
    }

    #[test]
    fn a_file_that_is_not_a_program_is_not_rex() {
        let dir = TempDir::new("rex-pe");
        for (i, bytes) in [&b""[..], b"MZ", b"#!/bin/sh\n", &[b'M', b'Z', 0xFF, 0xFF]].into_iter().enumerate() {
            assert!(!is_console_program(&put(&dir.0, &format!("{i}"), bytes)));
        }
        let mut far = program(3);
        far[0x3C..0x40].copy_from_slice(&[0xFF; 4]);
        assert!(!is_console_program(&put(&dir.0, "far", &far)));
        assert!(!is_console_program(&dir.0));
    }

    /// What a row click sends to Rex, through a stand-in for the command that notes each call.
    #[cfg(unix)]
    mod show {
        use super::*;
        use std::cell::Cell;

        const SCRIPT: &str = r#"#!/bin/sh
here="$(dirname "$0")"
echo "$*" >> "$here/calls.log"
case "$*" in
    *"-S studio client ls"*) cat "$here/there.json" ;;
    *"-S studio block ls -s session:s2"*) cat "$here/studio-s2.json" ;;
    *"client ls"*) cat "$here/here.json" ;;
    *"block ls -s session:s1"*) cat "$here/s1.json" ;;
    *"block ls -s session:s3"*) cat "$here/s3.json" ;;
    *"api call session.list"*) cat "$here/sessions.json" ;;
    *"block focus"*"block:b5"*) exit 1 ;;
esac
"#;

        fn stub(tag: &str) -> (TempDir, Rex) {
            let dir = TempDir::new(tag);
            let here = clients(&[
                ("client:studio-app", "app", "Studio PC", NETWORK),
                ("client:desk-app", "app", "Desk PC", PIPE),
            ]);
            let there = clients(&[
                ("client:studio-own", "app", "Studio PC", PIPE),
                ("client:desk-visiting", "app", "Desk PC", NETWORK),
            ]);
            let block = |id: &str, window: &str| {
                format!(
                    r#"{{"block_id":"{id}","label":"pane","flavor":"com.superlogical.terminal.shell","window_id":{window}}}"#
                )
            };
            let blocks = |list: &[String]| format!(r#"{{"blocks":[{}]}}"#, list.join(","));
            let w2 = r#""window:w2""#;
            for (name, text) in [
                ("here.json", here),
                ("there.json", there),
                (
                    "s1.json",
                    blocks(&[
                        block("block:b1", w2),
                        block("block:b4", "null"),
                        block("block:b5", w2),
                        block("-invalid-block", w2),
                    ]),
                ),
                ("s3.json", blocks(&[block("block:b3", r#""window:w3""#)])),
                ("studio-s2.json", blocks(&[block("block:b2", r#""window:w9""#)])),
                (
                    "sessions.json",
                    r#"{"sessions":[{"session_id":"session:s1"},{"session_id":"session:s3"},{"session_id":"-invalid-session"}]}"#
                        .to_owned(),
                ),
            ] {
                put(&dir.0, name, text.as_bytes());
            }
            let rex = script(&dir, SCRIPT);
            (dir, rex)
        }

        fn calls(dir: &TempDir) -> Vec<String> {
            let log = dir.0.join("calls.log");
            let text = std::fs::read_to_string(&log).unwrap_or_default();
            let _ = std::fs::remove_file(&log);
            text.lines().map(|l| l.replace("--autostart=false --timeout 3s ", "")).collect()
        }

        fn pane(id: &str, session: &str, host: &str) -> Agent {
            let placed = waiting(id, App::Claude, 0.0, None);
            Agent { session: session.into(), window: "window:old".into(), host: host.into(), ..placed }
        }

        #[test]
        fn a_click_resolves_focuses_and_selects() {
            let (dir, rex) = stub("rex-show");
            let show = |agent: &Agent| {
                rex.show(agent, "Unknown", &|| true);
                calls(&dir)
            };
            assert_eq!(
                show(&pane("block:b1", "session:s1", "")),
                [
                    "block ls -s session:s1 --json",
                    "block focus -s session:s1 block:b1",
                    "client ls --json",
                    "-C client:desk-app do session.select session_id=session:s1 window_id=window:w2",
                ],
                "the tab it is in now, not the one it was in"
            );
            assert_eq!(
                show(&pane("block:b2", "session:s2", "studio")),
                [
                    "-S studio block ls -s session:s2 --json",
                    "-S studio block focus -s session:s2 block:b2",
                    "client ls --json",
                    "-S studio client ls --json",
                    "-S studio -C client:desk-visiting do session.select session_id=session:s2 window_id=window:w9",
                ]
            );
            let looked = ["block ls -s session:s1 --json", "api call session.list", "block ls -s session:s3 --json"];
            let moved = show(&pane("block:b3", "session:s1", ""));
            assert_eq!(moved[..3], looked, "moved to another session");
            assert_eq!(
                moved[3..],
                [
                    "block focus -s session:s3 block:b3",
                    "client ls --json",
                    "-C client:desk-app do session.select session_id=session:s3 window_id=window:w3",
                ]
            );
            let detached = show(&pane("block:b4", "session:s1", ""));
            assert_eq!(detached[3], "-C client:desk-app do session.select session_id=session:s1");
            assert_eq!(show(&pane("block:gone", "session:s1", "")), looked, "closed: neither focus nor select");
            let closing = ["block ls -s session:s1 --json", "block focus -s session:s1 block:b5"];
            assert_eq!(show(&pane("block:b5", "session:s1", "")), closing, "the focus failed: nothing is selected");
            assert!(show(&pane("block:b1", "", "")).is_empty(), "a stand-in agent has no pane");
            assert!(show(&pane("block:b1", "session:s1", "--exec")).is_empty(), "a host is never an option");

            let (_, places) = rex.snapshot("").unwrap();
            assert!(places.contains_key("block:b1") && !places.contains_key("-invalid-block"));
            assert!(calls(&dir).iter().all(|c| !c.contains("-invalid")));
        }

        #[test]
        fn an_overtaken_click_sends_nothing_more() {
            let (dir, rex) = stub("rex-overtaken");
            let show = |agent: &Agent, answers: u32| {
                let asked = Cell::new(0);
                rex.show(agent, "Unknown", &|| {
                    asked.set(asked.get() + 1);
                    asked.get() <= answers
                });
                calls(&dir)
            };
            let near = pane("block:b1", "session:s1", "");
            let sent = ["block ls -s session:s1 --json", "block focus -s session:s1 block:b1"];
            assert!(show(&near, 0).is_empty());
            assert_eq!(show(&near, 1), sent[..1]);
            assert_eq!(show(&near, 2), sent);
            let far = show(&pane("block:b2", "session:s2", "studio"), 3);
            assert_eq!(far.last().unwrap(), "client ls --json", "overtaken during the local lookup");
            assert_eq!(far.len(), 3);
        }

        #[test]
        fn a_command_that_hangs_is_ended() {
            let dir = TempDir::new("rex-hang");
            let rex = script(&dir, "#!/bin/sh\nwhile :; do sleep 0.2; done\n");
            let began = Instant::now();
            assert_eq!(rex.run(&["x"], ""), None);
            assert!((4..8).contains(&began.elapsed().as_secs()));
        }
    }

    /// A stand-in for the `rex` command.
    #[cfg(unix)]
    pub fn script(dir: &TempDir, text: &str) -> Rex {
        use std::os::unix::fs::PermissionsExt;
        let path = put(&dir.0, "rex", text.as_bytes());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        Rex::new(path)
    }
}
