//! Pulse's own files: saved readings (`snapshots.json`), the core's settings (`state.json`) and the "Pulse is running"
//! lock the CLI checks. All under one folder: `%LOCALAPPDATA%\Pulse` on Windows.

use crate::json::{Json, obj};
use crate::model::{AccountPrefs, ProviderId};
use crate::snapshot::AccountSnapshot;
use crate::time::{try_from_unix, unix_secs};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// `PULSE_DATA_DIR` when set (tests, a second copy); else `%LOCALAPPDATA%\Pulse` on Windows. The Mac and Linux builds
/// are for development: `~/.local/share/pulse-windows-dev`, never the Mac app's own folder.
pub fn data_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("PULSE_DATA_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join("Pulse"))
    } else {
        std::env::home_dir().map(|h| h.join(".local/share/pulse-windows-dev"))
    }
}

/// Writes `data` beside `path` and renames it over, so a reader never sees half a file. On Unix the file is 0600; on
/// Windows it inherits the folder's access, which under `%LOCALAPPDATA%` is the user's alone.
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = path.parent().ok_or_else(|| io::Error::other("no parent folder"))?;
    fs::create_dir_all(dir)?;
    let name = path.file_name().ok_or_else(|| io::Error::other("no file name"))?.to_string_lossy();
    let tmp = dir.join(format!(".{name}.{}-{}.tmp", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true); // never someone else's file, never a planted link
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let result = (|| {
        let mut f = options.open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f); // closed before the rename: Windows can't rename an open file
        rename_over(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Retries an operation that another program holding the file open (the Grok CLI, a virus scanner) makes fail on
/// Windows with a sharing violation (32) or access denied (5) for a moment: for up to a second.
fn retrying<T>(mut op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut tries = 0;
    loop {
        match op() {
            Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32)) && tries < 20 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            other => return other,
        }
    }
}

/// A failed rewrite of Grok's auth.json after its refresh token rotated would sign the user out.
pub(crate) fn rename_over(from: &Path, to: &Path) -> io::Result<()> {
    retrying(|| fs::rename(from, to))
}

/// `fs::remove_file`, waiting out another program's brief hold on the file on Windows.
pub(crate) fn remove(path: &Path) -> io::Result<()> {
    retrying(|| fs::remove_file(path))
}

/// The copies `write_atomic` left beside `path` when Pulse was ended before its rename, oldest first. One may be another
/// thread's write in progress: hold whatever lock guards `path` before touching any.
pub(crate) fn interrupted_writes(path: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else { return Vec::new() };
    let prefix = format!(".{}.", name.to_string_lossy());
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let mut found: Vec<(SystemTime, PathBuf)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.strip_prefix(&prefix)
                .and_then(|n| n.strip_suffix(".tmp"))
                .and_then(|n| n.split_once('-'))
                .is_some_and(|(pid, n)| number(pid) && number(n))
        })
        .filter_map(|e| {
            let meta = e.metadata().ok()?; // of a link itself, not what it points to
            meta.is_file().then_some((meta.modified().ok()?, e.path()))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, path)| path).collect()
}

/// `fs::read`, waiting out another program's brief hold on the file on Windows.
pub fn read_retrying(path: &Path) -> io::Result<Vec<u8>> {
    retrying(|| fs::read(path))
}

pub enum SnapshotsLoad {
    Loaded(Box<[Option<AccountSnapshot>; 4]>),
    Missing,
    /// The reason, for the CLI to print.
    Unreadable(String),
}

pub fn load_snapshots(path: &Path) -> SnapshotsLoad {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return SnapshotsLoad::Missing,
        Err(e) => return SnapshotsLoad::Unreadable(format!("Couldn't read snapshots.json: {e}")),
    };
    let json = match Json::parse(&text) {
        Ok(json) => json,
        Err(e) => return SnapshotsLoad::Unreadable(format!("Couldn't read snapshots.json: {e}")),
    };
    let Some(members) = json.members() else {
        return SnapshotsLoad::Unreadable("Couldn't read snapshots.json: not an object".into());
    };
    let mut all: [Option<AccountSnapshot>; 4] = Default::default();
    // One reading this version can't read (a newer Pulse's provider) costs only that reading.
    for (key, value) in members {
        if let (Some(id), Some(snap)) = (ProviderId::from_key(key), AccountSnapshot::from_json(value)) {
            all[id as usize] = Some(snap);
        }
    }
    SnapshotsLoad::Loaded(Box::new(all))
}

