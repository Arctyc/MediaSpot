use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::{DateTime, Local, NaiveDate, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::Value;

use crate::error::{AppError, AppResult};
use crate::models::{
    Episode, EpisodeData, EpisodeWithShow, EntryKind, EntryRef, IgnoredGame, Item, ItemData, SeenGame, SeriesDetail, SeriesSummary,
    Settings, TvProgress,
};

const SCHEMA_VERSION: i64 = 7;

/// Static description of one category's table.
pub struct CategoryDef {
    pub key: &'static str,
    pub table: &'static str,
    /// Column holding the date the item was watched, read, or played.
    pub date_col: &'static str,
    pub sections: &'static [&'static str],
    pub has_status: bool,
    /// Table of series for categories whose items can be grouped.
    pub series_table: Option<&'static str>,
    extra_cols: &'static str,
}

static MOVIE: CategoryDef = CategoryDef {
    key: "movie",
    table: "movies",
    date_col: "watched_at",
    sections: &["active", "done"],
    has_status: true,
    series_table: Some("movie_series"),
    extra_cols: "status TEXT, series_id INTEGER REFERENCES movie_series (id) ON DELETE SET NULL, \
                 series_position REAL, watched_at TEXT",
};

static TV: CategoryDef = CategoryDef {
    key: "tv",
    table: "shows",
    date_col: "completed_at",
    sections: &["active", "todo", "done"],
    has_status: true,
    series_table: Some("show_series"),
    extra_cols: "status TEXT, series_id INTEGER REFERENCES show_series (id) ON DELETE SET NULL, \
                 series_position REAL, completed_at TEXT",
};

static BOOK: CategoryDef = CategoryDef {
    key: "book",
    table: "books",
    date_col: "read_at",
    sections: &["active", "todo", "done"],
    has_status: false,
    series_table: Some("book_series"),
    extra_cols: "series_id INTEGER REFERENCES book_series (id) ON DELETE SET NULL, \
                 series_position REAL, read_at TEXT",
};

static GAME: CategoryDef = CategoryDef {
    key: "game",
    table: "games",
    date_col: "played_at",
    sections: &["active", "todo", "done"],
    has_status: true,
    series_table: Some("game_series"),
    extra_cols: "status TEXT, series_id INTEGER REFERENCES game_series (id) ON DELETE SET NULL, \
                 series_position REAL, played_at TEXT",
};

static CATEGORIES: [&CategoryDef; 4] = [&MOVIE, &TV, &BOOK, &GAME];

pub fn category_def(category: &str) -> AppResult<&'static CategoryDef> {
    CATEGORIES
        .iter()
        .copied()
        .find(|d| d.key == category)
        .ok_or_else(|| AppError::Msg(format!("Unknown category '{category}'")))
}

const COMMON_COLS: &str = "section, sort_order, source, external_id, title, subtitle, summary, image_url, \
    release_date, extra, rating, added_at, updated_at, last_refreshed";

fn item_table_sql(def: &CategoryDef, table: &str) -> String {
    let sections = def.sections.iter().map(|s| format!("'{s}'")).collect::<Vec<_>>().join(",");
    let extra_cols = def.extra_cols;
    format!(
        "CREATE TABLE IF NOT EXISTS {table} (
            id             INTEGER PRIMARY KEY AUTOINCREMENT,
            section        TEXT NOT NULL CHECK (section IN ({sections})),
            sort_order     INTEGER NOT NULL DEFAULT 0,
            source         TEXT NOT NULL,
            external_id    TEXT,
            title          TEXT NOT NULL,
            subtitle       TEXT,
            summary        TEXT,
            image_url      TEXT,
            release_date   TEXT,
            extra          TEXT,
            rating         INTEGER NOT NULL DEFAULT 0 CHECK (rating BETWEEN 0 AND 10),
            added_at       TEXT NOT NULL,
            updated_at     TEXT NOT NULL,
            last_refreshed TEXT,
            {extra_cols},
            UNIQUE (source, external_id)
        );"
    )
}

fn episodes_table_sql(name: &str) -> String {
    format!(
        "CREATE TABLE IF NOT EXISTS {name} (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            item_id     INTEGER NOT NULL REFERENCES shows (id) ON DELETE CASCADE,
            external_id TEXT,
            season      INTEGER NOT NULL,
            number      INTEGER,
            name        TEXT,
            airdate     TEXT,
            airstamp    TEXT,
            runtime     INTEGER,
            summary     TEXT,
            image_url   TEXT,
            watched     INTEGER NOT NULL DEFAULT 0,
            watched_at  TEXT,
            UNIQUE (item_id, external_id)
        );"
    )
}

const EPISODES_INDEX: &str = "CREATE INDEX IF NOT EXISTS idx_episodes_item ON episodes (item_id, season, number);";

fn series_table_sql(table: &str) -> String {
    format!(
        "CREATE TABLE IF NOT EXISTS {table} (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            title       TEXT NOT NULL,
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL,
            sort_order  INTEGER NOT NULL DEFAULT 0,
            external_id TEXT
        );"
    )
}

fn category_tables_sql() -> String {
    let mut sql = String::new();
    for def in CATEGORIES {
        if let Some(st) = def.series_table {
            sql.push_str(&series_table_sql(st));
        }
    }
    for def in CATEGORIES {
        sql.push_str(&item_table_sql(def, def.table));
        sql.push_str(&format!(
            "CREATE INDEX IF NOT EXISTS idx_{t}_section ON {t} (section, sort_order);",
            t = def.table
        ));
        if def.series_table.is_some() {
            sql.push_str(&format!("CREATE INDEX IF NOT EXISTS idx_{t}_series ON {t} (series_id);", t = def.table));
        }
    }
    sql
}

fn schema_sql() -> String {
    format!(
        "CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS ignored_games (
             source TEXT NOT NULL,
             external_id TEXT NOT NULL,
             title TEXT NOT NULL,
             image_url TEXT,
             year TEXT,
             ignored_at TEXT NOT NULL,
             PRIMARY KEY (source, external_id)
         );
         CREATE TABLE IF NOT EXISTS provider_cache (
             key TEXT PRIMARY KEY,
             value TEXT NOT NULL,
             fetched_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS discover_seen (
             source TEXT NOT NULL,
             external_id TEXT NOT NULL,
             title TEXT NOT NULL,
             times_seen INTEGER NOT NULL,
             last_seen_at INTEGER NOT NULL,
             last_generation INTEGER NOT NULL,
             PRIMARY KEY (source, external_id)
         );
         {}{}{}{}",
        category_tables_sql(),
        episodes_table_sql("episodes"),
        EPISODES_INDEX,
        crate::history::TABLE_SQL
    )
}

pub fn now_str() -> String {
    Utc::now().to_rfc3339()
}

fn not_found() -> AppError {
    AppError::Msg("Item not found".into())
}

fn has_column(conn: &Connection, table: &str, col: &str) -> AppResult<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let cols = stmt
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(cols.iter().any(|c| c == col))
}

fn table_exists(conn: &Connection, table: &str) -> AppResult<bool> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

