//! Parser for the generated `client_strings.js` modules, and the typed
//! `TranslationDict` (port of `TranslationDict` in `assets/data/interfaces.ts`).
//!
//! The file format is tiny and generated:
//!
//! ```js
//! // @ts-check
//! export default {
//!   KEY: 'single quoted string',
//!   ARR: ['a', 'b'],
//!   RE: /^regex(?<g>\d+)$/,
//! };
//! ```

use std::collections::HashMap;

use thiserror::Error;

use crate::js_regex::{JsRegex, JsRegexError};

#[derive(Debug, Error)]
pub enum ClientStringsError {
    #[error("client_strings.js: syntax error at byte {pos}: {msg}")]
    Syntax { pos: usize, msg: String },
    #[error("client_strings.js: missing key {0}")]
    MissingKey(String),
    #[error("client_strings.js: key {key} has wrong type (expected {expected})")]
    WrongType { key: String, expected: &'static str },
    #[error("client_strings.js: key {key}: {source}")]
    Regex {
        key: String,
        #[source]
        source: JsRegexError,
    },
}

/// A value of the generated module.
#[derive(Debug, Clone, PartialEq)]
pub enum RawValue {
    Str(String),
    Array(Vec<String>),
    Regex { source: String, flags: String },
}

struct Lexer<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Lexer<'a> {
    fn err<T>(&self, msg: impl Into<String>) -> Result<T, ClientStringsError> {
        Err(ClientStringsError::Syntax {
            pos: self.pos,
            msg: msg.into(),
        })
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws_and_comments(&mut self) {
        loop {
            match self.peek() {
                Some(b' ' | b'\t' | b'\r' | b'\n') => self.pos += 1,
                Some(b'/') if self.bytes.get(self.pos + 1) == Some(&b'/') => {
                    while let Some(c) = self.peek() {
                        if c == b'\n' {
                            break;
                        }
                        self.pos += 1;
                    }
                }
                Some(b'/') if self.bytes.get(self.pos + 1) == Some(&b'*') => {
                    self.pos += 2;
                    while self.pos < self.bytes.len()
                        && !(self.bytes[self.pos] == b'*'
                            && self.bytes.get(self.pos + 1) == Some(&b'/'))
                    {
                        self.pos += 1;
                    }
                    self.pos = (self.pos + 2).min(self.bytes.len());
                }
                _ => break,
            }
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        if self.peek() == Some(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, c: u8) -> Result<(), ClientStringsError> {
        if self.eat(c) {
            Ok(())
        } else {
            self.err(format!("expected '{}'", c as char))
        }
    }

    fn ident(&mut self) -> Result<&'a str, ClientStringsError> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || c == b'_' || c == b'$' {
                self.pos += 1;
            } else {
                break;
            }
        }
        if start == self.pos {
            return self.err("expected identifier");
        }
        Ok(&self.src[start..self.pos])
    }

