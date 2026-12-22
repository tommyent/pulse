//! The running pet: the session, Codex's app-server, the voice helper and `pet.json`. The window thread owns it, calls
//! `pump` when `wake` was called or `next` has passed, and draws from `session`.

use super::child::{Child, Out, launch};
use super::install::Codex;
use super::session::{Cue, Do, Failure, Saved, Session, VoiceState};
use super::voice::{Say, Talk};
use super::wire;
use crate::json::Json;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// How long a stopped app-server has to finish writing its conversation.
const SERVER_GRACE: Duration = Duration::from_secs(1);

/// Where the pet's things are on this machine.
pub struct Places {
    /// `Documents\codex-pet`.
    pub folder: PathBuf,
    /// The person's own folder, where Codex starts.
    pub home: PathBuf,
    /// `pet.json`; `None` keeps nothing.
    pub saved: Option<PathBuf>,
    /// Codex's voice lock.
    pub voice_lock: Json,
}

enum From {
    Server(u64, Out),
    Voice(u64, Out),
}

struct Call {
    number: u64,
    talk: Talk,
    child: Option<Child>,
    /// Frames said before the helper was up.
    waiting: Vec<Vec<u8>>,
}

pub struct Pet {
    pub session: Session,
    places: Places,
    find: Box<dyn Fn() -> Option<Codex> + Send>,
    wake: Arc<dyn Fn() + Send + Sync>,
    say: Sender<From>,
    heard: Receiver<From>,
    /// One per started server and helper: what an older one still says is ignored.
    run: u64,
    server_run: u64,
    server: Option<Child>,
    lines: Vec<u8>,
    voice_run: u64,
    call: Option<Call>,
    cues: VecDeque<Cue>,
}

impl Pet {
    pub fn new(
        places: Places,
        version: &str,
        find: impl Fn() -> Option<Codex> + Send + 'static,
        microphone_allowed: impl Fn() -> bool + Send + 'static,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Pet {
        // Unreadable, nothing is remembered: Codex asks again.
        let saved = places.saved.as_ref().and_then(|path| crate::storage::read_retrying(path).ok());
        let saved = saved.and_then(|bytes| Json::parse_bytes(&bytes).ok()).map(|j| Saved::from_json(&j));
        let (say, heard) = channel();
        let mut session = Session::new(saved.unwrap_or_default(), places.folder.clone(), version, microphone_allowed);
        session.began = Some(Instant::now());
        Pet {
            session,
            places,
            find: Box::new(find),
            wake: Arc::new(wake),
            say,
            heard,
            run: 0,
            server_run: 0,
            server: None,
            lines: Vec::new(),
            voice_run: 0,
            call: None,
            cues: VecDeque::new(),
        }
    }

    /// The time the session's clock and the voice shortcut run on.
    pub fn now(&self) -> Duration {
        self.session.elapsed()
    }

    /// Whether a call can be made with the Codex that is installed, else why not.
    pub fn voice_ships(&self) -> Result<(), String> {
        (self.find)().ok_or(Failure::NotInstalled.to_string())?.voice().map(drop)
    }

