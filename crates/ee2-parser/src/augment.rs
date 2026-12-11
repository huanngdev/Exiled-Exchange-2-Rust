// Port of renderer/src/web/price-check/item-editor/augment.ts (useAugment)
use ee2_data::GameData;

use crate::advanced_mod_desc::{ModifierInfo, ParsedModifier};
use crate::calc_base::recalculate_item_properties;
use crate::error::ParseError;
use crate::modifiers::{ModifierType, is_internal_augment_type, sum_stats_by_mod_type};
use crate::parsed_item::{EditorItem, ParsedItem};
use crate::parser::parse_stats_from_mod;

/// `useAugment`: puts `augment` in socket `index` and recalculates the item.
pub fn use_augment(
    item: &mut ParsedItem,
    augment: &EditorItem,
    index: usize,
    data: &GameData,
) -> Result<(), ParseError> {
    // "Augment index out of bounds"
    match &item.augment_sockets {
        Some(s) if s.augments.len() >= index => {}
        _ => return Err(ParseError::ParseError),
    }

    // deep copy
    let old_item = item.clone();

    // remove old augment stats from item
    item.new_mods
        .retain(|m| !is_internal_augment_type(m.info.type_));
    item.stats_by_type
        .retain(|s| !is_internal_augment_type(s.type_));

    // add augment
    let sockets = item
        .augment_sockets
        .as_mut()
        .ok_or(ParseError::ParseError)?;
    if index == sockets.augments.len() {
        sockets.augments.push(Some(augment.clone()));
    } else {
        sockets.augments[index] = Some(augment.clone());
    }
    // add augment stat to item
    let augments = sockets.augments.clone();
    for this_augment in augments.iter().flatten() {
        let mod_info = ModifierInfo::new(
            // need to keep pre-existing ones marked as non-added
            if this_augment.existing == Some(true) {
                ModifierType::Augment
            } else {
                ModifierType::AddedAugment
            },
        );
        let lines: Vec<String> = this_augment
            .display_string
            .split('\n')
            .map(str::to_string)
            .collect();
        parse_stats_from_mod(
            &lines,
            item,
            ParsedModifier {
                info: mod_info,
                stats: Vec::new(),
            },
            if this_augment.existing == Some(true) {
                None
            } else {
                Some(&this_augment.base_item)
            },
            data,
        )?;
    }
    item.stats_by_type = sum_stats_by_mod_type(&item.new_mods);

    // augment now added to item, yay
    // need to fix the filters now

    recalculate_item_properties(item, &old_item)
}
