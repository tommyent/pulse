//! Sounds for alerts and breaks: Windows' own from `%WINDIR%\Media`, or any file.

use std::path::{Path, PathBuf};

/// One player for each user of sound, so stopping the battery's alarm leaves a break's chime alone:
///
/// ```ignore
/// host.sounds.play("breaks", "chimes");      // once: %WINDIR%\Media\chimes.wav
/// host.sounds.repeat("battery", &imported);  // over and over: the path of a file
/// host.sounds.stop("battery");
/// ```
#[derive(Default)]
pub struct Sounds {
    #[cfg(windows)]
    players: std::collections::BTreeMap<&'static str, crate::platform::Player>,
}

impl Sounds {
    /// Plays a sound once, in place of what this user of sound was playing. A sound that can't be played is silent.
    pub fn play(&mut self, user: &'static str, sound: &str) {
        self.start(user, sound, false);
    }

    pub fn repeat(&mut self, user: &'static str, sound: &str) {
        self.start(user, sound, true);
    }

    pub fn stop(&mut self, user: &str) {
        #[cfg(windows)]
        self.players.remove(user);
        #[cfg(not(windows))]
        let _ = user;
    }

    pub fn is_playing(&self, user: &str) -> bool {
        #[cfg(windows)]
        return self.players.get(user).is_some_and(crate::platform::Player::is_playing);
        #[cfg(not(windows))]
        {
            let _ = user;
            false
        }
    }

    /// Only Windows plays: a development build on another system stays silent.
    fn start(&mut self, user: &'static str, sound: &str, repeat: bool) {
        self.stop(user);
        #[cfg(windows)]
        if let Some(player) = file(sound).and_then(|path| crate::platform::Player::start(&file_uri(&path), repeat)) {
            self.players.insert(user, player);
        }
        #[cfg(not(windows))]
        let _ = (user, sound, repeat);
    }
}

fn media_folder() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("WINDIR")?).join("Media"))
}

/// The names of the sounds in a folder, in order, without their extensions.
pub fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav")))
        .filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()))
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}

/// Windows' own sounds, for a sound picker.
pub fn windows_sounds() -> Vec<String> {
    media_folder().map(|folder| names_in(&folder)).unwrap_or_default()
}

/// A name is one of Windows' own sounds; a full path is itself.
#[cfg(any(windows, test))]
fn file(sound: &str) -> Option<PathBuf> {
    let path = Path::new(sound);
    if path.is_absolute() { Some(path.to_owned()) } else { Some(media_folder()?.join(format!("{sound}.wav"))) }
}

#[cfg(any(windows, test))]
fn file_uri(path: &Path) -> String {
    use std::fmt::Write;
    let mut uri = String::from("file:///");
    for byte in path.to_string_lossy().trim_start_matches('/').bytes() {
        match byte {
            b'\\' => uri.push('/'),
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b':' | b'-' | b'.' | b'_' | b'~' => uri.push(byte as char),
            _ => write!(uri, "%{byte:02X}").expect("writing to a string"),
        }
    }
    uri
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_found_by_name_and_reach_the_player_as_a_safe_address() {
        assert_eq!(
            file_uri(Path::new(r"C:\Windows\Media\Windows Ding.wav")),
            "file:///C:/Windows/Media/Windows%20Ding.wav"
        );
        assert_eq!(file_uri(Path::new(r"C:\Töne\100% #1.mp3")), "file:///C:/T%C3%B6ne/100%25%20%231.mp3");
        let own = std::env::temp_dir().join("mine.mp3");
        assert_eq!(file(own.to_str().unwrap()), Some(own));

        let folder = std::env::temp_dir().join(format!("pulse-sound-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["tada.wav", "Alarm01.WAV", "chimes.wav", "flourish.mid"] {
            std::fs::write(folder.join(name), "").unwrap();
        }
        assert_eq!(names_in(&folder), ["Alarm01", "chimes", "tada"]);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
