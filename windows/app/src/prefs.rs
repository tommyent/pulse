//! The features' settings: one `settings.json` beside `rail.settings`, a section for each feature.

use pulse_core::json::{Json, obj};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Read a value where it's used and save it the moment it changes. A missing or wrong value reads as `None`, so the
/// default sits beside the read:
///
/// ```ignore
/// let alerts = host.prefs.get("battery", "alerts").as_bool().unwrap_or(true);
/// host.prefs.set("battery", "alerts", false);
/// ```
///
/// What this version doesn't know (a section, a key) stays in the file as it was.
pub struct Prefs {
    /// `None` keeps every change in memory: a preview, a test, or a file that couldn't be read or set aside.
    path: Option<PathBuf>,
    root: Json,
    /// Why settings aren't being saved, for the Settings window.
    pub error: Option<String>,
}

impl Prefs {
    /// The user's file, or nothing but memory in a preview.
    pub fn load() -> Self {
        if crate::preview::Preview::requested().is_some() {
            return Self::in_memory();
        }
        match crate::dock::prefs_path() {
            Ok(rail) => Self::open(&rail.with_file_name("settings.json")),
            Err(e) => Self { error: Some(format!("Couldn’t find the settings folder: {e}")), ..Self::in_memory() },
        }
    }

    pub fn in_memory() -> Self {
        Self { path: None, root: obj([]), error: None }
    }

    pub fn open(path: &Path) -> Self {
        let saved = |root| Self { path: Some(path.to_owned()), root, error: None };
        let unsaved =
            |e: std::io::Error| Self { error: Some(format!("Couldn’t read settings: {e}")), ..Self::in_memory() };
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return saved(obj([])),
            Err(e) => return unsaved(e),
        };
        match Json::parse_bytes(&bytes) {
            Ok(root) if root.members().is_some() => saved(root),
            _ => {
                let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
                match std::fs::copy(path, path.with_file_name(format!("settings-unreadable-{now}.json"))) {
                    Ok(_) => saved(obj([])),
                    Err(e) => unsaved(e),
                }
            }
        }
    }

    pub fn get(&self, section: &str, key: &str) -> &Json {
        self.root.get(section).get(key)
    }

    /// Saves at once, unless the value is the one already there.
    pub fn set(&mut self, section: &str, key: &str, value: impl Into<Json>) {
        let value = value.into();
        let mut contents = self.root.get(section).clone();
        if contents.members().is_none() {
            if !contents.is_null() {
                self.root.set(&format!("{section} (unreadable)"), contents);
            }
            contents = obj([]);
        } else if contents.members().is_some_and(|m| m.iter().any(|(k, v)| k == key && *v == value)) {
            return;
        }
        contents.set(key, value);
        self.root.set(section, contents);
        if let Some(path) = &self.path {
            self.error = pulse_core::storage::write_atomic(path, self.root.to_pretty().as_bytes())
                .err()
                .map(|e| format!("Couldn’t save settings: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_one_setting_keeps_everything_this_version_cannot_read() {
        let dir = std::env::temp_dir().join(format!("pulse-prefs-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, r#"{"later":{"a":[1]},"battery":{"later":7,"alerts":true},"breaks":"?"}"#).unwrap();
        let mut prefs = Prefs::open(&path);
        assert_eq!(prefs.get("battery", "alerts").as_bool(), Some(true));
        assert_eq!(prefs.get("breaks", "on").as_bool(), None);
        prefs.set("battery", "alerts", false);
        prefs.set("breaks", "on", true);
        assert_eq!(prefs.error, None);

        let again = Prefs::open(&path);
        assert_eq!(again.get("battery", "alerts").as_bool(), Some(false));
        assert_eq!(again.get("battery", "later").as_f64(), Some(7.0));
        assert_eq!(again.get("later", "a").items().len(), 1);
        assert_eq!(again.get("breaks", "on").as_bool(), Some(true));
        assert_eq!(again.root.get("breaks (unreadable)").as_str(), Some("?"));

        std::fs::write(&path, "{ half a file").unwrap();
        Prefs::open(&path).set("agents", "on", true);
        let kept = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .find(|f| f.file_name().to_string_lossy().starts_with("settings-unreadable-"));
        assert_eq!(std::fs::read_to_string(kept.expect("a copy set aside").path()).unwrap(), "{ half a file");
        assert_eq!(Prefs::open(&path).get("agents", "on").as_bool(), Some(true));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
