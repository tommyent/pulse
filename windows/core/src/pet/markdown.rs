//! The inline Markdown of a reply: bold, italics, code and links. Everything else, lists included, stays as written.

use super::talk::fence_parts;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: Option<String>,
}

pub fn spans(text: &str) -> Vec<Span> {
    let mut out = Vec::new();
    for (i, (part, code)) in fence_parts(text).into_iter().enumerate() {
        if i > 0 {
            push("\n".into(), &Span::default(), &mut out); // the parts come without the line break at a fence
        }
        if code {
            out.push(Span { text: part, code, ..Span::default() });
        } else {
            inline(&part, &Span::default(), &mut out);
        }
    }
    out
}

/// Reads `text` in `style`, whose own text is empty.
fn inline(text: &str, style: &Span, out: &mut Vec<Span>) {
    let mut plain = String::new();
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        if let Some((length, inner, inside)) = marked(rest, text[..at].chars().next_back(), style) {
            push(std::mem::take(&mut plain), style, out);
            match inner {
                Inner::Raw(raw) => push(raw.to_owned(), &inside, out),
                Inner::Marked(inner) => inline(inner, &inside, out),
            }
            at += length;
            continue;
        }
        // A run of marks that opens nothing is text as a whole, so its second half can't open something either.
        let run = if matches!(c, '`' | '*' | '_') { rest.len() - rest.trim_start_matches(c).len() } else { 0 };
        if run > 0 {
            plain.push_str(&rest[..run]);
            at += run;
        } else if c == '\\'
            && let Some(escaped) = rest[1..].chars().next().filter(char::is_ascii_punctuation)
        {
            plain.push(escaped);
            at += 1 + escaped.len_utf8();
        } else {
            plain.push(c);
            at += c.len_utf8();
        }
    }
    push(plain, style, out);
}

fn push(text: String, style: &Span, out: &mut Vec<Span>) {
    if !text.is_empty() {
        out.push(Span { text, ..style.clone() });
    }
}

enum Inner<'a> {
    Raw(&'a str),
    Marked(&'a str),
}

/// What `rest` opens at its start: its length, what is inside, and the style of that.
fn marked<'a>(rest: &'a str, before: Option<char>, style: &Span) -> Option<(usize, Inner<'a>, Span)> {
    let first = rest.chars().next()?;
    let run = rest.len() - rest.trim_start_matches(first).len();
    match first {
        '`' => {
            let inside = &rest[run..];
            let end = closing(inside, '`', run, |_, _| true)?;
            let mut code = &inside[..end];
            // One space at each end lets code start with a backtick.
            if code.starts_with(' ') && code.ends_with(' ') && !code.trim().is_empty() {
                code = &code[1..code.len() - 1];
            }
            Some((run * 2 + end, Inner::Raw(code), Span { code: true, ..style.clone() }))
        }
        '*' | '_' if run <= 3 => {
            let inside = &rest[run..];
            if inside.starts_with(char::is_whitespace) || (first == '_' && before.is_some_and(char::is_alphanumeric)) {
                return None;
            }
            let end = closing(inside, first, run, |before, after| {
                !before.is_some_and(char::is_whitespace) && (first == '*' || !after.is_some_and(char::is_alphanumeric))
            })?;
            let style = Span { bold: style.bold || run >= 2, italic: style.italic || run != 2, ..style.clone() };
            Some((run * 2 + end, Inner::Marked(&inside[..end]), style))
        }
        '[' if style.link.is_none() => {
            let label = &rest[1..balanced(rest, '[', ']')?];
            let after = &rest[label.len() + 2..];
            if !after.starts_with('(') {
                return None;
            }
            let end = balanced(after, '(', ')')?;
            let inside = after[1..end].trim();
            let link = match inside.strip_prefix('<') {
                Some(bracketed) => bracketed.split('>').next()?,
                None => inside.split_whitespace().next()?, // a title may follow
            };
            let style = Span { link: Some(link.to_owned()), ..style.clone() };
            Some((label.len() + 2 + end + 1, Inner::Marked(label), style))
        }
        '<' => {
            let link = &rest[1..rest.find('>')?];
            let whole = ["http://", "https://", "mailto:"].iter().any(|s| link.starts_with(s));
            (whole && !link.contains(char::is_whitespace))
                .then(|| (link.len() + 2, Inner::Raw(link), Span { link: Some(link.to_owned()), ..style.clone() }))
        }
        _ => None,
    }
}

/// Where a run of exactly `length` marks closes what comes before it in `text`. `may` gets the characters beside it.
fn closing(text: &str, mark: char, length: usize, may: impl Fn(Option<char>, Option<char>) -> bool) -> Option<usize> {
    let mut at = 0;
    while let Some(found) = text[at..].find(mark) {
        let start = at + found;
        let end = start + (text[start..].len() - text[start..].trim_start_matches(mark).len());
        let (before, after) = (text[..start].chars().next_back(), text[end..].chars().next());
        if start > 0 && end - start == length && (mark == '`' || before != Some('\\')) && may(before, after) {
            return Some(start);
        }
        at = end;
    }
    None
}

/// Where the bracket that `text` starts with closes.
fn balanced(text: &str, open: char, close: char) -> Option<usize> {
    let mut depth = 0;
    let mut escaped = false;
    for (i, c) in text.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' && close == ']' {
            escaped = true; // a target may be a Windows path
        } else if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each span as its marks and its text: `b` bold, `i` italic, `c` code, `>target` a link.
    fn read(text: &str) -> Vec<String> {
        let show = |s: Span| {
            let marks = [(s.bold, "b"), (s.italic, "i"), (s.code, "c")];
            let marks: String = marks.iter().filter(|(on, _)| *on).map(|(_, m)| *m).collect();
            format!("{marks}|{}{}", s.text, s.link.map(|l| format!(">{l}")).unwrap_or_default())
        };
        spans(text).into_iter().map(show).collect()
    }

    #[test]
    fn marks_become_styles() {
        assert_eq!(read("a **b** *c* _d_ `e*f*` g"), ["|a ", "b|b", "| ", "i|c", "| ", "i|d", "| ", "c|e*f*", "| g"]);
        assert_eq!(read("***x*** **a *b* c**"), ["bi|x", "| ", "b|a ", "bi|b", "b| c"]);
        assert_eq!(read("[the **file**](notes/a.md)"), ["|the >notes/a.md", "b|file>notes/a.md"]);
        assert_eq!(read("<https://a.b/c> ``a`b``"), ["|https://a.b/c>https://a.b/c", "| ", "c|a`b"]);
        assert_eq!(read(r"[x](C:\a\b(1).txt 'title')"), [r"|x>C:\a\b(1).txt"]);
        assert_eq!(read("[x](<C:/my notes.md>)"), ["|x>C:/my notes.md"]);
    }

    #[test]
    fn everything_else_stays_as_written() {
        for text in [
            "snake_case_name",
            "2 * 3 * 4",
            "- one\n- two\n1. three",
            "a ** b",
            "[x] done",
            "5 < 6 > 4",
            "`a",
            "**",
            "é*",
        ] {
            assert_eq!(read(text), [format!("|{text}")], "{text}");
        }
        assert_eq!(read(r"\*a\* C:\Users"), [r"|*a* C:\Users"]);
        assert_eq!(read("a\n```\n*b*\n```\nc"), ["|a", "|\n", "c|*b*", "|\n", "|c"]);
        assert_eq!(read(r"`C:\a\` b"), [r"c|C:\a\", "| b"]);
        assert!(read("").is_empty());
    }
}
