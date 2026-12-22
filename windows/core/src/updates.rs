//! Pulse's own updates, doing what Sparkle does on the Mac. The feed is a JSON file: `signed`, a text that names a
//! version, its Setup file, that file's size, notes and signature; and `signature` over that exact text. Nothing in it is
//! believed before the signature holds, and nothing runs before the file's own signature does.
//!
//! `windows/tools/update-feed.py` writes the feed. With `CONFIG` as `None` there is no check, menu item or question.

use crate::json::Json;
use crate::time::{secs_between, try_from_unix, unix_secs};
use ed25519_compact::{PublicKey, Signature};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, SystemTime};

/// Whether `signature` is the key's Ed25519 signature of the message. This, and not a Windows code signature, is what
/// says an update is Pulse's own.
fn verify(key: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool {
    PublicKey::new(*key).verify(message, &Signature::new(*signature)).is_ok()
}

#[derive(Clone, Copy)]
pub struct Config {
    pub feed: &'static str,
    /// The only host a Setup file may be named on.
    pub file_host: &'static str,
    pub public_key: [u8; 32],
}

/// The private half of the key is in the Keychain of the Mac that makes the releases, apart from the Mac app's own.
pub const CONFIG: Option<Config> = Some(Config {
    feed: "https://tommyent.github.io/pulse/windows-update.json",
    file_host: "github.com",
    public_key: [
        0x1b, 0x5c, 0x13, 0x67, 0xe0, 0x7a, 0xb4, 0x07, 0x2d, 0x3f, 0x4a, 0x6e, 0xc7, 0x5a, 0x00, 0x39, 0x35, 0xbc,
        0x15, 0xbc, 0x94, 0xfd, 0x81, 0x22, 0x47, 0x1e, 0x35, 0xd7, 0x03, 0xd6, 0xa4, 0x51,
    ],
});

/// How often the feed is read, Sparkle's default.
const INTERVAL_SECS: f64 = 86_400.0;
const MAX_FEED: u64 = 256 << 10;
const MAX_SETUP: u64 = 200 << 20;
/// GitHub's downloads take one redirect.
const MAX_REDIRECTS: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub enum Fetched {
    Body(Vec<u8>),
    /// To the address in the reply, not yet followed.
    Redirect(String),
}

/// One request that follows nothing itself and fails when the body is longer than `limit`.
pub trait Fetch {
    fn fetch(&self, url: &str, limit: u64, timeout: Duration) -> Result<Fetched, String>;
}

fn download(net: &dyn Fetch, url: &str, limit: u64, timeout: Duration) -> Result<Vec<u8>, String> {
    let mut url = url.to_owned();
    for _ in 0..=MAX_REDIRECTS {
        if !url.starts_with("https://") {
            return Err("the download isn't over HTTPS".into());
        }
        match net.fetch(&url, limit, timeout)? {
            Fetched::Body(body) if body.len() as u64 > limit => return Err("the reply is too large".into()),
            Fetched::Body(body) => return Ok(body),
            Fetched::Redirect(to) => url = to,
        }
    }
    Err("too many redirects".into())
}

/// "0.1.1" as three numbers, so 0.10.0 is newer than 0.9.0. Anything else is no version.
fn version(text: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = text
        .split('.')
        .map(|p| p.bytes().all(|b| b.is_ascii_digit()).then(|| p.parse().ok())?)
        .collect::<Option<_>>()?;
    parts.try_into().ok()
}

fn signature(hex: &str) -> Option<[u8; 64]> {
    if hex.len() != 128 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0; 64];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// A newer Pulse, from a feed whose signature held.
#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub version: String,
    pub notes: String,
    pub url: String,
    pub size: u64,
    pub signature: [u8; 64],
}

