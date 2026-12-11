//! Port of the Vitest specs `renderer/specs/Parser/{parsers,mapParser,fractureParsers,
//! sectionUnit,integration,modifiersParsers,advanced-mod-desc,magic-name,skillGem}.test.ts`.
//!
//! Expected values come from `renderer/specs/Parser/items.ts` / `mods.ts`, exported to
//! `fixtures/spec-items.json` and `fixtures/spec-mods.json` by `tools/golden-gen`.
//!
//! Not ported: `skillGem.test.ts` "Create Filter for uncut gems" (`createFilters` is part of the
//! price-check UI, outside the parser/data scope of this crate) and `example.test.ts` (trivial).

mod common;

use std::fs;

use common::game_data;
use ee2_data::{BaseType, Craftable, ItemCategory, Namespace};
use ee2_parser::advanced_mod_desc::{
    ModifierInfo, ParsedModifier, parse_mod_info_line, parse_mod_type,
};
use ee2_parser::modifiers::ModifierType;
use ee2_parser::parsed_item::{ItemRarity, ParsedItem, create_virtual_item};
use ee2_parser::parser::{
    SectionParseResult::{ParserSkipped, SectionParsed, SectionSkipped},
    *,
};
use serde_json::Value;

fn spec_items() -> Value {
    let p = common::repo_root().join("fixtures/spec-items.json");
    serde_json::from_str(&fs::read_to_string(p).expect("spec-items.json")).expect("json")
}

fn spec(name: &str) -> Value {
    spec_items()[name].clone()
}

fn raw(item: &Value) -> String {
    item["rawText"].as_str().expect("rawText").to_string()
}

fn num(item: &Value, key: &str) -> Option<f64> {
    item.get(key).and_then(Value::as_f64)
}

fn sections_of(item: &Value) -> Vec<Vec<String>> {
    item_text_to_sections(&raw(item))
}

fn category_of(item: &Value) -> Option<ItemCategory> {
    item.get("category")
        .map(|c| serde_json::from_value(c.clone()).expect("category"))
}

fn rarity_of(item: &Value) -> Option<ItemRarity> {
    item.get("rarity").and_then(Value::as_str).map(|r| match r {
        "Normal" => ItemRarity::Normal,
        "Magic" => ItemRarity::Magic,
        "Rare" => ItemRarity::Rare,
        "Unique" => ItemRarity::Unique,
        other => panic!("unknown rarity {other}"),
    })
}

fn lines(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_string()).collect()
}

/// `createTestItem()` of specs/helper.ts
fn create_test_item() -> ParsedItem {
    let mut item = create_virtual_item(ParsedItem::default());
    item.is_unidentified = false;
    item.info = BaseType {
        craftable: Some(Craftable {
            category: ItemCategory::Unknown,
            corrupted: None,
            unique_only: None,
        }),
        ..BaseType::simple(Namespace::Item, "", "test")
    };
    item
}

/// An item as built by the `[e2e] parseModifiers` tests.
fn item_for_modifiers(spec_item: &Value) -> ParsedItem {
    let mut item = ParsedItem {
        rarity: rarity_of(spec_item),
        category: category_of(spec_item),
        item_level: num(spec_item, "itemLevel"),
        ..ParsedItem::default()
    };
    item.info = BaseType::simple(
        Namespace::Item,
        "test",
        spec_item["info"]["refName"].as_str().expect("refName"),
    );
    item
}

// ---------------------------------------------------------------- parsers.test.ts

const STANDARD_ITEMS: [&str; 8] = [
    "RareItem",
    "MagicItem",
    "NormalItem",
    "UniqueItem",
    "RareWithImplicit",
    "HighDamageRareItem",
    "ArmourHighValueRareItem",
    "WandRareItem",
];

#[test]
fn item_text_to_sections_empty_string_does_not_panic() {
    let _ = item_text_to_sections("");
}

