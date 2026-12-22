//! What the Appearance pane and its theme browser say: the Mac's `ThemeRejectionSummary`, `ThemeImportBatch` and the
//! texts of `ThemeBrowser`, with the Recycle Bin, File Explorer and Windows where it says Trash, Finder and macOS.

use super::saved::{Appearance, Mode};
use super::{ColorScheme, ImportItem, MAX_THEMES, Outcome, Theme, ThemeSlot};
use std::path::Path;

pub fn look_name(scheme: ColorScheme) -> &'static str {
    if scheme == ColorScheme::Light { "Light" } else { "Dark" }
}

/// The look a theme for one look only is for; one for either gives the dark one.
fn own_look(theme: &Theme) -> ColorScheme {
    if theme.file.appearance == ThemeSlot::Light { ColorScheme::Light } else { ColorScheme::Dark }
}

/// The look "Use for … Look" saves a theme to: the one being edited if it fits, else its own.
pub fn target_look(theme: &Theme, slot: ColorScheme) -> ColorScheme {
    if theme.file.appearance.fits(slot) { slot } else { own_look(theme) }
}

// MARK: refused files

/// Why a file was refused in plain words, and the exact detail after it.
pub fn describe(reason: &str) -> (String, Option<String>) {
    let mut lines = reason.split('\n').map(|l| l.trim_matches(['-', ' '])).filter(|l| !l.is_empty());
    let first = lines.next().unwrap_or(reason.trim());
    let has = |part: &str| first.contains(part);
    if first.starts_with("Drop a theme") || first.starts_with("Pulse themes must be") {
        return (first.to_owned(), None);
    }
    let summary = match first {
        "" => return ("This file isn't a valid Pulse theme.".to_owned(), None),
        _ if has("over 64 KB") || has("at most 64 KB") => {
            return ("This file is too large for a Pulse theme (64 KB max).".to_owned(), None);
        }
        _ if has("is Pulse's own") => "Built-in example files can't be edited directly.",
        _ if has("made for a newer Pulse") => "This theme was made for a newer version of Pulse.",
        _ if first.starts_with("not JSON:") => "This file isn't valid JSON.",
        _ if has("one JSON object") => "This file isn't a Pulse theme.",
        _ if has("it's a link") || has("it's a folder") || has("not a regular file") => {
            "Only regular theme files can be imported."
        }
        _ if has("isn't there") || has("went away") => "The file couldn't be found.",
        _ if has("can't be read:") => "Pulse couldn't read this file.",
        _ if has("not a key Pulse knows") => "This file has a setting Pulse doesn't recognise.",
        _ if has(": missing") => "This file is missing a required theme setting.",
        _ if has("should be ")
            || has("is outside ")
            || has("flat theme (no groove) is dark only")
            || has("for a flat theme only") =>
        {
            "A setting in this theme file isn't valid."
        }
        _ => "This file isn't a valid Pulse theme.",
    };
    (summary.to_owned(), Some(first.to_owned()))
}

pub fn folder_issues_headline(problems: usize, notice: bool) -> Option<String> {
    let files = match problems {
        0 => return notice.then(|| "Some files in the Themes folder weren't loaded".to_owned()),
        1 => "1 file in the Themes folder can't be used".to_owned(),
        n => format!("{n} files in the Themes folder can't be used"),
    };
    Some(if notice { format!("{files} · folder limit reached") } else { files })
}

// MARK: imports

/// The id and look of a theme an import left ready to choose.
fn ready(item: &ImportItem) -> Option<(&str, ThemeSlot)> {
    match &item.outcome {
        Outcome::Added { id, appearance, .. } | Outcome::Existing { id, appearance, .. } => Some((id, *appearance)),
        _ => None,
    }
}

/// One line for several files at once: "1 theme added · 1 file couldn't be imported".
pub fn batch_headline(items: &[ImportItem]) -> Option<String> {
    if items.len() < 2 {
        return None;
    }
    let count = |which: fn(&Outcome) -> bool| items.iter().filter(|i| which(&i.outcome)).count();
    let added = count(|o| matches!(o, Outcome::Added { .. }));
    let existing = count(|o| matches!(o, Outcome::Existing { .. }));
    let unlisted = count(|o| matches!(o, Outcome::SavedNotListed { .. }));
    let failed = count(|o| matches!(o, Outcome::Failed(_)));
    let parts = [
        (added, format!("{added} {} added", if added == 1 { "theme" } else { "themes" })),
        (existing, format!("{existing} already imported")),
        (unlisted, format!("{unlisted} saved but over the {MAX_THEMES}-theme limit")),
        (failed, format!("{failed} {} couldn't be imported", if failed == 1 { "file" } else { "files" })),
    ];
    Some(parts.into_iter().filter(|(n, _)| *n > 0).map(|(_, text)| text).collect::<Vec<_>>().join(" · "))
}

