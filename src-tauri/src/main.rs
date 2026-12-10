#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod commands;
mod db;
mod discover;
mod error;
mod history;
mod models;
mod series;
mod stats;
mod tmdb_pool;
mod tv_ids;

use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use rusqlite::Connection;
use tauri::webview::PageLoadEvent;
use tauri::Manager;
use tauri_plugin_window_state::StateFlags;

use crate::error::{AppError, AppResult};

pub struct AppState {
    pub db: Mutex<Connection>,
    pub http: reqwest::Client,
    pub igdb_token: Mutex<Option<(String, Instant)>>,
    /// Earliest start time for the next IGDB request.
    pub igdb_next_slot: Mutex<Instant>,
    /// Set while recommendations are being generated.
    pub discover_busy: AtomicBool,
    /// Last time generation started.
    pub discover_last_try: Mutex<Option<Instant>>,
    pub db_path: String,
}

impl AppState {
    pub fn with_db<T>(&self, f: impl FnOnce(&Connection) -> AppResult<T>) -> AppResult<T> {
        let conn = self
            .db
            .lock()
            .map_err(|_| AppError::Msg("Database lock was poisoned".into()))?;
        f(&*conn)
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(StateFlags::all().difference(StateFlags::VISIBLE))
                .build(),
        )
        .on_page_load(|webview, payload| {
            if payload.event() == PageLoadEvent::Finished {
                let _ = webview.window().show();
            }
        })
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let db_file = dir.join("mediaspot.db");
            let conn = db::open(&db_file)?;
            let http = reqwest::Client::builder()
                .user_agent(concat!("MediaSpot/", env!("CARGO_PKG_VERSION"), " (personal desktop app)"))
                .timeout(Duration::from_secs(30))
                .build()?;
            app.manage(AppState {
                db: Mutex::new(conn),
                http,
                igdb_token: Mutex::new(None),
                igdb_next_slot: Mutex::new(Instant::now()),
                discover_busy: AtomicBool::new(false),
                discover_last_try: Mutex::new(None),
                db_path: db_file.to_string_lossy().into_owned(),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::get_settings,
            commands::save_settings,
            commands::list_library,
            commands::get_item,
            commands::get_trailer,
            commands::preview_trailer,
            commands::search,
            commands::add_from_search,
            commands::add_manual,
            commands::remove_item,
            commands::set_section,
            commands::move_entry,
            commands::set_rating,
            commands::set_done_date,
            commands::refresh_item,
            commands::get_episodes,
            commands::set_episode_watched,
            commands::set_season_watched,
            commands::mark_all_watched,
            commands::add_manual_episodes,
            commands::watch_next,
            commands::upcoming,
            commands::refresh_all_tv,
            commands::discover_items,
            commands::mark_discover_seen,
            commands::ignore_game,
            commands::unignore_game,
            commands::list_ignored_games,
            commands::get_discover_years,
            commands::set_discover_years,
            commands::get_discover_platforms,
            commands::set_discover_platforms,
            commands::list_platforms,
            commands::series_games,
            commands::add_collection_as_series,
            commands::get_series,
            commands::list_series,
            commands::create_series,
            commands::rename_series,
            commands::add_to_series,
            commands::remove_from_series,
            commands::ungroup_series,
            commands::delete_series,
            commands::set_series_read,
            commands::auto_group_series,
            commands::refresh_series,
            commands::init_region,
            commands::startup_category,
            commands::set_last_category,
            commands::preview_details,
            commands::get_stats,
            commands::list_history,
            commands::get_history_entry,
            commands::clear_history,
        ])
        .run(tauri::generate_context!())
        .expect("error while running MediaSpot");
}