    /// The sounds to play now.
    pub fn cues(&mut self) -> impl Iterator<Item = Cue> + '_ {
        self.cues.drain(..)
    }

    /// Takes in what arrived, moves the clock, and does what the session wants. True when something came of it.
    pub fn pump(&mut self) -> bool {
        let mut moved = false;
        while let Ok(from) = self.heard.try_recv() {
            moved = true;
            match from {
                From::Server(run, out) if run == self.server_run => self.server_says(out),
                From::Voice(run, out) if run == self.voice_run => self.helper_says(out),
                From::Server(..) | From::Voice(..) => {}
            }
            self.act();
        }
        let now = self.now();
        let due = |at: Option<Duration>| at.is_some_and(|at| at <= now);
        moved |= due(self.session.next_deadline()) || due(self.call.as_ref().and_then(|c| c.talk.next_deadline()));
        self.session.tick(now);
        if let Some(call) = &mut self.call {
            call.talk.tick(now);
        }
        self.act() || moved
    }

    /// How long until `pump` is needed again, when nothing arrives.
    pub fn next(&self) -> Option<Duration> {
        let call = self.call.as_ref().and_then(|c| c.talk.next_deadline());
        let at = [self.session.next_deadline(), call].into_iter().flatten().min()?;
        Some(at.saturating_sub(self.now()))
    }

    fn act(&mut self) -> bool {
        let mut any = false;
        loop {
            let said = self.hear_talk();
            let todo = self.session.drain();
            if todo.is_empty() && !said {
                return any;
            }
            any = true;
            for what in todo {
                self.perform(what);
            }
        }
    }

    fn perform(&mut self, what: Do) {
        match what {
            Do::StartServer => {
                self.lines.clear();
                match (self.find)() {
                    Some(codex) => {
                        let command = codex.server(&self.places.home, std::env::vars_os());
                        self.server_run = self.launch(command, SERVER_GRACE, From::Server);
                    }
                    None => self.session.server_failed(Failure::NotInstalled),
                }
            }
            Do::StopServer => self.end_server(),
            Do::Write(message) => {
                if let Some(server) = &self.server {
                    server.write((wire(&message) + "\n").into_bytes());
                }
            }
            Do::Save => {
                // Not saved, a choice lasts until Pulse quits; nothing is allowed that wasn't asked for.
                if let Some(path) = &self.places.saved {
                    let _ = crate::storage::write_atomic(path, self.session.saved().to_json().to_pretty().as_bytes());
                }
            }
            Do::Cue(cue) => self.cues.push_back(cue),
            Do::VoiceOffer { call, muted } => {
                self.end_call();
                match (self.find)().ok_or(Failure::NotInstalled.to_string()).and_then(|codex| codex.voice()) {
                    Ok(host) => {
                        let lock = self.places.voice_lock.clone();
                        let talk = Talk::new(&host.version, &host.commit, lock, muted, self.now());
                        self.voice_run = self.launch(host.command(std::env::vars_os()), Duration::ZERO, From::Voice);
                        self.call = Some(Call { number: call, talk, child: None, waiting: Vec::new() });
                    }
                    Err(why) => self.session.voice_offer(call, Err(why)),
                }
            }
            Do::VoiceAnswer { call, sdp } => {
                if let Some(open) = self.call.as_mut().filter(|open| open.number == call) {
                    open.talk.accept(&sdp);
                }
            }
            Do::VoiceMuted(muted) => {
                if let Some(call) = &mut self.call {
                    call.talk.set_muted(muted);
                }
            }
            Do::VoiceClose => self.end_call(),
        }
    }

    fn launch(&mut self, command: Command, grace: Duration, from: fn(u64, Out) -> From) -> u64 {
        self.run += 1;
        let (run, say, wake) = (self.run, self.say.clone(), self.wake.clone());
        launch(command, grace, move |out| {
            let _ = say.send(from(run, out)); // a pet that has gone drops the program with it
            wake();
        });
        run
    }

    fn end_server(&mut self) {
        self.server_run = 0;
        self.server = None;
        self.lines.clear();
    }

    fn end_call(&mut self) {
        self.voice_run = 0;
        self.call = None;
    }

    fn server_says(&mut self, out: Out) {
        match out {
            Out::Started(child) => {
                self.server = Some(child);
                self.session.server_up();
            }
            Out::Failed(why) => {
                self.end_server();
                self.session.server_failed(Failure::Remote(format!("Codex couldn't be started: {why}")));
            }
            Out::Bytes(bytes) => {
                self.lines.extend(bytes);
                let Some(end) = self.lines.iter().rposition(|b| *b == b'\n') else { return };
                let rest = self.lines.split_off(end + 1);
                for line in std::mem::replace(&mut self.lines, rest).split(|b| *b == b'\n') {
                    self.session.line(&String::from_utf8_lossy(line));
                }
            }
            Out::Closed => {
                self.end_server();
                self.session.server_closed();
            }
        }
    }

    fn helper_says(&mut self, out: Out) {
        let now = self.now();
        let Some(call) = &mut self.call else { return };
        call.talk.tick(now); // so a death is timed by when it came
        match out {
            Out::Started(child) => {
                call.waiting.drain(..).for_each(|frame| child.write(frame));
                call.child = Some(child);
            }
            Out::Bytes(bytes) => call.talk.bytes(&bytes),
            Out::Failed(_) | Out::Closed => call.talk.closed(),
        }
    }

    fn hear_talk(&mut self) -> bool {
        let Some(call) = &mut self.call else { return false };
        let said = call.talk.drain();
        let number = call.number;
        for say in &said {
            match say {
                Say::Frame(frame) => match self.call.as_mut() {
                    Some(Call { child: Some(child), .. }) => child.write(frame.clone()),
                    Some(call) => call.waiting.push(frame.clone()),
                    None => {}
                },
                Say::Offer(sdp) => self.session.voice_offer(number, Ok(sdp.clone())),
                Say::Ready => self.session.voice_ready(number),
                Say::Speaking(on) => self.session.voice_speaking(number, *on),
                Say::Failed { message, early } => {
                    self.end_call();
                    self.session.voice_failed(number, message.clone(), *early);
                }
            }
        }
        !said.is_empty()
    }

    pub fn on_call(&self) -> bool {
        self.session.voice() != VoiceState::Off
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::json::obj;
    use crate::pet::session::Session;
    use crate::providers::ProviderEnv;
    use crate::storage::tests::TempDir;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    const LONG: Duration = Duration::from_secs(10);

    /// A harmless app-server: it opens a conversation and a call and says what else it was asked.
    const SERVER: &str = r#"#!/bin/sh
echo start >> "$CODEX_HOME/log"
id() { printf '%s' "$1" | sed -n 's/.*"id": *\([0-9]*\).*/\1/p'; }
while IFS= read -r line; do
  n=$(id "$line")
  case "$line" in
    *'"initialize"'*) echo "{\"id\":$n,\"result\":{}}" ;;
    *'"thread/start"'*|*'"thread/resume"'*) echo "{\"id\":$n,\"result\":{\"thread\":{\"id\":\"t1\"},\"model\":\"m\"}}" ;;
    *'"turn/start"'*'quit now'*) exit 3 ;;
    *'"turn/start"'*) echo "{\"id\":$n,\"result\":{\"turn\":{\"id\":\"u$n\"}}}"
      echo '{"method":"turn/started","params":{"threadId":"t1","turn":{"id":"u'"$n"'"}}}'
      echo '{"method":"item/completed","params":{"threadId":"t1","turnId":"u'"$n"'","item":{"type":"agentMessage","id":"a'"$n"'","text":"Hello é.","phase":"final_answer"}}}'
      echo '{"method":"turn/completed","params":{"threadId":"t1","turn":{"id":"u'"$n"'","status":"completed"}}}' ;;
    *'"thread/realtime/start"'*) echo "{\"id\":$n,\"result\":{}}"
      echo '{"method":"thread/realtime/sdp","params":{"threadId":"t1","sdp":"answer"}}' ;;
    *'"id"'*) echo "{\"id\":$n,\"result\":{}}" ;;
  esac
