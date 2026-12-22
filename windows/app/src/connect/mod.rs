//! Connect… and Disconnect for Claude and Grok: a sign-in window of Pulse's own, for when their CLIs aren't signed in.
//! What is kept and where the window may go is in `pulse_core::providers::web`. Until someone presses Connect, nothing
//! here starts a browser or writes a file.

#[cfg(windows)]
mod win;

use crate::plug::{Feature, Host, SignIn};
use pulse_core::providers::ProviderEnv;
use pulse_core::providers::web::{ClaudePage, GrokSession, Store, WebSession};
use pulse_core::{Health, Provider, ProviderId, UsageService};
use std::sync::{Arc, OnceLock};

/// Run once, when the sign-in window has a working sign-in.
pub type Done = Box<dyn FnOnce() + Send>;

/// The sign-in windows and claude.ai's hidden page.
pub trait Browser: Send + Sync {
    /// Shows the account's sign-in window, or the one already open.
    fn open(&self, account: ProviderId, done: Done);
    /// Blocks until claude.ai answered or its time is up.
    fn claude_usage(&self) -> ClaudePage;
    /// Closes the account's pages and removes all that the browser kept for it.
    fn clear(&self, account: ProviderId);
}

/// The sign-ins made with Connect…, for the readers and the buttons.
pub struct Web {
    store: Arc<Store>,
    /// `None` where there is no WebView2 to show: a development build on another system.
    browser: Option<Box<dyn Browser>>,
}

impl WebSession for Web {
    fn claude_connected(&self) -> bool {
        self.browser.is_some() && self.store.claude_connected()
    }

    fn claude_usage(&self) -> ClaudePage {
        self.browser.as_ref().map_or(ClaudePage::NotLoaded, |b| b.claude_usage())
    }

    fn grok(&self) -> Option<GrokSession> {
        self.browser.as_ref().and_then(|_| self.store.grok())
    }
}

/// Set when the live service asks for it, so a run on sample data offers no Connect.
static WEB: OnceLock<Arc<Web>> = OnceLock::new();

/// This PC's Connect sign-ins.
pub fn web() -> Arc<Web> {
    WEB.get_or_init(|| {
        #[cfg(windows)]
        let (seal, dir) = (win::SEAL, pulse_core::storage::data_dir());
        #[cfg(not(windows))]
        let (seal, dir) = (pulse_core::providers::web::Seal { close: |_| None, open: |_| None }, None);
        let store = Arc::new(Store { dir: dir.unwrap_or_default(), seal });
        #[cfg(windows)]
        let browser = (!store.dir.as_os_str().is_empty()).then(|| Box::new(win::Edge::new(store.clone())) as _);
        #[cfg(not(windows))]
        let browser = None;
        Arc::new(Web { store, browser })
    })
    .clone()
}

pub struct Connect {
    web: Option<Arc<Web>>,
    service: Arc<dyn UsageService>,
    /// How the Grok CLI's own sign-in does, which renews one that ran out.
    grok_cli: Arc<dyn Fn() -> Health + Send + Sync>,
}

impl Connect {
    pub fn new(service: &Arc<dyn UsageService>) -> Self {
        let web = WEB.get().filter(|web| web.browser.is_some()).cloned();
        #[cfg(windows)]
        if let Some(web) = &web {
            win::sweep(&web.store); // here and not in `web`: only one Pulse at a time gets this far
        }
        let grok_cli = || {
            // Its own environment has no Connect sign-in, so this is the CLI's answer alone.
            let env = ProviderEnv::from_system(Arc::new(pulse_core::UreqClient::new()));
            env.map_or(Health::NeedsAuth, |env| {
                pulse_core::providers::grok::fetch(&env, std::time::SystemTime::now()).health
            })
        };
        Self { web, service: service.clone(), grok_cli: Arc::new(grok_cli) }
    }
}

