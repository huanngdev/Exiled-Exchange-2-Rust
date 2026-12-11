// Port of renderer/src/parser/meta.ts (ItemCategory and category sets)
//! `ItemCategory` and the category groups of `parser/meta.ts`.
//!
//! The data files contain categories (e.g. `SoulCore`, `Idol`) that are not part
//! of the TS enum, so unknown strings are preserved in [`ItemCategory::Other`].

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

macro_rules! item_categories {
    ($($variant:ident => $text:literal,)*) => {
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        pub enum ItemCategory {
            $($variant,)*
            /// A category string that is not a member of the TS `ItemCategory` enum.
            Other(String),
        }

        impl ItemCategory {
            pub fn as_str(&self) -> &str {
                match self {
                    $(Self::$variant => $text,)*
                    Self::Other(s) => s,
                }
            }

            pub fn from_str_lossless(s: &str) -> Self {
                match s {
                    $($text => Self::$variant,)*
                    other => Self::Other(other.to_string()),
                }
            }
        }
    };
}

item_categories! {
    Unknown => "Unknown",
    Map => "Map",
    CapturedBeast => "Captured Beast",
    MetamorphSample => "Metamorph Sample",
    Helmet => "Helmet",
    BodyArmour => "Body Armour",
    Gloves => "Gloves",
    Boots => "Boots",
    Shield => "Shield",
    Amulet => "Amulet",
    Belt => "Belt",
    Ring => "Ring",
    Flask => "Flask",
    AbyssJewel => "Abyss Jewel",
    Jewel => "Jewel",
    Quiver => "Quiver",
    Claw => "Claw",
    Bow => "Bow",
    Sceptre => "Sceptre",
    Wand => "Wand",
    FishingRod => "Fishing Rod",
    Staff => "Staff",
    Warstaff => "Warstaff",
    Dagger => "Dagger",
    RuneDagger => "Rune Dagger",
    OneHandedAxe => "One Hand Axe",
    TwoHandedAxe => "Two Hand Axe",
    OneHandedMace => "One Hand Mace",
    TwoHandedMace => "Two Hand Mace",
    OneHandedSword => "One Hand Sword",
    TwoHandedSword => "Two Hand Sword",
    ClusterJewel => "Cluster Jewel",
    HeistBlueprint => "Heist Blueprint",
    HeistContract => "Heist Contract",
    HeistTool => "Heist Tool",
    HeistBrooch => "Heist Brooch",
    HeistGear => "Heist Gear",
    HeistCloak => "Heist Cloak",
    Trinket => "Trinket",
    Invitation => "Invitation",
    Gem => "Gem",
    Currency => "Currency",
    DivinationCard => "Divination Card",
    Voidstone => "Voidstone",
    Sentinel => "Sentinel",
    MemoryLine => "Memory Line",
    SanctumRelic => "Sanctum Relic",
    Tincture => "Tincture",
    Charm => "Charm",
    Crossbow => "Crossbow",
    SkillGem => "Skill Gem",
    SupportGem => "Support Gem",
    MetaGem => "Meta Gem",
    UncutGem => "UncutSkillGem",
    Focus => "Focus",
    Waystone => "Waystone",
    Relic => "Relic",
    Tablet => "TowerAugment",
    Spear => "Spear",
    Flail => "Flail",
    Buckler => "Buckler",
    MapFragment => "MapFragment",
    Talisman => "Talisman",
    Augment => "Augment",
    Wombgift => "BrequelFruit",
}

impl fmt::Display for ItemCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for ItemCategory {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ItemCategory {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Ok(Self::from_str_lossless(&s))
    }
}

use ItemCategory as C;

pub fn weapon_one_handed_melee(c: &C) -> bool {
    matches!(
        c,
        C::OneHandedAxe
            | C::OneHandedMace
            | C::OneHandedSword
            | C::Claw
            | C::Dagger
            | C::RuneDagger
            | C::Spear
            | C::Flail
    )
}

pub fn weapon_one_handed(c: &C) -> bool {
    matches!(c, C::Sceptre | C::Wand) || weapon_one_handed_melee(c)
}

pub fn weapon_two_handed_melee(c: &C) -> bool {
    matches!(
        c,
        C::TwoHandedAxe | C::TwoHandedMace | C::TwoHandedSword | C::Warstaff | C::Talisman
    )
}

pub fn martial_weapon(c: &C) -> bool {
    matches!(c, C::Bow | C::Crossbow) || weapon_one_handed_melee(c) || weapon_two_handed_melee(c)
}

pub fn weapon(c: &C) -> bool {
    matches!(c, C::Staff | C::FishingRod) || weapon_one_handed(c) || martial_weapon(c)
}

pub fn armour(c: &C) -> bool {
    matches!(
        c,
        C::BodyArmour | C::Boots | C::Gloves | C::Helmet | C::Shield | C::Focus | C::Buckler
    )
}

pub fn accessory(c: &C) -> bool {
    matches!(c, C::Amulet | C::Belt | C::Ring | C::Trinket)
}

pub fn grants_real_skill(c: &C) -> bool {
    matches!(c, C::Staff | C::Wand | C::Sceptre)
}

pub fn grants_skill(c: &C) -> bool {
    grants_real_skill(c) || matches!(c, C::Spear | C::Shield | C::Buckler)
}

/// `GEM` set of meta.ts.
pub fn is_gem(c: &C) -> bool {
    matches!(c, C::Gem | C::MetaGem | C::SupportGem)
}
