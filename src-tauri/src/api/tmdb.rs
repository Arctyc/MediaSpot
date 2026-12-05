use reqwest::{Client, RequestBuilder};
use serde_json::{json, Value};

use super::{check, extra, fact, join_opts, name_list, s, year_of};
use crate::error::{err, AppResult};
use crate::models::{ItemData, SearchResult};

const BASE: &str = "https://api.themoviedb.org/3";
const IMG: &str = "https://image.tmdb.org/t/p";

/// Supports both the v3 API key and the v4 "Read Access Token" (a JWT starting with eyJ).
fn authed(req: RequestBuilder, key: &str) -> RequestBuilder {
    let key = key.trim();
    if key.starts_with("eyJ") {
        req.bearer_auth(key)
    } else {
        req.query(&[("api_key", key)])
    }
}

fn require(key: &str) -> AppResult<()> {
    if key.trim().is_empty() {
        err("TMDB API key is not set. Add it in Settings.")
    } else {
        Ok(())
    }
}

pub async fn search(client: &Client, key: &str, query: &str) -> AppResult<Vec<SearchResult>> {
    require(key)?;
    let req = client
        .get(format!("{BASE}/search/movie"))
        .query(&[("query", query), ("include_adult", "false")]);
    let v: Value = check(authed(req, key).send().await?, "TMDB").await?.json().await?;
    let results = v["results"].as_array().cloned().unwrap_or_default();
    Ok(results
        .iter()
        .filter_map(|r| {
            let id = r["id"].as_i64()?;
            let release = s(&r["release_date"]);
            Some(SearchResult {
                source: "tmdb".into(),
                external_id: id.to_string(),
                title: s(&r["title"]).unwrap_or_else(|| "Untitled".into()),
                subtitle: None,
                summary: s(&r["overview"]),
                image_url: s(&r["poster_path"]).map(|p| format!("{IMG}/w185{p}")),
                year: year_of(&release),
                in_library: false,
            })
        })
        .collect())
}

pub async fn details(client: &Client, key: &str, id: &str) -> AppResult<ItemData> {
    require(key)?;
    let req = client
        .get(format!("{BASE}/movie/{}", id.trim()))
        .query(&[("append_to_response", "credits")]);
    let v: Value = check(authed(req, key).send().await?, "TMDB").await?.json().await?;

    let title = s(&v["title"]).unwrap_or_else(|| "Untitled".into());
    let release = s(&v["release_date"]);
    let directors: Vec<String> = v["credits"]["crew"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|c| c["job"].as_str() == Some("Director"))
                .filter_map(|c| s(&c["name"]))
                .collect()
        })
        .unwrap_or_default();
    let cast: Vec<String> = v["credits"]["cast"]
        .as_array()
        .map(|a| a.iter().take(6).filter_map(|c| s(&c["name"])).collect())
        .unwrap_or_default();

    let mut facts = Vec::new();
    if let Some(t) = s(&v["tagline"]) {
        facts.push(fact("Tagline", t));
    }
    if let Some(r) = &release {
        facts.push(fact("Released", r.clone()));
    }
    if let Some(rt) = v["runtime"].as_i64().filter(|x| *x > 0) {
        facts.push(fact("Runtime", format!("{}h {:02}m", rt / 60, rt % 60)));
    }
    if !directors.is_empty() {
        facts.push(fact(if directors.len() > 1 { "Directors" } else { "Director" }, directors.join(", ")));
    }
    if !cast.is_empty() {
        facts.push(fact("Starring", cast.join(", ")));
    }
    if let Some(l) = s(&v["original_language"]) {
        facts.push(fact("Original language", l.to_uppercase()));
    }
    if let Some(va) = v["vote_average"].as_f64().filter(|x| *x > 0.0) {
        facts.push(fact("TMDB score", format!("{va:.1} / 10")));
    }

    Ok(ItemData {
        subtitle: join_opts([year_of(&release), directors.first().cloned()]),
        title,
        summary: s(&v["overview"]),
        image_url: s(&v["poster_path"]).map(|p| format!("{IMG}/w500{p}")),
        release_date: release,
        status: s(&v["status"]),
        extra: {
            let mut e = extra(facts, name_list(&v["genres"]));
            if let (Some(id), Some(name)) = (v["belongs_to_collection"]["id"].as_i64(), s(&v["belongs_to_collection"]["name"])) {
                e["collections"] = json!([{ "key": format!("tmdb:{id}"), "name": collection_name(&name) }]);
            }
            e
        },
        episodes: None,
    })
}

