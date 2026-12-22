//! The Themes folder's file work, on `ThemeStore`'s own thread, never the UI's: the Mac's `ThemeFolder.swift`. Every
//! read is bounded and of a regular file, never through a link; Pulse writes and removes only the files it owns: the
//! examples, the guide, and the `.error` files that carry its mark.

use super::file::{ThemeFile, ThemeSlot};
use super::{BUILT_IN_FILES, MAX_FILE_BYTES, MAX_THEMES, Theme, built_in, guide};
use crate::storage::write_atomic;
use crate::time::iso8601;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

const MAX_ENTRIES: usize = 500; // directory entries looked at
const MAX_PROBLEMS: usize = 10; // `.error` files written in one pass (the built-ins come first)
const MAX_DIAGNOSTIC_BYTES: usize = 8 * 1024;
pub const GUIDE_NAME: &str = "AGENTS.md";

/// What a pass found: the themes that draw, what's wrong with each file, and anything about the folder as a whole.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scan {
    pub found: Vec<Theme>,
    pub issues: BTreeMap<String, String>,
    pub notice: Option<String>,
}

/// What stays between passes: each file's last good version, and what launch left alone.
#[derive(Default)]
pub struct Cache {
    last_good: HashMap<String, ThemeFile>,
    kept: HashMap<String, String>,
}

/// The outcome of importing one theme file.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportItem {
    pub file_name: String,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Added {
        id: String,
        name: String,
        appearance: ThemeSlot,
    },
    Existing {
        id: String,
        name: String,
        appearance: ThemeSlot,
    },
    /// Saved, but past the most themes Pulse reads.
    SavedNotListed {
        id: String,
        name: String,
        already_in_folder: bool,
    },
    Failed(String),
}

// MARK: reading

#[derive(Debug, PartialEq)]
enum Read {
    Data(Vec<u8>),
    TooBig,
    Missing,
    NotRegular(&'static str),
    Unreadable(String),
}

/// An entry itself, without following a link.
fn kind(path: &Path) -> Option<fs::FileType> {
    fs::symlink_metadata(path).ok().map(|m| m.file_type())
}

/// At most `limit` bytes of a regular file. The entry is checked before it's opened, so a pipe is never waited on and a
/// link never followed; a file that grows meanwhile still can't be read past `limit`.
fn read(path: &Path, limit: usize) -> Read {
    let failed = |e: io::Error| match e.kind() {
        io::ErrorKind::NotFound => Read::Missing,
        _ => Read::Unreadable(e.to_string()),
    };
    match fs::symlink_metadata(path) {
        Err(e) => return failed(e),
        Ok(m) if m.is_symlink() => return Read::NotRegular("a link"),
        Ok(m) if m.is_dir() => return Read::NotRegular("a folder"),
        Ok(m) if !m.is_file() => return Read::NotRegular("not a regular file"),
        Ok(_) => {}
    }
    let mut data = Vec::new();
    match File::open(path).and_then(|f| f.take(limit as u64 + 1).read_to_end(&mut data)) {
        Err(e) => failed(e),
        Ok(n) if n > limit => Read::TooBig,
        Ok(_) => Read::Data(data),
    }
}

/// The names among the folder's first `MAX_ENTRIES` entries, hidden ones counted but left out, and whether there were more.
fn names(folder: &Path) -> (Vec<String>, bool) {
    let Ok(dir) = fs::read_dir(folder) else { return (Vec::new(), false) };
    let mut out = Vec::new();
    for (seen, entry) in dir.flatten().enumerate() {
        if seen == MAX_ENTRIES {
            return (out, true);
        }
        if let Ok(name) = entry.file_name().into_string()
            && !name.starts_with('.')
        {
            out.push(name);
        }
    }
    (out, false)
}

/// A file of Pulse's that differs from `content` (missing counts as different).
fn differs(path: &Path, content: &[u8]) -> bool {
    !matches!(read(path, content.len()), Read::Data(d) if d == content)
}

fn too_big() -> String {
    let kb = MAX_FILE_BYTES / 1024;
    format!("- the file is over {kb} KB; a theme file is at most {kb} KB")
}

/// A theme file, or why it can't be used.
fn load(path: &Path) -> Result<ThemeFile, String> {
    match read(path, MAX_FILE_BYTES) {
        Read::Data(data) => ThemeFile::decode(&data),
        Read::TooBig => Err(too_big()),
        Read::Missing => Err("- the file went away while Pulse read it".into()),
        Read::NotRegular(what) => Err(format!("- it's {what}; a theme is a regular file")),
        Read::Unreadable(why) => Err(format!("- the file can't be read: {why}")),
    }
}

// MARK: what is Pulse's

/// The mark on each `.error` file Pulse writes, which makes it Pulse's whatever it says: an alternate data stream on
/// Windows, an extended attribute on the Mac this is developed on.
mod mark {
    use std::path::Path;

