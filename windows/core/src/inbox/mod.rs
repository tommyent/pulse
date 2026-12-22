//! The Plannotator Inbox ring (<https://plannotator.ai>): what it shows, read from the Inbox window's own thread list.
//! Ported from `Sources/Pulse/Inbox.swift`; the reader that keeps up with the running Inbox is `monitor.rs`.
//!
//! The list is the window's, not a published API: the section ids, each row's `thread_id`, and for the card its question,
//! subject, project, time and PC are read, each only if it's there. A list without any of the three sections below is
//! unreadable, never a quiet 0.

pub mod monitor;

pub use monitor::InboxMonitor;

use crate::agents::{age, board, popup::one_line};
use crate::json::Json;
use crate::time::{parse_iso8601, secs_between, try_add_secs};
use std::collections::{HashMap, HashSet};
use std::time::SystemTime;

/// On the ring, the tick and the card's rows: stopped is red, holding teal, waiting orange.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Waiting,
    Holding,
    Stopped,
}

impl Tone {
    /// A row's state in words.
    pub fn words(self) -> &'static str {
        match self {
            Tone::Stopped => "Stopped on you",
            Tone::Holding => "Holding up work",
            Tone::Waiting => "Waiting on you",
        }
    }
}

/// One thread waiting on you, as the card lists it. Its words are the agents': plain text on one line, never Markdown.
#[derive(Clone, Debug, PartialEq)]
pub struct Thread {
    pub id: String,
    pub tone: Tone,
    /// What waits on you: the open question, else the thread's subject or name.
    pub title: String,
    pub project: Option<String>,
    /// When its oldest open question was asked; `None` when none is open (a plan waiting for Start, say).
    pub since: Option<SystemTime>,
    /// The linked computer it's on; `None` for this PC's.
    pub machine: Option<String>,
}

impl Thread {
    /// "pulse · 4 min · on studio": the card's line under the title.
    pub fn detail(&self, now: SystemTime) -> String {
        let parts = [
            self.project.clone(),
            self.since.map(|since| age(secs_between(since, now))),
            self.machine.as_ref().map(|name| format!("on {name}")),
        ];
        parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }
}

/// The threads in the Inbox's "Stopped on you", "Holding up work" and "Waiting on you", each once, in its order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InboxBoard {
    pub threads: Vec<Thread>,
}

impl InboxBoard {
    /// `None` for a list in a format Pulse doesn't know.
    pub fn from_list(list: &[u8]) -> Option<InboxBoard> {
        let list = Json::parse_bytes(list).ok()?;
        let sections = list.get("sections").items();
        // the window's order, so a thread listed twice counts where it shows first
        let known = [("stopped", Tone::Stopped), ("holding", Tone::Holding), ("waiting", Tone::Waiting)];
        let is = |section: &Json, id: &str| section.get("id").as_str() == Some(id);
        if !sections.iter().any(|s| known.iter().any(|(id, _)| is(s, id))) {
            return None;
        }
        // the linked computers' names, by their Inbox's id; this PC's threads carry none
        let here = list.get("self").as_str();
        let machines: HashMap<&str, String> = (list.get("machines").items().iter())
            .filter_map(|m| Some((m.get("id").as_str().filter(|id| Some(*id) != here)?, text(m.get("name"))?)))
            .collect();
        let mut seen = HashSet::new();
        let mut threads = Vec::new();
        for (id, tone) in known {
            for row in sections.iter().filter(|s| is(s, id)).flat_map(|s| s.get("threads").items()) {
                let Some(thread) = row.get("thread_id").as_str().filter(|t| !t.is_empty() && seen.insert(*t)) else {
                    continue;
                };
                let title = text(row.get("questions").get("prompt"))
                    .or_else(|| text(row.get("subject")))
                    .or_else(|| text(row.get("thread_name")));
                threads.push(Thread {
                    id: thread.to_owned(),
                    tone,
                    title: title.unwrap_or_else(|| "A thread".to_owned()),
                    project: text(row.get("project").get("name")),
                    // since its oldest open question; a plan or a message waiting with none has no date in the list, so
                    // no age, as an agent's unknown start
                    since: row.get("waiting_since").as_str().and_then(parse_iso8601),
                    machine: row.get("machine").as_str().and_then(|m| machines.get(m)).cloned(),
                });
            }
        }
        Some(InboxBoard { threads })
    }

