use std::time::{Duration, Instant};

use reqwest::StatusCode;
use serde_json::{json, Value};

use super::{check, dedupe, extra, fact, join_opts, name_list, s, year_of};
use crate::discover::{Candidate, SourceMeta};
use crate::error::{err, AppError, AppResult};
use crate::models::{ItemData, SearchResult, Settings};
use crate::AppState;

const TOKEN_URL: &str = "https://id.twitch.tv/oauth2/token";
const API: &str = "https://api.igdb.com/v4";
const IMG: &str = "https://images.igdb.com/igdb/image/upload";

async fn token(state: &AppState, st: &Settings, force: bool) -> AppResult<String> {
    let id = st.igdb_client_id.trim();
    let secret = st.igdb_client_secret.trim();
    if id.is_empty() || secret.is_empty() {
        return err("IGDB Client ID / Client Secret are not set. Add them in Settings.");
    }
    if !force {
        let cached = state.igdb_token.lock().map(|g| g.clone()).unwrap_or(None);
        if let Some((tok, exp)) = cached {
            if Instant::now() < exp {
                return Ok(tok);
            }
        }
    }
    let resp = state
        .http
        .post(TOKEN_URL)
        .query(&[("client_id", id), ("client_secret", secret), ("grant_type", "client_credentials")])
        .send()
        .await?;
    let v: Value = check(resp, "Twitch authentication").await?.json().await?;
    let tok = s(&v["access_token"]).ok_or_else(|| AppError::Msg("Twitch did not return an access token".into()))?;
    let ttl = v["expires_in"].as_u64().unwrap_or(3600).saturating_sub(300).max(60);
    if let Ok(mut g) = state.igdb_token.lock() {
        *g = Some((tok.clone(), Instant::now() + Duration::from_secs(ttl)));
    }
    Ok(tok)
}

/// Minimum spacing between IGDB requests, keeping well under its four per second limit.
const MIN_GAP: Duration = Duration::from_millis(300);

/// Waits for this request's slot. Slots are handed out in order across the whole app.
async fn throttle(state: &AppState) {
    let wait = {
        let mut next = state.igdb_next_slot.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let slot = (*next).max(now);
        *next = slot + MIN_GAP;
        slot - now
    };
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
}

async fn igdb_post(state: &AppState, st: &Settings, endpoint: &str, body: String) -> AppResult<Value> {
    let mut tok = token(state, st, false).await?;
    for attempt in 0..3u64 {
        throttle(state).await;
        let resp = state
            .http
            .post(format!("{API}/{endpoint}"))
            .header("Client-ID", st.igdb_client_id.trim())
            .header("Accept", "application/json")
            .bearer_auth(&tok)
            .body(body.clone())
            .send()
            .await?;
        if resp.status() == StatusCode::UNAUTHORIZED && attempt == 0 {
            tok = token(state, st, true).await?;
            continue;
        }
        if resp.status() == StatusCode::TOO_MANY_REQUESTS && attempt < 2 {
            tokio::time::sleep(Duration::from_millis(1000 * (attempt + 1))).await;
            continue;
        }
        let v: Value = check(resp, "IGDB").await?.json().await?;
        return Ok(v);
    }
    err("IGDB request failed after retrying")
}

fn cover(v: &Value, size: &str) -> Option<String> {
    s(v).map(|id| format!("{IMG}/{size}/{id}.jpg"))
}

fn unix_date(v: &Value) -> Option<String> {
    v.as_i64()
        .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
        .map(|d| d.format("%Y-%m-%d").to_string())
}

fn companies(g: &Value, role: &str) -> Vec<String> {
    dedupe(
        g["involved_companies"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|c| c[role].as_bool() == Some(true))
                    .filter_map(|c| s(&c["company"]["name"]))
                    .collect()
            })
            .unwrap_or_default(),
    )
}

/// IGDB release region ids by the keys stored in settings.
fn region_id(key: &str) -> i64 {
    match key {
        "eu" => 1,
        "au" => 3,
        "nz" => 4,
        "jp" => 5,
        "cn" => 6,
        "asia" => 7,
        "ww" => 8,
        "kr" => 9,
        "br" => 10,
        _ => 2,
    }
}

