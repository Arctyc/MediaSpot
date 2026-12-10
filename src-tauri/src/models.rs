use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: i64,
    pub category: String,
    pub section: String,
    pub source: String,
    pub external_id: Option<String>,
    pub title: String,
    pub subtitle: Option<String>,
    pub summary: Option<String>,
    pub image_url: Option<String>,
    pub release_date: Option<String>,
    pub status: Option<String>,
    pub extra: Value, // { facts, genres, links, seriesName, seriesPosition }
    pub rating: i64,
    pub added_at: String,
    pub updated_at: String,
    pub last_refreshed: Option<String>,
    pub series_id: Option<i64>,
    pub series_title: Option<String>,
    pub series_position: Option<f64>,
    /// When the item was watched, read, or played (set on entering the done section).
    pub completed_at: Option<String>,
    pub sort_order: i64,
    pub tv: Option<TvProgress>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TvProgress {
    pub total: i64,
    pub aired: i64,
    pub watched_aired: i64,
    pub unaired: i64,
    pub series_ended: bool,
    pub caught_up: bool,
    pub fully_complete: bool,
    pub next_airdate: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Episode {
    pub id: i64,
    pub item_id: i64,
    pub external_id: Option<String>,
    pub season: i64,
    pub number: Option<i64>,
    pub name: Option<String>,
    pub airdate: Option<String>,
    pub airstamp: Option<String>,
    pub runtime: Option<i64>,
    pub summary: Option<String>,
    pub image_url: Option<String>,
    pub watched: bool,
    pub watched_at: Option<String>,
    pub aired: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeWithShow {
    pub episode: Episode,
    pub show_id: i64,
    pub show_title: String,
    pub show_image: Option<String>,
    pub remaining: i64,
    pub last_watched_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub source: String,
    pub external_id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub summary: Option<String>,
    pub image_url: Option<String>,
    pub year: Option<String>,
    pub in_library: bool,
}

/// A book series (grouping of items). Section is derived: "done" when every book is read.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesSummary {
    pub id: i64,
    pub category: String,
    pub title: String,
    pub section: String,
    pub image_url: Option<String>,
    pub book_count: i64,
    pub read_count: i64,
    pub authors: Option<String>,
    pub created_at: String,
    pub sort_order: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    Item,
    Series,
}

/// A card in a library grid: a single item or a book series.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct EntryRef {
    pub kind: EntryKind,
    pub id: i64,
}

/// Outcome of adding a provider series to the library in one go.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddSeriesResult {
    pub added: usize,
    pub in_series: usize,
    pub series_id: Option<i64>,
    pub failed: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesDetail {
    pub series: SeriesSummary,
    pub books: Vec<Item>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryData {
    pub items: Vec<Item>,
    pub series: Vec<SeriesSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemData {
    pub title: String,
    pub subtitle: Option<String>,
    pub summary: Option<String>,
    pub image_url: Option<String>,
    pub release_date: Option<String>,
    pub status: Option<String>,
    pub extra: Value,
    pub episodes: Option<Vec<EpisodeData>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EpisodeData {
    pub external_id: String,
    pub season: i64,
    pub number: Option<i64>,
    pub name: Option<String>,
    pub airdate: Option<String>,
    pub airstamp: Option<String>,
    pub runtime: Option<i64>,
    pub summary: Option<String>,
    pub image_url: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualItemInput {
    pub category: String,
    pub section: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub summary: Option<String>,
    pub image_url: Option<String>,
    pub release_date: Option<String>,
    pub status: Option<String>,
    pub series_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub tmdb_key: String,
    pub igdb_client_id: String,
    pub igdb_client_secret: String,
    pub hardcover_token: String,
    /// IGDB release region used to pick a game's release date; empty means not yet detected.
    pub igdb_region: String,
    /// Whether hovering a series stack's peeking cards previews them.
    pub series_hover_preview: bool,
    /// Category shown at startup: a category key, or "last" for the last viewed one.
    pub startup_category: String,
    /// Whether moving one unrated entry to the finished section asks for a rating.
    pub rating_prompt: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            tmdb_key: String::new(),
            igdb_client_id: String::new(),
            igdb_client_secret: String::new(),
            hardcover_token: String::new(),
            igdb_region: String::new(),
            series_hover_preview: true,
            startup_category: "movie".into(),
            rating_prompt: true,
        }
    }
}

/// Provider details for an item that is not in the library.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemPreview {
    pub category: String,
    pub source: String,
    pub external_id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub summary: Option<String>,
    pub image_url: Option<String>,
    pub release_date: Option<String>,
    pub status: Option<String>,
    pub extra: Value,
    /// For shows, every episode, none of them watched. Empty for other categories.
    pub episodes: Vec<Episode>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshSummary {
    pub refreshed: usize,
    pub failed: usize,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub db_path: String,
    pub version: String,
}
/// One recommended game, ranked against the library.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recommendation {
    pub source: String,
    pub external_id: String,
    pub title: String,
    /// Lead developer. Missing in lists saved by older versions.
    #[serde(default)]
    pub developer: Option<String>,
    pub summary: Option<String>,
    pub image_url: Option<String>,
    pub year: Option<String>,
    pub genres: Vec<String>,
    /// Provider rating out of 100.
    pub rating: Option<i64>,
    pub reason: String,
    /// Full platform names. Missing in lists saved by older versions.
    #[serde(default)]
    pub platforms: Vec<String>,
}

/// Release years to recommend from. Either end may be open.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct YearRange {
    pub min: Option<i32>,
    pub max: Option<i32>,
}

/// A recommendation that was on screen long enough to count as seen.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeenGame {
    pub source: String,
    pub external_id: String,
    pub title: String,
}

/// A game hidden from recommendations, kept with enough data to list it without the provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IgnoredGame {
    pub source: String,
    pub external_id: String,
    pub title: String,
    pub image_url: Option<String>,
    pub year: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverResult {
    pub items: Vec<Recommendation>,
    /// Unix seconds, 0 when nothing has been generated.
    pub generated_at: i64,
    /// Seconds until the list can be rebuilt.
    pub refresh_in: i64,
    pub ignored_count: i64,
    /// Further picks can be matched in when the list runs low.
    pub more: bool,
}