impl Feature for Connect {
    /// The Mac's `accountControl`, less the labels and Retry, which the shell adds.
    fn sign_in(&self, account: &Provider) -> Option<SignIn> {
        self.web.as_ref()?;
        let in_use = account.web_session.then_some(SignIn::Disconnect);
        match (account.id, account.health) {
            // A stale reading is still signed in the same way: only a refresh failed.
            (ProviderId::Claude, Health::Ok | Health::Stale) | (ProviderId::Grok, Health::Ok) => in_use,
            (ProviderId::Claude, _) | (ProviderId::Grok, Health::NeedsAuth | Health::NoData) => Some(SignIn::Connect),
            _ => None,
        }
    }

    fn sign_in_pressed(&mut self, account: ProviderId, button: SignIn, _: &mut Host) {
        let Some(web) = self.web.clone().filter(|_| matches!(account, ProviderId::Claude | ProviderId::Grok)) else {
            return;
        };
        let service = self.service.clone();
        match button {
            SignIn::Connect => {
                let cli = (account == ProviderId::Grok).then(|| self.grok_cli.clone());
                // Off the window thread: the Grok CLI's sign-in is asked over the network.
                std::thread::spawn(move || {
                    if cli.is_some_and(|health| health() != Health::NeedsAuth) {
                        return service.recheck(); // renewed, or no answer about the sign-in
                    }
                    let Some(browser) = &web.browser else { return };
                    browser.open(account, Box::new(move || service.recheck()));
                });
            }
            SignIn::Disconnect => {
                if web.store.forget(account).is_err() {
                    return; // still signed in, and the button still says so
                }
                if let Some(browser) = &web.browser {
                    browser.clear(account);
                }
                if account == ProviderId::Claude {
                    service.forget(account); // a slow page mustn't keep the old numbers as stale
                }
                service.recheck();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plug::tests::plugs;
    use pulse_core::providers::web::Seal;
    use pulse_core::{AccountPrefs, Listener, Scenario, StubService, UsageReport};
    use std::sync::Mutex;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::{Duration, SystemTime};

    /// Tells what was asked of the browser and the service, in order. A sign-in window signs in at once.
    #[derive(Clone)]
    struct Recorder(Arc<Mutex<Sender<String>>>);

    impl Recorder {
        fn new() -> (Self, Receiver<String>) {
            let (sender, heard) = channel();
            (Self(Arc::new(Mutex::new(sender))), heard)
        }

        fn note(&self, what: String) {
            let _ = self.0.lock().unwrap().send(what);
        }
    }

    impl Browser for Recorder {
        fn open(&self, account: ProviderId, done: Done) {
            self.note(format!("window {}", account.key()));
            done();
        }

        fn claude_usage(&self) -> ClaudePage {
            self.note("page".into());
            ClaudePage::SignedOut
        }

        fn clear(&self, account: ProviderId) {
            self.note(format!("clear {}", account.key()));
        }
    }

    impl UsageService for Recorder {
        fn start(&self) {}
        fn report(&self, _: SystemTime) -> UsageReport {
            unreachable!()
        }
        fn report_all(&self, _: SystemTime) -> UsageReport {
            unreachable!()
        }
        fn refresh(&self) {
            self.note("Refresh, which wakes Antigravity".into());
        }
        fn recheck(&self) {
            self.note("recheck".into());
        }
        fn forget(&self, account: ProviderId) {
            self.note(format!("forget {}", account.key()));
        }
        fn prefs(&self) -> AccountPrefs {
            AccountPrefs::default()
        }
        fn set_prefs(&self, _: AccountPrefs) {}
        fn set_listener(&self, _: Listener) {}
    }

    struct Folder(std::path::PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn connect(name: &str, cli: Health) -> (Connect, Arc<Web>, Receiver<String>, Folder) {
        let dir = std::env::temp_dir().join(format!("pulse-connect-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (recorder, heard) = Recorder::new();
        let bare = Seal { close: |b| Some(b.to_vec()), open: |b| Some(b.to_vec()) };
        let store = Arc::new(Store { dir: dir.clone(), seal: bare });
        let web = Arc::new(Web { store, browser: Some(Box::new(recorder.clone())) });
        let feature = Connect { web: Some(web.clone()), service: Arc::new(recorder), grok_cli: Arc::new(move || cli) };
        (feature, web, heard, Folder(dir))
    }

    fn press(feature: &mut Connect, heard: &Receiver<String>, account: ProviderId, button: SignIn) -> Vec<String> {
        let mut plugs = plugs(&eframe::egui::Context::default(), Vec::new());
        feature.sign_in_pressed(account, button, &mut plugs.host);
        let mut all = Vec::new();
        loop {
            let next = heard.recv_timeout(Duration::from_secs(10)).expect("a recheck at the end");
            let last = next == "recheck";
            all.push(next);
            if last {
                return all;
            }
        }
    }

    #[test]
    fn each_account_gets_the_macs_button() {
        let (feature, ..) = connect("buttons", Health::NeedsAuth);
        let report = StubService::new(Scenario::Typical, Duration::ZERO).report_all(SystemTime::now());
        let button = |feature: &Connect, id: ProviderId, health, web_session| {
            let p = report.providers.iter().find(|p| p.id == id).unwrap();
            feature.sign_in(&Provider { health, web_session, ..p.clone() })
        };
        let (connect, disconnect) = (Some(SignIn::Connect), Some(SignIn::Disconnect));
        use Health::*;
        for (health, claude, grok) in [
            (Ok, [None, disconnect], [None, disconnect]),
            (Stale, [None, disconnect], [None, None]),
            (NeedsAuth, [connect, connect], [connect, connect]),
            (NoData, [connect, connect], [connect, connect]),
            (ProviderError, [connect, connect], [None, None]),
        ] {
            for web in [false, true] {
                let own = usize::from(web);
                assert_eq!(button(&feature, ProviderId::Claude, health, web), claude[own], "Claude {health:?} {web}");
                assert_eq!(button(&feature, ProviderId::Grok, health, web), grok[own], "Grok {health:?} {web}");
                assert_eq!(button(&feature, ProviderId::Codex, health, web), None);
                assert_eq!(button(&feature, ProviderId::Antigravity, health, web), None);
            }
        }
        let off = Connect { web: None, ..feature };
        assert_eq!(button(&off, ProviderId::Claude, NeedsAuth, false), None, "sample data has nothing to connect");
    }

    #[test]
    fn connect_opens_a_window_only_when_no_cli_sign_in_can_be_renewed() {
        let run = |name, cli, account| {
            let (mut feature, _, heard, _folder) = connect(name, cli);
            press(&mut feature, &heard, account, SignIn::Connect)
        };
        assert_eq!(run("claude", Health::Ok, ProviderId::Claude), ["window claude", "recheck"]);
        assert_eq!(run("grok", Health::NeedsAuth, ProviderId::Grok), ["window grok", "recheck"]);
        assert_eq!(run("renewed", Health::Ok, ProviderId::Grok), ["recheck"]);
        assert_eq!(run("offline", Health::ProviderError, ProviderId::Grok), ["recheck"]);
    }

    #[test]
    fn disconnect_clears_only_its_own_account() {
        let (mut feature, web, heard, _folder) = connect("disconnect", Health::NeedsAuth);
        let session = GrokSession { cookies: "sso=made-up".into(), user_agent: "Edge".into() };
        web.store.connect_claude().unwrap();
        web.store.connect_grok(&session).unwrap();
        let heard_of = press(&mut feature, &heard, ProviderId::Claude, SignIn::Disconnect);
        assert_eq!(heard_of, ["clear claude", "forget claude", "recheck"]);
        assert!(!web.claude_connected() && web.grok().is_some());
        let heard_of = press(&mut feature, &heard, ProviderId::Grok, SignIn::Disconnect);
        assert_eq!(heard_of, ["clear grok", "recheck"]);
        assert!(web.grok().is_none());
    }

    #[test]
    fn nothing_is_started_or_written_before_someone_presses_connect() {
        let (feature, web, heard, folder) = connect("idle", Health::NeedsAuth);
        let report = StubService::new(Scenario::Trouble, Duration::ZERO).report_all(SystemTime::now());
        assert_eq!(report.providers.iter().filter(|p| feature.sign_in(p).is_some()).count(), 1, "Claude's Connect");
        assert!(!web.claude_connected() && web.grok().is_none());
        assert!(heard.try_recv().is_err(), "a browser was asked for");
        assert!(!folder.0.exists());
    }
}
