//! Windows paths as remembered approvals compare them. One place has many spellings on Windows and one spelling can come
//! to mean another place, so only a path that can mean one place is ever remembered; for any other, Pulse asks again.

use crate::json::Json;

/// The one spelling of a full path, or `None` when it isn't certain what it names: relative, `..`, a short name
/// (`PROGRA~1`), a device, a stream, or a name Windows would quietly change (a trailing dot or space).
/// Only what is always the same is folded: `/` and `\`, the drive letter's case, `\\?\` on a plain path, and a closing
/// `\`. Upper and lower case in names stay apart, since a folder can be set to tell them apart.
pub fn steady(path: &str) -> Option<String> {
    let path = match path.strip_prefix(r"\\?\") {
        // After this prefix Windows takes `/` as part of a name.
        Some(rest) if rest.contains('/') => return None,
        Some(rest) => match rest.strip_prefix(r"UNC\") {
            Some(share) => format!(r"\\{share}"),
            None if drive(rest) => rest.to_owned(),
            None => return None,
        },
        None => path.replace('/', r"\"),
    };
    let (root, rest) = if drive(&path) {
        (path[..3].to_ascii_uppercase(), &path[3..])
    } else {
        (r"\\".to_owned(), path.strip_prefix(r"\\")?)
    };
    let rest = rest.strip_suffix('\\').unwrap_or(rest);
    let names: Vec<&str> = if rest.is_empty() { Vec::new() } else { rest.split('\\').collect() };
    let share = root == r"\\";
    // `\\.\` and `\\?\` fail `plain` as a server's name.
    ((!share || names.len() >= 2) && names.iter().all(|n| plain(n))).then(|| root + rest)
}

fn drive(path: &str) -> bool {
    matches!(path.as_bytes(), [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic())
}

fn plain(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name.contains([':', '*', '?', '"', '<', '>', '|', '/', '\\'])
        && !name.contains(|c: char| c.is_control())
        && !short_name(name)
}

fn short_name(name: &str) -> bool {
    name.as_bytes().windows(2).any(|w| w[0] == b'~' && w[1].is_ascii_digit())
}

/// `value` with every path in it in its one spelling, or `None` when one of them isn't certain. A plain relative path
/// is certain only `under_folder`: beside a working folder that is itself part of what's compared.
pub fn steady_all(value: &Json, under_folder: bool, field: &str) -> Option<Json> {
    Some(match value {
        Json::String(s) => {
            // A bare file name has no separator to distinguish it from an operation like "update".
            let path = matches!(field, "path" | "move_path" | "movePath" | "grantRoot" | "read" | "write");
            Json::String(steady_text(s, under_folder, path)?)
        }
        Json::Array(items) => {
            Json::Array(items.iter().map(|v| steady_all(v, under_folder, field)).collect::<Option<_>>()?)
        }
        Json::Object(members) => Json::Object(
            members
                .iter()
                .map(|(k, v)| Some((steady_text(k, under_folder, false)?, steady_all(v, under_folder, k)?)))
                .collect::<Option<_>>()?,
        ),
        other => other.clone(),
    })
}

fn steady_text(s: &str, under_folder: bool, path: bool) -> Option<String> {
    let has_drive = matches!(s.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
    if has_drive || s.starts_with([' ', '\\', '/']) {
        return steady(s);
    }
    if !path && s.contains("://") {
        return Some(s.to_owned());
    }
    if !path && !s.contains(['\\', '/']) {
        return (s != ".." && !short_name(s)).then(|| s.to_owned());
    }
    (under_folder && s.split(['\\', '/']).all(|n| plain(n) && n != "~")).then(|| s.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spellings_of_one_place_are_one() {
        for same in [
            r"C:\Users\Ann\Work",
            r"c:\Users\Ann\Work",
            "C:/Users/Ann/Work",
            r"C:\Users\Ann\Work\",
            r"\\?\C:\Users\Ann\Work",
        ] {
            assert_eq!(steady(same).as_deref(), Some(r"C:\Users\Ann\Work"), "{same}");
        }
        assert_eq!(steady(r"\\?\UNC\server\share\a"), steady(r"\\server\share\a"));
        assert_eq!(steady(r"d:\").as_deref(), Some(r"D:\"));
    }

    #[test]
    fn different_places_stay_apart() {
        assert_ne!(steady(r"C:\Work"), steady(r"C:\work"), "a folder can be case-sensitive");
        assert_ne!(steady(r"C:\Work"), steady(r"D:\Work"));
        assert_ne!(steady(r"C:\Work"), steady(r"C:\Work2"));
    }

    #[test]
    fn an_uncertain_path_has_no_spelling() {
        for unsure in [
            "",
            ".",
            "work",
            r".\work",
            r"C:",
            r"C:work",
            r"\work",
            "/tmp",
            r"C:\Users\Ann\..\Bob",
            r"C:\Users\.\Ann",
            r"C:\PROGRA~1\App",
            r"C:\Work\LONGNA~12.TXT",
            r"C:\Work.",
            r"C:\Work \a",
            r"C:\Work\\a",
            r"C:\a.txt:hidden",
            r"\\.\C:\Work",
            r"\\?\C:\a/b",
            r"\\?\GLOBALROOT\Device\X",
            r"\\?\Volume{0}\a",
            "//?/C:/a",
            r"\\server",
            r"\\server\share\..\other",
            "C:\\a\nb",
            r"C:\a\*",
        ] {
            assert_eq!(steady(unsure), None, "{unsure}");
        }
    }

    #[test]
    fn paths_inside_a_request_are_found_wherever_they_are() {
        let read = |text: &str| Json::parse(text).unwrap();
        let steady_all = |value: &Json, under_folder| super::steady_all(value, under_folder, "permissions");
        let (a, b) =
            (read(r#"{"fileSystem": {"write": ["c:/Work"]}}"#), read(r#"{"fileSystem": {"write": ["C:\\Work"]}}"#));
        assert_eq!(steady_all(&a, false).unwrap(), steady_all(&b, false).unwrap());
        assert!(steady_all(&read(r#"{"write": ["C:\\Work\\..\\Other"]}"#), true).is_none());
        assert!(steady_all(&read(r#"{"C:\\PROGRA~1": "write"}"#), true).is_none(), "a path can be a key");
        assert!(
            steady_all(&read(r#"{"network": {"enabled": true, "url": "https://example.com/a"}}"#), false).is_some()
        );
        assert!(steady_all(&read(r#"["src\\main.rs"]"#), true).is_some());
        assert!(steady_all(&read(r#"["src\\main.rs"]"#), false).is_none(), "relative to an unknown folder");
        assert!(steady_all(&read(r#"["~/Work"]"#), true).is_none());
    }
}
