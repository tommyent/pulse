//! Codex: its own sign-in (`auth.json`) against the usage endpoint the Codex app reads.

use super::ProviderEnv;
use crate::http::Request;
use crate::json::Json;
use crate::model::{Health, ProviderId};
use crate::snapshot::{AccountSnapshot, Source, UsageWindow};
use crate::time::{try_add_secs, try_from_unix};
use std::time::SystemTime;

const USAGE: &str = "https://chatgpt.com/backend-api/wham/usage";

/// Codex can keep its sign-in in the system credential store instead of auth.json; Pulse reads the file only.
pub const KEYRING: &str = "Codex keeps its sign-in in the system credential store. Set cli_auth_credentials_store = \"file\" in Codex's config.toml, then run `codex login`";

/// `cli_auth_credentials_store = "keyring"` (or `"auto"`, which uses the credential store wherever there is one) at
/// the top level of Codex's config.toml. A line scan: the key is a plain top-level string.
fn credentials_in_keyring(config: &std::path::Path) -> bool {
    let Ok(text) = std::fs::read_to_string(config) else { return false };
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            return false; // past the top-level keys
        }
        if let Some((key, value)) = line.split_once('=')
            && key.trim() == "cli_auth_credentials_store"
        {
            let value = value.split('#').next().unwrap_or_default().trim().trim_matches(|c| c == '"' || c == '\'');
            return value == "keyring" || value == "auto";
        }
    }
    false
}

pub fn fetch(env: &ProviderEnv, now: SystemTime) -> AccountSnapshot {
    let mut snap = AccountSnapshot::new(ProviderId::Codex, "OpenAI", Health::NeedsAuth, now, Source::OfficialProtocol);
    let auth_file = env.codex_dir.join("auth.json");
    let auth = std::fs::read(&auth_file).ok().and_then(|b| Json::parse_bytes(&b).ok());
    let tokens = auth.as_ref().map(|a| a.get("tokens"));
    let token = tokens.and_then(|t| t.get("access_token").as_str()).filter(|t| !t.is_empty());
    let account = tokens.and_then(|t| t.get("account_id").as_str()).filter(|a| !a.is_empty());
    let (Some(token), Some(account)) = (token, account) else {
        if !auth_file.exists() && credentials_in_keyring(&env.codex_dir.join("config.toml")) {
            snap.health = Health::ProviderError;
            snap.detail = Some(KEYRING.into());
            return snap;
        }
        // An auth file means Codex has run here, perhaps from a folder Pulse doesn't search: missing only with neither.
        if env.locate("codex").is_none() && !auth_file.exists() {
            snap.health = Health::MissingClient;
        }
        return snap;
    };
    let req = Request::get(USAGE)
        .header("Authorization", format!("Bearer {token}"))
        .header("ChatGPT-Account-Id", account)
        .header("Accept", "application/json");
    match env.http.send(&req) {
        Ok(resp) if resp.status == 401 || resp.status == 403 => {} // rotated or signed out: run codex
        Ok(resp) if resp.status == 200 => match Json::parse_bytes(&resp.body) {
            Ok(json) => {
                if let Some(plan) = json.get("plan_type").as_str() {
                    snap.plan_label = plan_label(plan).to_owned();
                }
                snap.windows = windows(&json, now);
                snap.health = if snap.windows.is_empty() { Health::ProviderError } else { Health::Ok };
            }
            Err(_) => snap.health = Health::ProviderError,
        },
        _ => snap.health = Health::ProviderError,
    }
    snap
}

/// `plan_type` is an ID, never a display name; an unlisted one shows the company rather than a guessed plan.
pub fn plan_label(plan: &str) -> &'static str {
    match plan {
        "plus" => "ChatGPT Plus",
        "pro" => "ChatGPT Pro",
        "prolite" => "ChatGPT Pro Lite",
        "business" => "ChatGPT Business",
        "team" => "ChatGPT Team",
        "enterprise" => "ChatGPT Enterprise",
        _ => "OpenAI",
    }
}