    /// Made-up threads, no one's Inbox: one holding up work and two waiting, a teal 3; without `holding`, an orange 2.
    pub fn sample(now: SystemTime, holding: bool) -> InboxBoard {
        let thread = |n: u32, tone, title: &str, project: &str, minutes: f64| Thread {
            id: format!("sample-{n}"),
            tone,
            title: title.to_owned(),
            project: Some(project.to_owned()),
            since: try_add_secs(now, -minutes * 60.0),
            machine: (n == 3).then(|| "Studio PC".to_owned()),
        };
        let mut threads = vec![
            thread(1, Tone::Holding, "Ship the new icon in this build?", "sample-app", 4.0),
            thread(2, Tone::Waiting, "Which of the two landing page layouts?", "sample-site", 38.0),
            thread(3, Tone::Waiting, "Keep the old settings file after the move?", "sample-app", 180.0),
        ];
        threads.retain(|t| holding || t.tone != Tone::Holding);
        InboxBoard { threads }
    }

    fn count(&self, tone: Tone) -> usize {
        self.threads.iter().filter(|t| t.tone == tone).count()
    }

    /// The number under the ring: every thread waiting on you.
    pub fn number(&self) -> usize {
        self.threads.len()
    }

    /// A thread stopped on you over one holding up work over one waiting alone; `None` when nothing waits.
    pub fn tone(&self) -> Option<Tone> {
        [Tone::Stopped, Tone::Holding, Tone::Waiting].into_iter().find(|tone| self.count(*tone) > 0)
    }

    /// The tick on the tucked rail, as the agents ring's.
    pub fn tick(&self) -> f32 {
        board::tick(self.number())
    }

    /// The ring in words, for its accessibility name.
    pub fn spoken(&self) -> String {
        let parts: Vec<String> =
            [(Tone::Stopped, "stopped on you"), (Tone::Holding, "holding up work"), (Tone::Waiting, "waiting on you")]
                .into_iter()
                .filter(|(tone, _)| self.count(*tone) > 0)
                .map(|(tone, words)| format!("{} {words}", self.count(tone)))
                .collect();
        if parts.is_empty() { "Nothing waiting on you".to_owned() } else { parts.join(", ") }
    }
}

/// A string worth showing, on one line; `None` for anything else.
fn text(value: &Json) -> Option<String> {
    value.as_str().map(one_line).filter(|words| !words.is_empty())
}

/// A thread id Pulse may hand to `plannotator inbox --open`: Plannotator's own pattern, and never starting with "-",
/// which would read as an option.
fn is_thread_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && !id.starts_with('-')
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// The running Inbox's port, from its record (`inbox.json`).
fn port(record: &[u8]) -> Option<u16> {
    let port = Json::parse_bytes(record).ok()?.get("port").as_f64()?;
    (port.fract() == 0.0 && (1.0..=65535.0).contains(&port)).then_some(port as u16)
}

/// Whether a feed event can move a thread in or out of the waiting sections, so the list is read again: a record here or
/// on a linked computer, the linked ones' snapshot, a snooze, and `hello`, which opens every stream (a reconnect catches
/// up). Not the Inbox's own status, the linked computers' outbox or their delivery states.
fn refreshes(event: &str) -> bool {
    matches!(event, "hello" | "record" | "machine" | "machines" | "snoozes")
}

