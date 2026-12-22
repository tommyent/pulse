//! The pop-up beside the agents ring: whoever needs you, from the moment they do until they no longer do or the pop-up is
//! closed for them. Ported from `AgentPopup` in `Sources/Pulse/Agents.swift`.
//!
//! Everything it keeps for a wait (closed, read out, what a Codex agent asks, a line already worked out) is for that
//! exact wait (`Wait`), and goes with it.

use super::rex::{is_newline, plain};
use super::{Agent, AgentBoard, App, Kind, Row, RowState, Wait};
use crate::time::secs_between;
use std::collections::HashMap;
use std::time::SystemTime;

/// What a Codex read is for: the wait, and the start it was read against, which is what vouched for the process. A read
/// for another start answers nothing about this one: it's dropped, and the wait is read again.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ReadFor {
    wait: Wait,
    since: Option<SystemTime>,
    known: bool,
}

impl ReadFor {
    fn of(agent: &Agent) -> ReadFor {
        ReadFor { wait: agent.wait(), since: agent.since, known: agent.since_known }
    }
}

#[derive(Clone, Debug)]
struct Tries {
    read: ReadFor,
    count: u32,
    last: SystemTime,
}

#[derive(Clone, Debug, Default)]
pub struct AgentPopup {
    /// By block: the wait or failure it was closed for.
    closed: HashMap<String, Wait>,
    /// The same, for the ones already announced.
    announced: HashMap<String, Wait>,
    /// What a waiting Codex agent asks, as its line.
    asks: HashMap<String, (ReadFor, String)>,
    /// Its session file read for this wait.
    tries: HashMap<String, Tries>,
    /// A Rex line already made into the row's line: (the line Rex sent, the row's).
    worked: HashMap<String, (String, String)>,
}

/// Rows shown; past them, "N more need you".
pub const MOST: usize = 3;
/// Characters in a row's second line.
pub const LONGEST: usize = 200;
/// Characters of a first line looked at; a longer one is cut there, then shortened.
pub const READABLE: usize = 2000;

/// The line for those past the rows shown. The centre alert's too.
pub fn more(count: usize) -> String {
    if count == 1 { "1 more needs you".to_owned() } else { format!("{count} more need you") }
}

impl AgentPopup {
    /// The rows to list, in the card's order. What was kept for waits that have ended goes. `held`: a quiet rule other
    /// than a call holds, so nobody is listed.
    pub fn rows(&mut self, board: &AgentBoard, held: bool) -> Vec<Row> {
        let needing: Vec<&Row> = board.rows.iter().filter(|r| r.needs_you()).collect();
        let current: HashMap<&str, ReadFor> =
            needing.iter().rev().map(|r| (r.agent.id.as_str(), ReadFor::of(&r.agent))).collect();
        let same_wait = |id: &String, wait: &mut Wait| current.get(id.as_str()).is_some_and(|c| c.wait == *wait);
        self.closed.retain(same_wait);
        self.announced.retain(same_wait);
        self.asks.retain(|id, (read, _)| current.get(id.as_str()) == Some(read));
        self.tries.retain(|id, tries| current.get(id.as_str()) == Some(&tries.read));
        self.worked.retain(|id, _| current.contains_key(id.as_str()));
        if held {
            return Vec::new();
        }
        needing.into_iter().filter(|r| self.closed.get(&r.agent.id) != Some(&r.agent.wait())).cloned().collect()
    }

