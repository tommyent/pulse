//! `pulse usage`: arguments, exit codes and output, ported from `UsageCommand` in `UsageReport.swift`. The `pulse`
//! binary (windows/cli) only gathers the machine's state and prints what this returns.

use crate::model::{AccountPrefs, ProviderId};
use crate::report::{self, ReportOptions};
use crate::storage::{self, SnapshotsLoad, State};
use crate::time::LocalClock;
use std::path::Path;
use std::time::SystemTime;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    fn out(exit_code: i32, stdout: String) -> Output {
        Output { exit_code, stdout, stderr: String::new() }
    }

    fn err(exit_code: i32, stderr: String) -> Output {
        Output { exit_code, stdout: String::new(), stderr }
    }
}

pub const TOP_HELP: &str = "Usage: pulse <command> [options]

Commands:
  usage [--json] [--all] [provider ...]   Show plan usage, forecasts and sign-in health

Options:
  -h, --help       Show this help
  -V, --version    Show Pulse's version";

pub const USAGE_HELP: &str = "Usage: pulse usage [--json] [--all] [provider ...]

Prints each provider's usage windows, per-model caps, Antigravity pools,
Pulse's forecast line, sign-in health and reading age from Pulse's saved
data. Makes no network calls.

Options:
  --json           Print JSON
  --all            Include providers disabled in Settings → Accounts
  -h, --help       Show this help

Providers: claude, codex, grok, antigravity";

/// The machine's side of a run.
pub struct Context<'a> {
    /// Pulse's data folder; `None` when there is none (no `%LOCALAPPDATA%`).
    pub data_dir: Option<&'a Path>,
    pub now: SystemTime,
    pub version: &'a str,
    pub clock: &'a dyn LocalClock,
}

pub fn run(args: &[String], cx: &Context) -> Output {
    let Some(first) = args.first() else { return Output::err(2, format!("{TOP_HELP}\n")) };
    match first.as_str() {
        "-h" | "--help" => Output::out(0, format!("{TOP_HELP}\n")),
        "-V" | "--version" => Output::out(0, format!("{}\n", cx.version)),
        "help" if args.len() == 1 => Output::out(0, format!("{TOP_HELP}\n")),
        "help" if args.len() == 2 && args[1] == "usage" => Output::out(0, format!("{USAGE_HELP}\n")),
        "help" => Output::err(2, format!("Unknown command: {}\n\n{TOP_HELP}\n", args[1..].join(" "))),
        "usage" => usage(&args[1..], cx),
        other => Output::err(2, format!("Unknown command: {other}\n\n{TOP_HELP}\n")),
    }
}