pub fn open(path: &Path) -> AppResult<Connection> {
    let conn = Connection::open(path)?;
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let mut normalize = false;
    if version < SCHEMA_VERSION && table_exists(&conn, "items")? {
        backup_before_migration(path, "v3")?;
        migrate_legacy(&conn)?;
        normalize = true;
    } else if (3..SCHEMA_VERSION).contains(&version) {
        backup_before_migration(path, if version < 5 { "v5" } else if version < 6 { "v6" } else { "v7" })?;
        if version == 3 {
            migrate_v3_to_v4(&conn)?;
            normalize = true;
        }
        if version < 5 {
            migrate_v4_to_v5(&conn)?;
        }
        if version < 6 {
            migrate_v5_to_v6(&conn)?;
        }
        migrate_v6_to_v7(&conn)?;
    }
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    conn.execute_batch(&schema_sql())?;
    conn.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))?;
    if normalize {
        normalize_book_order(&conn)?;
    }
    Ok(conn)
}

// ---------------------------------------------------------------- migration

/// Copies the database file next to itself once per schema version, before it is migrated.
fn backup_before_migration(path: &Path, tag: &str) -> AppResult<()> {
    let backup = path.with_file_name(format!("mediaspot.pre-{tag}-backup.db"));
    if !backup.exists() {
        std::fs::copy(path, &backup)
            .map_err(|e| AppError::Msg(format!("Could not back up the database before migrating: {e}")))?;
    }
    Ok(())
}

fn count(conn: &Connection, sql: &str) -> AppResult<i64> {
    Ok(conn.query_row(sql, [], |r| r.get(0))?)
}

/// Splits the legacy `items` table into one table per category. Runs in a single
/// transaction and aborts (rolling back) if any row count differs afterwards.
fn migrate_legacy(conn: &Connection) -> AppResult<()> {
    // Legacy versions before 2 lack the series columns.
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS series (
            id INTEGER PRIMARY KEY AUTOINCREMENT, category TEXT NOT NULL, title TEXT NOT NULL,
            created_at TEXT NOT NULL, updated_at TEXT NOT NULL
         );",
    )?;
    if !has_column(conn, "items", "series_id")? {
        conn.execute_batch("ALTER TABLE items ADD COLUMN series_id INTEGER;")?;
    }
    if !has_column(conn, "items", "series_position")? {
        conn.execute_batch("ALTER TABLE items ADD COLUMN series_position REAL;")?;
    }

    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let result = run_legacy_copy(conn);
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    result
}

fn legacy_copy_sql(def: &CategoryDef) -> String {
    let (cols, exprs) = match def.key {
        "movie" => ("status, watched_at", "status, NULL"),
        "tv" => (
            "status, completed_at",
            "status, CASE WHEN section = 'done' THEN \
             (SELECT MAX(e.watched_at) FROM episodes e WHERE e.item_id = items.id AND e.watched = 1) END",
        ),
        "book" => ("series_id, series_position, read_at", "series_id, series_position, NULL"),
        _ => ("status, played_at", "status, NULL"),
    };
    format!(
        "INSERT INTO {table} (id, {COMMON_COLS}, {cols})
         SELECT id, section,
                ROW_NUMBER() OVER (PARTITION BY section ORDER BY added_at DESC, id DESC) - 1,
                source, external_id, title, subtitle, summary, image_url, release_date, extra,
                rating, added_at, updated_at, last_refreshed, {exprs}
         FROM items WHERE category = '{key}'",
        table = def.table,
        key = def.key
    )
}

/// Rebuilds `books` so its section check allows "todo", and adds series ordering.
fn migrate_v3_to_v4(conn: &Connection) -> AppResult<()> {
    if !has_column(conn, "book_series", "sort_order")? {
        conn.execute_batch("ALTER TABLE book_series ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0;")?;
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let result = run_books_rebuild(conn);
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    result
}

/// Adds game status and series support, and an external id on series tables.
fn migrate_v4_to_v5(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(&series_table_sql("game_series"))?;
    for (table, col, ddl) in [
        ("book_series", "external_id", "ALTER TABLE book_series ADD COLUMN external_id TEXT;"),
        ("games", "status", "ALTER TABLE games ADD COLUMN status TEXT;"),
        (
            "games",
            "series_id",
            "ALTER TABLE games ADD COLUMN series_id INTEGER REFERENCES game_series (id) ON DELETE SET NULL;",
        ),
        ("games", "series_position", "ALTER TABLE games ADD COLUMN series_position REAL;"),
    ] {
        if !has_column(conn, table, col)? {
            conn.execute_batch(ddl)?;
        }
    }
    conn.execute_batch("PRAGMA user_version = 5;")?;
    Ok(())
}

/// Adds series support to movies.
fn migrate_v5_to_v6(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(&series_table_sql("movie_series"))?;
    conn.execute_batch(&item_table_sql(&MOVIE, "movies"))?;
    for (col, ddl) in [
        (
            "series_id",
            "ALTER TABLE movies ADD COLUMN series_id INTEGER REFERENCES movie_series (id) ON DELETE SET NULL;",
        ),
        ("series_position", "ALTER TABLE movies ADD COLUMN series_position REAL;"),
    ] {
        if !has_column(conn, "movies", col)? {
            conn.execute_batch(ddl)?;
        }
    }
    conn.execute_batch("PRAGMA user_version = 6;")?;
    Ok(())
}

/// Rebuilds `shows` so its section check allows "todo", and adds series support.
fn migrate_v6_to_v7(conn: &Connection) -> AppResult<()> {
    if has_column(conn, "shows", "series_id")? {
        return Ok(());
    }
    conn.execute_batch(&series_table_sql("show_series"))?;
    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let result = run_shows_rebuild(conn);
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    result
}

fn run_shows_rebuild(conn: &Connection) -> AppResult<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(&item_table_sql(&TV, "shows_v7"))?;
    tx.execute_batch(&format!(
        "INSERT INTO shows_v7 (id, {COMMON_COLS}, status, completed_at)
         SELECT id, {COMMON_COLS}, status, completed_at FROM shows;"
    ))?;
    if count(&tx, "SELECT COUNT(*) FROM shows")? != count(&tx, "SELECT COUNT(*) FROM shows_v7")? {
        return Err(AppError::Msg("Migration check failed for shows".into()));
    }
    tx.execute_batch("DROP TABLE shows; ALTER TABLE shows_v7 RENAME TO shows;")?;
    if count(&tx, "SELECT COUNT(*) FROM pragma_foreign_key_check")? > 0 {
        return Err(AppError::Msg("Migration check failed: foreign key violations".into()));
    }
    tx.execute_batch("PRAGMA user_version = 7;")?;
    tx.commit()?;
    Ok(())
}

fn run_books_rebuild(conn: &Connection) -> AppResult<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(&item_table_sql(&BOOK, "books_v4"))?;
    tx.execute_batch(&format!(
        "INSERT INTO books_v4 (id, {COMMON_COLS}, series_id, series_position, read_at)
         SELECT id, {COMMON_COLS}, series_id, series_position, read_at FROM books;"
    ))?;
    if count(&tx, "SELECT COUNT(*) FROM books")? != count(&tx, "SELECT COUNT(*) FROM books_v4")? {
        return Err(AppError::Msg("Migration check failed for books".into()));
    }
    tx.execute_batch("DROP TABLE books; ALTER TABLE books_v4 RENAME TO books;")?;
    if count(&tx, "SELECT COUNT(*) FROM pragma_foreign_key_check")? > 0 {
        return Err(AppError::Msg("Migration check failed: foreign key violations".into()));
    }
    tx.execute_batch("PRAGMA user_version = 4;")?;
    tx.commit()?;
    Ok(())
}

