//! Local taste profile and ranking for game recommendations. Ratings never leave the machine;
//! only public IGDB ids and genre filters are sent to the provider.

use std::collections::{HashMap, HashSet};

use crate::models::YearRange;

/// A library game that feeds the profile.
pub struct Source {
    pub id: i64,
    pub title: String,
    /// Personal rating, 0 when unrated.
    pub rating: i64,
}

/// Provider data for a library game.
pub struct SourceMeta {
    pub id: i64,
    pub similar: Vec<i64>,
    pub tags: Vec<i64>,
    /// IGDB collection (series) ids.
    pub collections: Vec<i64>,
}

/// A game that might be recommended. Tags are empty when not yet known.
#[derive(Clone)]
pub struct Candidate {
    pub id: i64,
    pub tags: Vec<i64>,
    pub rating_count: i64,
}

/// How strongly a library game pulls recommendations toward itself. Unrated games lean slightly
/// positive, since they were added on purpose. Ratings of 5 or less never attract similar games.
pub fn weight(rating: i64) -> f64 {
    if rating <= 0 {
        0.3
    } else {
        (rating as f64 - 5.0) / 5.0
    }
}

#[derive(Default)]
pub struct Profile {
    /// Net preference per tag.
    pub affinity: HashMap<i64, f64>,
    /// Candidate id to the (library game id, weight) pairs that list it as similar.
    pub similar: HashMap<i64, Vec<(i64, f64)>>,
    positive_total: f64,
}

pub fn build_profile(sources: &[Source], metas: &[SourceMeta]) -> Profile {
    let weights: HashMap<i64, f64> = sources.iter().map(|s| (s.id, weight(s.rating))).collect();
    let mut p = Profile::default();
    for m in metas {
        let Some(&w) = weights.get(&m.id) else { continue };
        let share = w / m.tags.len().max(1) as f64;
        for t in &m.tags {
            *p.affinity.entry(*t).or_insert(0.0) += share;
        }
        if w > 0.0 {
            for c in &m.similar {
                p.similar.entry(*c).or_default().push((m.id, w));
            }
        }
    }
    p.positive_total = p.affinity.values().filter(|v| **v > 0.0).sum();
    p
}

impl Profile {
    /// The most preferred tags, best first.
    pub fn top_tags(&self, n: usize) -> Vec<i64> {
        let mut v: Vec<(i64, f64)> = self.affinity.iter().filter(|(_, a)| **a > 0.0).map(|(t, a)| (*t, *a)).collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        v.into_iter().take(n).map(|(t, _)| t).collect()
    }

    pub fn score(&self, c: &Candidate) -> f64 {
        let similar: f64 = self.similar.get(&c.id).map(|v| v.iter().map(|(_, w)| w).sum()).unwrap_or(0.0);
        let tags = if c.tags.is_empty() || self.positive_total <= 0.0 {
            0.0
        } else {
            c.tags.iter().map(|t| self.affinity.get(t).copied().unwrap_or(0.0)).sum::<f64>() / self.positive_total
        };
        let popularity = ((c.rating_count.max(0) as f64 + 1.0).log10() / 3.0).clamp(0.0, 1.0);
        3.0 * similar + 2.0 * tags + 0.5 * popularity
    }

    /// Library games that list the candidate as similar, strongest first.
    pub fn because(&self, id: i64) -> Vec<i64> {
        let mut v = self.similar.get(&id).cloned().unwrap_or_default();
        v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        v.into_iter().map(|(s, _)| s).collect()
    }
}

/// Merges candidate pools, drops owned games and keeps the `n` best by score.
pub fn shortlist(profile: &Profile, pools: Vec<Vec<Candidate>>, owned: &HashSet<i64>, n: usize) -> Vec<Candidate> {
    let mut all: HashMap<i64, Candidate> = HashMap::new();
    for c in pools.into_iter().flatten() {
        if !owned.contains(&c.id) {
            all.entry(c.id).or_insert(c);
        }
    }
    let mut v: Vec<(f64, Candidate)> = all.into_values().map(|c| (profile.score(&c), c)).collect();
    v.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.id.cmp(&b.1.id)));
    v.into_iter().take(n).map(|(_, c)| c).collect()
}

/// Unix second bounds for a year range: from the start of the first year up to the start of the year after the last.
pub fn year_bounds(range: &YearRange) -> (Option<i64>, Option<i64>) {
    let start = |y: i32| chrono::NaiveDate::from_ymd_opt(y, 1, 1).and_then(|d| d.and_hms_opt(0, 0, 0)).map(|d| d.and_utc().timestamp());
    (range.min.and_then(start), range.max.and_then(|y| start(y + 1)))
}

/// A release date inside the bounds. An unknown date only passes when there are no bounds.
pub fn in_range(released: Option<i64>, bounds: (Option<i64>, Option<i64>)) -> bool {
    match released {
        None => bounds == (None, None),
        Some(r) => bounds.0.map_or(true, |lo| r >= lo) && bounds.1.map_or(true, |hi| r < hi),
    }
}

