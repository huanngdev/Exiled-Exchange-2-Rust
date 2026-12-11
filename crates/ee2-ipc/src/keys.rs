// Port of ipc/KeyToCode.ts
//! Hotkey names <-> Windows virtual-key codes, and the `"Ctrl + Shift + D"`
//! string format used in the config file.
//!
//! VK codes are plain `u16` constants so this module stays platform-independent.

use thiserror::Error;

pub const VK_SHIFT: u16 = 16;
pub const VK_CONTROL: u16 = 17;
pub const VK_MENU: u16 = 18;

/// `KeyToCode` from the TS source: key name -> virtual-key code.
/// Order matches the TS object (it matters for nothing but diffing).
pub static KEY_TO_CODE: &[(&str, u16)] = &[
    ("Backspace", 8),
    ("Tab", 9),
    ("Enter", 13),
    ("Shift", 16),
    ("Ctrl", 17),
    ("Alt", 18),
    ("CapsLock", 20),
    ("Escape", 27),
    ("Space", 32),
    ("PageUp", 33),
    ("PageDown", 34),
    ("End", 35),
    ("Home", 36),
    ("ArrowLeft", 37),
    ("ArrowUp", 38),
    ("ArrowRight", 39),
    ("ArrowDown", 40),
    ("Insert", 45),
    ("Delete", 46),
    ("0", 48),
    ("1", 49),
    ("2", 50),
    ("3", 51),
    ("4", 52),
    ("5", 53),
    ("6", 54),
    ("7", 55),
    ("8", 56),
    ("9", 57),
    ("A", 65),
    ("B", 66),
    ("C", 67),
    ("D", 68),
    ("E", 69),
    ("F", 70),
    ("G", 71),
    ("H", 72),
    ("I", 73),
    ("J", 74),
    ("K", 75),
    ("L", 76),
    ("M", 77),
    ("N", 78),
    ("O", 79),
    ("P", 80),
    ("Q", 81),
    ("R", 82),
    ("S", 83),
    ("T", 84),
    ("U", 85),
    ("V", 86),
    ("W", 87),
    ("X", 88),
    ("Y", 89),
    ("Z", 90),
    ("Numpad0", 96),
    ("Numpad1", 97),
    ("Numpad2", 98),
    ("Numpad3", 99),
    ("Numpad4", 100),
    ("Numpad5", 101),
    ("Numpad6", 102),
    ("Numpad7", 103),
    ("Numpad8", 104),
    ("Numpad9", 105),
    ("NumpadMultiply", 106),
    ("NumpadAdd", 107),
    ("NumpadSubtract", 109),
    ("NumpadDecimal", 110),
    ("NumpadDivide", 111),
    ("F1", 112),
    ("F2", 113),
    ("F3", 114),
    ("F4", 115),
    ("F5", 116),
    ("F6", 117),
    ("F7", 118),
    ("F8", 119),
    ("F9", 120),
    ("F10", 121),
    ("F11", 122),
    ("F12", 123),
    ("F13", 124),
    ("F14", 125),
    ("F15", 126),
    ("F16", 127),
    ("F17", 128),
    ("F18", 129),
    ("F19", 130),
    ("F20", 131),
    ("F21", 132),
    ("F22", 133),
    ("F23", 134),
    ("F24", 135),
    ("Semicolon", 186),
    ("Equal", 187),
    ("Comma", 188),
    ("Minus", 189),
    ("Period", 190),
    ("Slash", 191),
    ("Backquote", 192),
    ("BracketLeft", 219),
    ("Backslash", 220),
    ("BracketRight", 221),
    ("Quote", 222),
];

/// Look up the virtual-key code for a key name such as `"Ctrl"`, `"A"` or `"ArrowLeft"`.
pub fn key_to_code(name: &str) -> Option<u16> {
    KEY_TO_CODE
        .iter()
        .find_map(|&(n, code)| (n == name).then_some(code))
}

