// Port of renderer/src/parser/calc-q20.ts
use crate::error::ParseError;
use crate::js;
use crate::modifiers::{StatRoll, StatSource, SumMode, stat_sources_total};
use crate::parsed_item::{ParsedItem, item_is_modifiable};

#[derive(Debug, Clone, Copy)]
pub struct FlatAndIncreased {
    pub flat: &'static [&'static str],
    pub incr: &'static [&'static str],
}

/// `QUALITY_STATS`
pub mod quality_stats {
    use super::FlatAndIncreased;

    pub const ARMOUR: FlatAndIncreased = FlatAndIncreased {
        flat: &["# to Armour"],
        incr: &[
            "#% increased Armour",
            "#% increased Armour and Energy Shield",
            "#% increased Armour and Evasion",
            "#% increased Armour, Evasion and Energy Shield",
        ],
    };
    pub const EVASION: FlatAndIncreased = FlatAndIncreased {
        flat: &["# to Evasion Rating"],
        incr: &[
            "#% increased Evasion Rating",
            "#% increased Armour and Evasion",
            "#% increased Evasion and Energy Shield",
            "#% increased Armour, Evasion and Energy Shield",
        ],
    };
    pub const ENERGY_SHIELD: FlatAndIncreased = FlatAndIncreased {
        flat: &["# to maximum Energy Shield"],
        incr: &[
            "#% increased Energy Shield",
            "#% increased Armour and Energy Shield",
            "#% increased Evasion and Energy Shield",
            "#% increased Armour, Evasion and Energy Shield",
        ],
    };
    pub const PHYSICAL_DAMAGE: FlatAndIncreased = FlatAndIncreased {
        flat: &["Adds # to # Physical Damage"],
        incr: &["#% increased Physical Damage"],
    };
    pub const WARD: FlatAndIncreased = FlatAndIncreased {
        flat: &["# to maximum Runic Ward"],
        incr: &["#% increased Runic Ward"],
    };
}

/// `OTHER_PSEUDO_STATS`
pub mod other_pseudo_stats {
    use super::FlatAndIncreased;

    pub const ATTACK_SPEED: FlatAndIncreased = FlatAndIncreased {
        flat: &[],
        incr: &["#% increased Attack Speed"],
    };
    pub const FIRE_DAMAGE: FlatAndIncreased = FlatAndIncreased {
        flat: &["Adds # to # Fire Damage"],
        incr: &[],
    };
    pub const COLD_DAMAGE: FlatAndIncreased = FlatAndIncreased {
        flat: &["Adds # to # Cold Damage"],
        incr: &[],
    };
    pub const LIGHTNING_DAMAGE: FlatAndIncreased = FlatAndIncreased {
        flat: &["Adds # to # Lightning Damage"],
        incr: &[],
    };
    pub const ELEMENTAL_DAMAGE: FlatAndIncreased = FlatAndIncreased {
        flat: &[
            "Adds # to # Fire Damage",
            "Adds # to # Cold Damage",
            "Adds # to # Lightning Damage",
        ],
        incr: &[],
    };
    pub const CRIT_CHANCE: FlatAndIncreased = FlatAndIncreased {
        flat: &["#% to Critical Hit Chance"],
        incr: &["#% increased Critical Hit Chance"],
    };
    pub const RELOAD_SPEED: FlatAndIncreased = FlatAndIncreased {
        flat: &[],
        incr: &["#% increased Attack Speed"],
    };
    pub const SPIRIT: FlatAndIncreased = FlatAndIncreased {
        flat: &["# to Spirit"],
        incr: &["#% increased Spirit"],
    };
    pub const BLOCK: FlatAndIncreased = FlatAndIncreased {
        flat: &[],
        incr: &["#% increased Block chance"],
    };
}

pub struct PropResult {
    pub roll: StatRoll,
    pub sources: Vec<StatSource>,
}

