// Port of renderer/src/assets/data/interfaces.ts
//! Serde structs for the data files (`items.ndjson`, `stats.ndjson`, ...).
//!
//! Optional TS fields (`foo?: T`) are `Option<T>` that are omitted when `None`,
//! so serialising a struct yields the same JSON shape as the TS object.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::category::ItemCategory;

/// (De)serialise `Option<Option<T>>` so that `null` and "absent" are distinguishable.
pub mod double_option {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S, T>(v: &Option<Option<T>>, s: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
        T: Serialize,
    {
        match v {
            Some(inner) => inner.serialize(s),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
    where
        D: Deserializer<'de>,
        T: Deserialize<'de>,
    {
        Ok(Some(Option::<T>::deserialize(d)?))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatMatcher {
    pub string: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub advanced: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub negate: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    /// Amulet anointment
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oils: Option<String>,
}

impl StatMatcher {
    pub fn new(string: impl Into<String>) -> Self {
        Self {
            string: string.into(),
            advanced: None,
            negate: None,
            value: None,
            oils: None,
        }
    }
}

/// `StatBetter` enum values.
pub mod stat_better {
    pub const NEGATIVE_ROLL: i32 = -1;
    pub const POSITIVE_ROLL: i32 = 1;
    pub const NOT_COMPARABLE: i32 = 0;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Anointment {
    pub roll: f64,
    pub oils: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatTrade {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inverted: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<bool>,
    /// `null` for stats that exist in the client but not on the trade site.
    pub ids: Option<BTreeMap<String, Vec<String>>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Stat {
    #[serde(rename = "ref")]
    pub ref_: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dp: Option<bool>,
    pub matchers: Vec<StatMatcher>,
    /// `StatBetter`: -1, 0 or 1.
    pub better: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_area_mods: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_uber_area_mods: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_heist_area_mods: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anointments: Option<Vec<Anointment>>,
    pub trade: StatTrade,
    /// Not in the TS interface, but present in the data (`"id": "local_..."`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DropEntry {
    pub query: Vec<String>,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patron {
    pub from: String,
    pub months: f64,
    pub style: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Namespace {
    #[serde(rename = "DIVINATION_CARD")]
    DivinationCard,
    #[serde(rename = "CAPTURED_BEAST")]
    CapturedBeast,
    #[serde(rename = "UNIQUE")]
    Unique,
    #[serde(rename = "ITEM")]
    Item,
    #[serde(rename = "GEM")]
    Gem,
}

impl Namespace {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DivinationCard => "DIVINATION_CARD",
            Self::CapturedBeast => "CAPTURED_BEAST",
            Self::Unique => "UNIQUE",
            Self::Item => "ITEM",
            Self::Gem => "GEM",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HasStatRef {
    #[serde(rename = "ref")]
    pub ref_: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Disc {
    #[serde(default, rename = "propAR", skip_serializing_if = "Option::is_none")]
    pub prop_ar: Option<bool>,
    #[serde(default, rename = "propEV", skip_serializing_if = "Option::is_none")]
    pub prop_ev: Option<bool>,
    #[serde(default, rename = "propES", skip_serializing_if = "Option::is_none")]
    pub prop_es: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_implicit: Option<HasStatRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_explicit: Option<HasStatRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_text: Option<String>,
    /// `"W" | "Y" | "R"`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map_tier: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Craftable {
    pub category: ItemCategory,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corrupted: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unique_only: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UniqueInfo {
    pub base: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_stats: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct MapInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screenshot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct GemInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vaal: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub awakened: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfigured: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_variant: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArmourInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ar: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ev: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub es: Option<[f64; 2]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AugmentLineData {
    pub categories: Vec<ItemCategory>,
    pub string: String,
    pub values: Vec<f64>,
    /// `Some(None)` is a JSON `null`, `None` is absent.
    #[serde(
        default,
        with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub trade_id: Option<Option<Vec<String>>>,
    /// Not in the TS interface, but present in the data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub socket_bound: Option<bool>,
}

impl AugmentLineData {
    /// Truthiness of `tradeId` in TS (`null`/absent are falsy).
    pub fn trade_id(&self) -> Option<&Vec<String>> {
        self.trade_id.as_ref().and_then(|t| t.as_ref())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BaseType {
    /// A handful of records in the data have no `name`/`refName` (TS sees `undefined`);
    /// they are represented by an empty string and omitted when serialised.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ref_name: String,
    pub namespace: Namespace,
    pub icon: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trade_tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trade_disc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc: Option<Disc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub craftable: Option<Craftable>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unique: Option<UniqueInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map: Option<MapInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gem: Option<GemInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub armour: Option<ArmourInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub augment: Option<Vec<AugmentLineData>>,
    pub tags: Vec<String>,
}

impl BaseType {
    /// Minimal item, the equivalent of the object literals built in the TS code.
    pub fn simple(namespace: Namespace, name: &str, refname: &str) -> Self {
        Self {
            name: name.to_string(),
            ref_name: refname.to_string(),
            namespace,
            icon: "%NOT_FOUND%".to_string(),
            w: None,
            h: None,
            trade_tag: None,
            trade_disc: None,
            disc: None,
            craftable: None,
            unique: None,
            map: None,
            gem: None,
            armour: None,
            augment: None,
            tags: Vec::new(),
        }
    }
}

impl Default for BaseType {
    fn default() -> Self {
        Self::simple(Namespace::Item, "", "")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AugmentData {
    pub augment: String,
    pub ref_name: String,
    pub base_stat: String,
    pub values: Vec<f64>,
    pub id: String,
    pub categories: Vec<ItemCategory>,
    pub icon: String,
}

/// `AugmentGroup<T>`
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AugmentGroup<T> {
    pub rune: RuneGroup<T>,
    pub legacy: Vec<T>,
    pub soul_core: SoulCoreGroup<T>,
    pub idol: Vec<T>,
    pub other: Vec<T>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct RuneGroup<T> {
    pub lesser: Vec<T>,
    pub normal: Vec<T>,
    pub greater: Vec<T>,
    pub perfect: Vec<T>,
    pub other: Vec<T>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct SoulCoreGroup<T> {
    pub normal: Vec<T>,
    pub special: Vec<T>,
}

/// `CatalystGroup<T>`
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct CatalystGroup<T> {
    pub normal: T,
    pub refined: T,
}
