//! One theme file: read, checked and written exactly as the Mac does (`ThemeStore.decode`, `check` and `file` in
//! Themes.swift). `Checks/ThemeFiles` holds the files and answers both apps are held to.

use super::skin::{Accents, Groove, Ink, Porthole, Skin, SkinColor, SkinShadow, Track};
use super::{ColorScheme, MAX_FILE_BYTES};
use crate::json::Json;
use std::ops::RangeInclusive;

pub const CURRENT_FORMAT: i64 = 1;

/// Which of Settings' two looks a theme belongs in; `Any` draws the same in both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeSlot {
    Light,
    Dark,
    Any,
}

impl ThemeSlot {
    pub fn fits(self, mode: ColorScheme) -> bool {
        match self {
            ThemeSlot::Any => true,
            ThemeSlot::Light => mode == ColorScheme::Light,
            ThemeSlot::Dark => mode == ColorScheme::Dark,
        }
    }

    fn key(self) -> &'static str {
        match self {
            ThemeSlot::Light => "light",
            ThemeSlot::Dark => "dark",
            ThemeSlot::Any => "any",
        }
    }
}

/// A theme as its file holds it: one look, and nothing that refers outside the file.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeFile {
    pub name: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub appearance: ThemeSlot,
    pub look: Skin,
}

impl ThemeFile {
    /// The appearance Pulse's windows take with this theme.
    pub fn scheme(&self) -> ColorScheme {
        match self.appearance {
            ThemeSlot::Light => ColorScheme::Light,
            ThemeSlot::Dark => ColorScheme::Dark,
            ThemeSlot::Any => self.look.ground_scheme(),
        }
    }

    /// A theme file's bytes, or why it can't be used: its format first (a newer one is refused with that alone), then
    /// unknown and missing keys, every value's type and range, and the rings' geometry.
    pub fn decode(data: &[u8]) -> Result<ThemeFile, String> {
        if data.len() > MAX_FILE_BYTES {
            return Err(format!("- a theme file is at most {} KB", MAX_FILE_BYTES / 1024));
        }
        let json = super::reader::read(data).map_err(|e| format!("- not JSON: {e}"))?;
        let Some(members) = json.members() else {
            return Err("- a theme file is one JSON object, { … }".into());
        };
        let current = CURRENT_FORMAT;
        match members.iter().find(|(k, _)| k == "format").map(|(_, v)| v) {
            None => {
                return Err(format!(
                    "- format: missing; a theme file says which format it's written in, \"format\": {current}"
                ));
            }
            Some(Json::Number(n)) if n.fract() == 0.0 || n.is_infinite() => {
                let n = *n as i64;
                if n > current {
                    return Err(format!(
                        "- format {n}: this theme was made for a newer Pulse, which writes format {n}; this Pulse reads format {current}. Update Pulse to use it."
                    ));
                }
                if n < 1 {
                    return Err(format!("- format: {n} isn't a format; this Pulse reads format {current}"));
                }
            }
            Some(_) => return Err(format!("- format: should be a whole number, {current}")),
        }
        let mut lines: Vec<String> = unknown_keys(members)
            .iter()
            .map(|k| format!("- {k}: not a key Pulse knows (a typo, or a newer Pulse's)"))
            .collect();
        match read_file(&json) {
            Ok(file) => {
                // A flat light theme was once allowed on the retired Liquid Glass.
                let flat_light = json.get("liquid").as_bool() == Some(true);
                lines.extend(file.problems(flat_light).iter().map(|p| format!("- {p}")));
                if lines.is_empty() { Ok(file) } else { Err(bounded(&lines)) }
            }
            Err(e) => {
                lines.push(format!("- {e}"));
                Err(bounded(&lines))
            }
        }
    }

    /// The file as Pulse writes it: sorted keys, two spaces, each shadow on one line. The same bytes as the Mac's.
    pub fn write(&self) -> Vec<u8> {
        let mut out = String::new();
        write_json(&mut out, &self.to_json(), 0);
        out.push('\n');
        out.into_bytes()
    }
}

/// At most 20 problems of at most 200 characters each, so a diagnostic stays well under its 8 KB.
fn bounded(lines: &[String]) -> String {
    let short = |line: &String| {
        let parts = graphemes(line);
        if parts.len() > 200 { parts[..199].concat() + "…" } else { line.clone() }
    };
    lines.iter().take(20).map(short).collect::<Vec<_>>().join("\n")
}

