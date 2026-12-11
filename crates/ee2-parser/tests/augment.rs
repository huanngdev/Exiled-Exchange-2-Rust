//! Port of `renderer/specs/Parser/augment.test.ts`.

mod common;

use std::sync::Arc;

use common::game_data;
use ee2_data::{ItemCategory, Stat};
use ee2_parser::advanced_mod_desc::{ModifierInfo, ParsedModifier};
use ee2_parser::modifiers::{ModifierType, StatCalculated, StatRoll, StatSource};
use ee2_parser::parsed_item::{AugmentSockets, ParsedItem, create_virtual_item};
use ee2_parser::parser::{
    SectionParseResult::{ParserSkipped, SectionParsed, SectionSkipped},
    apply_augment_sockets, determine_augments, modified_bfs, parse_augment_sockets,
};
use ee2_parser::stat_translations::{ParsedRoll, ParsedStat};

fn create_test_item() -> ParsedItem {
    let mut item = create_virtual_item(ParsedItem::default());
    item.info = ee2_data::BaseType {
        craftable: Some(ee2_data::Craftable {
            category: ItemCategory::Unknown,
            corrupted: None,
            unique_only: None,
        }),
        ..ee2_data::BaseType::simple(ee2_data::Namespace::Item, "", "test")
    };
    item
}

/// `createParsedStat` of specs/helper.ts
fn create_parsed_stat(stat_ref: &str, value: f64) -> ParsedStat {
    let data = game_data("en");
    let stat = data.stats.by_ref(stat_ref).expect("stat").clone();
    ParsedStat {
        translation: stat.matchers[0].clone(),
        roll: Some(ParsedRoll {
            unscalable: false,
            legacy: None,
            dp: stat.dp.unwrap_or(false),
            value,
            min: value,
            max: value,
            option: None,
        }),
        stat,
        from_added_augment: None,
    }
}

/// `makeCalcStat` of specs/helper.ts
fn make_calc_stat(stat_ref: &str, value: f64, type_: ModifierType) -> StatCalculated {
    let parsed = create_parsed_stat(stat_ref, value);
    StatCalculated {
        stat: parsed.stat.clone(),
        type_,
        sources: vec![StatSource {
            contributes: parsed.roll.map(|r| StatRoll::new(r.value, r.min, r.max)),
            modifier: ParsedModifier {
                info: ModifierInfo::new(type_),
                stats: vec![parsed.clone()],
            },
            stat: parsed,
        }],
    }
}

fn augment_mod() -> ParsedModifier {
    ParsedModifier {
        info: ModifierInfo::new(ModifierType::Augment),
        stats: Vec::new(),
    }
}

fn refs(v: &[ee2_data::BaseType]) -> Vec<&str> {
    v.iter().map(|a| a.ref_name.as_str()).collect()
}

// ---------------------------------------------------------------- determineAugments

#[test]
fn determine_augments_returns_correct_base_types() {
    let data = game_data("en");
    let calc = make_calc_stat("#% increased Physical Damage", 36.0, ModifierType::Augment);
    let result = determine_augments(&augment_mod(), &[&calc], data).expect("ok");
    assert_eq!(refs(&result), ["Greater Iron Rune", "Greater Iron Rune"]);
}

#[test]
fn determine_augments_works_for_one_item() {
    let data = game_data("en");
    let calc = make_calc_stat("#% to Lightning Resistance", 10.0, ModifierType::Augment);
    let result = determine_augments(&augment_mod(), &[&calc], data).expect("ok");
    assert_eq!(refs(&result), ["Lesser Storm Rune"]);
}

fn lightning_stat() -> Arc<Stat> {
    let ids = |p: &str| serde_json::json!([format!("{p}.stat_3336890334")]);
    Arc::new(
        serde_json::from_value(serde_json::json!({
            "ref": "Adds # to # Lightning Damage",
            "better": 1,
            "matchers": [{ "string": "Adds # to # Lightning Damage" }],
            "trade": { "ids": {
                "explicit": ids("explicit"), "fractured": ids("fractured"), "enchant": ids("enchant"),
                "rune": ids("rune"), "desecrated": ids("desecrated"), "crafted": ids("crafted"),
            } },
            "id": "local_minimum_added_lightning_damage",
        }))
        .expect("stat"),
    )
}

#[test]
fn determine_augments_handles_range_mods_correctly() {
    let data = game_data("en");
    let stat = lightning_stat();
    let parsed = ParsedStat {
        stat: stat.clone(),
        translation: stat.matchers[0].clone(),
        roll: Some(ParsedRoll {
            unscalable: false,
            legacy: None,
            dp: false,
            value: 15.5,
            min: 15.5,
            max: 15.5,
            option: None,
        }),
        from_added_augment: None,
    };
    let calc = StatCalculated {
        stat: stat.clone(),
        type_: ModifierType::Augment,
        sources: vec![StatSource {
            modifier: ParsedModifier {
                info: ModifierInfo::new(ModifierType::Augment),
                stats: vec![parsed.clone()],
            },
            stat: parsed,
            contributes: Some(StatRoll::new(15.5, 15.5, 15.5)),
        }],
    };
    let result = determine_augments(&augment_mod(), &[&calc], data).expect("ok");
    assert_eq!(refs(&result), ["Greater Storm Rune"]);
}