#[test]
fn item_text_to_sections_standard_items() {
    for name in STANDARD_ITEMS {
        let item = spec(name);
        let count = item["sectionCount"].as_u64().expect("sectionCount") as usize;
        assert_eq!(sections_of(&item).len(), count, "{name}");
    }
}

fn check_weapon(name: &str) {
    let data = game_data("en");
    let item = spec(name);
    let sections = sections_of(&item);
    let mut parsed = ParsedItem::default();
    let res = parse_weapon(&sections[1], &mut parsed, data).expect("parse_weapon");
    assert_eq!(res, SectionParsed, "{name}");
    assert_eq!(
        parsed.weapon_physical,
        num(&item, "weaponPHYSICAL"),
        "{name}"
    );
    assert_eq!(
        parsed.weapon_elemental,
        num(&item, "weaponELEMENTAL"),
        "{name}"
    );
    assert_eq!(parsed.weapon_as, num(&item, "weaponAS"), "{name}");
    assert_eq!(parsed.weapon_crit, num(&item, "weaponCRIT"), "{name}");
    assert_eq!(parsed.weapon_reload, num(&item, "weaponRELOAD"), "{name}");
    if name == "HighDamageRareItem" {
        assert_eq!(parsed.quality, num(&item, "quality"));
    }
}

#[test]
fn parse_weapon_magic() {
    check_weapon("MagicItem");
}
#[test]
fn parse_weapon_rare() {
    check_weapon("RareItem");
}
#[test]
fn parse_weapon_high_damage_rare() {
    check_weapon("HighDamageRareItem");
}

fn check_armour(name: &str) {
    let data = game_data("en");
    let item = spec(name);
    let sections = sections_of(&item);
    let mut parsed = ParsedItem::default();
    let res = parse_armour(&sections[1], &mut parsed, data).expect("parse_armour");
    assert_eq!(res, SectionParsed, "{name}");
    assert_eq!(parsed.armour_ar, num(&item, "armourAR"), "{name}");
    assert_eq!(parsed.armour_ev, num(&item, "armourEV"), "{name}");
    assert_eq!(parsed.armour_es, num(&item, "armourES"), "{name}");
    assert_eq!(parsed.quality, num(&item, "quality"), "{name}");
    assert_eq!(parsed.armour_block, num(&item, "armourBLOCK"), "{name}");
}

#[test]
fn parse_armour_normal() {
    check_armour("NormalItem");
}
#[test]
fn parse_armour_unique() {
    check_armour("UniqueItem");
}
#[test]
fn parse_armour_high_value_rare() {
    check_armour("ArmourHighValueRareItem");
}

#[test]
fn parse_requirements_items() {
    let data = game_data("en");
    for name in [
        "NormalItem",
        "MagicItem",
        "RareItem",
        "UniqueItem",
        "RareWithImplicit",
        "HighDamageRareItem",
        "ArmourHighValueRareItem",
        "WandRareItem",
        "RequiresOneAttribute",
    ] {
        let item = spec(name);
        let sections = sections_of(&item);
        let section = sections
            .iter()
            .find(|s| {
                s.iter()
                    .any(|l| l.starts_with(data.client_strings.requires.as_str()))
            })
            .expect("requires section");
        let mut parsed = ParsedItem::default();
        let res = parse_requirements(section, &mut parsed, data).expect("parse");
        assert_eq!(res, SectionParsed, "{name}");
        let r = parsed.requires.expect("requires");
        let e = &item["requires"];
        assert_eq!(
            (r.level, r.str, r.dex, r.int),
            (
                e["level"].as_f64().unwrap_or(0.0),
                e["str"].as_f64().unwrap_or(0.0),
                e["dex"].as_f64().unwrap_or(0.0),
                e["int"].as_f64().unwrap_or(0.0)
            ),
            "{name}"
        );
    }
}

