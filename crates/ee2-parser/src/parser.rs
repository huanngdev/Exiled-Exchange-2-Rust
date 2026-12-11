// Port of renderer/src/parser/Parser.ts
//! `parse_clipboard` and the section parsers. Function names follow the TS
//! names in snake_case and the order of [`PARSERS`] is the order of the TS
//! `parsers` array.

use std::collections::HashSet;
use std::sync::LazyLock;

use ee2_data::category::{armour, is_gem};
use ee2_data::{BaseType, GameData, ItemCategory, Namespace};
use regex::Regex;

use crate::advanced_mod_desc::{
    ADDED_AUGMENT_LINE, AUGMENT_LINE, ENCHANT_LINE, IMPLICIT_LINE, ModifierInfo, ParsedModifier,
    SCOURGE_LINE, group_lines_by_mod, is_mod_info_line, parse_mod_info_line, parse_mod_type,
};
use crate::augment::use_augment;
use crate::augment_builder::{build_editor_items, get_saved_augments};
use crate::calc_q20::{calc_prop_percentile, quality_stats};
use crate::error::ParseError;
use crate::js;
use crate::magic_name::magic_basetype;
use crate::modifiers::{ModifierType, StatCalculated, sum_stats_by_mod_type};
use crate::parsed_item::{
    AugmentSockets, EditorItem, GemSockets, Heist, IncursionRoom, ItemInfluence, ItemRarity,
    ParsedItem, Requires, StackSize, Trials, UnknownModifier, item_is_modifiable,
};
use crate::stat_translations::{
    ParsedStat, StatString, get_roll_or_minmax_avg, lines_to_stat_strings, try_parse_translation,
};
use crate::trade_lookup::{TradeItemQuery, trade_item_by_ref};
use crate::utils::{avg, combinations};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionParseResult {
    SectionParsed,
    SectionSkipped,
    ParserSkipped,
}
use SectionParseResult::{ParserSkipped, SectionParsed, SectionSkipped};

type Res = Result<SectionParseResult, ParseError>;

struct LanguageDetector {
    lang: &'static str,
    display_lang: &'static str,
    #[allow(dead_code)]
    item_class_line: &'static str,
    rarity_line: &'static str,
}

const fn ld(
    lang: &'static str,
    display_lang: &'static str,
    item_class_line: &'static str,
    rarity_line: &'static str,
) -> LanguageDetector {
    LanguageDetector {
        lang,
        display_lang,
        item_class_line,
        rarity_line,
    }
}

const LANGUAGE_DETECTOR: [LanguageDetector; 11] = [
    ld("en", "English", "Item Class: ", "Rarity: "),
    ld("ru", "Русский", "Класс предмета: ", "Редкость: "),
    ld("fr", "Français", "Classe d'objet: ", "Rareté: "),
    ld("de", "Deutsch", "Gegenstandsklasse: ", "Seltenheit: "),
    ld("pt", "Português (Brasil)", "Classe do Item: ", "Raridade: "),
    ld("es", "Español", "Clase de objeto: ", "Rareza: "),
    ld("th", "ไทย", "ชนิดไอเทม: ", "Rarity: "),
    ld("ko", "한국어", "아이템 종류: ", "아이템 희귀도: "),
    ld("cmn-Hant", "正體中文", "物品種類: ", "稀有度: "),
    ld("cmn-Hans", "普通话", "物品类别: ", "Rarity: "),
    ld("ja", "日本語", "アイテムクラス: ", "レアリティ: "),
];

type ParserFn = fn(&[String], &mut ParsedItem, &GameData) -> Res;
type VirtualParserFn = fn(&mut ParsedItem, &GameData) -> Result<(), ParseError>;

enum Parser {
    Section(ParserFn),
    Virtual(VirtualParserFn),
}
use Parser::{Section, Virtual};

/// The TS `parsers` array, in order.
const PARSERS: &[Parser] = &[
    Section(parse_unidentified),
    Virtual(parse_superior),
    Virtual(parse_exceptional),
    Virtual(parse_runeforged),
    Section(parse_synthesised),
    Section(parse_category_by_help_text),
    Virtual(normalize_name),
    Virtual(find_in_database),
    // -----------
    Section(parse_item_level),
    Section(parse_requirements),
    Section(parse_talisman_tier),
    Section(parse_gem),
    Section(parse_armour),
    Section(parse_weapon),
    Section(parse_caster),
    Section(parse_flask),
    Section(parse_jewelery),
    Section(parse_charm_slots),
    Section(parse_spirit),
    Section(parse_price_note),
    Section(parse_timelost_radius),
    Section(parse_stack_size),
    Section(parse_corrupted),
    Section(parse_foil),
    Section(parse_influence),
    Section(parse_map),
    Section(parse_waystone),
    Section(parse_sockets),
    Section(parse_augment_sockets),
    Section(parse_heist_blueprint),
    Section(parse_trials),
    Section(parse_area_level),
    Section(parse_atzoatl_rooms),
    Section(parse_mirrored_tablet),
    Section(parse_filled_coffin),
    Section(parse_mirrored),
    Section(parse_sanctified),
    Section(parse_sentinel_charge),
    Section(parse_logbook_area),
    Section(parse_logbook_area),
    Section(parse_logbook_area),
    Section(parse_modifiers), // enchant
    Section(parse_modifiers), // augment
    Section(parse_modifiers), // implicit
    Section(parse_modifiers), // grant skill
    Section(parse_modifiers), // explicit
    Virtual(transform_to_legacy_modifiers),
    Virtual(parse_fractured),
    Virtual(parse_blighted_map),
    Virtual(apply_augment_sockets),
    Virtual(apply_elemental_added),
    Virtual(pick_correct_variant),
    Virtual(calc_base_percentile),
];

/// `parseClipboard`
pub fn parse_clipboard(clipboard: &str, data: &GameData) -> Result<ParsedItem, ParseError> {
    let cs = &data.client_strings;
    let mut sections = item_text_to_sections(clipboard);

    // `sections[0][2]` on an empty list is a TypeError in TS
    if sections.is_empty() {
        return Err(ParseError::ParseError);
    }
    if sections[0].get(2).map(String::as_str) == Some(cs.cannot_use_item.as_str()) {
        sections[0].pop(); // remove CANNOT_USE_ITEM line
        if sections.len() < 2 {
            return Err(ParseError::ParseError);
        }
        let first = sections.remove(0); // remove first section where CANNOT_USE_ITEM line was
        // prepend item class & rarity into second section
        let second = &mut sections[0];
        second.splice(0..0, first);
    }
    let mut parsed = parse_name_plate(&mut sections[0], data)?;

    sections.remove(0);
    parsed.raw_text = clipboard.to_string();

    // each section can be parsed at most by one parser
    // and each parser can only be used to parse one section
    for parser in PARSERS {
        match parser {
            Virtual(f) => f(&mut parsed, data)?,
            Section(f) => {
                for i in 0..sections.len() {
                    match f(&sections[i], &mut parsed, data)? {
                        SectionParsed => {
                            sections.remove(i);
                            break;
                        }
                        ParserSkipped => break,
                        SectionSkipped => {}
                    }
                }
            }
        }
    }
    Ok(parsed)
}

/// `itemTextToSections`
pub fn item_text_to_sections(text: &str) -> Vec<Vec<String>> {
    // text.split(/\r?\n/)
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect();
    if lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }

    let mut sections: Vec<Vec<String>> = vec![Vec::new()];
    for line in lines {
        if line != "--------" {
            sections.last_mut().expect("non-empty").push(line);
        } else {
            sections.push(Vec::new());
        }
    }
    sections.into_iter().filter(|s| !s.is_empty()).collect()
}

fn first_line(section: &[String]) -> &str {
    section.first().map_or("", String::as_str)
}

/// Regex with `.` matching like JS (no line terminators), see `ee2_data::js_regex`.
fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("static regex")
}

pub fn normalize_name(item: &mut ParsedItem, data: &GameData) -> Result<(), ParseError> {
    let cs = &data.client_strings;
    let csr = &data.client_strings_ref;
    if item.rarity == Some(ItemRarity::Magic)
        && let Some(base_type) = magic_basetype(&item.name, data)?
    {
        item.name = base_type;
    }

    if item.rarity == Some(ItemRarity::Normal) || item.rarity == Some(ItemRarity::Rare) {
        let try_regexes = |text: &str| -> Option<String> {
            for r in [
                &csr.map_blighted,
                &csr.map_blight_ravaged,
                &cs.map_blighted,
                &cs.map_blight_ravaged,
            ] {
                if let Some(c) = r.captures(text) {
                    return Some(c.get(1).map_or(String::new(), |m| m.as_str().to_string()));
                }
            }
            None
        };
        if truthy_opt(&item.base_type) {
            let bt = item.base_type.clone().unwrap_or_default();
            if let Some(n) = try_regexes(&bt) {
                item.base_type = Some(n);
            }
        } else if let Some(n) = try_regexes(&item.name) {
            item.name = n;
        }
    }

    if item.category == Some(ItemCategory::MetamorphSample) {
        if cs.metamorph_brain.is_match(&item.name) {
            item.name = "Metamorph Brain".into();
        } else if cs.metamorph_eye.is_match(&item.name) {
            item.name = "Metamorph Eye".into();
        } else if cs.metamorph_lung.is_match(&item.name) {
            item.name = "Metamorph Lung".into();
        } else if cs.metamorph_heart.is_match(&item.name) {
            item.name = "Metamorph Heart".into();
        } else if cs.metamorph_liver.is_match(&item.name) {
            item.name = "Metamorph Liver".into();
        }
    }
    Ok(())
}