/// The line that stays above the buttons while a file of the import was refused.
pub fn failure_title(items: &[ImportItem]) -> Option<String> {
    let failed = items.iter().find(|i| matches!(i.outcome, Outcome::Failed(_)))?;
    Some(batch_headline(items).unwrap_or_else(|| format!("{} couldn't be imported", failed.file_name)))
}

/// The theme to select after an import: a new one that fits the look first.
pub fn preferred(items: &[ImportItem], slot: ColorScheme) -> Option<&str> {
    let is_added = |i: &&ImportItem| matches!(i.outcome, Outcome::Added { .. });
    let (added, existing): (Vec<_>, Vec<_>) = items.iter().partition(is_added);
    let fitting = |items: &[&'_ ImportItem]| items.iter().position(|i| ready(i).is_some_and(|(_, a)| a.fits(slot)));
    let any = |items: &[&'_ ImportItem]| items.iter().position(|i| ready(i).is_some());
    let item = fitting(&added)
        .map(|i| added[i])
        .or_else(|| fitting(&existing).map(|i| existing[i]))
        .or_else(|| any(&added).map(|i| added[i]))
        .or_else(|| any(&existing).map(|i| existing[i]))?;
    ready(item).map(|(id, _)| id)
}

/// Themes for the other look only that this import brought, which the list keeps showing while it's open.
pub fn other_look_ids(items: &[ImportItem], slot: ColorScheme) -> impl Iterator<Item = &str> {
    items.iter().filter_map(ready).filter(move |(_, a)| !a.fits(slot)).map(|(id, _)| id)
}

/// One file of several.
pub fn item_line(item: &ImportItem) -> String {
    let from = &item.file_name;
    match &item.outcome {
        Outcome::Added { id, name, .. } if *from == format!("{id}.json") => format!("{from}: added ({name})"),
        Outcome::Added { id, name, .. } => format!("{from}: added {name} as {id}.json"),
        Outcome::Existing { id, name, .. } if *from == format!("{id}.json") => {
            format!("{from}: already imported ({name})")
        }
        Outcome::Existing { id, name, .. } => format!("{from}: already imported as {name} ({id}.json)"),
        Outcome::SavedNotListed { id, name, already_in_folder } => {
            let place = if *from == format!("{id}.json") { String::new() } else { format!(" as {id}.json") };
            let what = if *already_in_folder { "already in Themes folder".to_owned() } else { format!("saved {name}") };
            format!("{from}: {what}{place}, but not listed (Pulse shows at most {MAX_THEMES} imported themes)")
        }
        Outcome::Failed(reason) => match describe(reason) {
            (summary, Some(detail)) => format!("{from}: {summary} ({detail})"),
            (summary, None) => format!("{from}: {summary}"),
        },
    }
}

/// What one imported file came to: a line, and a smaller one under it. Nothing for one that was added: it's selected.
pub fn single_import(item: &ImportItem) -> Option<(String, Option<String>)> {
    match &item.outcome {
        Outcome::Added { .. } => None,
        Outcome::Existing { id, .. } => Some((format!("Already in your Themes folder — selected {id}.json."), None)),
        Outcome::SavedNotListed { id, name, already_in_folder } => {
            let what = if *already_in_folder {
                format!("{id}.json is in your Themes folder")
            } else {
                format!("{name} was saved as {id}.json")
            };
            Some((
                format!("{what}, but Pulse shows at most {MAX_THEMES} imported themes"),
                Some("Remove an unused imported theme or choose More › Open Themes Folder to make room.".into()),
            ))
        }
        Outcome::Failed(reason) => Some(describe(reason)),
    }
}

/// Something dropped on the pane that isn't a theme file on this PC, refused before it's opened.
pub fn refuse_dropped(dropped: &str) -> Option<ImportItem> {
    let refused = |file_name: &str, why: &str| {
        Some(ImportItem { file_name: file_name.to_owned(), outcome: Outcome::Failed(why.to_owned()) })
    };
    if dropped.contains("://") {
        return refused(dropped, "Drop a theme .json file from your PC — web links can't be imported.");
    }
    let path = Path::new(dropped);
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
        return None;
    }
    refused(&path.file_name().unwrap_or_default().to_string_lossy(), "Pulse themes must be .json files.")
}

// MARK: the list

/// The imported themes listed: those that fit the look, and any for the other look imported while the list is open.
pub fn visible_imported<'a>(themes: &'a [Theme], slot: ColorScheme, other_look: &[String]) -> Vec<&'a Theme> {
    let shown = |t: &&Theme| !t.built_in && (t.file.appearance.fits(slot) || other_look.contains(&t.id));
    themes.iter().filter(shown).collect()
}

