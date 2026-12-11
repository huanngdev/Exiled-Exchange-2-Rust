// Port of renderer/src/parser/stat-translations.ts
//! Stat translation matching ("a little messy and scary, but that's how stats
//! translations are parsed").

use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

use ee2_data::{BaseType, GameData, Stat, StatMatcher, StatTrade};
use regex::Regex;
use serde::Serialize;

use crate::error::ParseError;
use crate::js;
use crate::modifiers::ModifierType;
use ee2_data::ItemCategory;

/// Lookups the translation matcher needs (`STAT_BY_MATCH_STR`,
/// `TRADE_STAT_BY_MATCH_STR`, `CLIENT_STRINGS_REF.GRANTS_SKILL`). Implemented by
/// [`GameData`]; tests can provide mocks.
pub trait StatLookup {
    fn stat_by_match_str(&self, match_str: &str) -> Option<(Arc<Stat>, StatMatcher)>;
    fn trade_stat_by_match_str(&self, match_str: &str) -> Option<BTreeMap<String, Vec<String>>>;
    fn grants_skill_ref(&self) -> &str;
}

impl StatLookup for GameData {
    fn stat_by_match_str(&self, match_str: &str) -> Option<(Arc<Stat>, StatMatcher)> {
        self.stats
            .by_match_str(match_str)
            .map(|(s, m)| (s.clone(), m.clone()))
    }

    fn trade_stat_by_match_str(&self, match_str: &str) -> Option<BTreeMap<String, Vec<String>>> {
        self.trade.as_ref()?.stat_by_match_str(match_str).cloned()
    }

    fn grants_skill_ref(&self) -> &str {
        &self.client_strings_ref.grants_skill
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ParsedRoll {
    pub unscalable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legacy: Option<bool>,
    pub dp: bool,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub option: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedStat {
    pub stat: Arc<Stat>,
    pub translation: StatMatcher,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roll: Option<ParsedRoll>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_added_augment: Option<BaseType>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StatString {
    pub string: String,
    pub unscalable: bool,
}

fn is_localized_paren_left(s: &str) -> bool {
    // /^\s*(?:\(|（)/
    let t = s.trim_start_matches(ee2_data::is_js_space);
    t.starts_with('(') || t.starts_with('（')
}

fn is_localized_paren_right(s: &str) -> bool {
    // /(?:\)|）)\s*$/
    let t = s.trim_end_matches(ee2_data::is_js_space);
    t.ends_with(')') || t.ends_with('）')
}

/// `linesToStatStrings` (a generator in TS). `try_stat` is the consumer of the
/// yielded strings and returns whether the stat was parsed (`next(isParsed)`).
/// Returns the lines that could not be parsed.
pub fn lines_to_stat_strings(
    lines: &[String],
    unscalable_value: &str,
    mut try_stat: impl FnMut(&mut StatString) -> Result<bool, ParseError>,
) -> Result<Vec<String>, ParseError> {
    let mut not_parsed_lines: Vec<String> = Vec::new();
    let mut reminder_string = false;

    let mut start = 0;
    'outer: while start < lines.len() {
        if is_localized_paren_left(&lines[start]) {
            reminder_string = true;
        }
        if reminder_string && is_localized_paren_right(&lines[start]) {
            reminder_string = false;
            start += 1;
            continue;
        }
        if reminder_string {
            start += 1;
            continue;
        }

        // `start` is only changed right before `continue 'outer` leaves this loop
        #[allow(clippy::mut_range_bound)]
        for end in start..lines.len() {
            let mut str_ = lines[start..=end].join("\n");

            let unscalable = str_.ends_with(unscalable_value);
            if unscalable {
                str_.truncate(str_.len() - unscalable_value.len());
            }

            let mut stat = StatString {
                string: str_,
                unscalable,
            };
            let is_parsed = try_stat(&mut stat)?;
            if is_parsed {
                #[allow(clippy::mut_range_bound)]
                // the loop is left right away by `continue 'outer`
                {
                    start = end + 1;
                }
                continue 'outer;
            }
        }
        not_parsed_lines.push(lines[start].clone());
        start += 1;
    }
    Ok(not_parsed_lines
        .into_iter()
        .filter(|l| !l.is_empty())
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Bounds {
    min: f64,
    max: f64,
}

#[derive(Debug, Clone, PartialEq)]
struct Match {
    roll: f64,
    roll_str: String,
    decimal: bool,
    bounds: Option<Bounds>,
}

#[derive(Debug, Clone, PartialEq)]
struct Value {
    roll: f64,
    decimal: bool,
    bounds: Option<Bounds>,
}

struct Combination {
    stat: String,
    values: Vec<Value>,
}

const PLACEHOLDER_MAP: [&[&[usize]]; 5] = [
    // 0 # -> max 0 #
    &[&[]],
    // 1 # -> max 1 #
    &[&[0], &[]],
    // 2 # -> max 2 #
    &[&[0, 1], &[0], &[1], &[]],
    // 3 # -> max 2 #
    &[&[0, 1, 2], &[1, 2], &[0, 2], &[0, 1], &[2], &[1], &[0], &[]],
    // 4 # -> max 2 #
    &[
        &[0, 1, 2, 3],
        &[1, 2, 3],
        &[0, 2, 3],
        &[0, 1, 3],
        &[0, 1, 2],
        &[2, 3],
        &[1, 3],
        &[1, 2],
        &[0, 3],
        &[0, 2],
        &[0, 1],
        &[3],
        &[2],
        &[1],
        &[0],
        &[],
    ],
];

/// JS: /(?<value>(?<!\d|\))[+-]?\d+(?:\.\d+)?)(?:\((?<min>.[^)-]*)(?:-(?<max>[^)]+))?\))?/gm
/// The lookbehind `(?<!\d|\))` is applied manually (see `replace_values`).
static VALUE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?<value>[+-]?[0-9]+(?:\.[0-9]+)?)(?:\((?<min>[^\n\r\x{2028}\x{2029}][^)-]*)(?:-(?<max>[^)]+))?\))?",
    )
    .expect("static regex")
});

