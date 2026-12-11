#![forbid(unsafe_code)]
//! Game data for Exiled Exchange 2: serde structs, loaders and lookup indexes.
//!
//! Port of `renderer/src/assets/data` (+ `client-string-loader.ts`,
//! `make-index-files.mjs`). The single source of truth for the data files stays
//! `renderer/public/data`; [`repo_data_dir`] locates it for tests and tools.

pub mod category;
pub mod client_strings;
pub mod db;
pub mod fnv;
pub mod game_data;
pub mod interfaces;
pub mod js_regex;
pub mod trade;

pub use category::ItemCategory;
pub use client_strings::{ClientStrings, ClientStringsError};
pub use db::{ItemDb, StatDb};
pub use fnv::fnv1a32;
pub use game_data::{
    GameData, ParserSettings, available_languages, load_client_strings, load_repo_trade_snapshot,
    repo_data_dir, repo_trade_snapshot_dir,
};
pub use interfaces::*;
pub use js_regex::{JsRegex, is_js_space, js_trim};
pub use trade::TradeData;

#[derive(Debug, thiserror::Error)]
pub enum DataError {
    #[error("cannot read {file}: {source}")]
    Io {
        file: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{file}: {source}")]
    Json {
        file: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("{file}:{line}: {source}")]
    JsonLine {
        file: String,
        line: usize,
        #[source]
        source: serde_json::Error,
    },
    #[error("{file}: {source}")]
    ClientStrings {
        file: String,
        #[source]
        source: ClientStringsError,
    },
}