/// JS truthiness of an optional string (`undefined` and `""` are falsy).
fn truthy_opt(s: &Option<String>) -> bool {
    s.as_deref().is_some_and(|s| !s.is_empty())
}

pub fn find_in_database(item: &mut ParsedItem, data: &GameData) -> Result<(), ParseError> {
    let target = |by_ref: bool| -> Option<&[BaseType]> {
        let (ns, name): (Namespace, &str) = if item.category == Some(ItemCategory::DivinationCard) {
            (Namespace::DivinationCard, &item.name)
        } else if item.category == Some(ItemCategory::CapturedBeast) {
            (
                Namespace::CapturedBeast,
                item.base_type.as_deref().unwrap_or(&item.name),
            )
        } else if item.category.as_ref().is_some_and(is_gem) {
            (Namespace::Gem, &item.name)
        } else if item.category == Some(ItemCategory::MetamorphSample) {
            (Namespace::Item, &item.name)
        } else if item.category == Some(ItemCategory::Voidstone) {
            (Namespace::Item, "Charged Compass")
        } else if item.rarity == Some(ItemRarity::Unique) && !item.is_unidentified {
            (Namespace::Unique, &item.name)
        } else {
            (
                Namespace::Item,
                item.base_type.as_deref().unwrap_or(&item.name),
            )
        };
        if by_ref {
            data.item_by_ref(ns, name)
        } else {
            data.item_by_translated(ns, name)
        }
    };

    let mut info: Vec<BaseType> = target(true).map(<[BaseType]>::to_vec).unwrap_or_default();
    if info.is_empty() {
        // BUG[UPSTREAM]: https://www.pathofexile.com/forum/view-thread/3913283
        info = target(false).map(<[BaseType]>::to_vec).unwrap_or_default();
    }
    if info.is_empty() {
        // First attempt to find item in trade items data
        info = trade_item_by_ref(
            data,
            TradeItemQuery {
                name: Some(&item.name),
                category: item.category.as_ref(),
                rarity: item.rarity,
                base_type: item.base_type.as_deref(),
            },
            false,
        )
        .unwrap_or_default();
        if info.is_empty() {
            return Err(ParseError::Unknown);
        }
    }

    if info[0].unique.is_some() {
        // `info.unique!.base`
        let unique_base = |i: &BaseType| {
            i.unique
                .as_ref()
                .map(|u| u.base.clone())
                .ok_or(ParseError::ParseError)
        };
        let mut unique_info = Vec::new();
        for i in &info {
            if Some(unique_base(i)?.as_str()) == item.base_type.as_deref() {
                unique_info.push(i.clone());
            }
        }
        if !unique_info.is_empty() {
            info = unique_info;
        } else if truthy_opt(&item.base_type) {
            let base_info = data.item_by_translated(
                Namespace::Item,
                item.base_type.as_deref().unwrap_or_default(),
            );
            if let Some(base_info) = base_info.filter(|b| !b.is_empty()) {
                let mut filtered = Vec::new();
                for i in &info {
                    if unique_base(i)? == base_info[0].ref_name {
                        filtered.push(i.clone());
                    }
                }
                info = filtered;
            }
        }
    }
    // `item.info = info[0]` is undefined for an empty list and the next parser throws
    let Some(first) = info.first().cloned() else {
        return Err(ParseError::ParseError);
    };
    item.info_variants = info;
    // choose 1st variant, correct one will be picked at the end of parsing
    item.info = first;
    // same for every variant
    if item.category.is_none()
        || item.info.craftable.as_ref().map(|c| &c.category) == Some(&ItemCategory::Wombgift)
    {
        if let Some(c) = &item.info.craftable {
            item.category = Some(c.category.clone());
        } else if let Some(u) = &item.info.unique {
            let base = data
                .item_by_ref(Namespace::Item, &u.base)
                .and_then(<[BaseType]>::first)
                .ok_or(ParseError::ParseError)?;
            item.category = Some(
                base.craftable
                    .as_ref()
                    .ok_or(ParseError::ParseError)?
                    .category
                    .clone(),
            );
        }
    }
    Ok(())
}

pub fn parse_map(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    let cs = &data.client_strings;
    if let Some(rest) = first_line(section).strip_prefix(cs.map_tier.as_str()) {
        item.map_tier = Some(js::number(rest));
        return Ok(SectionParsed);
    }
    Ok(SectionSkipped)
}

pub fn parse_waystone(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    let cs = &data.client_strings;

    let tier = item
        .info
        .map
        .as_ref()
        .and_then(|m| m.tier)
        .filter(|t| js::truthy(*t));
    if first_line(section).starts_with(cs.waystone_revives.as_str()) && tier.is_some() {
        // we are a map now
        item.map_tier = tier;

        for line in section {
            let fields: [(&String, &mut Option<f64>); 7] = [
                (&cs.waystone_revives, &mut item.map_revives),
                (&cs.waystone_pack_size, &mut item.map_pack_size),
                (&cs.waystone_magic_monsters, &mut item.map_magic_monsters),
                (&cs.waystone_rare_monsters, &mut item.map_rare_monsters),
                (&cs.waystone_drop_chance, &mut item.map_drop_chance),
                (&cs.waystone_rarity, &mut item.map_item_rarity),
                (&cs.waystone_monster_rarity, &mut item.map_monster_rarity),
            ];
            let mut handled = false;
            for (prefix, slot) in fields {
                if let Some(rest) = line.strip_prefix(prefix.as_str()) {
                    *slot = Some(js::parse_int(rest));
                    handled = true;
                    break;
                }
            }
            if handled {
                continue;
            }
            if let Some(rest) = line.strip_prefix(cs.waystone_effectiveness.as_str()) {
                item.map_effectiveness = Some(js::parse_int(rest));
            }
        }

        return Ok(SectionParsed);
    }
    Ok(SectionSkipped)
}

pub fn parse_blighted_map(item: &mut ParsedItem, data: &GameData) -> Result<(), ParseError> {
    if item.category != Some(ItemCategory::Map) {
        return Ok(());
    }

    let calc = item.stats_by_type.iter().find(|calc| {
        calc.type_ == ModifierType::Implicit
            && calc
                .stat
                .ref_
                .starts_with("Area is infested with Fungal Growths")
    });
    if let Some(calc) = calc {
        // `calc.sources[0].contributes!.value`
        let value = calc
            .sources
            .first()
            .and_then(|s| s.contributes)
            .ok_or(ParseError::ParseError)?
            .value;
        let (blighted, map_name) = if value == 9.0 {
            ("Blight-ravaged", "Blight-ravaged Map")
        } else {
            ("Blighted", "Blighted Map")
        };
        item.map_blighted = Some(blighted);
        let icon = data
            .item_by_ref(Namespace::Item, map_name)
            .and_then(<[BaseType]>::first)
            .ok_or(ParseError::ParseError)?
            .icon
            .clone();
        // `item.info` is the same object as `infoVariants[0]` in TS at this point
        item.info.icon = icon.clone();
        if let Some(v) = item.info_variants.first_mut() {
            v.icon = icon;
        }
    }
    Ok(())
}

pub fn parse_fractured(item: &mut ParsedItem, _data: &GameData) -> Result<(), ParseError> {
    if item
        .new_mods
        .iter()
        .any(|m| m.info.type_ == ModifierType::Fractured)
    {
        item.is_fractured = Some(true);
    }
    Ok(())
}

pub fn pick_correct_variant(item: &mut ParsedItem, _data: &GameData) -> Result<(), ParseError> {
    if item.info.disc.is_none() {
        return Ok(());
    }

    let mut chosen: Option<BaseType> = None;
    for variant in &item.info_variants {
        let cond = variant.disc.as_ref().ok_or(ParseError::ParseError)?; // `variant.disc!`

        let truthy = |v: Option<f64>| v.is_some_and(js::truthy);
        if cond.prop_ar == Some(true) && !truthy(item.armour_ar) {
            continue;
        }
        if cond.prop_ev == Some(true) && !truthy(item.armour_ev) {
            continue;
        }
        if cond.prop_es == Some(true) && !truthy(item.armour_es) {
            continue;
        }

        let tier = item.map_tier;
        match cond.map_tier.as_deref() {
            Some("W") if !tier.is_some_and(|t| t <= 5.0) => continue,
            Some("Y") if !tier.is_some_and(|t| (6.0..=10.0).contains(&t)) => continue,
            Some("R") if !tier.is_some_and(|t| t >= 11.0) => continue,
            _ => {}
        }

        if let Some(h) = &cond.has_implicit
            && !item
                .stats_by_type
                .iter()
                .any(|calc| calc.type_ == ModifierType::Implicit && calc.stat.ref_ == h.ref_)
        {
            continue;
        }

        if let Some(h) = &cond.has_explicit
            && !item
                .stats_by_type
                .iter()
                .any(|calc| calc.type_ == ModifierType::Explicit && calc.stat.ref_ == h.ref_)
        {
            continue;
        }

        if let Some(t) = cond.section_text.as_deref().filter(|t| !t.is_empty())
            && !item.raw_text.contains(t)
        {
            continue;
        }

        chosen = Some(variant.clone());
    }
    if let Some(v) = chosen {
        item.info = v;
    }

    // it may happen that we don't find correct variant
    // i.e. corrupted implicit on Two-Stone Ring
    Ok(())
}