#[test]
fn parse_requirements_regex_per_language() {
    for (lang, text, expected) in [
        (
            "en",
            "Requires: Level 28, 57 (augmented) Str",
            (28.0, 57.0, 0.0, 0.0),
        ),
        (
            "cmn-Hant",
            "需求: 等級 80, 108 (unmet) 智慧",
            (80.0, 0.0, 0.0, 108.0),
        ),
        (
            "ja",
            "装備条件：レベル 72, 70 筋力, 70 知性",
            (72.0, 70.0, 0.0, 70.0),
        ),
        (
            "ko",
            "요구 사항: 레벨 78, 89 힘, 89 (unmet) 민첩",
            (78.0, 89.0, 89.0, 0.0),
        ),
        (
            "cmn-Hant",
            "需求: 等級 78, 54 力量, 138 智慧",
            (78.0, 54.0, 0.0, 138.0),
        ),
        (
            "ru",
            "Требуется: Уровень 80, 59 (unmet) Ловк, 59 Инт",
            (80.0, 0.0, 59.0, 59.0),
        ),
    ] {
        let data = game_data(lang);
        let mut parsed = ParsedItem::default();
        let res = parse_requirements(&lines(&[text]), &mut parsed, data).expect("parse");
        assert_eq!(res, SectionParsed, "{lang}: {text}");
        let r = parsed.requires.expect("requires");
        assert_eq!((r.level, r.str, r.dex, r.int), expected, "{lang}: {text}");
    }
}

// ---------------------------------------------------------------- mapParser.test.ts

fn map_item(tier: Option<f64>) -> ParsedItem {
    let mut item = ParsedItem::default();
    item.info.map = Some(ee2_data::MapInfo {
        screenshot: None,
        tier,
    });
    item
}

#[test]
fn parse_map_each_section_is_recognized() {
    let data = game_data("en");
    for name in ["RareMap", "RareMapFakeAllProps"] {
        let t = spec(name);
        let sections = sections_of(&t);
        let tier = num(&t, "mapTier");
        let mut parsed = map_item(tier);
        let res = parse_waystone(&sections[1], &mut parsed, data).expect("parse");
        assert_eq!(res, SectionParsed, "{name}");
        assert_eq!(parsed.map_tier, tier, "{name}");
    }
}

#[test]
fn parse_map_each_mod_section_adds_correct_values() {
    let data = game_data("en");
    for name in ["RareMap", "RareMapFakeAllProps"] {
        let t = spec(name);
        let sections = sections_of(&t);
        let mut parsed = map_item(num(&t, "mapTier"));
        let res = parse_waystone(&sections[1], &mut parsed, data).expect("parse");
        assert_eq!(res, SectionParsed, "{name}");
        assert_eq!(parsed.map_pack_size, num(&t, "mapPackSize"), "{name}");
        assert_eq!(parsed.map_item_rarity, num(&t, "mapItemRarity"), "{name}");
        assert_eq!(parsed.map_revives, num(&t, "mapRevives"), "{name}");
        assert_eq!(parsed.map_drop_chance, num(&t, "mapDropChance"), "{name}");
        assert_eq!(
            parsed.map_magic_monsters,
            num(&t, "mapMagicMonsters"),
            "{name}"
        );
        assert_eq!(
            parsed.map_rare_monsters,
            num(&t, "mapRareMonsters"),
            "{name}"
        );
    }
}

// ---------------------------------------------------------------- fractureParsers.test.ts

fn item_with_mods(types: &[ModifierType]) -> ParsedItem {
    ParsedItem {
        new_mods: types
            .iter()
            .map(|t| ParsedModifier {
                info: ModifierInfo::new(*t),
                stats: Vec::new(),
            })
            .collect(),
        ..ParsedItem::default()
    }
}

#[test]
fn adds_fractured_if_some_mod_is_fractured() {
    let data = game_data("en");
    let mut item = item_with_mods(&[
        ModifierType::Fractured,
        ModifierType::Explicit,
        ModifierType::Explicit,
    ]);
    parse_fractured(&mut item, data).expect("ok");
    assert_eq!(item.is_fractured, Some(true));
}

