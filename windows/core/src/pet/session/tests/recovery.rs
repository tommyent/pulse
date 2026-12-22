//! The conversation continues across restarts and a lost server, and never silently becomes a new one (`checkRecovery`).

use super::*;

#[test]
fn relative_reply_links_use_the_full_pet_folder() {
    use crate::pet::links::Link;

    let mut r = Rig::continuing("saved-thread");
    r.s.reopen();
    r.settle();
    r.s.home = r"D:\Moved Documents\codex-pet".into();
    assert_eq!(r.s.folder(), Some("codex-pet"));
    assert_eq!(
        r.s.link_target("notes/today.md", r"C:\Users\me"),
        Some(Link::File(r"D:\Moved Documents\codex-pet\notes\today.md".into()))
    );
}

#[test]
fn opening_the_card_with_nothing_saved_starts_nothing() {
    let mut r = Rig::new();
    r.s.reopen();
    r.settle();
    assert!(r.log.is_empty());
}

#[test]
fn the_saved_conversation_comes_back_with_its_history() {
    let mut r = Rig::continuing("saved-thread");
    r.s.reopen();
    r.s.reopen();
    r.settle();
    assert_eq!((r.count("resume:saved-thread:history"), r.count("thread"), r.count("turn/")), (1, 0, 0));
    assert_eq!(r.s.voice(), VoiceState::Off);
    assert_eq!(
        r.texts()[..6],
        ["What's due today?", "Let me look", "Two bills.", "Talk soon.", "Open my inbox", "Done."]
    );
    let captions: Vec<_> = r.s.messages()[..6].iter().map(|m| m.caption).collect();
    assert_eq!(captions, [None, None, None, Some("After the call"), None, Some("Work result")]);
    assert_eq!(r.s.messages().len(), 7);
    assert!(r.s.messages()[6].role == Role::Note && r.texts()[6].contains("voice call"));
    assert_eq!((r.s.shown_model(), r.s.folder()), (Some("resumed-model"), Some("codex-pet")));
    let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_790_000_000);
    assert_eq!(r.s.conversation_started(), Some(created));
    let mut ids: Vec<_> = r.s.messages().iter().map(|m| m.id).collect();
    ids.dedup();
    assert_eq!(ids.len(), 7, "each bubble has its own ID");

    r.s.send("continue");
    r.settle();
    assert!(r.has("turn/start:continue"));
    assert_eq!(r.texts().last(), Some(&"continue"), "a new message stays below history");
    r.on("saved-thread", "turn/completed", json(r#"{"turn":{"id":"fixture-turn","status":"completed"}}"#));

    let shown = r.s.messages().len();
    r.lose_server();
    assert_eq!(r.s.status(), Some(RECONNECT_NOTE));
    r.s.send("after the server came back");
    r.settle();
    assert!(r.has("resume:saved-thread:reconnect") && r.has("turn/start:after the server came back"));
    assert_eq!((r.count("thread"), r.s.messages().len()), (0, shown + 1));
    assert_eq!((r.s.saved().thread.as_deref(), r.s.status()), (Some("saved-thread"), None));

    assert!(r.s.can_load_earlier(), "a reconnect keeps the older history still to load");
    r.s.load_earlier();
    r.s.load_earlier();
    r.settle();
    assert_eq!((r.texts()[0], r.count("turns:earlier")), ("First thing today", 1));
    assert!(!r.s.can_load_earlier());
}

#[test]
fn a_conversation_that_cannot_be_reopened_stays_saved() {
    for thread in ["missing-thread", "other-thread"] {
        let mut r = Rig::continuing(thread);
        r.s.send("hello");
        r.settle();
        assert!(r.s.status().unwrap().starts_with("Couldn't reopen your last conversation"));
        assert_eq!((r.s.draft.as_str(), r.s.messages().len()), ("hello", 0), "it goes back in the field");
        assert_eq!((r.count("thread"), r.s.thinking()), (0, false), "never a new conversation");
        assert_eq!(r.s.saved().thread.as_deref(), Some(thread));

        r.s.draft = "not sent yet".into();
        r.s.clear();
        assert_eq!((r.s.saved().thread.as_deref(), r.s.shown_model()), (None, None));
        assert_eq!(r.s.draft, "not sent yet", "New conversation keeps unsent text");
        r.s.send("fresh start");
        r.settle();
        assert_eq!((r.count("thread"), r.s.saved().thread.as_deref()), (1, Some("fixture-thread")));
        assert_eq!((r.s.shown_model(), r.s.folder()), (Some("fixture-model"), Some("codex-pet")));
    }
}

#[test]
fn a_message_shares_the_cards_reopen() {
    let mut r = Rig::continuing("saved-thread");
    r.s.reopen();
    r.s.send("during the reopen");
    r.settle();
    assert_eq!((r.count("resume:"), r.has("turn/start:during the reopen")), (1, true));
    assert_eq!(r.texts().last(), Some(&"during the reopen"));
}

#[test]
fn new_conversation_during_a_cold_start_opens_and_saves_nothing() {
    let mut r = Rig::new();
    r.f.slow_start = 600 * MS;
    r.s.send("during startup");
    r.pass(150 * MS);
    r.s.clear();
    r.pass(900 * MS);
    assert_eq!((r.count("thread"), r.count("turn/start"), r.s.saved().thread.as_deref()), (0, 0, None));

    let mut cut = Rig::continuing("saved-thread");
    cut.s.reopen();
    cut.s.clear();
    cut.settle();
    assert_eq!((cut.count("resume:"), cut.s.messages().len()), (0, 0));
}

#[test]
fn a_page_with_nothing_to_show_still_offers_older_history() {
    let mut r = Rig::continuing("tools-only");
    r.s.reopen();
    r.settle();
    assert!(r.s.can_load_earlier() && r.s.messages().is_empty());
}

#[test]
fn the_folder_gets_its_instructions_once() {
    let mut r = Rig::new();
    r.s.send("hello");
    r.settle();
    let file = r._home.0.join("codex-pet/AGENTS.md");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), talk::AGENTS_MD);
    std::fs::write(&file, "mine").unwrap();
    r.lose_server();
    r.s.send("again");
    r.settle();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine", "the person owns it after that");
}

#[test]
fn what_is_saved_reads_back() {
    let saved = Saved {
        thread: Some("t".into()),
        work_model: Some("m".into()),
        work_effort: Some("high".into()),
        thread_work: Some(("t".into(), "high".into())),
        remembered: vec!["a".into(), "b".into()],
    };
    assert_eq!(Saved::from_json(&json(&saved.to_json().to_pretty())), saved);
    assert_eq!(Saved::from_json(&json(&Saved::default().to_json().to_pretty())), Saved::default());
    assert_eq!(
        Saved::from_json(&json(r#"{"thread":7,"rememberedApprovals":"x","threadWork":{"thread":"t"}}"#)),
        Saved::default()
    );
}
