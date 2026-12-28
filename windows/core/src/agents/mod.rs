//! The coding agents Rex reports (<https://www.superlogical.com/rex>), ported from `Sources/Pulse/RexAgents.swift`,
//! `Agents.swift` and `AgentContext.swift`: reading Rex, what the agents ring, card, pop-up and alert show, and when
//! Pulse's own sound and alert fire. Nothing here draws.

pub mod alert;
pub mod arrivals;
pub mod board;
pub mod context;
pub mod notifier;
pub mod popup;
pub mod processes;
pub mod reader;
pub mod rex;
pub mod settings;
#[cfg(test)]
mod timing_tests;

pub use alert::{AgentAlert, AlertAction, AlertRefresh};
pub use arrivals::Arrivals;
pub use board::{AgentBoard, CardKey, CardOutcome, CardSelection, Row, RowState, Tone};
pub use context::{AgentContext, ContextReads, Homes};
pub use notifier::{AgentHold, AgentNotifier, Notice};
pub use popup::AgentPopup;
pub use reader::RexAgents;
pub use settings::AgentSettings;

use crate::time::secs_between;
use std::collections::HashSet;
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum App {
    Claude,
    Codex,
    Antigravity,
    Grok,
}

impl App {
    pub const ALL: [App; 4] = [App::Claude, App::Codex, App::Antigravity, App::Grok];

    /// The name Rex reports: Grok Build runs as "grok-build".
    pub fn from_rex(name: &str) -> Option<App> {
        match name {
            "claude-code" => Some(App::Claude),
            "codex" => Some(App::Codex),
            "antigravity" => Some(App::Antigravity),
            "grok" | "grok-build" => Some(App::Grok),
            _ => None,
        }
    }

    /// Its plain name, for an agent whose pane has no label.
    pub fn name(self) -> &'static str {
        match self {
            App::Claude => "claude-code",
            App::Codex => "codex",
            App::Antigravity => "antigravity",
            App::Grok => "grok",
        }
    }
}

/// What a blocked agent waits for: approval, a typed answer, or a sign-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Permission,
    Question,
    Auth,
}

impl Kind {
    pub fn from_rex(name: &str) -> Option<Kind> {
        match name {
            "permission" => Some(Kind::Permission),
            "question" => Some(Kind::Question),
            "auth" => Some(Kind::Auth),
            _ => None,
        }
    }
}

/// An agent another app runs, as Rex reports it: working, blocked (waiting for you), failed, or idle (idle or done).
#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    /// Rex's block id.
    pub id: String,
    pub app: App,
    pub blocked: bool,
    pub idle: bool,
    /// Its pane's label, or for a pane nobody named, what the agent calls itself (`rex::name_from_title`).
    pub label: String,
    /// The name of the folder it works in.
    pub folder: String,
    pub msg: String,
    /// Finished in the last `CELEBRATION_SECS`, and not looked at yet (Rex's "done"); `idle` too.
    pub done: bool,
    /// Rex's "error": it failed and stopped.
    pub failed: bool,
    /// Only while blocked.
    pub kind: Option<Kind>,
    /// The Rex host its pane is on, as `-S` takes it; "" is this PC.
    pub host: String,
    /// Its pane's Rex session and tab, for showing the pane.
    pub session: String,
    pub window: String,
    /// When it began waiting, failed, finished or went idle: the best time known.
    pub since: Option<SystemTime>,
    /// The process that reported the status; a finished or failed one may have exited since.
    pub pid: Option<u32>,
    /// Whether `since` is when the state began: Rex's time, or a change Pulse saw happen. False when a snapshot gave no
    /// time, so `since` is only when Pulse first saw the state (it still orders the rows and times the alert): then
    /// the state's age isn't shown, and nothing is read about the agent's process.
    pub since_known: bool,
    /// Whether `since` is only when Pulse saw this report arrive live, without Rex's time. For a change into the state
    /// that is when it began; for a report of a state Pulse already had it says nothing about that.
    pub since_seen: bool,
    /// The time this state was first reported with, once a later report of the same state has moved `since`: part of
    /// what makes it this wait (`Wait`).
    pub opened: Option<SystemTime>,
}

