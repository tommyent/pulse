//! Instants, ISO-8601 text and local time without crates. Local time and the 12/24-hour choice come from a
//! `LocalClock`: the system's in the app and the CLI, a fixed one in tests.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Seconds since the Unix epoch, negative before it.
pub fn unix_secs(t: SystemTime) -> f64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs_f64(),
        Err(e) => -e.duration().as_secs_f64(),
    }
}

/// The instants every system Pulse runs on can hold, the same everywhere so tests on the Mac see what Windows sees:
/// from 1601-01-01 (the start of Windows' FILETIME; anything earlier can't be a SystemTime there) to 9999-12-31.
pub const MIN_UNIX_SECS: f64 = -11_644_473_600.0;
pub const MAX_UNIX_SECS: f64 = 253_402_300_799.0;

/// `None` for NaN, infinities and anything outside `MIN_UNIX_SECS..=MAX_UNIX_SECS`: numbers from providers and saved
/// files go through here, never through a conversion that could panic.
pub fn try_from_unix(secs: f64) -> Option<SystemTime> {
    if !(MIN_UNIX_SECS..=MAX_UNIX_SECS).contains(&secs) {
        return None; // NaN fails `contains` too
    }
    let d = Duration::try_from_secs_f64(secs.abs()).ok()?;
    if secs >= 0.0 { UNIX_EPOCH.checked_add(d) } else { UNIX_EPOCH.checked_sub(d) }
}

/// `b - a` in seconds, negative when `b` is earlier.
pub fn secs_between(a: SystemTime, b: SystemTime) -> f64 {
    unix_secs(b) - unix_secs(a)
}

/// `t` moved by `secs`; `None` when that leaves the representable range or `secs` isn't a number.
pub fn try_add_secs(t: SystemTime, secs: f64) -> Option<SystemTime> {
    if !(MIN_UNIX_SECS..=MAX_UNIX_SECS).contains(&(unix_secs(t) + secs)) {
        return None;
    }
    let d = Duration::try_from_secs_f64(secs.abs()).ok()?;
    if secs >= 0.0 { t.checked_add(d) } else { t.checked_sub(d) }
}

/// For constants in tests.
#[cfg(test)]
pub fn from_unix(secs: f64) -> SystemTime {
    try_from_unix(secs).expect("a representable instant")
}

/// For constants in tests.
#[cfg(test)]
pub fn add_secs(t: SystemTime, secs: f64) -> SystemTime {
    try_add_secs(t, secs).expect("a representable instant")
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }, m, d)
}

/// A wall-clock reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Civil {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    /// 0 = Sunday.
    pub weekday: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl Civil {
    /// The wall clock `offset` seconds east of UTC at `t` (whole seconds, rounded down).
    pub fn at(t: SystemTime, offset: i64) -> Civil {
        let secs = unix_secs(t).floor() as i64 + offset;
        let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
        let (year, month, day) = civil_from_days(days);
        Civil {
            year,
            month,
            day,
            weekday: (days + 4).rem_euclid(7) as u32,
            hour: (rem / 3600) as u32,
            minute: (rem % 3600 / 60) as u32,
            second: (rem % 60) as u32,
        }
    }

    fn day_number(&self) -> i64 {
        days_from_civil(self.year, self.month, self.day)
    }
}

/// "2026-11-29T15:00:00Z": UTC, whole seconds (rounded down).
pub fn iso8601(t: SystemTime) -> String {
    let c = Civil::at(t, 0);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", c.year, c.month, c.day, c.hour, c.minute, c.second)
}

