// Port of renderer/src/assets/data/index.ts (init, loadForLang, loadUltraLateItems)
//! [`GameData`]: everything the parser needs, loaded from a data directory laid
//! out like `renderer/public/data`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::DataError;
use crate::client_strings::ClientStrings;
use crate::db::{ItemDb, StatDb};
use crate::interfaces::{
    AugmentData, AugmentGroup, BaseType, CatalystGroup, DropEntry, Namespace, Patron,
};
use crate::trade::TradeData;

/// The slice of the app config (`AppConfig()` in TS) that the parser reads.
#[derive(Debug, Clone, Default)]
pub struct ParserSettings {
    /// `AppConfig().language`
    pub language: String,
    /// `AppConfig("price-check").savedAugments`: category (or `all`, `armour`,
    /// `martialWeapon`, `casterWeapon`) -> augment ref names.
    pub saved_augments: HashMap<String, Vec<Option<String>>>,
}

pub struct GameData {
    pub lang: String,
    pub root: PathBuf,
    /// `CLIENT_STRINGS` (selected language)
    pub client_strings: ClientStrings,
    /// `CLIENT_STRINGS_REF` (always `en`)
    pub client_strings_ref: ClientStrings,
    pub items: ItemDb,
    pub stats: StatDb,
    pub item_drop: Vec<DropEntry>,
    pub patrons: Vec<Patron>,
    /// Trade-site data, `None` while it is not downloaded (all `TRADE_*` lookups then return nothing).
    pub trade: Option<TradeData>,
    pub settings: ParserSettings,

    pub augment_data_by_augment: HashMap<String, Vec<AugmentData>>,
    pub augment_data_by_trade_id: HashMap<String, Vec<AugmentData>>,
    pub grouped_augments: AugmentGroup<BaseType>,
    pub catalyst_types: CatalystGroup<Vec<BaseType>>,
    pub catalyst_to_tag: HashMap<String, Vec<String>>,
    pub tag_to_catalyst: HashMap<String, String>,
    pub trade_tag_to_ref: HashMap<String, String>,
}

fn read_file(path: &Path) -> Result<String, DataError> {
    std::fs::read_to_string(path).map_err(|source| DataError::Io {
        file: path.display().to_string(),
        source,
    })
}

/// Loads `<root>/<lang>/client_strings.js`.
pub fn load_client_strings(root: &Path, lang: &str) -> Result<ClientStrings, DataError> {
    let path = root.join(lang).join("client_strings.js");
    ClientStrings::parse(&read_file(&path)?).map_err(|source| DataError::ClientStrings {
        file: path.display().to_string(),
        source,
    })
}

/// Languages that have a data directory with all files under `root`.
pub fn available_languages(root: &Path) -> Result<Vec<String>, DataError> {
    let mut langs = Vec::new();
    let rd = std::fs::read_dir(root).map_err(|source| DataError::Io {
        file: root.display().to_string(),
        source,
    })?;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir()
            && p.join("items.ndjson").is_file()
            && p.join("stats.ndjson").is_file()
            && let Some(name) = p.file_name().and_then(|n| n.to_str())
        {
            langs.push(name.to_string());
        }
    }
    langs.sort();
    Ok(langs)
}

impl GameData {
    /// `init(lang)`: loads client strings, items, stats, drops and derived indexes.
    pub fn load(root: &Path, lang: &str) -> Result<Self, DataError> {
        Self::load_with_trade(root, lang, None)
    }

    pub fn load_with_trade(
        root: &Path,
        lang: &str,
        trade: Option<TradeData>,
    ) -> Result<Self, DataError> {
        let client_strings_ref = load_client_strings(root, "en")?;
        let client_strings = if lang == "en" {
            client_strings_ref.clone()
        } else {
            load_client_strings(root, lang)?
        };
        let items = ItemDb::load(&root.join(lang).join("items.ndjson"))?;
        let stats = StatDb::load(&root.join(lang).join("stats.ndjson"))?;

        let item_drop_path = root.join("item-drop.json");
        let item_drop: Vec<DropEntry> = serde_json::from_str(&read_file(&item_drop_path)?)
            .map_err(|source| DataError::Json {
                file: item_drop_path.display().to_string(),
                source,
            })?;
        let patrons_path = root.join("patrons.json");
        let patrons: Vec<Patron> =
            serde_json::from_str(&read_file(&patrons_path)?).map_err(|source| DataError::Json {
                file: patrons_path.display().to_string(),
                source,
            })?;

        let mut data = Self {
            lang: lang.to_string(),
            root: root.to_path_buf(),
            client_strings,
            client_strings_ref,
            trade_tag_to_ref: items.trade_tag_to_ref(),
            items,
            stats,
            item_drop,
            patrons,
            trade,
            settings: ParserSettings {
                language: lang.to_string(),
                saved_augments: HashMap::new(),
            },
            augment_data_by_augment: HashMap::new(),
            augment_data_by_trade_id: HashMap::new(),
            grouped_augments: AugmentGroup::default(),
            catalyst_types: CatalystGroup::default(),
            catalyst_to_tag: HashMap::new(),
            tag_to_catalyst: HashMap::new(),
        };
        data.load_ultra_late_items();
        Ok(data)
    }