/// Maps an OS locale such as "en-US" to a region key. Defaults to North America.
pub fn region_from_locale(locale: &str) -> &'static str {
    let country = locale
        .split(|c| c == '-' || c == '_')
        .skip(1)
        .find(|p| p.len() == 2)
        .map(|p| p.to_uppercase())
        .unwrap_or_default();
    match country.as_str() {
        "AU" => "au",
        "NZ" => "nz",
        "JP" => "jp",
        "CN" => "cn",
        "KR" => "kr",
        "BR" => "br",
        "HK" | "TW" | "SG" | "IN" | "TH" | "MY" | "ID" | "PH" | "VN" => "asia",
        "GB" | "IE" | "DE" | "FR" | "ES" | "IT" | "NL" | "BE" | "LU" | "SE" | "NO" | "DK" | "FI" | "IS" | "PL"
        | "PT" | "AT" | "CH" | "CZ" | "SK" | "HU" | "RO" | "BG" | "GR" | "HR" | "SI" | "EE" | "LV" | "LT"
        | "UA" | "RS" | "TR" | "ZA" => "eu",
        _ => "na",
    }
}

/// A game's release date for one region.
#[derive(Debug, PartialEq)]
struct Release {
    /// ISO date, absent when the game has no date yet.
    date: Option<String>,
    /// IGDB's display text such as "Mar 15, 2027", "2027" or "TBD".
    label: Option<String>,
    /// "day", "partial" (month, quarter or year only) or "tbd".
    precision: &'static str,
}

fn precision_of(entry: &Value) -> &'static str {
    match entry["date_format"].as_i64().or_else(|| entry["category"].as_i64()) {
        Some(7) => "tbd",
        Some(1..=6) => "partial",
        _ => "day",
    }
}

/// Earliest dated release in the region, falling back to worldwide, then any region.
fn pick_release(dates: &[Value], region: i64) -> Option<Release> {
    let in_region = |r: i64| dates.iter().filter(|d| d["region"].as_i64() == Some(r)).collect::<Vec<_>>();
    let mut set = in_region(region);
    if set.is_empty() {
        set = in_region(8);
    }
    if set.is_empty() {
        set = dates.iter().collect();
    }
    let dated = set
        .iter()
        .filter(|d| d["date"].as_i64().is_some())
        .min_by_key(|d| d["date"].as_i64().unwrap_or(i64::MAX));
    match dated {
        Some(d) => Some(Release { date: unix_date(&d["date"]), label: s(&d["human"]), precision: precision_of(d) }),
        None => set.first().map(|d| Release { date: None, label: s(&d["human"]), precision: "tbd" }),
    }
}

fn status_name(g: &Value) -> Option<String> {
    if let Some(n) = s(&g["game_status"]["status"]) {
        return Some(n);
    }
    let name = match g["status"].as_i64()? {
        0 => "Released",
        2 => "Alpha",
        3 => "Beta",
        4 => "Early Access",
        5 => "Offline",
        6 => "Cancelled",
        7 => "Rumored",
        8 => "Delisted",
        _ => return None,
    };
    Some(name.to_string())
}

/// Release dates, status and series collections. Optional data: failures yield `None`.
async fn release_and_series(state: &AppState, st: &Settings, id: i64) -> Option<Value> {
    let queries = [
        "game_status.status,collections.id,collections.name,release_dates.date,release_dates.region,\
         release_dates.human,release_dates.date_format",
        "status,collections.id,collections.name,release_dates.date,release_dates.region,\
         release_dates.human,release_dates.category",
    ];
    for fields in queries {
        let body = format!("fields {fields}; where id = {id}; limit 1;");
        if let Ok(v) = igdb_post(state, st, "games", body).await {
            return v.get(0).cloned();
        }
    }
    None
}