/// `CodeToKey` from the TS source: virtual-key code -> key name.
pub fn code_to_key(code: u16) -> Option<&'static str> {
    KEY_TO_CODE
        .iter()
        .find_map(|&(n, c)| (c == code).then_some(n))
}

/// `isModKey`: true for `Ctrl`, `Shift` and `Alt`.
pub fn is_mod_key(key: &str) -> bool {
    matches!(key, "Ctrl" | "Shift" | "Alt")
}

/// `hotkeyToString`: normalises a list of key names into the canonical
/// `"Ctrl + Shift + Alt + X"` form (modifiers first, in fixed order).
///
/// `ctrl`/`shift`/`alt` force the modifier on even if it is not in `keys`.
pub fn hotkey_to_string<S: AsRef<str>>(keys: &[S], ctrl: bool, shift: bool, alt: bool) -> String {
    let has = |m: &str| keys.iter().any(|k| k.as_ref() == m);
    let ctrl = ctrl || has("Ctrl");
    let shift = shift || has("Shift");
    let alt = alt || has("Alt");
    let rest: Vec<&str> = keys
        .iter()
        .map(AsRef::as_ref)
        .filter(|k| !is_mod_key(k))
        .collect();

    let modifiers = match (ctrl, shift, alt) {
        (true, true, true) => "Ctrl + Shift + Alt",
        (false, true, true) => "Shift + Alt",
        (true, true, false) => "Ctrl + Shift",
        (true, false, true) => "Ctrl + Alt",
        (false, false, true) => "Alt",
        (true, false, false) => "Ctrl",
        (false, true, false) => "Shift",
        (false, false, false) => "",
    };

    if !modifiers.is_empty() && !rest.is_empty() {
        format!("{modifiers} + {}", rest.join(" + "))
    } else if !rest.is_empty() {
        rest.join(" + ")
    } else {
        modifiers.to_owned()
    }
}

/// `mergeTwoHotkeys`: union of the keys of two hotkey strings, normalised.
///
/// Deviation from TS: empty segments (e.g. an empty second argument) are ignored,
/// where the TS version would keep a bogus empty key and emit `"Ctrl + C + "`.
pub fn merge_two_hotkeys(str1: &str, str2: &str) -> String {
    let mut keys: Vec<&str> = Vec::new();
    for key in str1.split(" + ").chain(str2.split(" + ")) {
        if !key.is_empty() && !keys.contains(&key) {
            keys.push(key);
        }
    }
    hotkey_to_string(&keys, false, false, false)
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum HotkeyParseError {
    #[error("empty hotkey")]
    Empty,
    #[error("unknown key name {0:?}")]
    UnknownKey(String),
    #[error("hotkey {0:?} has more than one non-modifier key")]
    MultipleKeys(String),
}

/// A parsed hotkey: modifier flags plus at most one non-modifier key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hotkey {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// Virtual-key code of the non-modifier key, or `None` for a pure-modifier hotkey.
    pub vk: Option<u16>,
}

impl Hotkey {
    /// Parses the config format, e.g. `"Ctrl + Shift + D"`.
    pub fn parse(s: &str) -> Result<Self, HotkeyParseError> {
        if s.trim().is_empty() {
            return Err(HotkeyParseError::Empty);
        }
        let mut hk = Hotkey {
            ctrl: false,
            shift: false,
            alt: false,
            vk: None,
        };
        for part in s.split(" + ") {
            match part {
                "Ctrl" => hk.ctrl = true,
                "Shift" => hk.shift = true,
                "Alt" => hk.alt = true,
                other => {
                    let code = key_to_code(other)
                        .ok_or_else(|| HotkeyParseError::UnknownKey(other.to_owned()))?;
                    if hk.vk.replace(code).is_some() {
                        return Err(HotkeyParseError::MultipleKeys(s.to_owned()));
                    }
                }
            }
        }
        Ok(hk)
    }

