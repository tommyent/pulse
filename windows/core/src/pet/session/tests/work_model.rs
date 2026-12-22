//! The work model and the helpers' effort (`checkWorkModel`, the effort cases of `checkHelperRaces` and
//! `checkAuditFixes`, `checkThreadTrims`).

use super::*;

fn picked(model: Option<&str>, effort: Option<&str>) -> Saved {
    Saved { work_model: model.map(Into::into), work_effort: effort.map(Into::into), ..Saved::default() }
}

fn choice(r: &Rig) -> (Option<&str>, Option<&str>) {
    (r.s.saved().work_model.as_deref(), r.s.saved().work_effort.as_deref())
}

fn choose(r: &mut Rig, model: &str, effort: &str) {
    r.s.choose_work(model, effort);
    r.settle();
    assert!(!r.s.choosing_work());
}

#[test]
fn before_a_conversation_a_choice_is_kept_and_nothing_is_made_up() {
    let mut r = Rig::new();
    r.s.load_work_models();
    r.settle();
    let ids: Vec<_> = r.s.work_models().iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["fixture-model", "fast-model", "team-model", "plain-model"]);
    assert_eq!((r.s.shown_model(), r.s.shown_effort(), r.count("thread")), (None, None, 0));
    choose(&mut r, "fast-model", "high");
    assert_eq!((choice(&r), r.s.shown_model()), ((Some("fast-model"), Some("high")), Some("fast-model")));
    assert_eq!(r.s.next_split(), None, "a model without helpers previews no split");
    for (effort, split) in [("high", Some("medium")), ("low", None), ("medium", None)] {
        choose(&mut r, "team-model", effort);
        assert_eq!(r.s.next_split(), split.map(|talk| (talk.into(), effort.into())));
        assert_eq!(r.s.helper_effort(), None, "a preview, never an applied split");
    }
    choose(&mut r, "fast-model", "high");
    assert_eq!(r.count("settings:"), 0);
    r.s.send("first task");
    r.settle();
    assert!(r.has("start:fast-model:high:high"));
    assert_eq!((r.s.shown_model(), r.s.shown_effort()), (Some("fast-model"), Some("high")));
}

