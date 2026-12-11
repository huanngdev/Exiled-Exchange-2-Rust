//! Shared helpers for the integration tests.
#![allow(dead_code)]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use ee2_data::GameData;
use ee2_data::game_data::{load_repo_trade_snapshot, repo_data_dir};

pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Loads (and leaks, so tests can share it) the game data of `lang` with the trade snapshot
/// that the Vitest setup mocks (`renderer/specs/data/{items,stats}.json`).
pub fn game_data(lang: &str) -> &'static GameData {
    static CACHE: OnceLock<Mutex<HashMap<String, &'static GameData>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().expect("lock");
    if let Some(d) = guard.get(lang) {
        return d;
    }
    let trade = load_repo_trade_snapshot().expect("trade snapshot");
    let data = GameData::load_with_trade(&repo_data_dir(), lang, Some(trade)).expect("game data");
    let leaked: &'static GameData = Box::leak(Box::new(data));
    guard.insert(lang.to_string(), leaked);
    leaked
}

/// The clipboard text of a fixture file (the files carry one trailing newline that the game does not).
pub fn fixture_text(raw: &str) -> &str {
    raw.strip_suffix("\r\n")
        .or_else(|| raw.strip_suffix('\n'))
        .unwrap_or(raw)
}
