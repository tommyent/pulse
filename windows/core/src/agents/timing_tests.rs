//! `timing()` in `Checks/AgentChecks.swift`: a wait whose start Pulse learns later, or never, through the reader, the
//! board, the pop-up, the notifier and the alert together.

use super::processes::Processes;
use super::rex::from_record;
use super::*;
use crate::json::Json;
use crate::time::{add_secs, from_unix, iso8601};

/// `s(10.0)` is 10 seconds after the first sighting.
fn s(seconds: f64) -> SystemTime {
    add_secs(from_unix(1_778_307_200.0), seconds)
}

/// A Codex record of process 41, with Rex's time when `start` is given.
fn record(state: &str, start: Option<f64>) -> Json {
    let time = start.map(|t| format!(r#","updated_at":"{}""#, iso8601(s(t)))).unwrap_or_default();
    let text = format!(r#"{{"app":"codex","state":"{state}","kind":"question","owner":{{"pid":41}}{time}}}"#);
    Json::parse(&text).unwrap()
}

fn read(state: &str, start: Option<f64>, seconds: f64, live: bool) -> Agent {
    from_record(&record(state, start), "b", s(seconds), live).unwrap()
}

fn board(agents: &[&Agent], seconds: f64) -> AgentBoard {
    let agents: Vec<Agent> = agents.iter().map(|a| (*a).clone()).collect();
    AgentBoard::new(&agents, &Default::default(), s(seconds))
}

fn text(agent: &Agent, seconds: f64) -> String {
    board(&[agent], seconds).rows[0].state_text(s(seconds))
}

/// A wait first seen in a snapshot without Rex's time, and the same wait once Rex gave its start.
fn untimed() -> Agent {
    read("blocked", None, 0.0, false)
}

fn corrected() -> Agent {
    read("blocked", Some(-120.0), 310.0, false).keeping_wait(Some(&untimed()))
}

#[test]
fn a_start_learnt_later_is_the_same_wait() {
    let (untimed, corrected) = (untimed(), corrected());
    assert!(!untimed.since_known && corrected.since_known);
    assert_eq!((corrected.since, corrected.wait()), (Some(s(-120.0)), untimed.wait()));
    assert_eq!(read("blocked", None, 100.0, false).keeping_wait(Some(&untimed)), untimed, "a repeat changes nothing");
    let other = Agent { pid: Some(42), ..read("blocked", Some(305.0), 310.0, false) };
    assert_ne!(other.keeping_wait(Some(&untimed)).wait(), untimed.wait(), "another process: another wait");
    assert_eq!(text(&untimed, 310.0), "Asks a question");
    assert_eq!(text(&corrected, 310.0), "Asks a question · 7 min");
}

#[test]
fn an_untimed_sighting_cannot_vouch_for_the_process() {
    let vouches = |agent: &Agent, started: f64| {
        let began = move |_| Some(s(started));
        context::process(agent, &Processes { started: &began, open_files: &|_, _| Vec::new() })
    };
    let live = read("blocked", None, 0.0, true);
    assert_eq!([vouches(&untimed(), -60.0), vouches(&corrected(), -60.0)], [None, None], "began after the real start");
    assert_eq!([vouches(&untimed(), -600.0), vouches(&corrected(), -600.0)], [None, Some(41)]);
    assert_eq!(vouches(&live, -600.0), Some(41), "a change seen live vouches for it");
    assert!(ContextReads::default().wanted(&[read("idle", None, 0.0, false)]).is_empty());
    assert_eq!(ContextReads::default().wanted(&[read("idle", None, 0.0, true)]).len(), 1);

    let mut popup = AgentPopup::default();
    let rows = popup.rows(&board(&[&untimed()], 0.0), false);
    assert!([0.0, 10.0].iter().all(|t| popup.codex_reads(&rows, true, s(*t)).is_empty()));
    let rows = popup.rows(&board(&[&corrected()], 310.0), false);
    assert!([310.0, 312.0, 314.0].iter().all(|t| popup.codex_reads(&rows, true, s(*t)).len() == 1), "no try was spent");
}

#[test]
fn what_was_done_for_a_wait_stays_done_when_its_start_is_learnt() {
    let (untimed, corrected) = (untimed(), corrected());
    let mut popup = AgentPopup::default();
    let rows = popup.rows(&board(&[&untimed], 0.0), false);
    popup.unannounced(&rows);
    popup.close([&untimed]);
    assert!(popup.rows(&board(&[&corrected], 310.0), false).is_empty(), "closed stays closed");

    let settings = AgentSettings::default();
    let mut notifier = AgentNotifier::default();
    let steps = [(&untimed, 0.0), (&untimed, 299.0), (&untimed, 300.0), (&untimed, 301.0), (&corrected, 310.0)];
    let alerts = steps.map(|(a, t)| notifier.step(std::slice::from_ref(a), s(t), &settings, None).alert);
    assert_eq!(alerts, [false, false, true, false, false], "alerted once");

    let mut early = AgentNotifier::default();
    assert!(!early.step(std::slice::from_ref(&untimed), s(100.0), &settings, None).alert);
    let learnt = read("blocked", Some(-400.0), 110.0, false).keeping_wait(Some(&untimed));
    assert!(early.step(&[learnt], s(110.0), &settings, None).alert, "due as soon as an earlier start is learnt");

    let failure = read("error", None, 0.0, false);
    let confirmed = read("error", Some(-120.0), 310.0, false).keeping_wait(Some(&failure));
    let cleared = [(failure.id.clone(), failure.wait())].into();
    assert!(AgentBoard::new(&[confirmed], &cleared, s(310.0)).rows.is_empty(), "a cleared failure stays cleared");
}

#[test]
fn a_known_start_survives_an_untimed_refresh() {
    let ahead = read("blocked", Some(60.0), 0.0, false); // Rex's clock is ahead of this PC's
    let again = read("blocked", None, 20.0, false).keeping_wait(Some(&ahead));
    assert_eq!((again.since_known, again.since, again.wait()), (true, Some(s(60.0)), ahead.wait()));
    let refreshed = |state: &str| {
        let seen = read(state, None, 0.0, true);
        read(state, None, 600.0, false).keeping_wait(Some(&seen))
    };
    assert_eq!(text(&refreshed("idle"), 600.0), "Idle · 10 min");
    assert_eq!(text(&refreshed("done"), 960.0), "Idle · 16 min", "past its 15 minutes, as without the refresh");
}

#[test]
fn a_question_read_against_an_old_start_answers_nothing() {
    let live = read("blocked", None, 0.0, true);
    let rex_start = read("blocked", Some(-120.0), 10.0, false).keeping_wait(Some(&live));
    assert_eq!((rex_start.since, rex_start.wait()), (Some(s(-120.0)), live.wait()));
    let (before, after) = (board(&[&live], 0.0), board(&[&rex_start], 10.0));

    let mut popup = AgentPopup::default();
    let rows = popup.rows(&before, false);
    assert_eq!(popup.codex_reads(&rows, true, s(0.0)).len(), 1);
    popup.found(Some("Which colour?"), &live, &before);
    assert_eq!(popup.lines(&rows)["b"], "Which colour?");
    let rows = popup.rows(&after, false);
    assert!(popup.lines(&rows).is_empty(), "the line read against the old start is dropped");
    assert!([10.0, 12.0, 14.0].iter().all(|t| popup.codex_reads(&rows, true, s(*t)).len() == 1), "three tries afresh");

    let mut under_way = AgentPopup::default();
    let rows = under_way.rows(&before, false);
    under_way.codex_reads(&rows, true, s(0.0));
    let rows = under_way.rows(&after, false);
    under_way.found(Some("Which colour?"), &live, &after);
    assert!(under_way.lines(&rows).is_empty(), "a read finishing after the correction is discarded");
    under_way.found(Some("Which size?"), &rex_start, &after);
    assert_eq!(under_way.lines(&rows)["b"], "Which size?");
}

#[test]
fn a_clock_step_back_cannot_give_an_untimed_wait_a_start() {
    let first = untimed();
    let again = read("blocked", None, -2.0, true).keeping_wait(Some(&first));
    assert_eq!(text(&again, 0.0), "Asks a question");
    assert_eq!(again.wait(), first.wait());
    let mut popup = AgentPopup::default();
    assert!(popup.codex_reads(&board(&[&again], 0.0).rows, true, s(0.0)).is_empty());
}

#[test]
fn a_message_seen_live_is_no_change_into_the_wait() {
    let (untimed, live) = (untimed(), read("blocked", None, 0.0, true));
    let message = Agent { msg: "Status refreshed".into(), ..read("blocked", None, 290.0, true) };
    let update = message.clone().keeping_wait(Some(&untimed));
    assert_eq!((update.since_known, update.since, update.wait()), (false, Some(s(0.0)), untimed.wait()));
    assert_eq!(text(&update, 300.0), "Asks a question");
    let mut notifier = AgentNotifier::default();
    notifier.step(&[untimed], s(0.0), &AgentSettings::default(), None);
    let due = notifier.step(&[update], s(300.0), &AgentSettings::default(), None);
    assert!(due.alert, "5 minutes after the first sighting");
    assert_eq!(message.keeping_wait(Some(&live)).since, Some(s(0.0)), "a known start stays too");
    assert_eq!(text(&live, 20.0), "Asks a question · just now", "a change into the wait seen live is its start");
}

#[test]
fn the_open_alert_redraws_when_an_age_is_learnt() {
    let untimed = untimed();
    let unknown = board(&[&untimed], 310.0).rows;
    let learnt = read("blocked", Some(0.0), 310.0, false).keeping_wait(Some(&untimed));
    assert_eq!(AlertRefresh::from(&unknown, &board(&[&learnt], 310.0).rows), AlertRefresh::Redraw);
    let another = Agent { id: "c".into(), ..untimed.clone() };
    assert_eq!(AlertRefresh::from(&unknown, &board(&[&untimed, &another], 310.0).rows), AlertRefresh::Relist);

    let on = |id: &str, start: Option<f64>| Agent { id: id.into(), ..read("blocked", start, 0.0, false) };
    let (a, b) = (on("A", None), on("B", Some(-180.0)));
    let a_learnt = on("A", Some(-360.0)).keeping_wait(Some(&a));
    let (before, after) = (board(&[&a, &b], 0.0).rows, board(&[&a_learnt, &b], 0.0).rows);
    assert_eq!((fixtures::ids(&before), fixtures::ids(&after)), (vec!["B", "A"], vec!["A", "B"]));
    assert_eq!(AlertRefresh::from(&before, &after), AlertRefresh::Redraw, "another order never relists");
}