/// Text as the characters a person counts, which is how the Mac counts a name's length.
/// shortcut: combining marks, emoji modifiers, joined emoji and flags only, not Unicode's whole table (Hangul typed as
/// separate letters, Indic conjuncts); take a crate's if a theme's name is ever refused for its length alone.
fn graphemes(text: &str) -> Vec<&str> {
    let extends = |c: char| {
        matches!(c, '\u{300}'..='\u{36F}' | '\u{483}'..='\u{489}' | '\u{591}'..='\u{5BD}' | '\u{610}'..='\u{61A}' | '\u{64B}'..='\u{65F}'
            | '\u{93A}'..='\u{93C}' | '\u{93E}'..='\u{94F}' | '\u{E31}' | '\u{E34}'..='\u{E3A}' | '\u{E47}'..='\u{E4E}'
            | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}' | '\u{200C}' | '\u{200D}' | '\u{20D0}'..='\u{20FF}' | '\u{3099}' | '\u{309A}'
            | '\u{FE00}'..='\u{FE0F}' | '\u{FE20}'..='\u{FE2F}' | '\u{1F3FB}'..='\u{1F3FF}' | '\u{E0020}'..='\u{E007F}' | '\u{E0100}'..='\u{E01EF}')
    };
    let flag = |c: char| ('\u{1F1E6}'..='\u{1F1FF}').contains(&c);
    let (mut out, mut start, mut previous, mut flags) = (Vec::new(), 0, None::<char>, 0);
    for (i, c) in text.char_indices() {
        let joined = previous.is_some_and(|p| {
            (extends(c) && !p.is_control())
                || (p == '\r' && c == '\n')
                || (p == '\u{200D}' && c as u32 >= 0x2190)
                || (flag(c) && flags % 2 == 1)
        });
        if !joined && i > start {
            out.push(&text[start..i]);
            start = i;
        }
        flags = if flag(c) { if joined { flags + 1 } else { 1 } } else { 0 };
        previous = Some(c);
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

/// Unicode's Cc and Cf, which is what the Mac's `CharacterSet.controlCharacters` holds.
fn is_control(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{AD}' | '\u{600}'..='\u{605}' | '\u{61C}' | '\u{6DD}' | '\u{70F}' | '\u{890}' | '\u{891}' | '\u{8E2}'
            | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206F}'
            | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}' | '\u{110BD}' | '\u{110CD}' | '\u{13430}'..='\u{1343F}' | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}' | '\u{E0001}' | '\u{E0020}'..='\u{E007F}')
}

// MARK: keys

const ROOT_KEYS: [&str; 14] = [
    "format",
    "name",
    "author",
    "description",
    "appearance",
    "accents",
    "surface",
    "track",
    "ink",
    "stale",
    "glass",
    "gloss",
    "border",
    "groove",
];
/// Glass options older theme files may still hold: read past, never drawn.
const RETIRED_KEYS: [&str; 5] = ["liquid", "halo", "liquidMaterial", "wash", "backdrop"];
const ACCENT_KEYS: [&str; 7] = ["claude", "codex", "grok", "antigravity", "antigravity2", "battery", "breakBar"];
const INK_KEYS: [&str; 3] = ["primary", "secondary", "alert"];
const GROOVE_KEYS: [&str; 41] = [
    "slab",
    "slabTop",
    "slabBottom",
    "grain",
    "raise",
    "drop",
    "outer",
    "inner",
    "hubSingle",
    "hubDouble",
    "floor",
    "face",
    "faceTop",
    "faceBottom",
    "pressLip",
    "pressInner",
    "tubeBleed",
    "tubeInner",
    "wall",
    "dome",
    "bubbleDrop",
    "bubbleInner",
    "logoDrop",
    "logoInner",
    "onFace",
    "type",
    "glyph",
    "barSlot",
    "barFill",
    "barRadius",
    "barFloor",
    "barPress",
    "barLip",
    "fillInner",
    "fillDrop",
    "secondBarGround",
    "porthole",
    "bubble",
    "bubbleInk",
    "discWell",
    "discInk",
];
const TRACK_KEYS: [&str; 3] = ["radius", "channel", "tube"];
const PORTHOLE_KEYS: [&str; 3] = ["radius", "lip", "inner"];

/// The keys an object at `path` may have.
fn known(path: &[&str]) -> &'static [&'static str] {
    match path {
        [] => &ROOT_KEYS,
        ["accents"] => &ACCENT_KEYS,
        ["ink"] => &INK_KEYS,
        ["groove"] => &GROOVE_KEYS,
        ["groove", "outer" | "inner"] => &TRACK_KEYS,
        ["groove", "porthole"] => &PORTHOLE_KEYS,
        _ => &[],
    }
}