fn usage(args: &[String], cx: &Context) -> Output {
    let (mut json, mut all, mut filter) = (false, false, Vec::<ProviderId>::new());
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Output::out(0, format!("{USAGE_HELP}\n")),
            "--json" => json = true,
            "--all" => all = true,
            a if a.starts_with('-') => return Output::err(2, format!("Unknown option: {a}\n\n{USAGE_HELP}\n")),
            a => {
                let Some(id) = ProviderId::from_key(&a.to_lowercase()) else {
                    let known: Vec<&str> = ProviderId::ALL.iter().map(|id| id.key()).collect();
                    return Output::err(2, format!("Unknown provider: {a} (expected one of: {})\n", known.join(", ")));
                };
                if !filter.contains(&id) {
                    filter.push(id);
                }
            }
        }
    }
    let (running, launched_at) = cx.data_dir.map_or((false, None), storage::running_state);
    let prefs = cx.data_dir.map_or_else(AccountPrefs::default, |d| State::load(&d.join("state.json")).prefs);
    let load = cx.data_dir.map_or(SnapshotsLoad::Missing, |d| storage::load_snapshots(&d.join("snapshots.json")));
    let options = ReportOptions {
        prefs: &prefs,
        pulse_running: running,
        launched_at,
        now: cx.now,
        include_disabled: all,
        filter: (!filter.is_empty()).then_some(filter.as_slice()),
        clock: cx.clock,
    };
    let (report, exit_code) = match load {
        SnapshotsLoad::Loaded(saved) => {
            let report = report::build(Some(&saved), &options);
            let has_reading = report.providers.iter().any(|p| p.health != crate::model::Health::NoData);
            (report, if has_reading { 0 } else { 1 })
        }
        SnapshotsLoad::Missing => (report::build(None, &options), 1),
        SnapshotsLoad::Unreadable(reason) if json => {
            let mut report = report::build(None, &options);
            report.notice = Some(reason);
            (report, 1)
        }
        SnapshotsLoad::Unreadable(reason) => return Output::err(1, format!("{reason}\n")),
    };
    let text = if json { report::to_json(&report) } else { report::to_text(&report) };
    Output::out(exit_code, format!("{text}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::Json;
    use crate::model::Health;
    use crate::snapshot::{AccountSnapshot, Source, UsageWindow};
    use crate::storage::tests::TempDir;
    use crate::time::{FixedClock, add_secs, from_unix};

    const CLOCK: FixedClock = FixedClock { offset_secs: 0, hour24: false };

    fn now() -> SystemTime {
        from_unix(1_795_964_400.0)
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn cx(dir: &Path) -> Context<'_> {
        Context { data_dir: Some(dir), now: now(), version: "pulse 0.1.0", clock: &CLOCK }
    }

    fn save_claude(dir: &Path) {
        let mut s = AccountSnapshot::new(ProviderId::Claude, "Ultra", Health::Ok, add_secs(now(), -60.0), Source::Mock);
        s.windows = vec![UsageWindow::new(
            "session_5h_five_hour",
            "Current session",
            Some(14.0),
            Some(add_secs(now(), 3600.0)),
        )];
        let mut all: [Option<AccountSnapshot>; 4] = Default::default();
        all[0] = Some(s);
        storage::save_snapshots(&dir.join("snapshots.json"), &all).unwrap();
    }

    #[test]
    fn arguments_and_exit_codes() {
        let dir = TempDir::new("cli-args");
        let run = |a: &[&str]| run(&args(a), &cx(&dir.0));
        assert_eq!(run(&[]).exit_code, 2);
        assert_eq!(run(&["--version"]).stdout, "pulse 0.1.0\n");
        assert_eq!(run(&["help", "usage"]).stdout, format!("{USAGE_HELP}\n"));
        assert_eq!(run(&["frobnicate"]).exit_code, 2);
        assert_eq!(run(&["usage", "--verbose"]).exit_code, 2);
        let bad = run(&["usage", "gemini"]);
        assert_eq!(
            (bad.exit_code, bad.stderr.as_str()),
            (2, "Unknown provider: gemini (expected one of: claude, codex, grok, antigravity)\n")
        );
        let none = run(&["usage"]);
        assert_eq!(
            (none.exit_code, none.stdout.as_str()),
            (1, "Pulse is not running and has no saved usage data. Open Pulse to start tracking usage.\n")
        );
        save_claude(&dir.0);
        assert_eq!(run(&["usage"]).exit_code, 0, "a reading, even a stale one");
        assert_eq!(run(&["usage", "Codex"]).exit_code, 1, "none of the requested providers has a reading");
    }

    #[test]
    fn not_running_says_so_and_marks_stale() {
        let dir = TempDir::new("cli-stopped");
        save_claude(&dir.0);
        let out = run(&args(&["usage", "--json", "claude"]), &cx(&dir.0));
        let json = Json::parse(&out.stdout).unwrap();
        assert_eq!(json.get("pulse_running").as_bool(), Some(false));
        assert_eq!(json.get("stale").as_bool(), Some(true));
        assert_eq!(json.get("providers").items()[0].get("health").as_str(), Some("stale"));
        let text = run(&args(&["usage"]), &cx(&dir.0)).stdout;
        assert!(
            text.starts_with(
                "Pulse is not running; showing last saved readings.\n\nClaude (Ultra) · stale · 1 min ago\n"
            ),
            "{text}"
        );
    }

    #[test]
    fn running_pulse_and_its_launch_time() {
        let dir = TempDir::new("cli-running");
        save_claude(&dir.0);
        let _guard = storage::RunningGuard::acquire(&dir.0, add_secs(now(), -3600.0)).unwrap().unwrap();
        let json = Json::parse(&run(&args(&["usage", "--json", "claude"]), &cx(&dir.0)).stdout).unwrap();
        assert_eq!((json.get("pulse_running").as_bool(), json.get("stale").as_bool()), (Some(true), Some(false)));
        drop(_guard);
        let _later = storage::RunningGuard::acquire(&dir.0, now()).unwrap().unwrap();
        let json = Json::parse(&run(&args(&["usage", "--json", "claude"]), &cx(&dir.0)).stdout).unwrap();
        assert_eq!(
            json.get("providers").items()[0].get("health").as_str(),
            Some("stale"),
            "a reading from before this launch"
        );
    }

    #[test]
    fn unreadable_snapshots() {
        let dir = TempDir::new("cli-broken");
        std::fs::write(dir.0.join("snapshots.json"), "{nope").unwrap();
        let text = run(&args(&["usage"]), &cx(&dir.0));
        assert!(
            text.exit_code == 1 && text.stdout.is_empty() && text.stderr.starts_with("Couldn't read snapshots.json")
        );
        let json = run(&args(&["usage", "--json"]), &cx(&dir.0));
        assert_eq!(json.exit_code, 1);
        assert!(Json::parse(&json.stdout).unwrap().get("notice").as_str().unwrap().starts_with("Couldn't read"));
    }
}