#[test]
fn does_nothing_if_no_mod_is_fractured() {
    let data = game_data("en");
    let mut item = item_with_mods(&[ModifierType::Implicit, ModifierType::Explicit]);
    parse_fractured(&mut item, data).expect("ok");
    assert_eq!(item.is_fractured, None);
}

// ---------------------------------------------------------------- sectionUnit.test.ts

#[test]
fn can_parse_normal_unidentified() {
    let data = game_data("en");
    let mut item = ParsedItem::default();
    let res = parse_unidentified(&lines(&["Unidentified"]), &mut item, data).expect("ok");
    assert_eq!(res, SectionParsed);
    assert!(item.is_unidentified);
    assert_eq!(item.unidentified_tier, None);
}

#[test]
fn can_parse_unidentified_with_tier() {
    let data = game_data("en");
    let mut item = ParsedItem::default();
    let res = parse_unidentified(&lines(&["Unidentified (Tier 4)"]), &mut item, data).expect("ok");
    assert_eq!(res, SectionParsed);
    assert!(item.is_unidentified);
    assert_eq!(item.unidentified_tier, Some(4.0));
}

#[test]
fn shouldnt_be_unidentified() {
    let data = game_data("en");
    for l in [
        lines(&["Item Level: 54"]),
        lines(&[
            "{ Implicit Modifier — Elemental, Cold, Resistance }",
            "+23(20-30)% to Cold Resistance",
        ]),
        lines(&["Item Class: Rings", "Rarity: Magic", "Sapphire Ring"]),
    ] {
        let mut item = ParsedItem::default();
        let res = parse_unidentified(&l, &mut item, data).expect("ok");
        assert_eq!(res, SectionSkipped);
        assert!(!item.is_unidentified);
        assert_eq!(item.unidentified_tier, None);
    }
}

fn item_with_ref(ref_name: &str) -> ParsedItem {
    let mut item = create_test_item();
    item.info.ref_name = ref_name.to_string();
    item
}

#[test]
fn parse_trials_djinn_barya() {
    let data = game_data("en");
    for (l, area, count) in [
        (["Area Level: 25", "Number of Trials: 1"], 25.0, 1.0),
        (["Area Level: 58", "Number of Trials: 2"], 58.0, 2.0),
        (["Area Level: 70", "Number of Trials: 3"], 70.0, 3.0),
        (["Area Level: 80", "Number of Trials: 4"], 80.0, 4.0),
    ] {
        let mut item = item_with_ref("Djinn Barya");
        let res = parse_trials(&lines(&l), &mut item, data).expect("ok");
        assert_eq!(res, SectionParsed);
        assert_eq!(item.area_level, Some(area));
        assert_eq!(item.trials.expect("trials").number_of_trials, Some(count));
    }
}

#[test]
fn parse_trials_inscribed_ultimatum() {
    let data = game_data("en");
    let cases: [(&[&str], f64, f64, Option<&str>); 6] = [
        (&["Area Level: 27", "Number of Trials: 1"], 27.0, 1.0, None),
        (&["Area Level: 56", "Number of Trials: 2"], 56.0, 2.0, None),
        (&["Area Level: 69", "Number of Trials: 3"], 69.0, 3.0, None),
        (
            &["Area Level: 75", "Number of Trials: 4", "Victorious"],
            75.0,
            4.0,
            Some("Victorious"),
        ),
        (
            &["Area Level: 76", "Number of Trials: 4", "Cowardly"],
            76.0,
            4.0,
            Some("Cowardly"),
        ),
        (
            &["Area Level: 79", "Number of Trials: 4", "Deadly"],
            79.0,
            4.0,
            Some("Deadly"),
        ),
    ];
    for (l, area, count, hint) in cases {
        let mut item = item_with_ref("Inscribed Ultimatum");
        let res = parse_trials(&lines(l), &mut item, data).expect("ok");
        assert_eq!(res, SectionParsed);
        assert_eq!(item.area_level, Some(area));
        let trials = item.trials.expect("trials");
        assert_eq!(trials.number_of_trials, Some(count));
        assert_eq!(trials.ultimatum_hint, hint);
    }
}