/// TMDB names collections "<Series> Collection"; the series is named without the suffix.
fn collection_name(name: &str) -> String {
    let trimmed = name.trim().trim_end_matches(" Collection").trim();
    if trimmed.is_empty() { name.trim().to_string() } else { trimmed.to_string() }
}

/// Every movie of a TMDB collection (key like "tmdb:123"), oldest first.
pub async fn collection_movies(client: &Client, key: &str, collection_key: &str) -> AppResult<Vec<SearchResult>> {
    require(key)?;
    let id: i64 = collection_key
        .strip_prefix("tmdb:")
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| crate::error::AppError::Msg("Invalid TMDB collection key".into()))?;
    let req = client.get(format!("{BASE}/collection/{id}"));
    let v: Value = check(authed(req, key).send().await?, "TMDB").await?.json().await?;
    let mut parts = v["parts"].as_array().cloned().unwrap_or_default();
    // Undated (unannounced) entries last.
    parts.sort_by_key(|p| s(&p["release_date"]).unwrap_or_else(|| "9999".into()));
    Ok(parts
        .iter()
        .filter_map(|r| {
            let id = r["id"].as_i64()?;
            let release = s(&r["release_date"]);
            Some(SearchResult {
                source: "tmdb".into(),
                external_id: id.to_string(),
                title: s(&r["title"]).unwrap_or_else(|| "Untitled".into()),
                subtitle: None,
                summary: s(&r["overview"]),
                image_url: s(&r["poster_path"]).map(|p| format!("{IMG}/w185{p}")),
                year: year_of(&release),
                in_library: false,
            })
        })
        .collect())
}

/// TMDB movie genres. The ids are fixed by TMDB.
const GENRES: [(i64, &str); 19] = [
    (28, "Action"),
    (12, "Adventure"),
    (16, "Animation"),
    (35, "Comedy"),
    (80, "Crime"),
    (99, "Documentary"),
    (18, "Drama"),
    (10751, "Family"),
    (14, "Fantasy"),
    (36, "History"),
    (27, "Horror"),
    (10402, "Music"),
    (9648, "Mystery"),
    (10749, "Romance"),
    (878, "Science Fiction"),
    (10770, "TV Movie"),
    (53, "Thriller"),
    (10752, "War"),
    (37, "Western"),
];

pub fn genre_id(name: &str) -> Option<i64> {
    GENRES.iter().find(|(_, n)| n.eq_ignore_ascii_case(name.trim())).map(|(id, _)| *id)
}

pub fn genre_name(id: i64) -> Option<&'static str> {
    GENRES.iter().find(|(i, _)| *i == id).map(|(_, n)| *n)
}

/// A movie as TMDB lists it in recommendation and discover results.
#[derive(Debug, Clone)]
pub struct Listing {
    pub id: i64,
    pub title: String,
    pub summary: Option<String>,
    pub image_url: Option<String>,
    /// Release date as "YYYY-MM-DD".
    pub release_date: Option<String>,
    pub genre_ids: Vec<i64>,
    /// Average vote out of 10.
    pub vote_average: f64,
    pub vote_count: i64,
}

fn listings(v: &Value) -> Vec<Listing> {
    v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            Some(Listing {
                id: r["id"].as_i64()?,
                title: s(&r["title"])?,
                summary: s(&r["overview"]),
                image_url: s(&r["poster_path"]).map(|p| format!("{IMG}/w342{p}")),
                release_date: s(&r["release_date"]),
                genre_ids: r["genre_ids"].as_array().map(|a| a.iter().filter_map(|g| g.as_i64()).collect()).unwrap_or_default(),
                vote_average: r["vote_average"].as_f64().unwrap_or(0.0),
                vote_count: r["vote_count"].as_i64().unwrap_or(0),
            })
        })
        .collect()
}

/// TMDB's recommendations for a movie, best first (one page).
pub async fn recommendations(client: &Client, key: &str, id: i64) -> AppResult<Vec<Listing>> {
    require(key)?;
    let req = client.get(format!("{BASE}/movie/{id}/recommendations"));
    let v: Value = check(authed(req, key).send().await?, "TMDB").await?.json().await?;
    Ok(listings(&v))
}

/// How `discover` orders its results.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DiscoverSort {
    Popularity,
    Rating,
}

