//! Port of `renderer/specs/Parser/stat-translation.test.ts`. The TS test mocks `STAT_BY_MATCH_STR`
//! and `TRADE_STAT_BY_MATCH_STR`; here the same is done with a [`StatLookup`] test double that
//! records its calls. `toBe` (identity) checks use `Arc::ptr_eq`.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::Arc;

use ee2_data::{Stat, StatMatcher};
use ee2_parser::modifiers::ModifierType;
use ee2_parser::stat_translations::{StatLookup, StatString, try_parse_translation};
use serde_json::json;

type TradeIds = BTreeMap<String, Vec<String>>;

#[derive(Default)]
struct Mock {
    stat: Option<(Arc<Stat>, StatMatcher)>,
    /// when set, the stat is only returned for strings starting with `#`
    stat_needs_hash: bool,
    trade: Option<TradeIds>,
    trade_needs_hash: bool,
    stat_calls: Cell<usize>,
    trade_calls: Cell<usize>,
}

impl StatLookup for Mock {
    fn stat_by_match_str(&self, match_str: &str) -> Option<(Arc<Stat>, StatMatcher)> {
        self.stat_calls.set(self.stat_calls.get() + 1);
        if self.stat_needs_hash && !match_str.starts_with('#') {
            return None;
        }
        self.stat.clone()
    }

    fn trade_stat_by_match_str(&self, match_str: &str) -> Option<TradeIds> {
        self.trade_calls.set(self.trade_calls.get() + 1);
        if self.trade_needs_hash && !match_str.starts_with('#') {
            return None;
        }
        self.trade.clone()
    }

    fn grants_skill_ref(&self) -> &str {
        "Grants Skill: #"
    }
}

fn phys_damage_stat() -> Arc<Stat> {
    Arc::new(
        serde_json::from_value(json!({
            "ref": "#% increased Physical Damage",
            "better": 1,
            "matchers": [
                { "string": "#% increased Physical Damage" },
                { "string": "#% reduced Physical Damage", "negate": true },
                { "string": "No Physical Damage", "value": -100 },
            ],
            "trade": { "ids": {
                "explicit": ["explicit.stat_1509134228"],
                "fractured": ["fractured.stat_1509134228"],
                "enchant": ["enchant.stat_1509134228"],
                "rune": ["rune.stat_1509134228"],
                "desecrated": ["desecrated.stat_1509134228"],
            } },
            "id": "local_physical_damage_+%",
        }))
        .expect("stat"),
    )
}

fn exact_match_stat() -> Arc<Stat> {
    Arc::new(
        serde_json::from_value(json!({
            "ref": "Players are Cursed with Enfeeble",
            "better": 1,
            "matchers": [{ "string": "Players are Cursed with Enfeeble" }],
            "trade": { "ids": { "explicit": ["explicit.stat_4103440490"] } },
            "id": "map_player_has_level_X_enfeeble",
        }))
        .expect("stat"),
    )
}

fn option_stat() -> Arc<Stat> {
    Arc::new(
        serde_json::from_value(json!({
            "ref": "Upgrades Radius to #",
            "better": 1,
            "matchers": [
                { "string": "Upgrades Radius to Large", "value": 2 },
                { "string": "Upgrades Radius to Medium", "value": 1 },
            ],
            "trade": {
                "ids": {
                    "explicit": ["explicit.stat_3891355829"],
                    "fractured": ["fractured.stat_3891355829"],
                    "desecrated": ["desecrated.stat_3891355829"],
                },
                "option": true,
            },
            "id": "local_jewel_display_radius_change",
        }))
        .expect("stat"),
    )
}

fn trade_ids(stat: &Stat) -> TradeIds {
    stat.trade.ids.clone().expect("ids")
}

fn ss(s: &str) -> StatString {
    StatString {
        string: s.to_string(),
        unscalable: false,
    }
}

#[test]
fn returns_none_if_no_translation_is_found() {
    let m = Mock::default();
    let r = try_parse_translation(
        &ss("180% increased Physical Damage"),
        ModifierType::Explicit,
        None,
        &m,
    )
    .expect("ok");
    assert!(r.is_none());
    assert!(m.stat_calls.get() > 0);
    assert!(m.trade_calls.get() > 0);
}

#[test]
fn does_not_call_trade_stats_if_found_in_normal_stats() {
    let stat = phys_damage_stat();
    let m = Mock {
        stat: Some((stat.clone(), stat.matchers[0].clone())),
        ..Mock::default()
    };
    let r = try_parse_translation(
        &ss("180(170-190)% increased Physical Damage"),
        ModifierType::Explicit,
        None,
        &m,
    )
    .expect("ok");
    assert!(r.is_some());
    assert!(m.stat_calls.get() > 0);
    assert_eq!(m.trade_calls.get(), 0);
}

#[test]
fn gives_simple_parsed_stat_if_match_str_fails_but_trade_stat_works() {
    let stat = phys_damage_stat();
    let m = Mock {
        trade: Some(trade_ids(&stat)),
        ..Mock::default()
    };
    let r = try_parse_translation(
        &ss("180(170-190)% increased Physical Damage"),
        ModifierType::Explicit,
        None,
        &m,
    )
    .expect("ok");
    assert!(r.is_some());
    assert!(m.stat_calls.get() > 0);
    assert!(m.trade_calls.get() > 0);
}