    #[cfg(not(target_os = "macos"))]
    mod imp {
        use super::*;
        fn stream(path: &Path) -> std::path::PathBuf {
            let mut name = path.as_os_str().to_owned();
            name.push(":pulse.diagnostic");
            name.into()
        }
        pub fn set(path: &Path) -> bool {
            std::fs::write(stream(path), b"1").is_ok()
        }
        pub fn is_set(path: &Path) -> bool {
            std::fs::File::open(stream(path)).is_ok()
        }
    }

    #[cfg(target_os = "macos")]
    mod imp {
        use super::*;
        use std::ffi::{CString, c_char, c_int, c_void};
        use std::os::unix::ffi::OsStrExt;
        unsafe extern "C" {
            fn setxattr(
                path: *const c_char,
                name: *const c_char,
                value: *const c_void,
                size: usize,
                at: u32,
                options: c_int,
            ) -> c_int;
            fn getxattr(
                path: *const c_char,
                name: *const c_char,
                value: *mut c_void,
                size: usize,
                at: u32,
                options: c_int,
            ) -> isize;
        }
        const NAME: &std::ffi::CStr = c"io.github.tommyent.pulse.diagnostic";
        const NO_FOLLOW: c_int = 1;
        pub fn set(path: &Path) -> bool {
            let Ok(path) = CString::new(path.as_os_str().as_bytes()) else { return false };
            // SAFETY: both strings end in NUL and the value is one readable byte.
            unsafe { setxattr(path.as_ptr(), NAME.as_ptr(), b"1".as_ptr().cast(), 1, 0, NO_FOLLOW) == 0 }
        }
        pub fn is_set(path: &Path) -> bool {
            let Ok(path) = CString::new(path.as_os_str().as_bytes()) else { return false };
            // SAFETY: both strings end in NUL; a null buffer of size 0 asks for the length alone.
            unsafe { getxattr(path.as_ptr(), NAME.as_ptr(), std::ptr::null_mut(), 0, 0, NO_FOLLOW) >= 0 }
        }
    }

    pub use imp::{is_set, set};
}

/// A `.error` Pulse wrote: a regular file carrying Pulse's mark.
fn is_our_error(path: &Path) -> bool {
    kind(path).is_some_and(|k| k.is_file()) && mark::is_set(path)
}

/// Gives a file another name without ever replacing one that's there (`rename` would).
fn move_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    fs::hard_link(from, to)?;
    fs::remove_file(from).inspect_err(|_| {
        let _ = fs::remove_file(to);
    })
}

