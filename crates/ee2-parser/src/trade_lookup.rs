// Port of TRADE_ITEM_BY_REF (renderer/src/assets/data/index.ts, loadTradeData)
use ee2_data::category::is_gem;
use ee2_data::{BaseType, Craftable, GameData, ItemCategory, Namespace, UniqueInfo};

use crate::parsed_item::ItemRarity;

#[derive(Debug, Default, Clone, Copy)]
pub struct TradeItemQuery<'a> {
    pub base_type: Option<&'a str>,
    pub name: Option<&'a str>,
    pub rarity: Option<ItemRarity>,
    pub category: Option<&'a ItemCategory>,
}

/// `TRADE_ITEM_BY_REF`: builds a synthetic `BaseType` for items that exist on the
/// trade site but not in the local data. Returns `None` when no trade data is loaded.
pub fn trade_item_by_ref(
    data: &GameData,
    query: TradeItemQuery<'_>,
    force_craftable: bool,
) -> Option<Vec<BaseType>> {
    let trade = data.trade.as_ref()?;
    let TradeItemQuery {
        base_type,
        name,
        rarity,
        category,
    } = query;
    let name_nonempty = name.filter(|n| !n.is_empty());
    let base_type_truthy = base_type.filter(|b| !b.is_empty());

    let base: Option<BaseType> = if category.is_some_and(is_gem) {
        name_nonempty.filter(|n| trade.has_item(n)).map(|n| {
            let mut b = BaseType::simple(Namespace::Gem, n, n);
            b.gem = Some(ee2_data::GemInfo::default());
            b
        })
    } else if rarity == Some(ItemRarity::Unique) {
        name_nonempty
            .filter(|n| trade.has_item(&format!("{n} {}", base_type.unwrap_or("undefined"))))
            .map(|n| {
                let mut b = BaseType::simple(Namespace::Unique, n, n);
                b.unique = Some(UniqueInfo {
                    base: base_type.unwrap_or_default().to_string(),
                    fixed_stats: None,
                });
                b
            })
    } else if base_type_truthy.is_none() {
        name_nonempty.filter(|n| trade.has_item(n)).map(|n| {
            let craftable = if let Some(c) = category {
                Some(Craftable {
                    category: c.clone(),
                    corrupted: None,
                    unique_only: None,
                })
            } else if force_craftable {
                Some(Craftable {
                    category: ItemCategory::from_str_lossless(n),
                    corrupted: None,
                    unique_only: None,
                })
            } else {
                None
            };
            let mut b = BaseType::simple(Namespace::Item, n, n);
            b.craftable = craftable;
            b
        })
    } else {
        base_type_truthy.filter(|b| trade.has_item(b)).map(|b| {
            let mut item = BaseType::simple(Namespace::Item, b, b);
            item.craftable = Some(Craftable {
                category: ItemCategory::Unknown,
                corrupted: None,
                unique_only: None,
            });
            item
        })
    };
    base.map(|b| vec![b])
}