done
echo end >> "$CODEX_HOME/log"
"#;

    /// Answers each message with the next reply, in order.
    const HELPER: &str = r#"#!/bin/sh
say() { n=${#1}; printf "\\000\\000\\$(printf %03o $((n / 256)))\\$(printf %03o $((n % 256)))%s" "$1"; }
take() { set -- $(dd bs=1 count=4 2>/dev/null | od -An -tu1); [ -n "$4" ] || exit 0; dd bs=1 count=$(($3 * 256 + $4)) of=/dev/null 2>/dev/null; }
for reply in '{"type":"ready"}' '{"type":"runtimeReady"}' '{"type":"offer","sdp":"offer"}' '{"type":"transportReady"}' '{"type":"devicesOpened"}' '{"type":"audioControlsApplied"}'; do take; say "$reply"; done
while :; do take; say '{"type":"audioState","state":{"microphonePeak":0,"speakerPeak":900}}'; done
"#;

    struct Bench {
        dir: TempDir,
        woken: Receiver<()>,
        pet: Pet,
    }

    fn program(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    fn pet(dir: &Path) -> (Pet, Receiver<()>) {
        let (tx, woken) = channel();
        let env = ProviderEnv {
            http: Arc::new(crate::http::fake::FakeHttp::new(|_| Err("no network".into()))),
            web: Arc::new(crate::providers::web::NoWeb),
            claude_dir: dir.into(),
            codex_dir: dir.into(),
            grok_auth: dir.into(),
            agy_log_dir: dir.into(),
            search_path: vec![dir.join("bin")],
        };
        let places = Places {
            folder: dir.join("codex-pet"),
            home: dir.into(),
            saved: Some(dir.join("pet.json")),
            voice_lock: Json::Null,
        };
        let pet = Pet::new(
            places,
            "0",
            move || Codex::find(&env),
            || true,
            move || {
                let _ = tx.send(());
            },
        );
        (pet, woken)
    }

    impl Bench {
        fn new(tag: &str) -> Bench {
            let dir = TempDir::new(tag);
            let home = dir.0.to_string_lossy();
            program(&dir.0.join("bin/codex"), &SERVER.replace("$CODEX_HOME", &home));
            program(&dir.0.join("codex-resources/voice/bin/codex-voice-host"), HELPER);
            let manifest = r#"{"buildCommit":"fixture","appVersion":"0.162.1"}"#;
            std::fs::write(dir.0.join("codex-resources/voice/manifest.json"), manifest).unwrap();
            let (pet, woken) = pet(&dir.0);
            Bench { dir, woken, pet }
        }

        fn until(&mut self, what: &str, done: impl Fn(&Session) -> bool) {
            let end = Instant::now() + LONG;
            loop {
                self.pet.pump();
                if done(&self.pet.session) {
                    return;
                }
                assert!(Instant::now() < end, "{what}: {:?}", self.pet.session.status());
                let wait = self.pet.next().unwrap_or(LONG).min(LONG);
                let _ = self.woken.recv_timeout(wait);
            }
        }

        fn log(&self) -> String {
            std::fs::read_to_string(self.dir.0.join("log")).unwrap_or_default()
        }
    }

    #[test]
    fn a_message_starts_codex_once_and_its_conversation_is_saved() {
        let mut b = Bench::new("pet-host");
        b.pet.session.send("hi");
        b.pet.session.send("again");
        b.until("answered twice", |s| s.messages().iter().filter(|m| m.text == "Hello é.").count() == 2);
        assert_eq!(b.log(), "start\n");
        let (next, _) = pet(&b.dir.0);
        assert_eq!(next.session.saved().thread.as_deref(), Some("t1"), "the next start continues it");
        // Pulse ends: so does the server.
        let Bench { dir, pet, .. } = b;
        drop(pet);
        let end = Instant::now() + LONG;
        while std::fs::read_to_string(dir.0.join("log")).unwrap() != "start\nend\n" {
            assert!(Instant::now() < end, "its input closed, it leaves by itself");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_message_after_a_quiet_minute_gets_a_fresh_timeout() {
        let mut b = Bench::new("pet-timeout");
        b.pet.session.send("first");
        b.until("first answer", |s| s.messages().iter().any(|m| m.text == "Hello é.") && !s.thinking());
        b.pet.session.began = Some(Instant::now() - Duration::from_secs(60));
        b.pet.session.send("second");
        b.pet.pump();
        assert_eq!(b.pet.session.status(), None);
        b.until("second answer", |s| s.messages().iter().filter(|m| m.text == "Hello é.").count() == 2);
        assert_eq!(b.pet.session.status(), None);
    }

    #[test]
    fn a_server_that_exits_fails_its_requests_and_the_next_message_starts_one() {
        let mut b = Bench::new("pet-exit");
        for n in 1..=3 {
            b.pet.session.send("quit now");
            b.until("it went", |s| s.status() == Some(super::super::session::RECONNECT_NOTE) && !s.thinking());
            b.pet.session.send("hi");
            b.until("the next answers", |s| s.messages().iter().filter(|m| m.text == "Hello é.").count() >= n);
            assert_eq!(b.log().matches("start").count(), n + 1, "one start after each exit");
        }
    }

    #[test]
    fn no_codex_says_so() {
        let mut b = Bench::new("pet-none");
        std::fs::remove_file(b.dir.0.join("bin/codex")).unwrap();
        b.pet.session.send("hi");
        b.until("it says why", |s| s.status().is_some());
        assert_eq!(b.pet.session.status(), Some("Codex CLI not found (install codex, then sign in)"));
        assert_eq!(b.pet.voice_ships().unwrap_err(), "Codex CLI not found (install codex, then sign in)");
    }

    #[test]
    fn a_call_goes_through_the_helper_and_ends() {
        let mut b = Bench::new("pet-call");
        b.pet.voice_ships().unwrap();
        b.pet.session.start_voice();
        b.until("the voice speaks", |s| s.voice() == VoiceState::Speaking);
        assert_eq!(b.pet.cues().collect::<Vec<_>>(), [Cue::Start]);
        assert!(b.pet.on_call() && b.pet.next().unwrap() <= Duration::from_secs(5));
        b.pet.session.stop_voice();
        b.pet.pump();
        assert!(b.pet.call.is_none() && !b.pet.on_call());
        assert_eq!(b.pet.cues().collect::<Vec<_>>(), [Cue::End]);

        std::fs::remove_file(b.dir.0.join("codex-resources/voice/manifest.json")).unwrap();
        b.pet.session.start_voice();
        b.until("without a helper it says so", |s| s.voice() == VoiceState::Off && s.status().is_some());
        assert_eq!(b.pet.session.status(), Some("Install a Codex CLI package with native voice support."));
    }

    #[test]
    fn a_damaged_file_remembers_nothing() {
        let dir = TempDir::new("pet-damaged");
        for text in ["", "{", "[]", r#"{"thread":7,"rememberedApprovals":"all"}"#] {
            std::fs::write(dir.0.join("pet.json"), text).unwrap();
            assert_eq!(*pet(&dir.0).0.session.saved(), Saved::default(), "{text}");
        }
        std::fs::write(dir.0.join("pet.json"), wire(&obj([("thread", "t9".into())]))).unwrap();
        assert_eq!(pet(&dir.0).0.session.saved().thread.as_deref(), Some("t9"));
    }
}