/// Remakes and remasters of a game as [{id, name, year}], remakes first. Failures yield an empty list.
async fn remakes_of(state: &AppState, st: &Settings, id: i64) -> Vec<Value> {
    let body = format!(
        "fields remakes.name,remakes.first_release_date,remasters.name,remasters.first_release_date; where id = {id}; limit 1;"
    );
    let Ok(v) = igdb_post(state, st, "games", body).await else { return Vec::new() };
    let Some(g) = v.get(0) else { return Vec::new() };
    ["remakes", "remasters"]
        .iter()
        .flat_map(|key| g[*key].as_array().cloned().unwrap_or_default())
        .filter_map(|r| {
            let rid = r["id"].as_i64()?;
            let name = s(&r["name"])?;
            Some(json!({ "id": rid.to_string(), "name": name, "year": year_of(&unix_date(&r["first_release_date"])) }))
        })
        .collect()
}

const STORES: &[(&str, &str)] = &[
    ("store.steampowered.com", "Steam"),
    ("gog.com", "GOG"),
    ("epicgames.com", "Epic Games Store"),
    ("itch.io", "itch.io"),
    ("nintendo.com", "Nintendo eShop"),
    ("nintendo.co", "Nintendo eShop"),
    ("playstation.com", "PlayStation Store"),
    ("xbox.com", "Xbox Store"),
    ("microsoft.com", "Microsoft Store"),
    ("apps.apple.com", "App Store"),
    ("play.google.com", "Google Play"),
    ("humblebundle.com", "Humble Store"),
];

const NON_OFFICIAL: &[&str] = &[
    "wikipedia.org", "fandom.com", "wikia.com", "twitter.com", "x.com", "facebook.com", "instagram.com",
    "youtube.com", "twitch.tv", "discord.gg", "discord.com", "reddit.com", "bsky.app", "tiktok.com",
];

/// Turn IGDB `websites` into [{label, url}] — storefronts plus the official site.
fn links_from_websites(g: &Value) -> Vec<Value> {
    let mut stores = Vec::new();
    let mut official = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for w in g["websites"].as_array().cloned().unwrap_or_default() {
        let Some(url) = s(&w["url"]) else { continue };
        let lower = url.to_lowercase();
        if let Some((_, label)) = STORES.iter().find(|(dom, _)| lower.contains(dom)) {
            if seen.insert(label.to_string()) {
                stores.push(json!({ "label": label, "url": url }));
            }
        } else if !NON_OFFICIAL.iter().any(|d| lower.contains(d)) && official.is_empty() {
            official.push(json!({ "label": "Official site", "url": url }));
        }
    }
    official.extend(stores);
    official
}

const SEARCH_FIELDS: &str = "name,summary,first_release_date,cover.image_id,involved_companies.company.name,\
     involved_companies.developer,platforms.abbreviation";

fn to_result(g: &Value) -> Option<SearchResult> {
    let id = g["id"].as_i64()?;
    let date = unix_date(&g["first_release_date"]);
    let devs = companies(g, "developer");
    let platforms: Vec<String> = g["platforms"]
        .as_array()
        .map(|a| a.iter().filter_map(|p| s(&p["abbreviation"])).take(4).collect())
        .unwrap_or_default();
    Some(SearchResult {
        source: "igdb".into(),
        external_id: id.to_string(),
        title: s(&g["name"]).unwrap_or_else(|| "Untitled".into()),
        subtitle: join_opts([devs.first().cloned(), (!platforms.is_empty()).then(|| platforms.join(", "))]),
        summary: s(&g["summary"]),
        image_url: cover(&g["cover"]["image_id"], "t_cover_big"),
        year: year_of(&date),
        in_library: false,
    })
}

pub async fn search(state: &AppState, st: &Settings, query: &str) -> AppResult<Vec<SearchResult>> {
    let q = query.replace('\\', "\\\\").replace('"', "\\\"");
    let body = format!("search \"{q}\"; fields {SEARCH_FIELDS}; where version_parent = null; limit 25;");
    let v = igdb_post(state, st, "games", body).await?;
    let arr = v.as_array().cloned().unwrap_or_default();
    Ok(arr.iter().filter_map(to_result).collect())
}

