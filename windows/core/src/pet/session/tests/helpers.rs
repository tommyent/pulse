//! Helpers and their reports (`checkHelpers`, `checkHelperRaces`, and the report cases of `checkAuditFixes`).

use super::*;

/// Voice work whose helper has just ended, so its report starts.
fn job(r: &mut Rig) {
    r.helper_job("voice-job", "helper-voice", "voice-work");
    r.child_ends("helper-voice", "voice-work", "completed", Some("Background result."));
}

#[test]
fn a_helper_is_reported_once_by_voice() {
    let mut r = Rig::on_call();
    r.ask("build", "Build a habit tracker");
    r.spawn("build", "helper-1");
    r.child_starts("helper-1", "h1");
    r.done("build", "Started a helper on that.");
    r.settle();
    assert_eq!((r.s.helpers_working(), r.s.thinking()), (1, false), "it works while the pet is free");
    r.ask("other", "Any sourdough tip?");
    r.done("other", "Feed it daily.");
    r.on("helper-1", "item/agentMessage/delta", json(r#"{"turnId":"h1","itemId":"x","delta":"chatter"}"#));
    r.on("helper-1", "item/completed", obj([("turnId", "h1".into()), ("item", final_item("x", "Helper chatter"))]));
    r.settle();
    assert_eq!((r.spoken().last().map(String::as_str), r.reports()), (Some("Feed it daily."), 0));
    assert!(!r.texts().iter().any(|t| t.contains("chatter")), "a helper's own messages never reach the chat");
    let last = Some("Built \"habit-tracker.html\".\nChecked it.");
    r.child_ends("helper-1", "h1", "completed", last);
    r.settle();
    assert_eq!((r.reports(), r.s.helpers_working()), (1, 0));
    let asked = r.last("report:");
    assert!(asked.contains("/root/helper-1: ended with status completed"));
    assert!(asked.contains(r#"Its final message: "Built \"habit-tracker.html\".\nChecked it.""#));
    assert!(!r.s.can_send(), "a report's turn stays its own");
    r.done("report-1", "Your habit tracker is ready.");
    r.child_ends("helper-1", "h1", "completed", last);
    r.settle();
    assert_eq!(r.spoken().iter().filter(|s| *s == "Your habit tracker is ready.").count(), 1);
    assert_eq!((r.caption("Your habit tracker is ready."), r.reports()), (Some("Helper result"), 1));
    assert!(!r.texts().iter().any(|t| t.contains("pulse_helper_report")), "Pulse's request stays hidden");
}

#[test]
fn a_report_waits_its_turn_and_new_words_supersede_it() {
    let mut r = Rig::on_call();
    r.helper_job("build", "helper-2", "h2");
    r.delegate("foreground", "And check the weather");
    r.child_ends("helper-2", "h2", "failed", None);
    r.settle();
    assert_eq!(r.reports(), 0, "no report inside the person's own turn");
    r.done("foreground", "Sunny.");
    r.settle();
    assert!(r.last("report:").contains("/root/helper-2: ended with status failed. It left no final message."));
    r.begin("Wait a second");
    r.done("report-1", "The packing list failed.");
    r.settle();
    assert_eq!((r.reports(), r.spoken().len()), (2, 0), "a superseded report is never spoken, and tries again");
    r.done("report-2", "The packing list helper failed.");
    r.settle();
    assert_eq!(r.spoken(), ["The packing list helper failed."]);

    // A question that starts in the same instant wins.
    r.helper_job("quick", "helper-q", "hq");
    r.child_ends("helper-q", "hq", "completed", Some("Q done."));
    r.turn_starts("racer");
    r.settle();
    assert_eq!(r.reports(), 2);
    r.done("racer", "Done with that.");
    r.settle();
    assert_eq!(r.reports(), 3);
}

#[test]
fn a_report_speaks_only_into_the_call_that_asked() {
    let mut r = Rig::on_call();
    r.s.send("Build me a budget sheet");
    r.settle();
    r.spawn("fixture-turn", "helper-3");
    r.child_starts("helper-3", "h3");
    r.done("fixture-turn", "Started a helper.");
    r.child_ends("helper-3", "h3", "completed", Some("Done."));
    r.settle();
    r.done("report-1", "Your budget sheet is ready.");
    r.settle();
    assert!(r.spoken().is_empty());
    assert_eq!(r.caption("Your budget sheet is ready."), Some("Helper result"), "a typed request's is shown");

    r.helper_job("trip", "helper-4", "h4");
    r.redial();
    r.delegate_into("trip", "Add Rome too"); // the same turn, asked into from the new call
    r.said("Add Rome too");
    r.child_ends("helper-4", "h4", "completed", Some("Trip planned."));
    r.settle();
    r.done("report-2", "Your trip is planned.");
    r.settle();
    assert!(r.spoken().is_empty() && r.shown("Your trip is planned.").is_some());

    r.delegate("late-owner", "Draft an invite"); // ahead of its transcript
    r.spawn("late-owner", "helper-5");
    r.child_starts("helper-5", "h5");
    r.said("Draft an invite");
    r.finish("late-owner");
    r.child_ends("helper-5", "h5", "completed", Some("Drafted."));
    r.settle();
    r.done("report-3", "The invite is drafted.");
    r.settle();
    assert_eq!(r.spoken(), ["The invite is drafted."], "its owner was proven when its words arrived");

    r.helper_job("ended", "helper-6", "h6");
    r.s.stop_voice();
    r.child_ends("helper-6", "h6", "completed", Some("Cleaned."));
    r.settle();
    r.done("report-4", "Your downloads are clean.");
    r.settle();
    assert_eq!(r.spoken().len(), 1, "after hanging up it is shown, not spoken");
}

#[test]
fn a_helper_never_borrows_a_later_call() {
    let mut r = Rig::on_call();
    r.heard("pending", "", false); // asked in call A, its words not yet bound
    r.delegate("origin", "Original build request");
    r.redial();
    r.spawn("origin", "helper-a");
    r.child_starts("helper-a", "a");
    r.said("Question from call B");
    r.delegate_into("origin", "Question from call B");
    r.finish("origin");
    r.child_ends("helper-a", "a", "completed", Some("Old A job finished."));
    r.settle();
    r.done("report-1", "Old job from call A finished.");
    r.settle();
    assert!(r.spoken().is_empty(), "{:?}", r.spoken());
}

#[test]
fn a_helper_started_after_typing_joined_is_chat_only() {
    let mut r = Rig::on_call();
    r.ask("mixed", "Initial spoken question");
    r.spawn("mixed", "helper-spoken");
    r.child_starts("helper-spoken", "v");
    r.s.send("Typed background job");
    r.settle();
    r.spawn("mixed", "helper-typed");
    r.child_starts("helper-typed", "t");
    r.finish("mixed");
    r.finish("fixture-turn");
    r.child_ends("helper-typed", "t", "completed", Some("Typed job finished."));
    r.settle();
    r.done("report-1", "Typed-only job result.");
    r.settle();
    assert!(r.spoken().is_empty());
    r.said("Unrelated question");
    r.child_ends("helper-spoken", "v", "completed", Some("Voice job finished."));
    r.settle();
    r.done("report-2", "The voice job is done.");
    r.settle();
    assert_eq!(r.spoken(), ["The voice job is done."], "one started before it keeps its call");

    // A fresh voice question into the mixed turn never adopts the typed helper, whichever turn took the typing.
    for joins in [true, false] {
        let mut r = Rig::on_call();
        r.ask("mixed", "The first request");
        r.f.join_turn = joins.then_some("mixed");
        r.s.send("Start the typed helper");
        r.settle();
        r.spawn("mixed", "helper-typed");
        r.child_starts("helper-typed", "t");
        r.said("A fresh question");
        r.delegate_into("mixed", "A fresh question");
        r.done("mixed", "The fresh request is answered.");
        r.finish("fixture-turn");
        r.settle();
        assert_eq!(r.spoken(), ["The fresh request is answered."]);
        r.child_ends("helper-typed", "t", "completed", Some("Finished."));
        r.settle();
        r.done("report-1", "The typed helper's result.");
        r.pass(3000 * MS);
        assert_eq!((r.spoken().len(), r.count("recovery:")), (1, 0), "joins: {joins}");
        assert_eq!(r.caption("The typed helper's result."), Some("Helper result"));
    }
}

#[test]
fn a_redirected_helper_reports_each_of_its_turns_once() {
    let mut r = Rig::on_call();
    r.helper_job("draft", "helper-r", "r1");
    r.child_ends("helper-r", "r1", "completed", Some("First draft done."));
    r.settle();
    r.child_starts("helper-r", "r2"); // redirected while its first report runs
    assert_eq!(r.s.helpers_working(), 1);
    r.child_ends("helper-r", "r2", "completed", Some("Weekend note done."));
    r.done("report-1", "The first draft is ready.");
    r.settle();
    assert!(r.reports() == 2 && r.last("report:").contains(r#"Its final message: "Weekend note done.""#));
    r.done("report-2", "The weekend note is ready.");
    r.child_ends("helper-r", "r2", "completed", Some("Weekend note done."));
    r.child_ends("helper-r", "r1", "completed", Some("First draft done."));
    r.settle();
    assert_eq!(r.reports(), 2);
    assert_eq!(r.spoken(), ["The first draft is ready.", "The weekend note is ready."]);
}

#[test]
fn stop_stops_helpers_and_their_own_ends_confirm_it() {
    let mut r = Rig::on_call();
    r.ask("stopme", "Index my files");
    r.child_starts("helper-7", "h7"); // its turn beats its registration
    r.spawn("stopme", "helper-7");
    r.spawn("stopme", "helper-8");
    r.finish("stopme");
    assert_eq!(r.s.helpers_working(), 2);
    r.s.interrupt();
    r.settle();
    assert!(r.has("interrupt:helper-7:h7") && r.shown("Stopped helper helper-7.").is_some());
    r.child_starts("helper-8", "h8");
    r.settle();
    assert!(r.has("interrupt:helper-8:h8") && r.shown("Stopped helper helper-8.").is_some());
    assert_eq!((r.s.helpers_working(), r.reports()), (0, 0), "stopped helpers aren't reported");

    // A helper's own helper is stopped on sight.
    r.helper_job("nest", "helper-9", "h9");
    r.spawn_on("helper-9", "h9", "helper-9a", "/root/helper-9/sub");
    r.child_starts("helper-9a", "h9a");
    r.settle();
    assert!(r.has("interrupt:helper-9a:h9a"));
    assert_eq!((r.s.helpers_working(), r.reports()), (1, 0));
    r.s.clear();
    r.settle();
    assert!(r.has("interrupt:helper-9:h9"));
    let note = "Stopped helper helper-9 from the previous conversation. (This note isn't saved.)";
    assert!(r.shown(note).is_some() && r.s.helpers_working() == 0);
}

#[test]
fn work_that_completes_first_is_not_called_stopped() {
    let mut r = Rig::on_call();
    r.helper_job("follow", "helper-f", "first");
    r.child_ends("helper-f", "first", "completed", Some("Done."));
    r.settle();
    r.done("report-1", "First task reported.");
    r.child_starts("helper-f", "second");
    r.s.interrupt();
    r.child_ends("helper-f", "first", "completed", Some("Done.")); // an old end, repeated
    r.settle();
    assert!(r.has("interrupt:helper-f:second"));
    let stopped = |r: &Rig| r.texts().iter().filter(|t| t.starts_with("Stopped helper")).count();
    assert_eq!(stopped(&r), 1);
    r.child_starts("helper-f", "third");
    r.s.interrupt();
    r.child_ends("helper-f", "third", "completed", Some("Third finished first."));
    r.settle();
    assert_eq!(stopped(&r), 1);
}

#[test]
fn a_stop_that_failed_can_be_tried_again() {
    let mut r = Rig::on_call();
    r.helper_job("retry", "helper-retry", "work");
    r.f.helper_errors.insert("helper-retry".into(), false);
    r.s.interrupt();
    r.settle();
    assert_eq!(r.s.status(), Some("Couldn't stop helper helper-retry: fixture transient failure"));
    r.s.interrupt();
    r.settle();
    assert_eq!((r.count("interrupt:helper-retry:work"), r.s.helpers_working()), (2, 0));

    // "No active turn" is settled by the helper's own end, never retried.
    r.helper_job("ended", "helper-ended", "ended-work");
    r.s.interrupt();
    r.settle();
    r.s.interrupt();
    r.settle();
    assert_eq!(r.count("interrupt:helper-ended:"), 1);
    r.child_ends("helper-ended", "ended-work", "interrupted", None);
    assert_eq!(r.s.helpers_working(), 0);
    assert!(r.shown("Stopped helper helper-ended.").is_some());
}

#[test]
fn a_late_stop_failure_never_replaces_newer_status() {
    // The old conversation's.
    let mut r = Rig::on_call();
    r.helper_job("old", "helper-stale", "old-work");
    r.f.helper_errors.insert("helper-stale".into(), true);
    r.s.interrupt();
    r.settle();
    r.s.clear();
    r.f.next_thread = Some("new-thread");
    r.s.send("probe");
    r.settle();
    r.on("new-thread", "error", json(r#"{"willRetry":true,"error":{"message":"New conversation is retrying."}}"#));
    r.release();
    assert_eq!(r.s.status(), Some("New conversation is retrying."));
    let note = "Couldn't stop helper helper-stale from the previous conversation (fixture transient failure); it may still be running. (This note isn't saved.)";
    assert!(r.shown(note).is_some());

    // One already settled by the helper's own end.
    let mut r = Rig::on_call();
    r.helper_job("job", "helper-settled", "work");
    r.f.helper_errors.insert("helper-settled".into(), true);
    r.s.interrupt();
    r.settle();
    r.child_ends("helper-settled", "work", "interrupted", None);
    r.release();
    assert_eq!((r.s.status(), r.s.helpers_working()), (None, 0));
}

#[test]
fn a_turn_accepted_after_stop_is_interrupted_with_the_helpers_it_started() {
    for report in [false, true] {
        let mut r = Rig::on_call();
        let parent = if report {
            r.f.hold_report = true;
            job(&mut r);
            "report-1"
        } else {
            r.s.send("slow acknowledgement");
            "fixture-turn"
        };
        r.pass(50 * MS);
        r.s.interrupt();
        r.spawn(parent, "helper-between");
        r.child_starts("helper-between", "between-work");
        if report {
            r.release();
        }
        r.pass(1000 * MS);
        assert!(r.has(&format!("interrupt:fixture-thread:{parent}")));
        r.spawn(parent, "helper-later");
        r.child_starts("helper-later", "later-work");
        r.settle();
        assert!(r.has("interrupt:helper-between:between-work") && r.has("interrupt:helper-later:later-work"));
        assert_eq!((r.s.helpers_working(), r.s.thinking()), (0, false));
        assert_eq!(r.reports(), usize::from(report), "never shown or asked again by itself");
    }
}

#[test]
fn a_report_accepted_after_new_conversation_is_interrupted() {
    let mut r = Rig::on_call();
    r.f.hold_report = true;
    job(&mut r);
    r.settle();
    r.s.clear();
    r.release();
    assert!(r.has("interrupt:fixture-thread:report-1"));
    assert!(!r.s.thinking() && r.s.messages().is_empty());
}

#[test]
fn late_helpers_of_an_old_conversation_are_stopped() {
    let mut r = Rig::new();
    for (n, root) in ["root-a", "root-b", "root-c", "root-d", "root-e"].into_iter().enumerate() {
        r.f.next_thread = Some(root);
        r.s.send(&format!("message {n}"));
        r.settle();
        assert_eq!(r.s.saved().thread.as_deref(), Some(root));
        r.s.clear();
    }
    r.child_starts("helper-early", "early-work"); // whichever comes first
    r.spawn_on("root-a", "fixture-turn", "helper-late", "/root/late");
    r.spawn_on("root-a", "fixture-turn", "helper-early", "/root/early");
    r.child_starts("helper-late", "late-work");
    r.settle();
    assert!(r.has("interrupt:helper-late:late-work") && r.has("interrupt:helper-early:early-work"));
    assert_eq!(r.s.helpers_working(), 0);
}

#[test]
fn a_lost_server_says_which_helpers_it_lost() {
    let mut r = Rig::on_call();
    r.helper_job("lost", "helper-10", "work");
    r.lose_server();
    r.settle();
    let note = "Pulse lost track of a helper when Codex's app-server stopped; that work may be unfinished.";
    assert!(r.shown(note).is_some());
    assert_eq!((r.s.helpers_working(), r.s.voice()), (0, VoiceState::Off));
}

#[test]
fn a_report_that_ends_before_its_reply_is_settled_once() {
    let mut r = Rig::on_call();
    r.f.early_end = true;
    job(&mut r);
    r.settle();
    assert_eq!(r.spoken(), ["Reported early."]);

    // Its work stays private until the reply says whose it is; then the next helper's report goes.
    let mut r = Rig::on_call();
    r.helper_job("one", "helper-one", "w1");
    r.s.send("typed job");
    r.settle();
    r.spawn("fixture-turn", "helper-two");
    r.child_starts("helper-two", "w2");
    r.finish("fixture-turn");
    r.f.before_reply = Some((true, true, true));
    r.child_ends("helper-one", "w1", "completed", Some("One."));
    r.settle();
    assert!(!r.s.thinking() && !r.s.can_send(), "a report Codex hasn't answered stays its own, even once ended");
    for held in ["Early result.", "Other turn text.", "PRIVATE COMMENTARY"] {
        assert!(r.shown(held).is_none(), "{held}");
    }
    r.child_ends("helper-two", "w2", "completed", Some("Two."));
    r.settle();
    assert_eq!(r.reports(), 1, "the second waits behind it");
    r.release();
    assert_eq!((r.caption("Early result."), r.caption("Other turn text.")), (Some("Helper result"), None));
    assert_eq!(r.texts().iter().filter(|t| **t == "Early result.").count(), 1);
    assert!(r.shown("PRIVATE COMMENTARY").is_none());
    assert_eq!((r.reports(), r.spoken()), (2, vec!["Early result.".to_owned()]));
    assert!(r.last("report:").contains("helper-two") && !r.last("report:").contains("helper-one"));
    r.done("report-2", "Typed result.");
    r.settle();
    assert_eq!(r.spoken().len(), 1);
}

#[test]
fn a_report_stopped_before_its_reply_never_shows() {
    let mut r = Rig::on_call();
    r.f.before_reply = Some((true, true, false));
    job(&mut r);
    r.settle();
    r.s.interrupt();
    r.release();
    assert!(r.has("interrupt:fixture-thread:report-1"));
    let private = |r: &mut Rig| {
        r.delta("report-1", "late", "LATE PRIVATE");
        r.item("item/completed", "report-1", final_item("late-final", "Late stopped final."));
        r.done("report-1", "Late stopped snapshot.");
    };
    private(&mut r);
    r.settle();
    for never in
        ["PRIVATE COMMENTARY", "Early result.", "LATE PRIVATE", "Late stopped final.", "Late stopped snapshot."]
    {
        assert!(r.shown(never).is_none(), "{never}");
    }
    assert_eq!(r.caption("Other turn text."), None, "another turn's text is kept");
    r.delta("other-late", "o", "Unrelated late turn");
    assert!(r.shown("Unrelated late turn").is_some());
    assert_eq!((r.spoken().len(), r.reports()), (0, 1));
}

#[test]
fn stop_silences_a_report_and_costs_it_no_try() {
    let mut r = Rig::on_call();
    r.f.hold_interrupt.insert("report-1".into());
    job(&mut r);
    r.settle();
    r.s.interrupt();
    r.done("report-1", "Completed after Stop.");
    r.settle();
    assert!(r.spoken().is_empty());
    assert_eq!(r.caption("Completed after Stop."), Some("Helper result"));
    r.ask("next", "Next question");
    r.finish("next");
    r.settle();
    assert_eq!(r.reports(), 1, "it counts as reported");

    let mut r = Rig::on_call();
    job(&mut r);
    r.settle();
    for attempt in 1..=3 {
        r.s.interrupt();
        r.pass(6000 * MS);
        assert_eq!((r.reports(), r.spoken().len(), r.s.thinking()), (attempt, 0, false), "held after Stop");
        r.ask(&format!("resume-{attempt}"), &format!("Resume {attempt}"));
        r.finish(&format!("resume-{attempt}"));
        r.settle();
        assert_eq!(r.reports(), attempt + 1);
    }
    r.done("report-4", "Result after three Stops.");
    r.settle();
    assert_eq!(r.spoken(), ["Result after three Stops."]);
}

#[test]
fn a_report_gives_up_after_three_tries() {
    let mut r = Rig::new();
    r.s.send("Typed background task");
    r.settle();
    r.spawn("fixture-turn", "helper-typed");
    r.child_starts("helper-typed", "typed-work");
    r.finish("fixture-turn");
    r.child_ends("helper-typed", "typed-work", "completed", Some("Done."));
    r.settle();
    for (attempt, turn) in ["report-1", "report-2", "report-3"].into_iter().enumerate() {
        assert_eq!(r.reports(), attempt + 1);
        r.f.join_turn = Some(turn);
        r.s.send(&format!("Foreground question {attempt}"));
        r.settle();
        r.done(turn, &format!("Foreground answer {attempt}."));
        r.settle();
    }
    r.pass(10_000 * MS);
    assert_eq!((r.reports(), r.s.thinking(), r.spoken().len()), (3, false, 0));
}