/// Movies in any of the given genres, within an optional release date range ("YYYY-MM-DD" bounds).
pub async fn discover(
    client: &Client,
    key: &str,
    genres: &[i64],
    from: Option<&str>,
    until: Option<&str>,
    sort: DiscoverSort,
    page: usize,
) -> AppResult<Vec<Listing>> {
    require(key)?;
    let mut query: Vec<(&str, String)> = vec![
        ("include_adult", "false".into()),
        ("include_video", "false".into()),
        ("page", (page + 1).to_string()),
    ];
    match sort {
        DiscoverSort::Popularity => {
            query.push(("sort_by", "popularity.desc".into()));
            query.push(("vote_count.gte", "200".into()));
        }
        DiscoverSort::Rating => {
            query.push(("sort_by", "vote_average.desc".into()));
            query.push(("vote_count.gte", "1500".into()));
        }
    }
    if !genres.is_empty() {
        query.push(("with_genres", genres.iter().map(|g| g.to_string()).collect::<Vec<_>>().join("|")));
    }
    if let Some(d) = from {
        query.push(("primary_release_date.gte", d.to_string()));
    }
    if let Some(d) = until {
        query.push(("primary_release_date.lte", d.to_string()));
    }
    let req = client.get(format!("{BASE}/discover/movie")).query(&query);
    let v: Value = check(authed(req, key).send().await?, "TMDB").await?.json().await?;
    Ok(listings(&v))
}

#[cfg(test)]
mod discover_tests {
    use super::*;

    #[test]
    fn genre_names_and_ids_round_trip() {
        assert_eq!(genre_id("Science Fiction"), Some(878));
        assert_eq!(genre_id(" drama "), Some(18));
        assert_eq!(genre_id("Unknown"), None);
        assert_eq!(genre_name(27), Some("Horror"));
        assert!(GENRES.iter().all(|(id, n)| genre_id(n) == Some(*id)));
    }

    #[test]
    fn parses_listings_and_skips_entries_without_a_title() {
        let v = serde_json::json!({ "results": [
            { "id": 1, "title": "A", "overview": "x", "poster_path": "/p.jpg", "release_date": "2020-05-01",
              "genre_ids": [28, 12], "vote_average": 7.5, "vote_count": 900 },
            { "id": 2, "title": "", "overview": "", "poster_path": null, "release_date": "", "genre_ids": [] },
            { "id": 3, "title": "C", "poster_path": null, "release_date": "", "genre_ids": [] }
        ]});
        let l = listings(&v);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].genre_ids, vec![28, 12]);
        assert_eq!(l[0].image_url.as_deref(), Some("https://image.tmdb.org/t/p/w342/p.jpg"));
        assert_eq!(l[0].vote_count, 900);
        assert_eq!(l[1].id, 3);
        assert!(l[1].release_date.is_none() && l[1].image_url.is_none());
    }
}

/// TMDB id of the TV show with the given IMDb or TheTVDB id.
pub async fn find_tv(client: &Client, key: &str, imdb: Option<&str>, tvdb: Option<i64>) -> AppResult<Option<i64>> {
    require(key)?;
    let lookups = [imdb.map(|i| (i.to_string(), "imdb_id")), tvdb.map(|t| (t.to_string(), "tvdb_id"))];
    for (id, source) in lookups.into_iter().flatten() {
        let req = client.get(format!("{BASE}/find/{id}")).query(&[("external_source", source)]);
        let v: Value = check(authed(req, key).send().await?, "TMDB").await?.json().await?;
        if let Some(found) = v["tv_results"].as_array().and_then(|a| a.first()).and_then(|r| r["id"].as_i64()) {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// Best YouTube video id for a title, preferring official trailers, then trailers, then teasers.
fn pick_video(v: &Value) -> Option<String> {
    let videos = v["results"].as_array()?;
    let youtube = |x: &&Value| x["site"].as_str() == Some("YouTube") && x["key"].as_str().is_some();
    let rank = |x: &Value| match (x["type"].as_str(), x["official"].as_bool().unwrap_or(false)) {
        (Some("Trailer"), true) => 0,
        (Some("Trailer"), false) => 1,
        (Some("Teaser"), true) => 2,
        (Some("Teaser"), false) => 3,
        _ => 4,
    };
    videos
        .iter()
        .filter(youtube)
        .filter(|x| rank(x) < 4)
        .min_by_key(|x| rank(x))
        .and_then(|x| s(&x["key"]))
}

/// YouTube id of a movie's or show's trailer. `kind` is "movie" or "tv".
pub async fn trailer(client: &Client, key: &str, kind: &str, id: &str) -> AppResult<Option<String>> {
    require(key)?;
    for language in [Some("en"), None] {
        let mut req = client.get(format!("{BASE}/{kind}/{}/videos", id.trim()));
        if let Some(l) = language {
            req = req.query(&[("include_video_language", format!("{l},null"))]);
        }
        let v: Value = check(authed(req, key).send().await?, "TMDB").await?.json().await?;
        if let Some(found) = pick_video(&v) {
            return Ok(Some(found));
        }
    }
    Ok(None)
}
