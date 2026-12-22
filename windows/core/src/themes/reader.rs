//! Reads a theme file's JSON as the Mac does, whose reader is Apple's `JSONSerialization`: a comma after the last member
//! is let through, the first of two members with one name counts, and what's wrong is told in the same words and at the
//! same place. The shared cases ("text: …") hold it to what Apple's reader answered; the rest of Pulse reads with `Json`.

use crate::json::Json;
use std::borrow::Cow;

const MAX_DEPTH: usize = 513;

pub fn read(data: &[u8]) -> Result<Json, String> {
    let text = to_utf8(data);
    if text.is_empty() {
        return Err("Unable to parse empty data.".into());
    }
    let mut reader = Reader { s: &text, i: 0, depth: 0 };
    reader.document().map_err(|(what, at)| {
        // A line ends with \n, \r or \r\n; the column counts bytes from 0.
        let (mut line, mut start) = (1, 0);
        for i in 0..at {
            if text[i] == b'\n' || text[i] == b'\r' && text.get(i + 1) != Some(&b'\n') {
                (line, start) = (line + 1, i + 1);
            }
        }
        format!("{what} around line {line}, column {}.", at - start)
    })
}

/// UTF-16, which some Windows editors write, as UTF-8; a byte order mark is no part of the text.
fn to_utf8(data: &[u8]) -> Cow<'_, [u8]> {
    let wide = |data: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = data.as_chunks::<2>().0.iter().map(|b| unit(*b)).collect();
        Cow::Owned(String::from_utf16_lossy(&units).into_bytes())
    };
    match data {
        [0xEF, 0xBB, 0xBF, rest @ ..] => Cow::Borrowed(rest),
        [0xFF, 0xFE, rest @ ..] if !rest.is_empty() => wide(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] if !rest.is_empty() => wide(rest, u16::from_be_bytes),
        [first, 0, ..] if *first != 0 => wide(data, u16::from_le_bytes),
        [0, second, ..] if *second != 0 => wide(data, u16::from_be_bytes),
        _ => Cow::Borrowed(data),
    }
}

