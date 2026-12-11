# golden-gen (dev-only)

Generates the golden files for `crates/ee2-parser/tests/golden.rs` by running the ORIGINAL
TypeScript parser (`renderer/src/parser`, with the mocks of `renderer/specs/vitest.setup.ts`).
This is the only non-Rust tool of the rewrite, it is never shipped and CI does not run it:
the generated files are committed and the Rust tests only read them.

## Files

| File | Purpose |
| --- | --- |
| `make-fixtures.mjs` | writes `fixtures/items/<lang>/<name>.txt` |
| `golden.gen.ts` | runs TS `parseClipboard` over every fixture, writes `fixtures/golden/parsed/<lang>/<name>.json` |
| `spec-items.gen.ts` | dumps the expectations of `renderer/specs/Parser/{items,mods}.ts` to `fixtures/spec-items.json` / `fixtures/spec-mods.json` (used by the ported unit tests) |
| `vitest.config.mjs` | vitest config (renderer aliases, `specs/vitest.setup.ts`), picks up `*.gen.ts` |

## Fixtures

* `spec-*.txt` (en): the real clipboard texts of `renderer/specs/Parser/items.ts`, verbatim.
* `edge-*.txt` (en): hand written edge cases (empty text, garbage, unknown base, wrong language,
  CRLF, unidentified, corrupted/mirrored, markup in names, "cannot use item" header, ...).
* `syn-*.txt` (all languages in `renderer/public/data` that have items/stats): synthetic items built
  deterministically (seeded PRNG) from the data files and the client strings of that language
  (armour, weapons of every class, jewellery, flasks, charms, jewels, tablets, relics, waystones,
  currency, gems, uniques, option/flag stats, reminder text). They are NOT real game output; only the
  expected result matters and that always comes from the TS code.

Only English full items exist in the repo specs, so the other languages use synthetic items.
A fixture file holds the clipboard text plus one trailing newline (stripped before parsing, the game
does not append one).

## Normalisation (both sides)

Golden JSON is `{"ok": <ParsedItem>}` or `{"error": "<string>"}` (the string of the TS `Result`, e.g.
`item.unknown`, `item.parse_error`, `item.wrong_language|X|Y`).

* `JSON.stringify` semantics: `undefined` properties are dropped, `NaN`/`Infinity` become `null`.
* object keys sorted by code point, 1-space indentation, trailing newline.
* nothing else is removed: `rawText`, `info`, `infoVariants`, `name`, `baseType`, `statsByType`,
  `newMods`, ... are all compared. (No runtime-only fields exist in `ParsedItem`.)
* The Rust test compares parsed `serde_json::Value`s, so key order and number spelling do not matter:
  whole-number floats are compared as integers, `-0` equals `0`, non-finite numbers are `null`.

## Regenerating

```sh
cd renderer && npm ci && npm run make-index-files   # once (node_modules and *.index.bin are gitignored)
cd ..
node tools/golden-gen/make-fixtures.mjs              # only when fixtures should change
cd renderer && npx vitest run --config ../tools/golden-gen/vitest.config.mjs
cd .. && cargo test -p ee2-parser --test golden
```

Regenerating without changing the TS code or the data must produce no diff in `fixtures/`.
When the TS parser or `renderer/public/data` changes, regenerate, review the diff of
`fixtures/golden`, and fix the Rust port until the golden test passes again.
Do not edit golden files by hand.
