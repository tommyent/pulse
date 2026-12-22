//! The guide in the Themes folder, `AGENTS.md`: the Mac's own text (`own/guide.md`, which the Mac's `checkSharedFiles`
//! writes and holds to `ThemeGuide.swift`) with what differs on Windows put in its place.

use std::path::Path;
use std::sync::LazyLock;

const MAC: &str = include_str!("own/guide.md");

/// What the Mac's guide says, and what it is here. Each is in the Mac's text exactly once, which the test holds.
const DIFFERENT: [(&str, &str); 9] = [
    ("or move it to another Mac,", "or move it to another PC,"),
    ("Auto follows the Mac's appearance as it changes", "Auto follows Windows' app mode as it changes"),
    ("**More › Move to\nTrash…**", "**More › Move to\nRecycle Bin…**"),
    ("(an extended attribute)", "(an alternate data stream)"),
    ("twice SwiftUI's radius", "twice its standard deviation"),
    (
        "need a Pulse newer than 0.6.0; Pulse 0.6.0 refuses",
        "need a Pulse for Mac newer than 0.6.0; Pulse for Mac 0.6.0 refuses",
    ),
    ("on untinted dark Liquid Glass", "on untinted dark glass"),
    ("flat on glass, as `ember-glass.json`", "on dark glass, as `ember-glass.json`"),
    (
        "Increase Contrast (System Settings › Accessibility › Display) makes Pulse\ndraw ink black or white, drop the wall's shadow, and use Pulse's full\ncolours on a dark floor; a theme needs nothing for it.\n\n",
        "",
    ),
];

pub fn text() -> &'static str {
    static TEXT: LazyLock<String> =
        LazyLock::new(|| DIFFERENT.iter().fold(MAC.to_owned(), |text, (mac, here)| text.replace(mac, here)));
    &TEXT
}

/// Copy Agent Prompt: one line that sends a coding agent to the guide, in the folder its theme goes in. Without a name,
/// the agent picks one.
pub fn agent_prompt(folder: &Path, name: &str) -> String {
    let name = name.trim();
    let called = if name.is_empty() { String::new() } else { format!(" called {name}") };
    let guide = folder.join(super::folder::GUIDE_NAME);
    format!("Read \"{}\" and make a Pulse theme{called}; save it as JSON in that folder.", guide.display())
}

/// The worked examples, in order: Ember (dark), Ember Glass (either mode), Paper (light).
#[cfg(test)]
pub(crate) fn examples() -> Vec<String> {
    let blocks = text().split("```json\n").skip(1);
    blocks.map(|rest| rest.split_once("\n```").expect("a closed example").0.to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themes::{BUILT_IN_FILES, PAPER, ThemeFile, ThemeSlot};

    #[test]
    fn it_is_the_macs_guide_in_windows_words() {
        for (mac, _) in DIFFERENT {
            assert_eq!(MAC.matches(mac).count(), 1, "{mac:?}");
        }
        for word in ["Mac's", "another Mac", "macOS", "Trash", "Finder", "System Settings", "SwiftUI"] {
            assert!(!text().contains(word), "{word}");
        }
        for (id, _) in BUILT_IN_FILES {
            assert!(text().contains(&format!("`{id}.json`")), "{id}");
        }
    }

    #[test]
    fn its_examples_are_themes_pulse_accepts() {
        let files: Vec<ThemeFile> = examples().iter().map(|e| ThemeFile::decode(e.as_bytes()).unwrap()).collect();
        let got: Vec<_> = files.iter().map(|f| (f.name.as_str(), f.appearance)).collect();
        assert_eq!(got, [("Ember", ThemeSlot::Dark), ("Ember Glass", ThemeSlot::Any), ("Paper", ThemeSlot::Light)]);
        assert_eq!(files[2], ThemeFile::decode(PAPER).unwrap());
    }

    #[test]
    fn the_prompt_names_the_guide_and_the_theme() {
        let folder = Path::new("Some One").join("Themes");
        let guide = folder.join("AGENTS.md").display().to_string();
        let start = format!("Read \"{guide}\" and make a Pulse theme");
        assert_eq!(
            agent_prompt(&folder, "  Ember Two "),
            format!("{start} called Ember Two; save it as JSON in that folder.")
        );
        assert_eq!(agent_prompt(&folder, " \n"), format!("{start}; save it as JSON in that folder."));
    }
}
