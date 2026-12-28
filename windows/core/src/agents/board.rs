//! What the agents ring and its card show at a moment, and the card under the keyboard. Ported from `AgentBoard` and
//! `AgentCardSelection` in `Sources/Pulse/Agents.swift`.

use super::{Agent, App, CELEBRATION_SECS, Kind, Wait, age, elapsed};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::time::SystemTime;

/// In the card's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RowState {
    Waiting,
    Failed,
    Finished,
    Working,
    Idle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Quiet,
    Waiting,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub agent: Agent,
    pub state: RowState,
}

impl Row {
    pub fn needs_you(&self) -> bool {
        matches!(self.state, RowState::Waiting | RowState::Failed)
    }

    /// The folder it works in, to follow its name; "" when that is its name.
    pub fn folder(&self) -> &str {
        if self.agent.folder == self.agent.label { "" } else { &self.agent.folder }
    }

    /// The state's age: `None` when its start isn't known, "just now" under a minute.
    fn time(&self, now: SystemTime) -> Option<String> {
        let since = self.agent.since.filter(|_| self.agent.since_known)?;
        let seconds = elapsed(Some(since), now);
        Some(if seconds < 60.0 { "just now".to_owned() } else { age(seconds) })
    }

    /// "Asks permission · 12 min", "Failed · 9 min ago", "Finished · just now", "Working", "Idle · 2 days 3 hr".
    pub fn state_text(&self, now: SystemTime) -> String {
        let ago = |what: &str| match self.time(now) {
            None => what.to_owned(),
            Some(t) if t == "just now" => format!("{what} · {t}"),
            Some(t) => format!("{what} · {t} ago"),
        };
        match self.state {
            RowState::Idle => match self.time(now) {
                Some(t) if t != "just now" => format!("Idle · {t}"),
                _ => "Idle".to_owned(),
            },
            RowState::Waiting => self.waiting_text(
                match self.agent.kind {
                    Some(Kind::Permission) => "Asks permission",
                    Some(Kind::Question) => "Asks a question",
                    Some(Kind::Auth) => "Asks you to sign in",
                    None => "Waiting for you",
                },
                now,
            ),
            RowState::Failed => ago("Failed"),
            RowState::Finished => ago("Finished"),
            RowState::Working => "Working".to_owned(),
        }
    }

    /// The pop-up's state, in short words so a pane on another PC keeps its name: "Approval · 3 min"; a failure as the
    /// card says it.
    pub fn short_state(&self, now: SystemTime) -> String {
        if self.state != RowState::Waiting {
            return self.state_text(now);
        }
        self.waiting_text(
            match self.agent.kind {
                Some(Kind::Permission) => "Approval",
                Some(Kind::Question) => "Question",
                Some(Kind::Auth) => "Sign-in",
                None => "Waiting",
            },
            now,
        )
    }

    fn waiting_text(&self, what: &str, now: SystemTime) -> String {
        self.time(now).map_or(what.to_owned(), |t| format!("{what} · {t}"))
    }
}

/// The agents in the card's order. The active ones (waiting, failed, just finished, working) set the ring's colour,
/// number and tick; idle ones, and finished ones past their 15 minutes, are in the ring only as grey bubbles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentBoard {
    pub rows: Vec<Row>,
}

/// The ring's bubbles: the apps drawn, how many of the first are in colour, and how many agents aren't drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Bubbles {
    pub apps: Vec<App>,
    pub colour: usize,
    pub more: usize,
}

