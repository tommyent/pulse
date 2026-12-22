//! Calls and what the voice says (`checkRecording`, `checkTranscripts`, `checkVoiceLifecycle`, `checkVoiceResults`).

use super::*;

fn commentary(id: &str, text: &str) -> Json {
    agent(id, text, Some("commentary"))
}

#[test]
fn the_waveform_button_and_its_cues() {
    let mut r = Rig::new();
    r.s.set_muted(true); // as push-to-talk leaves it after a release
    r.s.toggle_voice();
    assert_eq!((r.s.voice(), r.s.is_recording(), r.s.muted()), (VoiceState::Connecting, false, false));
    r.s.toggle_voice();
    assert_eq!(r.s.voice(), VoiceState::Off, "a second press cancels the connection");
    r.settle();
    assert!(r.cues.is_empty() && r.count("realtime/") == 0, "a cancelled start plays nothing and calls nobody");
    r.s.toggle_voice();
    r.settle();
    assert!(r.s.is_recording());
    r.s.set_muted(true);
    assert!(!r.s.is_recording() && r.s.microphone_paused());
    r.speaking(true);
    assert!(r.s.voice() == VoiceState::Speaking && r.s.microphone_paused(), "playback doesn't unpause it");
    r.s.set_muted(false);
    assert!(r.s.is_recording());
    r.s.toggle_voice();
    r.settle();
    assert_eq!((r.s.voice(), r.s.is_recording(), r.s.microphone_paused()), (VoiceState::Off, false, false));
    assert_eq!(r.cues, [Cue::Start, Cue::End]);
    r.cues.clear();
    r.s.toggle_voice();
    r.s.set_muted(true); // a hold released while the call connects
    assert!(!r.s.microphone_paused(), "a muted connecting call still shows connecting");
    r.settle();
    assert!(r.s.voice() == VoiceState::Live && r.cues.is_empty());
    r.s.toggle_voice();
    r.settle();
    assert_eq!(r.cues, [Cue::End]);
}

#[test]
fn a_blocked_microphone_starts_no_call() {
    let mut r = Rig::new();
    r.s.microphone_allowed = Box::new(|| false);
    r.s.start_voice();
    r.settle();
    assert_eq!((r.s.voice(), r.s.status()), (VoiceState::Off, Some(MICROPHONE_BLOCKED)));
    assert!(r.count("spawn") == 0 && r.count("voice:open") == 0 && r.cues.is_empty());
    r.s.microphone_allowed = Box::new(|| true);
    r.s.start_voice();
    assert_eq!(r.s.status(), None, "the next start clears the notice");
}

#[test]
fn a_call_that_cannot_start_says_why() {
    let mut r = Rig::new();
    r.f.hold_offer = true;
    r.s.start_voice();
    r.settle();
    let call = r.s.attempt;
    r.s.voice_offer(call, Err("Voice is in use elsewhere.".into()));
    r.settle();
    assert_eq!((r.s.voice(), r.s.status()), (VoiceState::Off, Some("Voice is in use elsewhere.")));
    assert_eq!(r.count("realtime/"), 0);
}

#[test]
fn text_and_voice_share_one_server_and_conversation() {
    let mut r = Rig::new();
    r.s.send("first");
    r.s.start_voice();
    r.settle();
    assert_eq!((r.count("spawn"), r.count("thread"), r.s.voice()), (1, 1, VoiceState::Live));
}

