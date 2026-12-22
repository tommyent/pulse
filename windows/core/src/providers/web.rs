//! What Connect… leaves behind: a claude.ai session in Pulse's own web view and a grok.com cookie header. The readers
//! turn to it only when the CLI's own sign-in gave nothing, and only once someone has connected.

use crate::json::{Json, obj};
use crate::model::ProviderId;
use crate::storage;
use std::io;
use std::path::PathBuf;

/// Asks claude.ai, from a page of its own, for the usage its settings show: the organization that can chat, or the
/// first. Gives a JSON text, or null when signed out.
pub const CLAUDE_USAGE_SCRIPT: &str = "(async () => {
    const read = path => fetch(path, {headers: {accept: 'application/json'}}).then(r => r.ok ? r.json() : null);
    const orgs = await read('/api/organizations');
    if (!orgs || !orgs.length) { return null; }
    const org = orgs.find(o => (o.capabilities || []).includes('chat')) || orgs[0];
    const usage = await read('/api/organizations/' + org.uuid + '/usage');
    return usage && JSON.stringify(usage);
})()";

/// What claude.ai's own page said.
#[derive(Clone, Debug, PartialEq)]
pub enum ClaudePage {
    Usage(Json),
    SignedOut,
    /// The page never loaded, which says nothing about the sign-in.
    NotLoaded,
}

impl ClaudePage {
    /// From the browser's reply to `Runtime.evaluate` with `CLAUDE_USAGE_SCRIPT`.
    pub fn from_reply(reply: &str) -> ClaudePage {
        let reply = Json::parse(reply).unwrap_or(Json::Null);
        if reply.get("result").members().is_none() || !reply.get("exceptionDetails").is_null() {
            return Self::NotLoaded; // a request that never got out throws
        }
        match reply.get("result").get("value").as_str().map(Json::parse) {
            Some(Ok(usage)) if usage.members().is_some() => Self::Usage(usage),
            _ => Self::SignedOut,
        }
    }
}

// No Debug: it holds a sign-in.
#[derive(Clone, PartialEq)]
pub struct GrokSession {
    /// The Cookie header saved when it was connected.
    pub cookies: String,
    /// The web view's own, which grok.com saw at the sign-in.
    pub user_agent: String,
}

pub trait WebSession: Send + Sync {
    /// Someone signed in to claude.ai with Connect…. Until then `claude_usage` is never called: it starts a browser.
    fn claude_connected(&self) -> bool;
    fn claude_usage(&self) -> ClaudePage;
    /// `None` until someone has connected Grok. Starts no browser.
    fn grok(&self) -> Option<GrokSession>;
}

/// Nobody has connected anything.
pub struct NoWeb;

impl WebSession for NoWeb {
    fn claude_connected(&self) -> bool {
        false
    }

    fn claude_usage(&self) -> ClaudePage {
        ClaudePage::NotLoaded
    }

    fn grok(&self) -> Option<GrokSession> {
        None
    }
}

/// The Cookie header for grok.com from a browser's `(domain, name, value)` cookies. Guests get cookies too: only `sso`
/// marks a signed-in account.
pub fn grok_cookie_header(cookies: &[(String, String, String)]) -> Option<String> {
    let mine: Vec<_> = cookies
        .iter()
        .filter(|(domain, ..)| {
            let domain = domain.trim_start_matches('.');
            domain == "grok.com" || domain.ends_with(".grok.com")
        })
        .collect();
    mine.iter()
        .any(|(_, name, _)| name == "sso")
        .then(|| mine.iter().map(|(_, name, value)| format!("{name}={value}")).collect::<Vec<_>>().join("; "))
}

/// How a sign-in is encrypted for this user of this PC, and read back.
#[derive(Clone, Copy)]
pub struct Seal {
    pub close: fn(&[u8]) -> Option<Vec<u8>>,
    pub open: fn(&[u8]) -> Option<Vec<u8>>,
}

/// What Connect… keeps in Pulse's folder: that claude.ai was connected (its session stays in the web view's own folder)
/// and grok.com's cookies, sealed.
pub struct Store {
    pub dir: PathBuf,
    pub seal: Seal,
}