impl AgentBoard {
    /// `dismissed`: the failures whose × was clicked, by block, each as that failure. One that fails again shows again.
    pub fn new(agents: &[Agent], dismissed: &HashMap<String, Wait>, now: SystemTime) -> AgentBoard {
        let state = |a: &Agent| {
            if a.blocked {
                Some(RowState::Waiting)
            } else if a.failed {
                (dismissed.get(&a.id) != Some(&a.wait())).then_some(RowState::Failed)
            } else if a.done && elapsed(a.since, now) < CELEBRATION_SECS {
                Some(RowState::Finished)
            } else {
                Some(if a.idle { RowState::Idle } else { RowState::Working })
            }
        };
        let mut rows: Vec<Row> =
            agents.iter().filter_map(|a| state(a).map(|state| Row { agent: a.clone(), state })).collect();
        rows.sort_by(|a, b| {
            let (x, y) = (a.agent.since, b.agent.since);
            let by_time = match a.state {
                // the longest wait on top, the longest idle first; one whose time isn't known last
                RowState::Waiting | RowState::Idle => (x.is_none(), x).cmp(&(y.is_none(), y)),
                // the latest failure and the latest finish first
                RowState::Failed | RowState::Finished => y.cmp(&x),
                RowState::Working => Ordering::Equal,
            };
            a.state.cmp(&b.state).then(by_time).then_with(|| a.agent.id.cmp(&b.agent.id))
        });
        AgentBoard { rows }
    }

    pub fn count(&self, state: RowState) -> usize {
        self.rows.iter().filter(|r| r.state == state).count()
    }

    /// The rows without the idle ones: whose bubbles are in colour.
    pub fn active(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(|r| r.state != RowState::Idle)
    }

    /// Waiting or failed.
    pub fn needs_you(&self) -> usize {
        self.needing().len()
    }

    pub fn needing(&self) -> Vec<Agent> {
        self.rows.iter().filter(|r| r.needs_you()).map(|r| r.agent.clone()).collect()
    }

    /// The number under the ring: how many are working, until one needs you; then how many need you.
    pub fn number(&self) -> usize {
        match self.needs_you() {
            0 => self.count(RowState::Working),
            n => n,
        }
    }

    /// Red when any agent has failed, orange when one waits.
    pub fn tone(&self) -> Tone {
        if self.count(RowState::Failed) > 0 {
            Tone::Failed
        } else if self.count(RowState::Waiting) > 0 {
            Tone::Waiting
        } else {
            Tone::Quiet
        }
    }

    pub fn just_finished(&self) -> bool {
        self.count(RowState::Finished) > 0
    }

    /// Up to four agents' apps in the card's order, the active ones first and in colour, the idle ones grey. With more
    /// than four agents, three and how many more.
    pub fn bubbles(&self) -> Bubbles {
        let total = self.rows.len();
        let shown = if total > 4 { 3 } else { total };
        Bubbles {
            apps: self.rows[..shown].iter().map(|r| r.agent.app).collect(),
            colour: shown.min(self.active().count()),
            more: total - shown,
        }
    }

    /// The card's header: "3 need you · 2 working"; only finished agents, "2 finished"; only idle ones, "4 idle".
    pub fn summary(&self) -> String {
        let (need, working) = (self.needs_you(), self.count(RowState::Working));
        let (finished, idle) = (self.count(RowState::Finished), self.count(RowState::Idle));
        let mut parts = Vec::new();
        match need {
            0 => {}
            1 => parts.push("1 needs you".to_owned()),
            n => parts.push(format!("{n} need you")),
        }
        if working > 0 {
            parts.push(format!("{working} working"));
        }
        if parts.is_empty() && finished > 0 {
            parts.push(format!("{finished} finished"));
        }
        if parts.is_empty() && idle > 0 {
            parts.push(format!("{idle} idle"));
        }
        parts.join(" · ")
    }

    /// The card's sections when agents are on more than one PC: this one's first, then each host's by its Rex label, each
    /// with its own rows and counts. Empty with one PC, whose card has no headers.
    pub fn hosts(&self) -> Vec<(String, AgentBoard)> {
        let hosts: BTreeSet<&str> = self.rows.iter().map(|r| r.agent.host.as_str()).collect();
        if hosts.len() < 2 {
            return Vec::new();
        }
        let of = |host: &str| self.rows.iter().filter(|r| r.agent.host == host).cloned().collect();
        hosts.into_iter().map(|host| (host.to_owned(), AgentBoard { rows: of(host) })).collect()
    }

