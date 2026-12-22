//! What Pulse and Codex's own voice helper say to each other. The helper owns the call, the microphone and the speaker;
//! audio never crosses this pipe. Its private, same-build protocol is JSON behind a four-byte length, one question at a
//! time. Bytes and the clock go in; `Say` comes out.

use super::{quoted, wire};
use crate::json::{Json, obj};
use std::time::Duration;

const MAX_FRAME: usize = 128 * 1024;
const MAX_SDP: usize = 64 * 1024;
/// Codex's own meter noise floor, of 65535: at or below it, faint playback noise isn't the voice talking.
const SPEAKING_FLOOR: f64 = 512.0;
const POLL: Duration = Duration::from_millis(100);
/// A helper dying this soon after its devices open is the mark of an audio device changing under it.
const EARLY: Duration = Duration::from_secs(5);

#[derive(Debug, PartialEq)]
pub enum Say {
    /// Bytes for the helper.
    Frame(Vec<u8>),
    /// The call's offer, for Codex's server.
    Offer(String),
    /// The devices are open, and the microphone is muted or not as asked.
    Ready,
    Speaking(bool),
    /// It's over: end the helper.
    Failed {
        message: String,
        early: bool,
    },
}

/// One helper, from its hello to its end.
pub struct Talk {
    version: String,
    lock: Json,
    now: Duration,
    buffer: Vec<u8>,
    /// The reply awaited, and until when.
    expected: Option<(&'static str, Duration)>,
    /// Until when the server's answer may come.
    answer_by: Option<Duration>,
    muted: bool,
    sent_mute: bool,
    applied_mute: Option<bool>,
    devices_at: Option<Duration>,
    ready: bool,
    poll_at: Duration,
    over: bool,
    out: Vec<Say>,
}

/// What each awaited reply means, for a failure before the call is live.
fn step(reply: &str) -> &str {
    match reply {
        "ready" => "starting the helper",
        "runtimeReady" => "starting audio",
        "voiceClaimed" => "claiming the voice",
        "offer" => "creating the call",
        "transportReady" => "connecting the call",
        "devicesOpened" => "opening audio devices",
        "audioControlsApplied" => "setting the microphone",
        "audioState" => "reading audio levels",
        other => other,
    }
}

/// The numbers of "0.161.0"; a part that isn't one counts as 0.
fn at_least(version: &str, floor: [u32; 3]) -> bool {
    let mut parts = version.split(['.', '-', '+']).map(|p| p.parse().unwrap_or(0));
    [(); 3].map(|()| parts.next().unwrap_or(0)) >= floor
}

impl Talk {
    /// `version` and `commit` are the helper's own, from its manifest; `lock` is Codex's voice lock, as `os_string`
    /// writes it.
    pub fn new(version: &str, commit: &str, lock: Json, muted: bool, now: Duration) -> Talk {
        let mut talk = Talk {
            version: version.to_owned(),
            lock,
            now,
            buffer: Vec::new(),
            expected: None,
            answer_by: None,
            muted,
            sent_mute: false,
            applied_mute: None,
            devices_at: None,
            ready: false,
            poll_at: Duration::ZERO,
            over: false,
            out: Vec::new(),
        };
        talk.send(
            "hello",
            &[("protocol", 1.0.into()), ("buildCommit", commit.into())],
            "ready",
            30, // its audio libraries load before it can answer
        );
        talk
    }

    pub fn drain(&mut self) -> Vec<Say> {
        std::mem::take(&mut self.out)
    }

    pub fn next_deadline(&self) -> Option<Duration> {
        if self.over {
            return None;
        }
        let poll = (self.ready && self.expected.is_none()).then_some(self.poll_at);
        [self.expected.map(|e| e.1), self.answer_by, poll].into_iter().flatten().min()
    }

    pub fn tick(&mut self, now: Duration) {
        self.now = self.now.max(now);
        if self.over {
            return;
        }
        if let Some((reply, until)) = self.expected {
            if until <= self.now {
                // The helper waits for the lock without a word while a Codex in a terminal has a call.
                let why = if reply == "voiceClaimed" {
                    "Voice is in use in another Codex window. End that call, then try again.".to_owned()
                } else {
                    format!("Native voice timed out waiting for {reply}.")
                };
                self.fail(&why);
            }
        } else if self.answer_by.is_some_and(|until| until <= self.now) {
            self.fail("Native voice timed out waiting for the server answer.");
        } else if self.ready && self.poll_at <= self.now {
            self.poll_at = self.now + POLL;
            self.send("inspectAudio", &[], "audioState", 5);
        }
    }

