// Dev-only golden generator: runs the ORIGINAL TS `parseClipboard` over every
// fixtures/items/<lang>/<name>.txt and writes fixtures/golden/parsed/<lang>/<name>.json.
// Executed by vitest (see vitest.config.mjs / README.md); intentionally has no imports from
// "vitest" because this directory has no node_modules (globals are enabled).
import fs from "node:fs";
import path from "node:path";
import { parseClipboard } from "@/parser";
import { init } from "@/assets/data";
import { setupTests } from "@specs/vitest.setup";

const repo = path.resolve(__dirname, "../..");
const itemsDir = path.join(repo, "fixtures/items");
const goldenDir = path.join(repo, "fixtures/golden/parsed");

// ---- normalisation (must stay in sync with canonicalize() in crates/ee2-parser/tests/golden.rs
// and with the description in README.md)
//  * object keys sorted (code point order), `undefined` properties dropped (JSON.stringify)
//  * numbers: JSON.stringify formatting; NaN/Infinity become null (JSON.stringify behaviour)
//  * result wrapped as {"ok": <ParsedItem>} or {"error": "<string>"}
//  * output indented with 1 space, trailing newline
function sortKeys(v: unknown): unknown {
  if (Array.isArray(v)) return v.map(sortKeys);
  if (v && typeof v === "object") {
    const out: Record<string, unknown> = {};
    for (const k of Object.keys(v as object).sort()) {
      const x = (v as Record<string, unknown>)[k];
      if (x !== undefined) out[k] = sortKeys(x);
    }
    return out;
  }
  return v;
}

function normalise(value: unknown): string {
  // JSON round trip first so toJSON/undefined/NaN behave exactly like JSON.stringify
  const plain = JSON.parse(JSON.stringify(value === undefined ? null : value));
  return JSON.stringify(sortKeys(plain), null, 1) + "\n";
}

function walk(dir: string): string[] {
  return fs
    .readdirSync(dir, { withFileTypes: true })
    .flatMap((e) => (e.isDirectory() ? walk(path.join(dir, e.name)) : [path.join(dir, e.name)]));
}

describe("golden", () => {
  const langs = fs.readdirSync(itemsDir).sort();
  for (const lang of langs) {
    it(`generate ${lang}`, async () => {
      setupTests({ language: lang } as never);
      await init(lang);
      const outLang = path.join(goldenDir, lang);
      fs.rmSync(outLang, { recursive: true, force: true });
      fs.mkdirSync(outLang, { recursive: true });
      const files = walk(path.join(itemsDir, lang))
        .filter((f) => f.endsWith(".txt"))
        .sort();
      let ok = 0;
      for (const file of files) {
        const text = fs.readFileSync(file, "utf8").replace(/\n$/, (m, off, s) => (s.endsWith("\r\n") ? m : m));
        // fixtures are stored with a trailing newline; the clipboard text of the game has none
        const raw = fs.readFileSync(file, "utf8");
        const clip = raw.endsWith("\r\n") ? raw.slice(0, -2) : raw.endsWith("\n") ? raw.slice(0, -1) : raw;
        void text;
        const res = parseClipboard(clip);
        const out = res.isOk() ? { ok: res.value } : { error: res.error };
        if (res.isOk()) ok += 1;
        const name = path.basename(file, ".txt");
        fs.writeFileSync(path.join(outLang, `${name}.json`), normalise(out));
      }
      console.log(`${lang}: ${files.length} fixtures, ${ok} parsed`);
    });
  }
});
