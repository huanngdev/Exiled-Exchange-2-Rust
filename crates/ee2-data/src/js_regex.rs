//! Translation of JavaScript regex literals to the `regex` crate dialect.
//!
//! The data files (`client_strings.js`) contain JS regex literals. JS and Rust
//! differ on several shorthand classes (`\d`, `\s`, `\w`, `.`) which are Unicode
//! aware in Rust but ASCII/line-terminator based in JS, so they are expanded to
//! explicit classes to keep matching identical.

use regex::Regex;
use thiserror::Error;

/// Body (without brackets) of a class equal to JS `\s`.
pub const JS_SPACE_CLASS_BODY: &str = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";
/// Body (without brackets) of a class equal to JS `.` (without the `s` flag).
const JS_DOT_NEGATED_BODY: &str = r"\n\r\x{2028}\x{2029}";

/// JS `\s` / `String.prototype.trim` whitespace.
pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// `String.prototype.trim` of JS.
pub fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

#[derive(Debug, Error)]
pub enum JsRegexError {
    #[error("unsupported JS regex feature in /{pattern}/: {feature}")]
    Unsupported {
        pattern: String,
        feature: &'static str,
    },
    #[error("invalid regex /{pattern}/{flags}: {source}")]
    Invalid {
        pattern: String,
        flags: String,
        #[source]
        source: regex::Error,
    },
}

/// A compiled JS regex literal.
#[derive(Clone)]
pub struct JsRegex {
    source: String,
    flags: String,
    regex: Regex,
}

impl std::fmt::Debug for JsRegex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "/{}/{}", self.source, self.flags)
    }
}

impl JsRegex {
    pub fn new(pattern: &str, flags: &str) -> Result<Self, JsRegexError> {
        let translated = translate_js_pattern(pattern, flags)?;
        let regex = Regex::new(&translated).map_err(|source| JsRegexError::Invalid {
            pattern: pattern.to_string(),
            flags: flags.to_string(),
            source,
        })?;
        Ok(Self {
            source: pattern.to_string(),
            flags: flags.to_string(),
            regex,
        })
    }

    /// Original JS pattern.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// `RegExp.prototype.test` (non-global).
    pub fn is_match(&self, haystack: &str) -> bool {
        self.regex.is_match(haystack)
    }

    /// `RegExp.prototype.exec` / `String.prototype.match` (non-global).
    pub fn captures<'h>(&self, haystack: &'h str) -> Option<regex::Captures<'h>> {
        self.regex.captures(haystack)
    }

    pub fn as_regex(&self) -> &Regex {
        &self.regex
    }
}

fn is_quantifier_at(chars: &[char], i: usize) -> bool {
    // `{n}`, `{n,}`, `{n,m}`
    let mut j = i + 1;
    let start = j;
    while j < chars.len() && chars[j].is_ascii_digit() {
        j += 1;
    }
    if j == start {
        return false;
    }
    if j < chars.len() && chars[j] == ',' {
        j += 1;
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
    }
    j < chars.len() && chars[j] == '}'
}