#[test]
fn parses_roll_from_stat_when_by_match_str() {
    let stat = phys_damage_stat();
    let m = Mock {
        stat: Some((stat.clone(), stat.matchers[0].clone())),
        stat_needs_hash: true,
        ..Mock::default()
    };
    let r = try_parse_translation(
        &ss("180(170-190)% increased Physical Damage"),
        ModifierType::Explicit,
        None,
        &m,
    )
    .expect("ok")
    .expect("parsed");
    assert!(Arc::ptr_eq(&r.stat, &stat));
    assert_eq!(r.translation, stat.matchers[0]);
    assert_eq!(r.roll.expect("roll").value, 180.0);
    assert!(m.stat_calls.get() > 0);
}

#[test]
fn parses_roll_from_stat_when_by_trade_stat() {
    let stat = phys_damage_stat();
    let m = Mock {
        trade: Some(trade_ids(&stat)),
        trade_needs_hash: true,
        ..Mock::default()
    };
    let r = try_parse_translation(
        &ss("180(170-190)% increased Physical Damage"),
        ModifierType::Explicit,
        None,
        &m,
    )
    .expect("ok")
    .expect("parsed");
    assert!(!Arc::ptr_eq(&r.stat, &stat));
    assert_eq!(r.translation.string, "#% increased Physical Damage");
    assert_eq!(r.roll.expect("roll").value, 180.0);
    assert!(m.stat_calls.get() > 0);
    assert_eq!(m.trade_calls.get(), 2);
}

#[test]
fn handles_legacy_rolls() {
    let stat = phys_damage_stat();
    let m = Mock {
        stat: Some((stat.clone(), stat.matchers[0].clone())),
        stat_needs_hash: true,
        ..Mock::default()
    };
    let r = try_parse_translation(
        &ss("220(170-190)% increased Physical Damage"),
        ModifierType::Explicit,
        None,
        &m,
    )
    .expect("ok")
    .expect("parsed");
    assert!(Arc::ptr_eq(&r.stat, &stat));
    assert_eq!(r.translation, stat.matchers[0]);
    let roll = r.roll.expect("roll");
    assert_eq!(roll.value, 220.0);
    assert_eq!(roll.legacy, Some(true));
}

#[test]
fn prefers_match_str_on_exact_match() {
    let stat = exact_match_stat();
    let m = Mock {
        stat: Some((stat.clone(), stat.matchers[0].clone())),
        trade: Some(trade_ids(&stat)),
        ..Mock::default()
    };
    let r = try_parse_translation(
        &ss("Players are Cursed with Enfeeble"),
        ModifierType::Explicit,
        None,
        &m,
    )
    .expect("ok")
    .expect("parsed");
    assert!(Arc::ptr_eq(&r.stat, &stat));
    assert_eq!(r.translation, stat.matchers[0]);
    assert!(r.roll.is_none());
    assert!(m.stat_calls.get() > 0);
    assert_eq!(m.trade_calls.get(), 0);
}

#[test]
fn handles_exact_match_with_trade_stat() {
    let stat = exact_match_stat();
    let m = Mock {
        trade: Some(trade_ids(&stat)),
        ..Mock::default()
    };
    let r = try_parse_translation(
        &ss("Players are Cursed with Enfeeble"),
        ModifierType::Explicit,
        None,
        &m,
    )
    .expect("ok")
    .expect("parsed");
    assert!(r.roll.is_none());
    assert!(m.stat_calls.get() > 0);
    assert!(m.trade_calls.get() > 0);
}

#[test]
fn handles_options_in_match_str() {
    let stat = option_stat();
    let m = Mock {
        stat: Some((stat.clone(), stat.matchers[0].clone())),
        trade: Some(trade_ids(&stat)),
        ..Mock::default()
    };
    let r = try_parse_translation(
        &ss("Upgrades Radius to Large"),
        ModifierType::Explicit,
        None,
        &m,
    )
    .expect("ok")
    .expect("parsed");
    assert!(Arc::ptr_eq(&r.stat, &stat));
    assert_eq!(r.translation, stat.matchers[0]);
    assert_eq!(r.roll.expect("roll").value, 2.0);
    assert!(m.stat_calls.get() > 0);
    assert_eq!(m.trade_calls.get(), 0);
}

#[test]
fn handles_options_in_trade_stat() {
    let stat = option_stat();
    let mut ids = TradeIds::new();
    ids.insert("explicit".into(), vec!["explicit.stat_3891355829|2".into()]);
    let m = Mock {
        trade: Some(ids),
        ..Mock::default()
    };
    let r = try_parse_translation(
        &ss("Upgrades Radius to Large"),
        ModifierType::Explicit,
        None,
        &m,
    )
    .expect("ok")
    .expect("parsed");
    assert!(!Arc::ptr_eq(&r.stat, &stat));
    let got = r.stat.trade.ids.as_ref().expect("ids");
    assert_eq!(got.get("explicit").map(Vec::len), Some(1));
    assert!(m.stat_calls.get() > 0);
    assert_eq!(m.trade_calls.get(), 1);
}