#[test]
fn parse_trials_skips_non_trial_items() {
    let data = game_data("en");
    let cases: [(&str, &[&str]); 6] = [
        ("Divine Crown", &["Area Level: 27", "Number of Trials: 1"]),
        ("Withered Wand", &["Area Level: 56", "Number of Trials: 2"]),
        (
            "Uncut Support Gem (Level 5)",
            &["Area Level: 69", "Number of Trials: 3"],
        ),
        (
            "Ornate Belt",
            &["Area Level: 75", "Number of Trials: 4", "Victorious"],
        ),
        (
            "Rider Bow",
            &["Area Level: 76", "Number of Trials: 4", "Cowardly"],
        ),
        ("", &["Area Level: 79", "Number of Trials: 4", "Deadly"]),
    ];
    for (ref_name, l) in cases {
        let mut item = item_with_ref(ref_name);
        let res = parse_trials(&lines(l), &mut item, data).expect("ok");
        assert_eq!(res, ParserSkipped);
        assert_eq!(item.area_level, None);
        assert!(item.trials.is_none());
    }
}

// ---------------------------------------------------------------- integration.test.ts

#[test]
fn integration_parses_bow_dps() {
    let data = game_data("en");
    let t = spec("RareItem");
    let item = parse_clipboard(&raw(&t), data).expect("ok");
    assert_eq!(item.weapon_physical, num(&t, "weaponPHYSICAL"));
    assert_eq!(item.weapon_elemental, num(&t, "weaponELEMENTAL"));
    assert_eq!(item.weapon_as, num(&t, "weaponAS"));
    assert_eq!(item.weapon_crit, num(&t, "weaponCRIT"));
    let r = item.requires.expect("requires");
    assert_eq!((r.level, r.str, r.dex, r.int), (51.0, 0.0, 103.0, 0.0));
}

#[test]
fn integration_parses_a_spectres_spirit() {
    let data = game_data("en");
    let t = spec("SpectreIncSpirit");
    let item = parse_clipboard(&raw(&t), data).expect("ok");
    assert_eq!(item.weapon_spirit, num(&t, "weaponSPIRIT"));
    let r = item.requires.expect("requires");
    let e = &t["requires"];
    assert_eq!(
        (r.level, r.str, r.dex, r.int),
        (
            e["level"].as_f64().unwrap_or(0.0),
            e["str"].as_f64().unwrap_or(0.0),
            e["dex"].as_f64().unwrap_or(0.0),
            e["int"].as_f64().unwrap_or(0.0)
        )
    );
}

#[test]
fn integration_parses_armour_props() {
    let data = game_data("en");
    let t = spec("NormalItem");
    let item = parse_clipboard(&raw(&t), data).expect("ok");
    assert_eq!(item.armour_ar, num(&t, "armourAR"));
    assert_eq!(item.armour_ev, num(&t, "armourEV"));
    assert_eq!(item.armour_es, num(&t, "armourES"));
    let r = item.requires.expect("requires");
    let e = &t["requires"];
    assert_eq!(r.level, e["level"].as_f64().unwrap_or(0.0));
}

#[test]
fn integration_parses_charm_quality() {
    let data = game_data("en");
    let t = spec("CharmQuality");
    let item = parse_clipboard(&raw(&t), data).expect("ok");
    assert_eq!(item.quality, num(&t, "quality"));
}

// ---------------------------------------------------------------- modifiersParsers.test.ts