static MARKUP_SET: LazyLock<Regex> = LazyLock::new(|| re(r"<<set:[^\n\r\x{2028}\x{2029}]+?>>"));
static MARKUP_IF: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"<(if:[^\n\r\x{2028}\x{2029}]+?|elif:[^\n\r\x{2028}\x{2029}]+?|else)>\{([^\n\r\x{2028}\x{2029}]+?)\}",
    )
});

/// `markupConditionParser`
pub fn markup_condition_parser(text: &str) -> String {
    // ignores state set by <<set:__>>
    // always evaluates first condition to true <if:__>{...}
    // full markup: https://gist.github.com/SnosMe/151549b532df8ea08025a76ae2920ca4
    let text = MARKUP_SET.replace_all(text, "");
    MARKUP_IF
        .replace_all(&text, |caps: &regex::Captures<'_>| {
            if caps[1].starts_with("if:") {
                caps[2].to_string()
            } else {
                String::new()
            }
        })
        .into_owned()
}

/// `shift()` of a JS array
fn shift(v: &mut Vec<String>) -> Option<String> {
    if v.is_empty() {
        None
    } else {
        Some(v.remove(0))
    }
}

/// `parseNamePlate`
pub fn parse_name_plate(
    section: &mut Vec<String>,
    data: &GameData,
) -> Result<ParsedItem, ParseError> {
    let cs = &data.client_strings;
    let mut line = shift(section);

    let mut missing_item_class = false;

    if !line
        .as_deref()
        .is_some_and(|l| l.starts_with(cs.item_class.as_str()))
    {
        // HACK: Meta skill gems
        if let Some(l) = line.clone().filter(|l| !l.is_empty()) {
            section.insert(0, l);
        }
        if line.as_deref().is_some_and(|l| !l.is_empty())
            && is_item_missing_item_class(section, data)
        {
            missing_item_class = true;
        } else {
            // figure out if this was an issue with wrong language, or a bug
            let second = section.get(1).ok_or(ParseError::ParseError)?; // section[1].startsWith
            let lang_found = LANGUAGE_DETECTOR
                .iter()
                .find(|d| second.starts_with(d.rarity_line));
            if let Some(found) = lang_found {
                let expected = LANGUAGE_DETECTOR
                    .iter()
                    .find(|d| d.lang == data.settings.language)
                    .ok_or(ParseError::ParseError)?;
                return Err(ParseError::WrongLanguage {
                    found: found.display_lang.to_string(),
                    expected: expected.display_lang.to_string(),
                });
            }

            return Err(ParseError::ParseError);
        }
    }

    line = shift(section);
    let mut rarity_text: Option<String> = None;
    if let Some(rest) = line
        .as_deref()
        .and_then(|l| l.strip_prefix(cs.rarity.as_str()))
    {
        rarity_text = Some(rest.to_string());
        line = shift(section);
    }

    let Some(name_line) = line else {
        return Err(ParseError::ParseError);
    };
    let name = markup_condition_parser(&name_line);

    let line = shift(section);
    let base_type = line.map(|l| markup_condition_parser(&l));

    let mut item = ParsedItem {
        name,
        base_type,
        ..Default::default()
    };

    if let Some(r) = rarity_text.as_deref() {
        if r == cs.rarity_currency {
            item.category = Some(ItemCategory::Currency);
        } else if r == cs.rarity_divcard {
            item.category = Some(ItemCategory::DivinationCard);
        } else if r == cs.rarity_gem {
            item.category = Some(ItemCategory::Gem);
        } else if r == cs.rarity_normal || r == cs.rarity_quest {
            item.rarity = Some(ItemRarity::Normal);
        } else if r == cs.rarity_magic {
            item.rarity = Some(ItemRarity::Magic);
        } else if r == cs.rarity_rare {
            item.rarity = Some(ItemRarity::Rare);
        } else if r == cs.rarity_unique {
            item.rarity = Some(ItemRarity::Unique);
        }
    }

    if missing_item_class {
        item.category = Some(ItemCategory::Gem);
    }

    Ok(item)
}

pub fn parse_influence(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    let cs = &data.client_strings;
    if section.len() <= 2 {
        let count_before = item.influences.len();

        for line in section {
            let l = line.as_str();
            if l == cs.influence_crusader {
                item.influences.push(ItemInfluence::Crusader);
            } else if l == cs.influence_elder {
                item.influences.push(ItemInfluence::Elder);
            } else if l == cs.influence_shaper {
                item.influences.push(ItemInfluence::Shaper);
            } else if l == cs.influence_hunter {
                item.influences.push(ItemInfluence::Hunter);
            } else if l == cs.influence_redeemer {
                item.influences.push(ItemInfluence::Redeemer);
            } else if l == cs.influence_warlord {
                item.influences.push(ItemInfluence::Warlord);
            }
        }

        if count_before < item.influences.len() {
            return Ok(SectionParsed);
        }
    }
    Ok(SectionSkipped)
}

// #region Small Sections
pub fn parse_corrupted(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    let cs = &data.client_strings;
    let first = first_line(section);
    let trimmed = ee2_data::js_trim(first);
    if trimmed == cs.corrupted || trimmed == cs.double_corrupted {
        item.is_corrupted = true;
        return Ok(SectionParsed);
    } else if first == cs.unmodifiable {
        item.is_corrupted = true;
        item.is_unmodifiable = Some(true);
        return Ok(SectionParsed);
    }
    Ok(SectionSkipped)
}

pub fn parse_foil(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    if item.rarity != Some(ItemRarity::Unique) {
        return Ok(ParserSkipped);
    }
    if first_line(section) == data.client_strings.foil_unique {
        item.is_foil = Some(true);
        return Ok(SectionParsed);
    }
    Ok(SectionSkipped)
}

pub fn parse_unidentified(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    if let Some(caps) = data
        .client_strings
        .unidentified
        .captures(first_line(section))
    {
        item.is_unidentified = true;
        if let Some(tier) = caps.name("tier").filter(|t| !t.as_str().is_empty()) {
            item.unidentified_tier = Some(js::number(tier.as_str()));
        }
        return Ok(SectionParsed);
    }
    Ok(SectionSkipped)
}

pub fn parse_item_level(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    let cs = &data.client_strings;
    let mut prefix = &cs.item_level;
    if item.info.ref_name == "Filled Coffin" {
        prefix = &cs.corpse_level;
    }

    for line in section {
        if let Some(rest) = line.strip_prefix(prefix.as_str()) {
            item.item_level = Some(js::number(rest));
            return Ok(SectionParsed);
        }
    }
    Ok(SectionSkipped)
}

pub fn parse_requirements(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    let cs = &data.client_strings;
    let first = first_line(section);
    if !first.starts_with(cs.requires.as_str()) {
        return Ok(SectionSkipped);
    }

    if item.category.as_ref().is_some_and(is_gem) {
        return Ok(SectionSkipped);
    }

    // TODO (TS): remove once validated in other langs
    let caps = cs
        .requires_line
        .captures(first)
        .ok_or(ParseError::ParseError)?;
    let g = |name: &str| js::parse_int(caps.name(name).map_or("0", |m| m.as_str()));
    item.requires = Some(Requires {
        level: g("level"),
        str: g("str"),
        dex: g("dex"),
        int: g("int"),
    });

    Ok(SectionParsed)
}

pub fn parse_talisman_tier(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    if let Some(rest) = first_line(section).strip_prefix(data.client_strings.talisman_tier.as_str())
    {
        item.talisman_tier = Some(js::number(rest));
        return Ok(SectionParsed);
    }
    Ok(SectionSkipped)
}

pub fn parse_gem(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    let cs = &data.client_strings;
    if item.category != Some(ItemCategory::Gem)
        && item.category != Some(ItemCategory::MetaGem)
        && item.category != Some(ItemCategory::UncutGem)
    {
        return Ok(ParserSkipped);
    }

    let gem_level_line_number = if item.category == Some(ItemCategory::Gem)
        || item.category == Some(ItemCategory::MetaGem)
    {
        1
    } else {
        0
    };

    if let Some(rest) = section
        .get(gem_level_line_number)
        .and_then(|l| l.strip_prefix(cs.gem_level.as_str()))
    {
        // "Level: 20 (Max)"
        item.gem_level = Some(js::parse_int(rest));

        parse_quality_nested(section, item, data);

        return Ok(SectionParsed);
    }
    Ok(SectionSkipped)
}
// #endregion

pub fn parse_stack_size(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    let cs = &data.client_strings;
    if item.rarity != Some(ItemRarity::Normal)
        && item.category != Some(ItemCategory::Currency)
        && item.category != Some(ItemCategory::DivinationCard)
        && item.category != Some(ItemCategory::MapFragment)
    {
        return Ok(ParserSkipped);
    }
    if let Some(rest) = first_line(section).strip_prefix(cs.stack_size.as_str()) {
        // Portal Scroll "Stack Size: 2[localized separator]448/40"
        let cleaned: String = rest
            .chars()
            .filter(|c| c.is_ascii_digit() || *c == '/')
            .collect();
        let mut parts = cleaned.split('/').map(js::number);
        let value = parts.next().unwrap_or(0.0);
        let max = parts.next();
        if item.info.ref_name != "Idol of Estazunti" {
            item.stack_size = Some(StackSize { value, max });
        }

        return Ok(SectionParsed);
    }
    Ok(SectionSkipped)
}