/// Every key the format doesn't have, by its path, a key with a dot of its own in quotes.
fn unknown_keys(members: &[(String, Json)]) -> Vec<String> {
    fn walk<'a>(members: &'a [(String, Json)], path: &mut Vec<&'a str>, found: &mut Vec<String>) {
        for (key, value) in members {
            if path.is_empty() && RETIRED_KEYS.contains(&key.as_str()) {
                continue;
            }
            let unknown = !known(path).contains(&key.as_str());
            path.push(key);
            if unknown {
                let quoted = path.iter().map(|k| if k.contains('.') { format!("\"{k}\"") } else { (*k).to_owned() });
                found.push(quoted.collect::<Vec<_>>().join("."));
            }
            if let Some(inner) = value.members() {
                walk(inner, path, found);
            }
            path.pop();
        }
    }
    let mut found = Vec::new();
    walk(members, &mut Vec::new(), &mut found);
    found.sort();
    found
}

// MARK: reading

/// A value and where it is, so a refusal names it: "groove.raise[1]: should be a number".
struct At<'a> {
    value: Option<&'a Json>,
    path: String,
}

type Read<T> = Result<T, String>;

impl<'a> At<'a> {
    fn key(&self, key: &str) -> At<'a> {
        let value = self.value.and_then(|v| v.members()).and_then(|m| m.iter().find(|(k, _)| k == key)).map(|(_, v)| v);
        At { value, path: if self.path.is_empty() { key.to_owned() } else { format!("{}.{key}", self.path) } }
    }

    fn fail<T>(&self, what: &str) -> Read<T> {
        Err(format!("{}: {what}", self.path))
    }

    /// `None` when the key is left out or null.
    fn optional<T>(&self, read: impl Fn(&At<'a>) -> Read<T>) -> Read<Option<T>> {
        if self.value.is_none_or(Json::is_null) { Ok(None) } else { read(self).map(Some) }
    }

    fn present(&self) -> Read<&'a Json> {
        match self.value {
            Some(v) if !v.is_null() => Ok(v),
            _ => self.fail("missing"),
        }
    }

    fn object(&self) -> Read<()> {
        if self.present()?.members().is_some() { Ok(()) } else { self.fail("should be Dictionary<String, Any>") }
    }

    fn string(&self) -> Read<&'a str> {
        self.present()?.as_str().map_or_else(|| self.fail("should be a string"), Ok)
    }

    fn number(&self) -> Read<f64> {
        self.present()?.as_f64().map_or_else(|| self.fail("should be a number"), Ok)
    }

    fn bool(&self) -> Read<bool> {
        self.present()?.as_bool().map_or_else(|| self.fail("should be Bool"), Ok)
    }

    fn colour(&self) -> Read<SkinColor> {
        let text = self.string()?;
        match SkinColor::parse(text) {
            Some(colour) => Ok(colour),
            None => {
                self.fail(&format!("\"{text}\" is not a colour (\"#RRGGBB\", \"#RRGGBBAA\" or \"r,g,b\" from 0 to 1)"))
            }
        }
    }

    fn list(&self) -> Read<Vec<At<'a>>> {
        match self.present()? {
            Json::Array(items) => Ok(items
                .iter()
                .enumerate()
                .map(|(i, v)| At { value: Some(v), path: format!("{}[{i}]", self.path) })
                .collect()),
            _ => self.fail("should be Array<Any>"),
        }
    }

    fn shadow(&self) -> Read<SkinShadow> {
        let parts = self.list()?;
        let part = |i: usize| match parts.get(i) {
            Some(at) => At { value: at.value, path: at.path.clone() },
            None => At { value: None, path: format!("{}[{i}]", self.path) },
        };
        let (x, y, blur) = (part(0).number()?, part(1).number()?, part(2).number()?);
        let text = part(3).string()?;
        let opacity = part(4).number()?;
        if parts.len() > 5 {
            return Err(format!("{}: a shadow is exactly [x, y, blur, colour, opacity]", part(5).path));
        }
        let colour = SkinColor::parse(text);
        if text != "accent" && colour.is_none() {
            return self.fail(&format!("\"{text}\" is not a colour (\"#RRGGBB\", \"#RRGGBBAA\" or \"accent\")"));
        }
        Ok(SkinShadow { x, y, blur, colour, opacity })
    }

    fn shadows(&self) -> Read<Vec<SkinShadow>> {
        self.list()?.iter().map(At::shadow).collect()
    }

    fn track(&self) -> Read<Track> {
        self.object()?;
        Ok(Track {
            radius: self.key("radius").number()?,
            channel: self.key("channel").number()?,
            tube: self.key("tube").number()?,
        })
    }

    fn porthole(&self) -> Read<Porthole> {
        self.object()?;
        Ok(Porthole {
            radius: self.key("radius").number()?,
            lip: self.key("lip").shadow()?,
            inner: self.key("inner").shadows()?,
        })
    }

    fn accents(&self) -> Read<Accents> {
        self.object()?;
        Ok(Accents {
            claude: self.key("claude").colour()?,
            codex: self.key("codex").colour()?,
            grok: self.key("grok").colour()?,
            antigravity: self.key("antigravity").colour()?,
            antigravity2: self.key("antigravity2").colour()?,
            battery: self.key("battery").optional(At::colour)?,
            break_bar: self.key("breakBar").optional(At::colour)?,
        })
    }

    fn ink(&self) -> Read<Ink> {
        self.object()?;
        Ok(Ink {
            primary: self.key("primary").optional(At::colour)?,
            secondary: self.key("secondary").colour()?,
            alert: self.key("alert").optional(At::colour)?,
        })
    }

    /// In the Mac's order, since the first value that can't be read is the one named.
    fn groove(&self) -> Read<Box<Groove>> {
        self.object()?;
        Ok(Box::new(Groove {
            slab: self.key("slab").colour()?,
            slab_top: self.key("slabTop").colour()?,
            slab_bottom: self.key("slabBottom").colour()?,
            grain: self.key("grain").number()?,
            raise: self.key("raise").shadows()?,
            drop: self.key("drop").shadows()?,
            outer: self.key("outer").track()?,
            inner: self.key("inner").track()?,
            hub_single: self.key("hubSingle").number()?,
            hub_double: self.key("hubDouble").number()?,
            floor: self.key("floor").colour()?,
            face: self.key("face").colour()?,
            face_top: self.key("faceTop").colour()?,
            face_bottom: self.key("faceBottom").colour()?,
            press_lip: self.key("pressLip").shadow()?,
            press_inner: self.key("pressInner").shadows()?,
            tube_bleed: self.key("tubeBleed").shadow()?,
            tube_inner: self.key("tubeInner").shadow()?,
            wall: self.key("wall").optional(At::shadow)?,
            dome: self.key("dome").shadows()?,
            bubble_drop: self.key("bubbleDrop").shadow()?,
            bubble_inner: self.key("bubbleInner").shadows()?,
            logo_drop: self.key("logoDrop").shadows()?,
            logo_inner: self.key("logoInner").shadows()?,
            on_face: self.key("onFace").colour()?,
            type_: self.key("type").shadows()?,
            glyph: self.key("glyph").shadows()?,
            bar_slot: self.key("barSlot").number()?,
            bar_fill: self.key("barFill").number()?,
            bar_radius: self.key("barRadius").number()?,
            bar_floor: self.key("barFloor").colour()?,
            bar_press: self.key("barPress").shadows()?,
            bar_lip: self.key("barLip").shadow()?,
            fill_inner: self.key("fillInner").shadows()?,
            fill_drop: self.key("fillDrop").shadow()?,
            second_bar_ground: self.key("secondBarGround").colour()?,
            porthole: self.key("porthole").optional(At::porthole)?,
            bubble: self.key("bubble").optional(At::colour)?,
            bubble_ink: self.key("bubbleInk").optional(At::colour)?,
            disc_well: self.key("discWell").optional(At::colour)?,
            disc_ink: self.key("discInk").optional(At::colour)?,
        }))
    }
}

