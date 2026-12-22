//! The centre-screen agents alert: who it lists while open and what each board update should do. Ported from
//! `AgentAlert` and `AlertRefresh` in `Sources/Pulse/Agents.swift`.

use super::{Agent, AgentBoard, AgentHold, Row, RowState, Wait};
use std::collections::{HashMap, HashSet};

/// What the open alert does when its rows change: nothing; redraw in place when the same agents show something new or
/// in another order; or list anew when who is in it changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertRefresh {
    None,
    Redraw,
    Relist,
}

impl AlertRefresh {
    pub fn from(shown: &[Row], rows: &[Row]) -> AlertRefresh {
        let ids = |rows: &[Row]| rows.iter().map(|r| r.agent.id.clone()).collect::<HashSet<_>>();
        if rows == shown {
            AlertRefresh::None
        } else if ids(rows) == ids(shown) {
            AlertRefresh::Redraw
        } else {
            AlertRefresh::Relist
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AlertAction {
    None,
    /// `relist`: who is in it changed, or it opens. `sound`: it opens now.
    Show {
        rows: Vec<Row>,
        finished: Vec<Row>,
        after: Option<AgentHold>,
        relist: bool,
        sound: bool,
    },
    Close,
}

#[derive(Default)]
pub struct AgentAlert {
    is_open: bool,
    /// Needing, then finished, as last shown.
    rows: Vec<Row>,
    after: Option<AgentHold>,
    /// By block: the wait clicked away while this alert is open.
    clicked: HashMap<String, Wait>,
}

impl AgentAlert {
    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// Opens when `fire` is true; while open, drops clicked waits, shows new ones, redraws in place when the same agents
    /// change, and closes once nobody needing you is left on it.
    pub fn update(&mut self, board: &AgentBoard, fire: bool, after: Option<AgentHold>) -> AlertAction {
        let needing: Vec<Row> = board.rows.iter().filter(|r| r.needs_you()).cloned().collect();
        self.clicked.retain(|id, wait| needing.iter().any(|r| r.agent.id == *id && r.agent.wait() == *wait));
        if !fire && !self.is_open {
            return AlertAction::None;
        }
        let rows: Vec<Row> =
            needing.into_iter().filter(|r| self.clicked.get(&r.agent.id) != Some(&r.agent.wait())).collect();
        if rows.is_empty() {
            let was_open = self.is_open;
            self.dismiss();
            return if was_open { AlertAction::Close } else { AlertAction::None };
        }
        let finished: Vec<Row> = board.rows.iter().filter(|r| r.state == RowState::Finished).cloned().collect();
        let next: Vec<Row> = rows.iter().chain(&finished).cloned().collect();
        let after = if fire { after } else { self.after };
        let mut change = if self.is_open { AlertRefresh::from(&self.rows, &next) } else { AlertRefresh::Relist };
        if change == AlertRefresh::None && after != self.after {
            change = AlertRefresh::Redraw;
        }
        if change == AlertRefresh::None {
            return AlertAction::None;
        }
        let sound = !self.is_open;
        self.is_open = true;
        self.rows = next;
        self.after = after;
        AlertAction::Show { rows, finished, after, relist: change == AlertRefresh::Relist, sound }
    }

    /// A click on an agent's row: that wait leaves the open alert's list. Ignored while the alert is closed.
    pub fn click(&mut self, agent: &Agent) {
        if self.is_open && agent.needs_you() {
            self.clicked.insert(agent.id.clone(), agent.wait());
        }
    }

    /// Dismiss, or nobody left on the alert.
    pub fn dismiss(&mut self) {
        *self = AgentAlert::default();
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::*;
    use super::super::{App, Kind};
    use super::*;

    fn board(agents: &[Agent]) -> AgentBoard {
        AgentBoard::new(agents, &HashMap::new(), at(20.0))
    }

    /// Who the alert shows, and whether it relists and sounds.
    fn shown(action: AlertAction) -> (Vec<String>, bool, bool) {
        match action {
            AlertAction::Show { rows, relist, sound, .. } => {
                (rows.into_iter().map(|r| r.agent.id).collect(), relist, sound)
            }
            other => panic!("expected the alert to show: {other:?}"),
        }
    }

    fn list(ids: &[&str], relist: bool, sound: bool) -> (Vec<String>, bool, bool) {
        (ids.iter().map(|id| id.to_string()).collect(), relist, sound)
    }

    fn a() -> Agent {
        waiting("a", App::Claude, 10.0, Some(Kind::Permission))
    }

    fn b() -> Agent {
        waiting("b", App::Codex, 12.0, Some(Kind::Question))
    }

    #[test]
    fn clicks_leave_only_the_rest_open() {
        let f = finished("f", App::Claude, 18.0);
        let w = working("w", App::Codex);
        let two = board(&[a(), b(), f.clone(), w.clone()]);
        let mut alert = AgentAlert::default();
        let opened = alert.update(&two, true, None);
        assert!(matches!(&opened, AlertAction::Show { finished, after: None, .. } if ids(finished) == ["f"]));
        assert_eq!(shown(opened), list(&["a", "b"], true, true));

        alert.click(&a());
        assert_eq!(shown(alert.update(&two, false, None)), list(&["b"], true, false));
        assert_eq!(alert.update(&two, false, None), AlertAction::None, "no redundant redraw");

        // learning the clicked wait's start keeps it the same wait
        let known = Agent { opened: a().since, ..waiting("a", App::Claude, 8.0, Some(Kind::Permission)) };
        assert_eq!(known.wait(), a().wait());
        assert_eq!(alert.update(&board(&[known, b(), f.clone()]), false, None), AlertAction::None);
        alert.click(&w);
        assert_eq!(alert.update(&two, false, None), AlertAction::None, "a working agent's row changes nothing");

        let b2 = Agent { msg: "Run tests?".into(), ..b() };
        let redrawn = alert.update(&board(&[a(), b2.clone(), f.clone()]), false, None);
        assert_eq!(shown(redrawn), list(&["b"], false, false), "a new message redraws in place");

        let c = waiting("c", App::Grok, 19.0, Some(Kind::Auth));
        let with_c = alert.update(&board(&[a(), b2.clone(), c.clone(), f.clone()]), false, None);
        assert_eq!(shown(with_c), list(&["b", "c"], true, false));
        let anew = waiting("a", App::Claude, 19.5, Some(Kind::Permission));
        let all = board(&[anew.clone(), b2.clone(), c.clone(), f]);
        assert_eq!(shown(alert.update(&all, false, None)), list(&["b", "c", "a"], true, false));

        alert.click(&b2);
        alert.click(&c);
        assert_eq!(shown(alert.update(&all, false, None)), list(&["a"], true, false));
        alert.click(&anew);
        assert_eq!(alert.update(&all, false, None), AlertAction::Close);
        assert!(!alert.is_open());
        assert_eq!(alert.update(&all, false, None), AlertAction::None);

        // a new wait after the alert closed opens a fresh one, with its sound
        let d = board(&[waiting("d", App::Claude, 15.0, Some(Kind::Permission))]);
        let reopened = alert.update(&d, true, Some(AgentHold::Call));
        assert!(matches!(reopened, AlertAction::Show { after: Some(AgentHold::Call), .. }));
        assert_eq!(shown(reopened), list(&["d"], true, true));
    }

    #[test]
    fn dismiss_forgets_the_clicks_and_a_click_while_closed_counts_for_nothing() {
        let both = board(&[a(), b()]);
        let mut alert = AgentAlert::default();
        alert.update(&both, true, None);
        alert.click(&a());
        alert.update(&both, false, None);
        alert.dismiss();
        assert!(!alert.is_open());
        assert_eq!(shown(alert.update(&both, true, None)), list(&["a", "b"], true, true));

        // it closes once nobody left on it needs you, though the clicked one still waits
        alert.click(&a());
        alert.update(&both, false, None);
        assert_eq!(alert.update(&board(&[a(), working("b", App::Codex)]), false, None), AlertAction::Close);

        alert.click(&a());
        assert_eq!(shown(alert.update(&board(&[a()]), true, None)), list(&["a"], true, true));
    }

    #[test]
    fn the_same_agents_in_another_order_redraw() {
        let rows = board(&[a(), b()]).rows;
        let moved = board(&[Agent { since: Some(at(1.0)), ..b() }, a()]).rows;
        assert_eq!((ids(&rows), ids(&moved)), (vec!["a", "b"], vec!["b", "a"]));
        assert_eq!(AlertRefresh::from(&rows, &rows), AlertRefresh::None);
        assert_eq!(AlertRefresh::from(&rows, &moved), AlertRefresh::Redraw);
        assert_eq!(AlertRefresh::from(&rows, &rows[..1]), AlertRefresh::Relist);
    }
}
