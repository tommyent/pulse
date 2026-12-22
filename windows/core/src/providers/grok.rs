//! Grok: the Grok CLI's OAuth session (`~/.grok/auth.json`) against the CLI's billing endpoint. Pulse refreshes the
//! 6-hour token in place with the same refresh grant the CLI uses. When that gives nothing, the grok.com session of
//! Connect… is asked.

use super::{ProviderEnv, form_encode, web::GrokSession};
use crate::http::{HttpClient, Request, Response};
use crate::json::{Json, obj};
use crate::model::{Health, ProviderId};
use crate::snapshot::{AccountSnapshot, CreditPeriod, Source, UsageWindow};
use crate::storage::{interrupted_writes, rename_over, write_atomic};
use crate::time::{iso8601, parse_iso8601, secs_between, try_add_secs};
use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;
use std::sync::{Mutex, TryLockError as TryLock};
use std::time::{Duration, Instant, SystemTime};

const ISSUER: &str = "https://auth.x.ai";
/// `token_endpoint` from https://auth.x.ai/.well-known/openid-configuration.
const TOKEN_URL: &str = "https://auth.x.ai/oauth2/token";
const BILLING_URL: &str = "https://cli-chat-proxy.grok.com/v1/billing?format=credits";

/// Why a fetch produced nothing usable; `health` decides between keeping stale numbers and asking for a sign-in.
#[derive(Clone, Debug, PartialEq)]
pub enum GrokError {
    /// auth.json missing, unreadable, or without an auth.x.ai entry.
    NoCliAuth,
    /// The token endpoint refused the refresh grant (e.g. invalid_grant).
    RefreshFailed(String),
    /// 401/403 with a fresh token.
    Unauthorized(String),
    /// Offline, timeout, 5xx, 429.
    Network(String),
    /// 200 but nothing to chart.
    BadPayload(String),
    /// auth.json busy or unwritable, or changed under us.
    Local(String),
}

impl GrokError {
    pub fn description(&self) -> String {
        match self {
            Self::NoCliAuth => "Grok CLI not signed in — run `grok` once".into(),
            Self::RefreshFailed(why) => format!("Grok CLI token refresh failed ({why}) — run `grok` to sign in again"),
            Self::Unauthorized(what) => format!("{what} rejected — run `grok` to sign in again"),
            Self::Network(why) => format!("Grok unreachable ({why})"),
            Self::BadPayload(why) => format!("Grok returned no usage ({why})"),
            Self::Local(why) => format!("Grok CLI auth file: {why}"),
        }
    }

    pub fn health(&self) -> Health {
        match self {
            Self::Network(_) | Self::BadPayload(_) | Self::Local(_) => Health::ProviderError,
            _ => Health::NeedsAuth,
        }
    }
}

/// One refresh at a time in this process; other processes are kept out by the lock file.
static REFRESHING: Mutex<()> = Mutex::new(());

pub fn fetch(env: &ProviderEnv, now: SystemTime) -> AccountSnapshot {
    // The billing reply names no plan, so the card names the company.
    let mut snap = AccountSnapshot::new(ProviderId::Grok, "xAI", Health::NeedsAuth, now, Source::CliStatus);
    let first = match fetch_cli(env.http.as_ref(), &env.grok_auth, now) {
        Ok(windows) => {
            snap.windows = windows;
            snap.health = Health::Ok;
            return snap;
        }
        Err(e) => e,
    };
    let mut reason = first;
    if let Some(session) = env.web.grok() {
        snap.source = Source::OfficialUsagePage;
        match web_windows(env.http.as_ref(), &session) {
            Ok(windows) => {
                snap.windows = windows;
                snap.health = Health::Ok;
                return snap;
            }
            // Not reaching either says "unknown", not "signed out", so it wins and the last numbers stay.
            Err(e) if reason.health() != Health::ProviderError && e.health() == Health::ProviderError => reason = e,
            Err(_) => {}
        }
    }
    snap.health = reason.health();
    snap.detail = Some(reason.description());
    snap
}

/// grok.com's rolling query buckets per model: no reset time and no weekly pool, so only without the CLI.
const MODELS: [(&str, &str); 3] =
    [("grok-4", "Grok 4 (2h window)"), ("grok-4-heavy", "Grok 4 Heavy (2h window)"), ("grok-3", "Grok 3 (2h window)")];