pub fn save_snapshots(path: &Path, all: &[Option<AccountSnapshot>; 4]) -> io::Result<()> {
    let members = all.iter().flatten().map(|s| (s.id.key().to_owned(), s.to_json())).collect();
    write_atomic(path, Json::Object(members).to_pretty().as_bytes())
}

/// Why Pulse holds Antigravity back across a relaunch (see `AgyPause`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AgyHold {
    pub signed_out: bool,
    pub network: bool,
    pub spent: u32,
}

/// The core's settings. The UI keeps its own in a file of its own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub prefs: AccountPrefs,
    /// "provider.window" (and "@99", "@100") → the reset already announced near its limit.
    pub limit_alerts: BTreeMap<String, SystemTime>,
    pub agy_hold: Option<AgyHold>,
}

impl State {
    /// Lenient, as on the Mac: a missing or broken file gives the defaults, and one value this version can't read (such
    /// as a newer Pulse's provider) costs only that value. Every provider ends up in `order` exactly once; one missing
    /// from the saved order is added at the end, switched on.
    pub fn load(path: &Path) -> State {
        Self::load_guarded(path).0
    }

    /// `load`, and whether saving over the file is safe. A file that couldn't be read at all (locked, a permissions
    /// problem) must not be replaced by defaults. A file with anything this version can't read is first copied aside as
    /// `state-unreadable-<hash>.json`, once per content, as on the Mac; if that copy fails, no saving either.
    pub fn load_guarded(path: &Path) -> (State, bool) {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (Self::from_json(&Json::Null), true),
            Err(_) => return (Self::from_json(&Json::Null), false),
        };
        let json = Json::parse_bytes(&bytes).unwrap_or(Json::Null);
        if fully_readable(&json) {
            return (Self::from_json(&json), true);
        }
        let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3));
        let backup = path.with_file_name(format!("state-unreadable-{:08x}.json", hash >> 32));
        let saved_aside = backup.exists() || write_atomic(&backup, &bytes).is_ok();
        (Self::from_json(&json), saved_aside)
    }

    fn from_json(json: &Json) -> State {
        let ids = |key: &str| -> Option<Vec<ProviderId>> {
            matches!(json.get(key), Json::Array(_)).then(|| {
                let mut seen = Vec::new();
                for id in json.get(key).items().iter().filter_map(|v| v.as_str().and_then(ProviderId::from_key)) {
                    if !seen.contains(&id) {
                        seen.push(id);
                    }
                }
                seen
            })
        };
        let mut order = ids("order").unwrap_or_else(|| ProviderId::ALL.to_vec());
        let mut enabled = ids("enabled").unwrap_or_else(|| ProviderId::ALL.to_vec());
        for id in ProviderId::ALL {
            if !order.contains(&id) {
                order.push(id);
                if !enabled.contains(&id) {
                    enabled.push(id);
                }
            }
        }
        let hidden_pools =
            json.get("hiddenPools").items().iter().filter_map(|v| v.as_str().map(str::to_owned)).collect();
        let limit_alerts = json
            .get("limitAlerts")
            .members()
            .unwrap_or_default()
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), try_from_unix(v.as_f64()?)?)))
            .collect();
        let hold = json.get("agyHold");
        let agy_hold = hold.members().map(|_| AgyHold {
            signed_out: hold.get("signedOut").as_bool().unwrap_or(false),
            network: hold.get("network").as_bool().unwrap_or(false),
            spent: hold.get("spent").as_f64().map_or(0, |s| s.clamp(0.0, 3.0) as u32),
        });
        State { prefs: AccountPrefs { order, enabled, hidden_pools }, limit_alerts, agy_hold }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let keys = |ids: &[ProviderId]| Json::Array(ids.iter().map(|id| id.key().into()).collect());
        let mut j = obj([
            ("order", keys(&self.prefs.order)),
            ("enabled", keys(&self.prefs.enabled)),
            ("hiddenPools", Json::Array(self.prefs.hidden_pools.iter().map(|p| p.as_str().into()).collect())),
            (
                "limitAlerts",
                Json::Object(self.limit_alerts.iter().map(|(k, t)| (k.clone(), unix_secs(*t).into())).collect()),
            ),
        ]);
        if let Some(h) = self.agy_hold {
            j.set(
                "agyHold",
                obj([
                    ("signedOut", h.signed_out.into()),
                    ("network", h.network.into()),
                    ("spent", (h.spent as f64).into()),
                ]),
            );
        }
        write_atomic(path, j.to_pretty().as_bytes())
    }
}

