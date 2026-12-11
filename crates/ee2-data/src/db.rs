// Port of renderer/src/assets/data/index.ts (loadItems/loadStats) and
// renderer/src/assets/make-index-files.mjs
//! In-memory items/stats databases with the same lookup behaviour as the TS
//! implementation (hash index + binary search over `fnv1a32`).
//!
//! The TS code builds `*.index.bin` files (sorted `(hash, line start)` pairs) at
//! build time and does a binary search at runtime. The binary search returns an
//! arbitrary entry among equal hashes, so to give *identical* results the index
//! is rebuilt here with the same (stable) sort and the same search.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use crate::DataError;
use crate::fnv::fnv1a32;
use crate::interfaces::{BaseType, Namespace, Stat, StatMatcher};

/// `[hash, value]` rows sorted by hash (stable).
struct HashIndex {
    rows: Vec<(u32, u32)>,
}

impl HashIndex {
    fn new(mut rows: Vec<(u32, u32)>) -> Self {
        rows.sort_by_key(|r| r.0); // stable, like Array.prototype.sort
        Self { rows }
    }

    /// `dataBinarySearch` of index.ts
    fn find(&self, value: u32) -> Option<u32> {
        let mut left: i64 = 0;
        let mut right: i64 = self.rows.len() as i64 - 1;
        while left <= right {
            let mid = (left + right) / 2;
            let mid_value = self.rows[mid as usize].0;
            if mid_value < value {
                left = mid + 1;
            } else if mid_value > value {
                right = mid - 1;
            } else {
                return Some(self.rows[mid as usize].1);
            }
        }
        None
    }
}

fn read_ndjson_lines(path: &Path) -> Result<(String, Vec<(usize, usize)>), DataError> {
    let text = std::fs::read_to_string(path).map_err(|source| DataError::Io {
        file: path.display().to_string(),
        source,
    })?;
    let mut lines = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let end = text[start..].find('\n').map_or(text.len(), |p| p + start);
        lines.push((start, end));
        start = end + 1;
    }
    Ok((text, lines))
}

/// `items.ndjson` of one language.
pub struct ItemDb {
    text: String,
    lines: Vec<(usize, usize)>,
    items: Vec<BaseType>,
    by_name: HashIndex,
    by_ref: HashIndex,
}

impl ItemDb {
    pub fn load(path: &Path) -> Result<Self, DataError> {
        let (text, lines) = read_ndjson_lines(path)?;
        let file = path.display().to_string();
        let mut items = Vec::with_capacity(lines.len());
        for (i, &(s, e)) in lines.iter().enumerate() {
            let item: BaseType =
                serde_json::from_str(&text[s..e]).map_err(|source| DataError::JsonLine {
                    file: file.clone(),
                    line: i + 1,
                    source,
                })?;
            items.push(item);
        }

        // make-index-files.mjs: first line per `${namespace}::${refName}`
        let mut seen: HashMap<String, ()> = HashMap::new();
        let mut name_rows = Vec::new();
        let mut ref_rows = Vec::new();
        for (i, item) in items.iter().enumerate() {
            let ns = item.namespace.as_str();
            // a missing name is `undefined` in TS, which templates as "undefined"
            let js = |s: &str| {
                if s.is_empty() {
                    "undefined".to_string()
                } else {
                    s.to_string()
                }
            };
            let key = format!("{ns}::{}", js(&item.ref_name));
            if seen.insert(key, ()).is_none() {
                name_rows.push((fnv1a32(&format!("{ns}::{}", js(&item.name))), i as u32));
                ref_rows.push((fnv1a32(&format!("{ns}::{}", js(&item.ref_name))), i as u32));
            }
        }
        Ok(Self {
            text,
            lines,
            items,
            by_name: HashIndex::new(name_rows),
            by_ref: HashIndex::new(ref_rows),
        })
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn all(&self) -> &[BaseType] {
        &self.items
    }

    fn common_find(
        &self,
        index: &HashIndex,
        ns: Namespace,
        name: &str,
        by_ref: bool,
    ) -> Option<&[BaseType]> {
        let start = index.find(fnv1a32(&format!("{}::{name}", ns.as_str())))? as usize;
        let mut end = start;
        while end < self.items.len() {
            let record = &self.items[end];
            let prop = if by_ref {
                &record.ref_name
            } else {
                &record.name
            };
            if record.namespace == ns && prop == name {
                end += 1;
                if record.disc.is_none() && record.unique.is_none() {
                    break;
                }
            } else {
                break;
            }
        }
        Some(&self.items[start..end])
    }

    /// `ITEM_BY_TRANSLATED`
    pub fn by_translated(&self, ns: Namespace, name: &str) -> Option<&[BaseType]> {
        self.common_find(&self.by_name, ns, name, false)
    }

    /// `ITEM_BY_REF`
    pub fn by_ref(&self, ns: Namespace, name: &str) -> Option<&[BaseType]> {
        self.common_find(&self.by_ref, ns, name, true)
    }

    /// `ITEMS_ITERATOR`: items whose raw JSON line contains `includes` and all of `and_includes`.
    pub fn iter_includes<'a, 'b>(
        &'a self,
        includes: &'b str,
        and_includes: &'b [&'b str],
    ) -> impl Iterator<Item = &'a BaseType> + use<'a, 'b> {
        self.lines
            .iter()
            .enumerate()
            .filter_map(move |(i, &(s, e))| {
                let line = &self.text[s..e];
                (line.contains(includes) && and_includes.iter().all(|a| line.contains(a)))
                    .then(|| &self.items[i])
            })
    }

    fn names_including<'a>(&'a self, includes: &str) -> Vec<&'a str> {
        self.iter_includes(includes, &[])
            .map(|i| i.name.as_str())
            .collect()
    }

    /// `GEM_NS_NAMES`
    pub fn gem_ns_names(&self) -> Vec<&str> {
        self.names_including("\": \"GEM\"")
    }

    /// `UNIQUE_NS_NAMES`
    pub fn unique_ns_names(&self) -> Vec<&str> {
        self.names_including("\": \"UNIQUE\"")
    }

    /// `ITEM_NS_NAMES`
    pub fn item_ns_names(&self) -> Vec<&str> {
        self.names_including("\": \"ITEM\"")
    }

    /// `TRADE_TAG_TO_REF`
    pub fn trade_tag_to_ref(&self) -> HashMap<String, String> {
        let mut map = HashMap::new();
        for item in self.iter_includes("\"tradeTag\":", &[]) {
            if let Some(t) = &item.trade_tag {
                map.insert(t.clone(), item.ref_name.clone());
            }
        }
        map
    }
}