#[test]
fn determine_augments_works_for_bonded_augments() {
    let data = game_data("en");
    let calc = make_calc_stat(
        "Idols socketed in this item gain the benefits of their Bonded modifiers",
        1.0,
        ModifierType::Augment,
    );
    let result = determine_augments(&augment_mod(), &[&calc], data).expect("ok");
    assert_eq!(refs(&result), ["Fox Idol"]);
}

// ---------------------------------------------------------------- BFS

#[test]
fn bfs_returns_valid_combination() {
    assert_eq!(
        modified_bfs(36.0, &mut Vec::new(), &[14.0, 16.0, 18.0, 20.0]),
        Some(vec![18.0, 18.0])
    );
}

#[test]
fn bfs_table() {
    #[allow(clippy::type_complexity)]
    let cases: [(f64, &[f64], Option<&[f64]>); 8] = [
        (40.0, &[14.0, 16.0, 18.0, 20.0], Some(&[20.0, 20.0])),
        (20.0, &[14.0, 16.0, 18.0, 20.0], Some(&[20.0])),
        (19.0, &[14.0, 16.0, 18.0, 20.0], None),
        (15.0, &[5.0, 7.5, 10.0], Some(&[7.5, 7.5])),
        (34.0, &[14.0, 16.0, 18.0], Some(&[18.0, 16.0])),
        (10.0, &[10.0], Some(&[10.0])),
        (10.0, &[], None),
        (40.0, &[10.0, 20.0, 30.0], Some(&[20.0, 20.0])),
    ];
    for (i, (target, options, expected)) in cases.iter().enumerate() {
        let got = modified_bfs(*target, &mut Vec::new(), options);
        assert_eq!(got.as_deref(), *expected, "case {i}");
    }
}

#[test]
fn bfs_should_not_infinite_loop() {
    let r = modified_bfs(100.0, &mut Vec::new(), &[0.0; 100]).expect("array");
    assert!(r.is_empty());
    let r = modified_bfs(15.5, &mut Vec::new(), &[1.0; 4]).expect("array");
    assert!(r.is_empty());
}

// ---------------------------------------------------------------- parseAugmentSockets

#[test]
fn parse_augment_sockets_skips_items_without_sockets() {
    let data = game_data("en");
    let mut item = create_test_item();
    assert_eq!(
        parse_augment_sockets(&[], &mut item, data).expect("ok"),
        ParserSkipped
    );
}

#[test]
fn parse_augment_sockets_counts() {
    let data = game_data("en");
    for (line, expected) in [
        ("Sockets: S", 1.0),
        ("Sockets: S S", 2.0),
        ("Sockets: S S S", 3.0),
        ("Sockets: S S S S", 4.0),
        ("Sockets: S S S S S", 5.0),
    ] {
        let mut item = create_test_item();
        item.category = Some(ItemCategory::Gloves);
        let res = parse_augment_sockets(&[line.to_string()], &mut item, data).expect("ok");
        assert_eq!(res, SectionParsed);
        let s = item.augment_sockets.expect("sockets");
        assert_eq!(s.normal, 1.0);
        assert_eq!(s.empty, 0.0);
        assert_eq!(s.current, expected);
        assert!(s.augments.iter().all(Option::is_none));
        assert_eq!(s.augments.len() as f64, expected);
    }
}

#[test]
fn parse_augment_sockets_adds_sockets_on_non_socket_section() {
    let data = game_data("en");
    let mut item = create_test_item();
    item.category = Some(ItemCategory::Gloves);
    let res = parse_augment_sockets(&["text".to_string()], &mut item, data).expect("ok");
    assert_eq!(res, SectionSkipped);
    let s = item.augment_sockets.expect("sockets");
    assert_eq!((s.normal, s.empty, s.current), (1.0, 1.0, 0.0));
    assert!(s.augments.iter().all(Option::is_none));
    assert_eq!(s.augments.len(), 1);
}

// ---------------------------------------------------------------- applyAugmentSockets

fn sockets(empty: f64, current: f64, normal: f64, n: usize) -> AugmentSockets {
    AugmentSockets {
        empty,
        current,
        normal,
        augments: vec![None; n],
    }
}

fn item_with_augment_stats(
    category: ItemCategory,
    s: AugmentSockets,
    stats: &[StatCalculated],
) -> ParsedItem {
    let mut item = create_test_item();
    item.category = Some(category);
    item.augment_sockets = Some(s);
    item.stats_by_type = stats.to_vec();
    item.new_mods = vec![ParsedModifier {
        info: ModifierInfo::new(ModifierType::Augment),
        stats: stats.iter().map(|c| c.sources[0].stat.clone()).collect(),
    }];
    item
}