    fn string_literal(&mut self) -> Result<String, ClientStringsError> {
        let quote = self.bytes[self.pos];
        self.pos += 1;
        let mut out: Vec<u16> = Vec::new();
        loop {
            let Some(c) = self.src[self.pos..].chars().next() else {
                return self.err("unterminated string");
            };
            self.pos += c.len_utf8();
            if c as u32 == quote as u32 {
                break;
            }
            if c != '\\' {
                let mut buf = [0u16; 2];
                out.extend_from_slice(c.encode_utf16(&mut buf));
                continue;
            }
            let Some(e) = self.src[self.pos..].chars().next() else {
                return self.err("unterminated escape");
            };
            self.pos += e.len_utf8();
            match e {
                'n' => out.push(b'\n' as u16),
                'r' => out.push(b'\r' as u16),
                't' => out.push(b'\t' as u16),
                'b' => out.push(8),
                'f' => out.push(12),
                'v' => out.push(11),
                '0' => out.push(0),
                '\n' => {}
                'x' => {
                    let hex = self.src.get(self.pos..self.pos + 2).unwrap_or("");
                    let Ok(v) = u16::from_str_radix(hex, 16) else {
                        return self.err("bad \\x escape");
                    };
                    self.pos += 2;
                    out.push(v);
                }
                'u' => {
                    if self.peek() == Some(b'{') {
                        let end = self.src[self.pos..].find('}').map(|p| p + self.pos);
                        let Some(end) = end else {
                            return self.err("bad \\u{} escape");
                        };
                        let Ok(v) = u32::from_str_radix(&self.src[self.pos + 1..end], 16) else {
                            return self.err("bad \\u{} escape");
                        };
                        self.pos = end + 1;
                        let Some(ch) = char::from_u32(v) else {
                            return self.err("bad code point");
                        };
                        let mut buf = [0u16; 2];
                        out.extend_from_slice(ch.encode_utf16(&mut buf));
                    } else {
                        let hex = self.src.get(self.pos..self.pos + 4).unwrap_or("");
                        let Ok(v) = u16::from_str_radix(hex, 16) else {
                            return self.err("bad \\u escape");
                        };
                        self.pos += 4;
                        out.push(v);
                    }
                }
                other => {
                    let mut buf = [0u16; 2];
                    out.extend_from_slice(other.encode_utf16(&mut buf));
                }
            }
        }
        Ok(String::from_utf16_lossy(&out))
    }

    fn regex_literal(&mut self) -> Result<RawValue, ClientStringsError> {
        // at '/'
        self.pos += 1;
        let start = self.pos;
        let mut in_class = false;
        loop {
            let Some(c) = self.peek() else {
                return self.err("unterminated regex literal");
            };
            match c {
                b'\\' => self.pos += 2,
                b'[' => {
                    in_class = true;
                    self.pos += 1;
                }
                b']' => {
                    in_class = false;
                    self.pos += 1;
                }
                b'/' if !in_class => break,
                b'\n' => return self.err("newline in regex literal"),
                _ => self.pos += 1,
            }
        }
        let source = self.src[start..self.pos].to_string();
        self.pos += 1;
        let fstart = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.pos += 1;
        }
        Ok(RawValue::Regex {
            source,
            flags: self.src[fstart..self.pos].to_string(),
        })
    }

    fn value(&mut self) -> Result<RawValue, ClientStringsError> {
        match self.peek() {
            Some(b'\'' | b'"') => Ok(RawValue::Str(self.string_literal()?)),
            Some(b'/') => self.regex_literal(),
            Some(b'[') => {
                self.pos += 1;
                let mut items = Vec::new();
                loop {
                    self.skip_ws_and_comments();
                    if self.eat(b']') {
                        break;
                    }
                    if !matches!(self.peek(), Some(b'\'' | b'"')) {
                        return self.err("array items must be string literals");
                    }
                    items.push(self.string_literal()?);
                    self.skip_ws_and_comments();
                    if !self.eat(b',') {
                        self.skip_ws_and_comments();
                        self.expect(b']')?;
                        break;
                    }
                }
                Ok(RawValue::Array(items))
            }
            _ => self.err("unsupported value"),
        }
    }
}

/// Parse a `client_strings.js` module into raw key/value pairs.
pub fn parse_module(src: &str) -> Result<HashMap<String, RawValue>, ClientStringsError> {
    let mut lx = Lexer {
        src,
        bytes: src.as_bytes(),
        pos: 0,
    };
    lx.skip_ws_and_comments();
    for word in ["export", "default"] {
        let id = lx.ident()?;
        if id != word {
            return lx.err(format!("expected `{word}`"));
        }
        lx.skip_ws_and_comments();
    }
    lx.expect(b'{')?;
    let mut map = HashMap::new();
    loop {
        lx.skip_ws_and_comments();
        if lx.eat(b'}') {
            break;
        }
        let key = if matches!(lx.peek(), Some(b'\'' | b'"')) {
            lx.string_literal()?
        } else {
            lx.ident()?.to_string()
        };
        lx.skip_ws_and_comments();
        lx.expect(b':')?;
        lx.skip_ws_and_comments();
        let v = lx.value()?;
        map.insert(key, v);
        lx.skip_ws_and_comments();
        if !lx.eat(b',') {
            lx.skip_ws_and_comments();
            lx.expect(b'}')?;
            break;
        }
    }
    Ok(map)
}

