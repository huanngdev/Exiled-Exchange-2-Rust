// Port of renderer/src/parser/modifiers.ts
use std::sync::Arc;

use ee2_data::{Stat, StatMatcher};
use serde::Serialize;

use crate::advanced_mod_desc::{ParsedModifier, apply_incr};
use crate::stat_translations::ParsedStat;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum ModifierType {
    #[serde(rename = "pseudo")]
    Pseudo,
    #[serde(rename = "explicit")]
    Explicit,
    #[serde(rename = "implicit")]
    Implicit,
    #[serde(rename = "crafted")]
    Crafted,
    #[serde(rename = "enchant")]
    Enchant,
    #[serde(rename = "scourge")]
    Scourge,
    #[serde(rename = "necropolis")]
    Necropolis,
    #[serde(rename = "veiled")]
    Veiled,
    #[serde(rename = "fractured")]
    Fractured,
    #[serde(rename = "rune")]
    Augment,
    #[serde(rename = "added-rune")]
    AddedAugment,
    #[serde(rename = "sanctum")]
    Sanctum,
    #[serde(rename = "desecrated")]
    Desecrated,
    #[serde(rename = "skill")]
    Skill,
}

impl ModifierType {
    /// The TS enum value (also the key used in `stat.trade.ids`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pseudo => "pseudo",
            Self::Explicit => "explicit",
            Self::Implicit => "implicit",
            Self::Crafted => "crafted",
            Self::Enchant => "enchant",
            Self::Scourge => "scourge",
            Self::Necropolis => "necropolis",
            Self::Veiled => "veiled",
            Self::Fractured => "fractured",
            Self::Augment => "rune",
            Self::AddedAugment => "added-rune",
            Self::Sanctum => "sanctum",
            Self::Desecrated => "desecrated",
            Self::Skill => "skill",
        }
    }
}

/// `EXPLICIT_MOD_TYPES`
pub fn is_explicit_mod_type(t: ModifierType) -> bool {
    matches!(
        t,
        ModifierType::Explicit
            | ModifierType::Fractured
            | ModifierType::Veiled
            | ModifierType::Desecrated
            | ModifierType::Crafted
            | ModifierType::Sanctum
    )
}