/// `propAt20Quality`
pub fn prop_at_20_quality(
    total: f64,
    stat_refs: &FlatAndIncreased,
    item: &ParsedItem,
) -> Result<PropResult, ParseError> {
    let (incr, flat, sources) = calc_prop_base(stat_refs, item)?;
    let base = calc_flat(total, incr.value, item.quality.unwrap_or(0.0), false) - flat.value;
    let quality = if item_is_modifiable(item) {
        js::max(20.0, item.quality.unwrap_or(0.0))
    } else {
        item.quality.unwrap_or(0.0)
    };
    Ok(PropResult {
        roll: StatRoll::new(
            calc_increased(base + flat.value, incr.value, quality, false),
            calc_increased(base + flat.min, incr.min, quality, false),
            calc_increased(base + flat.max, incr.max, quality, false),
        ),
        sources: sources
            .into_iter()
            .map(|mut s| {
                s.contributes = None;
                s
            })
            .collect(),
    })
}

/// `calcPropBounds`
pub fn calc_prop_bounds(
    total: f64,
    stat_refs: &FlatAndIncreased,
    item: &ParsedItem,
    inverted: bool,
) -> Result<PropResult, ParseError> {
    let (incr, flat, sources) = calc_prop_base(stat_refs, item)?;
    let base = calc_flat(total, incr.value, 0.0, inverted) - flat.value;
    let roll = StatRoll::new(
        calc_increased(base + flat.value, incr.value, 0.0, inverted),
        calc_increased(base + flat.min, incr.min, 0.0, inverted),
        calc_increased(base + flat.max, incr.max, 0.0, inverted),
    );
    let sources = if !stat_refs.incr.is_empty() && !stat_refs.flat.is_empty() {
        sources
            .into_iter()
            .map(|mut s| {
                s.contributes = None;
                s
            })
            .collect()
    } else if !stat_refs.incr.is_empty() {
        let mut out = Vec::with_capacity(sources.len());
        for mut s in sources {
            // `source.contributes!`: TypeError if undefined
            let c = s.contributes.ok_or(ParseError::ParseError)?;
            s.contributes = Some(StatRoll::new(
                (base * c.value) / 100.0,
                (base * c.min) / 100.0,
                (base * c.max) / 100.0,
            ));
            out.push(s);
        }
        out
    } else {
        sources
    };
    Ok(PropResult { roll, sources })
}

/// `calcPropPercentile`
pub fn calc_prop_percentile(
    total: f64,
    bounds: [f64; 2],
    stat_refs: &FlatAndIncreased,
    item: &ParsedItem,
) -> Result<f64, ParseError> {
    let (incr, flat, _) = calc_prop_base(stat_refs, item)?;
    let roll = calc_flat(total, incr.value, item.quality.unwrap_or(0.0), false) - flat.value;
    let [min, max] = bounds;
    let result = js::round(((roll - min) / (max - min)) * 100.0);
    Ok(js::min(js::max(result, 0.0), 100.0))
}

/// `calcPropBase`: `(incr, flat, sources)`
pub fn calc_prop_base(
    stat_refs: &FlatAndIncreased,
    item: &ParsedItem,
) -> Result<(StatRoll, StatRoll, Vec<StatSource>), ParseError> {
    let mut incr = StatRoll::new(0.0, 0.0, 0.0);
    let mut flat = StatRoll::new(0.0, 0.0, 0.0);
    let mut sources: Vec<StatSource> = Vec::new();

    for calc in &item.stats_by_type {
        let total = if stat_refs.flat.contains(&calc.stat.ref_.as_str()) {
            &mut flat
        } else if stat_refs.incr.contains(&calc.stat.ref_.as_str()) {
            &mut incr
        } else {
            continue;
        };
        // `statSourcesTotal(calc.sources)!` then `roll.value`: TypeError when undefined
        let roll = stat_sources_total(&calc.sources, SumMode::Sum).ok_or(ParseError::ParseError)?;
        total.value += roll.value;
        total.min += roll.min;
        total.max += roll.max;
        sources.extend(calc.sources.iter().cloned());
    }

    Ok((incr, flat, sources))
}

/// `calcFlat`
pub fn calc_flat(total: f64, incr_pct: f64, more_pct: f64, inverted: bool) -> f64 {
    if inverted {
        return calc_increased(total, incr_pct, more_pct, false);
    }
    total / (1.0 + more_pct / 100.0) / (1.0 + incr_pct / 100.0)
}

/// `calcIncreased`
pub fn calc_increased(flat: f64, incr_pct: f64, more_pct: f64, inverted: bool) -> f64 {
    if inverted {
        return calc_flat(flat, incr_pct, more_pct, false);
    }
    flat * (1.0 + incr_pct / 100.0) * (1.0 + more_pct / 100.0)
}
