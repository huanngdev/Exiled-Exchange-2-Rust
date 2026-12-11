// Port of renderer/src/web/background/TradeData.ts (data processing part only)
//! Trade-site reference data (`/api/trade2/data/{items,stats}`).
//!
//! In the app this is downloaded at runtime; the tests use the snapshots stored
//! in `renderer/specs/data/{items,stats}.json`.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Deserialize;

use crate::DataError;

#[derive(Debug, Default, Clone)]
pub struct TradeData {
    /// ref names of the trade items (`type` and `text` of each entry).
    pub item_data: HashSet<String>,
    /// matcher text -> `{ modType: [statId, ...] }`
    pub stat_data: HashMap<String, BTreeMap<String, Vec<String>>>,
    /// every trade stat id
    pub stat_ids: HashSet<String>,
}

#[derive(Deserialize)]
struct RawItems {
    result: Vec<RawItemCategory>,
}
#[derive(Deserialize)]
struct RawItemCategory {
    entries: Vec<RawItemEntry>,
}
#[derive(Deserialize)]
struct RawItemEntry {
    #[serde(default, rename = "type")]
    type_: Option<String>,
    #[serde(default)]
    text: Option<String>,
}
#[derive(Deserialize)]
struct RawStats {
    result: Vec<RawStatCategory>,
}
#[derive(Deserialize)]
struct RawStatCategory {
    id: String,
    entries: Vec<RawStatEntry>,
}
#[derive(Deserialize)]
struct RawStatEntry {
    id: String,
    text: String,
}

impl TradeData {
    pub fn from_json(items_json: &str, stats_json: &str) -> Result<Self, DataError> {
        let raw_items: RawItems =
            serde_json::from_str(items_json).map_err(|source| DataError::Json {
                file: "trade items".into(),
                source,
            })?;
        let raw_stats: RawStats =
            serde_json::from_str(stats_json).map_err(|source| DataError::Json {
                file: "trade stats".into(),
                source,
            })?;

        let mut item_data = HashSet::new();
        for category in raw_items.result {
            for e in category.entries {
                // TS truthiness: empty strings are skipped
                if let Some(t) = e.type_.filter(|t| !t.is_empty()) {
                    item_data.insert(t);
                }
                if let Some(t) = e.text.filter(|t| !t.is_empty()) {
                    item_data.insert(t);
                }
            }
        }

        let mut stat_data: HashMap<String, BTreeMap<String, Vec<String>>> = HashMap::new();
        let mut stat_ids = HashSet::new();
        for cat in raw_stats.result {
            for e in cat.entries {
                stat_ids.insert(e.id.clone());
                stat_data
                    .entry(e.text)
                    .or_default()
                    .entry(cat.id.clone())
                    .or_default()
                    .push(e.id);
            }
        }
        Ok(Self {
            item_data,
            stat_data,
            stat_ids,
        })
    }

    pub fn has_item(&self, name: &str) -> bool {
        self.item_data.contains(name)
    }

    /// `TRADE_STAT_BY_STAT_ID`
    pub fn has_stat_id(&self, id: &str) -> bool {
        self.stat_ids.contains(id)
    }

    /// `TRADE_STAT_BY_MATCH_STR`
    pub fn stat_by_match_str(&self, name: &str) -> Option<&BTreeMap<String, Vec<String>>> {
        self.stat_data.get(name)
    }
}