fn take_string(m: &mut HashMap<String, RawValue>, key: &str) -> Result<String, ClientStringsError> {
    match m.remove(key) {
        Some(RawValue::Str(s)) => Ok(s),
        Some(_) => Err(ClientStringsError::WrongType {
            key: key.to_string(),
            expected: "string",
        }),
        None => Err(ClientStringsError::MissingKey(key.to_string())),
    }
}

fn take_array(
    m: &mut HashMap<String, RawValue>,
    key: &str,
) -> Result<Vec<String>, ClientStringsError> {
    match m.remove(key) {
        Some(RawValue::Array(s)) => Ok(s),
        Some(_) => Err(ClientStringsError::WrongType {
            key: key.to_string(),
            expected: "string[]",
        }),
        None => Err(ClientStringsError::MissingKey(key.to_string())),
    }
}

fn take_regex(m: &mut HashMap<String, RawValue>, key: &str) -> Result<JsRegex, ClientStringsError> {
    match m.remove(key) {
        Some(RawValue::Regex { source, flags }) => {
            JsRegex::new(&source, &flags).map_err(|source| ClientStringsError::Regex {
                key: key.to_string(),
                source,
            })
        }
        Some(_) => Err(ClientStringsError::WrongType {
            key: key.to_string(),
            expected: "RegExp",
        }),
        None => Err(ClientStringsError::MissingKey(key.to_string())),
    }
}

macro_rules! client_strings {
    (
        strings: { $($sk:ident => $sf:ident,)* },
        arrays: { $($ak:ident => $af:ident,)* },
        regexes: { $($rk:ident => $rf:ident,)* },
    ) => {
        /// Port of `TranslationDict`. Field `FOO_BAR` of TS is `foo_bar` here.
        #[derive(Debug, Clone)]
        pub struct ClientStrings {
            $(pub $sf: String,)*
            $(pub $af: Vec<String>,)*
            $(pub $rf: JsRegex,)*
        }

        impl ClientStrings {
            fn from_raw(mut m: HashMap<String, RawValue>) -> Result<Self, ClientStringsError> {
                Ok(Self {
                    $($sf: take_string(&mut m, stringify!($sk))?,)*
                    $($af: take_array(&mut m, stringify!($ak))?,)*
                    $($rf: take_regex(&mut m, stringify!($rk))?,)*
                })
            }
        }
    };
}