fn read_file(json: &Json) -> Read<ThemeFile> {
    let root = At { value: Some(json), path: String::new() };
    let owned = |at: &At| at.string().map(str::to_owned);
    Ok(ThemeFile {
        name: owned(&root.key("name"))?,
        author: root.key("author").optional(owned)?,
        description: root.key("description").optional(owned)?,
        appearance: {
            let at = root.key("appearance");
            match at.string()? {
                "light" => ThemeSlot::Light,
                "dark" => ThemeSlot::Dark,
                "any" => ThemeSlot::Any,
                other => return at.fail(&format!("Cannot initialize ThemeSlot from invalid String value {other}")),
            }
        },
        look: Skin {
            accents: root.key("accents").accents()?,
            surface: root.key("surface").colour()?,
            track: root.key("track").colour()?,
            ink: root.key("ink").ink()?,
            stale: root.key("stale").number()?,
            glass: root.key("glass").optional(At::bool)?,
            gloss: root.key("gloss").optional(At::bool)?,
            border: root.key("border").optional(At::colour)?,
            groove: root.key("groove").optional(At::groove)?,
        },
    })
}

// MARK: checks on values

/// A number as the Mac shows it: at most six decimals, a half to the even neighbour, thousands with commas.
fn shown(v: f64) -> String {
    let text = format!("{:.6}", v.abs()); // Rust rounds the exact value, a tie to even
    let (whole, fraction) = text.split_once('.').expect("six decimals");
    let mut out = String::new();
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    let fraction = fraction.trim_end_matches('0');
    if !fraction.is_empty() {
        out.push('.');
        out.push_str(fraction);
    }
    if v.is_sign_negative() { format!("-{out}") } else { out }
}

struct Problems(Vec<String>);

impl Problems {
    fn add(&mut self, bad: bool, text: impl FnOnce() -> String) {
        if bad {
            self.0.push(text());
        }
    }

