//! Saved TMDB candidates for movie and TV discovery. Ranking runs locally, so the lists can be
//! re-ranked as the library changes without asking TMDB again. Each library title's
//! recommendations are kept for a couple of weeks, since they barely change. The genre discover
//! pages are kept for a few days.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::api::tmdb::Listing;
use crate::models::YearRange;

/// How long a title's TMDB recommendations are reused.
pub const SEED_TTL_SECS: i64 = 14 * 24 * 60 * 60;
/// How long the genre discover pages are reused.
pub const DISCOVER_TTL_SECS: i64 = 5 * 24 * 60 * 60;
/// Saved pools of another version are dropped.
const VERSION: u32 = 1;

pub fn settings_key(category: &str) -> String {
    format!("discover_pool_{category}")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeedRecs {
    /// Unix second of the fetch.
    pub fetched: i64,
    /// Recommended TMDB ids, best first.
    pub ids: Vec<i64>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Pool {
    #[serde(default)]
    version: u32,
    /// The release years the discover pages were fetched for.
    #[serde(default)]
    pub years: YearRange,
    /// Unix second of the discover page fetch, 0 when never fetched.
    #[serde(default)]
    pub discovered_at: i64,
    /// Ids from the genre discover pages, in fetch order.
    #[serde(default)]
    pub discovered: Vec<i64>,
    /// TMDB recommendations per library title (TMDB id).
    #[serde(default)]
    pub seeds: HashMap<i64, SeedRecs>,
    /// Every listing referred to above.
    #[serde(default)]
    pub listings: HashMap<i64, Listing>,
}

impl Pool {
    pub fn parse(raw: Option<&str>) -> Self {
        raw.and_then(|s| serde_json::from_str::<Pool>(s).ok()).filter(|p| p.version == VERSION).unwrap_or_default()
    }

    pub fn to_json(&self) -> String {
        let mut out = serde_json::json!(self);
        out["version"] = VERSION.into();
        out.to_string()
    }

    /// The discover pages need fetching: never fetched, fetched for other years, or too old.
    pub fn discover_stale(&self, years: &YearRange, now: i64) -> bool {
        self.discovered_at == 0 || self.years != *years || now - self.discovered_at >= DISCOVER_TTL_SECS
    }

    pub fn seed_stale(&self, id: i64, now: i64) -> bool {
        self.seeds.get(&id).map_or(true, |s| now - s.fetched >= SEED_TTL_SECS)
    }

    pub fn set_seed(&mut self, id: i64, list: Vec<Listing>, now: i64) {
        let ids = list.iter().map(|l| l.id).collect();
        for l in list {
            self.listings.insert(l.id, l);
        }
        self.seeds.insert(id, SeedRecs { fetched: now, ids });
    }

    pub fn set_discovered(&mut self, list: Vec<Listing>, years: &YearRange, now: i64) {
        self.discovered = list.iter().map(|l| l.id).collect();
        for l in list {
            self.listings.insert(l.id, l);
        }
        self.years = years.clone();
        self.discovered_at = now;
    }

    /// Saved recommendations of the given library titles.
    pub fn similar_for(&self, library: &[i64]) -> HashMap<i64, Vec<i64>> {
        library.iter().filter_map(|id| self.seeds.get(id).map(|s| (*id, s.ids.clone()))).collect()
    }

    /// Drops titles that left the library and listings nothing refers to any more.
    pub fn prune(&mut self, library: &HashSet<i64>) {
        self.seeds.retain(|id, _| library.contains(id));
        let used: HashSet<i64> =
            self.discovered.iter().copied().chain(self.seeds.values().flat_map(|s| s.ids.iter().copied())).collect();
        self.listings.retain(|id, _| used.contains(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(id: i64) -> Listing {
        Listing {
            id,
            title: format!("t{id}"),
            summary: None,
            image_url: None,
            release_date: None,
            genre_ids: vec![18],
            vote_average: 7.0,
            vote_count: 100,
        }
    }

    #[test]
    fn seeds_expire_and_refresh() {
        let mut p = Pool::default();
        assert!(p.seed_stale(1, 0));
        p.set_seed(1, vec![listing(10), listing(11)], 100);
        assert!(!p.seed_stale(1, 100 + SEED_TTL_SECS - 1));
        assert!(p.seed_stale(1, 100 + SEED_TTL_SECS));
        assert_eq!(p.similar_for(&[1, 2]), [(1, vec![10, 11])].into_iter().collect());
    }

    #[test]
    fn discover_pages_go_stale_with_age_or_other_years() {
        let mut p = Pool::default();
        let years = YearRange::default();
        assert!(p.discover_stale(&years, 0));
        p.set_discovered(vec![listing(5)], &years, 100);
        assert!(!p.discover_stale(&years, 100 + DISCOVER_TTL_SECS - 1));
        assert!(p.discover_stale(&years, 100 + DISCOVER_TTL_SECS));
        assert!(p.discover_stale(&YearRange { min: Some(2000), max: None }, 101));
    }

    #[test]
    fn prune_drops_departed_titles_and_orphan_listings() {
        let mut p = Pool::default();
        p.set_seed(1, vec![listing(10), listing(11)], 0);
        p.set_seed(2, vec![listing(11), listing(12)], 0);
        p.set_discovered(vec![listing(20)], &YearRange::default(), 0);
        p.prune(&[2].into_iter().collect());
        assert!(!p.seeds.contains_key(&1));
        let mut ids: Vec<i64> = p.listings.keys().copied().collect();
        ids.sort();
        assert_eq!(ids, vec![11, 12, 20]);
    }

    #[test]
    fn round_trips_and_drops_other_versions() {
        let mut p = Pool::default();
        p.set_seed(1, vec![listing(10)], 5);
        let back = Pool::parse(Some(&p.to_json()));
        assert!(!back.seed_stale(1, 5));
        assert_eq!(back.listings[&10].title, "t10");
        assert!(Pool::parse(Some(r#"{"version":99,"discovered_at":5}"#)).discovered_at == 0);
        assert!(Pool::parse(Some("junk")).seeds.is_empty());
    }
}
