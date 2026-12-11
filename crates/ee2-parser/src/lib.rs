#![forbid(unsafe_code)]
//! Clipboard item text parser, a port of `renderer/src/parser`.
//!
//! Entry point: [`parse_clipboard`]. The parsed item serialises to the same JSON
//! shape as the TS `ParsedItem`.

pub mod advanced_mod_desc;
pub mod augment;
pub mod augment_builder;
pub mod calc_base;
pub mod calc_q20;
pub mod error;
pub mod js;
pub mod magic_name;
pub mod modifiers;
pub mod parsed_item;
pub mod parser;
pub mod stat_translations;
pub mod trade_lookup;
pub mod utils;

pub use ee2_data::category::{self as meta, ItemCategory};
pub use error::ParseError;
pub use parsed_item::{
    EditorItem, IncursionRoom, ItemInfluence, ItemRarity, ParsedItem, item_is_modifiable,
};
pub use parser::parse_clipboard;