/// Gives books and series one shared order per section: series first by title, then books.
fn normalize_book_order(conn: &Connection) -> AppResult<()> {
    let series = list_series(conn, "book")?;
    for section in BOOK.sections {
        let mut entries: Vec<EntryRef> = series
            .iter()
            .filter(|s| s.section == *section)
            .map(|s| EntryRef { kind: EntryKind::Series, id: s.id })
            .collect();
        entries.extend(
            list_items_raw(conn, "book", Some(section), true)?
                .iter()
                .map(|b| EntryRef { kind: EntryKind::Item, id: b.id }),
        );
        write_entry_order(conn, &BOOK, &entries)?;
    }
    Ok(())
}

fn run_legacy_copy(conn: &Connection) -> AppResult<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(&category_tables_sql())?;
    tx.execute_batch(&episodes_table_sql("episodes_v3"))?;

    tx.execute_batch(
        "INSERT INTO book_series (id, title, created_at, updated_at)
         SELECT id, title, created_at, updated_at FROM series WHERE category = 'book';",
    )?;
    for def in CATEGORIES {
        tx.execute_batch(&legacy_copy_sql(def))?;
    }
    tx.execute_batch(
        "INSERT INTO episodes_v3 (id, item_id, external_id, season, number, name, airdate, airstamp,
                                  runtime, summary, image_url, watched, watched_at)
         SELECT id, item_id, external_id, season, number, name, airdate, airstamp,
                runtime, summary, image_url, watched, watched_at
         FROM episodes WHERE item_id IN (SELECT id FROM items WHERE category = 'tv');",
    )?;

    for def in CATEGORIES {
        let old = count(&tx, &format!("SELECT COUNT(*) FROM items WHERE category = '{}'", def.key))?;
        let new = count(&tx, &format!("SELECT COUNT(*) FROM {}", def.table))?;
        if old != new {
            return Err(AppError::Msg(format!(
                "Migration check failed for {}: {old} rows before, {new} after",
                def.table
            )));
        }
    }
    let old_eps = count(
        &tx,
        "SELECT COUNT(*) FROM episodes WHERE item_id IN (SELECT id FROM items WHERE category = 'tv')",
    )?;
    let new_eps = count(&tx, "SELECT COUNT(*) FROM episodes_v3")?;
    let old_series = count(&tx, "SELECT COUNT(*) FROM series WHERE category = 'book'")?;
    let new_series = count(&tx, "SELECT COUNT(*) FROM book_series")?;
    if old_eps != new_eps || old_series != new_series {
        return Err(AppError::Msg("Migration check failed for episodes or series".into()));
    }

    tx.execute_batch(
        "DROP TABLE episodes;
         ALTER TABLE episodes_v3 RENAME TO episodes;
         DROP TABLE items;
         DROP TABLE series;",
    )?;
    tx.execute_batch(EPISODES_INDEX)?;
    if count(&tx, "SELECT COUNT(*) FROM pragma_foreign_key_check")? > 0 {
        return Err(AppError::Msg("Migration check failed: foreign key violations".into()));
    }
    tx.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))?;
    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------------- settings

pub fn load_settings(conn: &Connection) -> AppResult<Settings> {
    let mut stmt = conn.prepare("SELECT key, value FROM settings")?;
    let map = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<HashMap<String, String>, _>>()?;
    let get = |k: &str| map.get(k).cloned().unwrap_or_default();
    Ok(Settings {
        tmdb_key: get("tmdb_key"),
        igdb_client_id: get("igdb_client_id"),
        igdb_client_secret: get("igdb_client_secret"),
        hardcover_token: get("hardcover_token"),
        igdb_region: get("igdb_region"),
        series_hover_preview: get("series_hover_preview") != "false",
        startup_category: match get("startup_category").as_str() {
            "" => Settings::default().startup_category,
            v => v.to_string(),
        },
        rating_prompt: get("rating_prompt") != "false",
    })
}

pub fn ignore_game(conn: &Connection, g: &IgnoredGame) -> AppResult<()> {
    conn.execute(
        "INSERT INTO ignored_games (source, external_id, title, image_url, year, ignored_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(source, external_id) DO NOTHING",
        params![g.source, g.external_id, g.title, g.image_url, g.year, now_str()],
    )?;
    Ok(())
}

pub fn unignore_game(conn: &Connection, source: &str, external_id: &str) -> AppResult<()> {
    conn.execute("DELETE FROM ignored_games WHERE source = ?1 AND external_id = ?2", params![source, external_id])?;
    Ok(())
}

/// Ignored games, most recently ignored first.
pub fn list_ignored(conn: &Connection) -> AppResult<Vec<IgnoredGame>> {
    let mut stmt = conn.prepare(
        "SELECT source, external_id, title, image_url, year FROM ignored_games ORDER BY ignored_at DESC, rowid DESC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(IgnoredGame { source: r.get(0)?, external_id: r.get(1)?, title: r.get(2)?, image_url: r.get(3)?, year: r.get(4)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Records games shown in the list generated at `generation`. The showing count rises once per list.
pub fn mark_seen(conn: &Connection, generation: i64, games: &[SeenGame], now: i64) -> AppResult<()> {
    let tx = conn.unchecked_transaction()?;
    for g in games {
        tx.execute(
            "INSERT INTO discover_seen (source, external_id, title, times_seen, last_seen_at, last_generation)
             VALUES (?1, ?2, ?3, 1, ?4, ?5)
             ON CONFLICT(source, external_id) DO UPDATE SET
                 title = excluded.title,
                 times_seen = times_seen + CASE WHEN last_generation = excluded.last_generation THEN 0 ELSE 1 END,
                 last_seen_at = excluded.last_seen_at,
                 last_generation = excluded.last_generation",
            params![g.source, g.external_id, g.title, now, generation],
        )?;
    }
    tx.execute("DELETE FROM discover_seen WHERE last_seen_at < ?1", [now - crate::discover::SEEN_FORGET_SECS])?;
    tx.commit()?;
    Ok(())
}

/// Seen history for one provider, keyed by the provider's numeric game id.
pub fn list_seen(conn: &Connection, source: &str) -> AppResult<HashMap<i64, crate::discover::Seen>> {
    let mut stmt = conn.prepare("SELECT external_id, times_seen, last_seen_at FROM discover_seen WHERE source = ?1")?;
    let rows = stmt
        .query_map([source], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, times, last_seen)| Some((id.parse().ok()?, crate::discover::Seen { times, last_seen })))
        .collect())
}