/// Every game in an IGDB collection (key like "igdb:123"), oldest first. Editions, and where the
/// provider supports the filter, DLC and expansions, are left out.
pub async fn collection_games(state: &AppState, st: &Settings, key: &str) -> AppResult<Vec<SearchResult>> {
    let id: i64 = key
        .strip_prefix("igdb:")
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| AppError::Msg("Invalid IGDB collection key".into()))?;
    let filters = [
        format!("collections = ({id}) & version_parent = null & parent_game = null"),
        format!("collections = ({id}) & version_parent = null"),
    ];
    let mut last = None;
    for f in filters {
        let body = format!("fields {SEARCH_FIELDS}; where {f}; sort first_release_date asc; limit 100;");
        match igdb_post(state, st, "games", body).await {
            Ok(v) => {
                let arr = v.as_array().cloned().unwrap_or_default();
                return Ok(arr.iter().filter_map(to_result).collect());
            }
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| AppError::Msg("IGDB request failed".into())))
}

pub async fn details(state: &AppState, st: &Settings, id: &str) -> AppResult<ItemData> {
    let id: i64 = id.trim().parse().map_err(|_| AppError::Msg("Invalid IGDB game id".into()))?;
    let body = format!(
        "fields name,summary,storyline,first_release_date,cover.image_id,genres.name,themes.name,\
         platforms.name,involved_companies.company.name,involved_companies.developer,\
         involved_companies.publisher,game_modes.name,total_rating,total_rating_count,websites.url; \
         where id = {id}; limit 1;"
    );
    let v = igdb_post(state, st, "games", body).await?;
    let g = v.get(0).cloned().ok_or_else(|| AppError::Msg("Game not found on IGDB".into()))?;

    let region = region_id(&st.igdb_region);
    let more = release_and_series(state, st, id).await.unwrap_or(Value::Null);
    let dates = more["release_dates"].as_array().cloned().unwrap_or_default();
    let release = pick_release(&dates, region);
    let status = status_name(&more);
    let first_date = unix_date(&g["first_release_date"]);
    let date = match &release {
        Some(r) if r.date.is_some() => r.date.clone(),
        _ => first_date,
    };
    let collections: Vec<Value> = more["collections"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|c| {
                    let id = c["id"].as_i64()?;
                    Some(json!({ "key": format!("igdb:{id}"), "name": s(&c["name"])? }))
                })
                .collect()
        })
        .unwrap_or_default();
    let devs = companies(&g, "developer");
    let pubs = companies(&g, "publisher");
    let platforms = name_list(&g["platforms"]);
    let modes = name_list(&g["game_modes"]);

    let mut facts = Vec::new();
    if let Some(d) = &date {
        let upcoming = d.as_str() > chrono::Utc::now().format("%Y-%m-%d").to_string().as_str();
        facts.push(fact(if upcoming { "Releases" } else { "Released" }, d.clone()));
    }
    if let Some(st) = status.as_ref().filter(|n| n.as_str() != "Released") {
        facts.push(fact("Status", st.clone()));
    }
    if !devs.is_empty() {
        facts.push(fact("Developer", devs.join(", ")));
    }
    if !pubs.is_empty() {
        facts.push(fact("Publisher", pubs.join(", ")));
    }
    if !platforms.is_empty() {
        facts.push(fact("Platforms", platforms.join(", ")));
    }
    if !modes.is_empty() {
        facts.push(fact("Modes", modes.join(", ")));
    }
    if let Some(r) = g["total_rating"].as_f64() {
        facts.push(fact("IGDB rating", format!("{r:.0} / 100")));
    }

    let mut genres = name_list(&g["genres"]);
    genres.extend(name_list(&g["themes"]));

    let mut ex = extra(facts, dedupe(genres));
    ex["links"] = Value::Array(links_from_websites(&g));
    ex["collections"] = Value::Array(collections);
    ex["remakes"] = Value::Array(remakes_of(state, st, id).await);
    if let Some(r) = &release {
        ex["releaseLabel"] = r.label.clone().map_or(Value::Null, Value::String);
        ex["releasePrecision"] = json!(r.precision);
    }

    Ok(ItemData {
        title: s(&g["name"]).unwrap_or_else(|| "Untitled".into()),
        subtitle: join_opts([year_of(&date), devs.first().cloned()]),
        summary: s(&g["summary"]).or_else(|| s(&g["storyline"])),
        image_url: cover(&g["cover"]["image_id"], "t_cover_big_2x"),
        release_date: date,
        status,
        extra: ex,
        episodes: None,
    })
}