pub fn parse_augment_sockets(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    let cs = &data.client_strings;
    let category_max = get_max_sockets(item);

    if category_max == 0 {
        return Ok(ParserSkipped);
    }
    let category_max_f = f64::from(category_max);

    if let Some(rest) = first_line(section).strip_prefix(cs.sockets.as_str()) {
        let sockets = rest.trim_end_matches(ee2_data::is_js_space);
        let current = (sockets.matches('S').count()) as f64;
        let n = if !item_is_modifiable(item) {
            current as usize
        } else if category_max_f > current {
            category_max as usize
        } else {
            current as usize
        };
        item.augment_sockets = Some(AugmentSockets {
            empty: 0.0,
            current,
            normal: category_max_f,
            augments: vec![None; n],
        });

        return Ok(SectionParsed);
    }
    // don't have any....possibly "yet"....
    if item_is_modifiable(item) {
        item.augment_sockets = Some(AugmentSockets {
            empty: category_max_f,
            current: 0.0,
            normal: category_max_f,
            augments: vec![None; category_max as usize],
        });
    }
    Ok(SectionSkipped)
}

pub fn parse_sockets(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    let cs = &data.client_strings;
    if item.category.as_ref().is_some_and(is_gem)
        && let Some(rest) = first_line(section).strip_prefix(cs.sockets.as_str())
    {
        let sockets = rest.trim_end_matches(ee2_data::is_js_space);
        // sockets.replace(/[^ -]/g, "#")
        let sockets: String = sockets
            .encode_utf16()
            .map(|u| {
                if u == u16::from(b' ') || u == u16::from(b'-') {
                    u as u8 as char
                } else {
                    '#'
                }
            })
            .collect();

        let mut gem_sockets = GemSockets {
            number: sockets.matches('#').count() as f64,
            white: sockets.matches('W').count() as f64,
            linked: None,
        };

        if sockets == "#-#-#-#-#-#" {
            gem_sockets.linked = Some(6.0);
        } else if sockets == "# #-#-#-#-#" || sockets == "#-#-#-#-# #" || sockets == "#-#-#-#-#" {
            gem_sockets.linked = Some(5.0);
        }
        item.gem_sockets = Some(gem_sockets);
        return Ok(SectionParsed);
    }
    Ok(SectionSkipped)
}

pub fn parse_quality_nested(section: &[String], item: &mut ParsedItem, data: &GameData) {
    let cs = &data.client_strings;
    for line in section {
        if let Some(rest) = line.strip_prefix(cs.quality.as_str()) {
            // "Quality: +20% (augmented)"
            item.quality = Some(js::parse_int(rest));

            if matches!(
                item.category,
                Some(ItemCategory::Ring | ItemCategory::Amulet | ItemCategory::Jewel)
            ) {
                let catalysts = if item.category == Some(ItemCategory::Jewel) {
                    &data.catalyst_types.refined
                } else {
                    &data.catalyst_types.normal
                };
                for catalyst in catalysts {
                    // `catalyst.tags[1]` / `CATALYST_TO_TAG[...]` are undefined -> TypeError in TS
                    // for malformed data; the data always has the tag.
                    let Some(tag_key) = catalyst.tags.get(1) else {
                        continue;
                    };
                    let Some(tags) = data.catalyst_to_tag.get(tag_key) else {
                        continue;
                    };
                    for tag in tags {
                        if line.contains(tag.as_str()) {
                            item.quality_type = Some(tag_key.clone());
                            return;
                        }
                    }
                }
            }
            return;
        }
    }
}

/// `line.slice(prefix.length).split(HYPHEN).map(parseInt(digits only))` -> avg of the range
fn damage_range(rest: &str, hyphen: &str) -> f64 {
    let nums: Vec<f64> = rest
        .split(hyphen)
        .map(|s| {
            let digits: String = s.chars().filter(char::is_ascii_digit).collect();
            js::parse_int(&digits)
        })
        .collect();
    get_roll_or_minmax_avg(&nums)
}

/// `.split(", ").map(range).reduce((sum, x) => sum + x, 0)`
fn damage_sum(rest: &str, hyphen: &str) -> f64 {
    rest.split(", ")
        .map(|e| damage_range(e, hyphen))
        .fold(0.0, |s, x| s + x)
}

pub fn parse_armour(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    let cs = &data.client_strings;
    let mut is_parsed = SectionSkipped;

    for line in section {
        if let Some(rest) = line.strip_prefix(cs.armour.as_str()) {
            item.armour_ar = Some(js::parse_int(rest));
            is_parsed = SectionParsed;
            continue;
        }
        if let Some(rest) = line.strip_prefix(cs.evasion.as_str()) {
            item.armour_ev = Some(js::parse_int(rest));
            is_parsed = SectionParsed;
            continue;
        }
        if let Some(rest) = line.strip_prefix(cs.energy_shield.as_str()) {
            item.armour_es = Some(js::parse_int(rest));
            is_parsed = SectionParsed;
            continue;
        }
        if let Some(rest) = line.strip_prefix(cs.block_chance.as_str()) {
            item.armour_block = Some(js::parse_int(rest));
            is_parsed = SectionParsed;
            continue;
        }

        if let Some(rest) = line.strip_prefix(cs.runic_ward.as_str()) {
            item.armour_rw = Some(js::parse_int(rest));
            is_parsed = SectionParsed;
            continue;
        }
    }

    if is_parsed == SectionParsed {
        parse_quality_nested(section, item, data);
    }
    if item.rarity == Some(ItemRarity::Unique) {
        // undo everything
        item.armour_ar = None;
        item.armour_ev = None;
        item.armour_es = None;
        item.armour_rw = None; // ? maybe not ?
        item.armour_block = None;
    }

    Ok(is_parsed)
}

fn add_elemental(item: &mut ParsedItem, value: f64) {
    if item.weapon_elemental.is_some_and(js::truthy) {
        item.weapon_elemental = Some(value + item.weapon_elemental.unwrap_or(0.0));
    } else {
        item.weapon_elemental = Some(value);
    }
}

pub fn parse_weapon(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    let cs = &data.client_strings;
    let mut is_parsed = SectionSkipped;

    for line in section {
        if let Some(rest) = line.strip_prefix(cs.crit_chance.as_str()) {
            // No regex since it can have decimals
            item.weapon_crit = Some(js::parse_float(rest));
            is_parsed = SectionParsed;
            continue;
        }
        if let Some(rest) = line.strip_prefix(cs.attack_speed.as_str()) {
            // No regex since it can have decimals
            item.weapon_as = Some(js::parse_float(rest));
            is_parsed = SectionParsed;
            continue;
        }
        if let Some(rest) = line.strip_prefix(cs.physical_damage.as_str()) {
            item.weapon_physical = Some(damage_range(rest, &cs.hyphen));
            is_parsed = SectionParsed;
            continue;
        }
        if let Some(rest) = line.strip_prefix(cs.elemental_damage.as_str()) {
            item.weapon_elemental = Some(damage_sum(rest, &cs.hyphen));

            is_parsed = SectionParsed;
            continue;
        }
        if let Some(rest) = line.strip_prefix(cs.fire_damage.as_str()) {
            let d = damage_sum(rest, &cs.hyphen);
            add_elemental(item, d);
            is_parsed = SectionParsed;
            continue;
        }
        if let Some(rest) = line.strip_prefix(cs.cold_damage.as_str()) {
            let d = damage_sum(rest, &cs.hyphen);
            add_elemental(item, d);
            is_parsed = SectionParsed;
            continue;
        }
        if let Some(rest) = line.strip_prefix(cs.lightning_damage.as_str()) {
            let d = damage_sum(rest, &cs.hyphen);
            add_elemental(item, d);
            is_parsed = SectionParsed;
            continue;
        }
        if let Some(rest) = line.strip_prefix(cs.reload_speed.as_str()) {
            // No regex since it can have decimals
            item.weapon_reload = Some(js::parse_float(rest));
            is_parsed = SectionParsed;
            continue;
        }
        if let Some(rest) = line.strip_prefix(cs.base_spirit.as_str()) {
            item.weapon_spirit = Some(js::parse_int(rest));
            is_parsed = SectionParsed;
            continue;
        }
    }

    if is_parsed == SectionParsed {
        parse_quality_nested(section, item, data);
    }

    if item.rarity == Some(ItemRarity::Unique) {
        // undo everything
        item.weapon_elemental = None;
        item.weapon_as = None;
        item.weapon_physical = None;
        item.weapon_cold = None;
        item.weapon_lightning = None;
        item.weapon_fire = None;
        item.weapon_crit = None;
        item.weapon_reload = None;
        item.weapon_spirit = None;
    }

    Ok(is_parsed)
}