#[test]
fn e2e_parse_modifiers_each_mod_section_is_recognized() {
    let data = game_data("en");
    let cases: [(&str, &[usize]); 9] = [
        ("MagicItem", &[4]),
        ("RareItem", &[4]),
        ("UniqueItem", &[4]),
        ("RareWithImplicit", &[3, 4]),
        ("HighDamageRareItem", &[5, 6, 7]),
        ("ArmourHighValueRareItem", &[5, 6]),
        ("WandRareItem", &[3, 4]),
        ("TwoImplicitItem", &[3, 4]),
        ("TwoLineOneImplicitItem", &[2, 3]),
    ];
    for (name, secs) in cases {
        let t = spec(name);
        let sections = sections_of(&t);
        let mut item = item_for_modifiers(&t);
        for s in secs {
            let res = parse_modifiers(&sections[*s], &mut item, data).expect("ok");
            assert_eq!(res, SectionParsed, "{name} section {s}");
        }
    }
}

#[test]
fn e2e_parse_modifiers_adds_correct_count_to_new_mods() {
    let data = game_data("en");
    let count = |t: &Value, k: &str| t[k].as_u64().expect(k) as usize;
    let explicit = |t: &Value| count(t, "explicitCount");
    #[allow(clippy::type_complexity)]
    let cases: Vec<(&str, usize, Box<dyn Fn(&Value) -> usize>)> = vec![
        ("MagicItem", 4, Box::new(explicit)),
        ("RareItem", 4, Box::new(explicit)),
        ("UniqueItem", 4, Box::new(|t| count(t, "uniqueAffixCount"))),
        (
            "RareWithImplicit",
            3,
            Box::new(|t| count(t, "implicitCount")),
        ),
        ("RareWithImplicit", 4, Box::new(explicit)),
        ("HighDamageRareItem", 5, Box::new(|_| 1)),
        (
            "HighDamageRareItem",
            6,
            Box::new(|t| count(t, "implicitCount")),
        ),
        ("HighDamageRareItem", 7, Box::new(explicit)),
        ("ArmourHighValueRareItem", 5, Box::new(|_| 1)),
        ("ArmourHighValueRareItem", 6, Box::new(explicit)),
        ("WandRareItem", 3, Box::new(|t| count(t, "implicitCount"))),
        ("WandRareItem", 4, Box::new(explicit)),
        ("NormalShield", 4, Box::new(|t| count(t, "implicitCount"))),
        (
            "TwoImplicitItem",
            3,
            Box::new(|t| count(t, "implicitCount")),
        ),
        ("TwoImplicitItem", 4, Box::new(explicit)),
        (
            "TwoLineOneImplicitItem",
            2,
            Box::new(|t| count(t, "implicitCount")),
        ),
        ("TwoLineOneImplicitItem", 3, Box::new(explicit)),
    ];
    for (name, section, expected) in cases {
        let t = spec(name);
        let sections = sections_of(&t);
        let mut item = item_for_modifiers(&t);
        let res = parse_modifiers(&sections[section], &mut item, data).expect("ok");
        assert_eq!(res, SectionParsed, "{name}:{section}");
        assert_eq!(item.new_mods.len(), expected(&t), "{name}:{section}");
        assert_eq!(item.unknown_modifiers.len(), 0, "{name}:{section}");
    }
}

fn rare_bow() -> ParsedItem {
    ParsedItem {
        rarity: Some(ItemRarity::Rare),
        category: Some(ItemCategory::Bow),
        ..ParsedItem::default()
    }
}

fn split(text: &str) -> Vec<String> {
    text.split('\n').map(str::to_string).collect()
}

