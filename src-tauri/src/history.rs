//! Change detection for refreshes, and the stored history of detected changes.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Local, NaiveDate};
use rusqlite::{params, Connection, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::AppResult;
use crate::models::{EpisodeData, Item, ItemData};

/// Newest history rows kept.
const MAX_ROWS: i64 = 1000;

pub const TABLE_SQL: &str = "CREATE TABLE IF NOT EXISTS history (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    category   TEXT NOT NULL,
    item_id    INTEGER NOT NULL,
    title      TEXT NOT NULL,
    image_url  TEXT,
    summary    TEXT NOT NULL,
    changes    TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_history_item ON history (category, item_id);";

/// One before/after value. Dates are ISO `YYYY-MM-DD`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeLine {
    pub label: String,
    pub from: Option<String>,
    pub to: Option<String>,
}

/// A group of related line changes with a one-line summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    /// title, release, status, added, removed, shifted, dated, undated or titled.
    pub kind: String,
    pub summary: String,
    pub lines: Vec<ChangeLine>,
}

/// Everything detected for one entry in one refresh.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: i64,
    pub category: String,
    pub item_id: i64,
    pub title: String,
    pub image_url: Option<String>,
    pub summary: String,
    pub changes: Vec<Change>,
    pub created_at: String,
}

/// An episode as stored before a refresh.
#[derive(Debug, Clone)]
pub struct StoredEpisode {
    pub external_id: String,
    pub season: i64,
    pub number: Option<i64>,
    pub name: Option<String>,
    pub airdate: Option<String>,
    pub airstamp: Option<String>,
}

// ---------------------------------------------------------------- diff

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

fn season_name(season: i64) -> String {
    if season == 0 { "Specials".into() } else { format!("Season {season}") }
}