pub fn parse_caster(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    if !matches!(
        item.category,
        Some(ItemCategory::Wand | ItemCategory::Sceptre | ItemCategory::Staff)
    ) {
        return Ok(ParserSkipped);
    }

    if section.len() == 1 && section[0].starts_with(data.client_strings.quality.as_str()) {
        parse_quality_nested(section, item, data);
        return Ok(SectionParsed);
    }

    Ok(SectionSkipped)
}

pub fn parse_logbook_area(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    if item.info.ref_name != "Expedition Logbook" {
        return Ok(ParserSkipped);
    }
    if section.len() < 3 {
        return Ok(SectionSkipped);
    }

    // skip Area, parse Faction
    let Some((faction_stat, faction_matcher)) = data.stats.by_match_str(&section[1]) else {
        return Ok(SectionSkipped);
    };

    let mut area_mods: Vec<ParsedModifier> = vec![ParsedModifier {
        info: ModifierInfo::new(ModifierType::Pseudo),
        stats: vec![ParsedStat {
            stat: faction_stat.clone(),
            translation: faction_matcher.clone(),
            roll: None,
            from_added_augment: None,
        }],
    }];

    let (mod_type, lines) = parse_mod_type(&section[2..], &data.client_strings);
    for line in lines {
        let found = try_parse_translation(
            &StatString {
                string: line,
                unscalable: false,
            },
            mod_type,
            None,
            data,
        )?;
        if let Some(found) = found {
            area_mods.push(ParsedModifier {
                info: ModifierInfo::new(mod_type),
                stats: vec![found],
            });
        }
    }

    area_mods.remove(0);
    if !area_mods.is_empty() {
        match item.logbook_area_mods.as_mut() {
            None => item.logbook_area_mods = Some(vec![area_mods]),
            Some(v) => v.push(area_mods),
        }
    }

    Ok(SectionParsed)
}

pub fn parse_modifiers_poe2(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    let cs = &data.client_strings;
    if item.rarity.is_none() {
        return Ok(ParserSkipped);
    }

    let mut found_any_mods = false;

    let has_ending_tag = section.iter().find(|line| {
        line.ends_with(ENCHANT_LINE)
            || line.ends_with(SCOURGE_LINE)
            || line.ends_with(AUGMENT_LINE)
            || line.ends_with(ADDED_AUGMENT_LINE)
            || line.starts_with(cs.grants_skill.as_str())
    });

    if let Some(tag_line) = has_ending_tag {
        let (_, lines) = parse_mod_type(section, cs);
        let mod_type = if tag_line.ends_with(ENCHANT_LINE) {
            ModifierType::Enchant
        } else if tag_line.ends_with(SCOURGE_LINE) {
            ModifierType::Scourge
        } else if tag_line.ends_with(ADDED_AUGMENT_LINE) {
            ModifierType::AddedAugment
        } else if tag_line.ends_with(AUGMENT_LINE) {
            ModifierType::Augment
        } else if tag_line.starts_with(cs.grants_skill.as_str()) {
            ModifierType::Skill
        } else {
            return Err(ParseError::ParseError); // throw new Error("Invalid ending tag")
        };
        found_any_mods = parse_stats_from_mod(
            &lines,
            item,
            ParsedModifier {
                info: ModifierInfo::new(mod_type),
                stats: Vec::new(),
            },
            None,
            data,
        )?;
    } else {
        for stat_lines in section {
            let (mut mod_type, lines) = parse_mod_type(std::slice::from_ref(stat_lines), cs);
            if mod_type == ModifierType::Explicit && item.category == Some(ItemCategory::Relic) {
                mod_type = ModifierType::Sanctum;
            }
            let found = parse_stats_from_mod(
                &lines,
                item,
                ParsedModifier {
                    info: ModifierInfo::new(mod_type),
                    stats: Vec::new(),
                },
                None,
                data,
            )?;
            found_any_mods = found || found_any_mods;

            if mod_type == ModifierType::Veiled {
                item.is_veiled = Some(true);
            }
        }
    }

    Ok(if found_any_mods {
        SectionParsed
    } else {
        SectionSkipped
    })
}

pub fn parse_modifiers(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    let cs = &data.client_strings;
    if item.rarity.is_none() {
        return Ok(ParserSkipped);
    }

    let recognized_line = section.iter().find(|line| {
        line.ends_with(ENCHANT_LINE)
            || line.ends_with(AUGMENT_LINE)
            || line.starts_with(cs.grants_skill.as_str())
            || is_mod_info_line(line)
    });

    let Some(recognized_line) = recognized_line else {
        return Ok(SectionSkipped);
    };

    if is_mod_info_line(recognized_line) {
        for group in group_lines_by_mod(section) {
            let (mod_type, lines) = parse_mod_type(&group.stat_lines, cs);

            let mut mod_info = parse_mod_info_line(&group.mod_line, mod_type, cs)?;
            if item.category == Some(ItemCategory::Relic)
                && mod_info.type_ == ModifierType::Explicit
            {
                mod_info.type_ = ModifierType::Sanctum;
            }
            parse_stats_from_mod(
                &lines,
                item,
                ParsedModifier {
                    info: mod_info,
                    stats: Vec::new(),
                },
                None,
                data,
            )?;

            if mod_type == ModifierType::Veiled {
                item.is_veiled = Some(true);
            }
        }
    } else {
        let (_, lines) = parse_mod_type(section, cs);
        let mod_info = ModifierInfo::new(if recognized_line.ends_with(ENCHANT_LINE) {
            ModifierType::Enchant
        } else if recognized_line.starts_with(cs.grants_skill.as_str()) {
            ModifierType::Skill
        } else {
            ModifierType::Augment
        });
        parse_stats_from_mod(
            &lines,
            item,
            ParsedModifier {
                info: mod_info,
                stats: Vec::new(),
            },
            None,
            data,
        )?;
    }

    Ok(SectionParsed)
}

pub fn apply_augment_sockets(item: &mut ParsedItem, data: &GameData) -> Result<(), ParseError> {
    // If we have any augment sockets
    if item.augment_sockets.is_some() {
        // Count current mods that are of type Augment
        let augment_mod = item
            .new_mods
            .iter()
            .find(|mod_| mod_.info.type_ == ModifierType::Augment)
            .cloned();
        let augment_stats: Vec<&StatCalculated> = item
            .stats_by_type
            .iter()
            .filter(|calc| calc.type_ == ModifierType::Augment)
            .filter(|calc| !calc.stat.ref_.starts_with("Bonded"))
            .collect();

        let mut stat_combinations: Vec<Vec<usize>> = combinations(augment_stats.len())
            .into_iter()
            .filter(|f| !f.is_empty())
            .collect();
        stat_combinations.sort_by_key(|c| std::cmp::Reverse(c.len())); // stable
        let mut augs: Vec<Vec<BaseType>> = Vec::new();
        let mut i = 0;
        while i < stat_combinations.len() {
            let comb = stat_combinations[i].clone();
            let selected: Vec<&StatCalculated> = comb.iter().map(|&k| augment_stats[k]).collect();
            // `mod.info.type` is a TypeError when there is no augment mod
            let mod_ = augment_mod.as_ref().ok_or(ParseError::ParseError)?;
            let found_augs = determine_augments(mod_, &selected, data)?;
            if !found_augs.is_empty() {
                augs.push(found_augs);
                for comb_stat in &comb {
                    // drop any that we use here
                    stat_combinations.retain(|f| !f.contains(comb_stat));
                }
                i = 0;
                continue;
            }
            i += 1;
        }

        let category = item.category.clone().unwrap_or(ItemCategory::Unknown);
        let mut augments: Vec<Option<EditorItem>> = augs
            .iter()
            .flat_map(|aug_group| build_editor_items(aug_group, &category, true))
            .map(Some)
            .collect();

        let sockets = item
            .augment_sockets
            .as_mut()
            .ok_or(ParseError::ParseError)?;
        if (augments.len() as f64) < js::max(sockets.current, sockets.normal) {
            // have possible empty sockets

            let empty_augments = if item.is_corrupted {
                sockets.current - augments.len() as f64
            } else {
                js::max(sockets.current, sockets.normal) - augments.len() as f64
            };
            let mut k = 0.0;
            while k < empty_augments {
                augments.push(None);
                k += 1.0;
            }
        }

        // set all the stuff
        sockets.empty = augments.iter().filter(|a| a.is_none()).count() as f64;
        sockets.augments = augments;
    }

    let Some(sockets) = item.augment_sockets.as_ref() else {
        return Ok(());
    };
    if (sockets.empty == sockets.normal
        || (sockets.empty == sockets.current && sockets.current > sockets.normal))
        && item.rarity != Some(ItemRarity::Unique)
    {
        // fill sockets, if all are empty && if chosen (also maybe check setting to enable it)
        let augment_bases = get_saved_augments(item, data);
        let category = item.category.clone().unwrap_or(ItemCategory::Unknown);
        let editor_items: Vec<Option<EditorItem>> = augment_bases
            .iter()
            .map(|base| {
                let base = base.as_ref()?;
                build_editor_items(std::slice::from_ref(base), &category, false)
                    .into_iter()
                    .next()
            })
            .collect();
        if editor_items.is_empty() || editor_items.iter().all(Option::is_none) {
            return Ok(());
        }
        // fill the correct number of sockets
        // `new Set(augmentBases).size === 1`: every lookup returns a distinct object, `null`s collapse
        let distinct = augment_bases.iter().filter(|b| b.is_some()).count()
            + usize::from(augment_bases.iter().any(Option::is_none));
        let all_same_augment = distinct == 1;
        let augment_count_to_apply = if item_is_modifiable(item) && sockets.normal > sockets.current
        {
            sockets.normal
        } else {
            sockets.current
        };

        if all_same_augment {
            let augment_to_apply = editor_items[0].clone().ok_or(ParseError::ParseError)?;
            let mut i = 0.0;
            while i < augment_count_to_apply {
                use_augment(item, &augment_to_apply, i as usize, data)?;
                i += 1.0;
            }
        } else {
            let mut i = 0.0;
            while i < augment_count_to_apply {
                if let Some(Some(e)) = editor_items.get(i as usize) {
                    use_augment(item, e, i as usize, data)?;
                }
                i += 1.0;
            }
        }
    }
    Ok(())
}