fn aug_refs(item: &ParsedItem) -> Vec<Option<&str>> {
    item.augment_sockets
        .as_ref()
        .expect("sockets")
        .augments
        .iter()
        .map(|a| a.as_ref().map(|e| e.ref_name.as_str()))
        .collect()
}

#[test]
fn apply_augment_sockets_does_nothing_on_item_without_sockets() {
    let data = game_data("en");
    let mut item = create_test_item();
    apply_augment_sockets(&mut item, data).expect("ok");
    assert_eq!(item, create_test_item());
}

#[test]
fn apply_augment_sockets_sets_empty_with_no_augment_stats() {
    let data = game_data("en");
    let mut item = create_test_item();
    item.category = Some(ItemCategory::Gloves);
    item.augment_sockets = Some(sockets(0.0, 2.0, 2.0, 2));
    apply_augment_sockets(&mut item, data).expect("ok");
    let s = item.augment_sockets.as_ref().expect("sockets");
    assert_eq!((s.empty, s.current, s.normal), (2.0, 2.0, 2.0));
    assert!(s.augments.iter().all(Option::is_none));
}

#[test]
fn apply_augment_sockets_applies_correct_augment() {
    let data = game_data("en");
    let stat = make_calc_stat("#% increased Physical Damage", 18.0, ModifierType::Augment);
    let mut item = item_with_augment_stats(ItemCategory::Bow, sockets(0.0, 2.0, 2.0, 2), &[stat]);
    apply_augment_sockets(&mut item, data).expect("ok");
    let s = item.augment_sockets.as_ref().expect("sockets");
    assert_eq!((s.empty, s.current, s.normal), (1.0, 2.0, 2.0));
    assert_eq!(aug_refs(&item), [Some("Greater Iron Rune"), None]);
}

#[test]
fn apply_augment_sockets_applies_multiple_different_augments() {
    let data = game_data("en");
    let stat1 = make_calc_stat("#% increased Physical Damage", 18.0, ModifierType::Augment);
    let stat2 = make_calc_stat(
        "Bow Attacks fire # additional Arrows",
        1.0,
        ModifierType::Augment,
    );
    let mut item = item_with_augment_stats(
        ItemCategory::Bow,
        sockets(0.0, 2.0, 2.0, 2),
        &[stat1, stat2],
    );
    apply_augment_sockets(&mut item, data).expect("ok");
    let s = item.augment_sockets.as_ref().expect("sockets");
    assert_eq!((s.empty, s.current, s.normal), (0.0, 2.0, 2.0));
    let r = aug_refs(&item);
    assert!(r.contains(&Some("Greater Iron Rune")));
    assert!(r.contains(&Some("Countess Seske's Rune of Archery")));
}

#[test]
fn apply_augment_sockets_joins_multiline_augments() {
    let data = game_data("en");
    let stats = [
        make_calc_stat(
            "Meta Skills gain #% increased Energy",
            40.0,
            ModifierType::Augment,
        ),
        make_calc_stat("#% increased Spirit", -25.0, ModifierType::Augment),
        make_calc_stat(
            "#% increased Mana Regeneration Rate",
            20.0,
            ModifierType::Augment,
        ),
    ];
    let mut item = item_with_augment_stats(ItemCategory::Staff, sockets(0.0, 2.0, 2.0, 2), &stats);
    apply_augment_sockets(&mut item, data).expect("ok");
    let s = item.augment_sockets.as_ref().expect("sockets");
    assert_eq!((s.empty, s.current, s.normal), (0.0, 2.0, 2.0));
    let r = aug_refs(&item);
    assert!(r.contains(&Some("Idol of the Martyr")));
    assert!(r.contains(&Some("Lesser Inspiration Rune")));
}

#[test]
fn apply_augment_sockets_handles_bonded_mods() {
    let data = game_data("en");
    let bonded = make_calc_stat(
        "Bonded: #% to Quality of all Skills",
        5.0,
        ModifierType::Augment,
    );
    let non_bonded = make_calc_stat(
        "Idols socketed in this item gain the benefits of their Bonded modifiers",
        1.0,
        ModifierType::Augment,
    );
    let mut item = item_with_augment_stats(
        ItemCategory::BodyArmour,
        sockets(1.0, 1.0, 2.0, 2),
        &[bonded, non_bonded],
    );
    apply_augment_sockets(&mut item, data).expect("ok");
    let s = item.augment_sockets.as_ref().expect("sockets");
    assert_eq!((s.empty, s.current, s.normal), (1.0, 1.0, 2.0));
    assert_eq!(aug_refs(&item), [Some("Fox Idol"), None]);
}