client_strings! {
    strings: {
        RARITY_NORMAL => rarity_normal,
        RARITY_MAGIC => rarity_magic,
        RARITY_RARE => rarity_rare,
        RARITY_UNIQUE => rarity_unique,
        RARITY_GEM => rarity_gem,
        RARITY_CURRENCY => rarity_currency,
        RARITY_DIVCARD => rarity_divcard,
        RARITY_QUEST => rarity_quest,
        MAP_TIER => map_tier,
        RARITY => rarity,
        ITEM_CLASS => item_class,
        ITEM_LEVEL => item_level,
        CORPSE_LEVEL => corpse_level,
        TALISMAN_TIER => talisman_tier,
        GEM_LEVEL => gem_level,
        STACK_SIZE => stack_size,
        SOCKETS => sockets,
        QUALITY => quality,
        PHYSICAL_DAMAGE => physical_damage,
        ELEMENTAL_DAMAGE => elemental_damage,
        CRIT_CHANCE => crit_chance,
        ATTACK_SPEED => attack_speed,
        ARMOUR => armour,
        EVASION => evasion,
        ENERGY_SHIELD => energy_shield,
        RUNIC_WARD => runic_ward,
        BLOCK_CHANCE => block_chance,
        CORRUPTED => corrupted,
        INFLUENCE_SHAPER => influence_shaper,
        INFLUENCE_ELDER => influence_elder,
        INFLUENCE_CRUSADER => influence_crusader,
        INFLUENCE_HUNTER => influence_hunter,
        INFLUENCE_REDEEMER => influence_redeemer,
        INFLUENCE_WARLORD => influence_warlord,
        SECTION_SYNTHESISED => section_synthesised,
        VEILED_PREFIX => veiled_prefix,
        VEILED_SUFFIX => veiled_suffix,
        METAMORPH_HELP => metamorph_help,
        BEAST_HELP => beast_help,
        VOIDSTONE_HELP => voidstone_help,
        CANNOT_USE_ITEM => cannot_use_item,
        AREA_LEVEL => area_level,
        HEIST_WINGS_REVEALED => heist_wings_revealed,
        HEIST_TARGET => heist_target,
        HEIST_BLUEPRINT_ENCHANTS => heist_blueprint_enchants,
        HEIST_BLUEPRINT_TRINKETS => heist_blueprint_trinkets,
        HEIST_BLUEPRINT_GEMS => heist_blueprint_gems,
        HEIST_BLUEPRINT_REPLICAS => heist_blueprint_replicas,
        MIRRORED => mirrored,
        PREFIX_MODIFIER => prefix_modifier,
        SUFFIX_MODIFIER => suffix_modifier,
        CRAFTED_MODIFIER => crafted_modifier,
        FRACTURED_MODIFIER => fractured_modifier,
        DESECRATED_MODIFIER => desecrated_modifier,
        UNSCALABLE_VALUE => unscalable_value,
        CORRUPTED_IMPLICIT => corrupted_implicit,
        INCURSION_OPEN => incursion_open,
        INCURSION_OBSTRUCTED => incursion_obstructed,
        ELDRITCH_MOD_R1 => eldritch_mod_r1,
        ELDRITCH_MOD_R2 => eldritch_mod_r2,
        ELDRITCH_MOD_R3 => eldritch_mod_r3,
        ELDRITCH_MOD_R4 => eldritch_mod_r4,
        ELDRITCH_MOD_R5 => eldritch_mod_r5,
        ELDRITCH_MOD_R6 => eldritch_mod_r6,
        SENTINEL_CHARGE => sentinel_charge,
        FOIL_UNIQUE => foil_unique,
        UNMODIFIABLE => unmodifiable,
        REQUIREMENTS => requirements,
        REQUIRES => requires,
        CHARM_SLOTS => charm_slots,
        BASE_SPIRIT => base_spirit,
        LIFE_TAG => life_tag,
        MANA_TAG => mana_tag,
        ARMOUR_TAG => armour_tag,
        EVASION_TAG => evasion_tag,
        ENERGY_SHIELD_TAG => energy_shield_tag,
        PHYSICAL_TAG => physical_tag,
        FIRE_TAG => fire_tag,
        COLD_TAG => cold_tag,
        LIGHTNING_TAG => lightning_tag,
        CHAOS_TAG => chaos_tag,
        ATTACK_TAG => attack_tag,
        CASTER_TAG => caster_tag,
        SPEED_TAG => speed_tag,
        ATTRIBUTE_TAG => attribute_tag,
        MINION_TAG => minion_tag,
        FIRE_DAMAGE => fire_damage,
        LIGHTNING_DAMAGE => lightning_damage,
        COLD_DAMAGE => cold_damage,
        PRICE_NOTE => price_note,
        WAYSTONE_TIER => waystone_tier,
        WAYSTONE_REVIVES => waystone_revives,
        WAYSTONE_PACK_SIZE => waystone_pack_size,
        WAYSTONE_MAGIC_MONSTERS => waystone_magic_monsters,
        WAYSTONE_RARE_MONSTERS => waystone_rare_monsters,
        WAYSTONE_DROP_CHANCE => waystone_drop_chance,
        WAYSTONE_RARITY => waystone_rarity,
        WAYSTONE_MONSTER_RARITY => waystone_monster_rarity,
        WAYSTONE_EFFECTIVENESS => waystone_effectiveness,
        TIMELESS_RADIUS => timeless_radius,
        TIMELESS_SMALL_PASSIVES => timeless_small_passives,
        TIMELESS_NOTABLE_PASSIVES => timeless_notable_passives,
        GRANTS_SKILL => grants_skill,
        RELOAD_SPEED => reload_speed,
        FRACTURED_ITEM => fractured_item,
        SANCTIFIED => sanctified,
        HYPHEN => hyphen,
        DOUBLE_CORRUPTED => double_corrupted,
        IMPLICIT_MODIFIER => implicit_modifier,
        ENCHANT_MODIFIER => enchant_modifier,
        CORRUPTED_MODIFIER => corrupted_modifier,
        UNIQUE_MODIFIER => unique_modifier,
        VAAL_UNIQUE_MODIFIER => vaal_unique_modifier,
        TRIAL_COUNT => trial_count,
        ULTIMATUM_VICTORIOUS => ultimatum_victorious,
        ULTIMATUM_COWARDLY => ultimatum_cowardly,
        ULTIMATUM_DEADLY => ultimatum_deadly,
    },
    arrays: {
        SHAPER_MODS => shaper_mods,
        ELDER_MODS => elder_mods,
        CRUSADER_MODS => crusader_mods,
        HUNTER_MODS => hunter_mods,
        REDEEMER_MODS => redeemer_mods,
        WARLORD_MODS => warlord_mods,
        DELVE_MODS => delve_mods,
        VEILED_MODS => veiled_mods,
        INCURSION_MODS => incursion_mods,
    },
    regexes: {
        UNIDENTIFIED => unidentified,
        ITEM_SUPERIOR => item_superior,
        ITEM_EXCEPTIONAL => item_exceptional,
        MAP_BLIGHTED => map_blighted,
        MAP_BLIGHT_RAVAGED => map_blight_ravaged,
        ITEM_SYNTHESISED => item_synthesised,
        FLASK_CHARGES => flask_charges,
        METAMORPH_BRAIN => metamorph_brain,
        METAMORPH_EYE => metamorph_eye,
        METAMORPH_LUNG => metamorph_lung,
        METAMORPH_HEART => metamorph_heart,
        METAMORPH_LIVER => metamorph_liver,
        QUALITY_ANOMALOUS => quality_anomalous,
        QUALITY_DIVERGENT => quality_divergent,
        QUALITY_PHANTASMAL => quality_phantasmal,
        MODIFIER_LINE => modifier_line,
        MODIFIER_INCREASED => modifier_increased,
        EATER_IMPLICIT => eater_implicit,
        EXARCH_IMPLICIT => exarch_implicit,
        CHAT_SYSTEM => chat_system,
        CHAT_TRADE => chat_trade,
        CHAT_GLOBAL => chat_global,
        CHAT_PARTY => chat_party,
        CHAT_GUILD => chat_guild,
        CHAT_WHISPER_TO => chat_whisper_to,
        CHAT_WHISPER_FROM => chat_whisper_from,
        CHAT_WEBTRADE_GEM => chat_webtrade_gem,
        LOG_LEVEL_UP => log_level_up,
        LOG_ZONE_GEN => log_zone_gen,
        REQUIRES_LINE => requires_line,
    },
}

impl ClientStrings {
    /// Parse the text of a `client_strings.js` file.
    pub fn parse(src: &str) -> Result<Self, ClientStringsError> {
        Self::from_raw(parse_module(src)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexer_handles_escapes_and_regex() {
        let src = r#"// @ts-check
export default {
  A: 'it\'s',
  // [Array]
  B: ['x', 'y\\z', ],
  C: /^a\/b[/]\d$/,
  D: "q\u00e9\n",
};
"#;
        let m = parse_module(src).unwrap();
        assert_eq!(m["A"], RawValue::Str("it's".into()));
        assert_eq!(m["B"], RawValue::Array(vec!["x".into(), "y\\z".into()]));
        assert_eq!(
            m["C"],
            RawValue::Regex {
                source: r"^a\/b[/]\d$".into(),
                flags: String::new()
            }
        );
        assert_eq!(m["D"], RawValue::Str("q\u{e9}\n".into()));
    }
}