// ---------------------------------------------------------------- discover

/// Genre and theme ids share one tag space; themes are offset so they never collide.
const THEME_TAG: i64 = 1000;

fn id_list(v: &Value) -> Vec<i64> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default()
}

fn tags_of(g: &Value) -> Vec<i64> {
    let mut tags = id_list(&g["genres"]);
    tags.extend(id_list(&g["themes"]).into_iter().map(|t| t + THEME_TAG));
    tags
}

fn join_ids(ids: &[i64]) -> String {
    ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")
}

/// Similar games and tags for library games, in a single request.
pub async fn game_meta(state: &AppState, st: &Settings, ids: &[i64]) -> AppResult<Vec<SourceMeta>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let body = format!(
        "fields id,similar_games,genres,themes,collections; where id = ({}); limit {};",
        join_ids(ids),
        ids.len().min(500)
    );
    let v = igdb_post(state, st, "games", body).await?;
    Ok(v.as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|g| Some(SourceMeta { id: g["id"].as_i64()?, similar: id_list(&g["similar_games"]), tags: tags_of(g), collections: id_list(&g["collections"]) }))
        .collect())
}

/// Games returned per page of tag candidates.
pub const TAG_PAGE: usize = 500;

/// One page of well-reviewed games sharing any of the given tags, most reviewed first, in a single
/// request. Empty on failure.
pub async fn tag_candidates(
    state: &AppState,
    st: &Settings,
    tags: &[i64],
    bounds: (Option<i64>, Option<i64>),
    page: usize,
) -> Vec<Candidate> {
    let genres: Vec<i64> = tags.iter().copied().filter(|t| *t < THEME_TAG).collect();
    let themes: Vec<i64> = tags.iter().copied().filter(|t| *t >= THEME_TAG).map(|t| t - THEME_TAG).collect();
    let mut matches = Vec::new();
    if !genres.is_empty() {
        matches.push(format!("genres = [{}]", join_ids(&genres)));
    }
    if !themes.is_empty() {
        matches.push(format!("themes = [{}]", join_ids(&themes)));
    }
    if matches.is_empty() {
        return Vec::new();
    }
    let mut common = "version_parent = null & total_rating_count >= 25 & first_release_date != null".to_string();
    if let Some(lo) = bounds.0 {
        common.push_str(&format!(" & first_release_date >= {lo}"));
    }
    if let Some(hi) = bounds.1 {
        common.push_str(&format!(" & first_release_date < {hi}"));
    }
    let attempts = [format!("({}) & {common}", matches.join(" | ")), format!("{} & {common}", matches[0])];
    for filter in attempts {
        let body = format!(
            "fields id,genres,themes,total_rating_count; where {filter}; sort total_rating_count desc, id asc; limit {TAG_PAGE}; offset {};",
            page * TAG_PAGE
        );
        if let Ok(v) = igdb_post(state, st, "games", body).await {
            return v
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|g| {
                    Some(Candidate { id: g["id"].as_i64()?, tags: tags_of(g), rating_count: g["total_rating_count"].as_i64().unwrap_or(0) })
                })
                .collect();
        }
    }
    Vec::new()
}

/// Names of every platform IGDB knows, sorted. One request.
pub async fn platform_names(state: &AppState, st: &Settings) -> AppResult<Vec<String>> {
    let v = igdb_post(state, st, "platforms", "fields name; sort name asc; limit 500;".into()).await?;
    let mut names: Vec<String> = v.as_array().into_iter().flatten().filter_map(|p| s(&p["name"])).collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    Ok(names)
}

/// A recommendation candidate with everything needed to show it.
pub struct Detail {
    pub candidate: Candidate,
    pub result: SearchResult,
    pub tag_names: Vec<(i64, String)>,
    pub platforms: Vec<String>,
    pub developer: Option<String>,
    /// IGDB collection (series) ids.
    pub collections: Vec<i64>,
    /// First release as unix seconds.
    pub released: Option<i64>,
    /// IGDB user and critic rating out of 100.
    pub rating: Option<i64>,
}