/// What's wrong, and the byte it's at.
type Problem = (Cow<'static, str>, usize);

const CUT: &str = "Unexpected end of file during JSON parse.";

struct Reader<'a> {
    s: &'a [u8],
    i: usize,
    depth: usize,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn fail<T>(&self, what: &'static str, at: usize) -> Result<T, Problem> {
        Err((what.into(), at.min(self.s.len())))
    }

    /// A number's problem is told at the last byte when the file ends there.
    fn fail_number<T>(&self, what: &'static str) -> Result<T, Problem> {
        self.fail(what, self.i.min(self.s.len() - 1))
    }

    fn skip_space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    /// The next byte that isn't space.
    fn next(&mut self) -> Result<u8, Problem> {
        self.skip_space();
        self.peek().map_or_else(|| self.fail("Unexpected end of file", self.i), Ok)
    }

    /// Past a bracket, comma or colon, to the next byte that isn't space.
    fn step(&mut self) -> Result<u8, Problem> {
        self.i += 1;
        if self.i == self.s.len() { self.fail(CUT, self.i - 1) } else { self.next() }
    }

    fn document(&mut self) -> Result<Json, Problem> {
        self.skip_space();
        match self.peek() {
            None => return self.fail("JSON text did not have any content", self.i),
            Some(b'{' | b'[') => {}
            Some(_) => {
                return self.fail(
                    "JSON text did not start with array or object and option to allow fragments not set.",
                    self.i,
                );
            }
        }
        let value = self.value()?;
        self.skip_space();
        if self.peek().is_some() { self.fail("Garbage at end", self.i) } else { Ok(value) }
    }

    fn value(&mut self) -> Result<Json, Problem> {
        match self.s[self.i] {
            open @ (b'{' | b'[') => {
                if self.depth == MAX_DEPTH {
                    return self.fail("Too many nested arrays or dictionaries", self.i);
                }
                self.depth += 1;
                let value = if open == b'{' { self.object() } else { self.array() };
                self.depth -= 1;
                value
            }
            b'"' => self.string().map(Json::String),
            b't' => self.word("true", Json::Bool(true)),
            b'f' => self.word("false", Json::Bool(false)),
            b'n' => self.word("null", Json::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => self.fail("Invalid value", self.i),
        }
    }

    fn object(&mut self) -> Result<Json, Problem> {
        let mut members: Vec<(String, Json)> = Vec::new();
        let mut next = self.step()?;
        while next != b'}' {
            if next != b'"' {
                return self.fail("No string key for value in object", self.i);
            }
            let key = self.string()?;
            if self.next()? != b':' {
                return self.fail("No value for key in object", self.i);
            }
            self.step()?;
            let value = self.value()?;
            if !members.iter().any(|(k, _)| *k == key) {
                members.push((key, value));
            }
            next = match self.next()? {
                b',' => self.step()?,
                b'}' => b'}',
                _ => return self.fail("Badly formed object", self.i),
            };
        }
        self.i += 1;
        Ok(Json::Object(members))
    }

    fn array(&mut self) -> Result<Json, Problem> {
        let mut items = Vec::new();
        let mut next = self.step()?;
        while next != b']' {
            items.push(self.value()?);
            next = match self.next()? {
                b',' => self.step()?,
                b']' => b']',
                _ => return self.fail("Badly formed array", self.i),
            };
        }
        self.i += 1;
        Ok(Json::Array(items))
    }

    fn word(&mut self, word: &'static str, value: Json) -> Result<Json, Problem> {
        let rest = &self.s[self.i..];
        if rest.len() < word.len() {
            return self.fail(CUT, self.i);
        }
        if !rest.starts_with(word.as_bytes()) {
            return Err((format!("Something looked like a '{word}' but wasn't").into(), self.i));
        }
        self.i += word.len();
        Ok(value)
    }

    fn digits(&mut self) -> bool {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        self.i > start
    }

    fn number(&mut self) -> Result<Json, Problem> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        let zero = self.peek() == Some(b'0');
        if zero {
            self.i += 1;
            if self.peek().is_some_and(|c| c.is_ascii_digit()) {
                return self.fail("Number with leading zero", self.i);
            }
        } else if !self.digits() {
            return self.fail_number("Number with minus sign but no digits");
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            if !self.digits() {
                return self.fail_number("Number with decimal point but no additional digits");
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.i += 1;
            let signed = matches!(self.peek(), Some(b'+' | b'-'));
            if signed {
                self.i += 1;
            } else if self.peek().is_none() {
                return self.fail_number("Number with exponent followed by EoF");
            }
            if !self.digits() {
                return self.fail_number(if signed {
                    "Number with '+' or '-' but no additional digits"
                } else {
                    "Number with 'e' but no additional digits"
                });
            }
        }
        let text = std::str::from_utf8(&self.s[start..self.i]).expect("digits");
        match text.parse::<f64>() {
            // Too big below zero is let through, as minus infinity.
            Ok(n) if n < f64::INFINITY => Ok(Json::Number(n)),
            _ => self.fail("Number wound up as NaN", start),
        }
    }

    /// Finds the closing quote first, then reads what's between: an open string is told before a bad escape in it.
    fn string(&mut self) -> Result<String, Problem> {
        let open = self.i;
        let mut end = open + 1;
        loop {
            match self.s.get(end) {
                None => return self.fail("Unterminated string", open),
                Some(b'"') => break,
                Some(b'\\') => end += 2,
                Some(..0x20) => return self.fail("Unescaped control character", end),
                Some(_) => end += 1,
            }
        }
        let mut out = Vec::with_capacity(end - open);
        let mut i = open + 1;
        while i < end {
            if self.s[i] != b'\\' {
                out.push(self.s[i]);
                i += 1;
                continue;
            }
            let plain = match self.s[i + 1] {
                c @ (b'"' | b'\\' | b'/') => c,
                b'b' => 8,
                b'f' => 12,
                b'n' => b'\n',
                b'r' => b'\r',
                b't' => b'\t',
                b'u' => {
                    let (c, next) = self.unicode(i)?;
                    out.extend(c.encode_utf8(&mut [0; 4]).as_bytes());
                    i = next;
                    continue;
                }
                _ => return self.fail("Invalid escape sequence", i),
            };
            out.push(plain);
            i += 2;
        }
        self.i = end + 1;
        String::from_utf8(out).or_else(|_| self.fail("Unable to convert data to string", open))
    }

    /// The character of a `\u` escape at `at`, a surrogate pair's both halves, and where the text goes on.
    fn unicode(&self, at: usize) -> Result<(char, usize), Problem> {
        let hex = |at: usize| {
            let mut unit = 0;
            for i in at + 2..at + 6 {
                match self.s.get(i).and_then(|c| (*c as char).to_digit(16)) {
                    Some(digit) => unit = unit * 16 + digit,
                    None => return self.fail("Invalid hex digit in unicode escape sequence", i),
                }
            }
            Ok(unit)
        };
        let high = hex(at)?;
        match high {
            0xDC00..=0xDFFF => {
                self.fail("Unable to convert hex escape sequence (no high character) to UTF8-encoded character.", at)
            }
            0xD800..=0xDBFF => {
                if !self.s[at + 6..].starts_with(b"\\u") {
                    return self.fail(
                        "Unexpected end of file during string parse (expected low-surrogate code point but did not find one).",
                        at,
                    );
                }
                match hex(at + 6)? {
                    low @ 0xDC00..=0xDFFF => {
                        let c = 0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00);
                        Ok((char::from_u32(c).expect("a pair is a character"), at + 12))
                    }
                    _ => self.fail("Invalid surrogate pair in unicode escape sequence", at),
                }
            }
            _ => Ok((char::from_u32(high).expect("not a surrogate"), at + 6)),
        }
    }
}
