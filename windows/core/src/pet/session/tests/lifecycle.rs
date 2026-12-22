//! Turns, Stop, New conversation, the server's life and the idle stop (`checkLifecycle`, `checkIdleStop`, `checkStartup`).

use super::*;

#[test]
fn stop_interrupts_the_active_turn_by_its_id() {
    let mut r = Rig::new();
    r.s.send("offline fixture");
    r.settle();
    assert!(r.s.thinking());
    assert_eq!(r.s.activity()[0].label, "Thinking");
    r.s.interrupt();
    r.settle();
    assert!(r.has("interrupt:fixture-thread:fixture-turn"));
    assert!(!r.s.thinking());
    assert_eq!(r.s.status(), None);
}

#[test]
fn a_refused_message_goes_back_in_the_empty_field() {
    let mut r = Rig::new();
    r.s.send("first");
    r.settle();
    assert!(r.s.can_send(), "typing joins the pet's own running turn");
    r.finish("fixture-turn");
    let shown = r.s.messages().len();
    r.s.send("fixture refuses this");
    r.settle();
    assert_eq!(r.s.draft, "fixture refuses this");
    assert_eq!((r.s.messages().len(), r.s.status(), r.s.thinking()), (shown, Some("fixture refusal"), false));
    r.s.draft = "next thought".into();
    r.s.send("fixture refuses this");
    r.settle();
    assert_eq!(r.s.draft, "next thought", "newer text is never replaced");
    assert_eq!(r.s.messages().len(), shown + 1, "so the refused message stays shown");
}

#[test]
fn work_the_voice_handed_over_shows_its_results_once_and_no_progress() {
    let mut r = Rig::new();
    r.s.send("first");
    r.settle();
    r.finish("fixture-turn");
    r.notify("thread/realtime/started", obj([]));
    r.turn_starts("fixture-turn");
    assert!(r.s.thinking(), "work the voice delegated shows as running");
    r.s.interrupt();
    r.settle();
    assert!(!r.s.thinking() && r.count("interrupt:") == 1);

    r.delegate("background", "Check my flights");
    assert!(!r.s.can_send(), "a turn the voice started stays its own: Send waits for it");
    r.notify("thread/realtime/closed", obj([]));
    let before = r.s.messages().len();
    r.result("background", "Finished after the call");
    r.result("background", "Finished after the call");
    assert_eq!(r.s.messages().len(), before + 1);
    assert_eq!(r.caption("Finished after the call"), Some("After the call"));
    r.finish("background");
    assert!(r.s.can_send());

    // A call's work ending after it, behind a newer typed turn.
    r.notify("thread/realtime/started", obj([]));
    r.delegate("tabs", "Bring Frontier forward");
    r.notify("thread/realtime/closed", obj([]));
    let before = r.s.messages().len();
    r.delta("tabs", "progress", "I found both flight tabs");
    r.item("item/completed", "tabs", agent("progress", "I found both tabs; opening one.", Some("commentary")));
    assert_eq!(r.s.messages().len(), before, "a call's progress notes stay out after it");
    r.turn_starts("typed");
    r.delta("typed", "t1", "Typed answer");
    let typed = r.shown("Typed answer").unwrap();
    assert!(typed.live && typed.caption.is_none(), "a typed turn streams as usual");
    r.result("tabs", "Frontier is in front.");
    r.result("tabs", "Frontier is in front.");
    assert_eq!(r.texts().iter().filter(|t| **t == "Frontier is in front.").count(), 1);
    assert_eq!(r.caption("Frontier is in front."), Some("After the call"));
    r.item("item/completed", "typed", agent("t1", "Typed answer, complete", None));
    assert_eq!(r.caption("Typed answer, complete"), None);

    // Codex's end-of-call handoff, and a request that only starts after the call.
    r.turn_starts("flush");
    r.item("item/started", "flush", user("u-flush", &flush("The user just ended their realtime session.")));
    r.delta("flush", "bye", "You're");
    r.item("item/completed", "flush", agent("bye", "You're welcome.", None));
    assert_eq!(r.caption("You're welcome."), Some("After the call"), "an unknown phase counts as final");
    r.finish("flush");
    r.delegate("late", "Book the Frontier flight");
    r.item("item/completed", "late", agent("late-1", "Opening the booking page", Some("commentary")));
    r.result("late", "It's ready for you to confirm.");
    assert!(r.shown("Opening the booking page").is_none());
    assert_eq!(r.caption("It's ready for you to confirm."), Some("After the call"));
}