    /// The server's answer to the offer.
    pub fn accept(&mut self, sdp: &str) {
        if self.answer_by.take().is_some() && !self.over {
            self.send("applyAnswer", &[("sdp", sdp.into())], "transportReady", 20);
        }
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        self.update_controls();
    }

    /// The helper's process ended.
    pub fn closed(&mut self) {
        self.fail("Native voice helper stopped.");
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
        while !self.over {
            let Some((head, rest)) = self.buffer.split_first_chunk::<4>() else { return };
            let length = u32::from_be_bytes(*head) as usize;
            if length == 0 || length > MAX_FRAME {
                return self.fail("Invalid native voice frame.");
            }
            let Some(payload) = rest.get(..length) else { return };
            let message = Json::parse_bytes(payload).ok();
            self.buffer.drain(..length + 4);
            match message {
                Some(message) => self.reply(&message),
                None => self.fail("Unexpected native voice response."),
            }
        }
    }

    fn reply(&mut self, message: &Json) {
        let kind = message.get("type").as_str();
        let Some((expected, _)) = self.expected else { return self.fail("Unexpected native voice response.") };
        if kind != Some(expected) {
            return self.fail(if kind == Some("transportTimedOut") {
                "The call couldn't connect in time."
            } else {
                "Unexpected native voice response."
            });
        }
        self.expected = None;
        match expected {
            "ready" => self.send("initializeRuntime", &[], "runtimeReady", 30),
            // Codex 0.178 made helpers take turns with the voice; older ones don't know the question.
            "runtimeReady" if at_least(&self.version, [0, 178, 0]) => {
                let lock = self.lock.clone();
                self.send("claimVoice", &[("lockPath", lock)], "voiceClaimed", 5);
            }
            "runtimeReady" | "voiceClaimed" => self.send("startTransport", &[], "offer", 20),
            "offer" => match message.get("sdp").as_str().filter(|s| !s.is_empty() && s.len() <= MAX_SDP) {
                Some(sdp) => {
                    self.out.push(Say::Offer(sdp.to_owned()));
                    self.answer_by = Some(self.now + Duration::from_secs(30));
                }
                None => self.fail("Invalid native voice offer."),
            },
            "transportReady" => {
                // Codex 0.161 added a required selection; older helpers reject the extra field.
                let selection = [("selection", obj::<0>([]))];
                let fields: &[_] = if at_least(&self.version, [0, 161, 0]) { &selection } else { &[] };
                self.send("openDevices", fields, "devicesOpened", 5);
            }
            "devicesOpened" => {
                self.devices_at = Some(self.now);
                self.update_controls();
            }
            "audioControlsApplied" => {
                self.applied_mute = Some(self.sent_mute);
                self.update_controls();
                if self.expected.is_none() && !self.ready {
                    self.ready = true;
                    self.poll_at = self.now + POLL;
                    self.out.push(Say::Ready);
                }
            }
            _ => {
                // The loudest sample played since the last look.
                let peak = message.get("state").get("speakerPeak").as_f64().unwrap_or(0.0);
                self.out.push(Say::Speaking(peak > SPEAKING_FLOOR));
                self.update_controls();
            }
        }
    }

    fn update_controls(&mut self) {
        if self.devices_at.is_none() || self.expected.is_some() || self.applied_mute == Some(self.muted) || self.over {
            return;
        }
        self.sent_mute = self.muted;
        let controls = obj([("microphoneMuted", self.muted.into()), ("speakerSuppressed", false.into())]);
        self.send("setAudioControls", &[("controls", controls)], "audioControlsApplied", 5);
    }

    fn send(&mut self, kind: &str, fields: &[(&str, Json)], reply: &'static str, seconds: u64) {
        let mut message = obj([("type", kind.into())]);
        for (key, value) in fields {
            message.set(key, value.clone());
        }
        let payload = wire(&message).into_bytes();
        if payload.len() > MAX_FRAME {
            return self.fail("Native voice message too large.");
        }
        let mut frame = (payload.len() as u32).to_be_bytes().to_vec();
        frame.extend(payload);
        self.expected = Some((reply, self.now + Duration::from_secs(seconds)));
        self.out.push(Say::Frame(frame));
    }