fn nonempty(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

fn is_iso_date(s: &str) -> bool {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

/// Local calendar day an episode airs, preferring the timestamp.
fn air_day(airstamp: &Option<String>, airdate: &Option<String>) -> Option<NaiveDate> {
    if let Some(d) = nonempty(airstamp).and_then(|s| DateTime::parse_from_rfc3339(s).ok()) {
        return Some(d.with_timezone(&Local).date_naive());
    }
    nonempty(airdate).and_then(|s| s.get(0..10)).and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
}

fn ep_label(season: i64, number: Option<i64>, name: &Option<String>) -> String {
    let code = match number {
        Some(n) => format!("S{season:02}E{n:02}"),
        None => format!("S{season:02}"),
    };
    match nonempty(name) {
        Some(n) => format!("{code} · {n}"),
        None => code,
    }
}

fn is_placeholder_name(name: &Option<String>) -> bool {
    match nonempty(name) {
        None => true,
        Some(n) => n.eq_ignore_ascii_case("tba") || n.eq_ignore_ascii_case("tbd"),
    }
}

/// Display text for a release date: the ISO date for day precision, otherwise the provider's label.
fn release_text(date: &Option<String>, extra: &Value) -> Option<String> {
    let date = nonempty(date)?;
    if extra["releasePrecision"].as_str().unwrap_or("day") == "day" {
        return Some(date.to_string());
    }
    match extra["releaseLabel"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        Some(label) => Some(label.to_string()),
        None => Some(date.to_string()),
    }
}

fn item_changes(before: &Item, after: &ItemData, out: &mut Vec<Change>) {
    if before.title != after.title {
        out.push(Change {
            kind: "title".into(),
            summary: format!("Renamed to \u{201c}{}\u{201d}", after.title),
            lines: vec![ChangeLine { label: "Title".into(), from: Some(before.title.clone()), to: Some(after.title.clone()) }],
        });
    }

    let old = release_text(&before.release_date, &before.extra);
    let new = release_text(&after.release_date, &after.extra);
    if old != new {
        let delta = match (old.as_deref().and_then(parse_day), new.as_deref().and_then(parse_day)) {
            (Some(a), Some(b)) => Some((b - a).num_days()),
            _ => None,
        };
        let summary = match (&old, &new, delta) {
            (_, _, Some(d)) if d > 0 => format!("Release date pushed back {}", plural(d as usize, "day")),
            (_, _, Some(d)) => format!("Release date moved up {}", plural(d.unsigned_abs() as usize, "day")),
            (None, Some(t), None) if !is_iso_date(t) => format!("Release date set to {t}"),
            (None, Some(_), None) => "Release date announced".into(),
            (Some(_), None, None) => "Release date is now TBD".into(),
            (_, Some(t), None) if !is_iso_date(t) => format!("Release date changed to {t}"),
            _ => "Release date changed".into(),
        };
        out.push(Change {
            kind: "release".into(),
            summary,
            lines: vec![ChangeLine { label: "Release date".into(), from: old, to: new }],
        });
    }

    if before.status != after.status {
        let summary = match nonempty(&after.status) {
            Some(s) => format!("Status changed to {s}"),
            None => "Status cleared".into(),
        };
        out.push(Change {
            kind: "status".into(),
            summary,
            lines: vec![ChangeLine { label: "Status".into(), from: before.status.clone(), to: after.status.clone() }],
        });
    }
}

fn parse_day(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

/// For each incoming episode, the index of the stored episode it updates.
/// Episodes match by provider id first, then by season and number when the id changed.
pub fn match_episodes(old: &[StoredEpisode], incoming: &[EpisodeData]) -> Vec<Option<usize>> {
    let by_id: HashMap<&str, usize> = old.iter().enumerate().map(|(i, e)| (e.external_id.as_str(), i)).collect();
    let mut result: Vec<Option<usize>> = incoming.iter().map(|e| by_id.get(e.external_id.as_str()).copied()).collect();

    let mut used = vec![false; old.len()];
    for j in result.iter().flatten() {
        used[*j] = true;
    }
    let mut old_slots: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (j, e) in old.iter().enumerate().filter(|(j, _)| !used[*j]) {
        if let Some(n) = e.number {
            old_slots.entry((e.season, n)).or_default().push(j);
        }
    }
    let mut new_slots: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, e) in incoming.iter().enumerate().filter(|(i, _)| result[*i].is_none()) {
        if let Some(n) = e.number {
            new_slots.entry((e.season, n)).or_default().push(i);
        }
    }
    for (key, news) in new_slots {
        if let Some(olds) = old_slots.get(&key) {
            if olds.len() == 1 && news.len() == 1 {
                result[news[0]] = Some(olds[0]);
            }
        }
    }
    result
}

/// Episode-level changes, mirroring how `db::sync_episodes` applies a refresh.
fn episode_changes(before: &[StoredEpisode], incoming: &[EpisodeData], today: NaiveDate, out: &mut Vec<Change>) {
    if incoming.is_empty() {
        return;
    }
    let matches = match_episodes(before, incoming);
    let mut matched_old = vec![false; before.len()];
    for j in matches.iter().flatten() {
        matched_old[*j] = true;
    }

    let mut added: Vec<&EpisodeData> = incoming.iter().zip(&matches).filter(|(_, m)| m.is_none()).map(|(e, _)| e).collect();
    added.sort_by_key(|e| (e.season, e.number));
    let mut removed: Vec<&StoredEpisode> = before.iter().zip(&matched_old).filter(|(_, m)| !**m).map(|(e, _)| e).collect();
    removed.sort_by_key(|e| (e.season, e.number));

    // Per season: (episode order key, line, day shift) for each kind of air date change.
    let mut shifted: BTreeMap<i64, Vec<(Option<i64>, ChangeLine, i64)>> = BTreeMap::new();
    let mut dated: BTreeMap<i64, Vec<(Option<i64>, ChangeLine)>> = BTreeMap::new();
    let mut undated: BTreeMap<i64, Vec<(Option<i64>, ChangeLine)>> = BTreeMap::new();
    let mut titled: BTreeMap<i64, Vec<(Option<i64>, ChangeLine)>> = BTreeMap::new();

    for (e, m) in incoming.iter().zip(&matches) {
        let Some(o) = m.map(|j| &before[j]) else { continue };
        let (od, nd) = (air_day(&o.airstamp, &o.airdate), air_day(&e.airstamp, &e.airdate));
        let label = ep_label(e.season, e.number, &e.name);
        let day_text = |d: Option<NaiveDate>| d.map(|d| d.format("%Y-%m-%d").to_string());
        if od != nd {
            let both_past = matches!((od, nd), (Some(a), Some(b)) if a < today && b < today);
            if !both_past {
                let line = ChangeLine { label: label.clone(), from: day_text(od), to: day_text(nd) };
                match (od, nd) {
                    (Some(a), Some(b)) => shifted.entry(e.season).or_default().push((e.number, line, (b - a).num_days())),
                    (None, Some(_)) => dated.entry(e.season).or_default().push((e.number, line)),
                    _ => undated.entry(e.season).or_default().push((e.number, line)),
                }
            }
        }
        if is_placeholder_name(&o.name) && !is_placeholder_name(&e.name) {
            let line = ChangeLine { label: ep_label(e.season, e.number, &None), from: o.name.clone(), to: e.name.clone() };
            titled.entry(e.season).or_default().push((e.number, line));
        }
    }

    if !added.is_empty() {
        let seasons: HashSet<i64> = added.iter().map(|e| e.season).collect();
        let summary = match seasons.len() {
            1 => format!("{} added to {}", plural(added.len(), "new episode"), season_name(added[0].season)),
            n => format!("{} added across {}", plural(added.len(), "new episode"), plural(n, "season")),
        };
        let lines = added
            .iter()
            .map(|e| ChangeLine {
                label: ep_label(e.season, e.number, &e.name),
                from: None,
                to: air_day(&e.airstamp, &e.airdate).map(|d| d.format("%Y-%m-%d").to_string()),
            })
            .collect();
        out.push(Change { kind: "added".into(), summary, lines });
    }

    if !removed.is_empty() {
        let lines = removed
            .iter()
            .map(|e| ChangeLine {
                label: ep_label(e.season, e.number, &e.name),
                from: air_day(&e.airstamp, &e.airdate).map(|d| d.format("%Y-%m-%d").to_string()),
                to: None,
            })
            .collect();
        out.push(Change { kind: "removed".into(), summary: format!("{} removed", plural(removed.len(), "episode")), lines });
    }

    for (season, mut rows) in shifted {
        rows.sort_by_key(|r| r.0);
        let n = rows.len();
        let first = rows[0].2;
        let summary = if rows.iter().all(|r| r.2 == first) {
            let dir = if first > 0 { "pushed back" } else { "moved up" };
            format!("{}: {} {dir} {}", season_name(season), plural(n, "episode"), plural(first.unsigned_abs() as usize, "day"))
        } else {
            format!("{}: {} rescheduled", season_name(season), plural(n, "episode"))
        };
        out.push(Change { kind: "shifted".into(), summary, lines: rows.into_iter().map(|r| r.1).collect() });
    }
    let mut simple = |groups: BTreeMap<i64, Vec<(Option<i64>, ChangeLine)>>, kind: &str, text: &dyn Fn(usize) -> String| {
        for (season, mut rows) in groups {
            rows.sort_by_key(|r| r.0);
            out.push(Change {
                kind: kind.into(),
                summary: format!("{}: {}", season_name(season), text(rows.len())),
                lines: rows.into_iter().map(|r| r.1).collect(),
            });
        }
    };
    simple(dated, "dated", &|n| format!("{} got an air date", plural(n, "episode")));
    simple(undated, "undated", &|n| format!("{} lost the air date and are now TBA", plural(n, "episode")));
    simple(titled, "titled", &|n| format!("{} announced", plural(n, "episode title")));
}

/// Changes a refresh would make to `before`, given the fresh provider data.
pub fn diff(before: &Item, has_status: bool, before_eps: &[StoredEpisode], after: &ItemData, today: NaiveDate) -> Vec<Change> {
    let mut out = Vec::new();
    let mut item = after.clone();
    if !has_status {
        item.status = before.status.clone();
    }
    item_changes(before, &item, &mut out);
    if let Some(eps) = &after.episodes {
        episode_changes(before_eps, eps, today, &mut out);
    }
    out
}

/// One-line summary of all changes, for toasts and list rows.
pub fn summarize(changes: &[Change]) -> String {
    match changes {
        [] => String::new(),
        [only] => only.summary.clone(),
        [first, rest @ ..] => format!("{} (+{} more)", first.summary, rest.len()),
    }
}

// ---------------------------------------------------------------- storage

pub fn stored_episodes(conn: &Connection, item_id: i64) -> AppResult<Vec<StoredEpisode>> {
    let mut stmt = conn.prepare(
        "SELECT external_id, season, number, name, airdate, airstamp FROM episodes
         WHERE item_id = ?1 AND external_id IS NOT NULL",
    )?;
    let rows = stmt
        .query_map([item_id], |r| {
            Ok(StoredEpisode {
                external_id: r.get(0)?,
                season: r.get(1)?,
                number: r.get(2)?,
                name: r.get(3)?,
                airdate: r.get(4)?,
                airstamp: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

const COLS: &str = "id, category, item_id, title, image_url, summary, changes, created_at";

fn from_row(r: &Row) -> rusqlite::Result<HistoryEntry> {
    let raw: String = r.get(6)?;
    Ok(HistoryEntry {
        id: r.get(0)?,
        category: r.get(1)?,
        item_id: r.get(2)?,
        title: r.get(3)?,
        image_url: r.get(4)?,
        summary: r.get(5)?,
        changes: serde_json::from_str(&raw).unwrap_or_default(),
        created_at: r.get(7)?,
    })
}

pub fn record(
    conn: &Connection,
    category: &str,
    item_id: i64,
    title: &str,
    image_url: Option<&str>,
    changes: &[Change],
) -> AppResult<HistoryEntry> {
    let summary = summarize(changes);
    let created_at = crate::db::now_str();
    conn.execute(
        "INSERT INTO history (category, item_id, title, image_url, summary, changes, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![category, item_id, title, image_url, summary, serde_json::to_string(changes)?, created_at],
    )?;
    let id = conn.last_insert_rowid();
    conn.execute(
        "DELETE FROM history WHERE id NOT IN (SELECT id FROM history ORDER BY id DESC LIMIT ?1)",
        [MAX_ROWS],
    )?;
    get(conn, id)
}

pub fn get(conn: &Connection, id: i64) -> AppResult<HistoryEntry> {
    conn.query_row(&format!("SELECT {COLS} FROM history WHERE id = ?1"), [id], from_row)
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => crate::error::AppError::Msg("History entry not found".into()),
            other => other.into(),
        })
}

pub fn list(conn: &Connection, limit: i64) -> AppResult<Vec<HistoryEntry>> {
    let mut stmt = conn.prepare(&format!("SELECT {COLS} FROM history ORDER BY id DESC LIMIT ?1"))?;
    let rows = stmt.query_map([limit], from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn clear(conn: &Connection) -> AppResult<()> {
    conn.execute("DELETE FROM history", [])?;
    Ok(())
}

pub fn purge_item(conn: &Connection, category: &str, item_id: i64) -> AppResult<()> {
    conn.execute("DELETE FROM history WHERE category = ?1 AND item_id = ?2", params![category, item_id])?;
    Ok(())
}

/// Drops history for every item of a series. Call before the items are deleted.
pub fn purge_series_items(conn: &Connection, category: &str, item_table: &str, series_id: i64) -> AppResult<()> {
    conn.execute(
        &format!("DELETE FROM history WHERE category = ?1 AND item_id IN (SELECT id FROM {item_table} WHERE series_id = ?2)"),
        params![category, series_id],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item(title: &str, release: Option<&str>, status: Option<&str>) -> Item {
        Item {
            id: 1,
            category: "tv".into(),
            section: "active".into(),
            source: "tvmaze".into(),
            external_id: Some("1".into()),
            title: title.into(),
            subtitle: None,
            summary: None,
            image_url: None,
            release_date: release.map(String::from),
            status: status.map(String::from),
            extra: json!({}),
            rating: 0,
            added_at: String::new(),
            updated_at: String::new(),
            last_refreshed: None,
            series_id: None,
            series_title: None,
            series_position: None,
            completed_at: None,
            sort_order: 0,
            tv: None,
        }
    }

    fn data(title: &str, release: Option<&str>, status: Option<&str>, eps: Option<Vec<EpisodeData>>) -> ItemData {
        ItemData {
            title: title.into(),
            subtitle: None,
            summary: None,
            image_url: None,
            release_date: release.map(String::from),
            status: status.map(String::from),
            extra: json!({}),
            episodes: eps,
        }
    }

    fn stored(id: &str, season: i64, number: i64, name: &str, date: &str) -> StoredEpisode {
        StoredEpisode {
            external_id: id.into(),
            season,
            number: Some(number),
            name: Some(name.into()),
            airdate: Some(date.into()),
            airstamp: None,
        }
    }

    fn ep(id: &str, season: i64, number: i64, name: &str, date: &str) -> EpisodeData {
        EpisodeData {
            external_id: id.into(),
            season,
            number: Some(number),
            name: Some(name.into()),
            airdate: if date.is_empty() { None } else { Some(date.into()) },
            airstamp: None,
            runtime: None,
            summary: None,
            image_url: None,
        }
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()
    }

    #[test]
    fn no_changes_is_empty() {
        let before = [stored("a", 1, 1, "Pilot", "2027-01-01")];
        let after = data("Show", None, None, Some(vec![ep("a", 1, 1, "Pilot", "2027-01-01")]));
        assert!(diff(&item("Show", None, None), true, &before, &after, today()).is_empty());
    }

    #[test]
    fn season_pushed_back_is_one_change() {
        let before: Vec<_> = (1..=8).map(|n| stored(&format!("e{n}"), 2, n, "T", &format!("2027-03-{:02}", n))).collect();
        let eps = (1..=8).map(|n| ep(&format!("e{n}"), 2, n, "T", &format!("2027-03-{:02}", n + 7))).collect();
        let c = diff(&item("Show", None, None), true, &before, &data("Show", None, None, Some(eps)), today());
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].kind, "shifted");
        assert_eq!(c[0].summary, "Season 2: 8 episodes pushed back 7 days");
        assert_eq!(c[0].lines.len(), 8);
        assert_eq!(c[0].lines[0].from.as_deref(), Some("2027-03-01"));
        assert_eq!(c[0].lines[0].to.as_deref(), Some("2027-03-08"));
    }

    #[test]
    fn corrections_to_old_episodes_are_ignored() {
        let before = [stored("a", 1, 1, "Pilot", "2020-01-01")];
        let after = data("Show", None, None, Some(vec![ep("a", 1, 1, "Pilot", "2020-01-02")]));
        assert!(diff(&item("Show", None, None), true, &before, &after, today()).is_empty());
    }

    #[test]
    fn new_episodes_titles_and_dates() {
        let before = [
            StoredEpisode { name: Some("TBA".into()), ..stored("a", 3, 1, "x", "") },
            StoredEpisode { airdate: None, ..stored("b", 3, 2, "Two", "") },
        ];
        let eps = vec![
            ep("a", 3, 1, "Premiere", ""),
            ep("b", 3, 2, "Two", "2027-05-05"),
            ep("c", 3, 3, "Three", "2027-05-12"),
        ];
        let c = diff(&item("Show", None, None), true, &before, &data("Show", None, None, Some(eps)), today());
        let kinds: Vec<_> = c.iter().map(|c| c.kind.as_str()).collect();
        assert_eq!(kinds, ["added", "dated", "titled"]);
        assert_eq!(c[0].summary, "1 new episode added to Season 3");
        assert_eq!(c[1].summary, "Season 3: 1 episode got an air date");
        assert_eq!(c[2].summary, "Season 3: 1 episode title announced");
    }

    #[test]
    fn removed_episodes_only_when_provider_returns_some() {
        let before = [stored("a", 1, 1, "Pilot", "2027-01-01")];
        let none = data("Show", None, None, Some(vec![]));
        assert!(diff(&item("Show", None, None), true, &before, &none, today()).is_empty());
        let some = data("Show", None, None, Some(vec![ep("b", 1, 2, "Two", "2027-01-08")]));
        let kinds: Vec<_> = diff(&item("Show", None, None), true, &before, &some, today())
            .iter()
            .map(|c| c.kind.clone())
            .collect();
        assert_eq!(kinds, ["added", "removed"]);
    }

    #[test]
    fn release_date_and_status() {
        let c = diff(
            &item("Game", Some("2027-03-01"), Some("Beta")),
            true,
            &[],
            &data("Game", Some("2027-03-15"), Some("Released"), None),
            today(),
        );
        assert_eq!(c[0].summary, "Release date pushed back 14 days");
        assert_eq!(c[1].summary, "Status changed to Released");
        let c = diff(&item("Game", Some("2027-03-15"), None), true, &[], &data("Game", Some("2027-03-01"), None, None), today());
        assert_eq!(c[0].summary, "Release date moved up 14 days");
    }

    #[test]
    fn partial_release_dates_use_label() {
        let mut before = item("Game", Some("2027-10-01"), None);
        before.extra = json!({ "releasePrecision": "partial", "releaseLabel": "Q4 2027" });
        let mut after = data("Game", None, None, None);
        after.extra = json!({ "releasePrecision": "tbd" });
        let c = diff(&before, true, &[], &after, today());
        assert_eq!(c[0].summary, "Release date is now TBD");
        assert_eq!(c[0].lines[0].from.as_deref(), Some("Q4 2027"));
    }

    #[test]
    fn status_ignored_for_categories_without_it() {
        let c = diff(&item("Book", None, None), false, &[], &data("Book", None, Some("Whatever"), None), today());
        assert!(c.is_empty());
    }

    #[test]
    fn reissued_episode_ids_match_by_season_and_number() {
        let before: Vec<_> = (1..=8).map(|n| stored(&format!("old{n}"), 1, n, "T", &format!("2027-03-{:02}", n))).collect();
        let eps = (1..=8)
            .map(|n| ep(&format!("new{n}"), 1, n, "T", &format!("2027-03-{:02}", if n == 3 { 20 } else { n })))
            .collect();
        let c = diff(&item("Show", None, None), true, &before, &data("Show", None, None, Some(eps)), today());
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].kind, "shifted");
        assert_eq!(c[0].summary, "Season 1: 1 episode pushed back 17 days");
    }

    #[test]
    fn ambiguous_numbers_are_not_matched() {
        let before = [stored("a", 1, 1, "A", "2027-01-01"), stored("b", 1, 1, "B", "2027-01-08")];
        let after = data("Show", None, None, Some(vec![ep("c", 1, 1, "C", "2027-01-15")]));
        let kinds: Vec<_> = diff(&item("Show", None, None), true, &before, &after, today())
            .iter()
            .map(|c| c.kind.clone())
            .collect();
        assert_eq!(kinds, ["added", "removed"]);
    }

    #[test]
    fn summarize_counts_extra_changes() {
        let mk = |s: &str| Change { kind: "x".into(), summary: s.into(), lines: vec![] };
        assert_eq!(summarize(&[mk("A")]), "A");
        assert_eq!(summarize(&[mk("A"), mk("B"), mk("C")]), "A (+2 more)");
    }

    #[test]
    fn record_list_get_purge_and_prune() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(TABLE_SQL).unwrap();
        let ch = vec![Change { kind: "status".into(), summary: "Status changed to Ended".into(), lines: vec![] }];
        let e = record(&conn, "tv", 7, "Show", None, &ch).unwrap();
        assert_eq!(e.summary, "Status changed to Ended");
        assert_eq!(get(&conn, e.id).unwrap().changes, ch);
        record(&conn, "tv", 8, "Other", None, &ch).unwrap();
        assert_eq!(list(&conn, 10).unwrap().len(), 2);
        assert_eq!(list(&conn, 10).unwrap()[0].item_id, 8);
        purge_item(&conn, "tv", 7).unwrap();
        assert_eq!(list(&conn, 10).unwrap().len(), 1);
        clear(&conn).unwrap();
        assert!(list(&conn, 10).unwrap().is_empty());
        assert!(get(&conn, 1).is_err());
    }
}

#[cfg(test)]
mod refresh_tests {
    //! Runs refresh steps against a real database.
    use crate::history;
    use crate::models::*;
    use crate::db;
    use chrono::NaiveDate;
    use rusqlite::Connection;
    use serde_json::json;

    fn today() -> NaiveDate { NaiveDate::from_ymd_opt(2026, 12, 1).unwrap() }

    fn eps(prefix: &str) -> Vec<EpisodeData> {
        (1..=8).map(|n| EpisodeData {
            external_id: format!("{prefix}{n}"), season: 1, number: Some(n), name: Some(format!("Ep {n}")),
            airdate: Some(format!("2027-03-{:02}", n)), airstamp: Some(format!("2027-03-{:02}T02:00:00+00:00", n)),
            runtime: Some(60), summary: None, image_url: None }).collect()
    }

    fn base(title: &str, release: Option<&str>, status: Option<&str>, extra: serde_json::Value) -> ItemData {
        ItemData { title: title.into(), subtitle: Some("Sub".into()), summary: Some("S".into()), image_url: Some("http://x/i.jpg".into()),
            release_date: release.map(String::from), status: status.map(String::from), extra, episodes: None }
    }

    fn open(name: &str) -> Connection {
        let dir = std::env::temp_dir().join(format!("ms-{}-{}", std::process::id(), name));
        std::fs::create_dir_all(&dir).unwrap();
        db::open(&dir.join("t.db")).unwrap()
    }

    /// Runs the same steps as refresh_one and returns the change kinds and summaries.
    fn refresh(conn: &Connection, cat: &str, id: i64, d: &ItemData) -> Vec<(String, String)> {
        let item = db::get_item(conn, cat, id).unwrap();
        let has_status = db::category_def(cat).unwrap().has_status;
        let before = if d.episodes.is_some() { history::stored_episodes(conn, id).unwrap() } else { vec![] };
        let ch = history::diff(&item, has_status, &before, d, today());
        db::update_item_data(conn, cat, id, d).unwrap();
        if let Some(e) = &d.episodes { db::sync_episodes(conn, id, e).unwrap(); }
        ch.into_iter().map(|c| (c.kind, c.summary)).collect()
    }

    #[test]
    fn unchanged_refresh_is_silent_for_every_category() {
        for (cat, src, has_eps) in [("movie", "tmdb", false), ("tv", "tvmaze", true), ("book", "hardcover", false), ("game", "igdb", false)] {
            let conn = open(&format!("quiet-{cat}"));
            let mut d = base("Title", Some("2027-05-05"), Some("Released"), json!({"facts": [], "genres": ["A"]}));
            if has_eps { d.episodes = Some(eps("e")); }
            let id = db::insert_item(&conn, cat, "active", src, Some("1"), &d).unwrap();
            if let Some(e) = &d.episodes { db::sync_episodes(&conn, id, e).unwrap(); }
            assert!(refresh(&conn, cat, id, &d).is_empty(), "{cat} reported changes on an identical refresh");
            assert!(refresh(&conn, cat, id, &d).is_empty(), "{cat} second refresh");
        }
    }

    #[test]
    fn item_level_changes_for_every_category() {
        for (cat, src) in [("movie", "tmdb"), ("tv", "tvmaze"), ("book", "hardcover"), ("game", "igdb")] {
            let conn = open(&format!("item-{cat}"));
            let d = base("Title", Some("2027-05-05"), Some("In Development"), json!({}));
            let id = db::insert_item(&conn, cat, "active", src, Some("1"), &d).unwrap();
            let mut n = base("New Title", Some("2027-06-05"), Some("Released"), json!({}));
            let got = refresh(&conn, cat, id, &n);
            let kinds: Vec<&str> = got.iter().map(|g| g.0.as_str()).collect();
            let want: Vec<&str> = if cat == "book" { vec!["title", "release"] } else { vec!["title", "release", "status"] };
            assert_eq!(kinds, want, "{cat}");
            assert_eq!(got[1].1, "Release date pushed back 31 days", "{cat}");
            // Back to TBD.
            n.release_date = None;
            n.title = "New Title".into();
            let got = refresh(&conn, cat, id, &n);
            assert!(got.iter().any(|g| g.1 == "Release date is now TBD"), "{cat} {got:?}");
        }
    }

    #[test]
    fn game_partial_dates() {
        let conn = open("partial");
        let d = base("G", Some("2027-10-01"), None, json!({"releasePrecision": "partial", "releaseLabel": "Q4 2027"}));
        let id = db::insert_item(&conn, "game", "todo", "igdb", Some("1"), &d).unwrap();
        assert!(refresh(&conn, "game", id, &d).is_empty());
        let n = base("G", Some("2027-11-12"), None, json!({"releasePrecision": "day"}));
        assert_eq!(refresh(&conn, "game", id, &n)[0].1, "Release date changed");
        let n2 = base("G", Some("2027-11-12"), None, json!({"releasePrecision": "day"}));
        assert!(refresh(&conn, "game", id, &n2).is_empty());
    }

    fn tv_with(prefix: &str, test: &str) -> (Connection, i64) {
        let conn = open(&format!("tv-{test}"));
        let mut d = base("Show", None, Some("Running"), json!({}));
        d.episodes = Some(eps(prefix));
        let id = db::insert_item(&conn, "tv", "active", "tvmaze", Some("1"), &d).unwrap();
        db::sync_episodes(&conn, id, d.episodes.as_ref().unwrap()).unwrap();
        (conn, id)
    }

    #[test]
    fn hand_edited_row_reports_one_date_change() {
        let (conn, id) = tv_with("a", "hand");
        conn.execute("UPDATE episodes SET airdate='2027-04-01', airstamp='2027-04-01T02:00:00+00:00' WHERE item_id=?1 AND number=3", [id]).unwrap();
        let mut d = base("Show", None, Some("Running"), json!({}));
        d.episodes = Some(eps("a"));
        let got = refresh(&conn, "tv", id, &d);
        assert_eq!(got, vec![("shifted".to_string(), "Season 1: 1 episode moved up 29 days".to_string())]);
        assert!(refresh(&conn, "tv", id, &d).is_empty());
    }

    #[test]
    fn reissued_ids_keep_watched_state_and_report_only_real_changes() {
        let (conn, id) = tv_with("a", "reissue");
        conn.execute("UPDATE episodes SET watched=1 WHERE item_id=?1 AND number<=2", [id]).unwrap();
        conn.execute("UPDATE episodes SET airdate='2027-04-01', airstamp='2027-04-01T02:00:00+00:00' WHERE item_id=?1 AND number=3", [id]).unwrap();
        let mut d = base("Show", None, Some("Running"), json!({}));
        d.episodes = Some(eps("b"));
        let got = refresh(&conn, "tv", id, &d);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].0, "shifted");
        let w: i64 = conn.query_row("SELECT COUNT(*) FROM episodes WHERE item_id=?1 AND watched=1", [id], |r| r.get(0)).unwrap();
        let total: i64 = conn.query_row("SELECT COUNT(*) FROM episodes WHERE item_id=?1", [id], |r| r.get(0)).unwrap();
        let ids: i64 = conn.query_row("SELECT COUNT(*) FROM episodes WHERE item_id=?1 AND external_id LIKE 'b%'", [id], |r| r.get(0)).unwrap();
        assert_eq!((w, total, ids), (2, 8, 8));
    }

    #[test]
    fn new_season_and_schedule_changes() {
        let (conn, id) = tv_with("a", "season");
        let mut e = eps("a");
        for x in e.iter_mut().skip(4) { x.airdate = x.airdate.as_ref().map(|d| d.replace("2027-03", "2027-04")); x.airstamp = x.airstamp.as_ref().map(|d| d.replace("2027-03", "2027-04")); }
        e.push(EpisodeData { external_id: "z1".into(), season: 2, number: Some(1), name: None, airdate: None, airstamp: None, runtime: None, summary: None, image_url: None });
        let mut d = base("Show", None, Some("Ended"), json!({}));
        d.episodes = Some(e);
        let got = refresh(&conn, "tv", id, &d);
        let kinds: Vec<&str> = got.iter().map(|g| g.0.as_str()).collect();
        assert_eq!(kinds, ["status", "added", "shifted"], "{got:?}");
        assert_eq!(got[2].1, "Season 1: 4 episodes pushed back 31 days");
    }

}
