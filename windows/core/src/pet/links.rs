//! Where a link in a reply leads, and whether what it leads to may be opened or only shown in Explorer.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Web(String),
    /// A full path on a local drive.
    File(String),
}

fn has_drive(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'/' | b'\\')
}

fn percent_decoded(text: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut rest = text.as_bytes();
    while let Some((byte, after)) = rest.split_first() {
        let hex = (*byte == b'%').then(|| std::str::from_utf8(after.get(..2)?).ok()).flatten();
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(value) => {
                out.push(value);
                rest = &after[2..];
            }
            None => {
                out.push(*byte);
                rest = after;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// Web and mail links stay as they are. Codex writes file links as bare paths, often relative to the conversation's
/// folder and sometimes with a `:line` suffix: those become full paths there. Never followed: another app's link, and a
/// network share, a device or a file's stream (just looking at a share signs in to its server).
pub fn target(link: &str, folder: &str, home: &str) -> Option<Link> {
    let lower = link.to_ascii_lowercase();
    if ["http://", "https://", "mailto:"].iter().any(|s| lower.starts_with(s)) {
        return Some(Link::Web(link.to_owned()));
    }
    let path = if lower.starts_with("file://") { &link[7..] } else { link };
    if path.contains("://") || (path.len() != link.len() && !path.starts_with('/')) {
        return None; // another app's, or file://server/share
    }
    // Anchor and line number go while still encoded: an encoded # is part of the file's name.
    let mut path = path.split('#').next().unwrap_or_default();
    while let Some((before, line)) = path.rsplit_once(':')
        && !line.is_empty()
        && line.bytes().all(|b| b.is_ascii_digit())
    {
        path = before;
    }
    let path = percent_decoded(path)?;
    let path = path.strip_prefix('/').filter(|p| has_drive(p)).unwrap_or(&path); // /C:/…
    let rooted = path.starts_with(['/', '\\']);
    let full = match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => format!("{home}{rest}"),
        _ if has_drive(path) => path.to_owned(),
        _ if rooted || path.is_empty() => return None,
        _ => format!("{}\\{path}", folder.trim_end_matches(['/', '\\'])),
    };
    // One colon, the drive's: any other names a stream.
    let plain = has_drive(&full) && !full[2..].contains(':') && !full.chars().any(char::is_control);
    plain.then(|| Link::File(full.replace('/', "\\")))
}

/// Text, images, PDFs, audio and video. Windows decides by its ending what a file does when opened, so only endings
/// known to open a viewer count: a script's app may run it.
const DOCUMENTS: &[&str] = &[
    "txt", "md", "markdown", "log", "csv", "tsv", "json", "xml", "yaml", "yml", "toml", "html", "htm", "css", "rs",
    "swift", "c", "h", "cpp", "go", "sql", "pdf", "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "heic",
    "mp3", "wav", "m4a", "aac", "flac", "ogg", "mp4", "m4v", "mov", "mkv", "webm", "avi",
];

/// What a file link resolves to, and whether it opens in its app: documents and plain folders do. Anything else, a
/// program, script or shortcut included, is only shown in Explorer. `None`: nothing there.
pub fn opens(file: &Path) -> Option<(PathBuf, bool)> {
    let real = file.canonicalize().ok()?;
    let name = real.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let open = if real.is_dir() {
        !name.contains(".{") // a folder named after a shell object opens as that object
    } else {
        name.rsplit_once('.').is_some_and(|(_, ending)| DOCUMENTS.contains(&ending))
    };
    Some((real, open))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::TempDir;

    fn file(link: &str) -> Option<String> {
        match target(link, "C:\\Users\\me\\Documents\\codex-pet", "C:\\Users\\me")? {
            Link::File(path) => Some(path),
            Link::Web(_) => panic!("{link} is a file"),
        }
    }

    #[test]
    fn file_links_become_full_paths() {
        let pet = |rest: &str| Some(format!("C:\\Users\\me\\Documents\\codex-pet\\{rest}"));
        assert_eq!(file("research/projects-directory-list.txt"), pet("research\\projects-directory-list.txt"));
        assert_eq!(file("C:/notes.md:12").as_deref(), Some("C:\\notes.md"));
        assert_eq!(file("/C:/notes.md").as_deref(), Some("C:\\notes.md"));
        assert_eq!(file("file:///C:/my%20notes.md#L4").as_deref(), Some("C:\\my notes.md"));
        assert_eq!(file("Sources/a.swift:12:3"), pet("Sources\\a.swift"));
        assert_eq!(file("a.swift#L4"), pet("a.swift"));
        assert_eq!(file("my%20notes.txt"), pet("my notes.txt"));
        assert_eq!(file("notes%23draft.txt"), pet("notes#draft.txt"));
        assert_eq!(file("100%.txt"), pet("100%.txt"));
        assert_eq!(file("~/Downloads/x.pdf").as_deref(), Some("C:\\Users\\me\\Downloads\\x.pdf"));
    }

    #[test]
    fn web_links_stay_and_other_apps_links_are_never_followed() {
        for web in ["https://example.com/a", "mailto:a@example.com", "HTTP://example.com"] {
            assert_eq!(target(web, "C:\\p", "C:\\h"), Some(Link::Web(web.into())));
        }
        let never = [
            "ms-settings://x",
            "vscode://file/a",
            "ms-msdt:/id",
            "javascript:alert(1)",
            "",
            "/etc/hosts",
            "\\\\server\\share\\a.txt",
            "//server/share/a.txt",
            "%5C%5Cserver%5Cshare",
            "file://server/share/a.txt",
            "file:////server/share/a.txt",
            "\\\\?\\C:\\a.txt",
            "\\\\.\\pipe\\x",
            "note.txt:stream",
            "notes%3A12",
            "C:\\a.txt::$DATA",
            "C:relative.txt",
            "a%00.txt",
        ];
        for link in never {
            assert_eq!(target(link, "C:\\p", "C:\\h"), None, "{link}");
        }
    }

    #[test]
    fn only_documents_and_folders_open() {
        let dir = TempDir::new("links");
        let at = |name: &str| dir.0.join(name);
        std::fs::create_dir(at("folder")).unwrap();
        std::fs::create_dir(at("x.{21EC2020-3AEA-1069-A2DD-08002B30309D}")).unwrap();
        let documents = ["note.txt", "PHOTO.JPG"];
        let shown = [
            "run.exe",
            "run.cmd",
            "script.ps1",
            "report.py",
            "page.js",
            "site.url",
            "app.lnk",
            "note.txt.vbs",
            "plain",
            "sheet.xlsm",
            "x.scr",
            "x.hta",
            "x.reg",
        ];
        for name in documents.iter().chain(&shown) {
            std::fs::write(at(name), "x").unwrap();
        }
        let opens = |name: &str| opens(&at(name)).map(|found| found.1);
        for name in documents.iter().chain(&["folder"]) {
            assert_eq!(opens(name), Some(true), "{name}");
        }
        for name in shown.iter().chain(&["x.{21EC2020-3AEA-1069-A2DD-08002B30309D}"]) {
            assert_eq!(opens(name), Some(false), "{name} is only shown in Explorer");
        }
        assert_eq!(opens("missing.txt"), None);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(at("run.exe"), at("results.txt")).unwrap();
            assert_eq!(opens("results.txt"), Some(false), "judged by what it resolves to");
        }
    }
}