    /// The × closes it for everyone it lists; a click on a row, for that agent's wait.
    pub fn close<'a>(&mut self, agents: impl IntoIterator<Item = &'a Agent>) {
        self.closed.extend(agents.into_iter().map(|a| (a.id.clone(), a.wait())));
    }

    /// The rows not announced for this wait yet; from now they count as announced.
    pub fn unannounced(&mut self, rows: &[Row]) -> Vec<Row> {
        let new: Vec<Row> =
            rows.iter().filter(|r| self.announced.get(&r.agent.id) != Some(&r.agent.wait())).cloned().collect();
        self.announced.extend(new.iter().map(|r| (r.agent.id.clone(), r.agent.wait())));
        new
    }

    /// The Codex agents whose session file to read now for their question (`context::codex_asks`): in the rows the
    /// pop-up shows, on this PC, waiting on a question, with nothing found yet for this wait. An approval is never read.
    /// Codex may write the question a moment after Rex hears of the wait, so a wait gets three reads, 2 s apart at
    /// least. None while the pop-up isn't `visible` (a card hides it): those reads wait, uncounted, until it shows.
    pub fn codex_reads(&mut self, shown: &[Row], visible: bool, now: SystemTime) -> Vec<Agent> {
        if !visible {
            return Vec::new();
        }
        let mut wanted = Vec::new();
        for agent in shown.iter().take(MOST).map(|r| &r.agent) {
            // only with a start that can vouch for the process (`context::process`): none is spent before
            let can_ask = agent.app == App::Codex
                && agent.blocked
                && agent.kind == Some(Kind::Question)
                && agent.since_known
                && agent.host.is_empty()
                && agent.pid.is_some()
                && agent.since.is_some()
                && !self.asks.contains_key(&agent.id);
            if !can_ask {
                continue;
            }
            let read = ReadFor::of(agent);
            let before = match self.tries.get(&agent.id).filter(|t| t.read == read) {
                Some(tried) if tried.count >= 3 || secs_between(tried.last, now) < 2.0 => continue,
                Some(tried) => tried.count,
                None => 0,
            };
            self.tries.insert(agent.id.clone(), Tries { read, count: before + 1, last: now });
            wanted.push(agent.clone());
        }
        wanted
    }

    /// A read's result, kept as its row's line only, and only while the agent is still in that very wait with the start
    /// it was read against.
    pub fn found(&mut self, text: Option<&str>, agent: &Agent, board: &AgentBoard) {
        let read = ReadFor::of(agent);
        let still = |r: &Row| r.agent.id == agent.id && r.state == RowState::Waiting && ReadFor::of(&r.agent) == read;
        let Some(text) = text.filter(|_| board.rows.iter().any(still)) else { return };
        let line = line(text);
        if !line.is_empty() {
            self.asks.insert(agent.id.clone(), (read, line));
        }
    }

    /// The second line of each row shown, by block: Claude Code's and Grok's own line through Rex, and for a Codex agent
    /// only the question its session file on this PC holds, whatever Rex carries; none for a Codex approval, a Codex
    /// agent on another PC, or Antigravity.
    pub fn lines(&mut self, rows: &[Row]) -> HashMap<String, String> {
        let mut out = HashMap::new();
        for agent in rows.iter().take(MOST).map(|r| &r.agent) {
            let text = match agent.app {
                App::Claude | App::Grok => match self.worked.get(&agent.id) {
                    Some((msg, done)) if *msg == agent.msg => done.clone(),
                    _ => {
                        let done = line(&agent.msg);
                        self.worked.insert(agent.id.clone(), (agent.msg.clone(), done.clone()));
                        done
                    }
                },
                App::Codex if agent.host.is_empty() && agent.kind == Some(Kind::Question) => self
                    .asks
                    .get(&agent.id)
                    .filter(|(read, _)| *read == ReadFor::of(agent))
                    .map_or_else(String::new, |(_, line)| line.clone()),
                App::Codex | App::Antigravity => String::new(),
            };
            if !text.is_empty() {
                out.entry(agent.id.clone()).or_insert(text);
            }
        }
        out
    }
}

/// What an agent waits on, as one line: what it sent, as it is, only formatted: its first line (empty when the text
/// starts with a line break: the rest is notes), without invisible formatting (`plain`) or runs of space, without
/// Claude Code's lead-in ("approve ", "answer: ") that the state already says, and at most `LONGEST` characters, a
/// longer one ending in "…". Pulse hides nothing in it.
pub fn line(text: &str) -> String {
    let mut first = text.chars().take_while(|c| !is_newline(*c));
    let head: String = first.by_ref().take(READABLE).collect();
    let more = first.next().is_some();
    let words = words(&head);
    let mut line = words.as_str();
    for lead in ["approve ", "answer: "] {
        line = line.strip_prefix(lead).unwrap_or(line);
    }
    cut(line, more)
}