#[test]
fn unit_parse_modifiers_explicit() {
    let data = game_data("en");
    let section = "{ Fractured Prefix Modifier \"Electrocuting\" (Tier: 2) — Damage, Elemental, Lightning, Attack }
Adds 10(1-16) to 273(239-300) Lightning Damage
{ Prefix Modifier \"Razor-sharp\" (Tier: 3) — Damage, Physical, Attack }
Adds 24(23-35) to 51(39-59) Physical Damage
{ Master Crafted Prefix Modifier \"Overpowering\" (Tier: 2) — Damage, Elemental, Attack }
109(100-119)% increased Elemental Damage with Attacks
{ Suffix Modifier \"of the Drought\" (Tier: 1) — Mana, Physical, Attack }
Leeches 7.59(7-7.9)% of Physical Damage as Mana
{ Desecrated Suffix Modifier \"of Siphoning\" (Tier: 3) — Mana }
Gain 21(21-27) Mana per enemy killed
{ Suffix Modifier \"of Acclaim\" (Tier: 1) — Attack, Speed }
18(17-19)% increased Attack Speed
";
    let mut item = rare_bow();
    let res = parse_modifiers(&split(section), &mut item, data).expect("ok");
    assert_eq!(res, SectionParsed);
}

fn check_single(section: &str, expected: ModifierType) {
    let data = game_data("en");
    let mut item = rare_bow();
    let res = parse_modifiers(&split(section), &mut item, data).expect("ok");
    assert_eq!(res, SectionParsed);
    assert_eq!(item.new_mods.len(), 1);
    assert_eq!(item.unknown_modifiers.len(), 0);
    assert_eq!(item.new_mods[0].info.type_, expected);
}

#[test]
fn unit_parse_modifiers_implicit() {
    check_single(
        "{ Implicit Modifier — Attack }\nLoads an additional bolt\n",
        ModifierType::Implicit,
    );
}

#[test]
fn unit_parse_modifiers_granted_skill() {
    check_single(
        "Grants Skill: Level 18 Cackling Companions\n",
        ModifierType::Skill,
    );
}

#[test]
fn unit_parse_modifiers_augment() {
    check_single(
        "18% increased Physical Damage (rune)\nGain 24 Mana per enemy killed (rune)\n",
        ModifierType::Augment,
    );
}

#[test]
fn unit_parse_modifiers_enchant() {
    let data = game_data("en");
    let mut item = rare_bow();
    let res = parse_modifiers(
        &split("45% increased Elemental Damage with Attacks (enchant)\n"),
        &mut item,
        data,
    )
    .expect("ok");
    assert_eq!(res, SectionParsed);
}

#[test]
fn unit_parse_modifiers_new_enchant() {
    check_single(
        "{ Enhancement }\nAllocates Core of the Guardian — Unscalable Value\n",
        ModifierType::Enchant,
    );
}

// ---------------------------------------------------------------- advanced-mod-desc.test.ts

fn spec_mods() -> Vec<Value> {
    let p = common::repo_root().join("fixtures/spec-mods.json");
    serde_json::from_str(&fs::read_to_string(p).expect("spec-mods.json")).expect("json")
}

fn mod_type_of(v: &Value) -> ModifierType {
    let s = v.as_str().expect("type");
    [
        ModifierType::Pseudo,
        ModifierType::Explicit,
        ModifierType::Implicit,
        ModifierType::Crafted,
        ModifierType::Enchant,
        ModifierType::Fractured,
        ModifierType::Desecrated,
        ModifierType::Veiled,
        ModifierType::Necropolis,
        ModifierType::Sanctum,
        ModifierType::Augment,
        ModifierType::AddedAugment,
        ModifierType::Skill,
        ModifierType::Scourge,
    ]
    .into_iter()
    .find(|t| t.as_str() == s)
    .unwrap_or_else(|| panic!("unknown modifier type {s}"))
}

#[test]
fn parse_mod_type_parses_mod_type() {
    let data = game_data("en");
    let mods = spec_mods();
    assert!(!mods.is_empty());
    for m in &mods {
        let text = m["rawText"].as_str().expect("rawText");
        let (mod_type, _) = parse_mod_type(&split(text), &data.client_strings);
        let expected = mod_type_of(&m["type"]);
        let allowed: Option<&[ModifierType]> = match expected {
            ModifierType::Implicit => Some(&[ModifierType::Explicit, ModifierType::Implicit]),
            ModifierType::Fractured => Some(&[ModifierType::Explicit, ModifierType::Fractured]),
            ModifierType::Desecrated => Some(&[ModifierType::Explicit, ModifierType::Desecrated]),
            ModifierType::Crafted => Some(&[ModifierType::Explicit, ModifierType::Crafted]),
            _ => None,
        };
        match allowed {
            Some(a) => assert!(a.contains(&mod_type), "{text}"),
            None => assert_eq!(mod_type, expected, "{text}"),
        }
    }
}

#[test]
fn parse_mod_info_line_parses_everything() {
    let data = game_data("en");
    for m in &spec_mods() {
        let text = m["rawText"].as_str().expect("rawText");
        let (mod_type, ls) = parse_mod_type(&split(text), &data.client_strings);
        let info = parse_mod_info_line(&ls[0], mod_type, &data.client_strings).expect("ok");
        assert_eq!(info.type_, mod_type_of(&m["type"]), "type: {text}");
        let generation = info.generation.map(|g| serde_json::to_value(g).expect("g"));
        assert_eq!(
            generation.as_ref(),
            m.get("generation"),
            "generation: {text}"
        );
        assert_eq!(
            info.name.as_deref(),
            m.get("name").and_then(Value::as_str),
            "name: {text}"
        );
        assert_eq!(
            info.tier,
            m.get("tier").and_then(Value::as_f64),
            "tier: {text}"
        );
        let tags: Vec<String> = m["tags"]
            .as_array()
            .expect("tags")
            .iter()
            .map(|t| t.as_str().expect("tag").to_string())
            .collect();
        assert_eq!(info.tags, tags, "tags: {text}");
    }
}

// ---------------------------------------------------------------- magic-name.test.ts

fn check_magic(lang: &str, cases: &[(&str, &str)]) {
    let data = game_data(lang);
    for (name, expected) in cases {
        assert_eq!(
            ee2_parser::magic_name::magic_basetype(name, data)
                .expect("ok")
                .as_deref(),
            Some(*expected),
            "{lang}: {name}"
        );
    }
}

const MAGIC_EN: [(&str, &str); 4] = [
    ("Rattling Sceptre", "Rattling Sceptre"),
    ("Cultist Greathammer of Nourishment", "Cultist Greathammer"),
    ("Pulsing Antler Focus", "Antler Focus"),
    ("Reaver's Temple Maul of Stunning", "Temple Maul"),
];

#[test]
fn magic_name_en() {
    check_magic("en", &MAGIC_EN);
}

#[test]
fn magic_name_cmn_hant() {
    check_magic(
        "cmn-Hant",
        &[
            ("雜響權杖", "雜響權杖"),
            ("營養之教徒巨錘", "教徒巨錘"),
            ("脈衝的靈鹿法器", "靈鹿法器"),
            ("掠奪者的擊暈之神殿重錘", "神殿重錘"),
        ],
    );
}

#[test]
fn magic_name_cmn_hant_when_ui_returns_english_name() {
    check_magic("cmn-Hant", &MAGIC_EN);
}

// ---------------------------------------------------------------- skillGem.test.ts

#[test]
fn is_item_missing_item_class_for_meta_skill_gem() {
    let data = game_data("en");
    let sections = sections_of(&spec("MetaSkillGem"));
    assert!(is_item_missing_item_class(&sections[0], data));
}

#[test]
fn is_item_missing_item_class_false_for_any_other_item() {
    let data = game_data("en");
    let sections = sections_of(&spec("RareItem"));
    assert!(!is_item_missing_item_class(&sections[0], data));
}

#[test]
fn uncut_gems_parse_correctly() {
    let data = game_data("en");
    for name in ["UncutSkillGem", "UncutSpiritGem", "UncutSupportGem"] {
        let t = spec(name);
        let item = parse_clipboard(&raw(&t), data).expect(name);
        assert_eq!(item.category, category_of(&t), "{name}");
        assert_eq!(item.gem_level, None, "{name}");
    }
}

#[test]
fn skill_gems_parse_correctly() {
    let data = game_data("en");
    let t = spec("MetaSkillGem");
    let item = parse_clipboard(&raw(&t), data).expect("ok");
    assert_eq!(item.category, category_of(&t));
    assert_eq!(item.gem_level, num(&t, "gemLevel"));
}