/// Every value `State` knows has the type it expects and names only known providers: nothing would be lost by saving.
fn fully_readable(json: &Json) -> bool {
    if json.members().is_none() {
        return false;
    }
    let array_of = |key: &str, ok: &dyn Fn(&Json) -> bool| match json.get(key) {
        Json::Null => true,
        Json::Array(items) => items.iter().all(ok),
        _ => false,
    };
    let provider = |v: &Json| v.as_str().and_then(ProviderId::from_key).is_some();
    array_of("order", &provider)
        && array_of("enabled", &provider)
        && array_of("hiddenPools", &|v| v.as_str().is_some())
        && json
            .get("limitAlerts")
            .members()
            .map_or(json.get("limitAlerts").is_null(), |m| m.iter().all(|(_, v)| v.as_f64().is_some()))
        && (json.get("agyHold").is_null() || json.get("agyHold").members().is_some())
}

/// Held by the running app for its whole life. The CLI reads "running" from the lock and the launch time from
/// `running.json` (a locked file can't be read on Windows).
pub struct RunningGuard {
    _lock: File,
}

impl RunningGuard {
    /// `None` when another Pulse already holds it: only one app runs at a time.
    pub fn acquire(dir: &Path, launched_at: SystemTime) -> io::Result<Option<RunningGuard>> {
        fs::create_dir_all(dir)?;
        let lock = OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("running.lock"))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(e)) => return Err(e),
        }
        // Holding the lock, no other Pulse writes here: a temp file of write_atomic's that's still here is from a
        // Pulse that was ended mid-write (Task Manager, a shutdown). Seen on the Windows VM on 2026-12-06.
        for entry in fs::read_dir(dir)?.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') && name.ends_with(".tmp") {
                let _ = fs::remove_file(entry.path());
            }
        }
        write_atomic(
            &dir.join("running.json"),
            obj([("launchedAt", unix_secs(launched_at).into())]).to_pretty().as_bytes(),
        )?;
        Ok(Some(RunningGuard { _lock: lock }))
    }
}