    /// A Codex update that changes this protocol shows up as a helper failing at one step with no reason of its own, so
    /// the step and the helper's version are named.
    fn fail(&mut self, why: &str) {
        if std::mem::replace(&mut self.over, true) {
            return;
        }
        let mut message = why.to_owned();
        if let Some((reply, _)) = self.expected.filter(|_| !self.ready) {
            message += &format!(" Step: {}.", step(reply));
        }
        if !self.version.is_empty() {
            message += &format!(" Codex {}.", self.version);
        }
        let early = self.devices_at.is_some_and(|at| self.now.saturating_sub(at) < EARLY);
        self.out.push(Say::Failed { message, early });
    }
}

/// A path as the helper reads one: Rust's `OsString`, whose Windows form is UTF-16 units.
pub fn os_string(path: &str) -> Json {
    obj([("Windows", Json::Array(path.encode_utf16().map(|unit| f64::from(unit).into()).collect()))])
}

/// A made-up helper's bytes, for tests: `text` is the message.
#[cfg(test)]
pub fn framed(text: &str) -> Vec<u8> {
    let mut frame = (text.len() as u32).to_be_bytes().to_vec();
    frame.extend(text.as_bytes());
    frame
}

/// `quoted`, for a value inside a hand-written message.
#[cfg(test)]
pub fn typed(kind: &str) -> String {
    format!("{{\"type\":{}}}", quoted(kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Duration = Duration::from_secs(1);

    fn talk(version: &str, muted: bool) -> Talk {
        Talk::new(version, "fixture", os_string("C:\\é"), muted, Duration::ZERO)
    }

    /// The one message it now asks.
    fn asks(t: &mut Talk) -> Json {
        let out = t.drain();
        let [Say::Frame(frame)] = &out[..] else { panic!("one frame, not {out:?}") };
        assert_eq!(frame[..4], ((frame.len() - 4) as u32).to_be_bytes());
        Json::parse_bytes(&frame[4..]).unwrap()
    }

    fn kind(t: &mut Talk) -> String {
        asks(t).get("type").as_str().unwrap().to_owned()
    }

    fn says(t: &mut Talk, text: &str) {
        t.bytes(&framed(text));
    }

    fn to_offer(t: &mut Talk) {
        assert_eq!(kind(t), "hello");
        says(t, r#"{"type":"ready"}"#);
        assert_eq!(kind(t), "initializeRuntime");
        says(t, r#"{"type":"runtimeReady"}"#);
        if at_least(&t.version, [0, 178, 0]) {
            assert_eq!(kind(t), "claimVoice");
            says(t, r#"{"type":"voiceClaimed"}"#);
        }
        assert_eq!(kind(t), "startTransport");
        says(t, r#"{"type":"offer","sdp":"fixture-offer"}"#);
        assert_eq!(t.drain(), [Say::Offer("fixture-offer".into())]);
    }

    fn to_devices(t: &mut Talk) -> Json {
        to_offer(t);
        t.accept("fixture-answer");
        let answer = asks(t);
        assert_eq!(answer.get("sdp").as_str(), Some("fixture-answer"));
        says(t, r#"{"type":"transportReady"}"#);
        asks(t)
    }

    fn live(t: &mut Talk) {
        to_devices(t);
        says(t, r#"{"type":"devicesOpened"}"#);
        assert_eq!(kind(t), "setAudioControls");
        says(t, r#"{"type":"audioControlsApplied"}"#);
        assert_eq!(t.drain(), [Say::Ready]);
    }

    fn failure(t: &mut Talk) -> (String, bool) {
        match t.drain().pop() {
            Some(Say::Failed { message, early }) => (message, early),
            other => panic!("it fails, not {other:?}"),
        }
    }

    #[test]
    fn each_version_is_asked_what_it_knows() {
        for (version, selects, claims) in [
            ("0.160.0", false, false),
            ("0.160.1", false, false),
            ("0.161.0", true, false),
            ("0.162.1", true, false),
            ("0.177.9", true, false),
            ("0.178.0", true, true),
            ("0.179.0-alpha.2", true, true),
            ("1.0.0", true, true),
        ] {
            let mut t = talk(version, true);
            let devices = to_devices(&mut t); // `to_offer` checks the claim
            assert_eq!(devices.get("selection").members().is_some(), selects, "{version}");
            assert_eq!(at_least(version, [0, 178, 0]), claims, "{version}");
        }
        assert!(!at_least("", [0, 161, 0]));
    }

    #[test]
    fn the_claim_carries_the_lock_as_rust_writes_a_windows_path() {
        let mut t = talk("0.179.0", false);
        let hello = asks(&mut t);
        assert_eq!((hello.get("protocol").as_f64(), hello.get("buildCommit").as_str()), (Some(1.0), Some("fixture")));
        says(&mut t, r#"{"type":"ready"}"#);
        asks(&mut t);
        says(&mut t, r#"{"type":"runtimeReady"}"#);
        let units: Vec<f64> =
            asks(&mut t).get("lockPath").get("Windows").items().iter().flat_map(Json::as_f64).collect();
        assert_eq!(units, [67.0, 58.0, 92.0, 233.0]);
        t.tick(5 * S);
        let (message, early) = failure(&mut t);
        assert!(message.starts_with("Voice is in use in another Codex window.") && !early, "{message}");
    }

    #[test]
    fn a_call_opens_muted_as_asked_and_then_watches_the_speaker() {
        let mut t = talk("0.162.1", true);
        to_devices(&mut t);
        says(&mut t, r#"{"type":"devicesOpened"}"#);
        let controls = asks(&mut t);
        assert_eq!(controls.get("controls").get("microphoneMuted").as_bool(), Some(true));
        assert_eq!(controls.get("controls").get("speakerSuppressed").as_bool(), Some(false));
        t.set_muted(false); // changed while the first is applied: one more before it's ready
        assert!(t.drain().is_empty());
        says(&mut t, r#"{"type":"audioControlsApplied"}"#);
        assert_eq!(asks(&mut t).get("controls").get("microphoneMuted").as_bool(), Some(false));
        says(&mut t, r#"{"type":"audioControlsApplied"}"#);
        assert_eq!(t.drain(), [Say::Ready]);
        t.set_muted(false);
        t.tick(POLL / 2);
        assert!(t.drain().is_empty(), "nothing changed, and no look is due");
        for (at, peak, speaking) in [(1, 513, true), (2, 512, false), (3, 0, false)] {
            t.tick(POLL * at);
            assert_eq!(kind(&mut t), "inspectAudio");
            // In pieces, as a pipe may bring it.
            let frame =
                framed(&format!(r#"{{"type":"audioState","state":{{"microphonePeak":9,"speakerPeak":{peak}}}}}"#));
            for byte in &frame[..frame.len() - 1] {
                t.bytes(&[*byte]);
            }
            assert!(t.drain().is_empty());
            t.bytes(&frame[frame.len() - 1..]);
            assert_eq!(t.drain(), [Say::Speaking(speaking)], "{peak}");
        }
        t.set_muted(true);
        assert_eq!(asks(&mut t).get("controls").get("microphoneMuted").as_bool(), Some(true));
    }

    #[test]
    fn a_failure_names_its_step_and_version() {
        let mut t = talk("0.162.1", true);
        to_devices(&mut t);
        says(&mut t, r#"{"type":"error"}"#);
        let expected = "Unexpected native voice response. Step: opening audio devices. Codex 0.162.1.";
        assert_eq!(failure(&mut t), (expected.into(), false));
        says(&mut t, r#"{"type":"devicesOpened"}"#);
        t.closed();
        t.tick(100 * S);
        assert!(t.drain().is_empty() && t.next_deadline().is_none(), "it fails once");

        for bad in [&[0, 0, 0, 0][..], &[0, 2, 0, 1], &[0, 0, 0, 2, b'{', b'x']] {
            let mut t = talk("0.162.1", true);
            to_offer(&mut t);
            t.bytes(bad);
            assert!(!failure(&mut t).1, "a malformed frame isn't worth a retry");
        }
        for offer in ["", &"x".repeat(MAX_SDP + 1)] {
            let mut t = talk("0.162.1", true);
            for reply in ["ready", "runtimeReady"] {
                says(&mut t, &typed(reply));
            }
            says(&mut t, &format!(r#"{{"type":"offer","sdp":"{offer}"}}"#));
            assert_eq!(failure(&mut t).0, "Invalid native voice offer. Codex 0.162.1.");
        }
        let mut t = talk("0.179.0", true);
        to_offer(&mut t);
        t.accept("a");
        says(&mut t, r#"{"type":"transportTimedOut"}"#);
        let expected = "The call couldn't connect in time. Step: connecting the call. Codex 0.179.0.";
        assert_eq!(failure(&mut t).0, expected);
    }

    #[test]
    fn a_death_just_after_the_devices_open_is_early() {
        for (after, early) in [(1, true), (5, false)] {
            let mut t = talk("0.162.1", true);
            live(&mut t);
            t.now = after * S;
            t.closed();
            assert_eq!(failure(&mut t), ("Native voice helper stopped. Codex 0.162.1.".into(), early));
        }
    }

    #[test]
    fn every_wait_ends() {
        let mut t = talk("0.162.1", true);
        assert_eq!(t.next_deadline(), Some(30 * S));
        t.tick(30 * S);
        let expected = "Native voice timed out waiting for ready. Step: starting the helper. Codex 0.162.1.";
        assert!(t.drain().contains(&Say::Failed { message: expected.into(), early: false }));

        let mut t = talk("0.162.1", true);
        to_offer(&mut t);
        assert_eq!(t.next_deadline(), Some(30 * S));
        t.tick(30 * S);
        assert_eq!(failure(&mut t).0, "Native voice timed out waiting for the server answer. Codex 0.162.1.");
        t.accept("too late");
        assert!(t.drain().is_empty());
    }
}
