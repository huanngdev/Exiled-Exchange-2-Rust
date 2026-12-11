// Port of renderer/src/parser/calc-base.ts
use crate::calc_q20::{
    FlatAndIncreased, calc_flat, calc_increased, calc_prop_base, other_pseudo_stats, quality_stats,
};
use crate::error::ParseError;
use crate::parsed_item::ParsedItem;
use crate::parser::{ArmourOrWeapon, is_armour_or_weapon_or_caster};
use ee2_data::category::{armour, weapon};

/// `recalculateItemProperties`
pub fn recalculate_item_properties(
    new_item: &mut ParsedItem,
    old_item: &ParsedItem,
) -> Result<(), ParseError> {
    let Some(category) = new_item.category.clone() else {
        return Ok(());
    };
    if old_item.category.as_ref() != Some(&category) {
        return Ok(());
    }
    if armour(&category) {
        recalculate_armour_properties(new_item, old_item)?;
    }
    if weapon(&category) {
        recalculate_weapon_properties(new_item, old_item)?;
    }
    Ok(())
}

fn recalc(
    new_item: &ParsedItem,
    old_item: &ParsedItem,
    old_value: Option<f64>,
    refs: &FlatAndIncreased,
    use_quality: bool,
) -> Result<f64, ParseError> {
    let base = calc_base(old_item, old_value, refs, use_quality)?;
    calc_total(base, new_item, refs, use_quality, false)
}

fn recalculate_weapon_properties(
    new_item: &mut ParsedItem,
    old_item: &ParsedItem,
) -> Result<(), ParseError> {
    let v = recalc(
        new_item,
        old_item,
        old_item.weapon_physical,
        &quality_stats::PHYSICAL_DAMAGE,
        true,
    )?;
    new_item.weapon_physical = Some(v);
    let v = recalc(
        new_item,
        old_item,
        old_item.weapon_as,
        &other_pseudo_stats::ATTACK_SPEED,
        false,
    )?;
    new_item.weapon_as = Some(v);
    let v = recalc(
        new_item,
        old_item,
        old_item.weapon_fire,
        &other_pseudo_stats::FIRE_DAMAGE,
        false,
    )?;
    new_item.weapon_fire = Some(v);
    let v = recalc(
        new_item,
        old_item,
        old_item.weapon_cold,
        &other_pseudo_stats::COLD_DAMAGE,
        false,
    )?;
    new_item.weapon_cold = Some(v);
    let v = recalc(
        new_item,
        old_item,
        old_item.weapon_lightning,
        &other_pseudo_stats::LIGHTNING_DAMAGE,
        false,
    )?;
    new_item.weapon_lightning = Some(v);
    let v = recalc(
        new_item,
        old_item,
        old_item.weapon_elemental,
        &other_pseudo_stats::ELEMENTAL_DAMAGE,
        false,
    )?;
    new_item.weapon_elemental = Some(v);
    // other properties
    let v = recalc(
        new_item,
        old_item,
        old_item.weapon_crit,
        &other_pseudo_stats::CRIT_CHANCE,
        true,
    )?;
    new_item.weapon_crit = Some(v);
    let v = recalc(
        new_item,
        old_item,
        old_item.weapon_spirit,
        &other_pseudo_stats::SPIRIT,
        true,
    )?;
    new_item.weapon_spirit = Some(v);
    Ok(())
}

fn truthy(v: Option<f64>) -> bool {
    v.is_some_and(crate::js::truthy)
}