    /// `loadUltraLateItems`
    fn load_ultra_late_items(&mut self) {
        // Augments
        let augment_list: Vec<BaseType> = self
            .items
            .iter_includes("\"craftable\": {\"category\": \"SoulCore\"}", &[])
            .filter(|r| {
                r.augment
                    .as_ref()
                    .is_some_and(|a| a.iter().any(|s| s.trade_id().is_some()))
            })
            .map(|r| {
                let mut r = r.clone();
                if let Some(a) = r.augment.as_mut() {
                    a.retain(|s| s.trade_id().is_some());
                }
                r
            })
            .collect();

        self.augment_data_by_augment = augments_to_lookup(&augment_list);
        self.augment_data_by_trade_id = augments_to_lookup_trade_id(&augment_list);
        self.grouped_augments = group_augments(&augment_list);

        // Catalysts
        self.catalyst_types = CatalystGroup {
            normal: self
                .items
                .iter_includes("\"tags\": [\"catalyst\"", &[])
                .cloned()
                .collect(),
            refined: self
                .items
                .iter_includes("\"tags\": [\"jewel_catalyst\"", &[])
                .cloned()
                .collect(),
        };

        let cs = &self.client_strings;
        let tag = |s: &str| vec![s.to_string()];
        self.catalyst_to_tag = HashMap::from([
            ("life_catalyst".to_string(), tag(&cs.life_tag)),
            ("mana_catalyst".to_string(), tag(&cs.mana_tag)),
            (
                "defences_catalyst".to_string(),
                vec![
                    cs.armour_tag.clone(),
                    cs.evasion_tag.clone(),
                    cs.energy_shield_tag.clone(),
                ],
            ),
            ("physical_catalyst".to_string(), tag(&cs.physical_tag)),
            ("fire_catalyst".to_string(), tag(&cs.fire_tag)),
            ("cold_catalyst".to_string(), tag(&cs.cold_tag)),
            ("lightning_catalyst".to_string(), tag(&cs.lightning_tag)),
            ("chaos_catalyst".to_string(), tag(&cs.chaos_tag)),
            ("attack_catalyst".to_string(), tag(&cs.attack_tag)),
            ("caster_catalyst".to_string(), tag(&cs.caster_tag)),
            ("speed_catalyst".to_string(), tag(&cs.speed_tag)),
            ("attribute_catalyst".to_string(), tag(&cs.attribute_tag)),
            ("minion_catalyst".to_string(), tag(&cs.minion_tag)),
        ]);
        // Later entries win on equal keys, like the TS object literal.
        let mut tag_to_catalyst = HashMap::new();
        for (t, c) in [
            (&cs.life_tag, "life_catalyst"),
            (&cs.mana_tag, "mana_catalyst"),
            (&cs.armour_tag, "defences_catalyst"),
            (&cs.evasion_tag, "defences_catalyst"),
            (&cs.energy_shield_tag, "defences_catalyst"),
            (&cs.physical_tag, "physical_catalyst"),
            (&cs.fire_tag, "fire_catalyst"),
            (&cs.cold_tag, "cold_catalyst"),
            (&cs.lightning_tag, "lightning_catalyst"),
            (&cs.chaos_tag, "chaos_catalyst"),
            (&cs.attack_tag, "attack_catalyst"),
            (&cs.caster_tag, "caster_catalyst"),
            (&cs.speed_tag, "speed_catalyst"),
            (&cs.attribute_tag, "attribute_catalyst"),
            (&cs.minion_tag, "minion_catalyst"),
        ] {
            tag_to_catalyst.insert(t.clone(), c.to_string());
        }
        self.tag_to_catalyst = tag_to_catalyst;
    }

    /// `ITEM_BY_REF`
    pub fn item_by_ref(&self, ns: Namespace, name: &str) -> Option<&[BaseType]> {
        self.items.by_ref(ns, name)
    }