/// A saved provider response and the Unix second it was fetched.
pub fn get_cached(conn: &Connection, key: &str) -> AppResult<Option<(String, i64)>> {
    Ok(conn
        .query_row("SELECT value, fetched_at FROM provider_cache WHERE key = ?1", [key], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?)
}

pub fn put_cached(conn: &Connection, key: &str, value: &str, fetched_at: i64) -> AppResult<()> {
    conn.execute(
        "INSERT INTO provider_cache (key, value, fetched_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, fetched_at = excluded.fetched_at",
        params![key, value, fetched_at],
    )?;
    Ok(())
}

pub fn get_setting(conn: &Connection, key: &str) -> AppResult<Option<String>> {
    Ok(conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?)
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> AppResult<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub fn save_settings(conn: &Connection, s: &Settings) -> AppResult<()> {
    let hover = s.series_hover_preview.to_string();
    let rating_prompt = s.rating_prompt.to_string();
    let pairs = [
        ("tmdb_key", &s.tmdb_key),
        ("igdb_client_id", &s.igdb_client_id),
        ("igdb_client_secret", &s.igdb_client_secret),
        ("hardcover_token", &s.hardcover_token),
        ("igdb_region", &s.igdb_region),
        ("series_hover_preview", &hover),
        ("startup_category", &s.startup_category),
        ("rating_prompt", &rating_prompt),
    ];
    for (k, v) in pairs {
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![k, v.trim()],
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------- items

fn item_select(def: &CategoryDef) -> String {
    let status = if def.has_status { "i.status" } else { "NULL" };
    let (series_id, series_title, series_pos, join) = match def.series_table {
        Some(st) => (
            "i.series_id".to_string(),
            "s.title".to_string(),
            "i.series_position".to_string(),
            format!(" LEFT JOIN {st} s ON s.id = i.series_id"),
        ),
        None => ("NULL".into(), "NULL".into(), "NULL".into(), String::new()),
    };
    format!(
        "SELECT i.id, '{key}', i.section, i.source, i.external_id, i.title, i.subtitle, i.summary, \
         i.image_url, i.release_date, {status}, i.extra, i.rating, i.added_at, i.updated_at, \
         i.last_refreshed, {series_id}, {series_title}, {series_pos}, i.{date}, i.sort_order \
         FROM {table} i{join}",
        key = def.key,
        date = def.date_col,
        table = def.table
    )
}

fn row_to_item(r: &Row) -> rusqlite::Result<Item> {
    let extra: Option<String> = r.get(11)?;
    Ok(Item {
        id: r.get(0)?,
        category: r.get(1)?,
        section: r.get(2)?,
        source: r.get(3)?,
        external_id: r.get(4)?,
        title: r.get(5)?,
        subtitle: r.get(6)?,
        summary: r.get(7)?,
        image_url: r.get(8)?,
        release_date: r.get(9)?,
        status: r.get(10)?,
        extra: extra
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(Value::Null),
        rating: r.get(12)?,
        added_at: r.get(13)?,
        updated_at: r.get(14)?,
        last_refreshed: r.get(15)?,
        series_id: r.get(16)?,
        series_title: r.get(17)?,
        series_position: r.get(18)?,
        completed_at: r.get(19)?,
        sort_order: r.get(20)?,
        tv: None,
    })
}

fn attach_tv(conn: &Connection, item: &mut Item) -> AppResult<()> {
    if item.category == "tv" {
        let eps = list_episodes_for(conn, item.id, item.source == "manual")?;
        item.tv = Some(compute_progress(&eps, item.status.as_deref()));
    }
    Ok(())
}

pub fn get_item(conn: &Connection, category: &str, id: i64) -> AppResult<Item> {
    let def = category_def(category)?;
    let mut item = conn
        .query_row(&format!("{} WHERE i.id = ?1", item_select(def)), [id], row_to_item)
        .optional()?
        .ok_or_else(not_found)?;
    attach_tv(conn, &mut item)?;
    Ok(item)
}

/// Items of a category in manual order. `only_ungrouped` excludes books that belong to a series.
pub fn list_items_raw(conn: &Connection, category: &str, section: Option<&str>, only_ungrouped: bool) -> AppResult<Vec<Item>> {
    let def = category_def(category)?;
    let ungrouped = if def.series_table.is_some() { "i.series_id IS NULL" } else { "1" };
    let sql = format!(
        "{} WHERE (?1 IS NULL OR i.section = ?1) AND (?2 = 0 OR {ungrouped})
         ORDER BY i.sort_order, i.id DESC",
        item_select(def)
    );
    let mut stmt = conn.prepare(&sql)?;
    let items = stmt
        .query_map(params![section, only_ungrouped as i64], row_to_item)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(items)
}

pub fn list_items(conn: &Connection, category: &str, only_ungrouped: bool) -> AppResult<Vec<Item>> {
    let mut items = list_items_raw(conn, category, None, only_ungrouped)?;
    for it in items.iter_mut() {
        attach_tv(conn, it)?;
    }
    Ok(items)
}

pub fn find_existing(conn: &Connection, category: &str, source: &str, external_id: &str) -> AppResult<Option<i64>> {
    let def = category_def(category)?;
    Ok(conn
        .query_row(
            &format!("SELECT id FROM {} WHERE source = ?1 AND external_id = ?2", def.table),
            params![source, external_id],
            |r| r.get(0),
        )
        .optional()?)
}

fn series_position_of(d: &ItemData) -> Option<f64> {
    d.extra.get("seriesPosition").and_then(|v| v.as_f64())
}

fn check_section(def: &CategoryDef, section: &str) -> AppResult<()> {
    if def.sections.contains(&section) {
        Ok(())
    } else {
        Err(AppError::Msg(format!("Unknown section '{section}' for {}", def.key)))
    }
}

/// Writes the columns that only some categories have.
fn set_specifics(conn: &Connection, def: &CategoryDef, id: i64, d: &ItemData) -> AppResult<()> {
    if def.has_status {
        conn.execute(&format!("UPDATE {} SET status = ?1 WHERE id = ?2", def.table), params![d.status, id])?;
    }
    if def.series_table.is_some() {
        conn.execute(
            &format!("UPDATE {} SET series_position = COALESCE(?1, series_position) WHERE id = ?2", def.table),
            params![series_position_of(d), id],
        )?;
    }
    Ok(())
}

/// New items go to the top of their section.
pub fn insert_item(
    conn: &Connection,
    category: &str,
    section: &str,
    source: &str,
    external_id: Option<&str>,
    d: &ItemData,
) -> AppResult<i64> {
    let def = category_def(category)?;
    check_section(def, section)?;
    let tx = conn.unchecked_transaction()?;
    let now = now_str();
    let refreshed = if source == "manual" { None } else { Some(now.clone()) };
    let order: i64 = if def.series_table.is_some() {
        top_order(&tx, def)?
    } else {
        tx.query_row(
            &format!("SELECT COALESCE(MIN(sort_order), 1) - 1 FROM {} WHERE section = ?1", def.table),
            [section],
            |r| r.get(0),
        )?
    };
    tx.execute(
        &format!(
            "INSERT INTO {} (section, sort_order, source, external_id, title, subtitle, summary,
                             image_url, release_date, extra, rating, added_at, updated_at, last_refreshed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0, ?11, ?11, ?12)",
            def.table
        ),
        params![
            section, order, source, external_id, d.title, d.subtitle, d.summary,
            d.image_url, d.release_date, d.extra.to_string(), now, refreshed
        ],
    )?;
    let id = tx.last_insert_rowid();
    set_specifics(&tx, def, id, d)?;
    if section == "done" {
        tx.execute(&format!("UPDATE {} SET {} = ?1 WHERE id = ?2", def.table, def.date_col), params![now, id])?;
    }
    tx.commit()?;
    Ok(id)
}

pub fn update_item_data(conn: &Connection, category: &str, id: i64, d: &ItemData) -> AppResult<()> {
    let def = category_def(category)?;
    let now = now_str();
    let n = conn.execute(
        &format!(
            "UPDATE {} SET title = ?1, subtitle = ?2, summary = ?3, image_url = ?4, release_date = ?5,
                    extra = ?6, updated_at = ?7, last_refreshed = ?7
             WHERE id = ?8",
            def.table
        ),
        params![d.title, d.subtitle, d.summary, d.image_url, d.release_date, d.extra.to_string(), now, id],
    )?;
    if n == 0 {
        return Err(not_found());
    }
    set_specifics(conn, def, id, d)
}

/// Sets one key of an item's `extra` without touching its other data or timestamps.
pub fn set_extra_field(conn: &Connection, category: &str, id: i64, key: &str, value: Value) -> AppResult<()> {
    let def = category_def(category)?;
    let table = def.table;
    let raw: Option<String> = conn
        .query_row(&format!("SELECT extra FROM {table} WHERE id = ?1"), [id], |r| r.get(0))
        .optional()?
        .ok_or_else(not_found)?;
    let mut extra: Value = raw.and_then(|r| serde_json::from_str(&r).ok()).unwrap_or_else(|| serde_json::json!({}));
    if !extra.is_object() {
        extra = serde_json::json!({});
    }
    extra[key] = value;
    conn.execute(&format!("UPDATE {table} SET extra = ?1 WHERE id = ?2"), params![extra.to_string(), id])?;
    Ok(())
}

/// An order value above every item and series of a category.
fn top_order(conn: &Connection, def: &CategoryDef) -> AppResult<i64> {
    let series = def.series_table.unwrap_or(def.table);
    Ok(conn.query_row(
        &format!(
            "SELECT COALESCE(MIN(so), 1) - 1 FROM
               (SELECT sort_order AS so FROM {} UNION ALL SELECT sort_order FROM {series})",
            def.table
        ),
        [],
        |r| r.get(0),
    )?)
}

/// Where a moved item lands within its destination section.
pub enum Place {
    Top,
    End,
    /// Takes the slot of the given item; that item and those after it shift down.
    At(i64),
}

fn section_ids(conn: &Connection, def: &CategoryDef, section: &str) -> AppResult<Vec<i64>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT id FROM {} WHERE section = ?1 ORDER BY sort_order, id DESC",
        def.table
    ))?;
    let ids = stmt.query_map([section], |r| r.get(0))?.collect::<Result<Vec<i64>, _>>()?;
    Ok(ids)
}

