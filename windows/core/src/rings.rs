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
    Ring {
        pool: pool.map(str::to_owned),
        color_index,
        outer: ranked.first().copied(),
        inner: ranked.get(1).copied(),
        disc: ranked.get(2).copied(),
        longest_limit_spent,
    }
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
    fn no_windows_still_has_a_ring() {
        let r = rings(&[], |_| false);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].outer, None);
    }
}