fn shares_name(theme: &Theme, listed: &[&Theme]) -> bool {
    listed.iter().filter(|t| t.file.name == theme.file.name).count() > 1
}

/// The small line under a theme's name: its file if another has the same name, and its look if it's for the other one.
pub fn row_subtitle(theme: &Theme, listed: &[&Theme], slot: ColorScheme) -> Option<String> {
    let file = (!theme.built_in && shares_name(theme, listed)).then(|| format!("{}.json", theme.id));
    let look = (!theme.file.appearance.fits(slot)).then(|| format!("{} look", look_name(own_look(theme))));
    let parts: Vec<String> = file.into_iter().chain(look).collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// A row's accessible name.
pub fn row_label(theme: &Theme, listed: &[&Theme], in_use: bool, problem: bool, slot: ColorScheme) -> String {
    let mut parts = vec![theme.file.name.clone()];
    if shares_name(theme, listed) {
        parts.push(if theme.built_in { "built into Pulse".into() } else { format!("{}.json", theme.id) });
    }
    if !theme.built_in {
        parts.push("imported".into());
    }
    if !theme.file.appearance.fits(slot) {
        parts.push(format!("for {} look", look_name(own_look(theme))));
    }
    if in_use {
        parts.push("in use".into());
    }
    if problem {
        parts.push("reload problem".into());
    }
    parts.join(", ")
}

/// Under a theme that's for the other look only.
pub fn other_look_explanation(theme: &Theme, mode: Mode, saved: bool) -> String {
    let look = look_name(own_look(theme));
    if saved {
        let when = match mode {
            Mode::Auto => format!("It will show whenever Windows uses {look} mode."),
            _ => format!("It will show when you switch Mode to {look} or Auto."),
        };
        return format!("Saved for {look} look. {when}");
    }
    let when = match mode {
        Mode::Auto => format!("whenever Windows uses {look} mode"),
        _ => format!("when you switch Mode to {look} or Auto"),
    };
    let name = &theme.file.name;
    format!("{name} is for {look} look only. Click Use for {look} Look to save it for {when} (your Mode won't change).")
}

// MARK: removing

/// The question before a theme in use is removed. `None`: no look uses it, so it's removed without asking.
pub fn removal_question(theme: &Theme, appearance: &Appearance) -> Option<(String, String)> {
    let used = |scheme| appearance.look(scheme).theme.as_deref() == Some(theme.id.as_str());
    let looks = match (used(ColorScheme::Light), used(ColorScheme::Dark)) {
        (true, true) => "Light and Dark looks",
        (true, false) => "Light look",
        (false, true) => "Dark look",
        (false, false) => return None,
    };
    let (name, id, next) = (&theme.file.name, &theme.id, &appearance.replacement().file.name);
    Some((
        format!("Move “{name}” to the Recycle Bin?"),
        format!(
            "“{name}” ({id}.json) is currently used for your {looks}. {next} will take its place. You can restore the file from the Recycle Bin."
        ),
    ))
}

/// What the browser says after a removal; `replacement` if the theme was in use.
pub fn removal_result(id: &str, result: &Result<(), String>, replacement: Option<&Theme>) -> String {
    match (result, replacement) {
        (Err(why), _) => format!("Couldn't move {id}.json to the Recycle Bin: {why}"),
        (Ok(()), None) => format!("Moved {id}.json to the Recycle Bin."),
        (Ok(()), Some(next)) => format!("Moved {id}.json to the Recycle Bin. Now using {}.", next.file.name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themes::{ThemeFile, built_in, built_ins, guide};
    use ColorScheme::{Dark, Light};

    fn item(file_name: &str, outcome: Outcome) -> ImportItem {
        ImportItem { file_name: file_name.into(), outcome }
    }
    fn added(id: &str, name: &str, appearance: ThemeSlot) -> Outcome {
        Outcome::Added { id: id.into(), name: name.into(), appearance }
    }
    fn existing(id: &str, name: &str) -> Outcome {
        Outcome::Existing { id: id.into(), name: name.into(), appearance: ThemeSlot::Dark }
    }
    fn unlisted(id: &str, name: &str, already_in_folder: bool) -> Outcome {
        Outcome::SavedNotListed { id: id.into(), name: name.into(), already_in_folder }
    }
    fn imported(id: &str, example: usize) -> Theme {
        let file = ThemeFile::decode(guide::examples()[example].as_bytes()).unwrap();
        Theme { id: id.into(), file, built_in: false }
    }

    #[test]
    fn a_refusal_is_told_in_plain_words() {
        let told = |reason: &str, summary: &str| {
            let (got, detail) = describe(reason);
            assert_eq!(got, summary, "{reason}");
            detail
        };
        let refuse = |text: &str| ThemeFile::decode(text.as_bytes()).unwrap_err();
        assert_eq!(
            told(&refuse("{"), "This file isn't valid JSON.").unwrap(),
            "not JSON: Unexpected end of file during JSON parse. around line 1, column 0."
        );
        told(&refuse("[]"), "This file isn't a Pulse theme.");
        told(&refuse("{\"format\": 9}"), "This theme was made for a newer version of Pulse.");
        told(&refuse("{\"format\": 1}"), "This file is missing a required theme setting.");
        told(&refuse("{\"format\": 1, \"x\": 1}"), "This file has a setting Pulse doesn't recognise.");
        told(&refuse("{\"format\": true}"), "A setting in this theme file isn't valid.");
        assert_eq!(told(&refuse(&" ".repeat(70_000)), "This file is too large for a Pulse theme (64 KB max)."), None);
        told("- it's a link; a theme is a regular file", "Only regular theme files can be imported.");
        told("- the file isn't there", "The file couldn't be found.");
        told("- the file can't be read: no", "Pulse couldn't read this file.");
        told("groove.json is Pulse's own Groove, …", "Built-in example files can't be edited directly.");
        told("- something else", "This file isn't a valid Pulse theme.");
        assert_eq!(told(" \n ", "This file isn't a valid Pulse theme."), None);
        assert_eq!(told("Pulse themes must be .json files.", "Pulse themes must be .json files."), None);
    }

    #[test]
    fn an_import_says_what_became_of_each_file() {
        let slot = ThemeSlot::Dark;
        let lines = [
            (added("ember", "Ember", slot), "ember.json: added (Ember)"),
            (added("ember-2", "Ember", slot), "ember.json: added Ember as ember-2.json"),
            (existing("ember", "Ember"), "ember.json: already imported (Ember)"),
            (existing("mine", "Ember"), "ember.json: already imported as Ember (mine.json)"),
            (
                unlisted("ember", "Ember", false),
                "ember.json: saved Ember, but not listed (Pulse shows at most 50 imported themes)",
            ),
            (
                unlisted("mine", "Ember", true),
                "ember.json: already in Themes folder as mine.json, but not listed (Pulse shows at most 50 imported themes)",
            ),
            (
                Outcome::Failed("- the file isn't there".into()),
                "ember.json: The file couldn't be found. (the file isn't there)",
            ),
        ];
        for (outcome, line) in lines {
            assert_eq!(item_line(&item("ember.json", outcome)), line);
        }
        assert_eq!(single_import(&item("a.json", added("a", "A", slot))), None);
        assert_eq!(
            single_import(&item("a.json", unlisted("a", "A", false))).unwrap().0,
            "A was saved as a.json, but Pulse shows at most 50 imported themes"
        );
    }

    #[test]
    fn several_files_get_one_headline_and_one_selection() {
        let bad = || item("bad.json", Outcome::Failed("- the file isn't there".into()));
        let one = item("a.json", added("a", "A", ThemeSlot::Light));
        let two = item("b.json", added("b", "B", ThemeSlot::Dark));
        let old = item("c.json", existing("c", "C"));
        assert_eq!(batch_headline(std::slice::from_ref(&one)), None);
        assert_eq!(failure_title(&[bad()]).unwrap(), "bad.json couldn't be imported");
        let all = [bad(), one.clone(), two, old.clone(), item("d.json", unlisted("d", "D", false)), bad()];
        assert_eq!(
            batch_headline(&all).unwrap(),
            "2 themes added · 1 already imported · 1 saved but over the 50-theme limit · 2 files couldn't be imported"
        );
        assert_eq!(failure_title(&all), batch_headline(&all));
        assert_eq!((preferred(&all, Dark), preferred(&all, Light)), (Some("b"), Some("a")));
        assert_eq!(preferred(&[one.clone(), old], Dark), Some("c"), "one already there that fits comes first");
        assert_eq!(preferred(&[bad(), one], Dark), Some("a"), "else a new one for the other look");
        assert_eq!(preferred(&[bad()], Dark), None);
        assert_eq!(other_look_ids(&all, Dark).collect::<Vec<_>>(), ["a"]);
    }

    #[test]
    fn only_theme_files_on_this_pc_are_opened() {
        let why = |dropped| match refuse_dropped(dropped).map(|i| i.outcome) {
            Some(Outcome::Failed(why)) => why,
            other => panic!("{other:?}"),
        };
        assert!(why("https://example.com/ember.json").contains("web links can't be imported"));
        assert_eq!(why("photo.png"), "Pulse themes must be .json files.");
        assert_eq!(refuse_dropped("Ember.JSON"), None);
    }

    #[test]
    fn the_list_tells_themes_apart() {
        let (first, second, light) = (imported("ember", 0), imported("ember-2", 0), imported("paper-2", 2));
        let mut all = built_ins().to_vec();
        all.extend([first.clone(), second, light.clone()]);
        let ids =
            |other: &[String]| visible_imported(&all, Dark, other).iter().map(|t| t.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&[]), ["ember", "ember-2"]);
        assert_eq!(ids(&["paper-2".into()]), ["ember", "ember-2", "paper-2"]);
        let listed: Vec<&Theme> = all.iter().collect();
        assert_eq!(row_subtitle(&first, &listed, Dark).as_deref(), Some("ember.json"));
        assert_eq!(row_subtitle(&light, &listed, Dark).as_deref(), Some("Light look"));
        assert_eq!(row_subtitle(built_in("groove").unwrap(), &listed, Dark), None);
        assert_eq!(row_label(&first, &listed, true, true, Dark), "Ember, ember.json, imported, in use, reload problem");
        assert_eq!(row_label(&light, &listed, false, false, Dark), "Paper, imported, for Light look");
        assert_eq!((target_look(&light, Dark), target_look(&first, Dark)), (Light, Dark));
        assert_eq!(
            other_look_explanation(&light, Mode::Auto, false),
            "Paper is for Light look only. Click Use for Light Look to save it for whenever Windows uses Light mode (your Mode won't change)."
        );
        assert_eq!(
            other_look_explanation(&light, Mode::Dark, true),
            "Saved for Light look. It will show when you switch Mode to Light or Auto."
        );
    }

    #[test]
    fn folder_problems_have_one_headline() {
        let headline = |n, notice| folder_issues_headline(n, notice);
        assert_eq!(headline(0, false), None);
        assert_eq!(headline(0, true).unwrap(), "Some files in the Themes folder weren't loaded");
        assert_eq!(headline(1, false).unwrap(), "1 file in the Themes folder can't be used");
        assert_eq!(headline(3, true).unwrap(), "3 files in the Themes folder can't be used · folder limit reached");
    }

    #[test]
    fn removing_a_theme_in_use_asks_first() {
        let theme = imported("ember", 0);
        let mut a = Appearance::default();
        assert_eq!(removal_question(&theme, &a), None);
        a.choose(Dark, Some("ember"));
        let (title, text) = removal_question(&theme, &a).unwrap();
        assert_eq!(title, "Move “Ember” to the Recycle Bin?");
        assert_eq!(
            text,
            "“Ember” (ember.json) is currently used for your Dark look. Gloss will take its place. You can restore the file from the Recycle Bin."
        );
        assert_eq!(removal_result("ember", &Ok(()), None), "Moved ember.json to the Recycle Bin.");
        assert_eq!(
            removal_result("ember", &Ok(()), Some(a.replacement())),
            "Moved ember.json to the Recycle Bin. Now using Gloss."
        );
        assert!(removal_result("ember", &Err("locked".into()), None).ends_with("Recycle Bin: locked"));
    }
}