fn current_section(conn: &Connection, def: &CategoryDef, id: i64) -> AppResult<String> {
    conn.query_row(&format!("SELECT section FROM {} WHERE id = ?1", def.table), [id], |r| r.get(0))
        .optional()?
        .ok_or_else(not_found)
}

/// Changes an item's section and stamps or clears its done date.
fn apply_section(conn: &Connection, def: &CategoryDef, id: i64, section: &str) -> AppResult<()> {
    let now = now_str();
    let date = if section == "done" { Some(now.clone()) } else { None };
    conn.execute(
        &format!("UPDATE {} SET section = ?1, {} = ?2, updated_at = ?3 WHERE id = ?4", def.table, def.date_col),
        params![section, date, now, id],
    )?;
    Ok(())
}

fn place_item(conn: &Connection, def: &CategoryDef, id: i64, section: &str, place: Place) -> AppResult<()> {
    check_section(def, section)?;
    let from_section = current_section(conn, def, id)?;
    let tx = conn.unchecked_transaction()?;
    let mut ids = section_ids(&tx, def, section)?;
    let at = match place {
        Place::Top => 0,
        Place::End => ids.len(),
        Place::At(target) => {
            if target == id {
                return Ok(());
            }
            ids.iter()
                .position(|x| *x == target)
                .ok_or_else(|| AppError::Msg("Drop target is not in that section".into()))?
        }
    };
    if let Some(i) = ids.iter().position(|x| *x == id) {
        ids.remove(i);
    }
    ids.insert(at.min(ids.len()), id);

    if from_section != section {
        apply_section(&tx, def, id, section)?;
    }
    for (i, item_id) in ids.iter().enumerate() {
        tx.execute(
            &format!("UPDATE {} SET sort_order = ?1 WHERE id = ?2", def.table),
            params![i as i64, item_id],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Moves an item to the top of another section. No-op when already there.
/// Sets the date an item was finished, stored as noon UTC so every timezone shows the same day.
pub fn set_done_date(conn: &Connection, category: &str, id: i64, date: NaiveDate) -> AppResult<()> {
    let def = category_def(category)?;
    let stamp = format!("{}T12:00:00+00:00", date.format("%Y-%m-%d"));
    let changed = conn.execute(
        &format!("UPDATE {} SET {} = ?1 WHERE id = ?2 AND section = 'done'", def.table, def.date_col),
        params![stamp, id],
    )?;
    if changed == 0 {
        return Err(AppError::Msg("Only finished items have a date".into()));
    }
    Ok(())
}

pub fn set_section(conn: &Connection, category: &str, id: i64, section: &str) -> AppResult<()> {
    let def = category_def(category)?;
    check_section(def, section)?;
    if current_section(conn, def, id)? == section {
        return Ok(());
    }
    if def.series_table.is_some() {
        let in_series: Option<i64> = conn.query_row(
            &format!("SELECT series_id FROM {} WHERE id = ?1", def.table),
            [id],
            |r| r.get(0),
        )?;
        if in_series.is_some() {
            return apply_section(conn, def, id, section);
        }
        let first = series_entries(conn, def, section)?.first().copied();
        return move_entry(conn, category, EntryRef { kind: EntryKind::Item, id }, section, first);
    }
    place_item(conn, def, id, section, Place::Top)
}

/// Ungrouped items and series shown in a section, in manual order. Game series appear in every
/// section holding one of their entries; book series only in their most active section.
fn series_entries(conn: &Connection, def: &CategoryDef, section: &str) -> AppResult<Vec<EntryRef>> {
    let mut rows: Vec<(i64, u8, i64, EntryRef)> = Vec::new();
    for b in list_items_raw(conn, def.key, Some(section), true)? {
        rows.push((b.sort_order, 1, -b.id, EntryRef { kind: EntryKind::Item, id: b.id }));
    }
    if def.key == "book" {
        // A book series is one card, placed by its most active section.
        for s in list_series(conn, def.key)?.into_iter().filter(|s| s.section == section) {
            rows.push((s.sort_order, 0, s.id, EntryRef { kind: EntryKind::Series, id: s.id }));
        }
    } else if let Some(table) = def.series_table {
        let mut stmt = conn.prepare(&format!(
            "SELECT s.id, s.sort_order FROM {table} s WHERE s.id IN
               (SELECT series_id FROM {} WHERE section = ?1 AND series_id IS NOT NULL)",
            def.table
        ))?;
        let found = stmt
            .query_map([section], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        for (id, order) in found {
            rows.push((order, 0, id, EntryRef { kind: EntryKind::Series, id }));
        }
    }
    rows.sort_by_key(|r| (r.0, r.1, r.2));
    Ok(rows.into_iter().map(|r| r.3).collect())
}

fn write_entry_order(conn: &Connection, def: &CategoryDef, entries: &[EntryRef]) -> AppResult<()> {
    for (i, e) in entries.iter().enumerate() {
        let table = match e.kind {
            EntryKind::Item => def.table,
            EntryKind::Series => def.series_table.unwrap_or(def.table),
        };
        conn.execute(&format!("UPDATE {table} SET sort_order = ?1 WHERE id = ?2"), params![i as i64, e.id])?;
    }
    Ok(())
}

/// Drag and drop. The dragged entry takes the slot of `target` in `section`; without a target it goes last.
/// Items can move singly or, in categories with series, as whole series.
pub fn move_entry(
    conn: &Connection,
    category: &str,
    dragged: EntryRef,
    section: &str,
    target: Option<EntryRef>,
) -> AppResult<()> {
    let def = category_def(category)?;
    check_section(def, section)?;
    if def.series_table.is_none() {
        if dragged.kind != EntryKind::Item || target.is_some_and(|t| t.kind != EntryKind::Item) {
            return Err(AppError::Msg("This category has no series".into()));
        }
        let place = target.map_or(Place::End, |t| Place::At(t.id));
        return place_item(conn, def, dragged.id, section, place);
    }

    let tx = conn.unchecked_transaction()?;

    // An item inside a series moves alone but is ordered by its series.
    let mut moving: Vec<i64> = Vec::new();
    let dragged = match dragged.kind {
        EntryKind::Item => {
            let sid: Option<i64> = tx
                .query_row(&format!("SELECT series_id FROM {} WHERE id = ?1", def.table), [dragged.id], |r| r.get(0))
                .optional()?
                .ok_or_else(not_found)?;
            moving.push(dragged.id);
            match sid {
                Some(id) => EntryRef { kind: EntryKind::Series, id },
                None => dragged,
            }
        }
        EntryKind::Series => {
            moving.extend(series_books(&tx, category, dragged.id)?.into_iter().map(|b| b.id));
            dragged
        }
    };
    let entries_before = series_entries(&tx, def, section)?;
    for id in moving {
        if current_section(&tx, def, id)? != section {
            apply_section(&tx, def, id, section)?;
        }
    }

    let was_listed = entries_before.contains(&dragged);
    let mut entries = series_entries(&tx, def, section)?;
    if target == Some(dragged) {
        tx.commit()?;
        return Ok(());
    }
    // Within a section the dragged entry takes the target's slot; from elsewhere it goes before it.
    let slot = |entries: &[EntryRef]| match target {
        None => Ok(entries.len()),
        Some(t) => entries
            .iter()
            .position(|e| *e == t)
            .ok_or_else(|| AppError::Msg("Drop target is not in that section".into())),
    };
    let at = if was_listed {
        let at = slot(&entries)?;
        entries.retain(|e| *e != dragged);
        at
    } else {
        entries.retain(|e| *e != dragged);
        slot(&entries)?
    };
    entries.insert(at.min(entries.len()), dragged);
    write_entry_order(&tx, def, &entries)?;
    tx.commit()?;
    Ok(())
}

/// Moves a whole series to the top of a section.
pub fn set_series_section(conn: &Connection, category: &str, series_id: i64, section: &str) -> AppResult<()> {
    let def = category_def(category)?;
    let first = series_entries(conn, def, section)?.first().copied();
    let dragged = EntryRef { kind: EntryKind::Series, id: series_id };
    move_entry(conn, category, dragged, section, first)
}

pub fn set_rating(conn: &Connection, category: &str, id: i64, rating: i64) -> AppResult<()> {
    let def = category_def(category)?;
    let n = conn.execute(
        &format!("UPDATE {} SET rating = ?1, updated_at = ?2 WHERE id = ?3", def.table),
        params![rating, now_str(), id],
    )?;
    if n == 0 {
        return Err(not_found());
    }
    Ok(())
}

pub fn delete_item(conn: &Connection, category: &str, id: i64) -> AppResult<()> {
    let def = category_def(category)?;
    conn.execute(&format!("DELETE FROM {} WHERE id = ?1", def.table), [id])?;
    crate::history::purge_item(conn, category, id)?;
    if def.series_table.is_some() {
        cleanup_empty_series(conn, category)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- series

fn series_def(category: &str) -> AppResult<(&'static CategoryDef, &'static str)> {
    let def = category_def(category)?;
    let table = def
        .series_table
        .ok_or_else(|| AppError::Msg(format!("{category} items cannot be grouped into series")))?;
    Ok((def, table))
}

/// `external_id` is a provider key that lets later additions find the same series.
pub fn create_series(conn: &Connection, category: &str, title: &str, external_id: Option<&str>) -> AppResult<i64> {
    let (def, table) = series_def(category)?;
    let title = title.trim();
    if title.is_empty() {
        return Err(AppError::Msg("Series name is required".into()));
    }
    let now = now_str();
    let order = top_order(conn, def)?;
    conn.execute(
        &format!(
            "INSERT INTO {table} (title, created_at, updated_at, sort_order, external_id)
             VALUES (?1, ?2, ?2, ?3, ?4)"
        ),
        params![title, now, order, external_id],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn find_series_by_title(conn: &Connection, category: &str, title: &str) -> AppResult<Option<i64>> {
    let (_, table) = series_def(category)?;
    Ok(conn
        .query_row(
            &format!("SELECT id FROM {table} WHERE LOWER(title) = LOWER(?1)"),
            params![title.trim()],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn find_series_by_external_id(conn: &Connection, category: &str, external_id: &str) -> AppResult<Option<i64>> {
    let (_, table) = series_def(category)?;
    Ok(conn
        .query_row(&format!("SELECT id FROM {table} WHERE external_id = ?1"), [external_id], |r| r.get(0))
        .optional()?)
}

pub fn rename_series(conn: &Connection, category: &str, id: i64, title: &str) -> AppResult<()> {
    let (_, table) = series_def(category)?;
    let title = title.trim();
    if title.is_empty() {
        return Err(AppError::Msg("Series name is required".into()));
    }
    let n = conn.execute(
        &format!("UPDATE {table} SET title = ?1, updated_at = ?2 WHERE id = ?3"),
        params![title, now_str(), id],
    )?;
    if n == 0 {
        return Err(AppError::Msg("Series not found".into()));
    }
    Ok(())
}

pub fn set_item_series(conn: &Connection, category: &str, item_id: i64, series_id: Option<i64>) -> AppResult<()> {
    let (def, _) = series_def(category)?;
    let n = conn.execute(
        &format!("UPDATE {} SET series_id = ?1, updated_at = ?2 WHERE id = ?3", def.table),
        params![series_id, now_str(), item_id],
    )?;
    if n == 0 {
        return Err(not_found());
    }
    Ok(())
}

pub fn delete_series(conn: &Connection, category: &str, id: i64, delete_items: bool) -> AppResult<()> {
    let (def, table) = series_def(category)?;
    if delete_items {
        crate::history::purge_series_items(conn, category, def.table, id)?;
        conn.execute(&format!("DELETE FROM {} WHERE series_id = ?1", def.table), [id])?;
    } else {
        conn.execute(&format!("UPDATE {} SET series_id = NULL WHERE series_id = ?1", def.table), [id])?;
    }
    conn.execute(&format!("DELETE FROM {table} WHERE id = ?1"), [id])?;
    Ok(())
}

/// Series with zero items are meaningless; drop them.
pub fn cleanup_empty_series(conn: &Connection, category: &str) -> AppResult<()> {
    let (def, table) = series_def(category)?;
    conn.execute(
        &format!(
            "DELETE FROM {table} WHERE id NOT IN
               (SELECT DISTINCT series_id FROM {} WHERE series_id IS NOT NULL)",
            def.table
        ),
        [],
    )?;
    Ok(())
}

pub fn series_books(conn: &Connection, category: &str, series_id: i64) -> AppResult<Vec<Item>> {
    let (def, _) = series_def(category)?;
    let sql = format!(
        "{} WHERE i.series_id = ?1
         ORDER BY (i.series_position IS NULL), i.series_position, i.release_date, i.title COLLATE NOCASE",
        item_select(def)
    );
    let mut stmt = conn.prepare(&sql)?;
    let items = stmt.query_map([series_id], row_to_item)?.collect::<Result<Vec<_>, _>>()?;
    Ok(items)
}

fn summarize(category: &str, id: i64, title: String, created_at: String, sort_order: i64, books: &[Item]) -> SeriesSummary {
    let book_count = books.len() as i64;
    let read_count = books.iter().filter(|b| b.section == "done").count() as i64;
    let any = |sec: &str| books.iter().any(|b| b.section == sec);
    // The most active section that holds an entry.
    let section = if any("active") {
        "active"
    } else if any("todo") {
        "todo"
    } else {
        "done"
    };
    let mut seen = HashSet::new();
    let authors: Vec<String> = if category == "book" {
        books
            .iter()
            .filter_map(|b| b.subtitle.clone())
            .filter(|a| seen.insert(a.to_lowercase()))
            .take(2)
            .collect()
    } else {
        Vec::new()
    };
    SeriesSummary {
        id,
        category: category.into(),
        title,
        section: section.into(),
        sort_order,
        image_url: books.iter().find_map(|b| b.image_url.clone()),
        book_count,
        read_count,
        authors: if authors.is_empty() { None } else { Some(authors.join("; ")) },
        created_at,
    }
}

pub fn get_series(conn: &Connection, category: &str, id: i64) -> AppResult<SeriesDetail> {
    let (_, table) = series_def(category)?;
    let (title, created_at, sort_order): (String, String, i64) = conn
        .query_row(
            &format!("SELECT title, created_at, sort_order FROM {table} WHERE id = ?1"),
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| AppError::Msg("Series not found".into()))?;
    let books = series_books(conn, category, id)?;
    Ok(SeriesDetail { series: summarize(category, id, title, created_at, sort_order, &books), books })
}

pub fn list_series(conn: &Connection, category: &str) -> AppResult<Vec<SeriesSummary>> {
    let Ok((_, table)) = series_def(category) else {
        return Ok(vec![]);
    };
    let mut stmt =
        conn.prepare(&format!("SELECT id, title, created_at, sort_order FROM {table} ORDER BY title COLLATE NOCASE"))?;
    let rows = stmt
        .query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for (id, title, created, order) in rows {
        let books = series_books(conn, category, id)?;
        out.push(summarize(category, id, title, created, order, &books));
    }
    Ok(out)
}

// ---------------------------------------------------------------- episodes

const EP_COLS: &str = "id, item_id, external_id, season, number, name, airdate, airstamp, runtime, \
    summary, image_url, watched, watched_at";

pub fn is_aired(airstamp: Option<&str>, airdate: Option<&str>, no_date_aired: bool, now: DateTime<Utc>) -> bool {
    if let Some(s) = airstamp {
        if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
            return dt.with_timezone(&Utc) <= now;
        }
    }
    if let Some(d) = airdate {
        if let Ok(nd) = NaiveDate::parse_from_str(d, "%Y-%m-%d") {
            return nd <= Local::now().date_naive();
        }
    }
    no_date_aired
}

fn row_to_episode(r: &Row, no_date_aired: bool, now: DateTime<Utc>) -> rusqlite::Result<Episode> {
    let airdate: Option<String> = r.get(6)?;
    let airstamp: Option<String> = r.get(7)?;
    let aired = is_aired(airstamp.as_deref(), airdate.as_deref(), no_date_aired, now);
    Ok(Episode {
        id: r.get(0)?,
        item_id: r.get(1)?,
        external_id: r.get(2)?,
        season: r.get(3)?,
        number: r.get(4)?,
        name: r.get(5)?,
        airdate,
        airstamp,
        runtime: r.get(8)?,
        summary: r.get(9)?,
        image_url: r.get(10)?,
        watched: r.get::<_, i64>(11)? != 0,
        watched_at: r.get(12)?,
        aired,
    })
}

pub fn list_episodes_for(conn: &Connection, item_id: i64, no_date_aired: bool) -> AppResult<Vec<Episode>> {
    let now = Utc::now();
    let mut stmt = conn.prepare(&format!(
        "SELECT {EP_COLS} FROM episodes WHERE item_id = ?1 ORDER BY season ASC, number ASC, id ASC"
    ))?;
    let eps = stmt
        .query_map([item_id], |r| row_to_episode(r, no_date_aired, now))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(eps)
}

pub fn list_episodes(conn: &Connection, item_id: i64) -> AppResult<Vec<Episode>> {
    let source: String = conn
        .query_row("SELECT source FROM shows WHERE id = ?1", [item_id], |r| r.get(0))
        .optional()?
        .ok_or_else(not_found)?;
    list_episodes_for(conn, item_id, source == "manual")
}

pub fn compute_progress(eps: &[Episode], status: Option<&str>) -> TvProgress {
    let total = eps.len() as i64;
    let aired = eps.iter().filter(|e| e.aired).count() as i64;
    let watched_aired = eps.iter().filter(|e| e.aired && e.watched).count() as i64;
    let unaired = total - aired;
    let series_ended = status.map(|s| s.eq_ignore_ascii_case("ended")).unwrap_or(false);
    let caught_up = aired > 0 && watched_aired == aired;
    let fully_complete = caught_up && unaired == 0 && series_ended;
    let next_airdate = eps
        .iter()
        .find(|e| !e.aired)
        .and_then(|e| e.airstamp.clone().or_else(|| e.airdate.clone()));
    TvProgress { total, aired, watched_aired, unaired, series_ended, caught_up, fully_complete, next_airdate }
}

pub fn sync_episodes(conn: &Connection, item_id: i64, eps: &[EpisodeData]) -> AppResult<usize> {
    let tx = conn.unchecked_transaction()?;
    let existing = crate::history::stored_episodes(&tx, item_id)?;
    let matches = crate::history::match_episodes(&existing, eps);
    let mut added = 0;
    for (e, m) in eps.iter().zip(&matches) {
        match m {
            Some(j) => {
                tx.execute(
                    "UPDATE episodes SET external_id = ?1, season = ?2, number = ?3, name = ?4, airdate = ?5,
                            airstamp = ?6, runtime = ?7, summary = ?8, image_url = ?9
                     WHERE item_id = ?10 AND external_id = ?11",
                    params![
                        e.external_id, e.season, e.number, e.name, e.airdate, e.airstamp, e.runtime, e.summary,
                        e.image_url, item_id, existing[*j].external_id
                    ],
                )?;
            }
            None => {
                tx.execute(
                    "INSERT INTO episodes (item_id, external_id, season, number, name, airdate, airstamp, runtime, summary, image_url)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![item_id, e.external_id, e.season, e.number, e.name, e.airdate, e.airstamp, e.runtime, e.summary, e.image_url],
                )?;
                added += 1;
            }
        }
    }
    if !eps.is_empty() {
        let kept: HashSet<usize> = matches.iter().flatten().copied().collect();
        for old in existing.iter().enumerate().filter(|(j, _)| !kept.contains(j)).map(|(_, e)| e) {
            tx.execute("DELETE FROM episodes WHERE item_id = ?1 AND external_id = ?2", params![item_id, old.external_id])?;
        }
    }
    tx.commit()?;
    Ok(added)
}

pub fn set_episode_watched(conn: &Connection, episode_id: i64, watched: bool) -> AppResult<i64> {
    let item_id: i64 = conn
        .query_row("SELECT item_id FROM episodes WHERE id = ?1", [episode_id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| AppError::Msg("Episode not found".into()))?;
    let at = if watched { Some(now_str()) } else { None };
    conn.execute(
        "UPDATE episodes SET watched = ?1, watched_at = ?2 WHERE id = ?3",
        params![watched as i64, at, episode_id],
    )?;
    Ok(item_id)
}

pub fn set_watched_bulk(conn: &Connection, item_id: i64, season: Option<i64>, watched: bool) -> AppResult<()> {
    let eps = list_episodes(conn, item_id)?;
    let now = now_str();
    let tx = conn.unchecked_transaction()?;
    for e in eps.iter().filter(|e| season.map_or(true, |s| e.season == s)) {
        if watched && e.aired && !e.watched {
            tx.execute("UPDATE episodes SET watched = 1, watched_at = ?1 WHERE id = ?2", params![now, e.id])?;
        } else if !watched && e.watched {
            tx.execute("UPDATE episodes SET watched = 0, watched_at = NULL WHERE id = ?1", [e.id])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn add_manual_episodes(conn: &Connection, item_id: i64, season: i64, count: i64) -> AppResult<()> {
    let max: Option<i64> = conn.query_row(
        "SELECT MAX(number) FROM episodes WHERE item_id = ?1 AND season = ?2",
        params![item_id, season],
        |r| r.get(0),
    )?;
    let start = max.unwrap_or(0) + 1;
    let tx = conn.unchecked_transaction()?;
    for n in start..start + count {
        tx.execute(
            "INSERT INTO episodes (item_id, season, number, name) VALUES (?1, ?2, ?3, ?4)",
            params![item_id, season, n, format!("Episode {n}")],
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub fn auto_tv_section(conn: &Connection, item_id: i64, allow_reopen: bool) -> AppResult<()> {
    let item = get_item(conn, "tv", item_id)?;
    let Some(p) = item.tv.as_ref() else { return Ok(()) };
    if item.section == "todo" && p.watched_aired > 0 {
        set_section(conn, "tv", item_id, "active")?;
        return auto_tv_section(conn, item_id, allow_reopen);
    }
    if item.section == "active" && p.fully_complete {
        set_section(conn, "tv", item_id, "done")?;
    } else if item.section == "done" && allow_reopen && !p.fully_complete {
        set_section(conn, "tv", item_id, "active")?;
    }
    Ok(())
}

// ---------------------------------------------------------------- TV feeds

fn air_key(e: &Episode) -> String {
    e.airstamp.clone().or_else(|| e.airdate.clone()).unwrap_or_default()
}

/// Ascending air date, with undated episodes last.
fn air_cmp(a: &Episode, b: &Episode) -> Ordering {
    let (ka, kb) = (air_key(a), air_key(b));
    match (ka.is_empty(), kb.is_empty()) {
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        _ => ka.cmp(&kb),
    }
}

fn parse_ts(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc))
}

/// Most recent time any episode of the show was marked watched.
fn last_watched(eps: &[Episode]) -> Option<DateTime<Utc>> {
    eps.iter()
        .filter(|e| e.watched)
        .filter_map(|e| e.watched_at.as_deref().and_then(parse_ts))
        .max()
}

/// Shows with a watch date come first, most recently watched first. Ties and shows
/// without a date fall back to the next episode's air date, oldest first.
pub fn watch_next(conn: &Connection) -> AppResult<Vec<EpisodeWithShow>> {
    let mut rows: Vec<(EpisodeWithShow, Option<DateTime<Utc>>)> = Vec::new();
    for it in list_items_raw(conn, "tv", Some("active"), false)? {
        let eps = list_episodes_for(conn, it.id, it.source == "manual")?;
        let unwatched: Vec<&Episode> = eps.iter().filter(|e| e.aired && !e.watched).collect();
        if let Some(first) = unwatched.first() {
            let last = last_watched(&eps);
            rows.push((
                EpisodeWithShow {
                    episode: (*first).clone(),
                    show_id: it.id,
                    show_title: it.title.clone(),
                    show_image: it.image_url.clone(),
                    remaining: unwatched.len() as i64 - 1,
                    last_watched_at: last.map(|d| d.to_rfc3339()),
                },
                last,
            ));
        }
    }
    rows.sort_by(|(a, wa), (b, wb)| match (wa, wb) {
        (Some(x), Some(y)) if x != y => y.cmp(x),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        _ => air_cmp(&a.episode, &b.episode).then(a.show_id.cmp(&b.show_id)),
    });
    Ok(rows.into_iter().map(|(r, _)| r).collect())
}

pub fn upcoming(conn: &Connection) -> AppResult<Vec<EpisodeWithShow>> {
    let mut out = Vec::new();
    for it in list_items_raw(conn, "tv", Some("active"), false)? {
        let eps = list_episodes_for(conn, it.id, it.source == "manual")?;
        let future: Vec<&Episode> = eps.iter().filter(|e| !e.aired).collect();
        if let Some(first) = future.first() {
            out.push(EpisodeWithShow {
                episode: (*first).clone(),
                show_id: it.id,
                show_title: it.title.clone(),
                show_image: it.image_url.clone(),
                remaining: future.len() as i64 - 1,
                last_watched_at: last_watched(&eps).map(|d| d.to_rfc3339()),
            });
        }
    }
    out.sort_by(|a, b| air_cmp(&a.episode, &b.episode));
    Ok(out)
}

#[cfg(test)]
mod seen_tests {
    use super::*;

    fn game(id: &str) -> SeenGame {
        SeenGame { source: "igdb".into(), external_id: id.into(), title: format!("Game {id}") }
    }

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(&schema_sql()).unwrap();
        c
    }

    #[test]
    fn provider_cache_round_trips_and_overwrites() {
        let c = conn();
        assert_eq!(get_cached(&c, "k").unwrap(), None);
        put_cached(&c, "k", "a", 1).unwrap();
        put_cached(&c, "k", "b", 2).unwrap();
        assert_eq!(get_cached(&c, "k").unwrap(), Some(("b".to_string(), 2)));
    }

    #[test]
    fn showings_count_once_per_list() {
        let c = conn();
        mark_seen(&c, 100, &[game("1"), game("2")], 1_000).unwrap();
        mark_seen(&c, 100, &[game("1")], 2_000).unwrap();
        let s = list_seen(&c, "igdb").unwrap();
        assert_eq!((s[&1].times, s[&1].last_seen), (1, 2_000));
        assert_eq!((s[&2].times, s[&2].last_seen), (1, 1_000));
        mark_seen(&c, 200, &[game("1")], 3_000).unwrap();
        assert_eq!(list_seen(&c, "igdb").unwrap()[&1].times, 2);
    }

    #[test]
    fn old_history_is_forgotten() {
        let c = conn();
        mark_seen(&c, 1, &[game("1")], 1_000).unwrap();
        mark_seen(&c, 2, &[game("2")], 1_000 + crate::discover::SEEN_FORGET_SECS + 1).unwrap();
        let s = list_seen(&c, "igdb").unwrap();
        assert!(!s.contains_key(&1) && s.contains_key(&2));
        assert!(list_seen(&c, "other").unwrap().is_empty());
    }
}