/// One wait or failure: the process that reported it, its app, what it waits for, and when it was first reported
/// (`opened`, not its start, which a later report can correct). What is done for a wait (its sound, its alert, its
/// pop-up closed, its failure cleared) is done for it by this.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Wait {
    pub opened: Option<SystemTime>,
    pub pid: Option<u32>,
    pub app: App,
    pub kind: Option<Kind>,
    pub failed: bool,
}

/// How long a finished agent celebrates. Rex keeps "done" until the pane is looked at, hours later sometimes; after
/// this it is idle like any other.
pub const CELEBRATION_SECS: f64 = 15.0 * 60.0;

/// Who the break screen draws (`on_screen`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OnScreen {
    pub walkers: Vec<Agent>,
    pub floaters: Vec<Agent>,
    pub hidden: Vec<Agent>,
}

/// The break screen's places, filled (`crowd`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Crowd {
    pub shown: OnScreen,
    pub helpers: usize,
    pub more: usize,
}

impl Agent {
    /// A working agent; the other states are set on it.
    pub fn new(id: impl Into<String>, app: App) -> Agent {
        Agent {
            id: id.into(),
            app,
            blocked: false,
            idle: false,
            label: String::new(),
            folder: String::new(),
            msg: String::new(),
            done: false,
            failed: false,
            kind: None,
            host: String::new(),
            session: String::new(),
            window: String::new(),
            since: None,
            pid: None,
            since_known: true,
            since_seen: false,
            opened: None,
        }
    }

    /// Waiting for you, or failed: the two states that count on the rail.
    pub fn needs_you(&self) -> bool {
        self.blocked || self.failed
    }

    /// Who gets a place first on the break screen: those who need you, then working, then idle.
    pub fn rank(&self) -> u8 {
        if self.needs_you() {
            0
        } else if self.idle {
            2
        } else {
            1
        }
    }

    pub fn wait(&self) -> Wait {
        Wait { opened: self.opened.or(self.since), pid: self.pid, app: self.app, kind: self.kind, failed: self.failed }
    }

    /// A report that repeats a state (a new message, a snapshot read again) is the same state: it keeps the time it was
    /// first reported with (`opened`) and the best start known for it: a known time over one that isn't, and of two
    /// alike the earlier. A report seen arriving live without Rex's time is no change into the state, so its time
    /// vouches for nothing here. One from another process or app in the same pane is a new state.
    pub fn keeping_wait(self, old: Option<&Agent>) -> Agent {
        let Some(old) = old else { return self };
        let (Some(began), Some(now)) = (old.since, self.since) else { return self };
        if (old.blocked, old.failed, old.idle, old.done, old.kind, old.app, old.pid)
            != (self.blocked, self.failed, self.idle, self.done, self.kind, self.app, self.pid)
        {
            return self;
        }
        let report_known = self.since_known && !self.since_seen;
        let keep_old = !report_known || (old.since_known && began <= now);
        let mut kept = self;
        if keep_old {
            kept.since = Some(began);
            kept.since_known = old.since_known;
            kept.since_seen = old.since_seen;
        }
        // the first-reported time stays the wait's, once the start has moved from it
        kept.opened = old.opened.or(if kept.since == Some(began) { None } else { Some(began) });
        kept
    }
}

/// Seconds since `since`, 0 without one.
pub(crate) fn elapsed(since: Option<SystemTime>, now: SystemTime) -> f64 {
    since.map_or(0.0, |s| secs_between(s, now))
}

/// How long, as the cards word it: "4 min", "1 hr 20 min", "2 days 3 hr". Past a day the minutes go.
pub fn age(seconds: f64) -> String {
    let minutes = (seconds / 60.0).max(0.0) as u64;
    let (hours, days) = (minutes / 60, minutes / 60 / 24);
    if minutes < 60 {
        format!("{minutes} min")
    } else if days < 1 {
        match minutes % 60 {
            0 => format!("{hours} hr"),
            rest => format!("{hours} hr {rest} min"),
        }
    } else {
        let rest = if hours % 24 == 0 { String::new() } else { format!(" {} hr", hours % 24) };
        format!("{days} day{}{rest}", if days == 1 { "" } else { "s" })
    }
}

