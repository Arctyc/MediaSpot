use chrono::{DateTime, Duration as ChronoDuration, Local, NaiveDate, Utc};
use tauri::{AppHandle, Emitter, State};

use crate::api::{self, hardcover, igdb, tmdb, tvmaze};
use crate::db;
use crate::discover;
use crate::error::{err, AppResult};
use crate::history::{self, HistoryEntry};
use crate::models::*;
use crate::series;
use crate::tmdb_pool;
use crate::tv_ids;
use crate::AppState;

fn check_category(c: &str) -> AppResult<()> {
    match c {
        "movie" | "tv" | "book" | "game" => Ok(()),
        _ => err(format!("Unknown category '{c}'")),
    }
}

fn check_section(category: &str, section: &str) -> AppResult<()> {
    if db::category_def(category)?.sections.contains(&section) {
        Ok(())
    } else {
        err(format!("Unknown section '{section}' for {category}"))
    }
}

fn clean(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

async fn fetch_details(state: &AppState, category: &str, source: &str, external_id: &str) -> AppResult<ItemData> {
    let settings = state.with_db(db::load_settings)?;
    match (category, source) {
        ("movie", "tmdb") => tmdb::details(&state.http, &settings.tmdb_key, external_id).await,
        ("tv", "tvmaze") => tvmaze::details(&state.http, external_id).await,
        ("book", "hardcover") => hardcover::details(&state.http, &settings.hardcover_token, external_id).await,
        ("game", "igdb") => igdb::details(state, &settings, external_id).await,
        _ => err(format!("No online source available for {category}/{source}")),
    }
}

/// How long previewed details are reused. Long enough to save calls when coming back to a pick,
/// short enough that a running show's episodes stay current.
const PREVIEW_DETAILS_TTL: i64 = 7 * 24 * 60 * 60;
/// Saved details are used to add an entry only when this fresh, so the library starts current.
const ADD_DETAILS_MAX_AGE: i64 = 24 * 60 * 60;
/// A trailer that was not found is looked for again after this long. Found ones are kept for good.
const TRAILER_MISS_RETRY: i64 = 7 * 24 * 60 * 60;

fn preview_key(kind: &str, category: &str, source: &str, external_id: &str) -> String {
    format!("{kind}:{category}:{source}:{}", external_id.trim())
}

/// Provider details, reused when saved within `max_age` seconds, else fetched and saved.
async fn fetch_details_cached(state: &AppState, category: &str, source: &str, external_id: &str, max_age: i64) -> AppResult<ItemData> {
    let key = preview_key("details", category, source, external_id);
    let now = Utc::now().timestamp();
    let saved = state.with_db(|c| db::get_cached(c, &key))?;
    if let Some((json, _)) = saved.filter(|(_, at)| now - at < max_age) {
        if let Ok(d) = serde_json::from_str::<ItemData>(&json) {
            return Ok(d);
        }
    }
    let d = fetch_details(state, category, source, external_id).await?;
    if let Ok(json) = serde_json::to_string(&d) {
        state.with_db(|c| db::put_cached(c, &key, &json, now))?;
    }
    Ok(d)
}

/// A saved trailer lookup for an entry: `Some(Some(id))` for a trailer, `Some(None)` for a recent miss.
fn saved_trailer(state: &AppState, category: &str, source: &str, external_id: &str) -> AppResult<Option<Option<String>>> {
    let key = preview_key("trailer", category, source, external_id);
    let now = Utc::now().timestamp();
    Ok(state.with_db(|c| db::get_cached(c, &key))?.and_then(|(json, at)| {
        let found: Option<String> = serde_json::from_str(&json).ok()?;
        (found.is_some() || now - at < TRAILER_MISS_RETRY).then_some(found)
    }))
}

fn save_trailer(state: &AppState, category: &str, source: &str, external_id: &str, found: &Option<String>) -> AppResult<()> {
    let key = preview_key("trailer", category, source, external_id);
    let json = serde_json::to_string(found).unwrap_or_else(|_| "null".into());
    state.with_db(|c| db::put_cached(c, &key, &json, Utc::now().timestamp()))
}

/// Refreshes one item, records any detected changes and announces them to the UI.
async fn refresh_one(app: &AppHandle, state: &AppState, category: &str, id: i64) -> AppResult<Item> {
    let item = state.with_db(|c| db::get_item(c, category, id))?;
    let Some(ext) = item.external_id.clone().filter(|_| item.source != "manual") else {
        return err("Manually created items have no online source to refresh from.");
    };
    let mut data = fetch_details(state, &item.category, &item.source, &ext).await?;
    if let (Some(t), Some(extra)) = (item.extra.get("trailer"), data.extra.as_object_mut()) {
        extra.insert("trailer".into(), t.clone());
    }
    let has_status = db::category_def(&item.category)?.has_status;
    let (updated, entry) = state.with_db(|c| {
        let before_eps = if data.episodes.is_some() { history::stored_episodes(c, id)? } else { Vec::new() };
        let changes = history::diff(&item, has_status, &before_eps, &data, Local::now().date_naive());
        db::update_item_data(c, &item.category, id, &data)?;
        if let Some(eps) = &data.episodes {
            let added = db::sync_episodes(c, id, eps)?;
            db::auto_tv_section(c, id, added > 0)?;
        }
        let entry = if changes.is_empty() {
            None
        } else {
            Some(history::record(c, &item.category, id, &data.title, data.image_url.as_deref(), &changes)?)
        };
        Ok((db::get_item(c, &item.category, id)?, entry))
    })?;
    if let Some(e) = entry {
        let _ = app.emit("history-added", &e);
    }
    Ok(updated)
}

/// After inserting an item: attach to the requested series, or auto-detect one.
fn place_in_series(c: &rusqlite::Connection, category: &str, id: i64, series_id: Option<i64>) -> AppResult<()> {
    match series_id {
        Some(sid) => db::set_item_series(c, category, id, Some(sid)),
        None => series::auto_assign(c, category, id).map(|_| ()),
    }
}

// ---------------------------------------------------------------- settings / info

#[tauri::command]
pub fn app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo { db_path: state.db_path.clone(), version: env!("CARGO_PKG_VERSION").into() }
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppResult<Settings> {
    state.with_db(db::load_settings)
}

#[tauri::command]
pub fn save_settings(state: State<'_, AppState>, settings: Settings) -> AppResult<()> {
    state.with_db(|c| db::save_settings(c, &settings))?;
    if let Ok(mut t) = state.igdb_token.lock() {
        *t = None;
    }
    Ok(())
}

/// The category to show at startup, following the startup setting.
#[tauri::command]
pub fn startup_category(state: State<'_, AppState>) -> AppResult<String> {
    state.with_db(|c| {
        let st = db::load_settings(c)?;
        let pick = if st.startup_category == "last" {
            db::get_setting(c, "last_category")?.unwrap_or_default()
        } else {
            st.startup_category
        };
        Ok(if check_category(&pick).is_ok() { pick } else { "movie".to_string() })
    })
}

#[tauri::command]
pub fn set_last_category(state: State<'_, AppState>, category: String) -> AppResult<()> {
    check_category(&category)?;
    state.with_db(|c| db::set_setting(c, "last_category", &category))
}

/// Provider details for something not in the library, such as a game's remake.
#[tauri::command]
pub async fn preview_details(
    state: State<'_, AppState>,
    category: String,
    source: String,
    external_id: String,
) -> AppResult<ItemPreview> {
    check_category(&category)?;
    let d = fetch_details_cached(&state, &category, &source, &external_id, PREVIEW_DETAILS_TTL).await?;
    let now = Utc::now();
    let episodes = d
        .episodes
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(|(i, e)| Episode {
            id: i as i64 + 1,
            item_id: 0,
            aired: db::is_aired(e.airstamp.as_deref(), e.airdate.as_deref(), false, now),
            external_id: Some(e.external_id),
            season: e.season,
            number: e.number,
            name: e.name,
            airdate: e.airdate,
            airstamp: e.airstamp,
            runtime: e.runtime,
            summary: e.summary,
            image_url: e.image_url,
            watched: false,
            watched_at: None,
        })
        .collect();
    Ok(ItemPreview {
        category,
        source,
        external_id,
        title: d.title,
        subtitle: d.subtitle,
        summary: d.summary,
        image_url: d.image_url,
        release_date: d.release_date,
        status: d.status,
        extra: d.extra,
        episodes,
    })
}

/// Picks the IGDB release region from the OS locale the first time, then leaves it alone.
#[tauri::command]
pub fn init_region(state: State<'_, AppState>, locale: String) -> AppResult<String> {
    state.with_db(|c| {
        let mut st = db::load_settings(c)?;
        if st.igdb_region.is_empty() {
            st.igdb_region = igdb::region_from_locale(&locale).to_string();
            db::save_settings(c, &st)?;
        }
        Ok(st.igdb_region)
    })
}

// ---------------------------------------------------------------- library

#[tauri::command]
pub fn list_library(state: State<'_, AppState>, category: String) -> AppResult<LibraryData> {
    check_category(&category)?;
    state.with_db(|c| {
        Ok(LibraryData {
            items: db::list_items(c, &category, false)?,
            series: db::list_series(c, &category)?,
        })
    })
}

#[tauri::command]
pub fn get_item(state: State<'_, AppState>, category: String, id: i64) -> AppResult<Item> {
    state.with_db(|c| db::get_item(c, &category, id))
}

/// A stored trailer lookup: `Some(Some(id))` for a trailer, `Some(None)` for a recent miss.
fn cached_trailer(extra: &serde_json::Value) -> Option<Option<String>> {
    let t = extra.get("trailer")?;
    if let Some(key) = t["key"].as_str().filter(|k| !k.is_empty()) {
        return Some(Some(key.to_string()));
    }
    let checked = DateTime::parse_from_rfc3339(t["checked"].as_str()?).ok()?;
    (Utc::now() - checked.with_timezone(&Utc) < ChronoDuration::days(7)).then_some(None)
}

/// YouTube link to the trailer of a movie or show, looked up on TMDB and remembered.
#[tauri::command]
pub async fn get_trailer(state: State<'_, AppState>, category: String, id: i64) -> AppResult<Option<String>> {
    let item = state.with_db(|c| db::get_item(c, &category, id))?;
    let link = |key: String| format!("https://www.youtube.com/watch?v={key}");
    if let Some(cached) = cached_trailer(&item.extra) {
        return Ok(cached.map(link));
    }
    let Some(ext) = item.external_id.clone() else {
        return Ok(None);
    };
    // A lookup made while the entry was previewed is reused.
    let found = match saved_trailer(&state, &category, &item.source, &ext)? {
        Some(found) => found,
        None => {
            let stored = tvmaze::stored_external_ids(&item.extra);
            let Some(found) = find_trailer(&state, &category, &item.source, &ext, stored.as_ref()).await? else {
                return Ok(None);
            };
            found
        }
    };
    let stored = serde_json::json!({ "key": found, "checked": db::now_str() });
    state.with_db(|c| db::set_extra_field(c, &category, id, "trailer", stored))?;
    Ok(found.map(link))
}

/// YouTube link to the trailer of a movie or show that is not in the library.
#[tauri::command]
pub async fn preview_trailer(state: State<'_, AppState>, category: String, source: String, external_id: String) -> AppResult<Option<String>> {
    let found = match saved_trailer(&state, &category, &source, &external_id)? {
        Some(found) => found,
        None => match find_trailer(&state, &category, &source, &external_id, None).await? {
            Some(found) => {
                save_trailer(&state, &category, &source, &external_id, &found)?;
                found
            }
            None => None,
        },
    };
    Ok(found.map(|key| format!("https://www.youtube.com/watch?v={key}")))
}

/// Looks up a trailer's YouTube id on TMDB. `None` when the entry cannot have one looked up (no
/// TMDB key, or a source without TMDB matching), `Some(None)` when TMDB has no trailer.
async fn find_trailer(
    state: &AppState,
    category: &str,
    source: &str,
    ext: &str,
    stored: Option<&ExternalIds>,
) -> AppResult<Option<Option<String>>> {
    let tmdb_key = state.with_db(db::load_settings)?.tmdb_key;
    if tmdb_key.trim().is_empty() {
        return Ok(None);
    }
    let found = match (category, source) {
        ("movie", "tmdb") => tmdb::trailer(&state.http, &tmdb_key, "movie", ext).await?,
        ("tv", "tvmaze") => {
            let Ok(tvmaze_id) = ext.trim().parse::<i64>() else { return Ok(None) };
            match show_tmdb_id(state, &tmdb_key, tvmaze_id, stored).await? {
                Some(tv_id) => tmdb::trailer(&state.http, &tmdb_key, "tv", &tv_id.to_string()).await?,
                None => None,
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(found))
}

#[tauri::command]
pub async fn search(state: State<'_, AppState>, category: String, query: String) -> AppResult<Vec<SearchResult>> {
    check_category(&category)?;
    let query = query.trim().to_string();
    if query.is_empty() {
        return Ok(vec![]);
    }
    let settings = state.with_db(db::load_settings)?;
    let mut results = match category.as_str() {
        "movie" => tmdb::search(&state.http, &settings.tmdb_key, &query).await?,
        "tv" => tvmaze::search(&state.http, &query).await?,
        "book" => hardcover::search(&state.http, &settings.hardcover_token, &query).await?,
        _ => igdb::search(&state, &settings, &query).await?,
    };
    state.with_db(|c| {
        for r in results.iter_mut() {
            r.in_library = db::find_existing(c, &category, &r.source, &r.external_id)?.is_some();
        }
        Ok(())
    })?;
    Ok(results)
}

#[tauri::command]
pub async fn add_from_search(
    state: State<'_, AppState>,
    category: String,
    source: String,
    external_id: String,
    section: String,
    series_id: Option<i64>,
) -> AppResult<Item> {
    check_category(&category)?;
    check_section(&category, &section)?;
    if let Some(id) = state.with_db(|c| db::find_existing(c, &category, &source, &external_id))? {
        // Already in the library: if adding into a series, just attach it.
        return state.with_db(|c| {
            if series::supports(&category) {
                if let Some(sid) = series_id {
                    db::set_item_series(c, &category, id, Some(sid))?;
                }
            }
            db::get_item(c, &category, id)
        });
    }
    let data = fetch_details_cached(&state, &category, &source, &external_id, ADD_DETAILS_MAX_AGE).await?;
    state.with_db(|c| {
        let id = db::insert_item(c, &category, &section, &source, Some(external_id.as_str()), &data)?;
        if let Some(eps) = &data.episodes {
            db::sync_episodes(c, id, eps)?;
        }
        if category == "tv" && section == "done" {
            db::set_watched_bulk(c, id, None, true)?;
        }
        if series::supports(&category) {
            place_in_series(c, &category, id, series_id)?;
        }
        db::get_item(c, &category, id)
    })
}

#[tauri::command]
pub fn add_manual(state: State<'_, AppState>, input: ManualItemInput) -> AppResult<Item> {
    check_category(&input.category)?;
    check_section(&input.category, &input.section)?;
    let title = input.title.trim().to_string();
    if title.is_empty() {
        return err("Title is required.");
    }
    let release_date = clean(input.release_date);
    let status = if input.category == "tv" { clean(input.status) } else { None };
    let mut facts = Vec::new();
    if let Some(d) = &release_date {
        facts.push(api::fact("Released", d.clone()));
    }
    if let Some(s) = &status {
        facts.push(api::fact("Status", s.clone()));
    }
    let data = ItemData {
        title,
        subtitle: clean(input.subtitle),
        summary: clean(input.summary),
        image_url: clean(input.image_url),
        release_date,
        status,
        extra: api::extra(facts, vec![]),
        episodes: None,
    };
    state.with_db(|c| {
        let id = db::insert_item(c, &input.category, &input.section, "manual", None, &data)?;
        if series::supports(&input.category) {
            place_in_series(c, &input.category, id, input.series_id)?;
        }
        db::get_item(c, &input.category, id)
    })
}

#[tauri::command]
pub fn remove_item(state: State<'_, AppState>, category: String, id: i64) -> AppResult<()> {
    state.with_db(|c| db::delete_item(c, &category, id))
}

#[tauri::command]
pub fn set_section(state: State<'_, AppState>, category: String, id: i64, section: String) -> AppResult<Item> {
    check_section(&category, &section)?;
    state.with_db(|c| {
        db::set_section(c, &category, id, &section)?;
        db::get_item(c, &category, id)
    })
}

/// Drag and drop. The entry takes the slot of `target` in `section`; without a target it goes last.
#[tauri::command]
pub fn move_entry(
    state: State<'_, AppState>,
    category: String,
    dragged: EntryRef,
    section: String,
    target: Option<EntryRef>,
) -> AppResult<()> {
    check_section(&category, &section)?;
    state.with_db(|c| db::move_entry(c, &category, dragged, &section, target))
}

#[tauri::command]
pub fn set_rating(state: State<'_, AppState>, category: String, id: i64, rating: i64) -> AppResult<Item> {
    let rating = rating.clamp(0, 10);
    state.with_db(|c| {
        db::set_rating(c, &category, id, rating)?;
        db::get_item(c, &category, id)
    })
}

#[tauri::command]
pub fn set_done_date(state: State<'_, AppState>, category: String, id: i64, date: String) -> AppResult<Item> {
    let Ok(date) = NaiveDate::parse_from_str(&date, "%Y-%m-%d") else {
        return err("Invalid date.");
    };
    state.with_db(|c| {
        db::set_done_date(c, &category, id, date)?;
        db::get_item(c, &category, id)
    })
}

#[tauri::command]
pub async fn refresh_item(app: AppHandle, state: State<'_, AppState>, category: String, id: i64) -> AppResult<Item> {
    refresh_one(&app, &state, &category, id).await
}

#[tauri::command]
pub fn get_stats(state: State<'_, AppState>) -> AppResult<crate::stats::Stats> {
    state.with_db(|c| {
        let mut items = Vec::new();
        let mut episodes = std::collections::HashMap::new();
        for category in ["movie", "tv", "book", "game"] {
            for item in db::list_items(c, category, false)? {
                if category == "tv" {
                    episodes.insert(item.id, db::list_episodes_for(c, item.id, item.source == "manual")?);
                }
                items.push(item);
            }
        }
        Ok(crate::stats::compute(&items, &episodes, Local::now().date_naive()))
    })
}

#[tauri::command]
pub fn list_history(state: State<'_, AppState>) -> AppResult<Vec<HistoryEntry>> {
    state.with_db(|c| history::list(c, 300))
}

#[tauri::command]
pub fn get_history_entry(state: State<'_, AppState>, id: i64) -> AppResult<HistoryEntry> {
    state.with_db(|c| history::get(c, id))
}

#[tauri::command]
pub fn clear_history(state: State<'_, AppState>) -> AppResult<()> {
    state.with_db(history::clear)
}

// ---------------------------------------------------------------- series

fn check_series_category(category: &str) -> AppResult<()> {
    if series::supports(category) {
        Ok(())
    } else {
        err(format!("{category} items cannot be grouped into series."))
    }
}

/// Entries of one provider collection (IGDB games, TMDB movies), flagged when already in the library.
#[tauri::command]
pub async fn series_games(state: State<'_, AppState>, category: String, collection_key: String) -> AppResult<Vec<SearchResult>> {
    let settings = state.with_db(db::load_settings)?;
    let mut results = match category.as_str() {
        "game" => igdb::collection_games(&state, &settings, &collection_key).await?,
        "movie" => tmdb::collection_movies(&state.http, &settings.tmdb_key, &collection_key).await?,
        _ => return err("Only games and movies can list a series from the provider."),
    };
    state.with_db(|c| {
        for r in results.iter_mut() {
            r.in_library = db::find_existing(c, &category, &r.source, &r.external_id)?.is_some();
        }
        Ok(())
    })?;
    Ok(results)
}

/// Adds the given entries (skipping ones already in the library) and groups them all into one series.
#[tauri::command]
pub async fn add_collection_as_series(
    state: State<'_, AppState>,
    category: String,
    collection_key: String,
    collection_name: String,
    external_ids: Vec<String>,
    section: String,
) -> AppResult<AddSeriesResult> {
    let source = match category.as_str() {
        "game" => "igdb",
        "movie" => "tmdb",
        _ => return err("Only games and movies can be added as a provider series."),
    };
    check_section(&category, &section)?;
    let mut fetched: Vec<(String, ItemData)> = Vec::new();
    let mut failed: Vec<String> = Vec::new();
    for ext in &external_ids {
        let exists = state.with_db(|c| Ok(db::find_existing(c, &category, source, ext)?.is_some()))?;
        if exists {
            continue;
        }
        match fetch_details(&state, &category, source, ext).await {
            Ok(d) => fetched.push((ext.clone(), d)),
            Err(e) => failed.push(format!("{ext}: {e}")),
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
    state.with_db(|c| {
        let tx = c.unchecked_transaction()?;
        let mut ids: Vec<i64> = Vec::new();
        let mut added = 0;
        for (ext, data) in &fetched {
            ids.push(db::insert_item(&tx, &category, &section, source, Some(ext.as_str()), data)?);
            added += 1;
        }
        for ext in &external_ids {
            if let Some(id) = db::find_existing(&tx, &category, source, ext)? {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        let existing = db::find_series_by_external_id(&tx, &category, &collection_key)?;
        let series_id = if ids.len() < 2 && existing.is_none() {
            None
        } else {
            let sid = match existing {
                Some(sid) => sid,
                None => db::create_series(&tx, &category, &collection_name, Some(collection_key.as_str()))?,
            };
            for id in &ids {
                db::set_item_series(&tx, &category, *id, Some(sid))?;
            }
            Some(sid)
        };
        tx.commit()?;
        Ok(AddSeriesResult { added, in_series: if series_id.is_some() { ids.len() } else { 0 }, series_id, failed })
    })
}

#[tauri::command]
pub fn get_series(state: State<'_, AppState>, category: String, id: i64) -> AppResult<SeriesDetail> {
    state.with_db(|c| db::get_series(c, &category, id))
}

#[tauri::command]
pub fn list_series(state: State<'_, AppState>, category: String) -> AppResult<Vec<SeriesSummary>> {
    check_category(&category)?;
    state.with_db(|c| db::list_series(c, &category))
}

#[tauri::command]
pub fn create_series(state: State<'_, AppState>, category: String, title: String, item_ids: Vec<i64>) -> AppResult<SeriesSummary> {
    check_series_category(&category)?;
    state.with_db(|c| {
        let sid = db::create_series(c, &category, &title, None)?;
        for id in &item_ids {
            db::set_item_series(c, &category, *id, Some(sid))?;
        }
        Ok(db::get_series(c, &category, sid)?.series)
    })
}

#[tauri::command]
pub fn rename_series(state: State<'_, AppState>, category: String, id: i64, title: String) -> AppResult<SeriesSummary> {
    state.with_db(|c| {
        db::rename_series(c, &category, id, &title)?;
        Ok(db::get_series(c, &category, id)?.series)
    })
}

#[tauri::command]
pub fn add_to_series(state: State<'_, AppState>, category: String, series_id: i64, item_ids: Vec<i64>) -> AppResult<SeriesSummary> {
    state.with_db(|c| {
        db::get_series(c, &category, series_id)?;
        for id in &item_ids {
            db::get_item(c, &category, *id)?;
            db::set_item_series(c, &category, *id, Some(series_id))?;
        }
        db::cleanup_empty_series(c, &category)?;
        Ok(db::get_series(c, &category, series_id)?.series)
    })
}

#[tauri::command]
pub fn remove_from_series(state: State<'_, AppState>, category: String, item_id: i64) -> AppResult<Item> {
    state.with_db(|c| {
        db::set_item_series(c, &category, item_id, None)?;
        db::cleanup_empty_series(c, &category)?;
        db::get_item(c, &category, item_id)
    })
}

/// Dissolve the series; its items return to the library as individual entries.
#[tauri::command]
pub fn ungroup_series(state: State<'_, AppState>, category: String, series_id: i64) -> AppResult<()> {
    state.with_db(|c| db::delete_series(c, &category, series_id, false))
}

/// Delete the series AND all of its items.
#[tauri::command]
pub fn delete_series(state: State<'_, AppState>, category: String, series_id: i64) -> AppResult<()> {
    state.with_db(|c| db::delete_series(c, &category, series_id, true))
}

#[tauri::command]
pub fn set_series_read(state: State<'_, AppState>, category: String, series_id: i64, read: bool) -> AppResult<SeriesSummary> {
    state.with_db(|c| {
        let section = if read { "done" } else { "active" };
        if category == "tv" && read {
            for show in db::series_books(c, &category, series_id)? {
                db::set_watched_bulk(c, show.id, None, true)?;
            }
        }
        db::set_series_section(c, &category, series_id, section)?;
        Ok(db::get_series(c, &category, series_id)?.series)
    })
}

/// Refreshes every online entry of a series from its provider.
#[tauri::command]
pub async fn refresh_series(
    app: AppHandle,
    state: State<'_, AppState>,
    category: String,
    series_id: i64,
) -> AppResult<RefreshSummary> {
    check_series_category(&category)?;
    let items = state.with_db(|c| db::series_books(c, &category, series_id))?;
    let mut summary = RefreshSummary { refreshed: 0, failed: 0, errors: Vec::new() };
    for item in items.iter().filter(|i| i.source != "manual" && i.external_id.is_some()) {
        match refresh_one(&app, &state, &category, item.id).await {
            Ok(_) => summary.refreshed += 1,
            Err(e) => {
                summary.failed += 1;
                summary.errors.push(format!("{}: {e}", item.title));
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
    Ok(summary)
}

#[tauri::command]
pub fn auto_group_series(state: State<'_, AppState>, category: String) -> AppResult<usize> {
    check_series_category(&category)?;
    state.with_db(|c| series::auto_group_all(c, &category))
}

// ---------------------------------------------------------------- TV

#[tauri::command]
pub fn get_episodes(state: State<'_, AppState>, item_id: i64) -> AppResult<Vec<Episode>> {
    state.with_db(|c| db::list_episodes(c, item_id))
}

#[tauri::command]
pub fn set_episode_watched(state: State<'_, AppState>, episode_id: i64, watched: bool) -> AppResult<Item> {
    state.with_db(|c| {
        let item_id = db::set_episode_watched(c, episode_id, watched)?;
        db::auto_tv_section(c, item_id, !watched)?;
        db::get_item(c, "tv", item_id)
    })
}

#[tauri::command]
pub fn set_season_watched(state: State<'_, AppState>, item_id: i64, season: i64, watched: bool) -> AppResult<Item> {
    state.with_db(|c| {
        db::set_watched_bulk(c, item_id, Some(season), watched)?;
        db::auto_tv_section(c, item_id, !watched)?;
        db::get_item(c, "tv", item_id)
    })
}

#[tauri::command]
pub fn mark_all_watched(state: State<'_, AppState>, item_id: i64) -> AppResult<Item> {
    state.with_db(|c| {
        db::set_watched_bulk(c, item_id, None, true)?;
        db::auto_tv_section(c, item_id, false)?;
        db::get_item(c, "tv", item_id)
    })
}

#[tauri::command]
pub fn add_manual_episodes(state: State<'_, AppState>, item_id: i64, season: i64, count: i64) -> AppResult<()> {
    if !(1..=500).contains(&count) {
        return err("Episode count must be between 1 and 500.");
    }
    if season < 0 {
        return err("Season must be 0 or higher.");
    }
    state.with_db(|c| {
        let item = db::get_item(c, "tv", item_id)?;
        if item.source != "manual" {
            return err("Episodes can only be added manually to manually created shows.");
        }
        db::add_manual_episodes(c, item_id, season, count)
    })
}

#[tauri::command]
pub fn watch_next(state: State<'_, AppState>) -> AppResult<Vec<EpisodeWithShow>> {
    state.with_db(db::watch_next)
}

#[tauri::command]
pub fn upcoming(state: State<'_, AppState>) -> AppResult<Vec<EpisodeWithShow>> {
    state.with_db(db::upcoming)
}

#[tauri::command]
pub async fn refresh_all_tv(app: AppHandle, state: State<'_, AppState>, stale_hours: Option<i64>) -> AppResult<RefreshSummary> {
    let items = state.with_db(|c| db::list_items_raw(c, "tv", Some("active"), false))?;
    let cutoff = stale_hours.map(|h| Utc::now() - ChronoDuration::hours(h));
    let mut summary = RefreshSummary { refreshed: 0, failed: 0, errors: vec![] };
    for it in items.into_iter().filter(|i| i.source == "tvmaze") {
        if let (Some(cut), Some(last)) = (cutoff, it.last_refreshed.as_deref()) {
            if let Ok(t) = DateTime::parse_from_rfc3339(last) {
                if t.with_timezone(&Utc) > cut {
                    continue;
                }
            }
        }
        match refresh_one(&app, &state, "tv", it.id).await {
            Ok(_) => summary.refreshed += 1,
            Err(e) => {
                summary.failed += 1;
                summary.errors.push(format!("{}: {}", it.title, e));
            }
        }
    }
    Ok(summary)
}
// ---------------------------------------------------------------- discover

const DISCOVER_VERSION: u32 = 2;
/// The list is rebuilt at most this often, however it is triggered.
const DISCOVER_MIN_AGE: i64 = 15 * 60;
/// A cached list older than this is rebuilt on the next visit.
const DISCOVER_TTL: i64 = 24 * 60 * 60;
/// Minimum wait between failed or repeated generation attempts.
const DISCOVER_RETRY_GAP: std::time::Duration = std::time::Duration::from_secs(30);
/// The saved pool is larger than what is shown so platform filtering still leaves a full list.
const DISCOVER_KEEP: usize = 300;
const DISCOVER_SHORTLIST: usize = 320;
/// Seen games kept in the shortlist so a small pool can still fill the list.
const DISCOVER_RESERVE: usize = 60;
/// A list is topped up with seen games only when fewer than this many others remain.
const DISCOVER_MIN_FRESH: usize = 60;
/// Pages of tag candidates fetched at most while looking for games that are not cooling.
const DISCOVER_MAX_PAGES: usize = 3;
const PLATFORMS_KEY: &str = "discover_platforms";
/// Movies or shows whose TMDB recommendations seed the list.
const TMDB_SEEDS: usize = 30;
/// Pages of TMDB discover results fetched per ordering.
const TMDB_POPULAR_PAGES: usize = 4;
const TMDB_RATED_PAGES: usize = 2;
/// Library shows matched to TMDB per build at most, so a first build over a large library stays
/// bounded. Later builds pick up the rest; matches are remembered.
const TV_LIBRARY_LOOKUPS: usize = 120;
/// TMDB picks matched back to TVMaze per build at most. Each new match costs rate-limited TVMaze
/// calls; matches are remembered. More are matched when the shown list runs low.
const TV_PICK_LOOKUPS: usize = 40;
/// A TV list with fewer picks left than this is topped up with more matches, if there are any.
const TV_LOW_WATER: usize = 30;
/// Minimum seconds between top-ups.
const TV_TOP_UP_GAP: i64 = 60;
/// Shows kept in the TV list.
const TV_KEEP: usize = 120;
/// Failed lookups tolerated in one build before the rest are skipped.
const TV_MAX_LOOKUP_ERRORS: usize = 3;
const PLATFORM_LIST_KEY: &str = "igdb_platform_names";
const PLATFORM_LIST_TTL: i64 = 30 * 24 * 60 * 60;

#[derive(serde::Serialize, serde::Deserialize)]
struct DiscoverCache {
    /// Lists saved by older versions are rebuilt once.
    #[serde(default)]
    version: u32,
    #[serde(default)]
    years: YearRange,
    signature: String,
    /// When the list was generated. Re-ranks after a library change and top-ups keep it, so the
    /// seen history does not count them as a new list.
    generated_at: i64,
    /// Unix second of the latest build of any kind.
    #[serde(default)]
    built_at: i64,
    /// Further picks could still be matched into the list.
    #[serde(default)]
    more: bool,
    items: Vec<Recommendation>,
}

/// The provider id used for a category's recommendations.
fn discover_source(category: &str) -> AppResult<&'static str> {
    match category {
        "game" => Ok("igdb"),
        "movie" => Ok("tmdb"),
        // Shows are ranked through TMDB, but the list holds TVMaze shows like the library does.
        "tv" => Ok("tvmaze"),
        _ => err("Discovery is not available for this category yet."),
    }
}

fn discover_key(category: &str) -> String {
    format!("discover_{category}")
}

fn years_key(category: &str) -> String {
    if category == "game" { "discover_years".to_string() } else { format!("discover_years_{category}") }
}

struct BusyGuard<'a>(&'a std::sync::atomic::AtomicBool);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

async fn build_game_recommendations(
    state: &AppState,
    settings: &Settings,
    sources: &[discover::Source],
    ignored: &std::collections::HashSet<i64>,
    years: &YearRange,
    cooling: &std::collections::HashMap<i64, i64>,
) -> AppResult<Vec<Recommendation>> {
    let bounds = discover::year_bounds(years);
    let owned: std::collections::HashSet<i64> = sources.iter().map(|s| s.id).chain(ignored.iter().copied()).collect();
    let mut ranked: Vec<&discover::Source> = sources.iter().collect();
    ranked.sort_by(|a, b| discover::weight(b.rating).total_cmp(&discover::weight(a.rating)).then(a.id.cmp(&b.id)));
    let ids: Vec<i64> = ranked.iter().take(500).map(|s| s.id).collect();

    let metas = igdb::game_meta(state, settings, &ids).await?;
    let profile = discover::build_profile(sources, &metas);
    let owned_collections: std::collections::HashSet<i64> = metas.iter().flat_map(|m| m.collections.iter().copied()).collect();
    let now = Utc::now().timestamp();
    let from_similar: Vec<discover::Candidate> =
        profile.similar.keys().map(|id| discover::Candidate { id: *id, tags: Vec::new(), rating_count: 0 }).collect();
    let top_tags = profile.top_tags(5);
    let mut from_tags: Vec<discover::Candidate> = Vec::new();
    for page in 0..DISCOVER_MAX_PAGES {
        let batch = igdb::tag_candidates(state, settings, &top_tags, bounds, page).await;
        let full = batch.len() >= igdb::TAG_PAGE;
        from_tags.extend(batch);
        if !full || discover::fresh_count(&[from_tags.as_slice(), from_similar.as_slice()], &owned, cooling) >= DISCOVER_SHORTLIST {
            break;
        }
    }
    let shortlist =
        discover::shortlist(&profile, vec![from_tags, from_similar], &owned, cooling, DISCOVER_SHORTLIST, DISCOVER_RESERVE);
    let details = igdb::candidate_details(state, settings, &shortlist.iter().map(|c| c.id).collect::<Vec<_>>()).await?;

    let titles: std::collections::HashMap<i64, &str> = sources.iter().map(|s| (s.id, s.title.as_str())).collect();
    let scored: Vec<(i64, f64, Recommendation)> = details
        .into_iter()
        .filter(|d| d.result.image_url.is_some() && !owned.contains(&d.candidate.id))
        .filter(|d| discover::in_range(d.released, bounds))
        .filter(|d| discover::keep_despite_series(&owned_collections, &d.collections, d.released, now))
        .map(|d| {
            let score = profile.score(&d.candidate);
            let because: Vec<&str> = profile.because(d.candidate.id).iter().filter_map(|i| titles.get(i).copied()).take(2).collect();
            let mut liked: Vec<&(i64, String)> =
                d.tag_names.iter().filter(|(t, _)| profile.affinity.get(t).copied().unwrap_or(0.0) > 0.0).collect();
            liked.sort_by(|a, b| profile.affinity[&b.0].total_cmp(&profile.affinity[&a.0]));
            let reason = if !because.is_empty() {
                format!("Similar to {}", because.join(", "))
            } else if !liked.is_empty() {
                format!("Matches your taste for {}", liked.iter().take(2).map(|(_, n)| n.as_str()).collect::<Vec<_>>().join(", "))
            } else {
                "Popular pick".to_string()
            };
            let genres: Vec<String> = d.tag_names.iter().take(4).map(|(_, n)| n.clone()).collect();
            let r = d.result;
            (
                d.candidate.id,
                score,
                Recommendation {
                    source: r.source,
                    external_id: r.external_id,
                    title: r.title,
                    developer: d.developer,
                    summary: r.summary,
                    image_url: r.image_url,
                    year: r.year,
                    genres,
                    rating: d.rating,
                    reason,
                    platforms: d.platforms,
                },
            )
        })
        .collect();
    Ok(discover::arrange(scored, cooling, DISCOVER_KEEP, DISCOVER_MIN_FRESH))
}

/// Unix second at the start of a "YYYY-MM-DD" date.
fn date_ts(date: &str) -> Option<i64> {
    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?.and_hms_opt(0, 0, 0).map(|d| d.and_utc().timestamp())
}

/// What a build produced.
struct Built {
    items: Vec<Recommendation>,
    /// Further picks could be matched into the list later (TV only).
    more: bool,
}

fn load_pool(state: &AppState, category: &str) -> AppResult<tmdb_pool::Pool> {
    state.with_db(|c| Ok(tmdb_pool::Pool::parse(db::get_setting(c, &tmdb_pool::settings_key(category))?.as_deref())))
}

fn save_pool(state: &AppState, category: &str, pool: &mut tmdb_pool::Pool, library: &[discover::Source]) -> AppResult<()> {
    pool.prune(&library.iter().map(|s| s.id).collect());
    let json = pool.to_json();
    state.with_db(|c| db::set_setting(c, &tmdb_pool::settings_key(category), &json))
}

#[allow(clippy::too_many_arguments)]
async fn build_movie_recommendations(
    state: &AppState,
    settings: &Settings,
    lib: &LibraryInputs,
    ignored: &std::collections::HashSet<i64>,
    years: &YearRange,
    cooling: &std::collections::HashMap<i64, i64>,
    force: bool,
) -> AppResult<Built> {
    let now = Utc::now().timestamp();
    let mut pool = load_pool(state, "movie")?;
    let failed = fill_tmdb_pool(state, settings, tmdb::Kind::Movie, &mut pool, &lib.sources, &lib.tags, years, force, now).await;
    save_pool(state, "movie", &mut pool, &lib.sources)?;
    if let Some(e) = failed {
        if pool.listings.is_empty() {
            return Err(e);
        }
    }
    let owned: std::collections::HashSet<i64> = lib.sources.iter().map(|s| s.id).chain(ignored.iter().copied()).collect();
    let scored = rank_tmdb_pool(tmdb::Kind::Movie, &pool, &lib.sources, &lib.tags, &owned, years, cooling);
    Ok(Built { items: discover::arrange(scored, cooling, DISCOVER_KEEP, DISCOVER_MIN_FRESH), more: false })
}

/// Taste profile from library titles keyed by TMDB id, with their saved TMDB recommendations.
fn tmdb_profile(
    pool: &tmdb_pool::Pool,
    sources: &[discover::Source],
    tags: &std::collections::HashMap<i64, Vec<i64>>,
) -> discover::Profile {
    let similar = pool.similar_for(&sources.iter().map(|s| s.id).collect::<Vec<_>>());
    let metas: Vec<discover::SourceMeta> = sources
        .iter()
        .map(|s| discover::SourceMeta {
            id: s.id,
            similar: similar.get(&s.id).cloned().unwrap_or_default(),
            tags: tags.get(&s.id).cloned().unwrap_or_default(),
            collections: Vec::new(),
        })
        .collect();
    discover::build_profile(sources, &metas)
}

/// Fetches what the saved pool lacks: TMDB recommendations for the best rated titles that have
/// none or old ones, and the genre discover pages when they are stale or `force` is set. Returns
/// the first error; whatever was fetched is kept.
#[allow(clippy::too_many_arguments)]
async fn fill_tmdb_pool(
    state: &AppState,
    settings: &Settings,
    kind: tmdb::Kind,
    pool: &mut tmdb_pool::Pool,
    sources: &[discover::Source],
    tags: &std::collections::HashMap<i64, Vec<i64>>,
    years: &YearRange,
    force: bool,
    now: i64,
) -> Option<crate::error::AppError> {
    let key = settings.tmdb_key.as_str();
    let mut first_err = None;
    let mut ranked: Vec<&discover::Source> = sources.iter().filter(|s| discover::weight(s.rating) > 0.0).collect();
    ranked.sort_by(|a, b| discover::weight(b.rating).total_cmp(&discover::weight(a.rating)).then(a.id.cmp(&b.id)));
    let due: Vec<i64> = ranked.iter().take(TMDB_SEEDS).map(|s| s.id).filter(|id| pool.seed_stale(*id, now)).collect();
    for id in due {
        match tmdb::recommendations(&state.http, key, kind, id).await {
            Ok(list) => pool.set_seed(id, list, now),
            Err(e) => {
                first_err.get_or_insert(e);
            }
        }
    }

    if force || pool.discover_stale(years, now) {
        let top_genres = tmdb_profile(pool, sources, tags).top_tags(3);
        let from = years.min.map(|y| format!("{y}-01-01"));
        let until = years.max.map(|y| format!("{y}-12-31"));
        let mut found = Vec::new();
        let mut any_ok = false;
        for (sort, pages) in [(tmdb::DiscoverSort::Popularity, TMDB_POPULAR_PAGES), (tmdb::DiscoverSort::Rating, TMDB_RATED_PAGES)] {
            for page in 0..pages {
                match tmdb::discover(&state.http, key, kind, &top_genres, from.as_deref(), until.as_deref(), sort, page).await {
                    Ok(batch) => {
                        any_ok = true;
                        if batch.is_empty() {
                            break;
                        }
                        found.extend(batch);
                    }
                    Err(e) => {
                        first_err.get_or_insert(e);
                        break;
                    }
                }
            }
        }
        // A failed fetch keeps the older pages rather than emptying the pool.
        if any_ok {
            pool.set_discovered(found, years, now);
        }
    }
    first_err
}

/// Scores the saved pool for the library, without contacting TMDB. Keyed by TMDB id; `owned` ids
/// are left out.
fn rank_tmdb_pool(
    kind: tmdb::Kind,
    pool: &tmdb_pool::Pool,
    sources: &[discover::Source],
    tags: &std::collections::HashMap<i64, Vec<i64>>,
    owned: &std::collections::HashSet<i64>,
    years: &YearRange,
    cooling: &std::collections::HashMap<i64, i64>,
) -> Vec<(i64, f64, Recommendation)> {
    use std::collections::HashMap;

    let bounds = discover::year_bounds(years);
    let profile = tmdb_profile(pool, sources, tags);
    let listings = &pool.listings;
    let candidate = |id: &i64| {
        listings.get(id).map(|l| discover::Candidate { id: l.id, tags: l.genre_ids.clone(), rating_count: l.vote_count })
    };
    let from_similar: Vec<discover::Candidate> = profile.similar.keys().filter_map(candidate).collect();
    let from_tags: Vec<discover::Candidate> = pool.discovered.iter().filter_map(candidate).collect();
    let shortlist =
        discover::shortlist(&profile, vec![from_tags, from_similar], owned, cooling, DISCOVER_SHORTLIST, DISCOVER_RESERVE);

    let today = Utc::now().format("%Y-%m-%d").to_string();
    let titles: HashMap<i64, &str> = sources.iter().map(|s| (s.id, s.title.as_str())).collect();
    shortlist
        .iter()
        .filter_map(|c| listings.get(&c.id).map(|l| (c, l)))
        .filter(|(_, l)| l.image_url.is_some())
        .filter(|(_, l)| l.vote_count >= 20 || l.release_date.as_deref().map_or(false, |d| d > today.as_str()))
        .filter(|(_, l)| discover::in_range(l.release_date.as_deref().and_then(date_ts), bounds))
        .map(|(c, l)| {
            let because: Vec<&str> = profile.because(c.id).iter().filter_map(|i| titles.get(i).copied()).take(2).collect();
            let mut liked: Vec<i64> =
                c.tags.iter().copied().filter(|t| profile.affinity.get(t).copied().unwrap_or(0.0) > 0.0).collect();
            liked.sort_by(|a, b| profile.affinity[b].total_cmp(&profile.affinity[a]).then(a.cmp(b)));
            let liked_names: Vec<&str> = liked.iter().filter_map(|t| kind.genre_name(*t)).take(2).collect();
            let reason = if !because.is_empty() {
                format!("Similar to {}", because.join(", "))
            } else if !liked_names.is_empty() {
                format!("Matches your taste for {}", liked_names.join(", "))
            } else {
                "Popular pick".to_string()
            };
            (
                c.id,
                profile.score(c),
                Recommendation {
                    source: "tmdb".into(),
                    external_id: l.id.to_string(),
                    title: l.title.clone(),
                    developer: None,
                    summary: l.summary.clone(),
                    image_url: l.image_url.clone(),
                    year: api::year_of(&l.release_date),
                    genres: l.genre_ids.iter().filter_map(|g| kind.genre_name(*g)).take(4).map(String::from).collect(),
                    rating: (l.vote_count >= 50).then(|| (l.vote_average * 10.0).round() as i64),
                    reason,
                    platforms: Vec::new(),
                },
            )
        })
        .collect()
}

/// The TVMaze show matching a TMDB show, through the IMDb and TheTVDB ids both providers know.
async fn tvmaze_for_tmdb(state: &AppState, key: &str, tmdb_id: i64) -> AppResult<Option<i64>> {
    let (imdb, tvdb) = tmdb::tv_external_ids(&state.http, key, tmdb_id).await?;
    tvmaze::lookup(&state.http, imdb.as_deref(), tvdb).await
}

/// The TMDB show matching a library show. Uses the ids its details stored, else asks TVMaze.
async fn tmdb_for_tvmaze(state: &AppState, key: &str, tvmaze_id: i64, stored: Option<&ExternalIds>) -> AppResult<Option<i64>> {
    let (imdb, tvdb) = match stored {
        Some(ids) => ids.clone(),
        None => tvmaze::external_ids(&state.http, &tvmaze_id.to_string()).await?,
    };
    tmdb::find_tv(&state.http, key, imdb.as_deref(), tvdb).await
}

fn load_id_map(state: &AppState) -> AppResult<tv_ids::IdMap> {
    state.with_db(|c| Ok(tv_ids::IdMap::parse(db::get_setting(c, tv_ids::SETTINGS_KEY)?.as_deref())))
}

/// Saves the matches, keeping any that were saved meanwhile by a trailer lookup.
fn save_id_map(state: &AppState, map: &tv_ids::IdMap) -> AppResult<()> {
    state.with_db(|c| {
        let mut current = tv_ids::IdMap::parse(db::get_setting(c, tv_ids::SETTINGS_KEY)?.as_deref());
        current.merge_from(map.clone());
        db::set_setting(c, tv_ids::SETTINGS_KEY, &current.to_json())
    })
}

/// The TMDB id of a TVMaze show, from the saved matches, else looked up and saved.
async fn show_tmdb_id(state: &AppState, key: &str, tvmaze_id: i64, stored: Option<&ExternalIds>) -> AppResult<Option<i64>> {
    let now = Utc::now().timestamp();
    let mut map = load_id_map(state)?;
    if let Some(known) = map.tmdb_of(tvmaze_id, now) {
        return Ok(known);
    }
    let found = tmdb_for_tvmaze(state, key, tvmaze_id, stored).await?;
    map.set_from_tvmaze(tvmaze_id, found, now);
    save_id_map(state, &map)?;
    Ok(found)
}

/// TVMaze has no recommendations of its own, so shows are ranked on TMDB: library shows are
/// matched to TMDB ids, ranked like movies from the saved pool, then the best picks are matched
/// back to TVMaze so they can be added, previewed and ignored like any other show. Matches are
/// remembered in both directions. Only part of the picks are matched per build; `more` says when
/// further ones could be. `ignored` and `cooling` hold TVMaze ids.
#[allow(clippy::too_many_arguments)]
async fn build_tv_recommendations(
    state: &AppState,
    settings: &Settings,
    lib: &LibraryInputs,
    ignored: &std::collections::HashSet<i64>,
    years: &YearRange,
    cooling: &std::collections::HashMap<i64, i64>,
    force: bool,
) -> AppResult<Built> {
    use std::collections::{HashMap, HashSet};

    let key = settings.tmdb_key.as_str();
    if key.trim().is_empty() {
        return err("TV discovery finds shows through TMDB. Add a TMDB API key in Settings.");
    }
    let now = Utc::now().timestamp();
    let mut map = load_id_map(state)?;
    let mut first_err = None;

    // Library shows to TMDB, strongest first so the seeds are matched before the budget runs out.
    let mut ranked: Vec<&discover::Source> = lib.sources.iter().collect();
    ranked.sort_by(|a, b| discover::weight(b.rating).total_cmp(&discover::weight(a.rating)).then(a.id.cmp(&b.id)));
    let (mut lookups, mut errors) = (0, 0);
    for s in ranked {
        if map.tmdb_of(s.id, now).is_some() {
            continue;
        }
        if lookups >= TV_LIBRARY_LOOKUPS || errors >= TV_MAX_LOOKUP_ERRORS {
            break;
        }
        lookups += 1;
        match tmdb_for_tvmaze(state, key, s.id, lib.externals.get(&s.id)).await {
            Ok(found) => map.set_from_tvmaze(s.id, found, now),
            Err(e) => {
                errors += 1;
                first_err.get_or_insert(e);
            }
        }
    }
    if lookups > 0 {
        save_id_map(state, &map)?;
    }

    // The taste profile works on TMDB ids. Two library entries matching one show count once.
    let mut sources = Vec::new();
    let mut tags: HashMap<i64, Vec<i64>> = HashMap::new();
    for s in &lib.sources {
        let Some(t) = map.tmdb_of(s.id, now).flatten() else { continue };
        if tags.contains_key(&t) {
            continue;
        }
        tags.insert(t, lib.tags.get(&s.id).cloned().unwrap_or_default());
        sources.push(discover::Source { id: t, title: s.title.clone(), rating: s.rating });
    }
    if sources.is_empty() {
        return first_err.map_or(Ok(Built { items: Vec::new(), more: false }), Err);
    }

    let mut pool = load_pool(state, "tv")?;
    if let Some(e) = fill_tmdb_pool(state, settings, tmdb::Kind::Tv, &mut pool, &sources, &tags, years, force, now).await {
        first_err.get_or_insert(e);
    }
    save_pool(state, "tv", &mut pool, &sources)?;
    if pool.listings.is_empty() {
        if let Some(e) = first_err {
            return Err(e);
        }
    }

    let owned_tvmaze: HashSet<i64> = lib.sources.iter().map(|s| s.id).chain(ignored.iter().copied()).collect();
    let ignored_by_tmdb = map.to_tmdb_keys(&ignored.iter().map(|id| (*id, ())).collect(), now);
    let owned_tmdb: HashSet<i64> = sources.iter().map(|s| s.id).chain(ignored_by_tmdb.into_keys()).collect();
    let cooling_tmdb = map.to_tmdb_keys(cooling, now);
    let scored = rank_tmdb_pool(tmdb::Kind::Tv, &pool, &sources, &tags, &owned_tmdb, years, &cooling_tmdb);
    let ordered = discover::arrange(scored, &cooling_tmdb, DISCOVER_KEEP, DISCOVER_MIN_FRESH);

    // Best picks back to TVMaze, keeping their order. Already matched picks cost nothing; new
    // matches stop at the budget and are picked up by a later top-up. Picks TVMaze does not list
    // are dropped.
    let mut out = Vec::new();
    let mut placed = HashSet::new();
    let (mut lookups, mut errors) = (0, 0);
    let mut more = false;
    let mut picks = ordered.into_iter();
    for mut r in picks.by_ref() {
        let Ok(tmdb_id) = r.external_id.parse::<i64>() else { continue };
        let tvmaze_id = match map.tvmaze_of(tmdb_id, now) {
            Some(known) => known,
            None if lookups < TV_PICK_LOOKUPS && errors < TV_MAX_LOOKUP_ERRORS => {
                lookups += 1;
                match tvmaze_for_tmdb(state, key, tmdb_id).await {
                    Ok(found) => {
                        map.set_from_tmdb(tmdb_id, found, now);
                        found
                    }
                    Err(e) => {
                        errors += 1;
                        first_err.get_or_insert(e);
                        None
                    }
                }
            }
            None => {
                more = true;
                None
            }
        };
        let Some(id) = tvmaze_id else { continue };
        if owned_tvmaze.contains(&id) || !placed.insert(id) {
            continue;
        }
        r.source = "tvmaze".into();
        r.external_id = id.to_string();
        out.push(r);
        if out.len() >= TV_KEEP {
            break;
        }
    }
    more = more || picks.any(|r| r.external_id.parse::<i64>().map_or(false, |t| map.tvmaze_of(t, now).is_none()));
    if lookups > 0 {
        save_id_map(state, &map)?;
    }
    if out.is_empty() {
        if let Some(e) = first_err {
            return Err(e);
        }
    }
    Ok(Built { items: out, more })
}

/// IMDb and TheTVDB ids of a show.
type ExternalIds = (Option<String>, Option<i64>);

/// Library entries that feed recommendations.
struct LibraryInputs {
    sources: Vec<discover::Source>,
    /// Genre ids on TMDB's scale, for movies and shows.
    tags: std::collections::HashMap<i64, Vec<i64>>,
    /// For shows, the ids their details stored.
    externals: std::collections::HashMap<i64, ExternalIds>,
}

fn discover_sources(c: &rusqlite::Connection, category: &str, provider: &str) -> AppResult<LibraryInputs> {
    let mut lib = LibraryInputs { sources: Vec::new(), tags: Default::default(), externals: Default::default() };
    for i in db::list_items_raw(c, category, None, false)?.into_iter().filter(|i| i.source == provider) {
        let Some(id) = i.external_id.as_deref().and_then(|e| e.parse::<i64>().ok()) else { continue };
        let genre_ids = |to_id: fn(&str) -> Option<i64>| {
            let mut ids: Vec<i64> = Vec::new();
            for g in i.extra["genres"].as_array().into_iter().flatten().filter_map(|g| g.as_str().and_then(to_id)) {
                if !ids.contains(&g) {
                    ids.push(g);
                }
            }
            ids
        };
        match category {
            "movie" => {
                lib.tags.insert(id, genre_ids(tmdb::genre_id));
            }
            "tv" => {
                lib.tags.insert(id, genre_ids(tmdb::tv_genre_for_tvmaze));
                if let Some(ids) = tvmaze::stored_external_ids(&i.extra) {
                    lib.externals.insert(id, ids);
                }
            }
            _ => {}
        }
        lib.sources.push(discover::Source { id, title: i.title, rating: i.rating });
    }
    Ok(lib)
}

/// Cached picks that are neither in the library nor ignored.
fn serve(
    state: &AppState,
    category: &str,
    provider: &str,
    items: &[Recommendation],
    ignored_ids: &std::collections::HashSet<i64>,
) -> AppResult<Vec<Recommendation>> {
    state.with_db(|c| {
        let mut out = Vec::with_capacity(items.len());
        for r in items {
            let hidden = r.source == provider && r.external_id.parse::<i64>().map_or(false, |id| ignored_ids.contains(&id));
            if !hidden && db::find_existing(c, category, &r.source, &r.external_id)?.is_none() {
                out.push(r.clone());
            }
        }
        Ok(out)
    })
}

/// Recommendations for the library of a category, served from a local cache.
///
/// Movies and shows are ranked on this computer from a saved pool of TMDB candidates, so a library
/// change only re-ranks the pool: TMDB is asked again only for titles whose recommendations are
/// missing or two weeks old, and for genre pages that are five days old or on a manual refresh. A
/// TV list that runs low is topped up with further matches. Games are rebuilt from IGDB when the
/// library changed and the list is at least 15 minutes old. Every list is regenerated daily so
/// seen picks rotate out. Rebuilds are spaced out.
#[tauri::command]
pub async fn discover_items(state: State<'_, AppState>, category: String, refresh: bool) -> AppResult<DiscoverResult> {
    use std::sync::atomic::Ordering;

    let provider = discover_source(&category)?;
    let settings = state.with_db(db::load_settings)?;
    let cache_key = discover_key(&category);
    let (lib, cache, ignored, seen) = state.with_db(|c| {
        let lib = discover_sources(c, &category, provider)?;
        let cache = db::get_setting(c, &cache_key)?.and_then(|s| serde_json::from_str::<DiscoverCache>(&s).ok());
        let ignored: Vec<IgnoredGame> = db::list_ignored(c)?.into_iter().filter(|g| g.source == provider).collect();
        let seen = db::list_seen(c, provider)?;
        Ok((lib, cache, ignored, seen))
    })?;
    let ignored_count = ignored.len() as i64;
    let ignored_ids: std::collections::HashSet<i64> = ignored.iter().filter_map(|g| g.external_id.parse().ok()).collect();

    if lib.sources.is_empty() {
        return Ok(DiscoverResult { items: Vec::new(), generated_at: 0, refresh_in: 0, ignored_count, more: false });
    }

    let years = state.with_db(|c| Ok(load_years(c, &category)))?;
    let now = Utc::now().timestamp();
    let sig = discover::signature(&lib.sources);
    let pooled = category != "game";
    let mut served = None;
    // Some(true) generates a new list, Some(false) re-ranks or tops up the current one.
    let plan = match &cache {
        None => Some(true),
        Some(c) if c.version < DISCOVER_VERSION || c.years != years => Some(true),
        Some(c) => {
            let age = now - c.generated_at;
            if age >= DISCOVER_TTL || (refresh && age >= DISCOVER_MIN_AGE) {
                Some(true)
            } else if c.signature != sig && (pooled || age >= DISCOVER_MIN_AGE) {
                Some(!pooled)
            } else if c.more && now - c.built_at >= TV_TOP_UP_GAP {
                let items = serve(&state, &category, provider, &c.items, &ignored_ids)?;
                let low = items.len() < TV_LOW_WATER;
                served = Some(items);
                low.then_some(false)
            } else {
                None
            }
        }
    };

    let mut cache = cache;
    if let Some(new_generation) = plan {
        if state.discover_busy.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            return err("Recommendations are already being built.");
        }
        let _guard = BusyGuard(&state.discover_busy);
        // Rebuilds are spaced out: a rebuild too soon after the last one waits for its turn.
        let wait = {
            let mut last = state.discover_last_try.lock().unwrap_or_else(|e| e.into_inner());
            let now = std::time::Instant::now();
            let slot = last.map_or(now, |t| (t + DISCOVER_RETRY_GAP).max(now));
            *last = Some(slot);
            slot - now
        };
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
        let cooling = discover::cooling(&seen, Utc::now().timestamp());
        let force = refresh && new_generation;
        let built = match category.as_str() {
            "movie" => build_movie_recommendations(&state, &settings, &lib, &ignored_ids, &years, &cooling, force).await?,
            "tv" => build_tv_recommendations(&state, &settings, &lib, &ignored_ids, &years, &cooling, force).await?,
            _ => Built {
                items: build_game_recommendations(&state, &settings, &lib.sources, &ignored_ids, &years, &cooling).await?,
                more: false,
            },
        };
        let built_at = Utc::now().timestamp();
        let generated_at = match (&cache, new_generation) {
            (Some(c), false) => c.generated_at,
            _ => built_at,
        };
        let fresh = DiscoverCache {
            version: DISCOVER_VERSION,
            years: years.clone(),
            signature: sig,
            generated_at,
            built_at,
            more: built.more,
            items: built.items,
        };
        let json = serde_json::to_string(&fresh).map_err(|e| crate::error::AppError::Msg(e.to_string()))?;
        state.with_db(|c| db::set_setting(c, &cache_key, &json))?;
        cache = Some(fresh);
        served = None;
    }

    let cache = cache.expect("cache exists after a rebuild");
    let items = match served {
        Some(items) => items,
        None => serve(&state, &category, provider, &cache.items, &ignored_ids)?,
    };
    Ok(DiscoverResult {
        items,
        generated_at: cache.generated_at,
        refresh_in: (DISCOVER_MIN_AGE - (Utc::now().timestamp() - cache.generated_at)).max(0),
        ignored_count,
        more: cache.more,
    })
}

/// Records recommendations that were on screen long enough to count as seen. `generation` is the
/// `generatedAt` of the list they came from.
#[tauri::command]
pub fn mark_discover_seen(state: State<'_, AppState>, generation: i64, games: Vec<SeenGame>) -> AppResult<()> {
    state.with_db(|c| db::mark_seen(c, generation, &games, Utc::now().timestamp()))
}

fn load_years(c: &rusqlite::Connection, category: &str) -> YearRange {
    db::get_setting(c, &years_key(category)).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

#[tauri::command]
pub fn get_discover_years(state: State<'_, AppState>, category: String) -> AppResult<YearRange> {
    state.with_db(|c| Ok(load_years(c, &category)))
}

/// Saves the release year range. A reversed range is swapped.
#[tauri::command]
pub fn set_discover_years(state: State<'_, AppState>, category: String, range: YearRange) -> AppResult<()> {
    let clamp = |y: Option<i32>| y.map(|y| y.clamp(1950, 2100));
    let (mut min, mut max) = (clamp(range.min), clamp(range.max));
    if let (Some(a), Some(b)) = (min, max) {
        if a > b {
            std::mem::swap(&mut min, &mut max);
        }
    }
    let json = serde_json::to_string(&YearRange { min, max }).map_err(|e| crate::error::AppError::Msg(e.to_string()))?;
    state.with_db(|c| db::set_setting(c, &years_key(&category), &json))
}

#[tauri::command]
pub fn ignore_game(state: State<'_, AppState>, game: IgnoredGame) -> AppResult<()> {
    state.with_db(|c| db::ignore_game(c, &game))
}

#[tauri::command]
pub fn unignore_game(state: State<'_, AppState>, source: String, external_id: String) -> AppResult<()> {
    state.with_db(|c| db::unignore_game(c, &source, &external_id))
}

#[tauri::command]
pub fn list_ignored_games(state: State<'_, AppState>, category: String) -> AppResult<Vec<IgnoredGame>> {
    let provider = discover_source(&category)?;
    state.with_db(|c| Ok(db::list_ignored(c)?.into_iter().filter(|g| g.source == provider).collect()))
}

/// The chosen platform names, or null when the question has not been answered yet.
/// An empty list means all platforms.
#[tauri::command]
pub fn get_discover_platforms(state: State<'_, AppState>) -> AppResult<Option<Vec<String>>> {
    state.with_db(|c| Ok(db::get_setting(c, PLATFORMS_KEY)?.and_then(|s| serde_json::from_str(&s).ok())))
}

#[tauri::command]
pub fn set_discover_platforms(state: State<'_, AppState>, platforms: Vec<String>) -> AppResult<()> {
    let json = serde_json::to_string(&platforms).map_err(|e| crate::error::AppError::Msg(e.to_string()))?;
    state.with_db(|c| db::set_setting(c, PLATFORMS_KEY, &json))
}

/// All IGDB platform names for the platform search. Fetched once, then kept for 30 days.
#[tauri::command]
pub async fn list_platforms(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Saved {
        fetched_at: i64,
        names: Vec<String>,
    }
    let now = Utc::now().timestamp();
    let saved = state.with_db(|c| Ok(db::get_setting(c, PLATFORM_LIST_KEY)?.and_then(|s| serde_json::from_str::<Saved>(&s).ok())))?;
    if let Some(s) = &saved {
        if now - s.fetched_at < PLATFORM_LIST_TTL && !s.names.is_empty() {
            return Ok(s.names.clone());
        }
    }
    let settings = state.with_db(db::load_settings)?;
    match igdb::platform_names(&state, &settings).await {
        Ok(names) => {
            let json = serde_json::to_string(&Saved { fetched_at: now, names: names.clone() })
                .map_err(|e| crate::error::AppError::Msg(e.to_string()))?;
            state.with_db(|c| db::set_setting(c, PLATFORM_LIST_KEY, &json))?;
            Ok(names)
        }
        Err(e) => match saved {
            Some(s) => Ok(s.names),
            None => Err(e),
        },
    }
}
