//! Picking the break's idea, from Pulse's list or the person's own.

use super::scene::Rng;
use crate::json::Json;
use std::sync::OnceLock;

/// What to do, its name and its level (0 easy, 1 middle, 2 wild). The person's own have no name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BreakIdea {
    pub name: String,
    pub text: String,
    pub level: u8,
}

impl BreakIdea {
    pub fn own(text: impl Into<String>) -> BreakIdea {
        BreakIdea { text: text.into(), ..BreakIdea::default() }
    }

    /// Timed ideas from the list last at most 30 seconds, and never longer than the break.
    pub fn fitting(&self, length: f64) -> BreakIdea {
        let seconds = (length.clamp(1.0, 30.0) as u32).to_string();
        let fit = |s: &str| s.replace("{seconds}", &seconds);
        BreakIdea { name: fit(&self.name), text: fit(&self.text), level: self.level }
    }
}

/// The ideas that ship with Pulse: the Mac app's own file.
pub fn all() -> &'static [BreakIdea] {
    static ALL: OnceLock<Vec<BreakIdea>> = OnceLock::new();
    ALL.get_or_init(|| parse(include_str!("../../../../Sources/Pulse/Resources/break-ideas.json")))
}

/// `{"easy": [[name, what to do], …], "middle": […], "wild": […]}`; nothing when it doesn't read.
pub fn parse(text: &str) -> Vec<BreakIdea> {
    let Ok(json) = Json::parse(text) else { return Vec::new() };
    let mut ideas = Vec::new();
    for (level, key) in ["easy", "middle", "wild"].into_iter().enumerate() {
        for entry in json.get(key).items() {
            if let [Json::String(name), Json::String(text)] = entry.items() {
                ideas.push(BreakIdea { name: name.clone(), text: text.clone(), level: level as u8 });
            }
        }
    }
    ideas
}

/// The person's own ideas, typed one per line in Settings: trimmed, blank lines dropped.
pub fn own(typed: &str) -> Vec<BreakIdea> {
    typed.split(['\n', '\r']).map(str::trim).filter(|line| !line.is_empty()).map(BreakIdea::own).collect()
}

/// One of the person's own about one break in three when they have any, otherwise one from `list` at `level` (any level
/// when `None`, for Surprise me). Ideas in `recent` (by text, oldest first) come up again only once the rest have, the
/// one shown longest ago first.
pub fn pick(
    list: &[BreakIdea],
    level: Option<u8>,
    own: &[BreakIdea],
    recent: &[String],
    rng: &mut Rng,
) -> Option<BreakIdea> {
    let listed: Vec<&BreakIdea> = list.iter().filter(|i| level.is_none_or(|l| i.level == l)).collect();
    let use_own = !own.is_empty() && (listed.is_empty() || rng.below(3) == 0);
    let pool = if use_own { own.iter().collect() } else { listed };
    let shown = |i: &BreakIdea| recent.iter().rposition(|r| *r == i.text);
    let fresh: Vec<&&BreakIdea> = pool.iter().filter(|i| shown(i).is_none()).collect();
    if !fresh.is_empty() {
        return Some((*fresh[rng.below(fresh.len())]).clone());
    }
    pool.into_iter().min_by_key(|i| shown(i)).cloned()
}

/// How many shown ideas Pulse remembers, across breaks and restarts: most of one level's list.
pub const KEEP: usize = 100;

/// Makes `idea` the newest entry of `list`, at most `KEEP` long.
pub fn remember(idea: &str, list: &mut Vec<String>) {
    list.retain(|i| i != idea);
    list.push(idea.to_owned());
    list.drain(..list.len().saturating_sub(KEEP));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_shipped_list_is_complete() {
        let list = all();
        assert!(list.len() > 300, "{}", list.len());
        assert_eq!(list.iter().map(|i| i.level).collect::<HashSet<_>>(), HashSet::from([0, 1, 2]));
        assert!(list.iter().all(|i| !i.name.is_empty() && !i.text.is_empty()));
        assert_eq!(list.iter().map(|i| i.name.to_lowercase()).collect::<HashSet<_>>().len(), list.len());
        assert!(parse("nope").is_empty());
    }

    #[test]
    fn timed_ideas_fit_the_break() {
        let timed: Vec<_> = all().iter().filter(|i| i.text.contains("{seconds}")).collect();
        assert!(timed.len() > 30);
        for (length, seconds) in [(10.0, 10), (20.0, 20), (300.0, 30)] {
            for idea in &timed {
                let fitted = idea.fitting(length);
                assert!(!fitted.name.contains("{seconds}") && !fitted.text.contains("{seconds}"));
                assert!(
                    fitted.text.contains(&format!("{seconds} seconds"))
                        || fitted.text.contains(&format!("{seconds}-second")),
                    "{}",
                    fitted.text
                );
            }
        }
        let custom = BreakIdea::own("An idea with no timed instruction");
        assert_eq!(custom.fitting(20.0), custom);
    }

    #[test]
    fn own_ideas_are_one_per_line() {
        assert_eq!(
            own("  Water the fern \r\n\n\tHum a tune\n   \n"),
            [BreakIdea::own("Water the fern"), BreakIdea::own("Hum a tune")]
        );
        assert!(own("").is_empty());
    }

    #[test]
    fn picks_by_level_own_and_recently_seen() {
        let mut rng = Rng::seeded(7);
        let mine = own("Water the fern\nHum a tune");
        for _ in 0..200 {
            assert_eq!(pick(all(), Some(2), &[], &[], &mut rng).unwrap().level, 2);
        }
        let any: HashSet<u8> = (0..300).map(|_| pick(all(), None, &[], &[], &mut rng).unwrap().level).collect();
        assert_eq!(any.len(), 3);
        // the person's own about one break in three, and only theirs when there's no list
        let theirs = (0..3000).filter(|_| pick(all(), Some(0), &mine, &[], &mut rng).unwrap().name.is_empty()).count();
        assert!((850..=1150).contains(&theirs), "{theirs}");
        assert!(pick(&[], Some(0), &mine, &[], &mut rng).unwrap().name.is_empty());
        assert_eq!(pick(&[], Some(0), &[], &[], &mut rng), None);
        // ideas shown lately wait until the rest have come up; then the one shown longest ago comes first
        let abc: Vec<BreakIdea> =
            ["A", "B", "C"].map(|t| BreakIdea { name: t.to_lowercase(), text: t.into(), level: 0 }).into();
        let recent = |r: &[&str]| r.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        for _ in 0..50 {
            assert_eq!(pick(&abc, Some(0), &[], &recent(&["A", "C"]), &mut rng).unwrap().text, "B");
        }
        assert_eq!(pick(&abc, Some(0), &[], &recent(&["B", "A", "C"]), &mut rng).unwrap().text, "B");
        assert_eq!(pick(&abc, Some(0), &[], &recent(&["B", "A", "C", "B"]), &mut rng).unwrap().text, "A");
    }

    #[test]
    fn remembers_the_last_hundred() {
        let mut recent = Vec::new();
        for i in 0..105 {
            remember(&format!("idea {i}"), &mut recent);
        }
        assert_eq!((recent.len(), recent[0].as_str(), recent[99].as_str()), (KEEP, "idea 5", "idea 104"));
        remember("idea 10", &mut recent); // shown again: moves to the newest end, once
        assert_eq!((recent.len(), recent[99].as_str()), (KEEP, "idea 10"));
        assert_eq!(recent.iter().filter(|i| *i == "idea 10").count(), 1);
    }
}
