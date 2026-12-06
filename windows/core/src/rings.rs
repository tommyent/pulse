//! Which window goes where on a ring, ported from the `[UsageWindow]` extension in `Models.swift`.

use crate::model::{Ring, Window, WindowKind};

/// One ring per pool, in the provider's order. A later pool is left out when `hidden(pool)` says so; the first pool always
/// stays (it goes with the provider's own switch). Never empty.
pub fn rings(windows: &[Window], hidden: impl Fn(&str) -> bool) -> Vec<Ring> {
    let mut pools: Vec<Option<&str>> = Vec::new();
    for w in windows {
        let pool = w.pool.as_deref();
        if !pools.contains(&pool) {
            pools.push(pool);
        }
    }
    if pools.is_empty() {
        return vec![Ring {
            pool: None,
            color_index: 0,
            outer: None,
            inner: None,
            disc: None,
            longest_limit_spent: false,
            near_limit: false,
            spoken_used: String::new(),
            spoken_left: String::new(),
        }];
    }
    pools
        .iter()
        .enumerate()
        .filter(|(i, pool)| *i == 0 || !pool.is_some_and(&hidden))
        .map(|(i, pool)| ring(windows, *pool, i))
        .collect()
}

/// General limits first, in the provider's order (shortest first); then caps, fullest first. A cap with no number waits
/// behind the known ones, so it can't hide one that's nearly full. Shares get no place.
fn ring(windows: &[Window], pool: Option<&str>, color_index: usize) -> Ring {
    let in_pool = |kind: WindowKind| {
        windows.iter().enumerate().filter(move |(_, w)| w.kind == kind && w.pool.as_deref() == pool).map(|(i, _)| i)
    };
    let mut ranked: Vec<usize> = in_pool(WindowKind::Limit).collect();
    let mut caps: Vec<usize> = in_pool(WindowKind::Cap).collect();
    let fill = |i: usize| windows[i].percent_used.unwrap_or(-1.0);
    caps.sort_by(|&a, &b| fill(b).total_cmp(&fill(a)));
    ranked.extend(caps);
    let longest_limit_spent = in_pool(WindowKind::Limit).next_back().is_some_and(|i| windows[i].near_limit);
    let drawn: Vec<usize> = ranked.iter().copied().take(3).collect();
    Ring {
        pool: pool.map(str::to_owned),
        color_index,
        outer: ranked.first().copied(),
        inner: ranked.get(1).copied(),
        disc: ranked.get(2).copied(),
        longest_limit_spent,
        near_limit: windows.iter().any(|w| w.pool.as_deref() == pool && w.near_limit),
        spoken_used: spoken(windows, pool, &drawn, false),
        spoken_left: spoken(windows, pool, &drawn, true),
    }
}