/// All of an agent's text on one line, cut as `line` cuts it: the Inbox card's words.
pub fn one_line(text: &str) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(READABLE).collect();
    cut(&words(&head), chars.next().is_some())
}

fn words(text: &str) -> String {
    plain(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `more`: there was text after `line` that was never read.
fn cut(line: &str, more: bool) -> String {
    if line.is_empty() || (!more && line.chars().count() <= LONGEST) {
        return line.to_owned();
    }
    line.chars().take(LONGEST - 1).chain(['…']).collect()
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::*;
    use super::super::rex;
    use super::*;
    use crate::time::add_secs;

    fn board(agents: &[Agent], now: f64) -> AgentBoard {
        AgentBoard::new(agents, &HashMap::new(), at(now))
    }

    fn everyone() -> Vec<Agent> {
        vec![
            working("w", App::Codex),
            waiting("q", App::Codex, 19.0, Some(Kind::Question)),
            finished("f", App::Claude, 18.0),
            waiting("a", App::Claude, 12.0, Some(Kind::Permission)),
            failed("x", 15.0),
            idle("i", App::Grok, Some(1.0)),
        ]
    }

    fn agents(rows: &[Row]) -> Vec<Agent> {
        rows.iter().map(|r| r.agent.clone()).collect()
    }

    #[test]
    fn it_lists_who_needs_you_until_closed_for_that_wait() {
        let (mut p, b) = (AgentPopup::default(), board(&everyone(), 20.0));
        assert_eq!(ids(&p.rows(&b, false)), ["a", "q", "x"]);
        assert!(p.rows(&b, true).is_empty(), "held");
        assert_eq!(ids(&p.rows(&b, false)), ["a", "q", "x"]);
        p.close([&b.rows[0].agent]);
        let left = p.rows(&b, false);
        assert_eq!(ids(&left), ["q", "x"]);
        p.close(&agents(&left));
        assert!(p.rows(&b, false).is_empty());
        // a new wait opens it again: a new agent, or the same one waiting anew
        let mut again = everyone();
        again[3] = waiting("a", App::Claude, 19.5, Some(Kind::Permission));
        again.push(waiting("n", App::Grok, 19.8, Some(Kind::Auth)));
        assert_eq!(ids(&p.rows(&board(&again, 20.0), false)), ["a", "n"]);
        assert_eq!([more(1), more(3)], ["1 more needs you", "3 more need you"]);
    }

    #[test]
    fn a_closed_wait_is_forgotten_once_it_ends() {
        let (mut p, b) = (AgentPopup::default(), board(&everyone(), 20.0));
        p.close([&everyone()[1]]);
        assert_eq!(ids(&p.rows(&b, false)), ["a", "x"]);
        let without_q: Vec<Agent> = everyone().into_iter().filter(|a| a.id != "q").collect();
        p.rows(&board(&without_q, 20.0), false);
        assert_eq!(ids(&p.rows(&b, false)), ["a", "q", "x"]);
        let cleared = HashMap::from([("x".to_owned(), failed("x", 15.0).wait())]);
        let b = AgentBoard::new(&everyone(), &cleared, at(20.0));
        assert_eq!(ids(&AgentPopup::default().rows(&b, false)), ["a", "q"], "a cleared failure isn't listed");
    }

    #[test]
    fn each_wait_is_announced_once() {
        let (mut p, b) = (AgentPopup::default(), board(&everyone(), 20.0));
        let rows = p.rows(&b, false);
        assert_eq!(ids(&p.unannounced(&rows)), ["a", "q", "x"]);
        assert!(p.unannounced(&rows).is_empty());
        let ended: Vec<Agent> = everyone().into_iter().filter(|a| a.id != "q" && a.id != "a").collect();
        p.rows(&board(&ended, 20.0), false);
        let back = p.rows(&b, false);
        assert_eq!(ids(&p.unannounced(&back)), ["a", "q"], "both waits ended: announced again");
        // a hold over the same waits: a close kept, nothing announced again
        p.close([&back[0].agent]);
        assert!(p.rows(&b, true).is_empty());
        let after = p.rows(&b, false);
        assert_eq!(ids(&after), ["q", "x"]);
        assert!(p.unannounced(&after).is_empty());
    }

    #[test]
    fn a_line_is_what_was_sent_only_formatted() {
        for (text, shown) in [
            ("approve Bash: npm test -- --watch=false", "Bash: npm test -- --watch=false"),
            ("answer: Which colour? (Teal · Amber · Plum)", "Which colour? (Teal · Amber · Plum)"),
            ("Approve the plan", "Approve the plan"),
            ("  first   line \t here\nsecond line", "first line here"),
            ("a\u{202E}b\u{200B}c", "abc"),
            ("", ""),
            ("\n\n", ""),
            ("\nFixture note", ""),
            ("\r\nFixture note", ""),
            ("  \nFixture note", ""),
            ("First\r\nSecond", "First"),
            ("First\rSecond", "First"),
            ("approve Bash: curl -H 'Authorization: [REDACTED]' x", "Bash: curl -H 'Authorization: [REDACTED]' x"),
            ("export API_TOKEN=\"[REDACTED]\" && run", "export API_TOKEN=\"[REDACTED]\" && run"),
            ("deploy --env staging token=fixture-value-1234 now", "deploy --env staging token=fixture-value-1234 now"),
            ("Sign in to Grok to continue", "Sign in to Grok to continue"),
            ("Trust this folder?", "Trust this folder?"),
            ("Bash: npm run build -- --clean", "Bash: npm run build -- --clean"),
        ] {
            assert_eq!(line(text), shown, "{text:?}");
        }
    }

    #[test]
    fn a_long_line_is_cut_to_two_hundred_characters() {
        assert_eq!(line(&"y".repeat(LONGEST)), "y".repeat(LONGEST));
        for count in [LONGEST + 1, 500, READABLE, READABLE + 1, 50_000] {
            assert_eq!(line(&"x".repeat(count)), "x".repeat(LONGEST - 1) + "…", "{count}");
        }
        assert_eq!(line(&(" ".repeat(READABLE - 2) + "abc")), "ab…", "cut while thinning down still says so");
        assert_eq!(line(&" ".repeat(READABLE + 5)), "");
        assert_eq!(line(&("Short first line\n".to_owned() + &"y".repeat(50_000))), "Short first line");
    }

    fn event(block: &str, record: &str) -> Agent {
        let line = format!(
            r#"{{"type":"session_event","payload":{{"session_id":"session:s1","event":{{"type":"block_event","payload":{{"block_id":"{block}","name":"program_status_changed","payload":{{"id":"","record":{record}}}}}}}}}}}"#
        );
        rex::update(&line, at(20.0)).unwrap().1.unwrap()
    }

    fn map(lines: &[(&str, &str)]) -> HashMap<String, String> {
        lines.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn from_rexs_record_to_the_pop_ups_lines() {
        let grok = event(
            "g",
            r#"{"app":"grok","state":"blocked","kind":"question","msg":"Select a colour\nLocal fixture notes\tmore","updated_at":"2026-05-09T06:00:00Z"}"#,
        );
        assert_eq!(grok.msg, "Select a colour\nLocal fixture notes more");
        let blank = event("k", r#"{"app":"grok","state":"blocked","kind":"question","msg":"\r\nFixture note"}"#);
        let mut p = AgentPopup::default();
        let rows = p.rows(&board(&[blank], 20.0), false);
        assert!(p.lines(&rows).is_empty(), "the notes under a blank first line are never promoted");

        let claude = event(
            "c",
            r#"{"app":"claude-code","state":"blocked","kind":"permission","msg":"approve Bash: npm run build","updated_at":"2026-05-09T06:01:00Z"}"#,
        );
        let codex = event(
            "x",
            r#"{"app":"codex","state":"blocked","kind":"question","msg":"Rex's words for Codex","updated_at":"2026-05-09T06:02:00Z","owner":{"pid":41}}"#,
        );
        let remote = on(
            "studio",
            event(
                "r",
                r#"{"app":"codex","state":"blocked","kind":"question","msg":"Rex's words on another PC","updated_at":"2026-05-09T06:03:00Z","owner":{"pid":77}}"#,
            ),
        );
        let gravity = event(
            "a",
            r#"{"app":"antigravity","state":"blocked","msg":"Antigravity's words","updated_at":"2026-05-09T06:04:00Z"}"#,
        );
        let mut p = AgentPopup::default();
        let b = board(&[grok, claude, codex.clone(), remote, gravity], 20.0);
        let mut rows = p.rows(&b, false);
        assert_eq!(ids(&rows), ["g", "c", "x", "r", "a"]);
        assert_eq!(p.lines(&rows), map(&[("g", "Select a colour"), ("c", "Bash: npm run build")]));
        assert_eq!(p.codex_reads(&rows, true, at(20.0)), std::slice::from_ref(&codex), "nor rows past the third");
        p.found(Some("Which build should run?"), &codex, &b);
        let all = [("g", "Select a colour"), ("c", "Bash: npm run build"), ("x", "Which build should run?")];
        assert_eq!(p.lines(&rows), map(&all));
        rows.reverse();
        assert_eq!(p.lines(&rows), map(&all[2..]), "lines only for the three rows shown");
    }

    #[test]
    fn a_codex_approval_is_never_read_and_has_no_line() {
        let approval = event(
            "y",
            r#"{"app":"codex","state":"blocked","kind":"permission","msg":"Rex's words for an approval","owner":{"pid":43}}"#,
        );
        let (mut p, b) = (AgentPopup::default(), board(std::slice::from_ref(&approval), 20.0));
        let rows = p.rows(&b, false);
        assert_eq!(rows[0].short_state(at(20.0)), "Approval · just now");
        assert!(p.codex_reads(&rows, true, at(20.0)).is_empty());
        p.found(Some("A reason read anyway"), &approval, &b);
        assert!(p.lines(&rows).is_empty());
    }

    fn asking(pid: u32, since: f64) -> Agent {
        Agent { pid: Some(pid), ..waiting("b", App::Codex, since, Some(Kind::Question)) }
    }

    #[test]
    fn three_reads_for_a_wait_two_seconds_apart_and_none_behind_a_card() {
        let b = board(&[asking(41, 1.0)], 20.0);
        let mut p = AgentPopup::default();
        let rows = p.rows(&b, false);
        let mut reads = |visible, secs: f64| p.codex_reads(&rows, visible, add_secs(at(20.0), secs)).len();
        assert_eq!([reads(false, 0.0), reads(false, 10.0)], [0, 0], "uncounted while a card hides it");
        assert_eq!([reads(true, 20.0), reads(true, 21.0)], [1, 0], "2 s apart");
        assert_eq!([reads(true, 22.0), reads(true, 24.0), reads(true, 80.0)], [1, 1, 0], "three in all");
    }

    #[test]
    fn a_pane_that_changed_hands_keeps_nothing_of_the_old_wait() {
        let (first, next) = (asking(41, 1.0), asking(42, 2.0));
        let before = board(std::slice::from_ref(&first), 20.0);
        let after = board(&[next.clone().keeping_wait(Some(&first))], 20.0);
        let mut r = AgentPopup::default();
        let rows = r.rows(&before, false);
        r.unannounced(&rows);
        assert_eq!(r.codex_reads(&rows, true, at(20.0)).len(), 1);
        r.found(Some("Old owner's question?"), &first, &before);
        r.close([&first]);
        let taken = r.rows(&after, false);
        assert_eq!(ids(&taken), ["b"], "closed for the old wait only");
        assert!(r.lines(&taken).is_empty());
        assert_eq!(ids(&r.unannounced(&taken)), ["b"]);
        assert_eq!(r.codex_reads(&taken, true, at(20.0))[0].pid, Some(42), "read afresh");

        // a read that finishes after the pane changed hands, or after the reading stopped, is dropped
        let mut s = AgentPopup::default();
        s.rows(&before, false);
        let changed = s.rows(&after, false);
        s.found(Some("Old owner's question?"), &first, &after);
        s.found(Some("Too late"), &next, &AgentBoard::default());
        assert!(s.lines(&changed).is_empty());
        // only the short line is kept, never the question as read
        s.found(Some(&format!("Which {}", "z".repeat(1000))), &next, &after);
        assert_eq!(s.lines(&changed)["b"].chars().count(), LONGEST);
        assert!(!format!("{s:?}").contains(&"z".repeat(300)));
    }
}