    fn range(&mut self, path: &str, v: f64, r: RangeInclusive<f64>) {
        self.add(!r.contains(&v), || {
            format!("{path}: {} is outside {} to {}", shown(v), shown(*r.start()), shown(*r.end()))
        });
    }

    fn shadow(&mut self, path: &str, s: &SkinShadow, reach: f64, blur: f64) {
        self.range(&format!("{path} x"), s.x, -reach..=reach);
        self.range(&format!("{path} y"), s.y, -reach..=reach);
        self.range(&format!("{path} blur"), s.blur, 0.0..=blur);
        self.range(&format!("{path} opacity"), s.opacity, 0.0..=1.0);
    }

    fn shadows(&mut self, path: &str, list: &[SkinShadow], max: usize, reach: f64, blur: f64) {
        self.add(list.len() > max, || format!("{path}: at most {max} shadows"));
        for (i, s) in list.iter().enumerate() {
            self.shadow(&format!("{path}[{i}]"), s, reach, blur);
        }
    }

    fn text(&mut self, key: &str, value: Option<&str>, max: usize, lines: bool) {
        let Some(value) = value else { return };
        let count = graphemes(value.trim()).len();
        self.add(count == 0 || count > max, || format!("{key}: 1 to {max} characters"));
        self.add(value.chars().any(|c| is_control(c) && !(lines && c == '\n')), || {
            format!("{key}: no control characters{}", if lines { " (line breaks are fine)" } else { "" })
        });
    }

    fn groove(&mut self, g: &Groove) {
        // Sizes and the rings' geometry, in ring units: 100 is the ring's size, and it draws in a box of 120.
        self.range("groove.grain", g.grain, 0.0..=1.0);
        for (path, t) in [("groove.outer", &g.outer), ("groove.inner", &g.inner)] {
            self.range(&format!("{path}.radius"), t.radius, 1.0..=60.0);
            self.range(&format!("{path}.channel"), t.channel, 0.5..=30.0);
            self.range(&format!("{path}.tube"), t.tube, 0.5..=30.0);
            self.add(t.tube > t.channel, || format!("{path}.tube: wider than its channel ({})", shown(t.channel)));
        }
        let edges = |t: &Track| (t.radius + t.channel / 2.0, t.radius - t.channel / 2.0);
        let ((outer_edge, outer_inside), (inner_edge, inner_inside)) = (edges(&g.outer), edges(&g.inner));
        self.add(outer_edge > 60.0, || {
            format!("groove.outer: reaches {}, past the ring's box (60)", shown(outer_edge))
        });
        self.add(inner_edge > outer_inside, || {
            format!(
                "groove.inner: reaches {}, into the outer channel (from {})",
                shown(inner_edge),
                shown(outer_inside)
            )
        });
        self.range("groove.hubSingle", g.hub_single, 3.0..=60.0);
        self.range("groove.hubDouble", g.hub_double, 3.0..=60.0);
        self.add(g.hub_single > outer_inside, || {
            format!("groove.hubSingle: {} covers the outer channel (from {})", shown(g.hub_single), shown(outer_inside))
        });
        self.add(g.hub_double > inner_inside, || {
            format!("groove.hubDouble: {} covers the inner channel (from {})", shown(g.hub_double), shown(inner_inside))
        });
        if let Some(p) = &g.porthole {
            self.range("groove.porthole.radius", p.radius, 1.0..=58.0);
            self.add(p.radius < outer_edge, || {
                format!("groove.porthole.radius: smaller than the outer channel ({})", shown(outer_edge))
            });
            self.shadow("groove.porthole.lip", &p.lip, 2.0, 2.0);
            self.shadows("groove.porthole.inner", &p.inner, 4, 10.0, 10.0);
        }
        self.range("groove.barSlot", g.bar_slot, 2.0..=20.0);
        self.range("groove.barFill", g.bar_fill, 1.0..=20.0);
        self.range("groove.barRadius", g.bar_radius, 0.0..=10.0);
        self.add(g.bar_fill > g.bar_slot, || "groove.barFill: wider than groove.barSlot".into());
        self.add(g.bar_radius * 2.0 > g.bar_slot, || "groove.barRadius: more than half of groove.barSlot".into());

        // Offsets and blurs that stay near what they shade (cost, and the panel's 12 pt margin).
        self.shadows("groove.raise", &g.raise, 4, 20.0, 24.0);
        self.shadows("groove.drop", &g.drop, 2, 20.0, 24.0);
        for (i, s) in g.drop.iter().enumerate() {
            let reach = s.x.abs().max(s.y.abs()) + s.blur;
            self.add(reach > 12.0, || format!("groove.drop[{i}]: reaches {} pt; the panel leaves 12", shown(reach)));
        }
        self.shadow("groove.pressLip", &g.press_lip, 3.0, 3.0);
        self.shadows("groove.pressInner", &g.press_inner, 4, 20.0, 24.0);
        self.shadow("groove.tubeBleed", &g.tube_bleed, 20.0, 24.0);
        self.shadow("groove.tubeInner", &g.tube_inner, 20.0, 24.0);
        if let Some(wall) = &g.wall {
            self.shadow("groove.wall", wall, 20.0, 24.0);
        }
        self.shadows("groove.dome", &g.dome, 4, 20.0, 24.0);
        self.shadow("groove.bubbleDrop", &g.bubble_drop, 4.0, 4.0);
        self.shadows("groove.bubbleInner", &g.bubble_inner, 4, 20.0, 24.0);
        self.shadows("groove.logoDrop", &g.logo_drop, 4, 8.0, 8.0);
        self.shadows("groove.logoInner", &g.logo_inner, 4, 20.0, 24.0);
        self.shadows("groove.type", &g.type_, 4, 0.5, 0.5); // in ems
        self.shadows("groove.glyph", &g.glyph, 4, 8.0, 8.0);
        self.shadows("groove.barPress", &g.bar_press, 4, 4.0, 4.0);
        self.shadow("groove.barLip", &g.bar_lip, 3.0, 3.0);
        self.shadows("groove.fillInner", &g.fill_inner, 4, 4.0, 4.0);
        self.shadow("groove.fillDrop", &g.fill_drop, 3.0, 3.0);
    }
}

