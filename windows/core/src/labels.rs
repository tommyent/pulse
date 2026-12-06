//! Wording shared by the UI's cards and the CLI, ported from `UsageReport.swift` and `Models.swift`.

/// "just now", "12 min ago", "2 hr ago", "2 hr 5 min ago", "1 day ago", "3 days 4 hr ago".
pub fn age_label(seconds: u64) -> String {
    let minutes = seconds / 60;
    if minutes < 1 {
        return "just now".into();
    }
    let (hours, days) = (minutes / 60, minutes / 1440);
    let span = if minutes < 60 {
        format!("{minutes} min")
    } else if days < 1 {
        if minutes.is_multiple_of(60) { format!("{hours} hr") } else { format!("{hours} hr {} min", minutes % 60) }
    } else {
        let plural = if days == 1 { "" } else { "s" };
        if hours % 24 == 0 { format!("{days} day{plural}") } else { format!("{days} day{plural} {} hr", hours % 24) }
    };
    format!("{span} ago")
}

#[cfg(test)]
mod tests {
    use super::age_label;

    #[test]
    fn matches_the_mac_wording() {
        assert_eq!(age_label(59), "just now");
        assert_eq!(age_label(60), "1 min ago");
        assert_eq!(age_label(2 * 3600), "2 hr ago");
        assert_eq!(age_label(2 * 3600 + 5 * 60), "2 hr 5 min ago");
        assert_eq!(age_label(86_400), "1 day ago");
        assert_eq!(age_label(3 * 86_400 + 4 * 3600), "3 days 4 hr ago");
    }
}