    /// `ITEM_BY_TRANSLATED`
    pub fn item_by_translated(&self, ns: Namespace, name: &str) -> Option<&[BaseType]> {
        self.items.by_translated(ns, name)
    }
}

/// `augmentsToLookup`
pub fn augments_to_lookup(augment_list: &[BaseType]) -> HashMap<String, Vec<AugmentData>> {
    let mut out: HashMap<String, Vec<AugmentData>> = HashMap::new();
    for augment in augment_list {
        let Some(lines) = &augment.augment else {
            continue;
        };
        for line in lines {
            let Some(trade_id) = line.trade_id() else {
                continue;
            };
            out.entry(augment.ref_name.clone())
                .or_default()
                .push(AugmentData {
                    augment: augment.name.clone(),
                    ref_name: augment.ref_name.clone(),
                    base_stat: line.string.clone(),
                    values: line.values.clone(),
                    id: trade_id
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "undefined".to_string()),
                    categories: line.categories.clone(),
                    icon: augment.icon.clone(),
                });
        }
    }
    out
}

/// `augmentsToLookupTradeId`
pub fn augments_to_lookup_trade_id(augment_list: &[BaseType]) -> HashMap<String, Vec<AugmentData>> {
    let mut out: HashMap<String, Vec<AugmentData>> = HashMap::new();
    for augment in augment_list {
        let Some(lines) = &augment.augment else {
            continue;
        };
        for line in lines {
            let Some(trade_id) = line.trade_id() else {
                continue;
            };
            let id = trade_id
                .first()
                .cloned()
                .unwrap_or_else(|| "undefined".to_string());
            out.entry(id.clone()).or_default().push(AugmentData {
                augment: augment.name.clone(),
                ref_name: augment.ref_name.clone(),
                base_stat: line.string.clone(),
                values: line.values.clone(),
                id,
                categories: line.categories.clone(),
                icon: augment.icon.clone(),
            });
        }
    }
    out
}

/// `groupAugments`
pub fn group_augments(augment_list: &[BaseType]) -> AugmentGroup<BaseType> {
    let mut grouped: AugmentGroup<BaseType> = AugmentGroup::default();

    let normal_runes: std::collections::HashSet<&str> = augment_list
        .iter()
        .map(|a| a.ref_name.as_str())
        .filter(|r| {
            if !r.contains("Rune") {
                return false;
            }
            if r.starts_with("Greater") || r.starts_with("Perfect") || r.starts_with("Lesser") {
                return false;
            }
            let split: Vec<&str> = r.split(' ').collect();
            split.len() == 2 && split[1] == "Rune"
        })
        .collect();

    for augment in augment_list {
        let r = augment.ref_name.as_str();
        if r.contains("Rune") {
            let not_first = r.split(' ').skip(1).collect::<Vec<_>>().join(" ");
            if normal_runes.contains(not_first.as_str()) || normal_runes.contains(r) {
                if r.starts_with("Greater") {
                    grouped.rune.greater.push(augment.clone());
                } else if r.starts_with("Perfect") {
                    grouped.rune.perfect.push(augment.clone());
                } else if r.starts_with("Lesser") {
                    grouped.rune.lesser.push(augment.clone());
                } else {
                    grouped.rune.normal.push(augment.clone());
                }
            } else {
                grouped.rune.other.push(augment.clone());
            }
        } else if r.starts_with("Legacy") {
            grouped.legacy.push(augment.clone());
        } else if r.contains("Soul Core") {
            if r.starts_with("Soul Core") {
                grouped.soul_core.normal.push(augment.clone());
            } else {
                grouped.soul_core.special.push(augment.clone());
            }
        } else if r.contains("Thesis") {
            grouped.soul_core.special.push(augment.clone());
        } else if r.contains("Idol") {
            grouped.idol.push(augment.clone());
        } else {
            grouped.other.push(augment.clone());
        }
    }
    grouped
}

/// `renderer/public/data` of this repository (single source of truth for the data).
pub fn repo_data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../renderer/public/data")
}

/// `renderer/specs/data` (trade API snapshots used by the TS tests).
pub fn repo_trade_snapshot_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../renderer/specs/data")
}

/// Loads the trade snapshots in `renderer/specs/data`.
pub fn load_repo_trade_snapshot() -> Result<TradeData, DataError> {
    let dir = repo_trade_snapshot_dir();
    TradeData::from_json(
        &read_file(&dir.join("items.json"))?,
        &read_file(&dir.join("stats.json"))?,
    )
}