pub fn parse_mirrored(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    if section.len() == 1 && section[0] == data.client_strings.mirrored {
        item.is_mirrored = Some(true);
        return Ok(SectionParsed);
    }
    Ok(SectionSkipped)
}

pub fn parse_sanctified(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    if section.len() == 1 && section[0] == data.client_strings.sanctified {
        item.is_sanctified = Some(true);
        return Ok(SectionParsed);
    }
    Ok(SectionSkipped)
}

pub fn parse_flask(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    // the purpose of this parser is to "consume" flask buffs
    // so they are not recognized as modifiers
    let mut is_parsed = SectionSkipped;

    for line in section {
        if data.client_strings.flask_charges.is_match(line) {
            is_parsed = SectionParsed;
            break;
        }
    }

    // `if (isParsed)` is always truthy in TS (it is a non-empty string)
    parse_quality_nested(section, item, data);

    Ok(is_parsed)
}

pub fn parse_jewelery(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    if !matches!(
        item.category,
        Some(ItemCategory::Amulet | ItemCategory::Ring | ItemCategory::Belt)
    ) {
        return Ok(ParserSkipped);
    }

    // QUALITY.substring(0, QUALITY.indexOf(":")); indexOf == -1 gives substring(0, 0) == ""
    let quality = &data.client_strings.quality;
    let prefix = quality.find(':').map_or("", |i| &quality[..i]);
    for line in section {
        if line.starts_with(prefix) {
            return Ok(SectionParsed);
        }
    }

    Ok(SectionSkipped)
}

pub fn parse_charm_slots(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    // the purpose of this parser is to "consume" charm slot 1 sections
    // so they are not recognized as modifiers
    if item.category != Some(ItemCategory::Belt) {
        return Ok(ParserSkipped);
    }

    for line in section {
        if line.starts_with(data.client_strings.charm_slots.as_str()) {
            return Ok(SectionParsed);
        }
    }
    Ok(SectionSkipped)
}

pub fn parse_spirit(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    // the purpose of this parser is to "consume" Spirit: 100 sections
    // so they are not recognized as modifiers
    if item.category != Some(ItemCategory::Sceptre) {
        return Ok(ParserSkipped);
    }

    for line in section {
        if line.starts_with(data.client_strings.base_spirit.as_str()) {
            return Ok(SectionParsed);
        }
    }
    Ok(SectionSkipped)
}

pub fn parse_price_note(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    for line in section {
        if let Some(rest) = line.strip_prefix(data.client_strings.price_note.as_str()) {
            item.note = Some(rest.to_string());
            return Ok(SectionParsed);
        }
    }

    Ok(SectionSkipped)
}

pub fn parse_timelost_radius(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    if item.category != Some(ItemCategory::Jewel) {
        return Ok(ParserSkipped);
    }
    for line in section {
        if line.starts_with(data.client_strings.timeless_radius.as_str()) {
            return Ok(SectionParsed);
        }
    }
    Ok(SectionSkipped)
}

pub fn parse_sentinel_charge(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    if item.category != Some(ItemCategory::Sentinel) {
        return Ok(ParserSkipped);
    }

    if section.len() == 1
        && let Some(rest) = section[0].strip_prefix(data.client_strings.sentinel_charge.as_str())
    {
        item.sentinel_charge = Some(js::parse_int(rest));
        return Ok(SectionParsed);
    }
    Ok(SectionSkipped)
}

pub fn parse_synthesised(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    let cs = &data.client_strings;
    let csr = &data.client_strings_ref;
    if section.len() == 1 && section[0] == cs.section_synthesised {
        item.is_synthesised = Some(true);
        let group1 = |text: &str| -> Result<Option<String>, ParseError> {
            let caps = csr
                .item_synthesised
                .captures(text)
                .filter(|c| c.len() >= 2)
                .or_else(|| cs.item_synthesised.captures(text))
                .ok_or(ParseError::ParseError)?; // `baseTypeReg![1]` on null
            Ok(caps.get(1).map(|m| m.as_str().to_string()))
        };
        if truthy_opt(&item.base_type) {
            let bt = item.base_type.clone().unwrap_or_default();
            item.base_type = group1(&bt)?;
        } else {
            let name = item.name.clone();
            item.name = group1(&name)?.unwrap_or_default();
        }
        return Ok(SectionParsed);
    }

    Ok(SectionSkipped)
}

fn is_normal_or_identified_rarity(item: &ParsedItem) -> bool {
    item.rarity == Some(ItemRarity::Normal)
        || (item.rarity == Some(ItemRarity::Magic) && item.is_unidentified)
        || (item.rarity == Some(ItemRarity::Rare) && item.is_unidentified)
        || (item.rarity == Some(ItemRarity::Unique) && item.is_unidentified)
}

pub fn parse_superior(item: &mut ParsedItem, data: &GameData) -> Result<(), ParseError> {
    if is_normal_or_identified_rarity(item) {
        for r in [
            &data.client_strings_ref.item_superior,
            &data.client_strings.item_superior,
        ] {
            if let Some(c) = r.captures(&item.name) {
                item.name = c.get(1).map_or(String::new(), |m| m.as_str().to_string());
                break;
            }
        }
    }
    Ok(())
}

pub fn parse_exceptional(item: &mut ParsedItem, data: &GameData) -> Result<(), ParseError> {
    if is_normal_or_identified_rarity(item) {
        for r in [
            &data.client_strings_ref.item_exceptional,
            &data.client_strings.item_exceptional,
        ] {
            if let Some(c) = r.captures(&item.name) {
                item.name = c.get(1).map_or(String::new(), |m| m.as_str().to_string());
                break;
            }
        }
    }
    Ok(())
}

pub fn parse_runeforged(_item: &mut ParsedItem, _data: &GameData) -> Result<(), ParseError> {
    // NOTE (TS): don't actually use since they different basetype
    // if (_$REF.ITEM_RUNEFORGED.test(item.name)) { ... }
    Ok(())
}

pub fn parse_category_by_help_text(
    section: &[String],
    item: &mut ParsedItem,
    data: &GameData,
) -> Res {
    let cs = &data.client_strings;
    let first = first_line(section);
    if first == cs.beast_help {
        item.category = Some(ItemCategory::CapturedBeast);
        return Ok(SectionParsed);
    } else if first == cs.metamorph_help {
        item.category = Some(ItemCategory::MetamorphSample);
        return Ok(SectionParsed);
    } else if first == cs.voidstone_help {
        item.category = Some(ItemCategory::Voidstone);
        return Ok(SectionParsed);
    }

    Ok(SectionSkipped)
}

pub fn parse_heist_blueprint(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    let cs = &data.client_strings;
    if item.category != Some(ItemCategory::HeistBlueprint) {
        return Ok(ParserSkipped);
    }

    parse_area_level_nested(section, item, data);
    if !item.area_level.is_some_and(js::truthy) {
        return Ok(SectionSkipped);
    }

    let mut heist = Heist::default();

    for line in section {
        if let Some(target_text) = line.strip_prefix(cs.heist_target.as_str()) {
            if target_text == cs.heist_blueprint_enchants {
                heist.target = Some("Enchants");
            } else if target_text == cs.heist_blueprint_gems {
                heist.target = Some("Gems");
            } else if target_text == cs.heist_blueprint_replicas {
                heist.target = Some("Replicas");
            } else if target_text == cs.heist_blueprint_trinkets {
                heist.target = Some("Trinkets");
            }
        } else if let Some(rest) = line.strip_prefix(cs.heist_wings_revealed.as_str()) {
            heist.wings_revealed = Some(js::parse_int(rest));
        }
    }
    item.heist = Some(heist);

    Ok(SectionParsed)
}

pub fn parse_trials(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    let cs = &data.client_strings;
    if item.info.ref_name != "Djinn Barya" && item.info.ref_name != "Inscribed Ultimatum" {
        return Ok(ParserSkipped);
    }

    parse_area_level_nested(section, item, data);
    if !item.area_level.is_some_and(js::truthy) {
        return Ok(SectionSkipped);
    }
    let mut trials = Trials::default();

    for line in section {
        if let Some(rest) = line.strip_prefix(cs.trial_count.as_str()) {
            trials.number_of_trials = Some(js::number(rest));
        } else if item.info.ref_name == "Inscribed Ultimatum" {
            if line.starts_with(cs.ultimatum_victorious.as_str()) {
                trials.ultimatum_hint = Some("Victorious");
            } else if line.starts_with(cs.ultimatum_cowardly.as_str()) {
                trials.ultimatum_hint = Some("Cowardly");
            } else if line.starts_with(cs.ultimatum_deadly.as_str()) {
                trials.ultimatum_hint = Some("Deadly");
            }
        }
    }
    item.trials = Some(trials);

    Ok(SectionParsed)
}