    /// The rows as the card lists them, by PC when it has sections. The keyboard goes through them in this order.
    pub fn card_rows(&self) -> Vec<Row> {
        let hosts = self.hosts();
        if hosts.is_empty() {
            return self.rows.clone();
        }
        hosts.into_iter().flat_map(|(_, board)| board.rows).collect()
    }

    /// The ring in words, for its accessibility name.
    pub fn spoken(&self) -> String {
        let parts: Vec<String> = [
            (RowState::Waiting, "waiting for you"),
            (RowState::Failed, "failed"),
            (RowState::Finished, "just finished"),
            (RowState::Working, "working"),
        ]
        .into_iter()
        .filter_map(|(state, words)| Some(self.count(state)).filter(|n| *n > 0).map(|n| format!("{n} {words}")))
        .collect();
        let active = if parts.is_empty() { "No active agents".to_owned() } else { parts.join(", ") };
        match self.count(RowState::Idle) {
            0 => active,
            idle => format!("{active}, {idle} idle"),
        }
    }

    /// The tick on the minimized rail: 4 points for each agent that needs you, up to the rings' longest; none at 0.
    pub fn tick(&self) -> f32 {
        tick(self.needs_you())
    }
}

/// The agents and Inbox rings' tick for `count` things that need you.
pub fn tick(count: usize) -> f32 {
    if count == 0 { 0.0 } else { (4.0 + 4.0 * count as f32).min(20.0) }
}