/// `None` when the feed's version is the running one or older.
fn read_feed(body: &[u8], config: &Config, running: &str) -> Result<Option<Update>, String> {
    let outer = Json::parse_bytes(body).map_err(|_| "the update feed can't be read")?;
    let (Some(signed), Some(sig)) = (outer.get("signed").as_str(), outer.get("signature").as_str()) else {
        return Err("the update feed can't be read".into());
    };
    if !signature(sig).is_some_and(|sig| verify(&config.public_key, signed.as_bytes(), &sig)) {
        return Err("the update feed isn't signed by Pulse".into());
    }
    let incomplete = || "the update feed is incomplete".to_owned();
    let json = Json::parse(signed).map_err(|_| incomplete())?;
    let text = |key: &str| json.get(key).as_str().map(str::to_owned).ok_or_else(incomplete);
    let update = Update {
        version: text("version")?,
        notes: text("notes")?,
        url: text("url")?,
        size: json.get("size").as_f64().filter(|s| *s >= 1.0 && s.fract() == 0.0).ok_or_else(incomplete)? as u64,
        signature: signature(&text("signature")?).ok_or_else(incomplete)?,
    };
    let (offered, running) = (version(&update.version).ok_or_else(incomplete)?, version(running));
    if running.is_none_or(|running| offered <= running) {
        return Ok(None);
    }
    if !update.url.starts_with(&format!("https://{}/", config.file_host)) {
        return Err("the update is on a site Pulse doesn't download from".into());
    }
    if update.size > MAX_SETUP {
        return Err("the update is too large".into());
    }
    Ok(Some(update))
}

/// Reads the feed. `running` is this Pulse's version.
pub fn check(net: &dyn Fetch, config: &Config, running: &str) -> Result<Option<Update>, String> {
    read_feed(&download(net, config.feed, MAX_FEED, Duration::from_secs(15))?, config, running)
}

/// Where Setup files are downloaded: under `%LOCALAPPDATA%`, which only this user (and an administrator) can write.
fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join("Updates")
}

/// Removes earlier downloads. Called when Pulse starts; a Setup that is still finishing keeps its file until next time.
pub fn clear(data_dir: &Path) {
    let _ = fs::remove_dir_all(folder(data_dir));
}

/// A Setup file whose signature held, kept open so nobody can change or replace it before it has started.
#[derive(Debug)]
pub struct Setup {
    path: PathBuf,
    _held: File,
}

/// Downloads and checks an update's Setup file.
pub fn fetch_setup(net: &dyn Fetch, config: &Config, update: &Update, data_dir: &Path) -> Result<Setup, String> {
    let body = download(net, &update.url, update.size, Duration::from_secs(900))?;
    let genuine =
        |bytes: &[u8]| bytes.len() as u64 == update.size && verify(&config.public_key, bytes, &update.signature);
    if !genuine(&body) {
        return Err("the download isn't signed by Pulse".into());
    }
    clear(data_dir);
    let dir = folder(data_dir);
    let path = dir.join(format!("Pulse-Windows-{}-Setup.exe", update.version));
    let unsaved = |e: std::io::Error| format!("the download can't be saved: {e}");
    fs::create_dir_all(&dir).map_err(unsaved)?;
    let mut file = OpenOptions::new().write(true).create_new(true).open(&path).map_err(unsaved)?;
    file.write_all(&body).and_then(|()| file.sync_all()).map_err(unsaved)?;
    drop(file); // Windows starts no program that is open for writing
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 1); // others may read it, not write or delete it
    let mut held = options.open(&path).map_err(unsaved)?;
    // Read back through the handle that now guards it: this is the file that will run.
    let mut saved = Vec::new();
    held.read_to_end(&mut saved).map_err(unsaved)?;
    if !genuine(&saved) {
        return Err("the download changed while it was saved".into());
    }
    Ok(Setup { path, _held: held })
}

/// Setup shows its progress, asks nothing, closes this Pulse, and starts Pulse again whether or not it succeeded.
const SETUP_ARGUMENTS: [&str; 4] = ["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/RELAUNCH=1"];