impl Store {
    fn claude(&self) -> PathBuf {
        self.dir.join("claude-connected")
    }

    fn grok_file(&self) -> PathBuf {
        self.dir.join("grok-session")
    }

    pub fn claude_connected(&self) -> bool {
        self.claude().is_file()
    }

    pub fn connect_claude(&self) -> io::Result<()> {
        storage::write_atomic(&self.claude(), b"")
    }

    pub fn grok(&self) -> Option<GrokSession> {
        let sealed = storage::read_retrying(&self.grok_file()).ok()?;
        let json = Json::parse_bytes(&(self.seal.open)(&sealed)?).ok()?;
        let text = |key| json.get(key).as_str().map(str::to_owned);
        Some(GrokSession { cookies: text("cookies")?, user_agent: text("userAgent")? })
    }

    pub fn connect_grok(&self, session: &GrokSession) -> io::Result<()> {
        let json =
            obj([("cookies", session.cookies.as_str().into()), ("userAgent", session.user_agent.as_str().into())]);
        let sealed = (self.seal.close)(json.to_pretty().as_bytes());
        storage::write_atomic(&self.grok_file(), &sealed.ok_or_else(|| io::Error::other("couldn't encrypt it"))?)
    }

    /// Disconnect. After an error the sign-in is still there.
    pub fn forget(&self, account: ProviderId) -> io::Result<()> {
        let path = match account {
            ProviderId::Claude => self.claude(),
            ProviderId::Grok => self.grok_file(),
            _ => return Ok(()),
        };
        match storage::remove(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}

/// The two sites and the sign-ins they offer, subdomains included.
const SIGN_IN_HOSTS: [&str; 12] = [
    "claude.ai",
    "claude.com",
    "anthropic.com",
    "grok.com",
    "x.ai",
    "x.com",
    "twitter.com",
    "accounts.google.com",
    "appleid.apple.com",
    "login.microsoftonline.com",
    "login.live.com",
    // Claude's single sign-on, which sends on to the company's own page.
    "workos.com",
];

/// Where a Connect window may go: the hosts above, and any host one of them redirects to (a company's own sign-in).
/// Other links don't open in it.
#[derive(Default)]
pub struct Gate {
    led_to: Vec<String>,
}

impl Gate {
    pub fn allows(&mut self, url: &str, redirected: bool) -> bool {
        if url == "about:blank" {
            return true; // a pop-up before its first page
        }
        let Some(host) = https_host(url) else { return false };
        let within = |site: &str| host.strip_suffix(site).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'));
        if SIGN_IN_HOSTS.iter().any(|site| within(site)) || self.led_to.contains(&host) {
            return true;
        }
        if redirected {
            self.led_to.push(host);
        }
        redirected
    }
}

/// The host of an https address on the usual port with no user name in it.
pub fn https_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let plain = !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'));
    plain.then(|| host.to_ascii_lowercase())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::storage::tests::TempDir;

    /// Not encryption: it shows only that what is written went through the seal.
    const FLIP: Seal = Seal { close: flip, open: flip };

    fn flip(bytes: &[u8]) -> Option<Vec<u8>> {
        Some(bytes.iter().map(|b| b ^ 0x5a).collect())
    }

    #[test]
    fn connect_keeps_each_sign_in_until_its_own_disconnect() {
        let dir = TempDir::new("connect");
        let store = Store { dir: dir.0.clone(), seal: FLIP };
        assert!(!store.claude_connected() && store.grok().is_none());
        let session = GrokSession { cookies: "sso=made-up".into(), user_agent: "Edge".into() };
        store.connect_claude().unwrap();
        store.connect_grok(&session).unwrap();
        assert!(store.claude_connected() && store.grok() == Some(session));
        for file in std::fs::read_dir(&dir.0).unwrap().flatten() {
            let bytes = std::fs::read(file.path()).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains("made-up"), "{:?} holds the cookie bare", file.path());
        }
        store.forget(ProviderId::Claude).unwrap();
        assert!(!store.claude_connected() && store.grok().is_some());
        store.forget(ProviderId::Grok).unwrap();
        store.forget(ProviderId::Grok).unwrap();
        assert!(store.grok().is_none());
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0, "nothing is left behind");
    }

    #[test]
    fn a_session_that_cant_be_sealed_isnt_saved_and_one_from_elsewhere_isnt_read() {
        let dir = TempDir::new("connect-seal");
        let broken = Store { dir: dir.0.clone(), seal: Seal { close: |_| None, open: |_| None } };
        let session = GrokSession { cookies: "sso=made-up".into(), user_agent: "Edge".into() };
        assert!(broken.connect_grok(&session).is_err());
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
        Store { dir: dir.0.clone(), seal: FLIP }.connect_grok(&session).unwrap();
        assert!(broken.grok().is_none());
    }

    #[test]
    fn the_window_goes_only_to_the_sign_in_pages() {
        let mut gate = Gate::default();
        for url in [
            "about:blank",
            "https://claude.ai/login",
            "https://grok.com",
            "https://accounts.x.ai/sign-in?redirect=grok-com",
            "https://accounts.google.com/o/oauth2/v2/auth?x=1",
            "https://api.workos.com/sso/authorize",
        ] {
            assert!(gate.allows(url, false), "{url}");
        }
        for url in [
            "http://claude.ai/login",
            "https://claude.ai.evil.test/login",
            "https://notclaude.ai/",
            "https://claude.ai@evil.test/",
            "https://claude.ai:8443/",
            "https://evil.test\\@claude.ai/",
            "https://www.google.com/",
            "file:///C:/Windows/win.ini",
            "ms-settings:privacy",
            "https://",
        ] {
            assert!(!gate.allows(url, false), "{url}");
        }
        assert!(!gate.allows("https://login.company.test/saml", false));
        assert!(gate.allows("https://login.company.test/saml", true), "single sign-on sent it there");
        assert!(gate.allows("https://login.company.test/password", false), "and the page goes on there");
        assert!(!gate.allows("http://login.company.test/", true));
        assert!(!Gate::default().allows("https://login.company.test/password", false), "for that window only");
    }

    #[test]
    fn claude_ais_answer_says_whether_it_is_about_the_sign_in() {
        let page = ClaudePage::from_reply;
        let usage = r#"{"result": {"type": "string", "value": "{\"five_hour\": {\"utilization\": 14}}"}}"#;
        assert!(
            matches!(page(usage), ClaudePage::Usage(j) if j.get("five_hour").get("utilization").as_f64() == Some(14.0))
        );
        assert_eq!(page(r#"{"result": {"type": "object", "subtype": "null", "value": null}}"#), ClaudePage::SignedOut);
        let offline = r#"{"result": {"type": "object"}, "exceptionDetails": {"text": "Uncaught (in promise)"}}"#;
        assert_eq!(page(offline), ClaudePage::NotLoaded);
        assert_eq!(page(""), ClaudePage::NotLoaded);
    }

    pub struct FakeWeb {
        /// `None` is "never connected": asking for the page then fails the test.
        pub claude: Option<ClaudePage>,
        pub grok: Option<GrokSession>,
    }

    impl WebSession for FakeWeb {
        fn claude_connected(&self) -> bool {
            self.claude.is_some()
        }

        fn claude_usage(&self) -> ClaudePage {
            self.claude.clone().expect("a browser was started for claude.ai before anyone used Connect")
        }

        fn grok(&self) -> Option<GrokSession> {
            self.grok.clone()
        }
    }

    #[test]
    fn only_a_signed_in_grok_session_has_a_cookie_header() {
        let cookie = |d: &str, n: &str, v: &str| (d.to_owned(), n.to_owned(), v.to_owned());
        let guest = cookie(".grok.com", "theme", "dark");
        assert_eq!(grok_cookie_header(std::slice::from_ref(&guest)), None);
        let other = [cookie("notgrok.com", "sso", "x"), cookie("grok.com.evil.test", "sso", "x"), guest.clone()];
        assert_eq!(grok_cookie_header(&other), None);
        let signed_in = [guest, cookie("claude.ai", "session", "no"), cookie("accounts.grok.com", "sso", "made-up")];
        assert_eq!(grok_cookie_header(&signed_in).as_deref(), Some("theme=dark; sso=made-up"));
    }
}