/// Reads RFC 3339 / ISO-8601 date-times as providers send them: `Z` or `±hh:mm` / `±hhmm`, any fraction of a second.
pub fn parse_iso8601(s: &str) -> Option<SystemTime> {
    let b = s.as_bytes();
    let num = |from: usize, len: usize| -> Option<i64> {
        let part = b.get(from..from + len)?;
        part.iter().all(u8::is_ascii_digit).then(|| std::str::from_utf8(part).ok()?.parse().ok())?
    };
    if b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || !matches!(b[10], b'T' | b't' | b' ')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let (y, mo, d, h, mi, sec) = (num(0, 4)?, num(5, 2)?, num(8, 2)?, num(11, 2)?, num(14, 2)?, num(17, 2)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    let mut i = 19;
    let mut fraction = 0.0;
    if b.get(i) == Some(&b'.') {
        let start = i + 1;
        i = start;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == start {
            return None;
        }
        fraction = format!("0.{}", std::str::from_utf8(&b[start..i]).ok()?).parse().ok()?;
    }
    let offset = match b.get(i) {
        Some(b'Z' | b'z') if i + 1 == b.len() => 0,
        Some(sign @ (b'+' | b'-')) => {
            let (oh, om) = match b.len() - i {
                6 if b[i + 3] == b':' => (num(i + 1, 2)?, num(i + 4, 2)?),
                5 => (num(i + 1, 2)?, num(i + 3, 2)?),
                _ => return None,
            };
            if oh > 23 || om > 59 {
                return None;
            }
            (oh * 3600 + om * 60) * if *sign == b'-' { -1 } else { 1 }
        }
        _ => return None,
    };
    let secs = days_from_civil(y, mo as u32, d as u32) * 86_400 + h * 3600 + mi * 60 + sec - offset;
    try_add_secs(try_from_unix(secs as f64)?, fraction)
}

/// Where local time and the clock style come from.
pub trait LocalClock: Send + Sync {
    /// Seconds east of UTC at `t`, daylight saving included.
    fn offset_secs(&self, t: SystemTime) -> i64;
    /// The user's clock shows 24 hours ("15:00"), not 12 ("3:00 PM").
    fn uses_24_hour(&self) -> bool;
    /// The day the user's week starts on, 0 = Sunday.
    fn first_weekday(&self) -> u32 {
        0
    }

    fn civil(&self, t: SystemTime) -> Civil {
        Civil::at(t, self.offset_secs(t))
    }
}

/// A fixed offset and clock style, for tests and for anything that must not depend on the machine.
#[derive(Clone, Copy, Debug)]
pub struct FixedClock {
    pub offset_secs: i64,
    pub hour24: bool,
}

impl LocalClock for FixedClock {
    fn offset_secs(&self, _: SystemTime) -> i64 {
        self.offset_secs
    }

    fn uses_24_hour(&self) -> bool {
        self.hour24
    }
}

/// The machine's time zone and clock style.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl LocalClock for SystemClock {
    fn offset_secs(&self, t: SystemTime) -> i64 {
        platform::offset_secs(t)
    }

    fn uses_24_hour(&self) -> bool {
        platform::uses_24_hour()
    }

    #[cfg(windows)]
    fn first_weekday(&self) -> u32 {
        platform::first_weekday()
    }
}

#[cfg(unix)]
mod platform {
    use std::time::SystemTime;

    /// `struct tm` on macOS and glibc/musl Linux: nine ints, then `tm_gmtoff` and `tm_zone`.
    #[repr(C)]
    struct Tm {
        tm_sec: i32,
        tm_min: i32,
        tm_hour: i32,
        tm_mday: i32,
        tm_mon: i32,
        tm_year: i32,
        tm_wday: i32,
        tm_yday: i32,
        tm_isdst: i32,
        tm_gmtoff: std::ffi::c_long,
        tm_zone: *const std::ffi::c_char,
    }

    unsafe extern "C" {
        fn localtime_r(time: *const i64, result: *mut Tm) -> *mut Tm;
    }

    pub fn offset_secs(t: SystemTime) -> i64 {
        let secs = super::unix_secs(t).floor() as i64;
        let mut tm = std::mem::MaybeUninit::<Tm>::zeroed();
        // SAFETY: localtime_r writes only into `tm`, which is large enough and lives across the call.
        let ok = unsafe { !localtime_r(&secs, tm.as_mut_ptr()).is_null() };
        // SAFETY: zero-initialised, and filled in by localtime_r when it succeeded.
        if ok { unsafe { tm.assume_init() }.tm_gmtoff } else { 0 }
    }

    /// The Mac and Linux builds are for development only (the product is Windows): their clock style is 12-hour
    /// unless `PULSE_24H=1`.
    pub fn uses_24_hour() -> bool {
        std::env::var("PULSE_24H").is_ok_and(|v| v == "1")
    }
}

#[cfg(windows)]
mod platform {
    //! Hand-declared kernel32 calls, so the core needs no crates. Not compiled on the Mac: checked only once the
    //! x86_64-pc-windows-msvc target is installed.
    use std::time::SystemTime;