/// Fills `spots` floating places with agents, then the pet's `helpers`; when some don't fit, the last place says how
/// many (`more`), so it holds no agent. With no places at all, everyone not walking counts as `more`.
pub fn crowd(agents: &[Agent], lanes: usize, spots: usize, helpers: usize) -> Crowd {
    let fit = |n: usize| {
        let shown = on_screen(agents, lanes, n);
        let fitted = helpers.min(n.saturating_sub(shown.floaters.len()));
        let more = shown.hidden.len() + helpers - fitted;
        Crowd { shown, helpers: fitted, more }
    };
    let all = fit(spots);
    if all.more > 0 && spots > 0 { fit(spots - 1) } else { all }
}

/// Who the break screen draws: Claude and Codex agents walk in `lanes`; everyone else floats as a ring in `slots`,
/// other apps first, then the agents the lanes had no room for. Each app that has an agent gets its best one in first
/// (so busy Claude agents can't hide every Codex one), then the rest by rank. `hidden`: who didn't fit, by rank.
pub fn on_screen(agents: &[Agent], lanes: usize, slots: usize) -> OnScreen {
    // by id within a rank, so places don't swap
    let by_rank = |list: &mut Vec<Agent>| list.sort_by(|a, b| (a.rank(), &a.id).cmp(&(b.rank(), &b.id)));
    let walks = |a: &Agent| matches!(a.app, App::Claude | App::Codex);
    let fill = |group: Vec<Agent>, n: usize| -> Vec<Agent> {
        let mut out: Vec<Agent> =
            App::ALL.iter().filter_map(|app| group.iter().find(|a| a.app == *app).cloned()).take(n).collect();
        for a in group {
            if out.len() < n && !out.contains(&a) {
                out.push(a);
            }
        }
        by_rank(&mut out);
        out
    };
    let mut ranked = agents.to_vec();
    by_rank(&mut ranked);
    let walkers = fill(ranked.iter().filter(|a| walks(a)).cloned().collect(), lanes);
    let mut shown: HashSet<String> = walkers.iter().map(|a| a.id.clone()).collect();
    let (left_walking, others): (Vec<Agent>, Vec<Agent>) =
        ranked.iter().filter(|a| !shown.contains(&a.id)).cloned().partition(walks);
    let mut floaters = fill(others, slots);
    let room = slots.saturating_sub(floaters.len());
    floaters.extend(left_walking.into_iter().take(room));
    shown.extend(floaters.iter().map(|a| a.id.clone()));
    let hidden = ranked.into_iter().filter(|a| !shown.contains(&a.id)).collect();
    OnScreen { walkers, floaters, hidden }
}

#[cfg(test)]
pub(crate) mod fixtures {
    //! The Mac checks' stand-ins (`Checks/AgentChecks.swift`): `at(12.0)` is 12 minutes after a fixed moment.
    use super::*;
    use crate::time::{add_secs, from_unix};

    pub fn at(minutes: f64) -> SystemTime {
        add_secs(from_unix(1_778_307_200.0), minutes * 60.0)
    }

    pub fn working(id: &str, app: App) -> Agent {
        Agent::new(id, app)
    }

    pub fn waiting(id: &str, app: App, since: f64, kind: Option<Kind>) -> Agent {
        Agent { blocked: true, kind, since: Some(at(since)), ..Agent::new(id, app) }
    }

    pub fn failed(id: &str, since: f64) -> Agent {
        Agent { failed: true, since: Some(at(since)), ..Agent::new(id, App::Grok) }
    }

    pub fn finished(id: &str, app: App, since: f64) -> Agent {
        Agent { idle: true, done: true, since: Some(at(since)), ..Agent::new(id, app) }
    }

    pub fn idle(id: &str, app: App, since: Option<f64>) -> Agent {
        Agent { idle: true, since: since.map(at), ..Agent::new(id, app) }
    }

    pub fn on(host: &str, agent: Agent) -> Agent {
        Agent { host: host.to_owned(), ..agent }
    }

