//! Helpers reproducing the JavaScript semantics the TS parser relies on
//! (`Number()`, `parseInt`, `parseFloat`, `Math.round`, `Number#toString`).

use ee2_data::js_regex::is_js_space;

fn trim_start(s: &str) -> &str {
    s.trim_start_matches(is_js_space)
}

fn is_decimal_literal(s: &str) -> bool {
    // [+-]? (digits [. digits?]? | . digits) ([eE] [+-]? digits)?
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int_digits = i - int_start;
    let mut frac_digits = 0;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let fs = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        frac_digits = i - fs;
    }
    if int_digits == 0 && frac_digits == 0 {
        return false;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let es = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == es {
            return false;
        }
    }
    i == b.len()
}

/// `Number(str)`
pub fn number(s: &str) -> f64 {
    let t = ee2_data::js_trim(s);
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let radix_digits = |prefixes: [&str; 2], radix: u32| -> Option<f64> {
        for p in prefixes {
            if let Some(rest) = t.strip_prefix(p) {
                if rest.is_empty() || !rest.chars().all(|c| c.is_digit(radix)) {
                    return Some(f64::NAN);
                }
                let mut v = 0f64;
                for c in rest.chars() {
                    v = v * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0));
                }
                return Some(v);
            }
        }
        None
    };
    if let Some(v) = radix_digits(["0x", "0X"], 16)
        .or_else(|| radix_digits(["0o", "0O"], 8))
        .or_else(|| radix_digits(["0b", "0B"], 2))
    {
        return v;
    }
    if is_decimal_literal(t) {
        t.parse::<f64>().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

/// `parseInt(str, 10)`
pub fn parse_int(s: &str) -> f64 {
    let t = trim_start(s);
    let b = t.as_bytes();
    let mut i = 0;
    let mut neg = false;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        neg = b[i] == b'-';
        i += 1;
    }
    let start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == start {
        return f64::NAN;
    }
    let v = t[start..i].parse::<f64>().unwrap_or(f64::NAN);
    if neg { -v } else { v }
}

/// `parseFloat(str)`
pub fn parse_float(s: &str) -> f64 {
    let t = trim_start(s);
    for (lit, v) in [
        ("Infinity", f64::INFINITY),
        ("+Infinity", f64::INFINITY),
        ("-Infinity", f64::NEG_INFINITY),
    ] {
        if t.starts_with(lit) {
            return v;
        }
    }
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut digits = i - int_start;
    if i < b.len() && b[i] == b'.' {
        let save = i;
        i += 1;
        let fs = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        digits += i - fs;
        if i == fs && digits == 0 {
            i = save;
        }
    }
    if digits == 0 {
        return f64::NAN;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let save = i;
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let es = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == es {
            i = save;
        }
    }
    t[..i].parse::<f64>().unwrap_or(f64::NAN)
}

/// `Math.round` (ties go towards +Infinity).
pub fn round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

/// JS truthiness of a number.
pub fn truthy(x: f64) -> bool {
    x != 0.0 && !x.is_nan()
}

/// `Number.prototype.toString()`
pub fn number_to_string(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if x == 0.0 {
        return "0".into();
    }
    let a = x.abs();
    if (1e-6..1e21).contains(&a) {
        return format!("{x}");
    }
    // exponent form: 1.5e+21, 1e-7
    let s = format!("{x:e}");
    match s.split_once('e') {
        Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
        _ => s,
    }
}

/// `Math.max(a, b)` (NaN-propagating, unlike `f64::max`).
pub fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `Math.min(a, b)` (NaN-propagating, unlike `f64::min`).
pub fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_semantics() {
        assert_eq!(number(""), 0.0);
        assert_eq!(number("  12 "), 12.0);
        assert_eq!(number("1.5"), 1.5);
        assert_eq!(number("0x10"), 16.0);
        assert!(number("12px").is_nan());
        assert!(number("inf").is_nan());
        assert!(number("nan").is_nan());
        assert_eq!(number(".5"), 0.5);
        assert_eq!(number("5."), 5.0);
        assert_eq!(number("1e3"), 1000.0);
    }

    #[test]
    fn parse_int_and_float() {
        assert_eq!(parse_int("+23% (augmented)"), 23.0);
        assert_eq!(parse_int(" -4"), -4.0);
        assert!(parse_int("x1").is_nan());
        assert_eq!(parse_float("5.00%"), 5.0);
        assert_eq!(parse_float("1.20"), 1.2);
        assert_eq!(parse_float(".5x"), 0.5);
        assert!(parse_float("-").is_nan());
        assert_eq!(parse_float("1e"), 1.0);
    }

    #[test]
    fn rounding_and_to_string() {
        assert_eq!(round(-2.5), -2.0);
        assert_eq!(round(2.5), 3.0);
        assert_eq!(round(0.49999999999999994), 0.0);
        assert_eq!(number_to_string(15.5), "15.5");
        assert_eq!(number_to_string(3.0), "3");
        assert_eq!(number_to_string(1e21), "1e+21");
        assert_eq!(number_to_string(1e-7), "1e-7");
    }
}