pub fn parse_area_level_nested(section: &[String], item: &mut ParsedItem, data: &GameData) {
    for line in section {
        if let Some(rest) = line.strip_prefix(data.client_strings.area_level.as_str()) {
            item.area_level = Some(js::number(rest));
            break;
        }
    }
}

pub fn parse_area_level(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    if item.info.ref_name != "Chronicle of Atzoatl"
        && item.info.ref_name != "Expedition Logbook"
        && item.info.ref_name != "Mirrored Tablet"
        && item.info.ref_name != "Forbidden Tome"
    {
        return Ok(ParserSkipped);
    }

    parse_area_level_nested(section, item, data);

    Ok(if item.area_level.is_some_and(js::truthy) {
        SectionParsed
    } else {
        SectionSkipped
    })
}

pub fn parse_atzoatl_rooms(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    let cs = &data.client_strings;
    if item.info.ref_name != "Chronicle of Atzoatl" {
        return Ok(ParserSkipped);
    }
    if first_line(section) != cs.incursion_open {
        return Ok(SectionSkipped);
    }

    let mut state = IncursionRoom::Open;
    for line in &section[1..] {
        if *line == cs.incursion_obstructed {
            state = IncursionRoom::Obstructed;
            continue;
        }

        if let Some((stat, matcher)) = data.stats.by_match_str(line) {
            let state_f = f64::from(state as u8);
            item.new_mods.push(ParsedModifier {
                info: ModifierInfo::new(ModifierType::Pseudo),
                stats: vec![ParsedStat {
                    stat: stat.clone(),
                    translation: ee2_data::StatMatcher::new(if state == IncursionRoom::Open {
                        matcher.string.clone()
                    } else {
                        format!("{} {}", cs.incursion_obstructed, matcher.string)
                    }),
                    roll: Some(crate::stat_translations::ParsedRoll {
                        unscalable: true,
                        legacy: None,
                        dp: false,
                        value: state_f,
                        min: state_f,
                        max: state_f,
                        option: None,
                    }),
                    from_added_augment: None,
                }],
            });
        } else {
            item.unknown_modifiers.push(UnknownModifier {
                text: line.clone(),
                type_: ModifierType::Pseudo,
            });
        }
    }

    Ok(SectionParsed)
}

pub fn parse_mirrored_tablet(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    if item.info.ref_name != "Mirrored Tablet" {
        return Ok(ParserSkipped);
    }
    if section.len() < 8 {
        return Ok(SectionSkipped);
    }

    for line in section {
        let found = try_parse_translation(
            &StatString {
                string: line.clone(),
                unscalable: true,
            },
            ModifierType::Pseudo,
            None,
            data,
        )?;
        if let Some(found) = found {
            item.new_mods.push(ParsedModifier {
                info: ModifierInfo::new(ModifierType::Pseudo),
                stats: vec![found],
            });
        } else {
            item.unknown_modifiers.push(UnknownModifier {
                text: line.clone(),
                type_: ModifierType::Pseudo,
            });
        }
    }

    Ok(SectionParsed)
}

pub fn parse_filled_coffin(section: &[String], item: &mut ParsedItem, data: &GameData) -> Res {
    if item.info.ref_name != "Filled Coffin" {
        return Ok(ParserSkipped);
    }
    if !section.iter().any(|line| line.ends_with(IMPLICIT_LINE)) {
        return Ok(SectionSkipped);
    }

    let (_, lines) = parse_mod_type(section, &data.client_strings);
    parse_stats_from_mod(
        &lines,
        item,
        ParsedModifier {
            info: ModifierInfo::new(ModifierType::Necropolis),
            stats: Vec::new(),
        },
        None,
        data,
    )?;

    Ok(SectionParsed)
}

/// `parseStatsFromMod`
pub fn parse_stats_from_mod(
    lines: &[String],
    item: &mut ParsedItem,
    mut modifier: ParsedModifier,
    added_augment: Option<&BaseType>,
    data: &GameData,
) -> Result<bool, ParseError> {
    if modifier.info.type_ == ModifierType::Veiled {
        item.new_mods.push(modifier);
        return Ok(true);
    }

    let mod_type = modifier.info.type_;
    let from_nothing = item.info.ref_name == "From Nothing";
    let category = item.category.clone();

    let not_parsed = lines_to_stat_strings(lines, &data.client_strings.unscalable_value, |stat| {
        if from_nothing {
            stat.string = stat.string.replacen("()", "", 1);
        }

        let parsed_stat = try_parse_translation(stat, mod_type, category.as_ref(), data)?;

        // fully skip builtin skills
        if let Some(p) = &parsed_stat
            && matches!(
                p.stat.ref_.as_str(),
                "Grants Skill: Parry" | "Grants Skill: Raise Shield" | "Grants Skill: Spear Throw"
            )
        {
            return Ok(true);
        }

        if let Some(mut parsed_stat) = parsed_stat {
            // keep augment basetype on the stat
            if mod_type == ModifierType::AddedAugment {
                parsed_stat.from_added_augment = added_augment.cloned();
            }
            modifier.stats.push(parsed_stat);
            Ok(true)
        } else {
            Ok(false)
        }
    })?;

    item.new_mods.push(modifier);
    item.unknown_modifiers
        .extend(not_parsed.into_iter().map(|line| UnknownModifier {
            text: line,
            type_: mod_type,
        }));

    Ok(true)
}

/// @deprecated (TS)
pub fn transform_to_legacy_modifiers(
    item: &mut ParsedItem,
    _data: &GameData,
) -> Result<(), ParseError> {
    item.stats_by_type = sum_stats_by_mod_type(&item.new_mods);
    Ok(())
}

pub fn apply_elemental_added(item: &mut ParsedItem, _data: &GameData) -> Result<(), ParseError> {
    if item.weapon_elemental.is_some_and(js::truthy) && item.rarity != Some(ItemRarity::Unique) {
        let known_refs: HashSet<&str> = HashSet::from([
            "Adds # to # Lightning Damage",
            "Adds # to # Cold Damage",
            "Adds # to # Fire Damage",
        ]);

        let stats_by_type = item.stats_by_type.clone();
        for calc in &stats_by_type {
            if known_refs.contains(calc.stat.ref_.as_str()) {
                for source in &calc.sources {
                    // `source.contributes!.value`
                    let value = source.contributes.ok_or(ParseError::ParseError)?.value;
                    let slot = match calc.stat.ref_.as_str() {
                        "Adds # to # Lightning Damage" => &mut item.weapon_lightning,
                        "Adds # to # Cold Damage" => &mut item.weapon_cold,
                        _ => &mut item.weapon_fire,
                    };
                    if slot.is_some_and(js::truthy) {
                        *slot = Some(value + slot.unwrap_or(0.0));
                    } else {
                        *slot = Some(value);
                    }
                }
            }
        }
    }
    Ok(())
}

pub fn calc_base_percentile(item: &mut ParsedItem, data: &GameData) -> Result<(), ParseError> {
    // use ref since we have ref from unique.base
    let info = if let Some(u) = &item.info.unique {
        data.item_by_ref(Namespace::Item, &u.base)
            .and_then(<[BaseType]>::first)
            .ok_or(ParseError::ParseError)?
            .armour
            .clone()
    } else {
        item.info.armour.clone()
    };
    let Some(info) = info else { return Ok(()) };

    // Base percentile is the same for all defences.
    // Using `AR/EV -> ES` order to improve accuracy
    // of calculation (larger rolls = more precise).
    let truthy = |v: Option<f64>| v.filter(|v| js::truthy(*v));
    if let (Some(v), Some(b)) = (truthy(item.armour_ar), info.ar) {
        item.base_percentile = Some(calc_prop_percentile(v, b, &quality_stats::ARMOUR, item)?);
    } else if let (Some(v), Some(b)) = (truthy(item.armour_ev), info.ev) {
        item.base_percentile = Some(calc_prop_percentile(v, b, &quality_stats::EVASION, item)?);
    } else if let (Some(v), Some(b)) = (truthy(item.armour_es), info.es) {
        item.base_percentile = Some(calc_prop_percentile(
            v,
            b,
            &quality_stats::ENERGY_SHIELD,
            item,
        )?);
    }
    // no ward since base percent isn't used anymore
    Ok(())
}

/// `removeLinesEnding`
pub fn remove_lines_ending(lines: &[String], ending: &str) -> Vec<String> {
    lines
        .iter()
        .map(|line| {
            line.strip_suffix(ending)
                .map_or_else(|| line.clone(), str::to_string)
        })
        .collect()
}

static AFFIX_RE: LazyLock<Regex> = LazyLock::new(|| re(r"\[([^\]|]+)\|?([^\]]*)\]"));

/// `parseAffixStrings`
pub fn parse_affix_strings(text: &str) -> String {
    AFFIX_RE
        .replace_all(text, |caps: &regex::Captures<'_>| {
            let part2 = caps.get(2).map_or("", |m| m.as_str());
            if part2.is_empty() {
                caps[1].to_string()
            } else {
                part2.to_string()
            }
        })
        .into_owned()
}