/// A game counts as new when it releases within this many seconds before now, or later.
pub const RECENT_SECS: i64 = 365 * 24 * 60 * 60;

/// Series the library already has are left out of recommendations except for new or upcoming
/// entries. Unknown release dates count as upcoming.
pub fn keep_despite_series(owned_collections: &HashSet<i64>, collections: &[i64], released: Option<i64>, now: i64) -> bool {
    if !collections.iter().any(|c| owned_collections.contains(c)) {
        return true;
    }
    released.map_or(true, |r| r >= now - RECENT_SECS)
}

/// A stable fingerprint of the library inputs, used to notice when the library changed.
pub fn signature(sources: &[Source]) -> String {
    let mut parts: Vec<(i64, i64)> = sources.iter().map(|s| (s.id, s.rating)).collect();
    parts.sort();
    let mut h: u64 = 0xcbf29ce484222325;
    for (id, r) in parts {
        for b in format!("{id}:{r};").bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    format!("{h:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(id: i64, rating: i64) -> Source {
        Source { id, title: format!("g{id}"), rating }
    }

    fn meta(id: i64, similar: &[i64], tags: &[i64]) -> SourceMeta {
        SourceMeta { id, similar: similar.to_vec(), tags: tags.to_vec(), collections: Vec::new() }
    }

    fn cand(id: i64, tags: &[i64], count: i64) -> Candidate {
        Candidate { id, tags: tags.to_vec(), rating_count: count }
    }

    #[test]
    fn weights_follow_rating() {
        assert_eq!(weight(10), 1.0);
        assert_eq!(weight(5), 0.0);
        assert!(weight(2) < 0.0);
        assert_eq!(weight(0), 0.3);
    }

    #[test]
    fn disliked_games_do_not_attract_similar_games() {
        let p = build_profile(&[src(1, 9), src(2, 2)], &[meta(1, &[10], &[5]), meta(2, &[20], &[6])]);
        assert!(p.similar.contains_key(&10));
        assert!(!p.similar.contains_key(&20));
        assert!(p.affinity[&5] > 0.0 && p.affinity[&6] < 0.0);
        assert_eq!(p.top_tags(5), vec![5]);
    }

    #[test]
    fn similar_links_outrank_tags_and_stronger_ratings_win() {
        let p = build_profile(&[src(1, 10), src(2, 6)], &[meta(1, &[10], &[5]), meta(2, &[11], &[5])]);
        let a = p.score(&cand(10, &[5], 100));
        let b = p.score(&cand(11, &[5], 100));
        let tags_only = p.score(&cand(12, &[5], 100));
        assert!(a > b && b > tags_only);
        assert_eq!(p.because(10), vec![1]);
    }

    #[test]
    fn shortlist_drops_owned_and_dedupes() {
        let p = build_profile(&[src(1, 10)], &[meta(1, &[10, 11], &[5])]);
        let owned: HashSet<i64> = [11].into_iter().collect();
        let out = shortlist(&p, vec![vec![cand(10, &[], 0)], vec![cand(10, &[5], 50), cand(11, &[5], 50), cand(12, &[5], 50)]], &owned, 5);
        let ids: Vec<i64> = out.iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![10, 12]);
    }

    #[test]
    fn owned_series_only_lets_new_entries_through() {
        let owned: HashSet<i64> = [7].into_iter().collect();
        let now = 1_700_000_000;
        let year = RECENT_SECS;
        assert!(keep_despite_series(&owned, &[9], Some(now - 5 * year), now));
        assert!(!keep_despite_series(&owned, &[7, 9], Some(now - 5 * year), now));
        assert!(keep_despite_series(&owned, &[7], Some(now - year / 2), now));
        assert!(keep_despite_series(&owned, &[7], Some(now + year), now));
        assert!(keep_despite_series(&owned, &[7], None, now));
        assert!(keep_despite_series(&owned, &[], Some(now - 5 * year), now));
    }

    #[test]
    fn year_ranges_bound_release_dates() {
        let b = year_bounds(&YearRange { min: Some(2020), max: Some(2025) });
        assert!(in_range(Some(1_577_836_800), b)); // 2020-01-01
        assert!(in_range(Some(1_767_225_599), b)); // 2025-12-31
        assert!(!in_range(Some(1_767_225_600), b)); // 2026-01-01
        assert!(!in_range(Some(1_577_836_799), b));
        assert!(!in_range(None, b));
        let open = year_bounds(&YearRange { min: None, max: Some(2000) });
        assert!(in_range(Some(0), open) && !in_range(Some(978_307_200), open));
        assert!(in_range(None, year_bounds(&YearRange::default())));
    }

    #[test]
    fn signature_ignores_order_and_tracks_ratings() {
        assert_eq!(signature(&[src(1, 5), src(2, 7)]), signature(&[src(2, 7), src(1, 5)]));
        assert_ne!(signature(&[src(1, 5)]), signature(&[src(1, 6)]));
    }
}
