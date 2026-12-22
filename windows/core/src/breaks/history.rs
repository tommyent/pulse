use super::{BreakKind, Outcome};
use crate::json::Json;
use crate::time::{LocalClock, start_of_day, start_of_week, try_from_unix, unix_secs, weekday_and_time};
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::Path;
use std::time::SystemTime;

/// One break and how it ended. Moments are Unix seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Record {
    pub kind: BreakKind,
    pub due: f64,
    pub at: f64,
    pub outcome: Outcome,
}

impl Record {
    /// One JSON object on a line of its own, so adding a break never rewrites the file.
    fn line(&self) -> String {
        format!(
            "{{\"kind\":\"{}\",\"due\":{},\"at\":{},\"outcome\":\"{}\"}}\n",
            self.kind.key(),
            self.due,
            self.at,
            self.outcome.key()
        )
    }

    fn parse(line: &str) -> Option<Record> {
        let json = Json::parse(line).ok()?;
        Some(Record {
            kind: BreakKind::from_key(json.get("kind").as_str()?)?,
            due: json.get("due").as_f64()?,
            at: json.get("at").as_f64()?,
            outcome: Outcome::from_key(json.get("outcome").as_str()?)?,
        })
    }
}

/// Every break and how it ended, kept on this PC for 90 days.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    records: Vec<Record>,
}

impl History {
    pub const KEEP: f64 = 90.0 * 86_400.0;

    /// Lines that don't read (a partial write) are skipped.
    pub fn parse(bytes: &[u8]) -> History {
        let lines = bytes.split(|b| *b == b'\n').filter_map(|line| std::str::from_utf8(line).ok());
        History { records: lines.filter_map(Record::parse).collect() }
    }

    pub fn to_lines(&self) -> String {
        self.records.iter().map(Record::line).collect()
    }

    pub fn append(record: &Record, path: &Path) -> io::Result<()> {
        let mut options = OpenOptions::new();
        options.append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(path)?.write_all(record.line().as_bytes())
    }

    pub fn records(&self) -> &[Record] {
        &self.records
    }

    pub fn add(&mut self, record: Record) {
        self.records.push(record);
    }

    /// Drops what's older than 90 days; true when anything went.
    pub fn prune(&mut self, now: f64) -> bool {
        let before = self.records.len();
        self.records.retain(|r| now - r.at <= Self::KEEP);
        self.records.len() != before
    }

    /// The breaks since `start` by how they ended, "5 taken · 1 skipped · 2 snoozed", in a fixed order; "none" when
    /// there are none.
    pub fn summary(&self, start: f64) -> String {
        let parts: Vec<String> = Outcome::ALL
            .into_iter()
            .map(|o| (self.records.iter().filter(|r| r.at >= start && r.outcome == o).count(), o))
            .filter(|(count, _)| *count > 0)
            .map(|(count, o)| format!("{count} {}", o.label()))
            .collect();
        if parts.is_empty() { "none".into() } else { parts.join(" · ") }
    }

    /// Settings → Breaks → History.
    pub fn view(&self, now: SystemTime, clock: &dyn LocalClock) -> HistoryView {
        let row = |r: &Record| HistoryRow {
            when: try_from_unix(r.at).map_or(String::new(), |at| weekday_and_time(at, clock)),
            kind: if r.kind == BreakKind::Micro { "Micro break" } else { "Long break" },
            outcome: r.outcome.label()[..1].to_uppercase() + &r.outcome.label()[1..],
            taken: r.outcome == Outcome::Taken,
        };
        HistoryView {
            today: self.summary(unix_secs(start_of_day(now, clock))),
            week: self.summary(unix_secs(start_of_week(now, clock))),
            latest: self.records.iter().rev().take(6).map(row).collect(),
        }
    }
}