/// `rate_limit.primary_window` / `secondary_window`, labelled by their length (a free plan's primary is 30 days), the
/// shorter window first.
pub fn windows(json: &Json, now: SystemTime) -> Vec<UsageWindow> {
    let limit = json.get("rate_limit");
    let mut out = Vec::new();
    for key in ["primary_window", "secondary_window"] {
        let w = limit.get(key);
        let Some(pct) = w.get("used_percent").as_f64() else { continue };
        let hours = w.get("limit_window_seconds").as_f64().unwrap_or(0.0) / 3600.0;
        let resets = w
            .get("reset_at")
            .as_f64()
            .and_then(try_from_unix)
            .or_else(|| w.get("reset_after_seconds").as_f64().and_then(|s| try_add_secs(now, s)));
        let (id, label) = if hours <= 0.0 {
            (format!("window_{key}"), "Usage".to_owned())
        } else if hours < 24.0 {
            (format!("session_{}h", hours as i64), format!("{}-hour window", hours as i64))
        } else if hours <= 24.0 * 8.0 {
            ("weekly_all".into(), "Weekly".into())
        } else {
            ("monthly_all".into(), "Monthly".into())
        };
        out.push(UsageWindow::new(id, label, Some(pct), resets));
    }
    out.sort_by_key(|w| !w.id.starts_with("session"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::fake::{FakeHttp, reply};
    use crate::providers::testenv::{env, write};
    use crate::storage::tests::TempDir;
    use crate::time::from_unix;
    use std::sync::Arc;

    const REPLY: &str = r#"{"plan_type": "prolite", "rate_limit": {
        "primary_window": {"used_percent": 71, "limit_window_seconds": 604800, "reset_at": 1800000000},
        "secondary_window": {"used_percent": 32, "limit_window_seconds": 18000, "reset_after_seconds": 600}}}"#;

    fn signed_in(dir: &TempDir) {
        write(&dir.0.join(".codex/auth.json"), r#"{"tokens": {"access_token": "made-up", "account_id": "acct-1"}}"#);
    }

    #[test]
    fn reading_sorted_shorter_first() {
        let dir = TempDir::new("codex-ok");
        signed_in(&dir);
        let http = Arc::new(FakeHttp::new(|req| {
            assert!(req.headers.contains(&("ChatGPT-Account-Id", "acct-1".to_owned())));
            reply(200, REPLY)
        }));
        let snap = fetch(&env(&dir, http), from_unix(1000.0));
        assert_eq!((snap.health, snap.plan_label.as_str()), (Health::Ok, "ChatGPT Pro Lite"));
        assert_eq!((snap.windows[0].id.as_str(), snap.windows[0].label.as_str()), ("session_5h", "5-hour window"));
        assert_eq!(snap.windows[0].resets_at, Some(from_unix(1600.0)));
        assert_eq!(
            (snap.windows[1].id.as_str(), snap.windows[1].resets_at),
            ("weekly_all", Some(from_unix(1_800_000_000.0)))
        );
    }

    #[test]
    fn health_by_answer_and_install() {
        for (status, health) in [
            (401, Health::NeedsAuth),
            (403, Health::NeedsAuth),
            (500, Health::ProviderError),
            (200, Health::ProviderError),
        ] {
            let dir = TempDir::new("codex-status");
            signed_in(&dir);
            let http = Arc::new(FakeHttp::new(move |_| reply(status, "{}")));
            assert_eq!(fetch(&env(&dir, http), from_unix(0.0)).health, health, "HTTP {status}");
        }
        let dir = TempDir::new("codex-missing");
        let http = Arc::new(FakeHttp::new(|_| panic!("no call")));
        assert_eq!(fetch(&env(&dir, http.clone()), from_unix(0.0)).health, Health::MissingClient);
        write(&dir.0.join(".codex/auth.json"), "{}");
        assert_eq!(fetch(&env(&dir, http), from_unix(0.0)).health, Health::NeedsAuth, "signed out, but installed");
    }

    #[test]
    fn credentials_kept_in_the_system_store_are_named() {
        let dir = TempDir::new("codex-keyring");
        let http = Arc::new(FakeHttp::new(|_| panic!("no call")));
        write(
            &dir.0.join(".codex/config.toml"),
            "model = \"x\"\ncli_auth_credentials_store = \"keyring\" # here\n[profiles.a]\n",
        );
        let snap = fetch(&env(&dir, http.clone()), from_unix(0.0));
        assert_eq!((snap.health, snap.detail.as_deref()), (Health::ProviderError, Some(KEYRING)));
        write(&dir.0.join(".codex/config.toml"), "[profiles.a]\ncli_auth_credentials_store = \"keyring\"\n");
        assert_eq!(
            fetch(&env(&dir, http), from_unix(0.0)).health,
            Health::MissingClient,
            "only the top-level key counts"
        );
    }

    #[test]
    fn window_lengths() {
        let w = |secs: f64| {
            windows(
                &Json::parse(&format!(
                    r#"{{"rate_limit": {{"primary_window": {{"used_percent": 1, "limit_window_seconds": {secs}}}}}}}"#
                ))
                .unwrap(),
                from_unix(0.0),
            )[0]
            .id
            .clone()
        };
        assert_eq!(w(0.0), "window_primary_window");
        assert_eq!(w(2592000.0), "monthly_all");
        assert!(windows(&Json::parse("{}").unwrap(), from_unix(0.0)).is_empty());
    }
}