    #[repr(C)]
    #[derive(Default)]
    struct SystemTimeW {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SystemTimeToTzSpecificLocalTime(
            zone: *const std::ffi::c_void,
            universal: *const SystemTimeW,
            local: *mut SystemTimeW,
        ) -> i32;
        fn GetLocaleInfoEx(locale: *const u16, lctype: u32, data: *mut u16, len: i32) -> i32;
    }

    const LOCALE_STIMEFORMAT: u32 = 0x1003;

    /// The current zone's rules applied to `t` (a null zone means the active one), as local minus UTC.
    pub fn offset_secs(t: SystemTime) -> i64 {
        let utc = super::Civil::at(t, 0);
        let universal = SystemTimeW {
            year: utc.year as u16,
            month: utc.month as u16,
            day_of_week: utc.weekday as u16,
            day: utc.day as u16,
            hour: utc.hour as u16,
            minute: utc.minute as u16,
            second: utc.second as u16,
            milliseconds: 0,
        };
        let mut local = SystemTimeW::default();
        // SAFETY: both structs are valid SYSTEMTIME layouts that outlive the call; a null zone is documented.
        if unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &universal, &mut local) } == 0 {
            return 0;
        }
        let local_secs = super::days_from_civil(local.year as i64, local.month as u32, local.day as u32) * 86_400
            + local.hour as i64 * 3600
            + local.minute as i64 * 60
            + local.second as i64;
        let utc_secs = super::days_from_civil(utc.year, utc.month, utc.day) * 86_400
            + utc.hour as i64 * 3600
            + utc.minute as i64 * 60
            + utc.second as i64;
        local_secs - utc_secs
    }

    /// The user's time format (Settings → Time & language → Region) has an `H` (24-hour) rather than `h`.
    pub fn uses_24_hour() -> bool {
        let mut buf = [0u16; 80];
        // SAFETY: a null locale name means the user default; `buf` and its length match.
        let len = unsafe { GetLocaleInfoEx(std::ptr::null(), LOCALE_STIMEFORMAT, buf.as_mut_ptr(), buf.len() as i32) };
        len > 0 && String::from_utf16_lossy(&buf[..len as usize]).contains('H')
    }

    /// The same page's "First day of week": "0" for Monday to "6" for Sunday.
    pub fn first_weekday() -> u32 {
        const LOCALE_IFIRSTDAYOFWEEK: u32 = 0x100C;
        let mut buf = [0u16; 2];
        // SAFETY: a null locale name means the user default; `buf` and its length match.
        let len =
            unsafe { GetLocaleInfoEx(std::ptr::null(), LOCALE_IFIRSTDAYOFWEEK, buf.as_mut_ptr(), buf.len() as i32) };
        if len > 0 { (u32::from(buf[0]).saturating_sub(u32::from(b'0')) + 1) % 7 } else { 0 }
    }
}

/// Midnight, by the user's clock, of the day that holds `t`.
pub fn start_of_day(t: SystemTime, clock: &dyn LocalClock) -> SystemTime {
    let c = clock.civil(t);
    let midnight = c.day_number() as f64 * 86_400.0;
    // The clocks may have changed since: take the offset of the midnight itself.
    let guess = midnight - clock.offset_secs(t) as f64;
    let offset = try_from_unix(guess).map_or(0, |at| clock.offset_secs(at));
    try_from_unix(midnight - offset as f64).unwrap_or(t)
}

/// Midnight of the first day of the week that holds `t`.
pub fn start_of_week(t: SystemTime, clock: &dyn LocalClock) -> SystemTime {
    let days = (clock.civil(t).weekday + 7 - clock.first_weekday()) % 7;
    // From noon, so an hour more or less stays on the day.
    let noon = try_add_secs(start_of_day(t, clock), 43_200.0 - f64::from(days) * 86_400.0);
    noon.map_or(t, |noon| start_of_day(noon, clock))
}

/// "Tue 3:05 PM" / "Tue 15:05".
pub fn weekday_and_time(t: SystemTime, clock: &dyn LocalClock) -> String {
    day_and_time(&clock.civil(t), 0.0, clock.uses_24_hour(), true)
}

const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// "6:00 AM" / "06:00", or with `minutes` false on a 12-hour clock "6 AM" (a 24-hour clock always shows minutes:
/// "Sat, 15" would read like a date).
fn clock_text(c: &Civil, hour24: bool, minutes: bool) -> String {
    if hour24 {
        return format!("{:02}:{:02}", c.hour, c.minute);
    }
    let (h, half) = (if c.hour.is_multiple_of(12) { 12 } else { c.hour % 12 }, if c.hour < 12 { "AM" } else { "PM" });
    if minutes { format!("{h}:{:02} {half}", c.minute) } else { format!("{h} {half}") }
}

