//! The alert sounds: files imported into Pulse's own folder, then Windows' own from `%WINDIR%\Media`. A sound is known by
//! its file name without the extension.

use std::fs;
use std::path::{Path, PathBuf};

pub const LOW: &str = "Windows Battery Low";
pub const CRITICAL: &str = "Windows Battery Critical";
/// What the open dialog offers and the folders are searched for.
pub const EXTENSIONS: [&str; 6] = ["wav", "mp3", "m4a", "aac", "wma", "flac"];

#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub name: String,
    pub path: PathBuf,
}

/// Imports first, so an import named like one of Windows' sounds replaces it.
pub fn folders(data_dir: &Path) -> Vec<PathBuf> {
    let windows = std::env::var_os("WINDIR").filter(|_| cfg!(windows)).map(|w| PathBuf::from(w).join("Media"));
    [Some(folder(data_dir)), windows].into_iter().flatten().collect()
}

/// Where imports go.
pub fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join("Sounds")
}

fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn is_audio(path: &Path) -> bool {
    path.extension().is_some_and(|e| EXTENSIONS.iter().any(|known| e.eq_ignore_ascii_case(known)))
}

/// Every sound by name, alphabetically.
pub fn all(folders: &[PathBuf]) -> Vec<Sound> {
    let mut sounds: Vec<Sound> = Vec::new();
    for dir in folders {
        let mut found: Vec<PathBuf> =
            fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| is_audio(p)).collect();
        found.sort();
        for path in found {
            let name = stem(&path);
            if !sounds.iter().any(|s| s.name.eq_ignore_ascii_case(&name)) {
                sounds.push(Sound { name, path });
            }
        }
    }
    sounds.sort_by_key(|s| s.name.to_lowercase());
    sounds
}

/// The file to play for a chosen sound; `None` is silence. One that went missing falls back to the critical default, so
/// an alert is never silent by accident.
pub fn find(name: Option<&str>, sounds: &[Sound]) -> Option<PathBuf> {
    let named = |name: &str| sounds.iter().find(|s| s.name.eq_ignore_ascii_case(name)).map(|s| s.path.clone());
    named(name?).or_else(|| named(CRITICAL))
}

#[derive(Debug, Default, PartialEq)]
pub struct Import {
    pub added: Vec<String>,
    pub replaced: Vec<String>,
    pub rejected: Vec<String>,
}

impl Import {
    /// For Settings, beside the button.
    pub fn message(&self) -> String {
        let list = |what: &str, names: &[String]| (!names.is_empty()).then(|| format!("{what} {}", names.join(", ")));
        let done: Vec<String> =
            [list("Added", &self.added), list("Replaced", &self.replaced)].into_iter().flatten().collect();
        let done =
            (!done.is_empty()).then(|| format!("{}. Choose under Low sound or Critical sound.", done.join("; ")));
        let bad = list("Couldn't import", &self.rejected).map(|bad| format!("{bad}."));
        [done, bad].into_iter().flatten().collect::<Vec<_>>().join(" ")
    }
}

/// Copies the chosen files into `folder`. `playable` tries to open one as sound.
pub fn import(files: &[PathBuf], folder: &Path, playable: impl Fn(&Path) -> bool) -> Import {
    let mut result = Import::default();
    let _ = fs::create_dir_all(folder);
    for file in files {
        let Some(file_name) = file.file_name() else { continue };
        let target = folder.join(file_name);
        let existed = target.exists();
        let same = existed && fs::canonicalize(file).ok() == fs::canonicalize(&target).ok();
        // Read whole before anything is written: a file that can't be read leaves an earlier import alone.
        let copied = same
            || (is_audio(file)
                && playable(file)
                && fs::read(file).and_then(|data| crate::storage::write_atomic(&target, &data)).is_ok());
        if !copied {
            result.rejected.push(file_name.to_string_lossy().into_owned());
        } else if existed {
            result.replaced.push(stem(&target));
        } else {
            result.added.push(stem(&target));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::TempDir;

    fn put(path: PathBuf, text: &str) -> PathBuf {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn imports_come_before_windows_own_and_a_missing_sound_is_never_silence() {
        let dir = TempDir::new("sounds");
        let (mine, media) = (dir.0.join("Sounds"), dir.0.join("Media"));
        let tada = put(mine.join("Tada.mp3"), "mine");
        put(media.join("tada.wav"), "theirs");
        let critical = put(media.join("Windows Battery Critical.WAV"), "");
        put(media.join("desktop.ini"), "");
        let sounds = all(&[mine, media, dir.0.join("absent")]);
        assert_eq!(sounds.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Tada", CRITICAL]);
        assert_eq!(find(Some("Tada"), &sounds), Some(tada.clone()));
        assert_eq!(find(Some("tada"), &sounds), Some(tada), "the imported sound replaces the saved Windows one");
        assert_eq!(find(Some("deleted"), &sounds), Some(critical));
        assert_eq!(find(None, &sounds), None);
        assert_eq!(find(Some("deleted"), &[]), None);
    }

    #[test]
    fn importing_reports_each_file() {
        let dir = TempDir::new("sound-import");
        let folder = dir.0.join("Sounds");
        let from = |name: &str, text: &str| put(dir.0.join("Downloads").join(name), text);
        let playable = |p: &Path| fs::read(p).is_ok_and(|b| b != b"broken");
        let first =
            import(&[from("Bell.wav", "1"), from("Bad.wav", "broken"), from("notes.txt", "x")], &folder, playable);
        assert_eq!(
            first.message(),
            "Added Bell. Choose under Low sound or Critical sound. Couldn't import Bad.wav, notes.txt."
        );
        let again = import(&[from("Bell.wav", "2"), from("Gong.wav", "3")], &folder, playable);
        assert_eq!(again.message(), "Added Gong; Replaced Bell. Choose under Low sound or Critical sound.");
        assert_eq!(fs::read_to_string(folder.join("Bell.wav")).unwrap(), "2");
        let itself = import(&[folder.join("Bell.wav")], &folder, playable);
        assert_eq!(itself.replaced, ["Bell"]);
        assert_eq!(fs::read_to_string(folder.join("Bell.wav")).unwrap(), "2", "importing a copy over itself keeps it");
        let bad = import(&[from("Bell.wav", "broken")], &folder, playable);
        assert_eq!((bad.message().as_str(), bad.rejected.len()), ("Couldn't import Bell.wav.", 1));
        assert_eq!(fs::read_to_string(folder.join("Bell.wav")).unwrap(), "2", "the earlier import stays");
        assert_eq!(Import::default().message(), "");
    }
}