/// `getMaxSockets`
pub fn get_max_sockets(item: &ParsedItem) -> u32 {
    match item.info.ref_name.as_str() {
        "Atziri's Splendour" => return 6,
        "Runeseeker's Call" => return 5,
        "Greymake" | "Morior Invictus" | "The Bringer of Rain" => return 4,
        "Serle's Grit" => return 3,
        "Darkness Enthroned" | "Mahuxotl's Machination" => return 2,
        "Grasping Ring" | "Corona Amulet" | "Stalking Belt" => return 1,
        _ => {}
    }

    use ItemCategory as C;
    match item.category {
        Some(
            C::BodyArmour
            | C::TwoHandedAxe
            | C::TwoHandedMace
            | C::TwoHandedSword
            | C::Crossbow
            | C::Bow
            | C::Warstaff
            | C::Staff
            | C::Talisman,
        ) => 2,
        Some(
            C::Helmet
            | C::Shield
            | C::Gloves
            | C::Boots
            | C::OneHandedAxe
            | C::OneHandedMace
            | C::OneHandedSword
            | C::Claw
            | C::Dagger
            | C::Focus
            | C::Spear
            | C::Flail
            | C::Wand
            | C::Buckler
            | C::Sceptre,
        ) => 1,
        _ => 0,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArmourOrWeapon {
    Armour,
    Weapon,
    Caster,
}

/// `isArmourOrWeaponOrCaster`
pub fn is_armour_or_weapon_or_caster(category: Option<&ItemCategory>) -> Option<ArmourOrWeapon> {
    use ItemCategory as C;
    match category? {
        c if armour(c) => Some(ArmourOrWeapon::Armour),
        C::OneHandedAxe
        | C::OneHandedMace
        | C::OneHandedSword
        | C::Quiver
        | C::Claw
        | C::Dagger
        | C::Sceptre
        | C::TwoHandedAxe
        | C::TwoHandedMace
        | C::TwoHandedSword
        | C::Crossbow
        | C::Bow
        | C::Warstaff
        | C::Spear
        | C::Flail
        | C::Talisman => Some(ArmourOrWeapon::Weapon),
        C::Wand | C::Staff => Some(ArmourOrWeapon::Caster),
        _ => None,
    }
}

/// `modifiedBfs`; `None` is the TS `null`, `Some(vec![])` is a (truthy) empty array.
pub fn modified_bfs(remaining: f64, combo: &mut Vec<f64>, available: &[f64]) -> Option<Vec<f64>> {
    if remaining == 0.0 {
        return Some(combo.clone());
    }
    if combo.len() >= 7 || available.len() > 8 {
        return Some(Vec::new());
    }

    let mut best: Option<Vec<f64>> = None;
    for &aug_value in available {
        if aug_value > remaining {
            // overflow
            continue;
        }
        combo.push(aug_value);
        let result = modified_bfs(remaining - aug_value, combo, available);
        combo.pop();
        if let Some(result) = result {
            match &best {
                None => best = Some(result),
                Some(b) if result.len() < b.len() => best = Some(result),
                Some(b) if result.len() == b.len() => {
                    let max_dup = |v: &[f64]| -> f64 {
                        v.iter()
                            .map(|x| v.iter().filter(|y| *y == x).count() as f64)
                            .fold(f64::NEG_INFINITY, f64::max)
                    };
                    let result_max = max_dup(&result);
                    let best_max = max_dup(b);
                    if result_max > best_max {
                        best = Some(result);
                    } else if result_max == best_max {
                        let uniq = |v: &[f64]| {
                            let mut u: Vec<f64> = Vec::new();
                            for x in v {
                                if !u.contains(x) {
                                    u.push(*x);
                                }
                            }
                            u.len()
                        };
                        if uniq(&result) < uniq(b) {
                            // use one with more duplicates
                            best = Some(result);
                        }
                    }
                }
                Some(_) => {}
            }
        }
    }
    best.map(|mut b| {
        b.sort_by(|x, y| y.partial_cmp(x).unwrap_or(std::cmp::Ordering::Equal));
        b
    })
}

/// `determineAugments`
pub fn determine_augments(
    mod_: &ParsedModifier,
    stat_calcs: &[&StatCalculated],
    data: &GameData,
) -> Result<Vec<BaseType>, ParseError> {
    if mod_.info.type_ != ModifierType::Augment {
        return Ok(Vec::new());
    }
    // `s.sources[0].contributes?.value`
    let mut augment_applied_value: Vec<f64> = Vec::new();
    for s in stat_calcs {
        let first = s.sources.first().ok_or(ParseError::ParseError)?;
        if let Some(c) = first.contributes {
            augment_applied_value.push(c.value);
        }
    }

    // `c.stat.trade.ids[ModifierType.Augment][0]`
    let mut all_trade_ids: Vec<&str> = Vec::new();
    for c in stat_calcs {
        let ids = c.stat.trade.ids.as_ref().ok_or(ParseError::ParseError)?;
        let id = ids
            .get(ModifierType::Augment.as_str())
            .ok_or(ParseError::ParseError)?
            .first();
        // an `undefined` id is looked up as "undefined", which has no entry
        all_trade_ids.push(id.map_or("undefined", String::as_str));
    }
    let all_possible_augments: Vec<&Vec<ee2_data::AugmentData>> = all_trade_ids
        .iter()
        .filter_map(|id| data.augment_data_by_trade_id.get(*id))
        .collect();

    let aug_ref_sets: Vec<HashSet<&str>> = all_possible_augments
        .iter()
        .map(|g| g.iter().map(|a| a.ref_name.as_str()).collect())
        .collect();

    let Some(first_set) = aug_ref_sets.first() else {
        return Ok(Vec::new());
    };
    let mut more_possible_augments: HashSet<&str> = first_set.clone();
    for set in &aug_ref_sets {
        more_possible_augments = set.intersection(&more_possible_augments).copied().collect();
    }

    // intersect all possible augments
    let possible_augments: Option<Vec<&ee2_data::AugmentData>> = all_possible_augments
        .iter()
        .map(|g| {
            g.iter()
                .filter(|aug| more_possible_augments.contains(aug.ref_name.as_str()))
                .collect::<Vec<_>>()
        })
        .find(|f| !f.is_empty());

    let Some(possible_augments) = possible_augments else {
        return Ok(Vec::new());
    };

    let by_ref = |ref_name: &str| -> Result<BaseType, ParseError> {
        data.item_by_ref(Namespace::Item, ref_name)
            .and_then(<[BaseType]>::first)
            .cloned()
            .ok_or(ParseError::ParseError)
    };

    // something like "Raven-Touched"
    if augment_applied_value.is_empty() {
        let single_augment = possible_augments[0];
        return Ok(vec![by_ref(&single_augment.ref_name)?]);
    }

    if augment_applied_value.len() > 1 {
        let uniq = |v: &[f64]| {
            let mut u: Vec<f64> = Vec::new();
            for x in v {
                if !u.contains(x) {
                    u.push(*x);
                }
            }
            u
        };
        let applied_set = uniq(&augment_applied_value);
        let likely_augment = possible_augments.iter().find(|aug| {
            uniq(&aug.values)
                .iter()
                .filter(|v| applied_set.contains(v))
                .count()
                == augment_applied_value.len()
        });
        let Some(likely_augment) = likely_augment else {
            return Ok(Vec::new());
        };
        return Ok(vec![by_ref(&likely_augment.ref_name)?]);
    }

    // // Calculate how many of this augment are in the item
    let mut available_augment_values: Vec<f64> = possible_augments
        .iter()
        .map(|augment| {
            if augment.values.len() == 1 {
                return augment.values[0];
            }

            // stats like "# to # added Lightning Damage"
            if augment.base_stat.matches('#').count() > 1 {
                let sum = augment.values.iter().fold(0.0, |a, b| a + b);
                let v = sum / augment.values.len() as f64;
                return if js::truthy(v) { v } else { 0.0 };
            }

            // everything else
            augment.values.first().copied().unwrap_or(f64::NAN)
        })
        .collect();
    available_augment_values.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));

    // BFS to find all combinations with minimum count
    let likely_values = modified_bfs(
        augment_applied_value[0],
        &mut Vec::new(),
        &available_augment_values,
    )
    .unwrap_or_default();

    let mut out = Vec::new();
    for v in likely_values {
        let augment = possible_augments
            .iter()
            .find(|aug| aug.values.contains(&v) || avg(&aug.values) == v)
            .ok_or(ParseError::ParseError)?; // `find(...)!`
        out.push(by_ref(&augment.ref_name)?);
    }
    Ok(out)
}

/// `replaceHashWithValues`
pub fn replace_hash_with_values(template: &str, values: &[f64]) -> String {
    let mut result = template.to_string();
    for value in values {
        // Replace the first occurrence of #
        result = result.replacen('#', &js::number_to_string(*value), 1);
    }
    result
}

/// `isItemMissingItemClass`
pub fn is_item_missing_item_class(section: &[String], data: &GameData) -> bool {
    if section.len() > 3 || section.len() < 2 {
        return false;
    }
    section[0].starts_with(data.client_strings.rarity.as_str())
}
