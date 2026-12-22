//! The Codex pet: a chat and voice front for the Codex CLI's own app-server. Ported from the Mac app
//! (`CodexChat.swift`, `PetApprovals.swift`, `VoiceBridge.swift`, `CodexPetSprite.swift`, `HotKey.swift`).

pub mod approvals;
mod child;
pub mod gesture;
pub mod host;
pub mod install;
pub mod links;
pub mod markdown;
mod paths;
pub mod session;
mod sha256;
pub mod talk;
mod voice;

use crate::json::Json;

/// JSON on one line, as the app-server's pipes and Pulse's quoted text need it. Strings escape their line breaks, so
/// every line break `to_pretty` writes is layout.
pub fn wire(value: &Json) -> String {
    value.to_pretty().lines().map(str::trim_start).collect()
}

/// `text` as one JSON string: a quote or a line break in someone's words can't end their quotation.
pub fn quoted(text: &str) -> String {
    wire(&text.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::obj;

    #[test]
    fn wire_is_one_line_and_loses_nothing() {
        let value = obj([
            ("text", "  two\n  lines\r\n\u{2028}\ttab".into()),
            ("list", Json::Array(vec![1.0.into(), obj([("a", Json::Null)]), Json::Array(vec![])])),
        ]);
        let line = wire(&value);
        assert!(!line.contains('\n') && !line.contains('\r'), "{line}");
        let back = Json::parse(&line).unwrap();
        assert_eq!(back.get("text"), value.get("text"));
        assert_eq!(back.get("list"), value.get("list"));
    }

    #[test]
    fn quoted_text_stays_inside_its_quotes() {
        assert_eq!(quoted("say \"done\"\nthen a/b"), r#""say \"done\"\nthen a/b""#);
    }
}