/// What Narrator reads for a ring, ported from `spokenValue`: what it draws, then any other window of its pool its
/// near-limit badge stands for; the first one's reset and every forecast, in the same words as the card.
fn spoken(windows: &[Window], pool: Option<&str>, drawn: &[usize], remaining: bool) -> String {
    let others = windows
        .iter()
        .enumerate()
        .filter(|(i, w)| w.pool.as_deref() == pool && w.near_limit && !drawn.contains(i))
        .map(|(i, _)| i);
    let lower_first = |s: &str| {
        let mut chars = s.chars();
        chars.next().map(|c| c.to_lowercase().collect::<String>() + chars.as_str()).unwrap_or_default()
    };
    drawn
        .iter()
        .copied()
        .chain(others)
        .enumerate()
        .filter_map(|(index, i)| {
            let w = &windows[i];
            let Some(whole) = w.whole_percent(remaining) else {
                let passed = w.reset_label.as_deref() == Some("Reset since the last update");
                return passed.then(|| format!("{} reset since the last update", w.label));
            };
            let mut text = if remaining && w.kind != WindowKind::Share {
                format!("{} has {whole}% left", w.label)
            } else {
                format!("{} {whole}% used", w.label)
            };
            if w.near_limit {
                text += ", near its limit";
            }
            if let Some(reset) = w.reset_label.as_deref().filter(|_| index == 0) {
                text += &format!(", {}", lower_first(reset));
            }
            if let Some(forecast) = &w.forecast_label {
                text += &format!(", {}", lower_first(forecast));
            }
            Some(text)
        })
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(id: &str, kind: WindowKind, pool: Option<&str>, used: Option<f64>) -> Window {
        Window {
            id: id.into(),
            label: id.into(),
            kind,
            pool: pool.map(Into::into),
            percent_used: used,
            resets_at: None,
            reset_label: None,
            forecast_at: None,
            forecast_label: None,
            near_limit: kind != WindowKind::Share && used.unwrap_or(0.0) >= 98.0,
            share_percent: None,
            share_label: None,
        }
    }

    #[test]
    fn caps_rank_fullest_first_and_unknown_last() {
        let windows = vec![
            w("session", WindowKind::Limit, None, Some(10.0)),
            w("opus", WindowKind::Cap, None, None),
            w("sonnet", WindowKind::Cap, None, Some(40.0)),
            w("week", WindowKind::Limit, None, Some(99.0)),
        ];
        let r = &rings(&windows, |_| false)[0];
        assert_eq!((r.outer, r.inner, r.disc), (Some(0), Some(3), Some(2)));
        assert!(r.longest_limit_spent);
    }

    #[test]
    fn one_general_limit_gives_the_inner_arc_to_a_cap() {
        let windows =
            vec![w("credits", WindowKind::Limit, None, Some(5.0)), w("model", WindowKind::Cap, None, Some(1.0))];
        let r = &rings(&windows, |_| false)[0];
        assert_eq!((r.outer, r.inner, r.disc), (Some(0), Some(1), None));
    }

    #[test]
    fn shares_never_take_an_arc() {
        let windows = vec![
            w("period_all", WindowKind::Limit, None, Some(39.0)),
            w("period_GrokBuild", WindowKind::Share, None, Some(30.0)),
        ];
        let r = &rings(&windows, |_| false)[0];
        assert_eq!((r.outer, r.inner, r.disc), (Some(0), None, None));
    }

    #[test]
    fn a_hidden_later_pool_loses_its_ring_but_the_first_never_does() {
        let windows = vec![
            w("g5", WindowKind::Limit, Some("Gemini"), Some(20.0)),
            w("c5", WindowKind::Limit, Some("Claude and GPT"), Some(0.0)),
        ];
        let all = rings(&windows, |_| true);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].pool.as_deref(), Some("Gemini"));
        let both = rings(&windows, |_| false);
        assert_eq!((both[1].color_index, both[1].outer), (1, Some(1)));
    }

    #[test]
    fn an_undrawn_cap_near_its_limit_still_badges_the_ring() {
        let windows = vec![
            w("session", WindowKind::Limit, None, Some(10.0)),
            w("week", WindowKind::Limit, None, Some(20.0)),
            w("opus", WindowKind::Cap, None, Some(99.5)),
            w("sonnet", WindowKind::Cap, None, Some(98.0)),
        ];
        let r = &rings(&windows, |_| false)[0];
        assert_eq!(r.disc, Some(2));
        assert!(r.near_limit && !r.longest_limit_spent);
        assert!(r.spoken_used.contains("sonnet 98% used, near its limit"), "{}", r.spoken_used);
    }

    #[test]
    fn whole_percents_add_up_to_100() {
        let mut window = w("week", WindowKind::Limit, None, Some(98.4));
        assert_eq!((window.whole_percent(false), window.whole_percent(true)), (Some(98), Some(2)));
        assert!((window.percent_shown(true).unwrap() - 1.6).abs() < 1e-9, "the arc keeps the fraction");
        window.percent_used = Some(104.0);
        assert_eq!((window.whole_percent(true), window.percent_shown(true)), (Some(0), Some(0.0)));
        let share = w("period_GrokBuild", WindowKind::Share, None, Some(30.0));
        assert_eq!(share.whole_percent(true), Some(30), "a share reads as used");
    }

    #[test]
    fn no_windows_still_has_a_ring() {
        let r = rings(&[], |_| false);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].outer, None);
    }

    #[test]
    fn spoken_text_matches_the_mac_wording() {
        let line = "At this rate you hit the limit Sat 3 PM";
        let mut session = w("session_5h", WindowKind::Limit, None, Some(30.0));
        session.label = "Session".into();
        session.forecast_label = Some(line.into());
        session.reset_label = Some("Resets in 51 min".into());
        let mut week = w("weekly_all", WindowKind::Limit, None, Some(30.0));
        week.label = "Week".into();
        week.forecast_label = Some(line.into());
        week.reset_label = Some("Resets Sat 6:00 AM".into());
        let r = &rings(&[session, week], |_| false)[0];
        let spoken = "at this rate you hit the limit Sat 3 PM";
        assert_eq!(r.spoken_used, format!("Session 30% used, resets in 51 min, {spoken}; Week 30% used, {spoken}"));
        assert!(r.spoken_left.starts_with("Session has 70% left, resets in 51 min"));

        let caps: Vec<Window> = ["a", "b", "c", "d"]
            .iter()
            .map(|m| w(&format!("weekly_model_{m}"), WindowKind::Cap, None, Some(99.0)))
            .collect();
        let r = &rings(&caps, |_| false)[0];
        assert_eq!(
            r.spoken_used.matches("near its limit").count(),
            4,
            "a near-limit window with no place on the ring too"
        );

        let mut passed = w("session_5h", WindowKind::Limit, None, None);
        passed.reset_label = Some("Reset since the last update".into());
        assert_eq!(rings(&[passed], |_| false)[0].spoken_used, "session_5h reset since the last update");
    }
}
