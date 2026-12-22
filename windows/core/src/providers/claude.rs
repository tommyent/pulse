//! Claude: Claude Code's own OAuth token (its `.credentials.json`) against the endpoint its `/usage` reads. The Mac
//! reads the token from the Keychain; on Windows Claude Code keeps it in the file. When that gives nothing, the claude.ai
//! session of Connect… is asked.

use super::{ProviderEnv, web::ClaudePage};
use crate::http::Request;
use crate::json::Json;
use crate::model::{Health, ProviderId};
use crate::snapshot::{AccountSnapshot, Source, UsageWindow};
use crate::time::parse_iso8601;
use std::path::Path;
use std::time::SystemTime;

const API: &str = "https://api.anthropic.com/api/oauth/";

pub fn fetch(env: &ProviderEnv, now: SystemTime) -> AccountSnapshot {
    let mut snap =
        AccountSnapshot::new(ProviderId::Claude, "Anthropic", Health::NeedsAuth, now, Source::OfficialProtocol);
    // An answer that isn't about the sign-in: the web session may still work, and if not the last numbers stay.
    let mut failure = None;
    if let Some(token) = access_token(&env.claude_dir.join(".credentials.json")) {
        match from_claude_code(env, &token, &mut snap) {
            200 if snap.health == Health::Ok => return snap,
            // The token rotated or expired. Claude Code renews it on its next run; the web session serves meanwhile.
            401 => {}
            status @ (0 | 429 | 500..) => {
                snap.health = Health::ProviderError; // offline or throttled: claude.ai would be too
                snap.detail = Some(unavailable(status));
                return snap;
            }
            status => failure = Some(unavailable(status)),
        }
    }
    if env.web.claude_connected() {
        match env.web.claude_usage() {
            ClaudePage::Usage(json) => {
                snap.source = Source::OfficialUsagePage;
                snap.windows = windows(&json);
                snap.health = Health::Ok;
                failure = snap.windows.is_empty().then(|| "claude.ai's usage page had no limits Pulse knows".into());
            }
            ClaudePage::NotLoaded => failure = Some("claude.ai didn't load".into()),
            ClaudePage::SignedOut => {}
        }
    }
    if failure.is_some() {
        snap.health = Health::ProviderError;
        snap.detail = failure;
    }
    snap
}

/// Fills in the reading with Claude Code's own token and returns the HTTP status, 0 for no answer.
fn from_claude_code(env: &ProviderEnv, token: &str, snap: &mut AccountSnapshot) -> u16 {
    let get = |path: &str| -> (u16, Option<Json>) {
        let req = Request::get(format!("{API}{path}"))
            .header("Authorization", format!("Bearer {token}"))
            .header("anthropic-beta", "oauth-2025-04-20");
        match env.http.send(&req) {
            Ok(resp) => (resp.status, Json::parse_bytes(&resp.body).ok()),
            Err(_) => (0, None),
        }
    };
    let (status, json) = get("usage");
    if status == 200
        && let Some(json) = json
    {
        snap.windows = windows(&json);
        let (_, profile) = get("profile");
        snap.plan_label =
            plan_label(profile.as_ref().and_then(|p| p.get("organization").get("plan_display_name").as_str()));
        snap.windows = keeping_session_slot(std::mem::take(&mut snap.windows), &snap.plan_label);
        if !snap.windows.is_empty() {
            snap.health = Health::Ok;
        }
    }
    status
}

/// `claudeAiOauth.accessToken` from Claude Code's credentials file.
fn access_token(path: &Path) -> Option<String> {
    let json = Json::parse_bytes(&std::fs::read(path).ok()?).ok()?;
    json.get("claudeAiOauth").get("accessToken").as_str().filter(|t| !t.is_empty()).map(str::to_owned)
}

/// In words, with the HTTP status, so a rate limit can be told from an outage.
pub fn unavailable(status: u16) -> String {
    match status {
        0 => "Claude didn't answer: offline or timed out".into(),
        200 => "Claude's answer had no limits Pulse knows".into(),
        429 => "Claude is rate limiting usage checks (HTTP 429); Pulse tries again shortly".into(),
        500.. => format!("Claude's server had an error (HTTP {status}); Pulse tries again shortly"),
        _ => format!("Claude answered HTTP {status}"),
    }
}

/// The profile's own plan name ("Ultra"), else the company. Tier IDs are not translated: such a table goes stale.
pub fn plan_label(name: Option<&str>) -> String {
    name.map(str::trim).filter(|n| !n.is_empty()).unwrap_or("Anthropic").to_owned()
}