/// Also how Connect tells a signed-in session from a guest's: only the first has real quota numbers.
pub fn web_windows(http: &dyn HttpClient, session: &GrokSession) -> Result<Vec<UsageWindow>, GrokError> {
    let mut out = Vec::new();
    for (model, label) in MODELS {
        let body = obj([("requestKind", "DEFAULT".into()), ("modelName", model.into())]).to_pretty();
        let req = Request::post("https://grok.com/rest/rate-limits", "application/json", body.into_bytes())
            .header("Cookie", session.cookies.clone())
            .header("Origin", "https://grok.com")
            .header("User-Agent", session.user_agent.clone());
        let resp = send(http, &req, "grok.com session")?;
        let json = Json::parse_bytes(&resp.body).unwrap_or(Json::Null);
        let total = json.get("totalQueries").as_f64().filter(|total| resp.status == 200 && *total > 0.0);
        if let (Some(total), Some(remaining)) = (total, json.get("remainingQueries").as_f64()) {
            let used = (1.0 - remaining / total) * 100.0;
            out.push(UsageWindow::new(format!("session_{model}"), label, Some(used), None));
        }
    }
    if out.is_empty() {
        return Err(GrokError::BadPayload("rate-limits had no query buckets".into()));
    }
    Ok(out)
}

/// A token that is fresh on disk but rejected upstream (revoked, signed out elsewhere) gets one forced refresh.
fn fetch_cli(http: &dyn HttpClient, auth: &Path, now: SystemTime) -> Result<Vec<UsageWindow>, GrokError> {
    let first = token(http, auth, None, now)?;
    match billing(http, &first) {
        Err(GrokError::Unauthorized(_)) => billing(http, &token(http, auth, Some(&first.key), now)?),
        other => other,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: String,
    pub user_id: Option<String>,
    pub expires_at: Option<SystemTime>,
}

/// Refresh when the token is about to expire, or when `rejected` (a fresh-looking token the server just refused) is still
/// what's on disk. If the disk key already differs, someone else rotated it: try that first.
pub fn needs_refresh(expires_at: Option<SystemTime>, disk_key: &str, rejected: Option<&str>, now: SystemTime) -> bool {
    if rejected == Some(disk_key) {
        return true;
    }
    expires_at.is_none_or(|e| secs_between(now, e) <= 60.0)
}

/// The entry keyed `"<issuer>::<client-id>"` whose stored issuer and client match its key.
/// A missing or unparsable file is no sign-in; a file that's there but can't be read (held open, a permissions blip)
/// is a local problem, which keeps the last numbers on screen.
fn load(auth: &Path) -> Result<(Json, String, Entry), GrokError> {
    let bytes = match crate::storage::read_retrying(auth) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(GrokError::NoCliAuth),
        Err(e) => return Err(GrokError::Local(format!("cannot read it ({})", e.kind()))),
    };
    let all = Json::parse_bytes(&bytes).map_err(|_| GrokError::NoCliAuth)?;
    for (id, e) in all.members().unwrap_or_default() {
        let client = e.get("oidc_client_id").as_str().unwrap_or_default();
        if !id.starts_with(&format!("{ISSUER}::"))
            || e.get("oidc_issuer").as_str() != Some(ISSUER)
            || *id != format!("{ISSUER}::{client}")
        {
            continue;
        }
        let Some(key) = e.get("key").as_str() else { continue };
        let entry = Entry {
            key: key.to_owned(),
            user_id: e.get("user_id").as_str().map(str::to_owned),
            expires_at: e.get("expires_at").as_str().and_then(parse_iso8601),
        };
        return Ok((all.clone(), id.clone(), entry));
    }
    Err(GrokError::NoCliAuth)
}

/// A usable access token. Pass the key the server just rejected to force a refresh of it.
pub fn token(http: &dyn HttpClient, auth: &Path, rejected: Option<&str>, now: SystemTime) -> Result<Entry, GrokError> {
    if !interrupted_writes(auth).is_empty() {
        finish_interrupted_write(auth);
    }
    let (_, _, entry) = load(auth)?;
    if !needs_refresh(entry.expires_at, &entry.key, rejected, now) {
        return Ok(entry);
    }
    let _one = REFRESHING.lock().unwrap_or_else(|e| e.into_inner());
    refresh(http, auth, rejected, now)
}