impl ThemeFile {
    fn problems(&self, allows_flat_light: bool) -> Vec<String> {
        let mut out = Problems(Vec::new());
        out.text("name", Some(&self.name), 40, false);
        out.text("author", self.author.as_deref(), 80, false);
        out.text("description", self.description.as_deref(), 300, true);
        let look = &self.look;
        out.add(look.groove.is_none() && !allows_flat_light && self.scheme() == ColorScheme::Light, || {
            "appearance: a flat theme (no groove) is dark only; give it a dark surface, or groove".into()
        });
        for (key, set) in
            [("glass", look.glass.is_some()), ("gloss", look.gloss.is_some()), ("border", look.border.is_some())]
        {
            out.add(set && look.groove.is_some(), || {
                format!("{key}: for a flat theme only; a theme with groove draws its own slab")
            });
        }
        out.range("stale", look.stale, 0.0..=1.0);
        if let Some(g) = &look.groove {
            out.groove(g);
        }
        out.0
    }
}

// MARK: writing

fn object(members: Vec<(&str, Option<Json>)>) -> Json {
    Json::Object(members.into_iter().filter_map(|(k, v)| Some((k.to_owned(), v?))).collect())
}

fn colour(c: &SkinColor) -> Option<Json> {
    Some(c.text.as_str().into())
}

fn shadow(s: &SkinShadow) -> Option<Json> {
    let text = s.colour.as_ref().map_or("accent", |c| &c.text);
    Some(Json::Array(vec![s.x.into(), s.y.into(), s.blur.into(), text.into(), s.opacity.into()]))
}

fn shadows(list: &[SkinShadow]) -> Option<Json> {
    Some(Json::Array(list.iter().filter_map(shadow).collect()))
}

fn track(t: &Track) -> Option<Json> {
    Some(object(vec![
        ("radius", Some(t.radius.into())),
        ("channel", Some(t.channel.into())),
        ("tube", Some(t.tube.into())),
    ]))
}