/// Max always has a 5-hour limit, so a null `five_hour` mustn't change its ring between refreshes: the slot stays, blank.
pub fn keeping_session_slot(windows: Vec<UsageWindow>, plan: &str) -> Vec<UsageWindow> {
    if !plan.to_lowercase().contains("max")
        || windows.is_empty()
        || windows.iter().any(|w| w.id.starts_with("session_5h"))
    {
        return windows;
    }
    let mut out = vec![UsageWindow::new("session_5h_five_hour", "Current session", None, None)];
    out.extend(windows);
    out
}

/// Tolerant: any known top-level object carrying `utilization` becomes a window, plus `limits[]` weekly per-model caps.
/// Unknown per-model windows (one-off codenames) stay hidden.
pub fn windows(json: &Json) -> Vec<UsageWindow> {
    const KNOWN: [(&str, usize, &str, &str); 4] = [
        ("five_hour", 0, "session_5h", "Current session"),
        ("seven_day", 1, "weekly_all", "All models"),
        ("seven_day_opus", 2, "weekly_model", "Opus"),
        ("seven_day_sonnet", 3, "weekly_model", "Sonnet"),
    ];
    let mut out: Vec<(usize, UsageWindow)> = Vec::new();
    for (key, value) in json.members().unwrap_or_default() {
        let Some(util) = value.get("utilization").as_f64() else { continue };
        let Some(&(_, order, id, label)) = KNOWN.iter().find(|k| k.0 == key) else { continue };
        let resets = value.get("resets_at").as_str().and_then(parse_iso8601);
        out.push((order, UsageWindow::new(format!("{id}_{key}"), label, Some(util), resets)));
    }
    for limit in json.get("limits").items() {
        if limit.get("kind").as_str() != Some("weekly_scoped") {
            continue;
        }
        let Some(name) = limit.get("scope").get("model").get("display_name").as_str() else { continue };
        let resets = limit.get("resets_at").as_str().and_then(parse_iso8601);
        out.push((2, UsageWindow::new(format!("weekly_model_{name}"), name, limit.get("percent").as_f64(), resets)));
    }
    out.sort_by_key(|(order, _)| *order);
    out.into_iter().map(|(_, w)| w).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::fake::{FakeHttp, reply};
    use crate::providers::testenv::{env, write};
    use crate::storage::tests::TempDir;
    use crate::time::from_unix;
    use std::sync::Arc;

    const USAGE: &str = r#"{
        "seven_day": {"utilization": 57.0, "resets_at": "2026-12-05T11:00:00.123+00:00"},
        "five_hour": {"utilization": 14.0, "resets_at": "2026-11-29T18:42:00Z"},
        "seven_day_opus": {"utilization": 11.0, "resets_at": null},
        "seven_day_codename": {"utilization": 3.0},
        "extra_usage": {"is_enabled": false},
        "limits": [{"kind": "weekly_scoped", "percent": 4.0, "scope": {"model": {"display_name": "Fable"}}}, {"kind": "other"}]
    }"#;

    fn creds(dir: &TempDir) {
        write(&dir.0.join(".claude/.credentials.json"), r#"{"claudeAiOauth": {"accessToken": "made-up-token"}}"#);
    }

    #[test]
    fn parses_the_usage_reply_in_ring_order() {
        let w = windows(&Json::parse(USAGE).unwrap());
        let ids: Vec<&str> = w.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(
            ids,
            ["session_5h_five_hour", "weekly_all_seven_day", "weekly_model_seven_day_opus", "weekly_model_Fable"]
        );
        assert_eq!(w[1].resets_at, parse_iso8601("2026-12-05T11:00:00.123Z"));
        assert_eq!(w[2].resets_at, None);
    }

    #[test]
    fn signed_in_reading_with_plan_and_token() {
        let dir = TempDir::new("claude-ok");
        creds(&dir);
        let http = Arc::new(FakeHttp::new(|req| {
            assert_eq!(req.headers[0], ("Authorization", "Bearer made-up-token".to_owned()));
            if req.url.ends_with("usage") {
                reply(200, USAGE)
            } else {
                reply(200, r#"{"organization": {"plan_display_name": " Ultra "}}"#)
            }
        }));
        let snap = fetch(&env(&dir, http.clone()), from_unix(0.0));
        assert_eq!((snap.health, snap.plan_label.as_str(), snap.windows.len()), (Health::Ok, "Ultra", 4));
        assert_eq!(http.urls(), [format!("{API}usage"), format!("{API}profile")]);
    }

    #[test]
    fn health_by_answer() {
        for (status, health, detail) in [
            (401, Health::NeedsAuth, None),
            (429, Health::ProviderError, Some(unavailable(429))),
            (503, Health::ProviderError, Some(unavailable(503))),
            (200, Health::ProviderError, Some(unavailable(200))),
            (404, Health::ProviderError, Some("Claude answered HTTP 404".to_owned())),
        ] {
            let dir = TempDir::new("claude-status");
            creds(&dir);
            let http = Arc::new(FakeHttp::new(move |_| reply(status, "{}")));
            let snap = fetch(&env(&dir, http), from_unix(0.0));
            assert_eq!((snap.health, snap.detail), (health, detail), "HTTP {status}");
        }
        let dir = TempDir::new("claude-offline");
        creds(&dir);
        let snap = fetch(&env(&dir, Arc::new(FakeHttp::new(|_| Err("offline".into())))), from_unix(0.0));
        assert_eq!(snap.detail.as_deref(), Some("Claude didn't answer: offline or timed out"));
    }

    #[test]
    fn the_claude_ai_session_serves_when_claude_code_gives_nothing() {
        use crate::providers::web::tests::FakeWeb;
        // `status`: what Claude Code's endpoint answers, or None without a sign-in on disk.
        let read = |status: Option<u16>, page: Option<ClaudePage>| {
            let dir = TempDir::new("claude-web");
            if status.is_some() {
                creds(&dir);
            }
            let http = Arc::new(FakeHttp::new(move |_| match status.expect("no call without a token") {
                0 => Err("offline".into()),
                status => reply(status, "{}"),
            }));
            let web = Arc::new(FakeWeb { claude: page, grok: None });
            let snap = fetch(&ProviderEnv { web, ..env(&dir, http) }, from_unix(0.0));
            (snap.health, snap.source, snap.windows.len(), snap.detail)
        };
        let usage = || Some(ClaudePage::Usage(Json::parse(USAGE).unwrap()));
        let (page, own) = (Source::OfficialUsagePage, Source::OfficialProtocol);
        for status in [None, Some(401), Some(200), Some(404)] {
            assert_eq!(read(status, usage()), (Health::Ok, page, 4, None), "{status:?}");
        }
        for status in [0, 429, 503] {
            let kept = (Health::ProviderError, own, 0, Some(unavailable(status)));
            assert_eq!(read(Some(status), usage()), kept, "HTTP {status}: claude.ai isn't asked");
        }
        let failed = |source, why: &str| (Health::ProviderError, source, 0, Some(why.to_owned()));
        assert_eq!(read(None, Some(ClaudePage::NotLoaded)), failed(own, "claude.ai didn't load"));
        assert_eq!(read(None, Some(ClaudePage::SignedOut)), (Health::NeedsAuth, own, 0, None));
        assert_eq!(read(Some(404), Some(ClaudePage::SignedOut)), failed(own, "Claude answered HTTP 404"));
        let empty = Some(ClaudePage::Usage(Json::parse("{}").unwrap()));
        assert_eq!(read(None, empty), failed(page, "claude.ai's usage page had no limits Pulse knows"));
        // Never connected: FakeWeb panics if the page is asked for.
        assert_eq!(read(None, None), (Health::NeedsAuth, own, 0, None));
        assert_eq!(read(Some(401), None), (Health::NeedsAuth, own, 0, None));
        assert_eq!(read(Some(404), None), failed(own, "Claude answered HTTP 404"));
    }

    #[test]
    fn no_credentials_asks_for_a_sign_in_without_calling() {
        let dir = TempDir::new("claude-none");
        let http = Arc::new(FakeHttp::new(|_| panic!("no call without a token")));
        assert_eq!(fetch(&env(&dir, http), from_unix(0.0)).health, Health::NeedsAuth);
    }

    #[test]
    fn max_keeps_its_session_slot() {
        let week = vec![UsageWindow::new("weekly_all_seven_day", "All models", Some(5.0), None)];
        assert_eq!(keeping_session_slot(week.clone(), "Max 20x")[0].id, "session_5h_five_hour");
        assert_eq!(keeping_session_slot(week.clone(), "Ultra").len(), 1);
        assert!(keeping_session_slot(vec![], "Max").is_empty());
    }
}