/// Today's and this week's breaks by how they ended, and the latest six, newest first.
#[derive(Clone, Debug, PartialEq)]
pub struct HistoryView {
    pub today: String,
    pub week: String,
    pub latest: Vec<HistoryRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HistoryRow {
    pub when: String,
    pub kind: &'static str,
    pub outcome: String,
    pub taken: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::TempDir;

    const T: f64 = 1_797_000_000.25;

    fn one_of_each() -> History {
        let mut h = History::default();
        for (i, outcome) in Outcome::ALL.into_iter().enumerate() {
            let kind = if i % 2 == 0 { BreakKind::Micro } else { BreakKind::Long };
            h.add(Record { kind, due: T, at: T + i as f64, outcome });
        }
        h
    }

    #[test]
    fn reads_back_and_skips_a_torn_line() {
        let h = one_of_each();
        let mut bytes = h.to_lines().into_bytes();
        bytes.extend(b"{not json\n\xff\n{\"kind\":\"micro\"}\n");
        assert_eq!(History::parse(&bytes), h);
        assert_eq!(h.records().len(), 5);
    }

    #[test]
    fn counts_in_a_fixed_order() {
        let h = one_of_each();
        assert_eq!(h.summary(T), "1 taken · 1 ended early · 1 snoozed · 1 skipped · 1 away");
        assert_eq!(h.summary(T + 3.0), "1 skipped · 1 away");
        assert_eq!(h.summary(T + 9.0), "none");
    }

    #[test]
    fn the_pane_shows_today_this_week_and_the_latest_six() {
        let clock = crate::time::FixedClock { offset_secs: -5 * 3600, hour24: false };
        let now = crate::time::parse_iso8601("2026-12-22T14:00:00Z").unwrap(); // Tuesday, 9 AM
        assert_eq!(History::default().view(now, &clock).latest, []);
        let mut h = History::default();
        // Saturday, Monday, then every hour from 4:30 AM today
        for (hours_ago, outcome) in [(70.0, Outcome::Skipped), (20.0, Outcome::EndedEarly)] {
            h.add(Record { kind: BreakKind::Long, due: 0.0, at: unix_secs(now) - hours_ago * 3600.0, outcome });
        }
        for i in 0..5 {
            let at = unix_secs(now) - 4.5 * 3600.0 + f64::from(i) * 3600.0;
            h.add(Record { kind: BreakKind::Micro, due: 0.0, at, outcome: Outcome::Taken });
        }
        let view = h.view(now, &clock);
        assert_eq!((view.today.as_str(), view.week.as_str()), ("5 taken", "5 taken · 1 ended early"));
        assert_eq!(view.latest.len(), 6);
        let row = |when: &str, kind, outcome: &str, taken| HistoryRow {
            when: when.into(),
            kind,
            outcome: outcome.into(),
            taken,
        };
        assert_eq!(view.latest[0], row("Tue 8:30 AM", "Micro break", "Taken", true));
        assert_eq!(view.latest[5], row("Mon 1:00 PM", "Long break", "Ended early", false));
    }

    #[test]
    fn keeps_ninety_days() {
        let h = one_of_each();
        let mut aged = h.clone();
        aged.add(Record { kind: BreakKind::Micro, due: T, at: T - 91.0 * 86_400.0, outcome: Outcome::Taken });
        assert!(aged.prune(T));
        assert_eq!(aged, h);
        assert!(!aged.prune(T));
        assert!(aged.prune(T + History::KEEP + 10.0));
        assert!(aged.records().is_empty());
    }

    #[test]
    fn appends_and_reports_a_failure_without_losing_what_is_there() {
        let dir = TempDir::new("breaks");
        let path = dir.0.join("break-history.jsonl");
        let h = one_of_each();
        History::append(&h.records()[0], &path).unwrap();
        History::append(&h.records()[1], &path).unwrap();
        let saved = std::fs::read(&path).unwrap();
        assert_eq!(History::parse(&saved).records(), &h.records()[..2]);
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&path, permissions.clone()).unwrap();
        assert!(History::append(&h.records()[2], &path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), saved);
        // Windows can't delete a read-only file, and the folder goes with the test
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(&path, permissions).unwrap();
    }
}
