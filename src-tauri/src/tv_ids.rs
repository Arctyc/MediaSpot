//! Remembered matches between TVMaze show ids (what the library stores) and TMDB TV ids (what TV
//! discovery ranks with). Matches never change, so found ones are kept for good. A show that could
//! not be matched is retried after a while, since the providers keep adding cross-references.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// Settings key the map is saved under.
pub const SETTINGS_KEY: &str = "tv_id_map";
/// How long a failed match is trusted before it is looked up again.
pub const MISS_RETRY_SECS: i64 = 30 * 24 * 60 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// The matching id on the other provider, `None` when there is none.
    pub id: Option<i64>,
    /// Unix second of the lookup.
    pub checked: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IdMap {
    #[serde(default)]
    tvmaze_to_tmdb: HashMap<i64, Entry>,
    #[serde(default)]
    tmdb_to_tvmaze: HashMap<i64, Entry>,
}

fn known(e: Option<&Entry>, now: i64) -> Option<Option<i64>> {
    let e = e?;
    (e.id.is_some() || now - e.checked < MISS_RETRY_SECS).then_some(e.id)
}

impl IdMap {
    pub fn parse(raw: Option<&str>) -> Self {
        raw.and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }

    /// `Some(match)` when the TVMaze show was looked up and the answer is still trusted.
    pub fn tmdb_of(&self, tvmaze: i64, now: i64) -> Option<Option<i64>> {
        known(self.tvmaze_to_tmdb.get(&tvmaze), now)
    }

    /// `Some(match)` when the TMDB show was looked up and the answer is still trusted.
    pub fn tvmaze_of(&self, tmdb: i64, now: i64) -> Option<Option<i64>> {
        known(self.tmdb_to_tvmaze.get(&tmdb), now)
    }

    /// Records a lookup that started from a TVMaze id. A match is recorded both ways.
    pub fn set_from_tvmaze(&mut self, tvmaze: i64, tmdb: Option<i64>, now: i64) {
        self.tvmaze_to_tmdb.insert(tvmaze, Entry { id: tmdb, checked: now });
        if let Some(t) = tmdb {
            self.tmdb_to_tvmaze.insert(t, Entry { id: Some(tvmaze), checked: now });
        }
    }

    /// Records a lookup that started from a TMDB id. A match is recorded both ways.
    pub fn set_from_tmdb(&mut self, tmdb: i64, tvmaze: Option<i64>, now: i64) {
        self.tmdb_to_tvmaze.insert(tmdb, Entry { id: tvmaze, checked: now });
        if let Some(m) = tvmaze {
            self.tvmaze_to_tmdb.insert(m, Entry { id: Some(tmdb), checked: now });
        }
    }

    /// Takes in another map's entries, keeping the newer answer where both have one. Used when
    /// saving, so lookups saved meanwhile by someone else are not lost.
    pub fn merge_from(&mut self, other: IdMap) {
        fn merge(into: &mut HashMap<i64, Entry>, from: HashMap<i64, Entry>) {
            for (k, e) in from {
                if into.get(&k).map_or(true, |mine| e.checked > mine.checked) {
                    into.insert(k, e);
                }
            }
        }
        merge(&mut self.tvmaze_to_tmdb, other.tvmaze_to_tmdb);
        merge(&mut self.tmdb_to_tvmaze, other.tmdb_to_tvmaze);
    }

    /// Re-keys values held by TVMaze id onto the matching TMDB ids, dropping unmatched ones.
    pub fn to_tmdb_keys<V: Clone>(&self, by_tvmaze: &HashMap<i64, V>, now: i64) -> HashMap<i64, V> {
        by_tvmaze
            .iter()
            .filter_map(|(m, v)| self.tmdb_of(*m, now).flatten().map(|t| (t, v.clone())))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_are_kept_both_ways_and_for_good() {
        let mut m = IdMap::default();
        m.set_from_tvmaze(82, Some(1399), 0);
        m.set_from_tmdb(66732, Some(2993), 0);
        let later = 10 * MISS_RETRY_SECS;
        assert_eq!(m.tmdb_of(82, later), Some(Some(1399)));
        assert_eq!(m.tvmaze_of(1399, later), Some(Some(82)));
        assert_eq!(m.tvmaze_of(66732, later), Some(Some(2993)));
        assert_eq!(m.tmdb_of(2993, later), Some(Some(66732)));
        assert_eq!(m.tmdb_of(1, later), None);
    }

    #[test]
    fn misses_expire() {
        let mut m = IdMap::default();
        m.set_from_tmdb(5, None, 100);
        assert_eq!(m.tvmaze_of(5, 100 + MISS_RETRY_SECS - 1), Some(None));
        assert_eq!(m.tvmaze_of(5, 100 + MISS_RETRY_SECS), None);
    }

    #[test]
    fn survives_a_round_trip_and_bad_input() {
        let mut m = IdMap::default();
        m.set_from_tvmaze(1, Some(2), 3);
        let back = IdMap::parse(Some(&m.to_json()));
        assert_eq!(back.tmdb_of(1, 3), Some(Some(2)));
        assert_eq!(IdMap::parse(Some("not json")).tmdb_of(1, 3), None);
        assert_eq!(IdMap::parse(None).tvmaze_of(2, 3), None);
    }

    #[test]
    fn merge_keeps_the_newer_answer() {
        let mut mine = IdMap::default();
        mine.set_from_tvmaze(1, None, 10);
        mine.set_from_tvmaze(2, Some(20), 10);
        let mut theirs = IdMap::default();
        theirs.set_from_tvmaze(1, Some(11), 20);
        theirs.set_from_tvmaze(2, None, 5);
        theirs.set_from_tmdb(30, Some(3), 5);
        mine.merge_from(theirs);
        assert_eq!(mine.tmdb_of(1, 20), Some(Some(11)));
        assert_eq!(mine.tmdb_of(2, 20), Some(Some(20)));
        assert_eq!(mine.tvmaze_of(30, 20), Some(Some(3)));
    }

    #[test]
    fn rekeys_onto_tmdb_ids() {
        let mut m = IdMap::default();
        m.set_from_tvmaze(1, Some(10), 0);
        m.set_from_tvmaze(2, None, 0);
        let by_tvmaze: HashMap<i64, &str> = [(1, "a"), (2, "b"), (3, "c")].into_iter().collect();
        let out = m.to_tmdb_keys(&by_tvmaze, 0);
        assert_eq!(out.len(), 1);
        assert_eq!(out[&10], "a");
    }
}