/// `stats.ndjson` of one language.
pub struct StatDb {
    text: String,
    lines: Vec<(usize, usize)>,
    stats: Vec<Arc<Stat>>,
    by_ref: HashIndex,
    by_matcher: HashIndex,
}

impl StatDb {
    pub fn load(path: &Path) -> Result<Self, DataError> {
        let (text, lines) = read_ndjson_lines(path)?;
        let file = path.display().to_string();
        let mut stats = Vec::with_capacity(lines.len());
        for (i, &(s, e)) in lines.iter().enumerate() {
            let stat: Stat =
                serde_json::from_str(&text[s..e]).map_err(|source| DataError::JsonLine {
                    file: file.clone(),
                    line: i + 1,
                    source,
                })?;
            stats.push(Arc::new(stat));
        }
        let mut ref_rows = Vec::new();
        let mut matcher_rows = Vec::new();
        for (i, stat) in stats.iter().enumerate() {
            ref_rows.push((fnv1a32(&stat.ref_), i as u32));
            for m in &stat.matchers {
                matcher_rows.push((fnv1a32(&m.string), i as u32));
                if let Some(adv) = &m.advanced {
                    matcher_rows.push((fnv1a32(adv), i as u32));
                }
            }
        }
        Ok(Self {
            text,
            lines,
            stats,
            by_ref: HashIndex::new(ref_rows),
            by_matcher: HashIndex::new(matcher_rows),
        })
    }

    pub fn len(&self) -> usize {
        self.stats.len()
    }

    pub fn is_empty(&self) -> bool {
        self.stats.is_empty()
    }

    pub fn all(&self) -> &[Arc<Stat>] {
        &self.stats
    }

    /// `STAT_BY_REF`
    pub fn by_ref(&self, name: &str) -> Option<&Arc<Stat>> {
        let idx = self.by_ref.find(fnv1a32(name))? as usize;
        // JSON.parse(line) in TS; no verification of the ref (hash collisions are ignored there too)
        self.stats.get(idx)
    }

    /// `STAT_BY_MATCH_STR`: `(stat, matcher)` for an exact matcher/advanced string.
    pub fn by_match_str(&self, match_str: &str) -> Option<(&Arc<Stat>, &StatMatcher)> {
        let idx = self.by_matcher.find(fnv1a32(match_str))? as usize;
        let stat = self.stats.get(idx)?;
        let matcher = stat
            .matchers
            .iter()
            .find(|m| m.string == match_str || m.advanced.as_deref() == Some(match_str))?;
        Some((stat, matcher))
    }

    /// `STATS_ITERATOR`
    pub fn iter_includes<'a, 'b>(
        &'a self,
        includes: &'b str,
        and_includes: &'b [&'b str],
    ) -> impl Iterator<Item = &'a Arc<Stat>> + use<'a, 'b> {
        self.lines
            .iter()
            .enumerate()
            .filter_map(move |(i, &(s, e))| {
                let line = &self.text[s..e];
                (line.contains(includes) && and_includes.iter().all(|a| line.contains(a)))
                    .then(|| &self.stats[i])
            })
    }
}