impl ThemeFile {
    fn to_json(&self) -> Json {
        let look = &self.look;
        let number = |v: f64| Some(Json::Number(v));
        let maybe = |c: &Option<SkinColor>| c.as_ref().and_then(colour);
        let groove = look.groove.as_ref().map(|g| {
            object(vec![
                ("slab", colour(&g.slab)),
                ("slabTop", colour(&g.slab_top)),
                ("slabBottom", colour(&g.slab_bottom)),
                ("grain", number(g.grain)),
                ("raise", shadows(&g.raise)),
                ("drop", shadows(&g.drop)),
                ("outer", track(&g.outer)),
                ("inner", track(&g.inner)),
                ("hubSingle", number(g.hub_single)),
                ("hubDouble", number(g.hub_double)),
                ("floor", colour(&g.floor)),
                ("face", colour(&g.face)),
                ("faceTop", colour(&g.face_top)),
                ("faceBottom", colour(&g.face_bottom)),
                ("pressLip", shadow(&g.press_lip)),
                ("pressInner", shadows(&g.press_inner)),
                ("tubeBleed", shadow(&g.tube_bleed)),
                ("tubeInner", shadow(&g.tube_inner)),
                ("wall", g.wall.as_ref().and_then(shadow)),
                ("dome", shadows(&g.dome)),
                ("bubbleDrop", shadow(&g.bubble_drop)),
                ("bubbleInner", shadows(&g.bubble_inner)),
                ("logoDrop", shadows(&g.logo_drop)),
                ("logoInner", shadows(&g.logo_inner)),
                ("onFace", colour(&g.on_face)),
                ("type", shadows(&g.type_)),
                ("glyph", shadows(&g.glyph)),
                ("barSlot", number(g.bar_slot)),
                ("barFill", number(g.bar_fill)),
                ("barRadius", number(g.bar_radius)),
                ("barFloor", colour(&g.bar_floor)),
                ("barPress", shadows(&g.bar_press)),
                ("barLip", shadow(&g.bar_lip)),
                ("fillInner", shadows(&g.fill_inner)),
                ("fillDrop", shadow(&g.fill_drop)),
                ("secondBarGround", colour(&g.second_bar_ground)),
                (
                    "porthole",
                    g.porthole.as_ref().map(|p| {
                        object(vec![
                            ("radius", number(p.radius)),
                            ("lip", shadow(&p.lip)),
                            ("inner", shadows(&p.inner)),
                        ])
                    }),
                ),
                ("bubble", maybe(&g.bubble)),
                ("bubbleInk", maybe(&g.bubble_ink)),
                ("discWell", maybe(&g.disc_well)),
                ("discInk", maybe(&g.disc_ink)),
            ])
        });
        object(vec![
            ("format", number(CURRENT_FORMAT as f64)),
            ("name", Some(self.name.as_str().into())),
            ("author", self.author.as_deref().map(Json::from)),
            ("description", self.description.as_deref().map(Json::from)),
            ("appearance", Some(self.appearance.key().into())),
            (
                "accents",
                Some(object(vec![
                    ("claude", colour(&look.accents.claude)),
                    ("codex", colour(&look.accents.codex)),
                    ("grok", colour(&look.accents.grok)),
                    ("antigravity", colour(&look.accents.antigravity)),
                    ("antigravity2", colour(&look.accents.antigravity2)),
                    ("battery", maybe(&look.accents.battery)),
                    ("breakBar", maybe(&look.accents.break_bar)),
                ])),
            ),
            ("surface", colour(&look.surface)),
            ("track", colour(&look.track)),
            (
                "ink",
                Some(object(vec![
                    ("primary", maybe(&look.ink.primary)),
                    ("secondary", colour(&look.ink.secondary)),
                    ("alert", maybe(&look.ink.alert)),
                ])),
            ),
            ("stale", number(look.stale)),
            ("glass", look.glass.map(Json::Bool)),
            ("gloss", look.gloss.map(Json::Bool)),
            ("border", maybe(&look.border)),
            ("groove", groove),
        ])
    }
}

