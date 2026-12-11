//! `parse_clipboard` over every fixture in `fixtures/items`. Criterion reports the time for one
//! pass over all fixtures of a language plus the per-item throughput (target: < 1 ms per item).

use std::fs;
use std::hint::black_box;
use std::path::PathBuf;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use ee2_data::GameData;
use ee2_data::game_data::{load_repo_trade_snapshot, repo_data_dir};
use ee2_parser::parse_clipboard;

fn bench_parse(c: &mut Criterion) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/items");
    let mut langs: Vec<_> = fs::read_dir(&root)
        .expect("fixtures/items")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    langs.sort();

    let mut group = c.benchmark_group("parse_clipboard");
    let mut all: Vec<(usize, String)> = Vec::new();
    let mut datas = Vec::new();
    for (idx, lang) in langs.iter().enumerate() {
        let trade = load_repo_trade_snapshot().expect("trade snapshot");
        let data = GameData::load_with_trade(&repo_data_dir(), lang, Some(trade)).expect("data");
        let mut texts: Vec<String> = fs::read_dir(root.join(lang))
            .expect("lang dir")
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "txt"))
            .map(|p| {
                let t = fs::read_to_string(p).expect("fixture");
                t.strip_suffix('\n').map_or(t.clone(), str::to_string)
            })
            .collect();
        texts.sort();
        for t in &texts {
            all.push((idx, t.clone()));
        }
        datas.push(data);
        if lang == "en" {
            group.throughput(Throughput::Elements(texts.len() as u64));
            group.bench_function("en", |b| {
                b.iter(|| {
                    for t in &texts {
                        let _ = black_box(parse_clipboard(black_box(t), &datas[idx]));
                    }
                });
            });
        }
    }
    group.throughput(Throughput::Elements(all.len() as u64));
    group.bench_function("all_languages", |b| {
        b.iter(|| {
            for (idx, t) in &all {
                let _ = black_box(parse_clipboard(black_box(t), &datas[*idx]));
            }
        });
    });
    group.finish();
}

criterion_group!(benches, bench_parse);
criterion_main!(benches);