/// Translate a JS regex pattern + flags to the `regex` crate syntax.
pub fn translate_js_pattern(pattern: &str, flags: &str) -> Result<String, JsRegexError> {
    let unsupported = |feature: &'static str| JsRegexError::Unsupported {
        pattern: pattern.to_string(),
        feature,
    };
    let dot_all = flags.contains('s');
    let mut out = String::new();
    if flags.contains('i') {
        out.push_str("(?i)");
    }
    if flags.contains('m') {
        out.push_str("(?m)");
    }
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    let mut in_class = false;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            i += 1;
            let Some(&e) = chars.get(i) else {
                return Err(unsupported("trailing backslash"));
            };
            match e {
                'd' => out.push_str(if in_class { "0-9" } else { "[0-9]" }),
                'D' if !in_class => out.push_str("[^0-9]"),
                's' => {
                    if in_class {
                        out.push_str(JS_SPACE_CLASS_BODY);
                    } else {
                        out.push('[');
                        out.push_str(JS_SPACE_CLASS_BODY);
                        out.push(']');
                    }
                }
                'S' if !in_class => {
                    out.push_str("[^");
                    out.push_str(JS_SPACE_CLASS_BODY);
                    out.push(']');
                }
                'w' => out.push_str(if in_class {
                    "A-Za-z0-9_"
                } else {
                    "[A-Za-z0-9_]"
                }),
                'W' if !in_class => out.push_str("[^A-Za-z0-9_]"),
                'b' if in_class => out.push_str(r"\x08"),
                'b' => out.push_str(r"(?-u:\b)"),
                'B' if !in_class => out.push_str(r"(?-u:\B)"),
                'D' | 'S' | 'W' | 'B' => return Err(unsupported("negated shorthand in class")),
                'u' => {
                    // \uXXXX or \u{...}
                    if chars.get(i + 1) == Some(&'{') {
                        let mut j = i + 2;
                        let mut hex = String::new();
                        while j < chars.len() && chars[j] != '}' {
                            hex.push(chars[j]);
                            j += 1;
                        }
                        out.push_str(&format!("\\x{{{hex}}}"));
                        i = j;
                    } else {
                        let hex: String = chars[i + 1..].iter().take(4).collect();
                        if hex.len() != 4 {
                            return Err(unsupported("short \\u escape"));
                        }
                        out.push_str(&format!("\\x{{{hex}}}"));
                        i += 4;
                    }
                }
                'x' => {
                    let hex: String = chars[i + 1..].iter().take(2).collect();
                    if hex.len() != 2 {
                        return Err(unsupported("short \\x escape"));
                    }
                    out.push_str(&format!("\\x{hex}"));
                    i += 2;
                }
                '1'..='9' | 'k' | 'c' | 'p' | 'P' => {
                    return Err(unsupported("backreference/control/property escape"));
                }
                '/' => out.push('/'),
                'n' | 'r' | 't' | 'f' | 'v' | '0' => {
                    out.push('\\');
                    out.push(e);
                }
                _ if e.is_ascii_alphanumeric() => out.push(e),
                _ => {
                    out.push('\\');
                    out.push(e);
                }
            }
            i += 1;
            continue;
        }
        if in_class {
            match c {
                ']' => {
                    in_class = false;
                    out.push(']');
                }
                '[' => out.push_str(r"\["),
                '&' => out.push_str(r"\&"),
                '~' => out.push_str(r"\~"),
                _ => out.push(c),
            }
            i += 1;
            continue;
        }
        match c {
            '[' => {
                if chars.get(i + 1) == Some(&']') {
                    // `[]` matches nothing
                    out.push_str(r"[^\s\S]");
                    i += 2;
                    continue;
                }
                if chars.get(i + 1) == Some(&'^') && chars.get(i + 2) == Some(&']') {
                    out.push_str("(?s:.)");
                    i += 3;
                    continue;
                }
                in_class = true;
                out.push('[');
                if chars.get(i + 1) == Some(&'^') {
                    out.push('^');
                    i += 1;
                }
            }
            '.' => {
                if dot_all {
                    out.push_str("(?s:.)");
                } else {
                    out.push_str("[^");
                    out.push_str(JS_DOT_NEGATED_BODY);
                    out.push(']');
                }
            }
            '(' if chars.get(i + 1) == Some(&'?') => match (chars.get(i + 2), chars.get(i + 3)) {
                (Some('='), _) | (Some('!'), _) => {
                    return Err(unsupported("lookahead"));
                }
                (Some('<'), Some('=')) | (Some('<'), Some('!')) => {
                    return Err(unsupported("lookbehind"));
                }
                _ => out.push('('),
            },
            '{' => {
                if is_quantifier_at(&chars, i) {
                    out.push('{');
                } else {
                    out.push_str(r"\{");
                }
            }
            _ => out.push(c),
        }
        i += 1;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dot_does_not_match_line_terminators() {
        let r = JsRegex::new("^a.b$", "").unwrap();
        assert!(r.is_match("axb"));
        assert!(!r.is_match("a\nb"));
        assert!(!r.is_match("a\u{2028}b"));
    }

    #[test]
    fn digit_is_ascii_only() {
        let r = JsRegex::new(r"^\d+$", "").unwrap();
        assert!(r.is_match("123"));
        assert!(!r.is_match("١٢٣"));
    }

    #[test]
    fn space_includes_bom_but_not_nel() {
        let r = JsRegex::new(r"^\s$", "").unwrap();
        assert!(r.is_match("\u{FEFF}"));
        assert!(!r.is_match("\u{85}"));
    }

    #[test]
    fn named_groups_and_classes() {
        let r = JsRegex::new(r"^(?<a>\d+)[^\d,]*(?<b>x|y)$", "").unwrap();
        let c = r.captures("12 y").unwrap();
        assert_eq!(&c["a"], "12");
        assert_eq!(&c["b"], "y");
    }

    #[test]
    fn lookaround_is_reported() {
        assert!(JsRegex::new(r"(?<!a)b", "").is_err());
    }
}
