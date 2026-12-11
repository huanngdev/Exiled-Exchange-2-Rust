// Port of renderer/src/parser/magic-name.ts
use ee2_data::{GameData, Namespace};

use crate::error::ParseError;
use crate::trade_lookup::{TradeItemQuery, trade_item_by_ref};

/// UTF-16 length, like JS `String.length`.
fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `magicBasetype`
pub fn magic_basetype(name: &str, data: &GameData) -> Result<Option<String>, ParseError> {
    let mut separator = " ";
    if data.settings.language == "cmn-Hant" {
        separator = if name.chars().any(|c| ('\u{4e00}'..='\u{9fa5}').contains(&c)) {
            ""
        } else {
            " "
        };
    }
    let words: Vec<&str> = if separator.is_empty() {
        // "abc".split("") splits into UTF-16 code units
        let mut v = Vec::new();
        let mut idx = 0;
        for c in name.chars() {
            v.push(&name[idx..idx + c.len_utf8()]);
            idx += c.len_utf8();
        }
        v
    } else {
        name.split(separator).collect()
    };

    let mut perm: Vec<String> = Vec::new();
    for start in 0..words.len() {
        for idx in 0..(words.len() - start) {
            perm.push(words[start..=start + idx].join(separator));
        }
    }

    struct Res {
        name: String,
        found: bool,
        trade_item: bool,
    }
    let mut results: Vec<Res> = Vec::new();
    for name in perm {
        // BUG[UPSTREAM]: https://www.pathofexile.com/forum/view-thread/3913283
        let result = data
            .item_by_ref(Namespace::Item, &name)
            .or_else(|| data.item_by_translated(Namespace::Item, &name));
        if let Some(result) = result {
            // `result[0].craftable` throws on an empty array
            let first = result.first().ok_or(ParseError::ParseError)?;
            results.push(Res {
                found: first.craftable.is_some(),
                name,
                trade_item: false,
            });
            continue;
        }
        let trade_result = trade_item_by_ref(
            data,
            TradeItemQuery {
                name: Some(&name),
                ..Default::default()
            },
            true,
        );
        results.push(Res {
            found: trade_result.is_some_and(|r| r[0].craftable.is_some()),
            name,
            trade_item: true,
        });
    }

    // filter + stable sort by (len + 100000 if not trade item) descending; take first
    let key = |r: &Res| js_len(&r.name) as i64 + if r.trade_item { 0 } else { 100_000 };
    let mut best: Option<&Res> = None;
    for r in results.iter().filter(|r| r.found) {
        if best.is_none_or(|b| key(r) > key(b)) {
            best = Some(r);
        }
    }
    Ok(best.map(|r| r.name.clone()))
}