#[test]
fn failures_retries_and_waiting_are_said() {
    let mut r = Rig::new();
    r.s.send("first");
    r.settle();
    r.finish("fixture-turn");
    r.turn_starts("failing");
    r.notify(
        "turn/completed",
        json(r#"{"turn":{"id":"failing","status":"failed","error":{"message":"fixture failure"}}}"#),
    );
    assert_eq!((r.s.status(), r.s.thinking()), (Some("fixture failure"), false));
    let status = |flags: &str| json(&format!(r#"{{"status":{{"type":"active","activeFlags":[{flags}]}}}}"#));
    r.notify("thread/status/changed", status(r#""waitingOnApproval""#));
    assert!(r.s.waiting_on_you());
    r.notify("thread/status/changed", status(""));
    assert!(!r.s.waiting_on_you());

    let retry = json(r#"{"turnId":"fixture-turn","error":{"message":"Reconnecting 1/5"},"willRetry":true}"#);
    r.turn_starts("fixture-turn");
    r.notify("error", retry.clone());
    assert!(r.s.thinking() && r.s.status() == Some("Reconnecting 1/5"), "a turn Codex is retrying keeps running");
    r.finish("fixture-turn");
    assert!(r.s.status().is_none() && !r.s.thinking(), "a retry that succeeds clears its status");
    r.turn_starts("fixture-turn");
    r.notify("error", retry);
    r.s.interrupt();
    r.settle();
    assert!(!r.s.thinking() && r.count("interrupt:") == 1, "Stop still interrupts a turn Codex is retrying");
    r.turn_starts("final");
    r.notify("error", json(r#"{"error":{"message":"Out of retries"},"willRetry":false}"#));
    assert!(!r.s.thinking() && r.s.status() == Some("Out of retries"));
}

#[test]
fn an_older_turns_end_never_ends_newer_work() {
    let mut r = Rig::new();
    r.s.send("first");
    r.settle();
    r.turn_starts("newer");
    r.finish("fixture-turn");
    assert!(r.s.thinking());
    r.finish("newer");
    assert!(!r.s.thinking());
}

#[test]
fn stop_and_new_conversation_leave_no_stale_work() {
    let mut r = Rig::new();
    r.s.send("first");
    r.settle();
    r.finish("fixture-turn");
    r.turn_starts("unknown-turn"); // the stand-in refuses to interrupt it
    r.s.interrupt();
    r.s.clear();
    r.settle();
    assert_eq!(r.s.status(), None, "an old conversation's failed Stop never reports in the new one");
    let threads = r.count("thread");
    r.s.send("queued before New conversation");
    r.s.clear();
    r.settle();
    assert!(r.count("thread") == threads && !r.s.thinking(), "and creates no thread");
    r.s.send("stopped early");
    r.s.interrupt();
    r.settle();
    assert!(!r.has("turn/start:stopped early") && !r.s.thinking(), "Stop before the turn reaches Codex sends nothing");

    r.s.send("slow acknowledgement");
    r.pass(50 * MS);
    assert!(r.has("turn/start:slow acknowledgement"));
    r.s.interrupt();
    r.s.send("after stop");
    r.pass(MINUTE / 60);
    let order: Vec<_> = r.log.iter().filter(|l| l.starts_with("turn/start") || l.starts_with("interrupt")).collect();
    assert_eq!(
        order[order.len() - 3..],
        ["turn/start:slow acknowledgement", "interrupt:fixture-thread:fixture-turn", "turn/start:after stop"]
    );
}

#[test]
fn losing_the_server_mid_request_fails_once_and_the_next_message_reconnects() {
    let mut r = Rig::new();
    r.s.send("slow acknowledgement");
    r.pass(50 * MS);
    r.lose_server();
    assert_eq!((r.s.thinking(), r.s.status()), (false, Some(RECONNECT_NOTE)));
    assert!(r.shown("slow acknowledgement").is_some(), "it may have been delivered, so it stays");
    r.s.send("after the server came back");
    r.settle();
    assert!(r.has("resume:fixture-thread:reconnect") && r.has("turn/start:after the server came back"));
    assert_eq!((r.count("thread"), r.count("spawn")), (1, 2));
}

#[test]
fn a_request_with_no_answer_times_out() {
    let mut r = Rig::new();
    r.f.start_delay = MINUTE;
    r.s.send("hello");
    r.pass(Duration::from_secs(31));
    assert_eq!(r.s.status(), Some("Codex did not answer thread/start in time"));
    assert_eq!((r.s.draft.as_str(), r.s.thinking()), ("hello", false));
    r.pass(MINUTE);
    assert_eq!(r.s.saved().thread, None, "its late answer opens nothing");
}

#[test]
fn a_server_that_cannot_start_says_why() {
    let mut r = Rig::new();
    r.s.send("hello");
    assert!(r.s.drain().contains(&Do::StartServer));
    r.s.server_failed(Failure::NotInstalled);
    assert_eq!(r.s.status(), Some("Codex CLI not found (install codex, then sign in)"));
    assert_eq!((r.s.draft.as_str(), r.s.messages().len(), r.s.thinking()), ("hello", 0, false));
    // It dies while starting: the same, and the next message tries again.
    r.f.slow_start = MINUTE;
    r.s.send("hello");
    r.pass(50 * MS);
    r.lose_server();
    assert_eq!(r.s.status(), Some("Codex app-server connection closed"));
    r.f.slow_start = Duration::ZERO;
    r.s.send("again");
    r.settle();
    assert!(r.has("turn/start:again"));
}

#[test]
fn a_hidden_pet_finishes_its_work_then_stops_the_server_quietly() {
    let mut r = Rig::new();
    r.s.send("work before hiding");
    r.settle();
    r.s.set_hidden(true);
    r.pass(Duration::from_secs(5));
    assert!(r.running, "running work keeps the server");
    r.notify(
        "turn/completed",
        json(r#"{"turn":{"id":"fixture-turn","status":"failed","error":{"message":"fixture hidden failure"}}}"#),
    );
    r.pass(Duration::from_secs(3));
    assert!(!r.running);
    assert_eq!(r.s.status(), Some("fixture hidden failure"), "no notice of its own");
    r.s.set_hidden(false);
    r.s.send("after showing again");
    r.settle();
    assert_eq!(r.count("resume:fixture-thread:reconnect"), 1);
    r.finish("fixture-turn");

    r.s.send("fixture refuses this");
    r.s.set_hidden(true);
    r.flush();
    assert!(r.running, "a message on its way keeps the server");
    r.pass(Duration::from_secs(3));
    assert_eq!(r.s.draft, "fixture refuses this");
    assert!(!r.running, "and its refusal, with nothing after it, lets it stop");

    // Hidden while Codex is still starting: stopped once it has started.
    r.s.set_hidden(false);
    r.f.slow_start = Duration::from_secs(5);
    r.s.load_work_models();
    r.pass(50 * MS);
    r.s.set_hidden(true);
    r.pass(Duration::from_secs(4));
    assert!(r.running);
    r.pass(Duration::from_secs(4));
    assert!(!r.running);
}

#[test]
fn a_closed_card_stops_a_quiet_server_after_five_minutes() {
    let mut r = Rig::new();
    r.s.send("hello");
    r.settle();
    r.finish("fixture-turn");
    r.pass(10 * MINUTE);
    assert!(r.running, "an open card keeps Codex however long it's quiet");
    r.s.set_card_open(false);
    r.pass(4 * MINUTE);
    r.s.set_card_open(true);
    r.s.set_card_open(false);
    r.pass(4 * MINUTE);
    assert!(r.running, "opening the card starts the quiet over");

    r.s.start_voice();
    r.pass(10 * MINUTE);
    assert!(r.running && r.s.voice() == VoiceState::Live, "a call keeps Codex");
    r.s.stop_voice();
    let shown = r.s.messages().len();
    r.pass(4 * MINUTE);
    assert!(r.running, "the quiet counts from the call's end");
    r.pass(2 * MINUTE);
    assert!(!r.running && r.s.status().is_none() && r.s.messages().len() == shown, "an idle stop is no news");
    assert_eq!(r.s.next_deadline(), None, "and nothing keeps waking Pulse");

    r.s.send("after idle");
    r.settle();
    assert_eq!((r.count("resume:fixture-thread:reconnect"), r.count("thread")), (1, 1));

    r.spawn("fixture-turn", "idle-helper");
    r.child_starts("idle-helper", "ih-work");
    r.finish("fixture-turn");
    r.pass(10 * MINUTE);
    assert!(r.running && r.s.helpers_working() == 1, "a running helper keeps Codex");
    r.child_ends("idle-helper", "ih-work", "completed", Some("Done."));
    r.pass(10 * MINUTE);
    assert!(r.running && r.reports() == 1, "a report on its way keeps Codex");
    r.done("report-1", "A helper finished.");
    r.pass(4 * MINUTE);
    assert!(r.running);
    r.pass(2 * MINUTE);
    assert!(!r.running);
}

#[test]
fn a_conversation_not_yet_on_disk_keeps_the_server() {
    let mut r = Rig::on_call();
    r.s.set_card_open(false);
    r.s.stop_voice();
    r.pass(10 * MINUTE);
    assert!(r.running);
    r.s.send("first words");
    r.settle();
    r.finish("fixture-turn");
    r.pass(6 * MINUTE);
    assert!(!r.running, "once it has a turn, Codex stops");
}

#[test]
fn prompts_reach_the_person_and_answers_reach_codex() {
    let mut r = Rig::new();
    r.s.send("first");
    r.settle();
    let ask = |id: &str| {
        json(&format!(
            r#"{{"id":{id},"method":"item/commandExecution/requestApproval","params":{{"threadId":"fixture-thread","turnId":"fixture-turn","itemId":"x","command":"echo hi","cwd":"C:\\work"}}}}"#
        ))
    };
    r.s.line(&wire(&ask("900")));
    r.s.line(&wire(&ask("\"second\"")));
    let first = r.s.prompt().unwrap().serial;
    r.s.decide(first, Decision::Allow);
    r.flush();
    assert!(r.has(r#"answer:900:{"decision": "accept"}"#), "{:?}", r.all("answer:"));
    let second = r.s.prompt().unwrap().serial;
    assert_ne!(first, second, "one prompt at a time, each its own");
    r.s.decide(first, Decision::Allow);
    r.flush();
    assert_eq!(r.count("answer:"), 1, "a late answer reaches nothing else");
    r.s.interrupt();
    r.flush();
    assert!(r.has(r#"answer:"second":{"decision": "cancel"}"#), "Stop answers what is left: {:?}", r.all("answer:"));
    assert!(r.s.prompt().is_none());
    r.s.line(r#"{"id":"odd","method":"unknown/request","params":{}}"#);
    r.flush();
    assert!(r.last("answer:\"odd\":").contains("-32000"));

    r.s.line(&wire(&ask("901")));
    r.lose_server();
    assert!(r.s.prompt().is_none(), "a lost server takes its prompt with it");
}
