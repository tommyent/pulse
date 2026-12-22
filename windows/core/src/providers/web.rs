//! What Connect… leaves behind: a claude.ai session in Pulse's own web view and a grok.com cookie header. The readers
//! turn to it only when the CLI's own sign-in gave nothing, and only once someone has connected.

use crate::json::Json;

/// What claude.ai's own page said.
#[derive(Clone, Debug, PartialEq)]
pub enum ClaudePage {
    Usage(Json),
    SignedOut,
    /// The page never loaded, which says nothing about the sign-in.
    NotLoaded,
}

#[derive(Clone, Debug, PartialEq)]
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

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