/// Where `count` bubbles sit in the ring: their diameter and their centres from the ring's centre, as shares of the
/// ring's size. One is a disc in the middle, so a lone agent doesn't pass for its app's usage ring. All stay inside the
/// ring's inner edge, 0.44 from the centre.
pub fn bubble_places(count: usize) -> (f32, &'static [(f32, f32)]) {
    match count {
        0 | 1 => (0.56, &[(0.0, 0.0)]),
        2 => (0.46, &[(-0.17, -0.05), (0.17, 0.05)]),
        3 => (0.42, &[(-0.17, -0.11), (0.17, -0.09), (0.0, 0.19)]),
        _ => (0.37, &[(-0.18, -0.151), (0.151, -0.18), (-0.151, 0.18), (0.18, 0.151)]),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKey {
    Up,
    Down,
    Enter,
    Escape,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CardOutcome {
    Select,
    Show(Box<Agent>),
    Close,
}

/// The agents card under the keyboard, once its shortcut has opened it. The selection is an agent, not a place in the
/// list, because the rows move as the agents' states change.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CardSelection {
    id: Option<String>,
}

impl CardSelection {
    /// The row a key chose, while it's in the card; else the board's first, who needs you most, whichever PC it's on.
    pub fn row<'a>(&self, board: &'a AgentBoard) -> Option<&'a Row> {
        let chosen = self.id.as_ref().and_then(|id| board.rows.iter().find(|r| r.agent.id == *id));
        chosen.or(board.rows.first())
    }

    /// ↑ and ↓ move through the rows in the card's order and stop at its ends. Enter shows the selected agent's pane, as
    /// a click on its row does. Escape closes the card. `None`: nothing to do.
    pub fn press(&mut self, key: CardKey, board: &AgentBoard) -> Option<CardOutcome> {
        match key {
            CardKey::Escape => Some(CardOutcome::Close),
            CardKey::Enter => self.row(board).map(|r| CardOutcome::Show(Box::new(r.agent.clone()))),
            CardKey::Up | CardKey::Down => {
                let rows = board.card_rows();
                let current = &self.row(board)?.agent.id;
                let at = rows.iter().position(|r| r.agent.id == *current)?;
                let next = if key == CardKey::Down { (at + 1).min(rows.len() - 1) } else { at.saturating_sub(1) };
                self.id = Some(rows[next].agent.id.clone());
                Some(CardOutcome::Select)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::*;
    use super::*;

    fn board(agents: &[Agent], now: f64) -> AgentBoard {
        AgentBoard::new(agents, &HashMap::new(), at(now))
    }

    fn one(agent: Agent, now: f64) -> Row {
        board(&[agent], now).rows.remove(0)
    }

    fn everyone() -> Vec<Agent> {
        vec![
            working("w2", App::Claude),
            finished("d1", App::Claude, 9.0),
            failed("f1", 11.0),
            waiting("b2", App::Codex, 16.0, Some(Kind::Question)),
            idle("idle", App::Codex, None),
            working("w1", App::Codex),
            waiting("b1", App::Claude, 8.0, Some(Kind::Permission)),
            finished("d2", App::Antigravity, 17.0),
            finished("stale", App::Claude, 0.0),
        ]
    }

    #[test]
    fn the_order_the_count_and_the_colour() {
        use RowState::*;
        let b = board(&everyone(), 20.0);
        assert_eq!(ids(&b.rows), ["b1", "b2", "f1", "d2", "d1", "w1", "w2", "stale", "idle"]);
        let states: Vec<RowState> = b.rows.iter().map(|r| r.state).collect();
        assert_eq!(states, [Waiting, Waiting, Failed, Finished, Finished, Working, Working, Idle, Idle]);
        assert_eq!(b.active().count(), 7);
        assert_eq!((b.needs_you(), b.number(), b.tone(), b.just_finished()), (3, 3, Tone::Failed, true));
        assert_eq!(b.needing().iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["b1", "b2", "f1"]);
        assert_eq!(b.summary(), "3 need you · 2 working");
        assert_eq!(b.spoken(), "2 waiting for you, 1 failed, 2 just finished, 2 working, 2 idle");
        assert_eq!(b.bubbles(), Bubbles { apps: vec![App::Claude, App::Codex, App::Grok], colour: 3, more: 6 });
        assert_eq!(b.tick(), 16.0);
    }

    #[test]
    fn a_name_that_is_the_folders_shows_once() {
        let folder = |label: &str| {
            let agent = Agent { label: label.into(), folder: "site".into(), ..working("a", App::Claude) };
            one(agent, 1.0).folder().to_owned()
        };
        assert_eq!([folder("fix-tests"), folder(""), folder("site")], ["site", "site", ""]);
    }

    #[test]
    fn a_rows_words() {
        let b = board(&everyone(), 20.0);
        let text: Vec<String> = b.rows.iter().map(|r| r.state_text(at(20.0))).collect();
        assert_eq!(text[0], "Asks permission · 12 min");
        assert_eq!(text[1], "Asks a question · 4 min");
        assert_eq!(text[2], "Failed · 9 min ago");
        assert_eq!(text[3], "Finished · 3 min ago");
        assert_eq!(text[5], "Working");
        let say = |agent: Agent, now: f64| one(agent, now).state_text(at(now));
        assert_eq!(say(waiting("x", App::Claude, 0.0, Some(Kind::Auth)), 125.0), "Asks you to sign in · 2 hr 5 min");
        assert_eq!(say(waiting("x", App::Claude, 0.0, None), 0.5), "Waiting for you · just now");
        assert_eq!(say(waiting("x", App::Claude, 0.0, None), 120.0), "Waiting for you · 2 hr");
        assert_eq!(say(failed("x", 0.0), 0.2), "Failed · just now");
        assert_eq!(say(waiting("x", App::Claude, 5.0, None), 0.0), "Waiting for you · just now", "a clock ahead");
        let rests = |now: f64| say(idle("x", App::Claude, Some(0.0)), now);
        assert_eq!([rests(0.5), rests(41.0), rests(120.0)], ["Idle", "Idle · 41 min", "Idle · 2 hr"]);
        assert_eq!([rests(134.0), rests(24.0 * 60.0)], ["Idle · 2 hr 14 min", "Idle · 1 day"]);
        assert_eq!(rests(28.0 * 60.0 + 5.0), "Idle · 1 day 4 hr");
        assert_eq!(rests(51.0 * 60.0 + 12.0), "Idle · 2 days 3 hr");
    }

    #[test]
    fn the_pop_ups_short_words() {
        let say = |agent: Agent| one(agent, 20.0).short_state(at(20.0));
        assert_eq!(say(waiting("a", App::Claude, 17.0, Some(Kind::Permission))), "Approval · 3 min");
        assert_eq!(say(waiting("a", App::Claude, 19.5, Some(Kind::Question))), "Question · just now");
        assert_eq!(say(waiting("a", App::Claude, 14.0, Some(Kind::Auth))), "Sign-in · 6 min");
        assert_eq!(say(waiting("a", App::Claude, 0.0, None)), "Waiting · 20 min");
        assert_eq!(say(waiting("a", App::Claude, -100.0, Some(Kind::Permission))), "Approval · 2 hr");
        assert_eq!(say(failed("x", 11.0)), "Failed · 9 min ago");
        let untimed = Agent { blocked: true, kind: Some(Kind::Question), ..Agent::new("a", App::Codex) };
        assert_eq!(say(untimed.clone()), "Question", "no time, no age");
        assert_eq!(one(untimed, 20.0).state_text(at(20.0)), "Asks a question");
    }

    #[test]
    fn a_cleared_failure_stays_away_until_it_fails_again() {
        let clear = |since: f64| HashMap::from([("f1".to_owned(), failed("f1", since).wait())]);
        let cleared = AgentBoard::new(&everyone(), &clear(11.0), at(20.0));
        assert_eq!((cleared.needs_you(), cleared.number(), cleared.tone()), (2, 2, Tone::Waiting));
        assert!(!ids(&cleared.rows).contains(&"f1"));
        let later = AgentBoard::new(&everyone(), &clear(10.0), at(20.0));
        assert_eq!(later.needs_you(), 3, "a later failure isn't the one cleared");
    }

    #[test]
    fn a_finish_shows_for_fifteen_minutes() {
        let done = [finished("d1", App::Claude, 9.0)];
        let shown = board(&done, 23.9);
        assert!(shown.just_finished() && shown.needs_you() == 0 && shown.tone() == Tone::Quiet);
        assert_eq!((shown.summary().as_str(), shown.number()), ("1 finished", 0));
        let unseen = board(&done, 24.0);
        assert_eq!(unseen.rows[0].state, RowState::Idle);
        assert!(!unseen.just_finished() && unseen.active().count() == 0 && unseen.number() == 0);
    }

    #[test]
    fn the_number_is_the_working_ones_until_one_needs_you() {
        let answered = board(&[working("b1", App::Claude), waiting("b2", App::Claude, 16.0, None)], 20.0);
        assert_eq!((answered.number(), answered.tone()), (1, Tone::Waiting));
        assert_eq!(answered.summary(), "1 needs you · 1 working");
        let quiet = board(&[working("w1", App::Codex), working("w2", App::Claude)], 20.0);
        assert_eq!((quiet.number(), quiet.tone(), quiet.tick()), (2, Tone::Quiet, 0.0));
        assert_eq!((quiet.summary().as_str(), quiet.spoken().as_str()), ("2 working", "2 working"));
        assert_eq!(quiet.bubbles(), Bubbles { apps: vec![App::Codex, App::Claude], colour: 2, more: 0 });
        let mut three: Vec<Agent> = ["w1", "w2", "w3"].map(|id| working(id, App::Codex)).into();
        three.extend([finished("d1", App::Claude, 19.0), idle("idle", App::Codex, None)]);
        assert_eq!(board(&three, 20.0).number(), 3);
        let none = AgentBoard::default();
        assert_eq!((none.number(), none.spoken().as_str()), (0, "No active agents"));
        assert_eq!(none, board(&[], 0.0));
    }

    #[test]
    fn idle_agents_are_grey_bubbles_and_nothing_more() {
        let resting = board(&[idle("idle", App::Codex, None), finished("stale", App::Claude, 0.0)], 20.0);
        assert_eq!(ids(&resting.rows), ["stale", "idle"]);
        assert_eq!(resting.bubbles(), Bubbles { apps: vec![App::Claude, App::Codex], colour: 0, more: 0 });
        assert_eq!((resting.number(), resting.tone(), resting.tick()), (0, Tone::Quiet, 0.0));
        assert_eq!((resting.summary().as_str(), resting.spoken().as_str()), ("2 idle", "No active agents, 2 idle"));
        let busy = board(&[working("w1", App::Codex), idle("i", App::Codex, None)], 20.0);
        assert_eq!((busy.summary().as_str(), busy.number()), ("1 working", 1));
        let idlers = [
            idle("m", App::Claude, Some(100.0)),
            idle("a-unknown", App::Claude, None),
            idle("z", App::Claude, Some(0.0)),
            finished("old-finish", App::Claude, 40.0),
            idle("y", App::Claude, Some(0.0)),
        ];
        let longest = board(&idlers, 200.0);
        assert_eq!(ids(&longest.rows), ["y", "z", "old-finish", "m", "a-unknown"], "the longest first, unknown last");
        assert_eq!(longest.rows[2].state_text(at(200.0)), "Idle · 2 hr 40 min");
        assert_eq!(longest.rows[4].state_text(at(200.0)), "Idle");
    }

    #[test]
    fn a_bubble_for_every_agent_in_every_mix() {
        for total in 0..=7 {
            for busy in 0..=total {
                let agents: Vec<Agent> = (0..total)
                    .rev()
                    .map(|i| {
                        if i < busy {
                            working(&format!("w{i}"), App::Claude)
                        } else {
                            idle(&format!("i{i}"), App::Claude, Some(0.0))
                        }
                    })
                    .collect();
                let (b, drawn) = (board(&agents, 20.0).bubbles(), if total > 4 { 3 } else { total });
                assert_eq!((b.apps.len(), b.more, b.colour), (drawn, total - drawn, busy.min(drawn)), "{busy}/{total}");
            }
        }
        let mixed = [
            idle("idle", App::Codex, None),
            working("w", App::Claude),
            waiting("b", App::Grok, 16.0, None),
            finished("d", App::Antigravity, 17.0),
            idle("r", App::Claude, Some(0.0)),
        ];
        let expected = Bubbles { apps: vec![App::Grok, App::Antigravity, App::Claude], colour: 3, more: 2 };
        assert_eq!(board(&mixed, 20.0).bubbles(), expected);
        let nine: Vec<Agent> = (0..9).map(|i| waiting(&format!("a{i}"), App::Claude, 0.0, None)).collect();
        assert_eq!((board(&nine[..1], 1.0).tick(), board(&nine, 1.0).tick()), (8.0, 20.0));
    }

    #[test]
    fn bubbles_stay_inside_the_ring_and_none_hides_another() {
        assert_eq!(bubble_places(1).1, [(0.0, 0.0)]);
        assert!(bubble_places(1).0 > bubble_places(2).0 && bubble_places(1).0 * 0.66 >= 0.36);
        for count in 1..=4 {
            let (diameter, centres) = bubble_places(count);
            assert_eq!(centres.len(), count);
            for (i, a) in centres.iter().enumerate() {
                assert!(a.0.hypot(a.1) + diameter / 2.0 <= 0.44, "{count}");
                for b in &centres[i + 1..] {
                    assert!((a.0 - b.0).hypot(a.1 - b.1) > diameter * 0.7, "{count}");
                }
            }
        }
    }

    fn two_pcs() -> AgentBoard {
        board(
            &[
                working("here-w", App::Codex),
                idle("here-idle", App::Codex, Some(0.0)),
                on("studio", waiting("studio-b", App::Claude, 16.0, None)),
                on("studio", working("studio-w", App::Claude)),
                on("annex", finished("annex-d", App::Antigravity, 17.0)),
                waiting("here-b", App::Grok, 18.0, None),
            ],
            20.0,
        )
    }

    #[test]
    fn the_card_groups_by_pc_and_the_ring_does_not() {
        let b = two_pcs();
        assert_eq!(ids(&b.rows), ["studio-b", "here-b", "annex-d", "here-w", "studio-w", "here-idle"]);
        let hosts = b.hosts();
        assert_eq!(hosts.iter().map(|h| h.0.as_str()).collect::<Vec<_>>(), ["", "annex", "studio"]);
        let counts: Vec<String> = hosts.iter().map(|h| h.1.summary()).collect();
        assert_eq!(counts, ["1 needs you · 1 working", "1 finished", "1 needs you · 1 working"]);
        assert_eq!(ids(&b.card_rows()), ["here-b", "here-w", "here-idle", "annex-d", "studio-b", "studio-w"]);
        assert_eq!((b.number(), b.summary().as_str(), b.bubbles().more), (2, "2 need you · 2 working", 3));
        let one_host = [on("studio", working("a", App::Codex)), on("studio", waiting("b", App::Claude, 10.0, None))];
        let single = board(&one_host, 20.0);
        assert!(single.hosts().is_empty());
        assert_eq!(ids(&single.card_rows()), ["b", "a"]);
        assert!(AgentBoard::default().hosts().is_empty() && AgentBoard::default().card_rows().is_empty());
        let long = "a-very-long-host-label-".repeat(4);
        let far = board(&[working("a", App::Codex), on(&long, working("b", App::Codex))], 20.0);
        assert_eq!(far.hosts()[1].0, long);
    }

    fn walk(keys: &mut CardSelection, key: CardKey, times: usize, board: &AgentBoard) -> Vec<String> {
        (0..times)
            .map(|_| {
                assert_eq!(keys.press(key, board), Some(CardOutcome::Select));
                keys.row(board).unwrap().agent.id.clone()
            })
            .collect()
    }

    fn shows(agent: &Agent) -> Option<CardOutcome> {
        Some(CardOutcome::Show(Box::new(agent.clone())))
    }

    #[test]
    fn the_keyboard_starts_on_the_longest_wait_whichever_pc_it_is_on() {
        let b = two_pcs();
        let mut keys = CardSelection::default();
        assert_eq!(keys.press(CardKey::Enter, &b), shows(&b.rows[0].agent));
        assert_eq!(walk(&mut keys, CardKey::Down, 2, &b), ["studio-w", "studio-w"]);
        let up = ["studio-b", "annex-d", "here-idle", "here-w", "here-b", "here-b"];
        assert_eq!(walk(&mut keys, CardKey::Up, 6, &b), up);
    }

    #[test]
    fn the_selection_is_the_agent_not_its_place() {
        let rests = idle("i", App::Codex, Some(0.0));
        let done = finished("d", App::Claude, 17.0);
        let asks = waiting("b", App::Claude, 16.0, None);
        let b = board(&[working("w", App::Codex), rests.clone(), asks.clone(), done.clone()], 20.0);
        let mut keys = CardSelection::default();
        assert_eq!(walk(&mut keys, CardKey::Down, 5, &b), ["d", "w", "i", "i", "i"]);
        assert_eq!(keys.press(CardKey::Enter, &b), shows(&rests), "an idle one too");
        assert_eq!(walk(&mut keys, CardKey::Up, 5, &b), ["w", "d", "b", "b", "b"]);
        walk(&mut keys, CardKey::Down, 2, &b);
        let mut moved = board(&[waiting("w", App::Codex, 19.0, None), rests, asks, done], 20.0);
        assert_eq!(ids(&moved.rows), ["b", "w", "d", "i"]);
        assert_eq!(keys.press(CardKey::Enter, &moved), shows(&moved.rows[1].agent), "it moved with its row");
        assert_eq!(walk(&mut keys, CardKey::Down, 1, &moved), ["d"]);
        moved.rows.retain(|r| r.agent.id != "d");
        assert_eq!(keys.row(&moved).unwrap().agent.id, "b", "it left the card: back to the first row");
        assert_eq!(walk(&mut keys, CardKey::Down, 1, &moved), ["w"]);
        assert_eq!(keys.press(CardKey::Escape, &moved), Some(CardOutcome::Close));

        let (mut none, empty) = (CardSelection::default(), AgentBoard::default());
        assert!(none.row(&empty).is_none());
        assert!([CardKey::Up, CardKey::Down, CardKey::Enter].iter().all(|k| none.press(*k, &empty).is_none()));
        assert_eq!(none.press(CardKey::Escape, &empty), Some(CardOutcome::Close));
    }
}