/// Whether the person has turned the Inbox on here, by Plannotator's own rule: its `turned-on` mark (`mark`; `None` when
/// there is none) unless it says `"on": false`, and with no mark, whether an Inbox has run here. Pulse offers the ring
/// only then, so its click is never the run that turns the Inbox on, which connects the agents Plannotator finds.
fn turned_on(mark: Option<&[u8]>, ran: bool) -> bool {
    mark.map_or(ran, |mark| {
        Json::parse_bytes(mark).ok().and_then(|json| json.get("on").as_bool()) != Some(false) // unreadable counts as on
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::{add_secs, from_unix};

    fn board(list: &str) -> Option<InboxBoard> {
        InboxBoard::from_list(list.as_bytes())
    }

    #[test]
    fn each_waiting_thread_counts_once() {
        let board = board(
            r#"{"serverSession":"s","version":"0.29.37","extra":{"ignored":true},
             "sections":[
              {"id":"stopped","title":"Stopped on you","threads":[{"thread_id":"t1","subject":"Sign in","unseen":1}]},
              {"id":"holding","title":"Holding up work","threads":[{"thread_id":"t2"},{"thread_id":"t3"}]},
              {"id":"waiting","title":"Waiting on you","threads":[{"thread_id":"t4"},{"thread_id":"t2"},{"subject":"no id"}]},
              {"id":"new","title":"New since you looked","threads":[{"thread_id":"t5"}]},
              {"id":"quiet","title":"Quiet","threads":[{"thread_id":"t6"}]},
              {"id":"later","title":"A section a newer Inbox adds","threads":[{"thread_id":"t7"}]}
             ]}"#,
        )
        .unwrap();
        assert_eq!([Tone::Stopped, Tone::Holding, Tone::Waiting].map(|t| board.count(t)), [1, 2, 1]);
        assert_eq!((board.number(), board.tone(), board.tick()), (4, Some(Tone::Stopped), 20.0));
        assert_eq!(board.spoken(), "1 stopped on you, 2 holding up work, 1 waiting on you");
    }

    #[test]
    fn a_stop_over_a_hold_over_waiting_alone() {
        let holding = board(
            r#"{"sections":[{"id":"stopped","threads":[]},{"id":"holding","threads":[{"thread_id":"a"}]},{"id":"waiting","threads":[{"thread_id":"b"}]}]}"#,
        )
        .unwrap();
        assert_eq!((holding.tone(), holding.number(), holding.tick()), (Some(Tone::Holding), 2, 12.0));
        let waiting = board(r#"{"sections":[{"id":"waiting","threads":[{"thread_id":"a"}]}]}"#).unwrap();
        assert_eq!((waiting.tone(), waiting.number(), waiting.tick()), (Some(Tone::Waiting), 1, 8.0));
        let empty =
            board(r#"{"sections":[{"id":"waiting","threads":[]},{"id":"quiet","threads":[{"thread_id":"q"}]}]}"#);
        let empty = empty.unwrap();
        assert_eq!((empty.number(), empty.tick(), empty.tone()), (0, 0.0, None));
        assert_eq!(empty.spoken(), "Nothing waiting on you");
    }

    #[test]
    fn a_format_pulse_does_not_know_is_unreadable_never_a_quiet_0() {
        for list in [
            "not json",
            r#"{"threads":[]}"#,
            r#"{"sections":[{"id":"quiet","threads":[]}]}"#,
            r#"{"sections":{"waiting":[]}}"#,
        ] {
            assert_eq!(board(list), None, "{list}");
        }
    }

    #[test]
    fn the_cards_rows() {
        let rows = board(
            r#"{"self":"ibx_here",
             "machines":[{"id":"ibx_here","name":"desk","self":true},{"id":"ibx_studio","name":"Studio  PC"}],
             "sections":[
              {"id":"holding","threads":[{"thread_id":"h1","subject":"Beta","thread_name":"Beta release","machine":"ibx_studio",
                "project":{"id":"p1","name":"meantime"},"waiting_since":"2026-12-17T14:08:15.673Z","last_agent_at":"2026-12-17T16:00:00Z",
                "questions":{"open":1,"prompt":"Which version\nshould the \u202Ebeta be?","holds_up":["the beta"]}}]},
              {"id":"waiting","threads":[
                {"thread_id":"w1","subject":"  ","thread_name":"Plan","machine":"ibx_here","waiting_since":null,"plan_waiting":true,
                 "last_agent_at":"2026-12-17T14:00:00Z","questions":{"open":0,"prompt":null}},
                {"thread_id":"w2","machine":"ibx_gone","project":{"name":""},"waiting_since":"yesterday"},
                {"thread_id":"w3","waiting_since":"2026-12-17T14:00:00Z"},
                {"thread_id":"h1","subject":"listed twice"}]},
              {"id":"new","threads":[{"thread_id":"n1","subject":"a report: not on the card"}]}
             ]}"#,
        )
        .unwrap()
        .threads;
        let asked = from_unix(1_797_516_495.673);
        let row = |id: &str, tone, title: &str| Thread {
            id: id.into(),
            tone,
            title: title.into(),
            project: None,
            since: None,
            machine: None,
        };
        assert!(secs_between(asked, rows[0].since.unwrap()).abs() < 0.001, "its oldest question, not later messages");
        let expected = [
            Thread {
                project: Some("meantime".into()),
                since: rows[0].since,
                machine: Some("Studio PC".into()),
                ..row("h1", Tone::Holding, "Which version should the beta be?")
            },
            row("w1", Tone::Waiting, "Plan"),
            row("w2", Tone::Waiting, "A thread"),
            Thread { since: Some(from_unix(1_797_516_000.0)), ..row("w3", Tone::Waiting, "A thread") },
        ];
        assert_eq!(rows, expected);
        assert_eq!(rows[0].detail(add_secs(asked, 4.0 * 60.0 + 59.0)), "meantime · 4 min · on Studio PC");
        assert_eq!(rows[2].detail(asked), "");
    }

    #[test]
    fn a_long_question_is_cut() {
        let list = format!(
            r#"{{"sections":[{{"id":"waiting","threads":[{{"thread_id":"a","subject":"{}"}}]}}]}}"#,
            "x".repeat(5000)
        );
        assert_eq!(board(&list).unwrap().threads[0].title, "x".repeat(199) + "…");
    }

    #[test]
    fn sample_threads() {
        let now = from_unix(1_797_516_000.0);
        let (three, two) = (InboxBoard::sample(now, true), InboxBoard::sample(now, false));
        assert_eq!((three.number(), three.tone()), (3, Some(Tone::Holding)));
        assert_eq!((two.number(), two.tone()), (2, Some(Tone::Waiting)));
        assert_eq!(three.threads[2].detail(now), "sample-app · 3 hr · on Studio PC");
    }

    #[test]
    fn the_running_inboxs_port() {
        let record = br#"{"v":1,"pid":1,"port":64846,"url":"http://localhost:64846/","token":"secret"}"#;
        assert_eq!(port(record), Some(64846));
        for bad in [r#"{"port":0}"#, r#"{"port":70000}"#, r#"{"port":80.5}"#, r#"{"port":"64846"}"#, "{}", "not json"] {
            assert_eq!(port(bad.as_bytes()), None, "{bad}");
        }
    }

    #[test]
    fn offered_only_where_the_inbox_was_turned_on() {
        assert!(!turned_on(None, false), "never run here, no mark");
        assert!(turned_on(None, true), "an Inbox ran here");
        assert!(!turned_on(Some(br#"{"on":false,"by":"settings"}"#), true), "turned off, though it ran");
        assert!(turned_on(Some(br#"{"on":true,"by":"update-existing"}"#), false));
        assert!(turned_on(Some(b"not json"), false), "an unreadable mark counts as on, as Plannotator reads it");
    }

    #[test]
    fn events_that_can_move_a_thread_and_only_those() {
        for event in ["hello", "record", "machine", "machines", "snoozes"] {
            assert!(refreshes(event), "{event}");
        }
        for event in ["status", "outbox", "deliveries", "heartbeat", "reach", "", "Record"] {
            assert!(!refreshes(event), "{event}");
        }
    }

    #[test]
    fn a_thread_id_is_never_an_option() {
        assert!(is_thread_id("msg_01MA210M2EB6SWRDRJWQMRZBKF") && is_thread_id("thr-1"));
        for id in ["", "--open", "-x", "a b", "a;b", "a&b", "ä", &"a".repeat(129)] {
            assert!(!is_thread_id(id), "{id}");
        }
    }
}