    pub fn ids(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.agent.id.as_str()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;

    #[test]
    fn a_repeated_state_keeps_the_time_it_began() {
        let first = waiting("b", App::Claude, 0.0, Some(Kind::Permission));
        let again = Agent { msg: "Still waiting".into(), ..waiting("b", App::Claude, 7.0, Some(Kind::Permission)) };
        let kept = again.clone().keeping_wait(Some(&first));
        assert_eq!((kept.since, kept.msg.as_str()), (Some(at(0.0)), "Still waiting"));
        assert_eq!(again.keeping_wait(None).since, Some(at(7.0)));
        let since = |new: Agent, old: &Agent| new.keeping_wait(Some(old)).since;
        assert_eq!(since(waiting("b", App::Claude, 7.0, Some(Kind::Question)), &first), Some(at(7.0)), "another kind");
        assert_eq!(since(failed("b", 7.0), &first), Some(at(7.0)), "failing after a wait is new");
        assert_eq!(since(failed("b", 7.0), &failed("b", 2.0)), Some(at(2.0)));
        assert_eq!(since(working("b", App::Codex), &first), None);
        assert_eq!(since(waiting("b", App::Claude, 7.0, None), &working("b", App::Codex)), Some(at(7.0)));
    }

    #[test]
    fn another_process_or_app_in_the_pane_is_a_new_wait() {
        let of = |app, since, pid| Agent { pid: Some(pid), ..waiting("b", app, since, Some(Kind::Question)) };
        let (first, next) = (of(App::Codex, 1.0, 41), of(App::Codex, 2.0, 42));
        assert_eq!(next.clone().keeping_wait(Some(&first)).since, Some(at(2.0)));
        assert_eq!(of(App::Codex, 3.0, 42).keeping_wait(Some(&next)).since, Some(at(2.0)), "the same process again");
        assert_eq!(of(App::Grok, 4.0, 42).keeping_wait(Some(&next)).since, Some(at(4.0)), "another app");
    }

    #[test]
    fn ages_read_as_on_the_mac() {
        assert_eq!([age(-30.0), age(3600.0), age(4800.0)], ["0 min", "1 hr", "1 hr 20 min"]);
        assert_eq!([age(86_400.0), age(2.0 * 86_400.0 + 3.0 * 3600.0 + 59.0)], ["1 day", "2 days 3 hr"]);
    }

    // `Checks/BreakChecks.swift`, rex(): who fits on the break screen

    fn blocked(id: String) -> Agent {
        Agent { blocked: true, ..Agent::new(id, App::Claude) }
    }

    fn resting(prefix: &str) -> Vec<Agent> {
        (0..30).map(|i| Agent { idle: true, ..Agent::new(format!("{prefix}{i:02}"), App::Claude) }).collect()
    }

    fn names(agents: &[Agent]) -> Vec<&str> {
        agents.iter().map(|a| a.id.as_str()).collect()
    }

    #[test]
    fn ranks_put_those_who_need_you_first() {
        let ranks = [idle("i", App::Codex, None), working("w", App::Codex), blocked("b".into())].map(|a| a.rank());
        assert_eq!(ranks, [2, 1, 0]);
        assert_eq!(failed("f", 0.0).rank(), 0);
    }

    #[test]
    fn five_blocked_claude_agents_cannot_hide_the_one_codex_agent() {
        let mut agents: Vec<Agent> = (0..5).map(|i| blocked(format!("c{i}"))).collect();
        agents.push(working("x", App::Codex));
        agents.push(idle("g", App::Grok, None));
        let fit = on_screen(&agents, 5, 6);
        assert_eq!(fit.walkers.len(), 5);
        assert!(fit.walkers.iter().any(|a| a.app == App::Codex) && fit.walkers[0].blocked);
        assert_eq!(names(&fit.floaters), ["g", "c4"], "the floor's overflow floats after the other apps");
        assert!(fit.hidden.is_empty());
        agents.reverse();
        assert_eq!(on_screen(&agents, 5, 6), fit, "steady lanes whatever order Rex gave them in");
        assert_eq!(on_screen(&[], 5, 6), OnScreen::default());
    }

    #[test]
    fn those_who_do_not_fit_are_counted() {
        let mut many = resting("a");
        many.push(idle("z", App::Grok, None));
        let full = on_screen(&many, 5, 21);
        assert_eq!((full.walkers.len(), full.floaters.len(), full.hidden.len()), (5, 21, 5));
        assert_eq!(full.floaters[0].id, "z");

        let thirty = resting("b");
        let roomy = crowd(&thirty, 5, 30, 2);
        assert_eq!((roomy.shown.floaters.len(), roomy.helpers, roomy.more), (25, 2, 0));
        let tight = crowd(&thirty, 5, 10, 2);
        assert_eq!((tight.shown.floaters.len(), tight.helpers, tight.more), (9, 0, 25 - 9 + 2));
        let none = crowd(&thirty, 5, 0, 1);
        assert_eq!((none.shown.floaters.len(), none.more), (0, 25 + 1));
    }
}