fn recalculate_armour_properties(
    new_item: &mut ParsedItem,
    old_item: &ParsedItem,
) -> Result<(), ParseError> {
    if truthy(new_item.armour_ar) {
        let v = recalc(
            new_item,
            old_item,
            old_item.armour_ar,
            &quality_stats::ARMOUR,
            true,
        )?;
        new_item.armour_ar = Some(v);
    }
    if truthy(new_item.armour_ev) {
        let v = recalc(
            new_item,
            old_item,
            old_item.armour_ev,
            &quality_stats::EVASION,
            true,
        )?;
        new_item.armour_ev = Some(v);
    }
    if truthy(new_item.armour_es) {
        let v = recalc(
            new_item,
            old_item,
            old_item.armour_es,
            &quality_stats::ENERGY_SHIELD,
            true,
        )?;
        new_item.armour_es = Some(v);
    }
    if truthy(new_item.armour_rw) {
        let v = recalc(
            new_item,
            old_item,
            old_item.armour_rw,
            &quality_stats::WARD,
            true,
        )?;
        new_item.armour_rw = Some(v);
    }
    if truthy(new_item.armour_block) {
        let v = recalc(
            new_item,
            old_item,
            old_item.armour_block,
            &other_pseudo_stats::BLOCK,
            true,
        )?;
        new_item.armour_block = Some(v);
    }
    Ok(())
}

/// `applyEleAugment`
pub fn apply_ele_augment(item: &mut ParsedItem, type_: &str, values: &[f64]) {
    match is_armour_or_weapon_or_caster(item.category.as_ref()) {
        None | Some(ArmourOrWeapon::Armour) | Some(ArmourOrWeapon::Caster) => return,
        Some(ArmourOrWeapon::Weapon) => {}
    }
    if values.len() != 2 {
        return;
    }
    let adding = (values[0] + values[1]) / 2.0;
    let add = |slot: &mut Option<f64>| {
        if truthy(*slot) {
            *slot = slot.map(|v| v + adding);
        } else {
            *slot = Some(adding);
        }
    };
    add(&mut item.weapon_elemental);
    match type_ {
        "Glacial Rune" | "Lesser Glacial Rune" | "Greater Glacial Rune" => {
            add(&mut item.weapon_cold)
        }
        "Storm Rune" | "Lesser Storm Rune" | "Greater Storm Rune" => {
            add(&mut item.weapon_lightning)
        }
        "Desert Rune" | "Lesser Desert Rune" | "Greater Desert Rune" => add(&mut item.weapon_fire),
        _ => {}
    }
}

/// `calcBase`
pub fn calc_base(
    item: &ParsedItem,
    in_stat: Option<f64>,
    stat_refs: &FlatAndIncreased,
    use_quality: bool,
) -> Result<f64, ParseError> {
    let (incr, flat, _) = calc_prop_base(stat_refs, item)?;
    Ok(calc_flat(
        in_stat.unwrap_or(0.0),
        incr.value,
        if use_quality {
            item.quality.unwrap_or(0.0)
        } else {
            0.0
        },
        false,
    ) - flat.value)
}

/// `calcTotal`
pub fn calc_total(
    base: f64,
    item: &ParsedItem,
    stat_refs: &FlatAndIncreased,
    use_quality: bool,
    inverted: bool,
) -> Result<f64, ParseError> {
    let (incr, flat, _) = calc_prop_base(stat_refs, item)?;
    Ok(calc_increased(
        base + flat.value,
        incr.value,
        if use_quality {
            item.quality.unwrap_or(0.0)
        } else {
            0.0
        },
        inverted,
    ))
}

/// `calcBaseDamage`
pub fn calc_base_damage(item: &ParsedItem) -> Result<f64, ParseError> {
    if is_armour_or_weapon_or_caster(item.category.as_ref()) != Some(ArmourOrWeapon::Weapon) {
        return Ok(0.0);
    }
    let (incr, flat, _) = calc_prop_base(&quality_stats::PHYSICAL_DAMAGE, item)?;
    Ok(calc_flat(
        item.weapon_physical.unwrap_or(0.0),
        incr.value,
        item.quality.unwrap_or(0.0),
        false,
    ) - flat.value)
}

/// `calcTotalDamage`
pub fn calc_total_damage(item: &ParsedItem, base_damage: f64) -> Result<f64, ParseError> {
    if is_armour_or_weapon_or_caster(item.category.as_ref()) != Some(ArmourOrWeapon::Weapon) {
        return Ok(0.0);
    }
    let (incr, flat, _) = calc_prop_base(&quality_stats::PHYSICAL_DAMAGE, item)?;
    Ok(calc_increased(
        base_damage + flat.value,
        incr.value,
        item.quality.unwrap_or(0.0),
        false,
    ))
}
