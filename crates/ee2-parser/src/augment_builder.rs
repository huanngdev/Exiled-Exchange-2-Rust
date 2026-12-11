// Port of renderer/src/parser/augment-builder.ts
use ee2_data::category::{armour, martial_weapon};
use ee2_data::{AugmentLineData, BaseType, GameData, ItemCategory, Namespace};

use crate::parsed_item::{EditorItem, ParsedItem};
use crate::parser::replace_hash_with_values;

/// `selectAugmentEffectByItemCategory`
pub fn select_augment_effect_by_item_category(
    category: &ItemCategory,
    rune: Option<&Vec<AugmentLineData>>,
) -> Option<Vec<AugmentLineData>> {
    let rune = rune?;
    Some(
        rune.iter()
            .filter(|r| r.categories.contains(category))
            .cloned()
            .collect(),
    )
}

/// `buildEditorItems`
pub fn build_editor_items(
    augments: &[BaseType],
    category: &ItemCategory,
    existing: bool,
) -> Vec<EditorItem> {
    augments
        .iter()
        .filter_map(|augment| {
            let effect =
                select_augment_effect_by_item_category(category, augment.augment.as_ref())?;
            if effect.is_empty() {
                return None;
            }
            Some(build_editor_item(augment, effect, existing))
        })
        .collect()
}

fn zip_hash_and_values(strings: &[String], values: &[Vec<f64>]) -> String {
    // if each value array is not the same, return empty
    if !values
        .iter()
        .all(|v| v.len() == values[0].len() && v.iter().zip(values[0].iter()).all(|(a, b)| a == b))
    {
        return "ve(shouldn't see this)".to_string();
    }
    let mut value_generator = values[0].iter();
    strings
        .iter()
        .map(|s| {
            let replace_count = s.matches('#').count();
            let values_to_add: Vec<f64> = (0..replace_count)
                .map(|_| value_generator.next().copied().unwrap_or(0.0))
                .collect();
            replace_hash_with_values(s, &values_to_add)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn build_editor_item(
    augment: &BaseType,
    stats: Vec<AugmentLineData>,
    existing: bool,
) -> EditorItem {
    let strings: Vec<String> = stats.iter().map(|s| s.string.clone()).collect();
    let values: Vec<Vec<f64>> = stats.iter().map(|s| s.values.clone()).collect();
    EditorItem {
        existing: existing.then_some(true),
        socket_bound: None,
        name: augment.name.clone(),
        ref_name: augment.ref_name.clone(),
        icon: augment.icon.clone(),
        display_string: zip_hash_and_values(&strings, &values),
        stats,
        base_item: augment.clone(),
    }
}

/// `getSavedAugments`
pub fn get_saved_augments(item: &ParsedItem, data: &GameData) -> Vec<Option<BaseType>> {
    if item.augment_sockets.is_none() {
        return Vec::new();
    }
    let lookup = &data.settings.saved_augments;
    let non_empty = |k: &str| lookup.get(k).filter(|v| !v.is_empty());

    let mut ref_names: &[Option<String>] = &[];
    if let Some(v) = item.category.as_ref().and_then(|c| non_empty(c.as_str())) {
        ref_names = v;
    } else if item.category.as_ref().is_some_and(martial_weapon)
        && non_empty("martialWeapon").is_some()
    {
        ref_names = non_empty("martialWeapon").map_or(&[], |v| v);
    } else if matches!(
        item.category,
        Some(ItemCategory::Wand | ItemCategory::Staff)
    ) && non_empty("casterWeapon").is_some()
    {
        ref_names = non_empty("casterWeapon").map_or(&[], |v| v);
    } else if item.category.as_ref().is_some_and(armour) && non_empty("armour").is_some() {
        ref_names = non_empty("armour").map_or(&[], |v| v);
    } else if let Some(v) = non_empty("all") {
        ref_names = v;
    }

    ref_names
        .iter()
        .map(|ref_name| {
            let name = ref_name.as_ref().filter(|n| !n.is_empty())?;
            data.item_by_ref(Namespace::Item, name)?.first().cloned()
        })
        .collect()
}
