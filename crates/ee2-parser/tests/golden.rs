//! Golden tests: every `fixtures/items/<lang>/<name>.txt` is parsed by the Rust parser and the
//! result must equal `fixtures/golden/parsed/<lang>/<name>.json` produced by the ORIGINAL
//! TypeScript parser (`tools/golden-gen`).
//!
//! Comparison is done on `serde_json::Value`s after the canonicalisation described in
//! `tools/golden-gen/README.md` (whole-number floats are integers, NaN/inf are `null`, `-0` is `0`;
//! object key order is irrelevant).
//!
//! KNOWN_EXCEPTIONS lists fixtures that are intentionally not compared; it is empty.

mod common;

use std::fs;
use std::path::Path;

use ee2_parser::parse_clipboard;
use serde_json::{Map, Number, Value};

/// (lang/name, reason). Must stay empty unless a divergence is justified here.
const KNOWN_EXCEPTIONS: &[(&str, &str)] = &[];

fn canonicalize(v: Value) -> Value {
    match v {
        Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                if f.is_finite() && f.fract() == 0.0 && f.abs() < 9.0e15 {
                    // 5.0 and 5 and -0.0 are all `5`/`0` in JS
                    return Value::Number(Number::from(if f == 0.0 { 0 } else { f as i64 }));
                }
                if !f.is_finite() {
                    return Value::Null;
                }
            }
            Value::Number(n)
        }
        Value::Array(a) => Value::Array(a.into_iter().map(canonicalize).collect()),
        Value::Object(o) => {
            let mut sorted: Vec<(String, Value)> = o.into_iter().collect();
            sorted.sort_by(|a, b| a.0.cmp(&b.0));
            let mut m = Map::new();
            for (k, v) in sorted {
                m.insert(k, canonicalize(v));
            }
            Value::Object(m)
        }
        other => other,
    }
}

fn rust_result(lang: &str, text: &str) -> Value {
    let data = common::game_data(lang);
    match parse_clipboard(common::fixture_text(text), data) {
        Ok(item) => {
            let mut m = Map::new();
            m.insert("ok".into(), serde_json::to_value(&item).expect("serialise"));
            Value::Object(m)
        }
        Err(e) => {
            let mut m = Map::new();
            m.insert("error".into(), Value::String(e.to_string()));
            Value::Object(m)
        }
    }
}

fn diff(expected: &str, actual: &str) -> String {
    let d = similar::TextDiff::from_lines(expected, actual);
    let mut out = String::new();
    let mut shown = 0;
    for change in d.iter_all_changes() {
        let sign = match change.tag() {
            similar::ChangeTag::Delete => "-",
            similar::ChangeTag::Insert => "+",
            similar::ChangeTag::Equal => continue,
        };
        out.push_str(&format!("{sign}{change}"));
        shown += 1;
        if shown >= 60 {
            out.push_str("... (diff truncated)\n");
            break;
        }
    }
    out
}

fn files(dir: &Path, ext: &str) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == ext))
        .collect();
    v.sort();
    v
}

#[test]
fn golden_fixtures_match_ts_parser() {
    let root = common::repo_root();
    let items = root.join("fixtures/items");
    let golden = root.join("fixtures/golden/parsed");
    let mut langs: Vec<_> = fs::read_dir(&items)
        .expect("fixtures/items")
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    langs.sort();
    assert!(!langs.is_empty(), "no fixtures found");

    let mut total = 0;
    let mut failures = Vec::new();
    for lang in &langs {
        for path in files(&items.join(lang), "txt") {
            let name = path
                .file_stem()
                .expect("stem")
                .to_string_lossy()
                .into_owned();
            let key = format!("{lang}/{name}");
            if let Some((_, reason)) = KNOWN_EXCEPTIONS.iter().find(|(k, _)| *k == key) {
                eprintln!("EXCEPTION {key}: {reason}");
                continue;
            }
            total += 1;
            let text = fs::read_to_string(&path).expect("fixture");
            let expected_path = golden.join(lang).join(format!("{name}.json"));
            let expected_raw = fs::read_to_string(&expected_path)
                .unwrap_or_else(|e| panic!("missing golden {}: {e}", expected_path.display()));
            let expected: Value =
                canonicalize(serde_json::from_str(&expected_raw).expect("golden json"));
            let actual = canonicalize(rust_result(lang, &text));
            if expected != actual {
                let e = serde_json::to_string_pretty(&expected).expect("pretty");
                let a = serde_json::to_string_pretty(&actual).expect("pretty");
                failures.push(format!("--- {key} (- golden/TS, + Rust)\n{}", diff(&e, &a)));
            }
        }
    }
    eprintln!("golden: {}/{} match", total - failures.len(), total);
    assert!(
        failures.is_empty(),
        "{} of {total} golden fixtures differ:\n{}",
        failures.len(),
        failures
            .iter()
            .take(8)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(
        total >= 150,
        "expected at least 150 fixtures, found {total}"
    );
}