impl Setup {
    /// Setup ends this Pulse on its way. When the returned process ends and this Pulse is still here, it failed or was
    /// cancelled: say `NOT_INSTALLED`.
    pub fn start(&self) -> Result<Child, String> {
        Command::new(&self.path).args(SETUP_ARGUMENTS).spawn().map_err(|e| format!("Setup didn't start: {e}"))
    }
}

pub const NOT_INSTALLED: &str = "The update wasn't installed. Pulse is unchanged.";

/// What Pulse remembers about updates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prefs {
    /// `None` until the person has answered.
    pub automatic: Option<bool>,
    pub launched_before: bool,
    pub last_check: Option<SystemTime>,
    pub skipped: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    Nothing,
    /// Ask whether Pulse may check by itself.
    Ask,
    Check,
}

impl Prefs {
    /// `first_launch` is whether this is the run that set `launched_before`: the question waits for the second.
    pub fn due(&self, first_launch: bool, now: SystemTime) -> Due {
        match self.automatic {
            None if first_launch => Due::Nothing,
            None => Due::Ask,
            Some(false) => Due::Nothing,
            // A last check in the future means the clock was set back.
            Some(true) => match self.last_check.map(|last| secs_between(last, now)) {
                Some(ago) if (0.0..INTERVAL_SECS).contains(&ago) => Due::Nothing,
                _ => Due::Check,
            },
        }
    }

    /// A skipped version comes up again only when the person checks.
    pub fn offers(&self, update: &Update, asked: bool) -> bool {
        asked || self.skipped.as_ref() != Some(&update.version)
    }

