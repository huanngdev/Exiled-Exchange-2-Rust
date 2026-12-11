// Port of renderer/src/parser/ParsedItem.ts
//! `ParsedItem` and friends. Serialises to the same JSON shape as the TS object
//! (camelCase, `undefined` fields omitted). Numbers are `f64` because TS numbers
//! may be fractional or `NaN` (serialised as `null`, like `JSON.stringify`).

use ee2_data::{AugmentLineData, BaseType, ItemCategory};
use serde::Serialize;

use crate::advanced_mod_desc::ParsedModifier;
use crate::modifiers::{ModifierType, StatCalculated};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum ItemRarity {
    Normal,
    Magic,
    Rare,
    Unique,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum ItemInfluence {
    Crusader,
    Elder,
    Hunter,
    Redeemer,
    Shaper,
    Warlord,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub existing: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub socket_bound: Option<bool>,
    pub name: String,
    pub ref_name: String,
    pub icon: String,
    pub display_string: String,
    pub stats: Vec<AugmentLineData>,
    pub base_item: BaseType,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AugmentSockets {
    pub empty: f64,
    pub current: f64,
    pub normal: f64,
    pub augments: Vec<Option<EditorItem>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GemSockets {
    pub number: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked: Option<f64>,
    pub white: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StackSize {
    pub value: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UnknownModifier {
    pub text: String,
    #[serde(rename = "type")]
    pub type_: ModifierType,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Heist {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wings_revealed: Option<f64>,
    /// `"Enchants" | "Trinkets" | "Gems" | "Replicas"`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Requires {
    pub level: f64,
    pub str: f64,
    pub dex: f64,
    pub int: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Trials {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number_of_trials: Option<f64>,
    /// `"Victorious" | "Cowardly" | "Deadly"`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ultimatum_hint: Option<&'static str>,
}

/// The parsed item (TS `ParsedItem`, plus the `ParserState` fields `name`,
/// `baseType` and `infoVariants` which the parser leaves on the object).
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rarity: Option<ItemRarity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_level: Option<f64>,
    #[serde(rename = "armourAR", skip_serializing_if = "Option::is_none")]
    pub armour_ar: Option<f64>,
    #[serde(rename = "armourEV", skip_serializing_if = "Option::is_none")]
    pub armour_ev: Option<f64>,
    #[serde(rename = "armourES", skip_serializing_if = "Option::is_none")]
    pub armour_es: Option<f64>,
    #[serde(rename = "armourRW", skip_serializing_if = "Option::is_none")]
    pub armour_rw: Option<f64>,
    #[serde(rename = "armourBLOCK", skip_serializing_if = "Option::is_none")]
    pub armour_block: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_percentile: Option<f64>,
    #[serde(rename = "weaponCRIT", skip_serializing_if = "Option::is_none")]
    pub weapon_crit: Option<f64>,
    #[serde(rename = "weaponAS", skip_serializing_if = "Option::is_none")]
    pub weapon_as: Option<f64>,
    #[serde(rename = "weaponPHYSICAL", skip_serializing_if = "Option::is_none")]
    pub weapon_physical: Option<f64>,
    #[serde(rename = "weaponELEMENTAL", skip_serializing_if = "Option::is_none")]
    pub weapon_elemental: Option<f64>,
    #[serde(rename = "weaponFIRE", skip_serializing_if = "Option::is_none")]
    pub weapon_fire: Option<f64>,
    #[serde(rename = "weaponCOLD", skip_serializing_if = "Option::is_none")]
    pub weapon_cold: Option<f64>,
    #[serde(rename = "weaponLIGHTNING", skip_serializing_if = "Option::is_none")]
    pub weapon_lightning: Option<f64>,
    #[serde(rename = "weaponCHAOS", skip_serializing_if = "Option::is_none")]
    pub weapon_chaos: Option<f64>,
    #[serde(rename = "weaponRELOAD", skip_serializing_if = "Option::is_none")]
    pub weapon_reload: Option<f64>,
    #[serde(rename = "weaponSPIRIT", skip_serializing_if = "Option::is_none")]
    pub weapon_spirit: Option<f64>,
    /// `"Blighted" | "Blight-ravaged"`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_blighted: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_tier: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_pack_size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_item_rarity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_revives: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_drop_chance: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_magic_monsters: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_rare_monsters: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_gold: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_monster_rarity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_effectiveness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gem_level: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area_level: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub talisman_tier: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub augment_sockets: Option<AugmentSockets>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gem_sockets: Option<GemSockets>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stack_size: Option<StackSize>,
    pub is_unidentified: bool,
    pub is_corrupted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_unmodifiable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_mirrored: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_sanctified: Option<bool>,
    pub influences: Vec<ItemInfluence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logbook_area_mods: Option<Vec<Vec<ParsedModifier>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sentinel_charge: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_synthesised: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_fractured: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_veiled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_foil: Option<bool>,
    pub stats_by_type: Vec<StatCalculated>,
    pub new_mods: Vec<ParsedModifier>,
    pub unknown_modifiers: Vec<UnknownModifier>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heist: Option<Heist>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<ItemCategory>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requires: Option<Requires>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unidentified_tier: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trials: Option<Trials>,
    pub info: BaseType,
    pub raw_text: String,

    // ---- ParserState (left on the TS object by the parser) ----
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_type: Option<String>,
    pub info_variants: Vec<BaseType>,
}

/// NOTE: should match option values on trade
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncursionRoom {
    Open = 1,
    Obstructed = 2,
}

/// `createVirtualItem`
pub fn create_virtual_item(mut props: ParsedItem) -> ParsedItem {
    props.raw_text = "VIRTUAL_ITEM".to_string();
    props
}

/// `itemIsModifiable`
pub fn item_is_modifiable(item: &ParsedItem) -> bool {
    item.info.craftable.is_some()
        && !item.is_corrupted
        && item.is_mirrored != Some(true)
        && item.is_sanctified != Some(true)
}