/// Whether a Pulse app holds the lock in `dir`, and when it launched.
pub fn running_state(dir: &Path) -> (bool, Option<SystemTime>) {
    let Ok(lock) = OpenOptions::new().write(true).open(dir.join("running.lock")) else { return (false, None) };
    let running = match lock.try_lock() {
        Ok(()) => false, // dropping `lock` releases it
        Err(TryLockError::WouldBlock) => true,
        Err(TryLockError::Error(_)) => false,
    };
    if !running {
        return (false, None);
    }
    let launched = fs::read_to_string(dir.join("running.json"))
        .ok()
        .and_then(|t| Json::parse(&t).ok())
        .and_then(|j| j.get("launchedAt").as_f64())
        .and_then(try_from_unix);
    (true, launched)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::Health;
    use crate::snapshot::{Source, UsageWindow};
    use crate::time::from_unix;

    /// A fresh empty folder under the system temp folder, removed when dropped.
    pub struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new(tag: &str) -> TempDir {
            use std::sync::atomic::{AtomicU32, Ordering};
            static N: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!(
                "pulse-core-test-{tag}-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn snapshots_round_trip_and_tolerate_unknown_providers() {
        let dir = TempDir::new("snap");
        let path = dir.0.join("snapshots.json");
        assert!(matches!(load_snapshots(&path), SnapshotsLoad::Missing));
        let mut all: [Option<AccountSnapshot>; 4] = Default::default();
        let mut s =
            AccountSnapshot::new(ProviderId::Grok, "xAI", Health::Ok, from_unix(1_800_000_000.0), Source::CliStatus);
        s.windows = vec![UsageWindow::new("period_all", "Credits", Some(39.0), None)];
        all[ProviderId::Grok as usize] = Some(s.clone());
        save_snapshots(&path, &all).unwrap();
        let text = fs::read_to_string(&path).unwrap().replacen('{', r#"{"gemini": {"id": "gemini"},"#, 1);
        fs::write(&path, text).unwrap();
        match load_snapshots(&path) {
            SnapshotsLoad::Loaded(back) => assert_eq!(back[ProviderId::Grok as usize], Some(s)),
            _ => panic!("not loaded"),
        }
        fs::write(&path, "{broken").unwrap();
        assert!(
            matches!(load_snapshots(&path), SnapshotsLoad::Unreadable(r) if r.starts_with("Couldn't read snapshots.json"))
        );
    }

    #[test]
    fn state_is_lenient_and_round_trips() {
        let dir = TempDir::new("state");
        let path = dir.0.join("state.json");
        assert_eq!(State::load(&path), State::default());
        fs::write(&path, r#"{"order": ["grok", "gemini", "grok", "claude"], "enabled": ["grok"], "hiddenPools": 3}"#)
            .unwrap();
        let state = State::load(&path);
        assert_eq!(
            state.prefs.order,
            [ProviderId::Grok, ProviderId::Claude, ProviderId::Codex, ProviderId::Antigravity]
        );
        assert_eq!(
            state.prefs.enabled,
            [ProviderId::Grok, ProviderId::Codex, ProviderId::Antigravity],
            "added ones are on"
        );
        assert!(state.prefs.hidden_pools.is_empty());
        let mut changed = state.clone();
        changed.limit_alerts.insert("codex.weekly_all@99".into(), from_unix(1_800_000_000.0));
        changed.agy_hold = Some(AgyHold { signed_out: false, network: true, spent: 2 });
        changed.save(&path).unwrap();
        assert_eq!(State::load(&path), changed);
    }

    #[test]
    fn unreadable_settings_are_kept_aside_before_any_save() {
        let dir = TempDir::new("state-guard");
        let path = dir.0.join("state.json");
        assert!(State::load_guarded(&path).1, "no file: saving is fine");
        let newer = r#"{"order": ["gemini", "claude"], "enabled": ["claude"]}"#;
        fs::write(&path, newer).unwrap();
        assert!(State::load_guarded(&path).1);
        let backups = || {
            fs::read_dir(&dir.0)
                .unwrap()
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("state-unreadable-"))
                .count()
        };
        assert_eq!(backups(), 1);
        State::load_guarded(&path);
        assert_eq!(backups(), 1, "once per content");
        fs::write(&path, r#"{"order": ["claude"], "enabled": []}"#).unwrap();
        assert!(State::load_guarded(&path).1);
        assert_eq!(backups(), 1, "a readable file needs no copy");
        let folder = dir.0.join("state-as-folder");
        fs::create_dir(&folder).unwrap();
        assert!(!State::load_guarded(&folder).1, "a file that can't be read is never replaced by defaults");
    }

    #[test]
    fn running_lock() {
        let dir = TempDir::new("run");
        assert_eq!(running_state(&dir.0), (false, None));
        let launched = from_unix(1_800_000_000.0);
        let guard = RunningGuard::acquire(&dir.0, launched).unwrap().expect("first");
        assert!(RunningGuard::acquire(&dir.0, launched).unwrap().is_none(), "only one app");
        assert_eq!(running_state(&dir.0), (true, Some(launched)));
        drop(guard);
        assert_eq!(running_state(&dir.0), (false, None));
    }

    #[test]
    fn the_next_launch_clears_a_killed_runs_temp_files() {
        let dir = TempDir::new("run-tmp");
        fs::write(dir.0.join(".running.json.1656-0.tmp"), "{\"launchedAt\": 1").unwrap();
        fs::write(dir.0.join("rail.settings"), "the UI's").unwrap();
        let _guard = RunningGuard::acquire(&dir.0, from_unix(1_800_000_000.0)).unwrap().unwrap();
        let mut names: Vec<String> =
            fs::read_dir(&dir.0).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["rail.settings", "running.json", "running.lock"]);
    }
}