#[test]
fn offered_choices_switch_one_at_a_time_and_are_kept_once_accepted() {
    let mut r = Rig::with(picked(Some("fast-model"), Some("high")));
    r.s.send("first task");
    r.settle();
    r.finish("fixture-turn");
    r.s.choose_work("secret-model", "low");
    r.s.choose_work("fast-model", "medium"); // not an effort Codex offers for it
    r.s.choose_work("fixture-model", "high");
    r.s.choose_work("fast-model", "low"); // while the first is in flight
    r.settle();
    assert_eq!(r.all("settings:"), ["fixture-model:high"]);
    assert_eq!(choice(&r), (Some("fixture-model"), Some("high")));
    choose(&mut r, "fixture-model", "low"); // refused
    assert!(r.s.status().unwrap().starts_with("Couldn't switch the work model"));
    assert_eq!((choice(&r), r.s.shown_effort()), ((Some("fixture-model"), Some("high")), Some("high")));
    choose(&mut r, "fast-model", "high");
    assert_eq!((r.s.status(), r.s.shown_model()), (None, Some("fast-model")));
    r.notify("model/rerouted", json(r#"{"fromModel":"fast-model","toModel":"backup-model"}"#));
    assert_eq!(r.texts().last(), Some(&"Codex used backup-model instead of fast-model for this request."));

    r.lose_server();
    choose(&mut r, "fixture-model", "high");
    assert!(r.has("resume:fixture-thread:reconnect") && r.last("settings:") == "fixture-model:high");
    assert_eq!(r.count("thread"), 1);

    r.s.choose_work("fast-model", "low");
    r.s.clear();
    r.settle();
    assert_eq!((r.count("start:"), r.s.choosing_work(), r.s.shown_model()), (1, false, Some("fixture-model")));
    assert_eq!(choice(&r), (Some("fixture-model"), Some("high")), "it was made for the conversation that ended");
}

#[test]
fn a_choice_waits_for_a_conversation_being_created() {
    let mut r = Rig::new();
    r.s.load_work_models();
    r.settle();
    r.f.start_delay = 400 * MS;
    r.s.send("first");
    r.pass(100 * MS);
    r.s.choose_work("fast-model", "high");
    r.settle();
    r.settle();
    assert_eq!((r.last("settings:"), r.s.shown_model()), ("fast-model:high", Some("fast-model")));
    assert_eq!(choice(&r), (Some("fast-model"), Some("high")));
}

#[test]
fn a_saved_choice_codex_refuses_creates_nothing() {
    let mut r = Rig::with(picked(Some("fast-model"), Some("refused")));
    r.s.send("go");
    r.settle();
    assert_eq!((r.s.status(), r.s.thinking()), (Some("fixture refusal"), false));
    assert_eq!(r.s.saved().thread, None);
}

#[test]
fn with_helpers_the_pet_talks_at_medium_and_they_work_at_the_pick() {
    let mut r = Rig::with(picked(Some("team-model"), Some("high")));
    r.s.send("team task");
    r.settle();
    assert!(r.has("start:team-model:medium:high"));
    assert_eq!(
        (r.s.shown_effort(), r.s.helper_effort(), r.s.chosen_effort()),
        (Some("medium"), Some("high"), Some("high"))
    );
    r.finish("fixture-turn");
    choose(&mut r, "team-model", "low");
    assert_eq!(r.last("settings:"), "team-model:low", "a low pick keeps the pet at low");
    assert_eq!((r.s.helper_effort(), r.s.pending_helper_effort()), (Some("high"), Some("low")));
    choose(&mut r, "plain-model", "high");
    assert_eq!(r.last("settings:"), "plain-model:high");
    assert_eq!((r.s.helper_effort(), r.s.pending_helper_effort()), (None, None), "no helpers, no split");
}

#[test]
fn a_saved_conversation_keeps_its_own_work_effort_through_reopens() {
    let mut r = Rig::continuing("saved-team-thread");
    r.s.reopen();
    r.settle();
    assert!(r.has("resume-as::medium:high"));
    assert_eq!((r.s.shown_effort(), r.s.helper_effort()), (Some("medium"), Some("high")));
    let saved = r.s.saved().clone();
    let mut again = Rig::with(saved);
    again.f.team_saved = Some("medium".into()); // the thread saved the pet's own effort
    again.s.reopen();
    again.settle();
    assert!(again.has("resume-as::medium:high"));
    assert_eq!(again.s.helper_effort(), Some("high"));
}

#[test]
fn unanswered_reads_never_hold_an_open_for_long() {
    for saved in [None, Some("saved-team-thread")] {
        let mut r = Rig::with(Saved { thread: saved.map(Into::into), ..Saved::default() });
        r.f.silent_reads = true;
        r.s.send("reads go unanswered");
        r.pass(4 * 1000 * MS);
        assert!(r.has("turn/start:reads go unanswered"));
        assert!(r.has("start:::") || r.has("resume-as:::"), "nothing is claimed: {:?}", r.log);
        assert_eq!(r.s.helper_effort(), None);
    }
}

/// The settings a new conversation with nothing picked opens with, by what Codex says of its own.
#[test]
fn codexs_own_settings_decide_only_when_they_are_known() {
    let null = || Ok(json(r#"{"model":null,"model_reasoning_effort":null}"#));
    type Read = Result<Json, &'static str>;
    // The catalogue, the settings read, how it opens, and the effort the helpers are shown at.
    let cases: [(&str, &str, Read, &str, Option<&str>); 13] = [
        ("named default", "team", null(), "team-model:medium:high", Some("high")),
        ("hidden default", "hidden", null(), "team-model:medium:high", Some("high")),
        ("nothing set", "team", Ok(obj([])), "team-model:medium:high", Some("high")),
        (
            "set by the person",
            "team",
            Ok(json(r#"{"model":"team-model","model_reasoning_effort":"high"}"#)),
            ":medium:high",
            Some("high"),
        ),
        ("read failed", "team", Err("fixture config read failed"), "::", None),
        ("malformed read", "team", Ok("not a config".into()), "::", None),
        ("malformed model", "team", Ok(json(r#"{"model":123,"model_reasoning_effort":"high"}"#)), "::", None),
        ("malformed effort", "team", Ok(json(r#"{"model":"team-model","model_reasoning_effort":false}"#)), "::", None),
        ("two defaults", "ambiguous", null(), "::", None),
        ("no default", "none", null(), "::", None),
        ("default effort not offered", "unsupported-effort", null(), "team-model::", None),
        ("no default effort", "missing-effort", null(), "team-model::", None),
        ("low default", "team-low", null(), "team-model::low", None),
    ];
    for (name, catalog, read, opens, helpers) in cases {
        let mut r = Rig::new();
        r.f.catalog = Some(catalog);
        r.f.team_default = Some(if catalog == "team-low" { "low" } else { "high" });
        r.f.start_model = Some("team-model");
        r.f.configs.push_back((Duration::ZERO, read));
        r.call();
        assert_eq!(r.last("start:"), opens, "{name}");
        assert_eq!(r.s.helper_effort(), helpers, "{name}");
        assert_eq!(choice(&r), (None, None), "{name}: nothing is picked for the person");
    }
}

#[test]
fn a_saved_conversations_settings_are_never_replaced_by_codexs_default() {
    let cases: [(&str, Result<Json, &'static str>); 5] = [
        ("null", Ok(json(r#"{"model":null,"reasoningEffort":null}"#))),
        ("absent", Ok(obj([]))),
        ("wrong model", Ok(json(r#"{"model":123,"reasoningEffort":"high"}"#))),
        ("wrong effort", Ok(json(r#"{"model":"team-model","reasoningEffort":false}"#))),
        ("failed", Err("fixture thread read failed")),
    ];
    for (name, read) in cases {
        let mut r = Rig::continuing("saved-thread");
        (r.f.catalog, r.f.team_default) = (Some("team"), Some("high"));
        r.f.threads.push_back(read);
        r.s.reopen();
        r.settle();
        assert_eq!((r.last("resume-as:"), r.count("config-read")), ("::", 0), "{name}");
        assert_eq!((r.s.helper_effort(), r.s.shown_model()), (None, Some("resumed-model")), "{name}");
    }
}

#[test]
fn a_known_pick_survives_a_failed_read_of_the_rest() {
    // The model is picked, its effort unreadable: no effort is claimed. The effort is picked: it stands.
    for (saved, opens) in
        [(picked(Some("team-model"), None), "team-model::"), (picked(None, Some("high")), ":high:high")]
    {
        let mut r = Rig::with(saved);
        (r.f.catalog, r.f.team_default) = (Some("team"), Some("high"));
        r.f.configs.push_back((Duration::ZERO, Err("fixture config read failed")));
        r.call();
        assert_eq!(r.last("start:"), opens);
    }
}

#[test]
fn a_split_is_claimed_only_for_what_really_opened() {
    // Codex opened another model than the default Pulse named.
    let mut r = Rig::new();
    (r.f.catalog, r.f.team_default, r.f.model_switching) = (Some("team"), Some("high"), true);
    r.f.opened = Some(("compatible-team", "high"));
    r.call();
    assert_eq!((r.s.shown_model(), r.s.helper_effort()), (Some("compatible-team"), None));

    // The model is only known once opened: the pet is lowered then, and a refusal claims nothing.
    for refused in [false, true] {
        let mut r = Rig::new();
        (r.f.catalog, r.f.team_default, r.f.start_model) = (Some("none"), Some("high"), Some("team-model"));
        r.f.refuse_effort = refused;
        r.f.configs.push_back((Duration::ZERO, Ok(json(r#"{"model_reasoning_effort":"high"}"#))));
        r.s.send("effort but no model");
        r.settle();
        assert!(r.has("settings::medium") && r.has("turn/start:effort but no model"));
        let expected = if refused { (Some("high"), None) } else { (Some("medium"), Some("high")) };
        assert_eq!((r.s.shown_effort(), r.s.helper_effort()), expected);
    }
}

#[test]
fn a_model_that_cannot_run_the_helpers_effort_waits_for_the_next_open() {
    let mut r = Rig::with(picked(Some("team-model"), Some("ultra")));
    r.f.model_switching = true;
    r.s.send("go");
    r.settle();
    assert!(r.has("start:team-model:medium:ultra"));
    r.finish("fixture-turn");
    choose(&mut r, "small-team", "high");
    assert_eq!(r.count("settings:"), 0, "no helper is ever asked for a pair Codex refuses");
    assert_eq!((r.s.shown_model(), r.s.pending_model()), (Some("team-model"), Some("small-team")));
    choose(&mut r, "compatible-team", "ultra");
    assert_eq!((r.last("settings:"), r.s.pending_model()), ("compatible-team:medium", None));
    choose(&mut r, "small-team", "high");
    r.lose_server();
    r.s.send("next open");
    r.settle();
    assert_eq!(r.last("resume-as:"), "small-team:medium:high", "the next open applies it");
}

#[test]
fn a_pick_is_pending_only_while_it_differs_from_what_the_helpers_run_at() {
    let mut r = Rig::with(picked(Some("team-model"), Some("medium")));
    r.call();
    assert_eq!((r.s.shown_effort(), r.s.helper_effort()), (Some("medium"), None), "one effort needs no split");
    assert_eq!(r.s.pending_helper_effort(), None);
    choose(&mut r, "team-model", "low");
    assert_eq!(r.last("settings:"), "team-model:low");
    assert_eq!((r.s.helper_effort(), r.s.pending_helper_effort()), (Some("medium"), Some("low")));

    let mut r = Rig::with(picked(Some("team-model"), Some("high")));
    r.call();
    choose(&mut r, "team-model", "medium");
    assert_eq!((r.s.helper_effort(), r.s.pending_helper_effort()), (Some("high"), Some("medium")));
}

#[test]
fn a_model_set_without_an_effort_works_at_its_own_default() {
    let model_only = || Ok(json(r#"{"model":"team-model","model_reasoning_effort":null}"#));
    for (default, opens, shown) in [("low", "::low", ("low", None)), ("high", ":medium:high", ("medium", Some("high")))]
    {
        let mut r = Rig::new();
        (r.f.team_default, r.f.start_model) = (Some(default), Some("team-model"));
        r.f.configs.push_back((Duration::ZERO, model_only()));
        r.call();
        assert_eq!(r.last("start:"), opens);
        assert_eq!((r.s.shown_effort(), r.s.helper_effort()), (Some(shown.0), shown.1));
        assert_eq!(r.count("settings:"), 0, "set as it opens, not after");
    }
}

#[test]
fn a_new_server_is_asked_for_its_own_default() {
    let null = || Ok(json(r#"{"model":null,"model_reasoning_effort":null}"#));
    let mut r = Rig::new();
    (r.f.catalog, r.f.team_default) = (Some("team"), Some("high"));
    r.f.configs.push_back((Duration::ZERO, null()));
    r.call();
    assert_eq!(r.last("start:"), "team-model:medium:high");
    r.lose_server();
    (r.f.catalog, r.f.team_default) = (Some("team-low"), Some("low"));
    r.f.configs.push_back((Duration::ZERO, null()));
    r.s.clear();
    r.s.send("the replacement server's default");
    r.settle();
    assert_eq!((r.last("start:"), r.s.helper_effort()), ("team-model::low", None));
}

#[test]
fn a_picked_model_survives_a_failed_read_of_a_saved_conversation() {
    let mut r = Rig::with(Saved { thread: Some("saved-team-thread".into()), ..picked(Some("team-model"), None) });
    (r.f.catalog, r.f.team_default) = (Some("team"), Some("high"));
    r.f.threads.push_back(Err("fixture thread read failed"));
    r.s.reopen();
    r.settle();
    assert_eq!((r.last("resume-as:"), r.s.helper_effort()), ("team-model::", None));
    assert_eq!((r.count("start:"), r.count("settings:")), (0, 0));
}

#[test]
fn an_open_cut_off_by_new_conversation_sets_nothing_in_the_next() {
    let mut r = Rig::new();
    r.f.start_model = Some("team-model");
    let high = json(r#"{"model":"team-model","model_reasoning_effort":"high"}"#);
    r.f.configs.push_back((300 * MS, Ok(high)));
    r.s.start_voice();
    r.pass(50 * MS);
    assert_eq!(r.count("config-read"), 1);
    r.s.clear();
    choose(&mut r, "team-model", "low");
    r.s.send("new low open");
    r.settle();
    assert_eq!((r.last("start:"), r.s.helper_effort(), r.s.shown_effort()), ("team-model:low:low", None, Some("low")));
    r.finish("fixture-turn");
    r.s.clear();
    r.f.start_delay = 400 * MS;
    r.s.send("old open");
    r.pass(100 * MS);
    r.s.clear();
    r.pass(600 * MS);
    assert_eq!(
        (r.s.shown_model(), r.s.saved().thread.as_deref()),
        (Some("team-model"), None),
        "a late start reply opens nothing"
    );
}