fn stat_placeholder_generator(stat: &str) -> Vec<(String, Vec<Value>)> {
    let mut matches: Vec<Match> = Vec::new();
    let stripped = stat.replace("()", ""); // when GGG didn't provide advanced desc, like in "Passives in Radius of Wicked Ward() can be Allocated"

    // replace(VALUE_RE, ..) with JS global-replace semantics + the lookbehind
    let mut with_placeholders = String::with_capacity(stripped.len());
    let mut last_end = 0;
    let mut pos = 0;
    while pos <= stripped.len() {
        let Some(caps) = VALUE_RE.captures_at(&stripped, pos) else {
            break;
        };
        let whole = caps.get(0).expect("group 0");
        let start = whole.start();
        // (?<!\d|\))
        let prev = stripped[..start].chars().next_back();
        if matches!(prev, Some(c) if c.is_ascii_digit() || c == ')') {
            // lookbehind failed at `start`: retry from the next char
            pos = start + stripped[start..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        with_placeholders.push_str(&stripped[last_end..start]);
        last_end = whole.end();
        pos = whole.end().max(start + 1);

        let roll = caps.name("value").map_or("", |m| m.as_str());
        let min = caps.name("min").map(|m| m.as_str());
        let mut max = caps.name("max").map(|m| m.as_str());
        if min.is_some() && max.is_none() {
            // example: Sextant "# uses remaining", legacy rolls
            max = min;
        }
        let bounds_min = js::number(min.unwrap_or("undefined"));
        let bounds_max = js::number(max.unwrap_or("undefined"));
        let mut captured = Match {
            roll: js::number(roll),
            roll_str: roll.to_string(),
            decimal: roll.contains('.')
                || min.is_some_and(|m| m.contains('.'))
                || max.is_some_and(|m| m.contains('.')),
            bounds: Some(Bounds {
                min: bounds_min,
                max: bounds_max,
            }),
        };
        if bounds_min.is_nan() || bounds_max.is_nan() {
            captured.bounds = None;
            matches.push(captured);
            match min {
                Some(min) => {
                    with_placeholders.push_str(&format!("#({min}-{})", max.unwrap_or("undefined")));
                }
                None => with_placeholders.push('#'),
            }
        } else {
            matches.push(captured);
            with_placeholders.push('#');
        }
    }
    with_placeholders.push_str(&stripped[last_end..]);

    let mut out = Vec::new();
    if matches.len() < PLACEHOLDER_MAP.len() {
        for replacements in PLACEHOLDER_MAP[matches.len()] {
            let mut idx: isize = -1;
            let mut replaced = String::with_capacity(with_placeholders.len());
            for c in with_placeholders.chars() {
                if c == '#' {
                    idx += 1;
                    let i = idx as usize;
                    if replacements.contains(&i) {
                        replaced.push_str(&matches[i].roll_str);
                    } else {
                        replaced.push('#');
                    }
                } else {
                    replaced.push(c);
                }
            }
            let values = matches
                .iter()
                .enumerate()
                .filter(|(i, _)| !replacements.contains(i))
                .map(|(_, m)| Value {
                    roll: m.roll,
                    decimal: m.decimal,
                    bounds: m.bounds,
                })
                .collect();
            out.push((replaced, values));
        }
    }

    // fallback to exact stat text, without any placeholders
    // N # -> max 0 #
    out.push((stat.to_string(), Vec::new()));
    out
}

/// `tryParseTranslation`
pub fn try_parse_translation(
    stat: &StatString,
    mod_type: ModifierType,
    _item_category: Option<&ItemCategory>,
    lookup: &dyn StatLookup,
) -> Result<Option<ParsedStat>, ParseError> {
    let mut backup_parsed_stat: Option<ParsedStat> = None;
    let mut backup_combination: Option<Combination> = None;

    for (comb_stat, comb_values) in stat_placeholder_generator(&stat.string) {
        let found = lookup.stat_by_match_str(&comb_stat);
        let real_type = if mod_type == ModifierType::AddedAugment {
            ModifierType::Augment
        } else {
            mod_type
        };
        let usable = match &found {
            None => false,
            Some((s, _)) => {
                let has_type = s
                    .trade
                    .ids
                    .as_ref()
                    .is_some_and(|ids| ids.contains_key(real_type.as_str()));
                has_type || s.ref_.starts_with(lookup.grants_skill_ref())
            }
        };
        if !usable {
            if backup_parsed_stat.is_some() {
                continue;
            }
            backup_parsed_stat = try_secondary_parse_translation(&comb_stat, lookup);
            if backup_parsed_stat.is_some() {
                backup_combination = Some(Combination {
                    stat: comb_stat,
                    values: comb_values,
                });
            }
            continue;
        }

        // Modifiers must be upgraded to the new values with a Divine Orb
        let (found_stat, found_matcher) = found.expect("checked above");
        let mut combination = Combination {
            stat: comb_stat,
            values: comb_values,
        };
        let roll = parse_roll(&found_stat, &found_matcher, &mut combination, stat)?;

        return Ok(Some(ParsedStat {
            stat: found_stat,
            translation: found_matcher,
            roll,
            from_added_augment: None,
        }));
    }
    if let (Some(mut parsed), Some(mut comb)) = (backup_parsed_stat, backup_combination) {
        let matcher = parsed.translation.clone();
        parsed.roll = parse_roll(&parsed.stat.clone(), &matcher, &mut comb, stat)?;
        return Ok(Some(parsed));
    }
    Ok(None)
}

fn parse_roll(
    found_stat: &Stat,
    found_matcher: &StatMatcher,
    combination: &mut Combination,
    stat: &StatString,
) -> Result<Option<ParsedRoll>, ParseError> {
    let mut legacy_stat_rolls = false;
    let _ = &combination.stat;

    if found_matcher.negate.unwrap_or(false) {
        for v in combination.values.iter_mut() {
            v.roll *= -1.0;
            if let Some(b) = v.bounds.as_mut() {
                b.min *= -1.0;
                b.max *= -1.0;
            }
        }
    }

    if found_stat.ref_ == "# uses remaining" {
        // `uses` is undefined if there are no values: TypeError in TS
        let uses = combination
            .values
            .first_mut()
            .ok_or(ParseError::ParseError)?;
        uses.bounds = Some(Bounds {
            min: 1.0,
            max: uses.bounds.map_or(uses.roll, |b| b.max),
        });
    }

    for v in combination.values.iter_mut() {
        let Some(b) = v.bounds.as_mut() else { continue };

        if b.min > b.max {
            // some stats granted by legacy Modifiers (not legacy rolls)
            // can have same stat translations as granted by new Modifiers
            // but swapped translation strings for positive and negative rolls
            *b = Bounds {
                max: b.min,
                min: b.max,
            };
            // don't consider them as a legacy rolls
        }

        if v.roll > b.max {
            b.max = v.roll;
            legacy_stat_rolls = true;
        }
        if v.roll < b.min {
            b.min = v.roll;
            legacy_stat_rolls = true;
        }
    }

    if combination.values.is_empty()
        && let Some(value) = found_matcher.value.filter(|v| js::truthy(*v))
    {
        combination.values = vec![Value {
            roll: value,
            decimal: false,
            bounds: Some(Bounds {
                min: value,
                max: value,
            }),
        }];
    }

    if combination.values.is_empty() {
        return Ok(None);
    }

    let rolls: Vec<f64> = combination.values.iter().map(|s| s.roll).collect();
    let mins: Vec<f64> = combination
        .values
        .iter()
        .map(|s| s.bounds.map_or(s.roll, |b| b.min))
        .collect();
    let maxs: Vec<f64> = combination
        .values
        .iter()
        .map(|s| s.bounds.map_or(s.roll, |b| b.max))
        .collect();

    Ok(Some(ParsedRoll {
        unscalable: stat.unscalable,
        legacy: legacy_stat_rolls.then_some(true),
        dp: found_stat.dp.unwrap_or(false) || combination.values.iter().any(|s| s.decimal),
        value: get_roll_or_minmax_avg(&rolls),
        min: get_roll_or_minmax_avg(&mins),
        max: get_roll_or_minmax_avg(&maxs),
        option: found_matcher.value,
    }))
}

/// `getRollOrMinmaxAvg`
pub fn get_roll_or_minmax_avg(values: &[f64]) -> f64 {
    if values.len() == 4 {
        return (values[0] + values[1] + values[2] + values[3]) / 4.0;
    }
    if values.len() == 2 {
        return (values[0] + values[1]) / 2.0;
    }
    values.first().copied().unwrap_or(f64::NAN)
}

fn try_secondary_parse_translation(stat: &str, lookup: &dyn StatLookup) -> Option<ParsedStat> {
    let trade_stat = lookup.trade_stat_by_match_str(stat)?;

    // use naive stat
    let stat_line = Stat {
        ref_: stat.to_string(),
        dp: None,
        matchers: vec![StatMatcher::new(stat)],
        better: ee2_data::stat_better::POSITIVE_ROLL,
        from_area_mods: None,
        from_uber_area_mods: None,
        from_heist_area_mods: None,
        anointments: None,
        trade: StatTrade {
            inverted: None,
            option: None,
            count: None,
            ids: Some(trade_stat),
        },
        id: None,
    };
    let translation = stat_line.matchers[0].clone();
    Some(ParsedStat {
        stat: Arc::new(stat_line),
        translation,
        roll: None,
        from_added_augment: None,
    })
}