/// "3:05 PM" / "15:05": the time of day at `t`.
pub fn clock_label(t: SystemTime, clock: &dyn LocalClock) -> String {
    clock_text(&clock.civil(t), clock.uses_24_hour(), true)
}

/// "Sat 6:00 AM" under six days away, else "Sat, Nov 14 at 6:00 AM": from six days a weekday alone is ambiguous.
fn day_and_time(c: &Civil, seconds_away: f64, hour24: bool, minutes: bool) -> String {
    let day = WEEKDAYS[c.weekday as usize];
    let time = clock_text(c, hour24, minutes);
    if seconds_away < 6.0 * 86_400.0 {
        format!("{day} {time}")
    } else {
        format!("{day}, {} {} at {time}", MONTHS[c.month as usize - 1], c.day)
    }
}

/// "Resets in 51 min" / "Resets in 4h 12m" / "Resets Mon 3:00 AM" / "Resets Fri, Sep 25 at 12:21 PM"; empty for none.
pub fn reset_label(date: Option<SystemTime>, now: SystemTime, clock: &dyn LocalClock) -> String {
    let Some(date) = date else { return String::new() };
    let s = secs_between(now, date);
    if s <= 0.0 {
        return "Resetting…".into();
    }
    // Rounded: a provider's reset wobbles by under a second, and one reset must not read as both 5:59 and 6:00.
    let minutes = ((s / 60.0).round() as i64).max(1);
    if minutes < 60 {
        return format!("Resets in {minutes} min");
    }
    if minutes < 24 * 60 {
        return format!("Resets in {}h {}m", minutes / 60, minutes % 60);
    }
    let rounded = try_from_unix((unix_secs(date) / 60.0).round() * 60.0).unwrap_or(date);
    format!("Resets {}", day_and_time(&clock.civil(rounded), s, clock.uses_24_hour(), true))
}

/// "At this rate you hit the limit" and "in under 5 min" / "in about 40 min" / "in about 4 hours" / "Sat 3 PM" /
/// "Sat, Nov 14 at 3 PM". `None` when there's none or it has passed. Rounded down, so it errs early.
pub fn forecast_label(date: Option<SystemTime>, now: SystemTime, clock: &dyn LocalClock) -> Option<String> {
    let date = date.filter(|d| *d > now)?;
    let s = secs_between(now, date);
    let minutes = (s / 60.0) as i64;
    let when = if minutes < 5 {
        "in under 5 min".to_owned()
    } else if minutes < 60 {
        format!("in about {} min", minutes / 5 * 5)
    } else if minutes < 24 * 60 {
        format!("in about {} hour{}", minutes / 60, if minutes < 120 { "" } else { "s" })
    } else {
        // The start of the local hour: some zones are off UTC's hours by 30 or 45 minutes.
        let mut c = clock.civil(date);
        c.minute = 0;
        c.second = 0;
        day_and_time(&c, s, clock.uses_24_hour(), false)
    };
    Some(format!("At this rate you hit the limit {when}"))
}

/// "Nov 9".
pub fn month_day(date: SystemTime, clock: &dyn LocalClock) -> String {
    let c = clock.civil(date);
    format!("{} {}", MONTHS[c.month as usize - 1], c.day)
}