/// `INTERNAL_AUGMENT_TYPES`
pub fn is_internal_augment_type(t: ModifierType) -> bool {
    matches!(t, ModifierType::Augment | ModifierType::AddedAugment)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StatCalculated {
    pub stat: Arc<Stat>,
    #[serde(rename = "type")]
    pub type_: ModifierType,
    pub sources: Vec<StatSource>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StatSource {
    pub modifier: ParsedModifier,
    pub stat: ParsedStat,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contributes: Option<StatRoll>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct StatRoll {
    pub value: f64,
    pub min: f64,
    pub max: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub option: Option<f64>,
}

impl StatRoll {
    pub fn new(value: f64, min: f64, max: f64) -> Self {
        Self {
            value,
            min,
            max,
            option: None,
        }
    }
}

fn types_can_be_grouped(a: ModifierType, b: ModifierType) -> bool {
    if a == b {
        return true;
    }
    is_explicit_mod_type(a) && is_explicit_mod_type(b)
}

fn is_allocates(r: &str) -> bool {
    r == "Allocates #" || r == "Legacy of #"
}

/// `sumStatsByModType`
pub fn sum_stats_by_mod_type(mods: &[ParsedModifier]) -> Vec<StatCalculated> {
    let mut out: Vec<StatCalculated> = Vec::new();

    for mod_a in mods {
        for stat_a in &mod_a.stats {
            let already = out.iter().any(|merged| {
                merged.stat.ref_ == stat_a.stat.ref_
                    && types_can_be_grouped(merged.type_, mod_a.info.type_)
                    // Multiple allocations should not be merged
                    && (!is_allocates(&stat_a.stat.ref_)
                        || merged
                            .sources
                            .iter()
                            .any(|src| src.stat.translation.string == stat_a.translation.string))
            });
            if already {
                continue;
            }
            let mut has_fractured = false;
            let mut sources: Vec<StatSource> = Vec::new();
            for mod_b in mods {
                if types_can_be_grouped(mod_b.info.type_, mod_a.info.type_) {
                    let target = mod_b.stats.iter().find(|stat_b| {
                        stat_b.stat.ref_ == stat_a.stat.ref_
                            && (!is_allocates(&stat_a.stat.ref_)
                                || stat_b.translation.string == stat_a.translation.string)
                    });
                    if let Some(target_stat) = target {
                        if mod_b.info.type_ == ModifierType::Fractured {
                            has_fractured = true;
                        }
                        let incr = apply_incr(&mod_b.info, target_stat);
                        let roll = incr.as_ref().unwrap_or(target_stat).roll.as_ref();
                        sources.push(StatSource {
                            modifier: mod_b.clone(),
                            stat: target_stat.clone(),
                            contributes: roll.map(|r| StatRoll {
                                value: r.value,
                                min: r.min,
                                max: r.max,
                                option: r.option,
                            }),
                        });
                    }
                }
            }
            out.push(StatCalculated {
                stat: stat_a.stat.clone(),
                type_: if has_fractured {
                    ModifierType::Fractured
                } else {
                    mod_a.info.type_
                },
                sources,
            });
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SumMode {
    Sum,
    Max,
    Count,
}

/// `statSourcesTotal`
pub fn stat_sources_total(sources: &[StatSource], mode: SumMode) -> Option<StatRoll> {
    if mode == SumMode::Count {
        let count = sources.len() as f64;
        return Some(StatRoll {
            value: count,
            min: count,
            max: count,
            option: if sources.is_empty() {
                None
            } else {
                sources[0].contributes.and_then(|c| c.option)
            },
        });
    }
    let f = |a: f64, b: f64| {
        if mode == SumMode::Sum {
            a + b
        } else {
            crate::js::max(a, b)
        }
    };
    if sources.len() == 1 {
        return sources[0].contributes;
    }
    let mut sum = StatRoll {
        value: 0.0,
        min: 0.0,
        max: 0.0,
        option: None,
    };
    for s in sources {
        let c = s.contributes.unwrap_or(StatRoll::new(1.0, 1.0, 1.0));
        sum.value = f(sum.value, c.value);
        sum.min = f(sum.min, c.min);
        sum.max = f(sum.max, c.max);
        sum.option = c.option;
    }
    Some(sum)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Translated {
    pub string: String,
    pub negate: bool,
    pub dp: Option<bool>,
}

/// `translateStatWithRoll`
pub fn translate_stat_with_roll(calc: &StatCalculated, roll: Option<&StatRoll>) -> Translated {
    let matchers = &calc.stat.matchers;
    let translation: StatMatcher = match roll {
        None => matchers
            .iter()
            .find(|m| m.value.is_none())
            .or_else(|| matchers.first())
            .cloned()
            .unwrap_or_else(|| StatMatcher::new(format!("BUG_STAT_ID: {}", calc.stat.ref_))),
        Some(roll) => {
            let mut t = if let Some(opt) = roll.option.filter(|o| crate::js::truthy(*o)) {
                matchers.iter().find(|m| m.value == Some(opt))
            } else {
                matchers.iter().find(|m| m.value == Some(roll.value))
            };
            if t.is_none() {
                // TODO (TS): for some stats reduced is better (m.negate === true)
                let sign = |x: f64| {
                    if x.is_nan() {
                        f64::NAN
                    } else if x == 0.0 {
                        x
                    } else {
                        x.signum()
                    }
                };
                let same_sign = sign(roll.min) == sign(roll.max);
                t = if same_sign {
                    matchers.iter().find(|m| {
                        m.value.is_none() && m.negate.unwrap_or(false) == (roll.value < 0.0)
                    })
                } else {
                    matchers
                        .iter()
                        .find(|m| m.value.is_none() && !m.negate.unwrap_or(false))
                };
            }
            if t.is_none() {
                t = matchers.iter().find(|m| m.value.is_none());
            }
            t.cloned()
                .unwrap_or_else(|| StatMatcher::new(format!("BUG_STAT_ID: {}", calc.stat.ref_)))
        }
    };

    let dp = roll.map(|_| {
        calc.stat.dp.unwrap_or(false)
            || calc.sources.iter().any(|s| {
                s.stat.stat.ref_ == calc.stat.ref_ && s.stat.roll.as_ref().is_some_and(|r| r.dp)
            })
    });

    Translated {
        string: translation.string,
        negate: translation.negate.unwrap_or(false),
        dp,
    }
}

/// `modsEqual`
pub fn mods_equal(a: &ParsedModifier, b: &ParsedModifier) -> bool {
    a.stats.len() == b.stats.len()
        && a.info.name == b.info.name
        && a.info.tier == b.info.tier
        && a.info.generation == b.info.generation
        && a.info.type_ == b.info.type_
        && a.stats.iter().enumerate().all(|(i, stat_a)| {
            let sb = &b.stats[i];
            stat_a.stat.ref_ == sb.stat.ref_
                && stat_a.roll.as_ref().map(|r| r.min) == sb.roll.as_ref().map(|r| r.min)
                && stat_a.roll.as_ref().map(|r| r.max) == sb.roll.as_ref().map(|r| r.max)
                && stat_a.roll.as_ref().map(|r| r.value) == sb.roll.as_ref().map(|r| r.value)
        })
}