/// Waits up to `limit` for a token renewal under way, before Pulse goes: once xAI has answered, the old refresh token is
/// spent, and only the file about to be written has the new one. False when it still runs.
pub fn finish_refresh(limit: Duration) -> bool {
    finished(&REFRESHING, limit)
}

fn finished(refreshing: &Mutex<()>, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    while matches!(refreshing.try_lock(), Err(TryLock::WouldBlock)) {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

/// Pulse was ended (Task Manager, a shutdown) between writing a renewed sign-in and renaming it over auth.json. The
/// copy may hold the only refresh token that still works, so it takes auth.json's place when nothing has written that
/// file since and it is the same account; otherwise it is only a spare copy of a sign-in, and goes.
fn finish_interrupted_write(auth: &Path) {
    let _one = REFRESHING.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(_lock) = lock_file(auth) else { return }; // busy: the next check tries again
    let modified = |path: &Path| std::fs::metadata(path).and_then(|m| m.modified()).ok();
    for copy in interrupted_writes(auth) {
        let current = load(auth);
        if matches!(current, Err(GrokError::Local(_))) {
            return; // can't tell yet
        }
        let finishes = match (current, load(&copy)) {
            (Ok((_, id, entry)), Ok((_, copy_id, new))) => {
                id == copy_id
                    && entry.user_id == new.user_id
                    && new.expires_at > entry.expires_at
                    && modified(&copy) > modified(auth)
            }
            _ => false,
        };
        // A copy that can't be moved now stays for the next check: it may hold the only good token.
        let _ = if finishes { rename_over(&copy, auth) } else { std::fs::remove_file(&copy) };
    }
}

/// Waits up to two seconds for the CLI's lock file, then gives up as busy.
fn lock_file(auth: &Path) -> Result<File, GrokError> {
    let path = auth.with_file_name(format!("{}.lock", auth.file_name().unwrap_or_default().to_string_lossy()));
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(|_| GrokError::Local("cannot open lock".into()))?;
    for attempt in 0..10 {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if attempt < 9 => std::thread::sleep(Duration::from_millis(200)),
            Err(_) => break,
        }
    }
    Err(GrokError::Local("busy".into()))
}

fn refresh(http: &dyn HttpClient, auth: &Path, rejected: Option<&str>, now: SystemTime) -> Result<Entry, GrokError> {
    let _lock = lock_file(auth)?; // unlocked when dropped
    // Someone else may have refreshed while we waited for the lock.
    let (all, id, current) = load(auth)?;
    if !needs_refresh(current.expires_at, &current.key, rejected, now) {
        return Ok(current);
    }
    let entry = all.get(&id);
    let (Some(refresh_token), Some(client_id)) =
        (entry.get("refresh_token").as_str(), entry.get("oidc_client_id").as_str())
    else {
        return Err(GrokError::NoCliAuth);
    };
    let body =
        form_encode(&[("grant_type", "refresh_token"), ("refresh_token", refresh_token), ("client_id", client_id)]);
    let req = Request::post(TOKEN_URL, "application/x-www-form-urlencoded", body.into_bytes());
    let resp = match send(http, &req, "refresh") {
        Err(GrokError::Unauthorized(_)) => return Err(GrokError::RefreshFailed("HTTP 401".into())),
        other => other?,
    };
    if resp.status == 429 {
        return Err(GrokError::Network("HTTP 429".into()));
    }
    let json = Json::parse_bytes(&resp.body).map_err(|_| GrokError::Network("refresh: not JSON".into()))?;
    let Some(access) = json.get("access_token").as_str().filter(|_| resp.status == 200) else {
        // 400-class with an OAuth error code: the grant itself is dead; anything else is transient.
        return Err(match json.get("error").as_str() {
            Some(code) => GrokError::RefreshFailed(code.into()),
            None => GrokError::Network(format!("refresh HTTP {}", resp.status)),
        });
    };
    // A lifetime no clock can hold counts as expired now, so the next fetch refreshes again.
    let expires = try_add_secs(now, json.get("expires_in").as_f64().unwrap_or(3600.0)).unwrap_or(now);

    // Re-read: the CLI may have rewritten the file during the request. Merge only into an entry that is still the same
    // account and still holds the refresh token we spent; anything else means the CLI's state wins. If it can't be
    // read back, the copy from before the request takes the new token: the old refresh token is spent already, so
    // dropping the new one would sign the user out.
    let mut fresh = match load(auth) {
        Ok((fresh, _, _)) => fresh,
        Err(GrokError::Local(_)) => all.clone(),
        Err(e) => return Err(e),
    };
    let mine = fresh.get(&id).clone();
    if mine.members().is_none() {
        return Err(GrokError::Local("CLI account removed during refresh".into()));
    }
    if mine.get("user_id") != entry.get("user_id") {
        return Err(GrokError::Local("CLI account switched during refresh".into()));
    }
    if mine.get("refresh_token").as_str() != Some(refresh_token) {
        if let Some(key) = mine.get("key").as_str().filter(|k| *k != current.key) {
            return Ok(Entry {
                key: key.into(),
                user_id: mine.get("user_id").as_str().map(str::to_owned),
                expires_at: mine.get("expires_at").as_str().and_then(parse_iso8601),
            });
        }
        return Err(GrokError::Local("auth.json changed during refresh".into()));
    }
    let mut updated = mine;
    updated.set("key", access.into());
    updated.set("expires_at", iso8601(expires).into());
    if let Some(rotated) = json.get("refresh_token").as_str() {
        updated.set("refresh_token", rotated.into()); // rotation must persist
    }
    fresh.set(&id, updated);
    write_atomic(auth, fresh.to_pretty().as_bytes())
        .map_err(|_| GrokError::Local("cannot replace auth file".into()))?;
    Ok(Entry { key: access.into(), user_id: current.user_id, expires_at: Some(expires) })
}

/// Transport failures map to `Network`, 401/403 to `Unauthorized`, 5xx to `Network`.
fn send(http: &dyn HttpClient, req: &Request, what: &str) -> Result<Response, GrokError> {
    let resp = http.send(req).map_err(GrokError::Network)?;
    match resp.status {
        401 | 403 => Err(GrokError::Unauthorized(what.into())),
        0 | 500.. => Err(GrokError::Network(format!("HTTP {}", resp.status))),
        _ => Ok(resp),
    }
}

fn billing(http: &dyn HttpClient, auth: &Entry) -> Result<Vec<UsageWindow>, GrokError> {
    let mut req = Request::get(BILLING_URL)
        .header("Authorization", format!("Bearer {}", auth.key))
        .header("X-XAI-Token-Auth", "xai-grok-cli"); // what the CLI itself sends
    if let Some(uid) = &auth.user_id {
        req = req.header("x-userid", uid.clone());
    }
    let resp = send(http, &req, "Grok CLI token")?;
    let config = Json::parse_bytes(&resp.body)
        .ok()
        .map(|j| j.get("config").clone())
        .filter(|c| resp.status == 200 && c.members().is_some());
    let config = config.ok_or_else(|| GrokError::BadPayload(format!("billing HTTP {}", resp.status)))?;
    let windows = billing_windows(&config);
    if windows.is_empty() {
        return Err(GrokError::BadPayload("no credit windows".into()));
    }
    Ok(windows)
}

/// `config` from /v1/billing, in either schema seen: credits (`currentPeriod`, `creditUsagePercent`, `productUsage[]`)
/// or legacy (`used.val` / `monthlyLimit.val` with the billing period). The proxy writes protobuf JSON, which leaves out
/// zero values: a credits payload without `creditUsagePercent` is 0% used, not unknown. A legacy limit of 0 has no
/// meaningful percent, so the window carries none and the ring shows a dash while staying connected.
pub fn billing_windows(config: &Json) -> Vec<UsageWindow> {
    let date = |v: &Json| v.as_str().and_then(parse_iso8601);
    // {"val": 12.5}, {"val": "1200"} (int64 as a string), or {} (protobuf zero)
    let val = |key: &str| -> Option<f64> {
        let boxed = config.get(key);
        boxed.members()?;
        match boxed.get("val") {
            Json::Number(n) => Some(*n),
            Json::String(s) => s.parse().ok(),
            Json::Null => Some(0.0),
            _ => None,
        }
    };
    let period = config.get("currentPeriod");
    if period.members().is_some() {
        let resets = date(period.get("end"));
        let kind = period.get("type").as_str().unwrap_or_default();
        let cycle = if kind.contains("WEEKLY") {
            Some(CreditPeriod::Weekly)
        } else if kind.contains("MONTHLY") {
            Some(CreditPeriod::Monthly)
        } else {
            None
        };
        let label = match cycle {
            Some(c) => format!("Credits ({})", c.key()),
            None => "Credits".into(),
        };
        let total = config.get("creditUsagePercent").as_f64().unwrap_or(0.0);
        let mut out =
            vec![UsageWindow { credit_period: cycle, ..UsageWindow::new("period_all", label, Some(total), resets) }];
        for item in config.get("productUsage").items() {
            let Some(product) = item.get("product").as_str() else { continue };
            let name = match product {
                "GrokBuild" => "Grok Build",
                "GrokChat" => "Grok Chat",
                "GrokImagine" => "Grok Imagine",
                other => other,
            };
            out.push(UsageWindow::new(
                format!("period_{product}"),
                name,
                Some(item.get("usagePercent").as_f64().unwrap_or(0.0)),
                resets,
            ));
        }
        return out;
    }
    let (Some(used), Some(limit)) = (val("used"), val("monthlyLimit")) else { return Vec::new() };
    let (start, end) = (date(config.get("billingPeriodStart")), date(config.get("billingPeriodEnd")));
    let weekly = matches!((start, end), (Some(s), Some(e)) if secs_between(s, e) <= 8.0 * 86_400.0);
    let label = if weekly { "Credits (weekly)" } else { "Credits (monthly)" };
    vec![UsageWindow::new("period_all", label, (limit > 0.0).then(|| (used / limit * 100.0).min(100.0)), end)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::fake::{FakeHttp, reply};
    use crate::providers::testenv::{env, write};
    use crate::storage::tests::TempDir;
    use crate::time::{add_secs, from_unix};
    use std::sync::Arc;

    const BILLING: &str = r#"{"config": {"currentPeriod": {"type": "BILLING_PERIOD_WEEKLY", "end": "2026-12-01T00:00:00.5Z"},
        "creditUsagePercent": 39, "productUsage": [{"product": "GrokBuild", "usagePercent": 30}, {"product": "GrokChat"}]}}"#;

    fn now() -> SystemTime {
        from_unix(1_800_000_000.0)
    }

    fn auth(dir: &TempDir, expires: SystemTime) -> std::path::PathBuf {
        let path = dir.0.join(".grok/auth.json");
        let text = format!(
            r#"{{"other::x": {{"key": "keep-me"}}, "https://auth.x.ai::cli": {{"oidc_issuer": "https://auth.x.ai", "oidc_client_id": "cli",
            "key": "old-key", "refresh_token": "rt-1", "user_id": "u1", "expires_at": "{}"}}}}"#,
            iso8601(expires)
        );
        write(&path, &text);
        path
    }

    #[test]
    fn credits_schema_with_shares_and_protobuf_zeros() {
        let w = billing_windows(Json::parse(BILLING).unwrap().get("config"));
        assert_eq!(
            (w[0].id.as_str(), w[0].label.as_str(), w[0].percent_used),
            ("period_all", "Credits (weekly)", Some(39.0))
        );
        assert_eq!(w[0].credit_period, Some(CreditPeriod::Weekly));
        assert_eq!((w[2].label.as_str(), w[2].percent_used), ("Grok Chat", Some(0.0)));
        let zero = billing_windows(&Json::parse(r#"{"currentPeriod": {}}"#).unwrap());
        assert_eq!(zero[0].percent_used, Some(0.0));
    }

    #[test]
    fn the_grok_com_session_serves_when_the_cli_gives_nothing() {
        use crate::providers::web::tests::FakeWeb;
        const QUOTA: &str = r#"{"totalQueries": 80, "remainingQueries": 60}"#;
        let session = || GrokSession { cookies: "sso=made-up".into(), user_agent: "Edge".into() };
        // No CLI sign-in, unless `billing` says what its endpoint answers.
        let read = |billing: Option<u16>, web: (u16, &'static str), connected: bool| {
            let dir = TempDir::new("grok-web");
            if billing.is_some() {
                auth(&dir, add_secs(now(), 3600.0));
            }
            let http = Arc::new(FakeHttp::new(move |req| {
                if req.url == BILLING_URL {
                    return reply(billing.expect("no CLI sign-in"), BILLING);
                }
                assert!(connected && req.url == "https://grok.com/rest/rate-limits", "{}", req.url);
                assert!(req.headers.contains(&("Cookie", "sso=made-up".into())));
                assert!(req.headers.contains(&("User-Agent", "Edge".into())));
                let heavy = String::from_utf8_lossy(req.body.as_ref().unwrap()).contains("grok-4-heavy");
                if heavy { reply(200, r#"{"totalQueries": 0}"#) } else { reply(web.0, web.1) }
            }));
            let web = Arc::new(FakeWeb { claude: None, grok: connected.then(session) });
            fetch(&ProviderEnv { web, ..env(&dir, http) }, now())
        };
        let snap = read(None, (200, QUOTA), true);
        assert_eq!((snap.health, snap.source), (Health::Ok, Source::OfficialUsagePage));
        let shown: Vec<_> = snap.windows.iter().map(|w| (w.label.as_str(), w.percent_used)).collect();
        assert_eq!(shown, [("Grok 4 (2h window)", Some(25.0)), ("Grok 3 (2h window)", Some(25.0))]);
        let snap = read(Some(200), (200, QUOTA), true);
        assert_eq!(
            (snap.source, snap.windows[0].id.as_str()),
            (Source::CliStatus, "period_all"),
            "the CLI comes first"
        );

        let why = |snap: AccountSnapshot| (snap.health, snap.detail.unwrap());
        let signed_out = (Health::NeedsAuth, GrokError::NoCliAuth.description());
        assert_eq!(why(read(None, (200, QUOTA), false)), signed_out);
        assert_eq!(why(read(None, (401, ""), true)), signed_out);
        assert_eq!(why(read(None, (503, ""), true)), (Health::ProviderError, "Grok unreachable (HTTP 503)".into()));
        let cli = (Health::ProviderError, "Grok unreachable (HTTP 500)".into());
        assert_eq!(why(read(Some(500), (401, ""), true)), cli, "the first reason that isn't about the sign-in");
    }

    #[test]
    fn legacy_schema() {
        let parse = |t: &str| billing_windows(&Json::parse(t).unwrap());
        let weekly = parse(
            r#"{"used": {"val": "12"}, "monthlyLimit": {"val": 48}, "billingPeriodStart": "2026-11-01T00:00:00Z", "billingPeriodEnd": "2026-11-08T00:00:00Z"}"#,
        );
        assert_eq!((weekly[0].label.as_str(), weekly[0].percent_used), ("Credits (weekly)", Some(25.0)));
        let no_limit = parse(r#"{"used": {}, "monthlyLimit": {}}"#);
        assert_eq!((no_limit[0].label.as_str(), no_limit[0].percent_used), ("Credits (monthly)", None));
        assert!(parse("{}").is_empty());
    }

    #[test]
    fn fresh_token_reads_billing_without_refresh() {
        let dir = TempDir::new("grok-fresh");
        auth(&dir, add_secs(now(), 3600.0));
        let http = Arc::new(FakeHttp::new(|req| {
            assert!(
                req.headers.contains(&("Authorization", "Bearer old-key".into()))
                    && req.headers.contains(&("x-userid", "u1".into()))
            );
            reply(200, BILLING)
        }));
        let snap = fetch(&env(&dir, http.clone()), now());
        assert_eq!((snap.health, snap.windows.len()), (Health::Ok, 3));
        assert_eq!(http.urls(), [BILLING_URL]);
    }

    #[test]
    fn expiring_token_is_refreshed_and_saved_keeping_other_accounts() {
        let dir = TempDir::new("grok-refresh");
        let path = auth(&dir, add_secs(now(), 30.0));
        let http = Arc::new(FakeHttp::new(|req| {
            if req.url == TOKEN_URL {
                assert_eq!(
                    req.body.as_deref(),
                    Some(&b"grant_type=refresh_token&refresh_token=rt-1&client_id=cli"[..])
                );
                reply(200, r#"{"access_token": "new-key", "expires_in": 21600, "refresh_token": "rt-2"}"#)
            } else {
                assert!(req.headers.contains(&("Authorization", "Bearer new-key".into())));
                reply(200, BILLING)
            }
        }));
        assert_eq!(fetch(&env(&dir, http), now()).health, Health::Ok);
        let saved = Json::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let entry = saved.get("https://auth.x.ai::cli");
        assert_eq!((entry.get("key").as_str(), entry.get("refresh_token").as_str()), (Some("new-key"), Some("rt-2")));
        assert_eq!(entry.get("expires_at").as_str(), Some(iso8601(add_secs(now(), 21600.0)).as_str()));
        assert_eq!(saved.get("other::x").get("key").as_str(), Some("keep-me"));
    }

    #[test]
    fn a_rejected_fresh_token_gets_one_forced_refresh() {
        let dir = TempDir::new("grok-rejected");
        auth(&dir, add_secs(now(), 3600.0));
        let http = Arc::new(FakeHttp::new(|req| match req.url.as_str() {
            TOKEN_URL => reply(200, r#"{"access_token": "new-key"}"#),
            _ if req.headers.contains(&("Authorization", "Bearer old-key".into())) => reply(401, ""),
            _ => reply(200, BILLING),
        }));
        assert_eq!(fetch(&env(&dir, http.clone()), now()).health, Health::Ok);
        assert_eq!(http.urls(), [BILLING_URL, TOKEN_URL, BILLING_URL]);
    }

    #[test]
    fn failures_and_their_health() {
        let cases: [(&str, u16, &str, Health, &str); 4] = [
            (
                "dead grant",
                400,
                r#"{"error": "invalid_grant"}"#,
                Health::NeedsAuth,
                "Grok CLI token refresh failed (invalid_grant) — run `grok` to sign in again",
            ),
            ("throttled", 429, "{}", Health::ProviderError, "Grok unreachable (HTTP 429)"),
            ("outage", 503, "", Health::ProviderError, "Grok unreachable (HTTP 503)"),
            (
                "revoked",
                401,
                "",
                Health::NeedsAuth,
                "Grok CLI token refresh failed (HTTP 401) — run `grok` to sign in again",
            ),
        ];
        for (name, status, body, health, detail) in cases {
            let dir = TempDir::new("grok-fail");
            auth(&dir, add_secs(now(), 10.0));
            let http = Arc::new(FakeHttp::new(move |_| reply(status, body)));
            let snap = fetch(&env(&dir, http), now());
            assert_eq!((snap.health, snap.detail.as_deref()), (health, Some(detail)), "{name}");
        }
        let dir = TempDir::new("grok-none");
        let snap = fetch(&env(&dir, Arc::new(FakeHttp::new(|_| panic!("no call")))), now());
        assert_eq!(
            (snap.health, snap.detail.as_deref()),
            (Health::NeedsAuth, Some("Grok CLI not signed in — run `grok` once"))
        );
    }

    #[test]
    fn an_auth_file_that_cant_be_read_is_not_a_sign_out() {
        let dir = TempDir::new("grok-unreadable");
        std::fs::create_dir_all(dir.0.join(".grok/auth.json")).unwrap(); // there, but no file to read
        let snap = fetch(&env(&dir, Arc::new(FakeHttp::new(|_| panic!("no call")))), now());
        assert_eq!(snap.health, Health::ProviderError, "keeps the last numbers instead of asking for a sign-in");
        assert!(snap.detail.as_deref().is_some_and(|d| d.starts_with("Grok CLI auth file: cannot read it")));
    }

    #[cfg(unix)]
    #[test]
    fn a_rotated_token_is_kept_when_the_file_cant_be_read_back() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new("grok-reread");
        let path = auth(&dir, add_secs(now(), 30.0));
        let held = path.clone();
        let http = Arc::new(FakeHttp::new(move |req| {
            if req.url == TOKEN_URL {
                // Something holds the file while the token request is out: it can't be read back afterwards.
                std::fs::set_permissions(&held, std::fs::Permissions::from_mode(0o000)).unwrap();
                reply(200, r#"{"access_token": "new-key", "expires_in": 21600, "refresh_token": "rt-2"}"#)
            } else {
                reply(200, BILLING)
            }
        }));
        assert_eq!(fetch(&env(&dir, http), now()).health, Health::Ok);
        let saved = Json::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let entry = saved.get("https://auth.x.ai::cli");
        assert_eq!((entry.get("key").as_str(), entry.get("refresh_token").as_str()), (Some("new-key"), Some("rt-2")));
        assert_eq!(saved.get("other::x").get("key").as_str(), Some("keep-me"));
    }

    /// What a Pulse killed between writing the new sign-in and renaming it over auth.json leaves behind.
    #[test]
    fn a_killed_writes_copy_is_put_in_place_or_removed() {
        let http = FakeHttp::new(|_| panic!("no call: the copy or the file holds a good token"));
        let entry = |key: &str, user: &str| {
            format!(
                r#"{{"https://auth.x.ai::c1": {{"key": "{key}", "refresh_token": "r-{key}", "user_id": "{user}",
                "oidc_issuer": "https://auth.x.ai", "oidc_client_id": "c1", "expires_at": "{}"}}}}"#,
                iso8601(try_add_secs(now(), if key == "spent" { 0.0 } else { 7200.0 }).unwrap())
            )
        };
        let half = entry("new", "u1")[..80].to_owned();
        // (auth.json, the copy, seconds the copy is newer, the key Pulse then uses)
        for (case, file, copy, newer, key) in [
            ("finished", Some(entry("spent", "u1")), entry("new", "u1"), 5, Some("new")),
            ("the CLI wrote later", Some(entry("cli", "u1")), entry("new", "u1"), -5, Some("cli")),
            ("another account", Some(entry("cli", "u2")), entry("new", "u1"), 5, Some("cli")),
            ("half written", Some(entry("cli", "u1")), half, 5, Some("cli")),
            ("signed out since", None, entry("new", "u1"), 5, None),
        ] {
            let dir = TempDir::new("grok-killed");
            let path = dir.0.join("auth.json");
            let base = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
            let put = |path: &Path, text: &str, at: SystemTime| {
                std::fs::write(path, text).unwrap();
                File::options().write(true).open(path).unwrap().set_modified(at).unwrap();
            };
            if let Some(file) = &file {
                put(&path, file, base);
            }
            let at = if newer > 0 { base + Duration::from_secs(5) } else { base - Duration::from_secs(5) };
            put(&dir.0.join(".auth.json.4711-0.tmp"), &copy, at);
            for theirs in [".auth.json.tmp", ".auth.json.cli-1.tmp", ".other.json.4711-0.tmp"] {
                put(&dir.0.join(theirs), "the CLI's own", at);
            }
            assert_eq!(token(&http, &path, None, now()).ok().map(|e| e.key).as_deref(), key, "{case}");
            assert!(!dir.0.join(".auth.json.4711-0.tmp").exists(), "{case}: the copy is gone");
            for theirs in [".auth.json.tmp", ".auth.json.cli-1.tmp", ".other.json.4711-0.tmp"] {
                assert!(dir.0.join(theirs).exists(), "{case}: {theirs} isn't Pulse's");
            }
        }
    }

    #[test]
    fn quitting_waits_for_a_renewal_under_way_but_not_for_ever() {
        let renewal = Arc::new(Mutex::new(()));
        assert!(finished(&renewal, Duration::ZERO), "nothing under way");
        let held = renewal.lock().unwrap();
        assert!(!finished(&renewal, Duration::from_millis(30)));
        let waiting = renewal.clone();
        let quit = std::thread::spawn(move || finished(&waiting, Duration::from_secs(20)));
        std::thread::sleep(Duration::from_millis(30));
        assert!(!quit.is_finished());
        drop(held);
        assert!(quit.join().unwrap());
    }

    #[test]
    fn needs_refresh_rules() {
        let n = now();
        assert!(needs_refresh(None, "k", None, n));
        assert!(needs_refresh(Some(add_secs(n, 60.0)), "k", None, n));
        assert!(!needs_refresh(Some(add_secs(n, 61.0)), "k", None, n));
        assert!(needs_refresh(Some(add_secs(n, 3600.0)), "k", Some("k"), n));
        assert!(!needs_refresh(Some(add_secs(n, 3600.0)), "k2", Some("k"), n), "someone else rotated it");
    }
}
