// Port of renderer/src/parser/advanced-mod-desc.ts
use ee2_data::{ClientStrings, js_trim};
use serde::Serialize;

use crate::error::ParseError;
use crate::js;
use crate::modifiers::ModifierType;
use crate::parser::remove_lines_ending;
use crate::stat_translations::{ParsedRoll, ParsedStat};

pub const SCOURGE_LINE: &str = " (scourge)";
pub const AUGMENT_LINE: &str = " (rune)";
pub const ADDED_AUGMENT_LINE: &str = " (added rune)";
pub const ENCHANT_LINE: &str = " (enchant)";
pub const IMPLICIT_LINE: &str = " (implicit)";
pub const DESECRATED_LINE: &str = " (desecrated)";
const CRAFTED_LINE: &str = " (crafted)";
const FRACTURED_LINE: &str = " (fractured)";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParsedModifier {
    pub info: ModifierInfo,
    pub stats: Vec<ParsedStat>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Generation {
    Suffix,
    Prefix,
    Corrupted,
    Eldritch,
    Mutated,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModifierInfo {
    #[serde(rename = "type")]
    pub type_: ModifierType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generation: Option<Generation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rank: Option<f64>,
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roll_incr: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added_incr: Option<bool>,
}

impl ModifierInfo {
    pub fn new(type_: ModifierType) -> Self {
        Self {
            type_,
            generation: None,
            name: None,
            tier: None,
            rank: None,
            tags: Vec::new(),
            roll_incr: None,
            added_incr: None,
        }
    }
}

/// `parseModInfoLine`
pub fn parse_mod_info_line(
    line: &str,
    mut type_: ModifierType,
    cs: &ClientStrings,
) -> Result<ModifierInfo, ParseError> {
    // line.slice(1, -1)
    let inner = line.get(1..line.len().saturating_sub(1)).unwrap_or("");
    let parts: Vec<&str> = inner.split('\u{2014}').map(js_trim).collect();
    let x_text2 = parts.get(1).copied();
    let x_text3 = parts.get(2).copied();
    let mod_text = parts[0];

    let mut generation = None;
    let mut name = None;
    let mut tier = None;
    #[allow(unused_assignments)] // every branch below assigns it, `None` documents the TS default
    let mut rank = None;

    if cs.eater_implicit.is_match(mod_text) || cs.exarch_implicit.is_match(mod_text) {
        let caps = cs
            .eater_implicit
            .captures(mod_text)
            .or_else(|| cs.exarch_implicit.captures(mod_text))
            .ok_or(ParseError::ParseError)?;
        generation = Some(Generation::Eldritch);
        let r = caps.name("rank").map(|m| m.as_str());
        rank = [
            (&cs.eldritch_mod_r1, 1.0),
            (&cs.eldritch_mod_r2, 2.0),
            (&cs.eldritch_mod_r3, 3.0),
            (&cs.eldritch_mod_r4, 4.0),
            (&cs.eldritch_mod_r5, 5.0),
            (&cs.eldritch_mod_r6, 6.0),
        ]
        .into_iter()
        .find(|(s, _)| Some(s.as_str()) == r)
        .map(|(_, n)| n);
    } else {
        // throw new Error("Invalid regex for mod info line")
        let caps = cs
            .modifier_line
            .captures(mod_text)
            .ok_or(ParseError::ParseError)?;
        let mut type_text = caps
            .name("type")
            .map(|m| m.as_str().to_string())
            .unwrap_or_default();
        let mut type2: Option<String> = caps.name("type2").map(|m| m.as_str().to_string());

        let strip = |s: &str, prefix: &str| js_trim(&s[prefix.len()..]).to_string();

        if type_text.starts_with(&cs.fractured_modifier) {
            type_text = strip(&type_text, &cs.fractured_modifier);
            type_ = ModifierType::Fractured;
        }
        // mostly for spanish
        else if type2
            .as_deref()
            .is_some_and(|t| t.starts_with(&cs.fractured_modifier))
        {
            type2 = type2.map(|t| strip(&t, &cs.fractured_modifier));
            type_ = ModifierType::Fractured;
        }

        if type_text.starts_with(&cs.desecrated_modifier) {
            type_text = strip(&type_text, &cs.desecrated_modifier);
            if type_ != ModifierType::Fractured {
                type_ = ModifierType::Desecrated;
            }
        } else if type_text.starts_with(&cs.crafted_modifier) {
            type_text = strip(&type_text, &cs.crafted_modifier);
            if type_ != ModifierType::Fractured {
                type_ = ModifierType::Crafted;
            }
        }
        // mostly for spanish
        else if type2
            .as_deref()
            .is_some_and(|t| t.starts_with(&cs.desecrated_modifier))
        {
            if type_ != ModifierType::Fractured {
                type_ = ModifierType::Desecrated;
            }
        } else if type2
            .as_deref()
            .is_some_and(|t| t.starts_with(&cs.crafted_modifier))
            && type_ != ModifierType::Fractured
        {
            type_ = ModifierType::Crafted;
        }

        if type_text == cs.prefix_modifier {
            generation = Some(Generation::Prefix);
        } else if type_text == cs.suffix_modifier {
            generation = Some(Generation::Suffix);
        } else if type_text == cs.corrupted_modifier || type_text == cs.corrupted_implicit {
            generation = Some(Generation::Corrupted);
            type_ = ModifierType::Enchant;
        } else if type_text == cs.implicit_modifier {
            type_ = ModifierType::Implicit;
        } else if type_text == cs.enchant_modifier {
            type_ = ModifierType::Enchant;
        } else if type_text == cs.vaal_unique_modifier {
            generation = Some(Generation::Mutated);
        }

        name = caps
            .name("name")
            .map(|m| m.as_str().to_string())
            .filter(|s| !s.is_empty());
        // `Number(x) || undefined`
        let num_or_undef = |g: Option<regex::Match<'_>>| {
            let n = js::number(g.map_or("undefined", |m| m.as_str()));
            js::truthy(n).then_some(n)
        };
        tier = num_or_undef(caps.name("tier"));
        rank = num_or_undef(caps.name("rank"));
    }

    let incr_text: Option<&str> = match x_text3 {
        Some(t3) => Some(t3),
        None => match x_text2 {
            Some(t2) if cs.modifier_increased.is_match(t2) => Some(t2),
            _ => None,
        },
    };
    let tags_text = match x_text2 {
        Some(t2) if incr_text != Some(t2) => Some(t2),
        _ => None,
    };

    let tags: Vec<String> = match tags_text {
        Some(t) if !t.is_empty() => t.split(", ").map(str::to_string).collect(),
        _ => Vec::new(),
    };
    let roll_incr = match incr_text {
        Some(t) if !t.is_empty() => {
            let caps = cs
                .modifier_increased
                .captures(t)
                .ok_or(ParseError::ParseError)?;
            let g1 = caps.get(1).map_or("undefined", |m| m.as_str());
            Some(js::number(g1))
        }
        _ => None,
    };

    Ok(ModifierInfo {
        type_,
        generation,
        name,
        tier,
        rank,
        tags,
        roll_incr,
        added_incr: None,
    })
}

/// `isModInfoLine`
pub fn is_mod_info_line(line: &str) -> bool {
    line.starts_with('{') && line.ends_with('}')
}

#[derive(Debug, Clone, PartialEq)]
pub struct GroupedModLines {
    pub mod_line: String,
    pub stat_lines: Vec<String>,
}

/// `groupLinesByMod`
pub fn group_lines_by_mod(lines: &[String]) -> Vec<GroupedModLines> {
    let mut out: Vec<GroupedModLines> = Vec::new();
    if lines.is_empty() || !is_mod_info_line(&lines[0]) {
        return out;
    }
    for line in lines {
        if !is_mod_info_line(line) {
            if let Some(last) = out.last_mut() {
                last.stat_lines.push(line.clone());
            }
        } else {
            out.push(GroupedModLines {
                mod_line: line.clone(),
                stat_lines: Vec::new(),
            });
        }
    }
    out
}

/// `parseModType`
pub fn parse_mod_type(lines: &[String], cs: &ClientStrings) -> (ModifierType, Vec<String>) {
    let any_end = |e: &str| lines.iter().any(|l| l.ends_with(e));
    let first = lines.first().map(String::as_str);
    if first == Some(cs.veiled_prefix.as_str()) || first == Some(cs.veiled_suffix.as_str()) {
        return (ModifierType::Veiled, lines.to_vec());
    }
    for (ending, t) in [
        (SCOURGE_LINE, ModifierType::Scourge),
        (ENCHANT_LINE, ModifierType::Enchant),
        (IMPLICIT_LINE, ModifierType::Implicit),
        (FRACTURED_LINE, ModifierType::Fractured),
        (CRAFTED_LINE, ModifierType::Crafted),
        (AUGMENT_LINE, ModifierType::Augment),
        (ADDED_AUGMENT_LINE, ModifierType::AddedAugment),
        (DESECRATED_LINE, ModifierType::Desecrated),
    ] {
        if any_end(ending) {
            return (t, remove_lines_ending(lines, ending));
        }
    }
    (ModifierType::Explicit, lines.to_vec())
}

/// stat values internally stored as ints, this is the most common formatter
const DIV_BY_100: i32 = 2;

/// `applyIncr`
pub fn apply_incr(mod_: &ModifierInfo, parsed: &ParsedStat) -> Option<ParsedStat> {
    let roll_incr = mod_.roll_incr?;
    if !js::truthy(roll_incr) {
        return None;
    }
    let roll = parsed.roll.as_ref()?;
    if roll.unscalable {
        return None;
    }
    let dp = if roll.dp { DIV_BY_100 } else { 0 };
    Some(ParsedStat {
        stat: parsed.stat.clone(),
        translation: parsed.translation.clone(),
        roll: Some(ParsedRoll {
            unscalable: roll.unscalable,
            legacy: None,
            dp: roll.dp,
            value: incr_roll(roll.value, roll_incr, dp),
            min: incr_roll(roll.min, roll_incr, dp),
            max: incr_roll(roll.max, roll_incr, dp),
            option: None,
        }),
        from_added_augment: None,
    })
}

/// `incrRoll`
pub fn incr_roll(value: f64, p: f64, dp: i32) -> f64 {
    let res = value + (value * p) / 100.0;
    let rounding = 10f64.powi(dp);
    ((res + f64::EPSILON) * rounding).trunc() / rounding
}