/// A diagnostic, marked as Pulse's before it takes its name. A file someone makes meanwhile is never replaced; an
/// existing one is replaced only if it's Pulse's.
fn write_diagnostic(data: &[u8], path: &Path) {
    static N: AtomicU64 = AtomicU64::new(0);
    let exists = kind(path).is_some();
    if exists && !is_our_error(path) {
        return;
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temp = path.with_file_name(format!(".{name}.{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let written =
        OpenOptions::new().write(true).create_new(true).open(&temp).and_then(|mut f| f.write_all(data)).is_ok();
    let placed = written
        && mark::set(&temp)
        && if exists { fs::rename(&temp, path).is_ok() } else { move_exclusive(&temp, path).is_ok() };
    if !placed {
        let _ = fs::remove_file(&temp);
    }
}

// MARK: writing

/// The built-ins as files to copy, and the guide. A built-in's file that differs from what this version ships is first
/// moved aside as `<name>.json.replaced-<time>`; if that fails (the name is taken, the folder is read-only) the edit
/// stays where it is. Pulse replaces only regular files. What it left alone, and why, goes in the cache.
pub fn write_examples(folder: &Path, cache: &mut Cache, now: SystemTime) {
    cache.kept.clear();
    let _ = fs::create_dir_all(folder);
    let stamp = iso8601(now).replace(':', "").trim_end_matches('Z').to_owned();
    for (id, shipped) in BUILT_IN_FILES {
        let path = folder.join(format!("{id}.json"));
        if let Some(kind) = kind(&path) {
            if !kind.is_file() {
                let why = "it isn't a regular file (a link or a folder), so Pulse leaves it alone";
                cache.kept.insert((*id).into(), why.into());
                continue;
            }
            if !differs(&path, shipped) {
                continue;
            }
            let aside = format!("{id}.json.replaced-{stamp}");
            if let Err(e) = move_exclusive(&path, &folder.join(&aside)) {
                let why = format!("Pulse couldn't move your edit aside to {aside} ({e}), so it left the file as it is");
                cache.kept.insert((*id).into(), why);
                continue;
            }
        }
        let _ = write_atomic(&path, shipped);
    }
    let (path, text) = (folder.join(GUIDE_NAME), guide::text().as_bytes());
    if kind(&path).is_none_or(|k| k.is_file()) && differs(&path, text) {
        let _ = write_atomic(&path, text);
    }
}

// MARK: one pass

/// Every theme file read and checked: at most `MAX_ENTRIES` names looked at and `MAX_THEMES` theme files read, in order
/// of name; past that, one notice for the lot. `.error` files are written for at most `MAX_PROBLEMS` files.
pub fn scan(folder: &Path, cache: &mut Cache) -> Scan {
    let mut scan = Scan::default();
    let (listing, more) = names(folder);
    let mut files: Vec<&str> = listing.iter().filter_map(|n| n.strip_suffix(".json")).collect();
    files.sort_unstable();
    let (mut read_ids, mut skipped) = (BTreeSet::new(), Vec::new());
    for id in files {
        let path = folder.join(format!("{id}.json"));
        if let Some((_, shipped)) = BUILT_IN_FILES.iter().find(|(b, _)| *b == id) {
            if differs(&path, shipped) {
                let name = &built_in(id).expect("a built-in").file.name;
                let next = cache.kept.get(id).map_or_else(
                    || {
                        format!(
                            "The next launch puts it back, keeping your copy beside it as {id}.json.replaced-<time>."
                        )
                    },
                    |why| format!("At launch {why}."),
                );
                scan.issues.insert(id.into(), format!("{id}.json is Pulse's own {name}, written as an example: edits to it never apply. {next} Copy it under a new name to make a theme of your own."));
            }
            continue;
        }
        if read_ids.len() == MAX_THEMES {
            skipped.push(id);
            continue;
        }
        read_ids.insert(id);
        match load(&path) {
            Ok(file) => {
                cache.last_good.insert(id.into(), file.clone());
                scan.found.push(Theme { id: id.into(), file, built_in: false });
            }
            Err(problem) => {
                scan.issues.insert(id.into(), problem);
                // A broken edit keeps drawing the last good version.
                if let Some(good) = cache.last_good.get(id) {
                    scan.found.push(Theme { id: id.into(), file: good.clone(), built_in: false });
                }
            }
        }
    }
    // Files read in this pass only: one past the cap isn't drawn from the cache.
    cache.last_good.retain(|id, _| read_ids.contains(id.as_str()));
    let mut notes = Vec::new();
    if more {
        notes.push(format!("The Themes folder has more than {MAX_ENTRIES} entries; Pulse looked at the first {MAX_ENTRIES} it was given."));
    }
    if !skipped.is_empty() {
        let named = skipped.iter().take(3).map(|id| format!("{id}.json")).collect::<Vec<_>>().join(", ");
        let rest = if skipped.len() > 3 { ", …" } else { "" };
        notes.push(format!("Pulse reads at most {MAX_THEMES} theme files, in order of name; {} more aren't read ({named}{rest}), and one of those chosen in Settings draws Glass or Gloss.", skipped.len()));
    }
    scan.notice = (!notes.is_empty()).then(|| notes.join(" "));

    // Pulse's own `.error` files go where nothing is wrong any more; anyone else's stay, whatever they say.
    for name in &listing {
        if let Some(id) = name.strip_suffix(".error") {
            let path = folder.join(name);
            if !scan.issues.contains_key(id) && is_our_error(&path) {
                let _ = fs::remove_file(path);
            }
        }
    }
    let mut problems: Vec<(&String, &String)> = scan.issues.iter().collect();
    problems.sort_by_key(|(id, _)| built_in(id).is_none()); // the built-ins first, each group still in order of name
    for (id, reason) in problems.into_iter().take(MAX_PROBLEMS) {
        let shown = match (built_in(id), cache.last_good.contains_key(id)) {
            (Some(theme), _) => format!("its own {}", theme.file.name),
            (None, true) => "its last good version".into(),
            (None, false) => "Glass or Gloss".into(),
        };
        let mut data = format!("{id}.json can't be used, so Pulse draws {shown} instead. Fix it and Pulse reads it again by itself; {GUIDE_NAME} here describes every key.\n\n{reason}\n").into_bytes();
        data.truncate(MAX_DIAGNOSTIC_BYTES);
        let path = folder.join(format!("{id}.error"));
        if differs(&path, &data) {
            write_diagnostic(&data, &path);
        }
    }
    scan
}

// MARK: importing and removing

/// Names Windows keeps for devices: "con.json" is the console on Windows 10.
fn is_device(stem: &str) -> bool {
    matches!(stem, "con" | "prn" | "aux" | "nul")
        || matches!(stem.as_bytes(), [b'c', b'o', b'm', b'0'..=b'9'] | [b'l', b'p', b't', b'0'..=b'9'])
}

/// A theme file from anywhere, checked as the folder's own are, then copied in byte for byte under a name of its own:
/// the source's in lower case, letters, digits and dashes only, with "-2", "-3"… if that's taken or a built-in's. Never
/// replaces a file. One whose bytes are already in the folder is that theme.
pub fn import_theme(source: &Path, folder: &Path) -> ImportItem {
    let file_name = source.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let outcome = import(source, folder).unwrap_or_else(Outcome::Failed);
    ImportItem { file_name, outcome }
}

fn import(source: &Path, folder: &Path) -> Result<Outcome, String> {
    if !source.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
        return Err("Pulse themes must be .json files.".into());
    }
    let data = match read(source, MAX_FILE_BYTES) {
        Read::Data(data) => data,
        Read::TooBig => return Err(too_big()),
        Read::Missing => return Err("- the file isn't there".into()),
        Read::NotRegular(what) => return Err(format!("- it's {what}; a theme is a regular file")),
        Read::Unreadable(why) => return Err(format!("- the file can't be read: {why}")),
    };
    let file = ThemeFile::decode(&data)?;
    let (name, appearance) = (file.name, file.appearance);
    let mut existing = names(folder).0;
    existing.sort();
    for id in existing.iter().filter_map(|n| n.strip_suffix(".json")).filter(|id| built_in(id).is_none()) {
        if !differs(&folder.join(format!("{id}.json")), &data) {
            return Ok(Outcome::Existing { id: id.into(), name, appearance });
        }
    }
    let _ = fs::create_dir_all(folder);
    let stem = source.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    let words: Vec<&str> = stem.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let mut base = words.join("-");
    base.truncate(40);
    if base.is_empty() {
        base = "theme".into();
    } else if is_device(&base) {
        base.insert_str(0, "theme-");
    }
    for n in 1..=100 {
        let id = if n == 1 { base.clone() } else { format!("{base}-{n}") };
        let path = folder.join(format!("{id}.json"));
        if built_in(&id).is_some() || kind(&path).is_some() {
            continue;
        }
        let failed = |e: io::Error| format!("- it couldn't be copied into the Themes folder: {e}");
        let mut copy = OpenOptions::new().write(true).create_new(true).open(&path).map_err(failed)?;
        if let Err(e) = copy.write_all(&data) {
            drop(copy);
            let _ = fs::remove_file(&path);
            return Err(failed(e));
        }
        return Ok(Outcome::Added { id, name, appearance });
    }
    Err("- there's no free name for it in the Themes folder".into())
}

/// Outcomes against what the scan lists, so a file saved past the cap is never reported as added.
pub fn reconcile(mut items: Vec<ImportItem>, scan: &Scan) -> Vec<ImportItem> {
    for item in &mut items {
        let (id, name, already_in_folder) = match &item.outcome {
            Outcome::Added { id, name, .. } => (id, name, false),
            Outcome::Existing { id, name, .. } => (id, name, true),
            _ => continue,
        };
        if !scan.found.iter().any(|t| t.id == *id) {
            item.outcome = Outcome::SavedNotListed { id: id.clone(), name: name.clone(), already_in_folder };
        }
    }
    items
}

/// Moves an imported theme to the Recycle Bin with `recycle`. Refuses the built-ins.
pub fn remove_theme(id: &str, folder: &Path, recycle: impl Fn(&Path) -> Result<(), String>) -> Result<(), String> {
    if built_in(id).is_some() {
        return Err("Built-in themes can't be removed.".into());
    }
    if id.is_empty() || id.contains(['/', '\\', ':']) || id == "." || id == ".." {
        return Err("That theme file can't be removed.".into());
    }
    let path = folder.join(format!("{id}.json"));
    if kind(&path).is_none() {
        return Err(format!("{id}.json isn't in the Themes folder."));
    }
    recycle(&path)?;
    let diagnostic = folder.join(format!("{id}.error"));
    if is_our_error(&diagnostic) {
        let _ = fs::remove_file(diagnostic);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::TempDir;
    use crate::time::from_unix;

    fn ember() -> String {
        guide::examples()[0].clone()
    }

    fn write(folder: &Path, name: &str, data: impl AsRef<[u8]>) {
        fs::write(folder.join(name), data).unwrap();
    }

    fn list(folder: &Path) -> Vec<String> {
        let mut out: Vec<String> =
            fs::read_dir(folder).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        out.sort();
        out
    }

    fn text(folder: &Path, name: &str) -> String {
        fs::read_to_string(folder.join(name)).unwrap()
    }

    #[test]
    fn examples_are_the_built_ins_and_edits_move_aside() {
        let dir = TempDir::new("themes-examples");
        let (folder, mut cache, now) = (dir.0.join("Themes"), Cache::default(), from_unix(1_800_000_000.0));
        write_examples(&folder, &mut cache, now);
        for (id, data) in BUILT_IN_FILES {
            assert_eq!(fs::read(folder.join(format!("{id}.json"))).unwrap(), *data, "{id}");
        }
        assert_eq!(text(&folder, GUIDE_NAME), guide::text());
        assert_eq!(scan(&folder, &mut cache), Scan::default());

        // An edit is reported, never drawn, and kept aside at the next launch.
        write(&folder, "groove.json", "mine");
        let issue = scan(&folder, &mut cache).issues["groove"].clone();
        assert!(issue.contains("Pulse's own Groove") && issue.contains("The next launch puts it back"), "{issue}");
        assert!(text(&folder, "groove.error").contains("so Pulse draws its own Groove instead"));
        write_examples(&folder, &mut cache, now);
        assert_eq!(text(&folder, "groove.json.replaced-2027-01-15T080000"), "mine");
        assert!(scan(&folder, &mut cache).issues.is_empty() && !list(&folder).contains(&"groove.error".to_owned()));

        // Its backup name taken: both stay, and the reason is told.
        write(&folder, "groove.json", "mine again");
        write_examples(&folder, &mut cache, now);
        assert_eq!(text(&folder, "groove.json"), "mine again");
        assert_eq!(text(&folder, "groove.json.replaced-2027-01-15T080000"), "mine");
        assert!(scan(&folder, &mut cache).issues["groove"].contains("At launch Pulse couldn't move your edit aside"));

        // A folder under a built-in's name is left alone.
        fs::remove_file(folder.join("flat.json")).unwrap();
        fs::create_dir(folder.join("flat.json")).unwrap();
        write_examples(&folder, &mut cache, now);
        assert!(folder.join("flat.json").is_dir());
        assert!(scan(&folder, &mut cache).issues["flat"].contains("it isn't a regular file"));
    }

    #[test]
    fn a_broken_edit_draws_the_last_good_version() {
        let dir = TempDir::new("themes-scan");
        let (folder, mut cache) = (&dir.0, Cache::default());
        write(folder, "ember.json", ember());
        write(folder, "broken.json", r#"{"format": 1, "name": "Broken"}"#);
        let first = scan(folder, &mut cache);
        assert_eq!(first.found.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["ember"]);
        assert_eq!(first.issues["broken"], "- appearance: missing");
        assert!(text(folder, "broken.error").contains("so Pulse draws Glass or Gloss instead"));

        write(folder, "ember.json", ember().replace("#FF7A45", "#FF7A4"));
        let bad = scan(folder, &mut cache);
        assert_eq!(bad.found[0].file.look.accents.claude.text, "#FF7A45", "the bad value never draws");
        let error = text(folder, "ember.error");
        assert!(error.contains("accents.claude") && error.contains("its last good version"), "{error}");

        write(folder, "ember.json", ember());
        fs::remove_file(folder.join("broken.json")).unwrap();
        assert!(scan(folder, &mut cache).issues.is_empty());
        assert_eq!(list(folder), ["ember.json"], "both .error files are gone, and no temporary one is left");
    }

    #[test]
    fn only_marked_error_files_are_pulses() {
        let dir = TempDir::new("themes-owned");
        let (folder, mut cache) = (&dir.0, Cache::default());
        let note = "mine.json can't be used, so Pulse draws Glass or Gloss instead.";
        write(folder, "mine.error", note);
        write(folder, "unrelated.error", "a note");
        fs::create_dir(folder.join("notes.error")).unwrap();
        write(folder, "mine.json", "{}");
        assert!(scan(folder, &mut cache).issues.contains_key("mine"));
        assert_eq!(text(folder, "mine.error"), note, "not overwritten");
        fs::remove_file(folder.join("mine.json")).unwrap();
        scan(folder, &mut cache);
        assert_eq!(list(folder), ["mine.error", "notes.error", "unrelated.error"], "nor removed");

        // Pulse's own is at most 8 KB, and one a person put in its place is theirs.
        write(folder, "long.json", ember().replacen('{', &format!("{{\"{}\": 1,", "k".repeat(19_000)), 1));
        scan(folder, &mut cache);
        assert!(is_our_error(&folder.join("long.error")) && text(folder, "long.error").len() <= MAX_DIAGNOSTIC_BYTES);
        fs::remove_file(folder.join("long.error")).unwrap();
        write(folder, "long.error", "my own copy");
        scan(folder, &mut cache);
        write(folder, "long.json", ember());
        scan(folder, &mut cache);
        assert_eq!(text(folder, "long.error"), "my own copy");
    }

    #[test]
    fn reads_are_bounded() {
        let dir = TempDir::new("themes-bounded");
        let (folder, mut cache) = (&dir.0, Cache::default());
        write(folder, "zzz.json", ember());
        assert_eq!(scan(folder, &mut cache).found.len(), 1);
        write(folder, "a-big.json", ember() + &" ".repeat(8 << 20));
        fs::create_dir(folder.join("a-folder.json")).unwrap();
        for i in 0..MAX_THEMES {
            write(folder, &format!("many-{i:02}.json"), ember());
        }
        let full = scan(folder, &mut cache);
        assert_eq!(full.issues["a-big"], "- the file is over 64 KB; a theme file is at most 64 KB");
        assert_eq!(full.issues["a-folder"], "- it's a folder; a theme is a regular file");
        assert_eq!(full.found.len(), MAX_THEMES - 2);
        let notice = full.notice.unwrap();
        assert!(notice.contains("3 more aren't read (many-48.json, many-49.json, zzz.json)"), "{notice}");
        assert!(!cache.last_good.contains_key("zzz") && !list(folder).contains(&"zzz.error".to_owned()));

        let hidden = TempDir::new("themes-hidden");
        for i in 0..=MAX_ENTRIES {
            write(&hidden.0, &format!(".h{i}"), "");
        }
        assert!(scan(&hidden.0, &mut cache).notice.unwrap().contains("more than 500 entries"));
    }

    #[cfg(unix)]
    #[test]
    fn links_are_refused_and_never_followed() {
        let (dir, outside) = (TempDir::new("themes-links"), TempDir::new("themes-outside"));
        let folder = &dir.0;
        write(&outside.0, "good.json", ember());
        std::os::unix::fs::symlink(outside.0.join("good.json"), folder.join("linked.json")).unwrap();
        std::os::unix::fs::symlink(outside.0.join("good.json"), folder.join(GUIDE_NAME)).unwrap();
        let mut cache = Cache::default();
        write_examples(folder, &mut cache, SystemTime::now());
        assert_eq!(scan(folder, &mut cache).issues["linked"], "- it's a link; a theme is a regular file");
        assert_eq!(text(&outside.0, "good.json"), ember(), "the guide isn't written through a link");
        let item = import_theme(&folder.join("linked.json"), folder);
        assert_eq!(item.outcome, Outcome::Failed("- it's a link; a theme is a regular file".into()));
    }

    #[test]
    fn imports_copy_byte_for_byte_and_never_replace() {
        let (dir, elsewhere) = (TempDir::new("themes-import"), TempDir::new("themes-elsewhere"));
        let folder = &dir.0;
        let take = |name: &str, data: &str| {
            write(&elsewhere.0, name, data);
            import_theme(&elsewhere.0.join(name), folder).outcome
        };
        let added = |id: &str| Outcome::Added { id: id.into(), name: "Ember".into(), appearance: ThemeSlot::Dark };
        assert_eq!(take("My Ember!.json", &ember()), added("my-ember"));
        assert_eq!(text(folder, "my-ember.json"), ember());
        let again = Outcome::Existing { id: "my-ember".into(), name: "Ember".into(), appearance: ThemeSlot::Dark };
        assert_eq!(take("another.json", &ember()), again);
        let variant = |n: u8| ember().replace("#1A1412", &format!("#1814{n:02}"));
        assert_eq!(take("My Ember!.json", &variant(1)), added("my-ember-2"));
        assert_eq!(take("groove.json", &variant(2)), added("groove-2"), "a built-in's name is never taken");
        assert_eq!(take("CON!.json", &variant(3)), added("theme-con"), "nor a device's");
        assert_eq!(take("日本.json", &variant(4)), added("theme"));
        assert_eq!(take("a.b.JSON", &variant(5)), added("a-b"));
        let before = list(folder);
        assert!(
            matches!(take("bad.json", &ember().replace("#FF7A45", "x")), Outcome::Failed(r) if r.contains("accents.claude"))
        );
        assert_eq!(take("photo.png", ""), Outcome::Failed("Pulse themes must be .json files.".into()));
        assert_eq!(
            import_theme(Path::new("gone.json"), folder).outcome,
            Outcome::Failed("- the file isn't there".into())
        );
        assert_eq!(list(folder), before);
    }

    #[test]
    fn a_file_past_the_cap_is_saved_but_not_listed() {
        let (dir, elsewhere) = (TempDir::new("themes-cap"), TempDir::new("themes-cap-from"));
        for i in 0..MAX_THEMES {
            write(&dir.0, &format!("aa-{i:02}.json"), ember());
        }
        write(&elsewhere.0, "zz.json", ember().replace("Ember", "ZZ"));
        for already_in_folder in [false, true] {
            let item = import_theme(&elsewhere.0.join("zz.json"), &dir.0);
            let items = reconcile(vec![item], &scan(&dir.0, &mut Cache::default()));
            assert_eq!(
                items[0].outcome,
                Outcome::SavedNotListed { id: "zz".into(), name: "ZZ".into(), already_in_folder }
            );
        }
    }

    #[test]
    fn removing_refuses_built_ins_and_paths() {
        let dir = TempDir::new("themes-remove");
        let folder = &dir.0;
        let recycle = |p: &Path| fs::remove_file(p).map_err(|e| e.to_string());
        write_examples(folder, &mut Cache::default(), SystemTime::now());
        write(folder, "bad.json", "{}");
        scan(folder, &mut Cache::default());
        assert!(folder.join("bad.error").exists());
        assert_eq!(remove_theme("bad", folder, recycle), Ok(()));
        assert!(!folder.join("bad.json").exists() && !folder.join("bad.error").exists());
        assert_eq!(remove_theme("flat", folder, recycle), Err("Built-in themes can't be removed.".into()));
        for id in ["", "..", "../x", "..\\x", "flat.json:stream"] {
            assert_eq!(remove_theme(id, folder, recycle), Err("That theme file can't be removed.".into()), "{id}");
        }
        assert_eq!(remove_theme("gone", folder, recycle), Err("gone.json isn't in the Themes folder.".into()));
        write(folder, "locked.json", ember());
        assert_eq!(
            remove_theme("locked", folder, |_| Err("The file is locked.".into())),
            Err("The file is locked.".into())
        );
        assert!(folder.join("locked.json").exists() && folder.join("flat.json").exists());
    }
}
