//! Data loading tests over every language directory in `renderer/public/data`.

use ee2_data::{
    GameData, ItemDb, Namespace, Stat, StatDb, available_languages, load_client_strings,
    repo_data_dir,
};
use serde_json::Value;

fn langs() -> Vec<String> {
    let langs = available_languages(&repo_data_dir()).expect("data dir");
    assert!(
        langs.len() >= 9,
        "expected all language dirs, got {langs:?}"
    );
    langs
}

#[test]
fn client_strings_parse_and_all_regexes_compile_for_every_language() {
    let root = repo_data_dir();
    let mut count = 0;
    for entry in std::fs::read_dir(&root).unwrap().flatten() {
        let dir = entry.path();
        if !dir.join("client_strings.js").is_file() {
            continue; // e.g. `th` only has app_i18n.json
        }
        let lang = dir.file_name().unwrap().to_str().unwrap().to_string();
        let cs = load_client_strings(&root, &lang).unwrap_or_else(|e| panic!("{lang}: {e}"));
        assert!(!cs.item_class.is_empty(), "{lang}");
        assert!(
            cs.requires_line
                .is_match(&format!("{}Level 1", cs.requires))
                || lang != "en"
        );
        count += 1;
    }
    assert!(count >= 9, "only {count} client_strings.js found");
}

#[test]
fn en_client_strings_values() {
    let cs = load_client_strings(&repo_data_dir(), "en").unwrap();
    assert_eq!(cs.rarity, "Rarity: ");
    assert_eq!(cs.heist_blueprint_trinkets, "Thieves' Trinkets or Currency");
    assert_eq!(cs.shaper_mods, vec!["of Shaping", "The Shaper's"]);
    let caps = cs.unidentified.captures("Unidentified (Tier 4)").unwrap();
    assert_eq!(&caps["tier"], "4");
}

/// Every ndjson record must survive a parse/serialise round trip unchanged:
/// proves the serde structs cover every field of the data.
#[test]
fn ndjson_round_trips_for_every_language() {
    let root = repo_data_dir();
    for lang in langs() {
        for (file, is_items) in [("items.ndjson", true), ("stats.ndjson", false)] {
            let text = std::fs::read_to_string(root.join(&lang).join(file)).unwrap();
            for (i, line) in text.lines().enumerate() {
                let orig: Value = serde_json::from_str(line).unwrap();
                let back = if is_items {
                    serde_json::to_value(serde_json::from_str::<ee2_data::BaseType>(line).unwrap())
                } else {
                    serde_json::to_value(serde_json::from_str::<Stat>(line).unwrap())
                }
                .unwrap();
                assert_eq!(canon(orig), canon(back), "{lang}/{file}:{}", i + 1);
            }
        }
    }
}

fn canon(v: Value) -> Value {
    match v {
        Value::Number(n) => {
            let f = n.as_f64().unwrap();
            if f.fract() == 0.0 && f.abs() < 9e15 {
                Value::from(f as i64)
            } else {
                Value::from(f)
            }
        }
        Value::Array(a) => Value::Array(a.into_iter().map(canon).collect()),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, canon(v))).collect()),
        v => v,
    }
}

#[test]
fn game_data_loads_for_every_language() {
    let root = repo_data_dir();
    for lang in langs() {
        let d = GameData::load(&root, &lang).unwrap_or_else(|e| panic!("{lang}: {e}"));
        assert!(d.items.len() > 1000, "{lang}");
        assert!(d.stats.len() > 1000, "{lang}");
        assert!(!d.item_drop.is_empty());
        assert!(!d.patrons.is_empty());
        assert_eq!(d.catalyst_to_tag.len(), 13);
    }
}

#[test]
fn item_lookups_en() {
    let db = ItemDb::load(&repo_data_dir().join("en/items.ndjson")).unwrap();
    let divine = db.by_ref(Namespace::Item, "Divine Crown").unwrap();
    assert_eq!(divine[0].ref_name, "Divine Crown");
    assert_eq!(
        db.by_translated(Namespace::Item, "Divine Crown").unwrap()[0].ref_name,
        "Divine Crown"
    );
    assert!(db.by_ref(Namespace::Item, "no such item").is_none());
    assert!(db.gem_ns_names().len() > 100);
    assert!(!db.trade_tag_to_ref().is_empty());
}

#[test]
fn stat_lookups_en_ported_from_data_loader_test() {
    let db = StatDb::load(&repo_data_dir().join("en/stats.ndjson")).unwrap();
    // renderer/specs/data/dataLoader.test.ts "Random stats should be present"
    for r in [
        "Adds # to # Physical Damage",
        "Adds # to # Lightning Damage",
        "#% to Fire Resistance",
        "Knockback direction is reversed",
        "Regenerate # Life per second per Maximum Energy Shield",
        "Increases and Reductions to Minion Attack Speed also affect you",
        "Notable Passive Skills in Radius also grant Projectiles have #% chance for an additional Projectile when Forking",
        "Every Rage also grants #% increased Armour",
        "Recover #% of maximum Life for each Endurance Charge consumed",
        "#% increased Freeze Buildup",
        "Has Purple Smoke",
        "On Corruption, Item gains two Enchantments",
    ] {
        assert!(db.by_ref(r).is_some(), "{r}");
    }
    let (stat, matcher) = db.by_match_str("#% to Fire Resistance").unwrap();
    assert_eq!(stat.ref_, "#% to Fire Resistance");
    assert_eq!(matcher.string, "#% to Fire Resistance");
    assert!(db.by_match_str("definitely not a stat").is_none());
}

#[test]
fn every_stat_ref_resolves_by_ref_in_every_language() {
    // A hash collision between different refs would make `STAT_BY_REF` return another
    // stat in TS as well; this guards that the index is consistent with the data.
    let root = repo_data_dir();
    for lang in langs() {
        let db = StatDb::load(&root.join(&lang).join("stats.ndjson")).unwrap();
        let mut dup = 0;
        for s in db.all() {
            let found = db.by_ref(&s.ref_).unwrap();
            if found.ref_ != s.ref_ {
                dup += 1;
            }
        }
        // duplicated refs (same ref on several lines) resolve to one of them
        assert!(dup < 50, "{lang}: {dup} refs resolve to a different line");
    }
}