/// Display data for candidate games, in a single request.
pub async fn candidate_details(state: &AppState, st: &Settings, ids: &[i64]) -> AppResult<Vec<Detail>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let body = format!(
        "fields {SEARCH_FIELDS},genres.name,themes.name,platforms.name,collections,first_release_date,total_rating,total_rating_count; \
         where id = ({}) & version_parent = null; limit {};",
        join_ids(ids),
        ids.len().min(500)
    );
    let v = igdb_post(state, st, "games", body).await?;
    Ok(v.as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|g| {
            let result = to_result(g)?;
            let mut tag_names = Vec::new();
            for (key, offset) in [("genres", 0), ("themes", THEME_TAG)] {
                for x in g[key].as_array().into_iter().flatten() {
                    if let (Some(id), Some(name)) = (x["id"].as_i64(), s(&x["name"])) {
                        tag_names.push((id + offset, name));
                    }
                }
            }
            Some(Detail {
                candidate: Candidate {
                    id: g["id"].as_i64()?,
                    tags: tag_names.iter().map(|(t, _)| *t).collect(),
                    rating_count: g["total_rating_count"].as_i64().unwrap_or(0),
                },
                result,
                tag_names,
                platforms: g["platforms"].as_array().into_iter().flatten().filter_map(|p| s(&p["name"])).collect(),
                developer: companies(g, "developer").into_iter().next(),
                collections: id_list(&g["collections"]),
                released: g["first_release_date"].as_i64(),
                rating: g["total_rating"].as_f64().map(|r| r.round() as i64),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rd(region: i64, date: Option<i64>, human: &str, fmt: i64) -> Value {
        json!({ "region": region, "date": date, "human": human, "date_format": fmt })
    }

    // 2026-03-01, 2026-06-01, 2027-01-01 (UTC midnight)
    const MAR: i64 = 1_772_323_200;
    const JUN: i64 = 1_780_272_000;
    const JAN27: i64 = 1_798_761_600;

    #[test]
    fn prefers_requested_region_then_worldwide_then_any() {
        let dates = vec![rd(1, Some(MAR), "Mar 01, 2026", 0), rd(2, Some(JUN), "Jun 01, 2026", 0), rd(8, Some(JAN27), "Jan 01, 2027", 0)];
        assert_eq!(pick_release(&dates, 2).unwrap().date.as_deref(), Some("2026-06-01"));
        assert_eq!(pick_release(&dates, 5).unwrap().date.as_deref(), Some("2027-01-01"));
        let only_eu = vec![rd(1, Some(MAR), "Mar 01, 2026", 0)];
        assert_eq!(pick_release(&only_eu, 2).unwrap().date.as_deref(), Some("2026-03-01"));
    }

    #[test]
    fn earliest_platform_wins_within_a_region() {
        let dates = vec![rd(2, Some(JUN), "Jun", 0), rd(2, Some(MAR), "Mar", 0)];
        assert_eq!(pick_release(&dates, 2).unwrap().label.as_deref(), Some("Mar"));
    }

    #[test]
    fn undated_and_partial_releases() {
        let tbd = vec![rd(2, None, "TBD", 7)];
        let r = pick_release(&tbd, 2).unwrap();
        assert_eq!((r.date, r.precision), (None, "tbd"));
        let year = vec![rd(2, Some(JAN27), "2027", 2)];
        let r = pick_release(&year, 2).unwrap();
        assert_eq!((r.label.as_deref(), r.precision), (Some("2027"), "partial"));
        assert!(pick_release(&[], 2).is_none());
    }

    #[test]
    fn locale_maps_to_region() {
        assert_eq!(region_from_locale("en-US"), "na");
        assert_eq!(region_from_locale("en-GB"), "eu");
        assert_eq!(region_from_locale("de_DE"), "eu");
        assert_eq!(region_from_locale("ja-JP"), "jp");
        assert_eq!(region_from_locale("en"), "na");
        assert_eq!(region_from_locale(""), "na");
    }

    #[test]
    fn status_from_either_field_shape() {
        assert_eq!(status_name(&json!({ "game_status": { "status": "Early Access" } })).as_deref(), Some("Early Access"));
        assert_eq!(status_name(&json!({ "status": 4 })).as_deref(), Some("Early Access"));
        assert_eq!(status_name(&json!({})), None);
    }
}