#[test]
fn calls_never_overlap() {
    let mut r = Rig::on_call();
    r.s.stop_voice();
    r.s.start_voice();
    r.settle();
    r.settle();
    assert_eq!(r.s.voice(), VoiceState::Live, "an ended call's late close doesn't end the next");
    let calls: Vec<_> = r.log.iter().filter(|l| l.starts_with("realtime/")).collect();
    assert_eq!(calls, ["realtime/start", "realtime/stop", "realtime/closed", "realtime/start"]);

    // A close that never comes fails the next call visibly.
    r.f.keep_calls_open = true;
    r.s.stop_voice();
    r.s.start_voice();
    r.pass(Duration::from_secs(4));
    assert_eq!(r.s.voice(), VoiceState::Off);
    assert_eq!(r.s.status(), Some("The last call is still closing. Try again in a moment."));
    // Its late close frees the next.
    r.f.keep_calls_open = false;
    r.notify("thread/realtime/closed", json(r#"{"reason":"requested"}"#));
    r.call();
}

#[test]
fn the_servers_end_of_a_call_ends_it_here() {
    let mut r = Rig::on_call();
    r.notify("thread/realtime/closed", json(r#"{"reason":"error"}"#));
    r.settle();
    assert_eq!((r.s.voice(), r.has("voice:close"), r.count("realtime/stop")), (VoiceState::Off, true, 0));
    r.call();
    r.notify("thread/realtime/error", json(r#"{"message":"fixture call error"}"#));
    r.settle();
    assert_eq!((r.s.voice(), r.s.status()), (VoiceState::Off, Some("fixture call error")));
}

#[test]
fn a_prompt_during_a_call_is_announced() {
    let ask = r#"{"id":1,"method":"item/commandExecution/requestApproval","params":{"threadId":"fixture-thread","turnId":"u","itemId":"x","command":"dir","cwd":"C:\\work"}}"#;
    let question = r#"{"id":2,"method":"item/tool/requestUserInput","params":{"threadId":"fixture-thread","turnId":"u","itemId":"q","questions":[{"id":"q1","header":"Mail","question":"Retry?","options":[{"label":"Yes","description":""},{"label":"No","description":""}]}]}}"#;
    let mut r = Rig::on_call();
    r.cues.clear();
    r.s.line(ask);
    r.s.line(question);
    r.settle();
    assert_eq!(r.spoken(), ["Codex is asking for your OK in a window on your screen."], "once, for the one shown");
    let open = r.s.prompt().unwrap().serial;
    r.s.decide(open, Decision::Deny);
    r.settle();
    assert_eq!(r.spoken()[1..], ["Codex has a question for you in a window on your screen."]);
    assert_eq!(r.cues, [Cue::Attention, Cue::Attention]);
    let open = r.s.prompt().unwrap().serial;
    r.s.answer(open, &[("q1".into(), "Yes".into())]);
    r.s.stop_voice();
    r.s.line(&ask.replace("\"id\":1", "\"id\":3"));
    r.settle();
    assert_eq!((r.spoken().len(), r.cues.len()), (2, 3), "with no call a prompt is only the window");
}

#[test]
fn a_helper_dying_as_its_devices_open_is_retried_once() {
    let mut r = Rig::new();
    r.f.die_next = true;
    r.s.start_voice();
    r.pass(1000 * MS);
    assert_eq!((r.count("realtime/start"), r.s.voice(), r.s.status()), (2, VoiceState::Live, None));
    r.s.stop_voice();
    r.settle();

    // It dies on the retry too: that is said.
    r.f.die_next = true;
    r.s.start_voice();
    r.pass(100 * MS);
    r.f.die_next = true;
    r.pass(1000 * MS);
    assert_eq!((r.count("realtime/start"), r.s.voice()), (4, VoiceState::Off));
    assert_eq!(r.s.status(), Some("The voice helper stopped."));

    // New conversation, ending the call and a lost server each cancel a waiting retry.
    for cancel in [Session::clear as fn(&mut Session), Session::stop_voice, |s| s.server_closed()] {
        let mut r = Rig::new();
        r.f.die_next = true;
        r.s.start_voice();
        r.pass(100 * MS);
        assert_eq!(r.s.voice(), VoiceState::Off, "it died, and its retry waits");
        cancel(&mut r.s);
        r.pass(700 * MS);
        assert_eq!((r.count("realtime/start"), r.s.voice()), (1, VoiceState::Off));
    }
}

#[test]
fn what_finished_while_away_opens_the_next_call_once() {
    let mut r = Rig::on_call();
    r.redial();
    r.s.stop_voice();
    r.settle();
    r.delegate("away-work", "Build the harbor page");
    r.item("item/completed", "away-work", final_item("early", "Still building the harbor page."));
    r.delegate("away-running", "Check the weather");
    r.result("away-running", "It's sunny.");
    let harbor = vec![final_item("done", "A helper finished harbor.html.")];
    r.finish_with("away-work", "completed", harbor.clone());
    r.finish_with("away-work", "completed", harbor.clone());
    r.delegate("away-failed", "Book a table");
    r.finish_with("away-failed", "failed", vec![final_item("no", "Couldn't book.")]);
    r.turn_starts("away-flush");
    r.item("item/started", "away-flush", user("u-flush", &flush("The user just ended their realtime session.")));
    r.finish_with("away-flush", "completed", vec![final_item("ack", "Handoff received.")]);

    r.s.start_voice();
    r.s.stop_voice(); // cancelled before its start is sent
    r.settle();
    r.f.reject_call = true;
    r.s.start_voice();
    r.settle();
    assert_eq!((r.s.voice(), r.s.status()), (VoiceState::Off, Some("fixture rejection")));
    r.s.start_voice();
    r.settle();
    assert_eq!(r.s.voice(), VoiceState::Live, "a refused start leaves no close to wait for");
    let away = r.last("away:").to_owned();
    assert!(away.starts_with("While the owner was away") && away.contains(r#"- "A helper finished harbor.html.""#));
    assert_eq!(away.matches("harbor.html").count(), 1, "{away}");
    for never in ["Still building", "It's sunny", "Couldn't book", "Handoff received"] {
        assert!(!away.contains(never), "{never}");
    }

    let live = vec![final_item("live", "Your calendar is open.")];
    r.delegate("live-work", "Open my calendar");
    r.finish_with("live-work", "completed", live.clone());
    r.s.stop_voice();
    r.finish_with("away-work", "completed", harbor);
    r.finish_with("live-work", "completed", live);
    r.call();
    assert_eq!(r.last("away:"), "", "one call only, and never what a call was there for");
}

#[test]
fn a_start_with_no_answer_may_have_opened_a_call() {
    let mut r = Rig::on_call();
    r.s.stop_voice();
    r.settle();
    r.delegate("away-work", "Build it");
    r.done("away-work", "Built.");
    r.f.silent_call = true;
    r.s.start_voice();
    r.pass(Duration::from_secs(31));
    assert_eq!(r.s.status(), Some("Codex did not answer thread/realtime/start in time"));
    assert_eq!(r.count("realtime/stop"), 2, "so it is stopped");
    r.call();
    assert_eq!(r.last("away:"), "", "and what it was told may have been heard");
}

#[test]
fn transcripts_keep_whole_bubbles_as_they_interleave() {
    let mut r = Rig::on_call();
    let start = r.s.messages().len();
    let segment = |id: &str, role: &str, text: &str| {
        let item =
            [("id", id.into()), ("type", "transcriptSegment".into()), ("role", role.into()), ("text", text.into())];
        obj([("item", obj(item))])
    };
    let delta = |id: &str, text: &str| obj([("itemId", id.into()), ("delta", text.into())]);
    let (begun, more, ended) =
        ("thread/realtime/item/started", "thread/realtime/item/transcript/delta", "thread/realtime/item/completed");
    r.delegate("voice-turn", "How are you?");
    r.notify(begun, segment("spoken", "assistant", ""));
    r.notify(more, delta("spoken", "Doing great—"));
    r.notify("thread/realtime/transcript/delta", json(r#"{"role":"assistant","delta":"Doing great—"}"#));
    r.delta("voice-turn", "background", "Background answer");
    r.notify(begun, segment("question", "user", ""));
    r.notify(more, delta("question", "Where is "));
    r.notify(begun, segment("question", "user", "")); // repeated: it erases nothing
    r.notify(more, delta("spoken", "ready whenever you are."));
    r.item("item/completed", "voice-turn", agent("background", "Background answer", None));
    r.finish_with("voice-turn", "completed", vec![]);
    r.notify(ended, segment("spoken", "assistant", "Doing great—ready whenever you are."));
    r.notify(more, delta("question", "Downloads?"));
    assert!(r.shown("Where is Downloads?").unwrap().live);
    r.notify(ended, segment("question", "user", "Where is Downloads?"));
    r.notify(ended, segment("question", "user", "Where is Downloads?"));
    let bubbles = &r.s.messages()[start..];
    let texts: Vec<_> = bubbles.iter().map(|m| (m.text.as_str(), m.caption, m.live)).collect();
    let expected = [
        ("Doing great—ready whenever you are.", None, false),
        ("Where is Downloads?", None, false),
        ("Background answer", Some("Work result"), false),
    ];
    assert_eq!(texts, expected);
    let id = bubbles[0].id;
    r.notify(ended, segment("spoken", "assistant", "Doing great!"));
    assert_eq!((r.s.messages()[start].id, r.texts()[start]), (id, "Doing great!"), "final text replaces its bubble");
    r.notify("thread/realtime/closed", obj([]));
    r.item("item/completed", "voice-turn", agent("background", "Background answer", None));
    assert_eq!((r.s.messages().len(), r.caption("Background answer")), (start + 3, Some("Work result")));

    r.turn_starts("text-turn");
    r.delta("text-turn", "one", "First");
    r.delta("text-turn", "two", "Second");
    r.item("item/completed", "text-turn", agent("one", "First complete", None));
    r.item("item/completed", "text-turn", agent("two", "Second complete", None));
    assert_eq!(r.texts()[start + 3..], ["First complete", "Second complete"]);
}

#[test]
fn only_a_finished_turns_result_is_spoken_and_once() {
    let mut r = Rig::on_call();
    r.ask("todo", "Make a to-do app");
    r.item("item/completed", "todo", commentary("note", "The app will save each change first."));
    r.result("todo", "todo.html is in your pet folder.");
    r.settle();
    assert!(r.spoken().is_empty() && r.shown("The app will save each change first.").is_none());
    assert_eq!(r.caption("todo.html is in your pet folder."), Some("Work result"));
    r.said("Where did you put it?"); // asked again while it works, into the same turn
    r.delegate_into("todo", "Where did you put it?");
    r.finish("todo");
    r.finish("todo");
    r.settle();
    assert_eq!(r.spoken(), ["todo.html is in your pet folder."]);

    for (turn, status) in [("broken", "failed"), ("stopped", "interrupted")] {
        r.ask(turn, "Fix it");
        r.result(turn, &format!("Half {turn}."));
        r.finish_as(turn, status);
    }
    r.ask("bem", "Check");
    let private = agent("a", "[ANALYSIS] thinking it over", None);
    let ready = agent("f", "[FINAL] Ready.", None);
    r.item("item/completed", "bem", private.clone());
    r.item("item/completed", "bem", ready.clone());
    r.finish_with("bem", "completed", vec![private, ready]);
    let question = |id: &str, text: &str| with(final_item(id, text), "questions", json(r#"[{"title":"Name"}]"#));
    r.ask("ask", "Rename it");
    r.finish_with("ask", "completed", vec![question("q", "Which name should it have?")]);
    let long = "word ".repeat(1000);
    for (turn, text) in [("long", long.as_str()), ("refused", "Refuse this."), ("after", "After a refusal.")] {
        r.ask(turn, &format!("Please {turn}"));
        r.done(turn, text);
    }
    r.settle();
    let pointer = "Codex has a question for you in the pet chat.";
    let expected = ["Ready.", pointer, "Codex's answer is in the pet chat.", "Refuse this.", "After a refusal."];
    assert_eq!(r.spoken()[1..], expected);
    for text in ["Half broken.", "Half stopped.", "Which name should it have?", &long, "Refuse this."] {
        assert_eq!(r.caption(text), Some("Work result"), "every result shows, spoken or not");
    }
    assert!(!r.texts().iter().any(|t| t.starts_with("[ANALYSIS]")));

    // The finished turn's own items decide.
    let before = r.spoken().len();
    r.ask("only", "Anything new?");
    r.finish_with("only", "completed", vec![final_item("o", "Only in the finished turn.")]);
    assert_eq!(r.caption("Only in the finished turn."), Some("Work result"));
    r.ask("changed", "Check the folder");
    r.item("item/completed", "changed", final_item("c", "Stale streamed answer."));
    r.finish_with("changed", "completed", vec![question("c", "Which folder?")]);
    assert!(r.shown("Which folder?").is_some() && r.shown("Stale streamed answer.").is_none());
    r.ask("emptied", "Anything else?");
    r.item("item/completed", "emptied", final_item("e", "Old streamed answer."));
    r.finish_with("emptied", "completed", vec![commentary("n", "Still checking.")]);
    r.settle();
    assert_eq!(r.spoken()[before..], ["Only in the finished turn.", pointer], "no result says nothing");
    assert!(r.shown("Old streamed answer.").is_some());
}

#[test]
fn new_speech_supersedes_an_answer_not_yet_spoken() {
    let mut r = Rig::on_call();
    r.ask("older", "Build the page");
    r.result("older", "The page is built.");
    r.begin("Actually, make it blue"); // still being transcribed
    r.finish("older");
    r.settle();
    assert!(r.spoken().is_empty() && r.shown("The page is built.").is_some());

    // Both orders of a request and its transcript keep its answer; repeats change nothing.
    let id = r.begin("Name it index");
    r.delegate("a", "Name it index");
    r.heard(&id, "Name it index", true);
    r.done("a", "Named index.html.");
    r.delegate("b", "Add a footer");
    let id = r.begin("Add a footer");
    r.heard(&id, "Add a footer", true);
    r.done("b", "Footer added.");
    let id = r.said("Say hi");
    r.delegate("c", "Say hi");
    r.heard(&id, "Say hi", true);
    r.heard(&id, "", false);
    r.done("c", "Hi!");
    r.ask("steer", "First part");
    r.said("Second half");
    r.delegate_into("steer", "Second half");
    r.delegate_into("steer", "First part"); // a late repeat of the older request
    r.done("steer", "Both parts done.");
    r.settle();
    assert_eq!(r.spoken(), ["Named index.html.", "Footer added.", "Hi!", "Both parts done."]);
    r.ask("dup", "Check the weather");
    r.said("Never mind");
    r.delegate_into("dup", "Check the weather");
    r.done("dup", "Sunny.");
    let oven = r.said("Check the oven");
    r.delegate("oven", "Check the oven");
    r.result("oven", "The oven is off.");
    r.said("Never mind that");
    r.heard(&oven, "Check the oven", true);
    r.finish("oven");
    r.settle();
    assert_eq!(r.spoken().len(), 4, "a repeat never makes a superseded request current again");
}

#[test]
fn a_result_never_reaches_a_call_that_did_not_ask() {
    let mut r = Rig::on_call();
    r.ask("typed-after", "Do X");
    r.s.send("never mind, I'll type");
    r.settle();
    r.done("typed-after", "X is done.");
    r.finish("fixture-turn");
    r.ask("old-call", "Slow work");
    r.s.stop_voice();
    r.result("old-call", "Finished after hanging up.");
    assert_eq!(r.caption("Finished after hanging up."), Some("After the call"));
    r.call();
    r.finish("old-call");
    r.ask("hung-up", "Long job");
    r.s.stop_voice();
    r.done("hung-up", "Done with no call open.");
    r.call();
    r.said("Wrap it up");
    r.turn_starts("flush"); // a handoff landing in this call, its words ones just said
    r.item("item/started", "flush", user("u-flush", &flush("Wrap it up")));
    r.done("flush", "Acknowledged.");
    r.settle();
    assert!(r.spoken().is_empty(), "{:?}", r.spoken());

    // In the same instant: finishing just before a hang-up is spoken, just after is not.
    r.ask("before", "One last job");
    r.done("before", "Spoken as it finished.");
    r.s.stop_voice();
    r.call();
    r.ask("after", "Another job");
    r.result("after", "Never spoken.");
    r.s.stop_voice();
    r.finish("after");
    r.call();
    assert_eq!(r.spoken(), ["Spoken as it finished."]);

    r.ask("previous", "Old slow request");
    r.redial();
    r.delegate_into("previous", "Old slow request"); // its repeat lands in the new call
    r.done("previous", "Previous call result.");
    r.said("Old question with queued handoff");
    r.redial();
    r.delegate("delayed", "Old question with queued handoff"); // first handed over where it was never heard
    r.done("delayed", "Old first handoff.");
    r.said("Tell me about the weather");
    r.delegate("reworded", "Check the weather forecast");
    r.done("reworded", "Reworded result.");
    r.ask("cleared", "Last thing");
    r.result("cleared", "Never after New conversation.");
    r.s.clear();
    r.finish("cleared");
    r.settle();
    assert_eq!(r.spoken().len(), 1, "{:?}", r.spoken());
}

#[test]
fn a_typed_turn_the_voice_asks_into_answers_the_voice() {
    let mut r = Rig::on_call();
    r.turn_starts("mixed");
    r.delta("mixed", "f-mixed", "Working on");
    assert!(r.caption("Working on").is_none() && r.shown("Working on").unwrap().live);
    r.said("And also this");
    r.delegate_into("mixed", "And also this");
    r.done("mixed", "Both are done.");
    r.settle();
    assert_eq!(r.caption("Both are done."), Some("Work result"));
    assert_eq!(r.texts().iter().filter(|t| **t == "Both are done.").count(), 1, "marked in place");
    assert_eq!(r.spoken(), ["Both are done."]);
}

#[test]
fn only_words_count_and_each_utterance_keeps_its_place_in_line() {
    let mut r = Rig::on_call();
    let first = r.said("Repeat this question");
    r.said("Repeat this question");
    r.heard(&first, "Repeat this question", true);
    r.delegate("same", "Repeat this question");
    r.done("same", "Answer to the latest one.");
    r.ask("noise", "Tidy the inbox");
    r.result("noise", "Inbox tidied.");
    r.heard("cough", "", false);
    r.heard("cough", "  ", true);
    r.finish("noise");
    r.heard("solo", "Plan the trip", true); // only its completion arrives
    r.delegate("solo", "Plan the trip");
    r.done("solo", "Trip planned.");
    r.settle();
    assert_eq!(r.spoken(), ["Answer to the latest one.", "Inbox tidied.", "Trip planned."]);

    r.heard("early", "", false);
    r.delegate("early", "First question");
    r.ask("newer", "Newer question");
    r.heard("early", "First question", true);
    r.done("newer", "Answer to the newer question.");
    r.done("early", "Answer to the older question.");
    r.heard("gap", "", false);
    r.delegate("gap", "Second thought");
    r.s.send("I'll type it instead");
    r.pass(150 * MS);
    r.heard("gap", "Second thought", true); // its words arrive after the typing
    r.done("gap", "Answer to the second thought.");
    r.settle();
    assert_eq!(r.spoken()[3..], ["Answer to the newer question."], "late words never jump the line");
}

#[test]
fn nothing_is_spoken_before_the_call_is_live() {
    let mut r = Rig::new();
    r.f.hold_devices = true;
    r.s.start_voice();
    r.settle();
    assert!(r.s.voice() == VoiceState::Connecting && r.s.realtime_active);
    r.ask("early", "A request before the devices are ready");
    r.done("early", "Too early to say.");
    r.settle();
    assert!(r.spoken().is_empty());
}