/// "2:14 PM" for today; from any other day "Nov 9, 2026 at 2:14 PM", so a days-old reading can't pass for this morning's.
pub fn last_updated(fetched: SystemTime, now: SystemTime, clock: &dyn LocalClock) -> String {
    let (c, today) = (clock.civil(fetched), clock.civil(now));
    let time = clock_text(&c, clock.uses_24_hour(), true);
    if c.day_number() == today.day_number() {
        time
    } else {
        format!("{} {}, {} at {time}", MONTHS[c.month as usize - 1], c.day, c.year)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const US: FixedClock = FixedClock { offset_secs: -5 * 3600, hour24: false };
    const GB24: FixedClock = FixedClock { offset_secs: 0, hour24: true };
    const KOLKATA24: FixedClock = FixedClock { offset_secs: 5 * 3600 + 1800, hour24: true };

    /// A wall-clock time in November 2026 for `clock`'s offset.
    fn local(clock: &FixedClock, day: u32, hour: i64, minute: i64, second: i64) -> SystemTime {
        let secs = days_from_civil(2026, 11, day) * 86_400 + hour * 3600 + minute * 60 + second - clock.offset_secs;
        from_unix(secs as f64)
    }

    #[test]
    fn iso_round_trip_and_provider_variants() {
        let t = parse_iso8601("2026-11-29T15:00:00Z").unwrap();
        assert_eq!(iso8601(t), "2026-11-29T15:00:00Z");
        assert_eq!(parse_iso8601("2026-11-29T16:30:00.123456+01:30"), Some(add_secs(t, 0.123456)));
        assert_eq!(parse_iso8601("2026-11-29T10:00:00-0500"), Some(t));
        assert_eq!(iso8601(from_unix(0.0)), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601(parse_iso8601("1969-12-31T23:59:59Z").unwrap()), "1969-12-31T23:59:59Z");
        assert_eq!(iso8601(parse_iso8601("2024-02-29T00:00:00Z").unwrap()), "2024-02-29T00:00:00Z");
        for bad in [
            "2026-11-29",
            "2026-11-29T15:00:00",
            "2026-13-01T00:00:00Z",
            "2026-11-29T15:00:00.Z",
            "2026-11-29T15:00:00+5",
        ] {
            assert_eq!(parse_iso8601(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_instants_every_system_can_hold() {
        for bad in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            -62_135_596_800.0,
            MIN_UNIX_SECS - 1.0,
            MAX_UNIX_SECS + 1.0,
            1e300,
        ] {
            assert_eq!(try_from_unix(bad), None, "{bad}");
        }
        assert!(try_from_unix(MIN_UNIX_SECS).is_some() && try_from_unix(MAX_UNIX_SECS).is_some());
        let t = from_unix(1_800_000_000.0);
        assert_eq!(try_add_secs(t, f64::INFINITY), None);
        assert_eq!(try_add_secs(t, 1e15), None, "past 9999");
        assert_eq!(try_add_secs(t, f64::NAN), None);
        assert_eq!(parse_iso8601("0001-01-01T00:00:00Z"), None, "Go's zero time, which Windows can't hold");
        assert!(parse_iso8601("1601-01-01T00:00:00Z").is_some());
    }

    /// New York in autumn 2026: four hours west until 2 AM on Sunday, November 1, then five. Its week starts on Monday.
    struct NewYork;

    impl LocalClock for NewYork {
        fn offset_secs(&self, t: SystemTime) -> i64 {
            if unix_secs(t) < unix_secs(parse_iso8601("2026-11-01T06:00:00Z").unwrap()) { -4 * 3600 } else { -5 * 3600 }
        }

        fn uses_24_hour(&self) -> bool {
            false
        }

        fn first_weekday(&self) -> u32 {
            1
        }
    }

    #[test]
    fn days_and_weeks_start_at_the_users_midnight() {
        let at = |s| parse_iso8601(s).unwrap();
        let day = |s| iso8601(start_of_day(at(s), &NewYork));
        assert_eq!(day("2026-11-02T03:00:00Z"), "2026-11-01T04:00:00Z"); // 10 PM on the day the clocks changed
        assert_eq!(day("2026-11-02T05:00:00Z"), "2026-11-02T05:00:00Z");
        let week = |s| iso8601(start_of_week(at(s), &NewYork));
        assert_eq!(week("2026-11-02T03:00:00Z"), "2026-10-26T04:00:00Z"); // Sunday ends the week
        assert_eq!(week("2026-11-02T06:00:00Z"), "2026-11-02T05:00:00Z");
        assert_eq!(week("2026-11-06T12:00:00Z"), "2026-11-02T05:00:00Z");
        let sunday_first = FixedClock { offset_secs: 0, hour24: true };
        assert_eq!(iso8601(start_of_week(at("2026-11-07T23:00:00Z"), &sunday_first)), "2026-11-01T00:00:00Z");
        assert_eq!(weekday_and_time(at("2026-11-02T20:05:00Z"), &NewYork), "Mon 3:05 PM");
    }

    #[test]
    fn weekday_of_a_known_date() {
        assert_eq!(Civil::at(local(&GB24, 9, 12, 0, 0), 0).weekday, 1, "2026-11-09 is a Monday");
    }

    #[test]
    fn reset_wording() {
        let now = local(&US, 9, 12, 0, 0);
        let label = |s: f64| reset_label(Some(add_secs(now, s)), now, &US);
        assert_eq!(reset_label(None, now, &US), "");
        assert_eq!(label(0.0), "Resetting…");
        assert_eq!(label(10.0), "Resets in 1 min");
        assert_eq!(label(51.0 * 60.0), "Resets in 51 min");
        assert_eq!(label(59.0 * 60.0 + 31.0), "Resets in 1h 0m", "rounded to the minute");
        assert_eq!(label(4.0 * 3600.0 + 12.0 * 60.0), "Resets in 4h 12m");
        assert_eq!(
            label(42.0 * 3600.0 - 0.4),
            "Resets Wed 6:00 AM",
            "a wobble under a second rounds to the same minute"
        );
        assert_eq!(label(6.0 * 86_400.0 + 21.0 * 60.0), "Resets Sun, Nov 15 at 12:21 PM");
        assert_eq!(reset_label(Some(local(&GB24, 11, 6, 0, 0)), local(&GB24, 9, 12, 0, 0), &GB24), "Resets Wed 06:00");
    }

    #[test]
    fn forecast_wording_matches_the_mac_checks() {
        for clock in [US, GB24] {
            let us = !clock.hour24;
            let now = local(&clock, 9, 12, 0, 0);
            let line = "At this rate you hit the limit ";
            let label = |s: f64| forecast_label(Some(add_secs(now, s)), now, &clock);
            assert_eq!(forecast_label(None, now, &clock), None);
            assert_eq!(label(0.0), None);
            assert_eq!(label(-60.0), None);
            for (seconds, words) in [
                (1, "in under 5 min"),
                (299, "in under 5 min"),
                (300, "in about 5 min"),
                (600, "in about 10 min"),
                (40 * 60 + 59, "in about 40 min"),
                (3599, "in about 55 min"),
                (3600, "in about 1 hour"),
                (7199, "in about 1 hour"),
                (7200, "in about 2 hours"),
                (24 * 3600 - 1, "in about 23 hours"),
            ] {
                assert_eq!(label(seconds as f64).unwrap(), format!("{line}{words}"), "{seconds} s");
            }
            let when = |date: SystemTime, from: SystemTime| forecast_label(Some(date), from, &clock).unwrap();
            let pick = |a: &str, b: &str| format!("{line}{}", if us { a } else { b });
            assert_eq!(when(local(&clock, 10, 12, 0, 0), now), pick("Tue 12 PM", "Tue 12:00"));
            assert_eq!(
                when(local(&clock, 10, 15, 40, 0), now),
                pick("Tue 3 PM", "Tue 15:00"),
                "the hour, rounded down"
            );
            assert_eq!(when(local(&clock, 10, 14, 59, 59), now), pick("Tue 2 PM", "Tue 14:00"));
            let late = local(&clock, 9, 22, 30, 0);
            assert_eq!(when(local(&clock, 11, 0, 5, 0), late), pick("Wed 12 AM", "Wed 00:00"));
            assert_eq!(when(add_secs(now, 6.0 * 86_400.0), now), pick("Sun, Nov 15 at 12 PM", "Sun, Nov 15 at 12:00"));
            assert!(!when(add_secs(now, 6.0 * 86_400.0 - 1.0), now).contains("Nov"));
        }
    }

    #[test]
    fn half_hour_zones_round_to_their_own_hour() {
        let now = local(&KOLKATA24, 9, 12, 0, 0);
        let label = forecast_label(Some(local(&KOLKATA24, 10, 15, 40, 0)), now, &KOLKATA24).unwrap();
        assert_eq!(label, "At this rate you hit the limit Tue 15:00");
    }

    #[test]
    fn last_updated_adds_the_date_from_another_day() {
        let now = local(&US, 9, 23, 0, 0);
        assert_eq!(last_updated(local(&US, 9, 14, 14, 0), now, &US), "2:14 PM");
        assert_eq!(last_updated(local(&US, 8, 14, 14, 0), now, &US), "Nov 8, 2026 at 2:14 PM");
    }

    #[test]
    fn system_clock_gives_a_plausible_offset() {
        let offset = SystemClock.offset_secs(SystemTime::now());
        assert!((-14 * 3600..=14 * 3600).contains(&offset));
    }
}