    pub fn read<'a>(get: impl Fn(&str) -> &'a Json) -> Prefs {
        Prefs {
            automatic: get("automatic").as_bool(),
            launched_before: get("launchedBefore").as_bool().unwrap_or(false),
            last_check: get("lastCheck").as_f64().and_then(try_from_unix),
            skipped: get("skipped").as_str().map(str::to_owned),
        }
    }

    /// Every value under its key.
    pub fn saved(&self) -> [(&'static str, Json); 4] {
        [
            ("automatic", self.automatic.into()),
            ("launchedBefore", self.launched_before.into()),
            ("lastCheck", self.last_check.map(unix_secs).into()),
            ("skipped", self.skipped.clone().into()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::obj;
    use crate::storage::tests::TempDir;
    use crate::time::{add_secs, from_unix};
    use ed25519_compact::{KeyPair, Seed};
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    /// A key for these tests only: anyone can make it from this seed.
    fn key() -> KeyPair {
        KeyPair::from_seed(Seed::new([7; 32]))
    }

    fn sign(message: &[u8]) -> [u8; 64] {
        *key().sk.sign(message, None)
    }

    const FEED: &str = "https://pulse.test/feed.json";

    fn config() -> Config {
        Config { feed: FEED, file_host: "files.test", public_key: *key().pk }
    }
    const FILE: &str = "https://files.test/Setup.exe";
    const SETUP: &[u8] = b"made-up setup";

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn entry(version: &str) -> Json {
        obj([
            ("version", version.into()),
            ("url", FILE.into()),
            ("size", (SETUP.len() as f64).into()),
            ("notes", "Better rings".into()),
            ("signature", hex(&sign(SETUP)).into()),
        ])
    }

    fn feed(entry: &Json) -> Vec<u8> {
        let signed = entry.to_pretty();
        let signature = hex(&sign(signed.as_bytes()));
        obj([("signed", signed.into()), ("signature", signature.into())]).to_pretty().into_bytes()
    }

    #[derive(Default)]
    struct Net {
        replies: BTreeMap<String, Fetched>,
        seen: RefCell<Vec<String>>,
    }

    impl Net {
        fn with(mut self, url: &str, reply: Fetched) -> Net {
            self.replies.insert(url.into(), reply);
            self
        }
    }

    impl Fetch for Net {
        fn fetch(&self, url: &str, _: u64, _: Duration) -> Result<Fetched, String> {
            self.seen.borrow_mut().push(url.into());
            self.replies.get(url).cloned().ok_or_else(|| "offline".into())
        }
    }

    fn checked(entry: &Json, running: &str) -> Result<Option<Update>, String> {
        check(&Net::default().with(FEED, Fetched::Body(feed(entry))), &config(), running)
    }

    #[test]
    fn the_key_here_is_the_one_that_signs_releases() {
        // Made by the private half, which stays in a Keychain: windows/tools/update-feed.py signs with it.
        let sample = signature(
            "b260f6314ffa60704d661488677100d72de5e5cce937c4f890fede93b5b5d9c8\
             0d117ca3407d88443f3f532bdc43a616067008312db20d5532cb3c9d30dcf60c",
        )
        .unwrap();
        let config = CONFIG.expect("the updater is on");
        assert!(verify(&config.public_key, b"Pulse for Windows", &sample));
        assert!(config.feed.starts_with("https://"));
    }

    #[test]
    fn signatures_are_standard_ed25519() {
        // RFC 8032, section 7.1, test 2.
        let bytes = |hex: &str| -> Vec<u8> {
            (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap()).collect()
        };
        let key: [u8; 32] =
            bytes("3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c").try_into().unwrap();
        let good = signature(
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da\
             085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
        )
        .unwrap();
        assert!(verify(&key, &[0x72], &good));
        assert!(!verify(&key, &[0x73], &good) && !verify(&key, &[0x72], &[0; 64]) && !verify(&[0; 32], &[0x72], &good));
    }

    #[test]
    fn only_a_newer_version_is_offered() {
        let offered = |version: &str, running| checked(&entry(version), running).map(|u| u.map(|u| u.version));
        assert_eq!(offered("0.2.0", "0.1.1"), Ok(Some("0.2.0".into())));
        assert_eq!(offered("0.10.0", "0.9.9"), Ok(Some("0.10.0".into())), "numbers, not letters");
        for old in ["0.1.1", "0.1.0", "0.0.9"] {
            assert_eq!(offered(old, "0.1.1"), Ok(None), "{old}");
        }
        for odd in ["0.2", "0.2.0-beta", "+1.0.0", "1..0", "", "99999999999.0.0"] {
            assert!(offered(odd, "0.1.1").is_err(), "{odd}");
        }
        assert_eq!(offered("9.0.0", "a development build"), Ok(None));
    }

    #[test]
    fn a_feed_that_isnt_signed_whole_is_refused() {
        let good = String::from_utf8(feed(&entry("0.2.0"))).unwrap();
        let read = |text: &str| read_feed(text.as_bytes(), &config(), "0.1.1");
        assert!(read(&good).unwrap().is_some());
        let unsigned = Err("the update feed isn't signed by Pulse".into());
        assert_eq!(read(&good.replace("0.2.0", "0.3.0")), unsigned, "an old Setup under a new version");
        assert_eq!(read(&good.replace("files.test", "evil.test")), unsigned);
        let other_key = Config { public_key: *KeyPair::from_seed(Seed::new([8; 32])).pk, ..config() };
        assert_eq!(read_feed(good.as_bytes(), &other_key, "0.1.1"), unsigned);
        let short = obj([("signed", entry("0.2.0").to_pretty().into()), ("signature", "ab".into())]);
        assert_eq!(read(&short.to_pretty()), unsigned);
        assert!(read("<html>").is_err() && read("{}").is_err());
    }

    #[test]
    fn a_signed_feed_must_still_make_sense() {
        let changed = |key: &str, value: Json| {
            let mut entry = entry("0.2.0");
            entry.set(key, value);
            checked(&entry, "0.1.1")
        };
        for url in ["https://evil.test/Setup.exe", "http://files.test/Setup.exe", "https://files.test.evil.test/S.exe"]
        {
            assert_eq!(changed("url", url.into()), Err("the update is on a site Pulse doesn't download from".into()));
        }
        assert_eq!(changed("size", 1e9.into()), Err("the update is too large".into()));
        for size in [0.0, -1.0, 1.5] {
            assert!(changed("size", size.into()).is_err(), "{size}");
        }
        assert!(changed("signature", Json::Null).is_err() && changed("notes", Json::Null).is_err());
    }

    #[test]
    fn redirects_stay_on_https_and_end() {
        let elsewhere = "https://cdn.test/abc";
        let get = |net: &Net, limit| download(net, FILE, limit, Duration::ZERO);
        let net =
            Net::default().with(FILE, Fetched::Redirect(elsewhere.into())).with(elsewhere, Fetched::Body(SETUP.into()));
        assert_eq!(get(&net, 100), Ok(SETUP.to_vec()));
        assert_eq!(get(&net, 5), Err("the reply is too large".into()));
        let plain = Net::default().with(FILE, Fetched::Redirect("http://cdn.test/abc".into()));
        assert_eq!(get(&plain, 100), Err("the download isn't over HTTPS".into()));
        assert_eq!(*plain.seen.borrow(), [FILE], "never asked over plain HTTP");
        let circle = Net::default().with(FILE, Fetched::Redirect(FILE.into()));
        assert_eq!(get(&circle, 100), Err("too many redirects".into()));
    }

    #[test]
    fn only_the_signed_setup_file_is_kept() {
        let dir = TempDir::new("updates");
        let update = checked(&entry("0.2.0"), "0.1.1").unwrap().unwrap();
        let fetch = |bytes: &[u8]| {
            fetch_setup(&Net::default().with(FILE, Fetched::Body(bytes.into())), &config(), &update, &dir.0)
        };
        for wrong in [&b"made-up setuq"[..], b"made-up", b""] {
            assert_eq!(fetch(wrong).unwrap_err(), "the download isn't signed by Pulse");
            assert!(!folder(&dir.0).exists(), "nothing written");
        }
        fs::create_dir_all(folder(&dir.0)).unwrap();
        fs::write(folder(&dir.0).join("Pulse-Windows-0.1.2-Setup.exe"), "old").unwrap();
        let setup = fetch(SETUP).unwrap();
        assert_eq!(fs::read(&setup.path).unwrap(), SETUP);
        assert_eq!(fs::read_dir(folder(&dir.0)).unwrap().count(), 1, "the earlier download is gone");
        drop(setup);
        clear(&dir.0);
        assert!(!folder(&dir.0).exists() && dir.0.exists());
        clear(&dir.0);
    }

    #[test]
    fn asks_on_the_second_launch_then_checks_daily() {
        let now = from_unix(1_800_000_000.0);
        let new = Prefs::default();
        assert_eq!((new.due(true, now), new.due(false, now)), (Due::Nothing, Due::Ask));
        assert_eq!(Prefs { automatic: Some(false), ..new.clone() }.due(false, now), Due::Nothing);
        let after = |secs: f64| {
            Prefs { automatic: Some(true), last_check: Some(add_secs(now, -secs)), ..Prefs::default() }.due(false, now)
        };
        assert_eq!([0.0, 86_399.0, 86_400.0, -60.0].map(after), [Due::Nothing, Due::Nothing, Due::Check, Due::Check]);
        assert_eq!(Prefs { automatic: Some(true), ..new }.due(true, now), Due::Check, "never checked");
    }

    #[test]
    fn a_skipped_version_waits_for_the_person_and_prefs_round_trip() {
        let update = checked(&entry("0.2.0"), "0.1.1").unwrap().unwrap();
        let prefs = Prefs {
            automatic: Some(true),
            launched_before: true,
            last_check: Some(from_unix(1_800_000_000.0)),
            skipped: Some("0.2.0".into()),
        };
        assert!(!prefs.offers(&update, false) && prefs.offers(&update, true));
        assert!(prefs.offers(&Update { version: "0.2.1".into(), ..update }, false));
        let saved = Json::parse(&obj(prefs.saved()).to_pretty()).unwrap();
        assert_eq!(Prefs::read(|key| saved.get(key)), prefs);
        assert_eq!(Prefs::read(|_| &Json::Null), Prefs::default());
    }
}