    /// Canonical string form (inverse of [`Hotkey::parse`]).
    pub fn format(&self) -> String {
        let mut keys: Vec<&str> = Vec::new();
        if let Some(name) = self.vk.and_then(code_to_key) {
            keys.push(name);
        }
        hotkey_to_string(&keys, self.ctrl, self.shift, self.alt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_has_no_duplicates() {
        for (i, (n, c)) in KEY_TO_CODE.iter().enumerate() {
            for (n2, c2) in &KEY_TO_CODE[i + 1..] {
                assert_ne!(n, n2);
                assert_ne!(c, c2);
            }
        }
        assert_eq!(KEY_TO_CODE.len(), 105);
    }

    #[test]
    fn lookups() {
        assert_eq!(key_to_code("Ctrl"), Some(VK_CONTROL));
        assert_eq!(key_to_code("D"), Some(68));
        assert_eq!(key_to_code("F24"), Some(135));
        assert_eq!(key_to_code("Quote"), Some(222));
        assert_eq!(code_to_key(32), Some("Space"));
        assert_eq!(key_to_code("Nope"), None);
    }

    #[test]
    fn every_key_round_trips() {
        for &(name, code) in KEY_TO_CODE {
            assert_eq!(code_to_key(code), Some(name));
            assert_eq!(key_to_code(name), Some(code));
        }
    }

    #[test]
    fn normalises_modifier_order() {
        assert_eq!(
            hotkey_to_string(&["D", "Alt", "Ctrl"], false, false, false),
            "Ctrl + Alt + D"
        );
        assert_eq!(
            hotkey_to_string(&["Alt", "Shift", "Ctrl", "X"], false, false, false),
            "Ctrl + Shift + Alt + X"
        );
        assert_eq!(
            hotkey_to_string(&["Alt", "Shift"], false, false, false),
            "Shift + Alt"
        );
        assert_eq!(hotkey_to_string(&["Ctrl"], false, false, false), "Ctrl");
        assert_eq!(hotkey_to_string::<&str>(&[], false, false, false), "");
        assert_eq!(hotkey_to_string(&["C"], true, false, false), "Ctrl + C");
    }

    #[test]
    fn merge() {
        assert_eq!(merge_two_hotkeys("Ctrl + C", "Alt"), "Ctrl + Alt + C");
        assert_eq!(merge_two_hotkeys("Ctrl + C", "Ctrl + C"), "Ctrl + C");
        assert_eq!(merge_two_hotkeys("Ctrl + C", ""), "Ctrl + C");
        assert_eq!(
            merge_two_hotkeys("Ctrl + C", "Shift + Alt + X"),
            "Ctrl + Shift + Alt + C + X"
        );
    }

    #[test]
    fn mod_keys() {
        assert!(is_mod_key("Ctrl") && is_mod_key("Shift") && is_mod_key("Alt"));
        assert!(!is_mod_key("D") && !is_mod_key("ctrl"));
    }

    #[test]
    fn parse_and_format_round_trip() {
        for s in [
            "Ctrl + D",
            "Shift + Space",
            "Ctrl + Shift + Alt + F5",
            "Alt",
            "Ctrl + Alt + Numpad7",
            "F1",
            "Shift + Alt + BracketLeft",
        ] {
            let hk = Hotkey::parse(s).unwrap();
            assert_eq!(hk.format(), s);
        }
    }

    #[test]
    fn parse_errors() {
        assert_eq!(Hotkey::parse(""), Err(HotkeyParseError::Empty));
        assert!(matches!(
            Hotkey::parse("Ctrl + Wat"),
            Err(HotkeyParseError::UnknownKey(_))
        ));
        assert!(matches!(
            Hotkey::parse("Ctrl + A + B"),
            Err(HotkeyParseError::MultipleKeys(_))
        ));
    }

    #[test]
    fn parse_fields() {
        let hk = Hotkey::parse("Ctrl + Shift + D").unwrap();
        assert!(hk.ctrl && hk.shift && !hk.alt);
        assert_eq!(hk.vk, Some(68));
    }
}