/// `Json::to_pretty` but for the Mac's " : ", its small numbers (1e-07), and a list of plain values on one line.
fn write_json(out: &mut String, value: &Json, indent: usize) {
    let pad = |out: &mut String, n: usize| out.push_str(&"  ".repeat(n));
    match value {
        Json::Object(members) => {
            let mut sorted: Vec<_> = members.iter().collect();
            sorted.sort_by(|a, b| a.0.cmp(&b.0));
            out.push('{');
            for (i, (key, value)) in sorted.into_iter().enumerate() {
                out.push_str(if i == 0 { "\n" } else { ",\n" });
                pad(out, indent + 1);
                out.push_str(&format!("\"{key}\" : "));
                write_json(out, value, indent + 1);
            }
            out.push('\n');
            pad(out, indent);
            out.push('}');
        }
        Json::Array(items) => {
            let nested = items.iter().any(|v| matches!(v, Json::Array(_) | Json::Object(_)));
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                out.push_str(match (nested, i) {
                    (true, 0) => "\n",
                    (true, _) => ",\n",
                    (false, 0) => "",
                    (false, _) => ", ",
                });
                if nested {
                    pad(out, indent + 1);
                }
                write_json(out, item, indent + 1);
            }
            if nested {
                out.push('\n');
                pad(out, indent);
            }
            out.push(']');
        }
        Json::Number(n) if *n != 0.0 && n.abs() < 1e-4 => {
            let text = format!("{n:e}");
            let (digits, power) = text.split_once("e-").expect("a small number");
            out.push_str(&format!("{digits}e-{power:0>2}"));
        }
        plain => out.push_str(&plain.to_pretty()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themes::{BUILT_IN_FILES, PAPER, built_ins};

    /// `path` is dot-separated; numbers index lists. `None` removes the key.
    fn put(at: &mut Json, path: &[&str], value: Option<&Json>) {
        let (key, rest) = path.split_first().expect("a path");
        match at {
            Json::Array(items) => {
                let item = &mut items[key.parse::<usize>().expect("an index")];
                if rest.is_empty() { *item = value.unwrap().clone() } else { put(item, rest, value) }
            }
            Json::Object(members) if rest.is_empty() => {
                members.retain(|(k, _)| k != key);
                members.extend(value.map(|v| ((*key).to_owned(), v.clone())));
            }
            Json::Object(members) => {
                let member = members.iter_mut().find(|(k, _)| k == key);
                put(&mut member.unwrap_or_else(|| panic!("no {key}")).1, rest, value);
            }
            _ => panic!("{key} is in nothing"),
        }
    }

    /// Every file in Checks/ThemeFiles gets the answer the Mac's own check recorded there.
    #[test]
    fn every_shared_file_gets_the_macs_answer() {
        let cases = Json::parse(include_str!("../../../../Checks/ThemeFiles/cases.json")).unwrap();
        let answers = Json::parse(include_str!("../../../../Checks/ThemeFiles/answers.json")).unwrap();
        let mut wrong = Vec::new();
        for case in cases.items() {
            let name = case.get("name").as_str().unwrap();
            let data = match case.get("base").as_str() {
                None => match (case.get("text").as_str(), case.get("hex").as_str(), case.get("deep").as_f64()) {
                    (Some(text), None, None) => text.as_bytes().to_vec(),
                    (None, Some(hex), None) => {
                        hex.split(' ').map(|byte| u8::from_str_radix(byte, 16).unwrap()).collect()
                    }
                    (None, None, Some(n)) => ("[".repeat(n as usize) + &"]".repeat(n as usize)).into_bytes(),
                    _ => panic!("{name} says one of base, text, hex and deep"),
                },
                Some(base) => {
                    let file = BUILT_IN_FILES.iter().find(|(id, _)| *id == base).map_or(PAPER, |(_, file)| file);
                    let mut json = Json::parse_bytes(file).unwrap();
                    for path in case.get("remove").items() {
                        put(&mut json, &path.as_str().unwrap().split('.').collect::<Vec<_>>(), None);
                    }
                    for (path, value) in case.get("set").members().unwrap_or_default() {
                        put(&mut json, &path.split('.').collect::<Vec<_>>(), Some(value));
                    }
                    json.to_pretty().into_bytes()
                }
            };
            let answer = answers.get(name);
            let (got, want) = match ThemeFile::decode(&data) {
                Err(reason) => (
                    format!("refused: {reason}"),
                    format!("refused: {}", answer.get("refused").as_str().unwrap_or("no")),
                ),
                Ok(file) => {
                    let written = file.write();
                    let hash = written
                        .iter()
                        .fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3));
                    let scheme = if file.scheme() == ColorScheme::Light { "light" } else { "dark" };
                    (
                        format!("{scheme} {hash:x}"),
                        format!(
                            "{} {}",
                            answer.get("scheme").as_str().unwrap_or("refused"),
                            answer.get("written").as_str().unwrap_or("")
                        ),
                    )
                }
            };
            if got != want {
                wrong.push(format!("{name}\n   here: {got}\n    Mac: {want}"));
            }
        }
        assert!(cases.items().len() > 300 && answers.members().unwrap().len() == cases.items().len());
        assert!(wrong.is_empty(), "{} of {} differ:\n{}", wrong.len(), cases.items().len(), wrong.join("\n"));
    }

    #[test]
    fn built_ins_round_trip_to_their_own_bytes() {
        assert_eq!(built_ins().len(), 16);
        for (theme, (id, data)) in built_ins().iter().zip(BUILT_IN_FILES) {
            assert_eq!(theme.id, *id);
            assert_eq!(
                String::from_utf8(theme.file.write()).unwrap(),
                String::from_utf8(data.to_vec()).unwrap(),
                "{id}"
            );
        }
    }

    /// The whole collection in the repository's themes/, and the built-in picks are the same files there.
    #[test]
    fn the_collection_is_accepted() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes");
        let mut count = 0;
        for path in std::fs::read_dir(folder).unwrap().flatten().map(|e| e.path()) {
            if path.extension().is_some_and(|e| e == "json") {
                let data = std::fs::read(&path).unwrap();
                let file = ThemeFile::decode(&data).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                assert!(file.write() == data, "{} is written as Pulse writes theme files", path.display());
                let id = path.file_stem().unwrap().to_str().unwrap();
                if let Some((_, built_in)) = BUILT_IN_FILES.iter().find(|(b, _)| *b == id) {
                    assert!(*built_in == data, "{id}");
                }
                count += 1;
            }
        }
        assert!(count >= 20, "{count}");
    }

    #[test]
    fn characters_are_counted_as_people_do() {
        for (text, count) in [("abc", 3), ("e\u{301}a", 2), ("🇺🇸🇨🇦", 2), ("👍🏽!", 2), ("👩‍👧x", 2), ("\r\n", 1), ("", 0)]
        {
            assert_eq!(graphemes(text).len(), count, "{text:?}");
        }
    }
}
