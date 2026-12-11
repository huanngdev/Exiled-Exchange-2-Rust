// Dumps the hand-written expectations of renderer/specs/Parser/items.ts (TestItem instances)
// to fixtures/spec-items.json, so that the Rust unit tests ported from the Vitest specs use the
// very same expected values. Run by the same vitest config as golden.gen.ts.
import fs from "node:fs";
import path from "node:path";
import * as items from "@specs/Parser/items";

it("dump spec items", () => {
  const out: Record<string, unknown> = {};
  for (const [name, value] of Object.entries(items)) {
    if (value instanceof items.TestItem) {
      out[name] = {
        ...value,
        affixCount: value.affixCount,
        explicitCount: value.explicitCount,
      };
    }
  }
  const sorted = Object.fromEntries(Object.entries(out).sort(([a], [b]) => (a < b ? -1 : 1)));
  const file = path.resolve(__dirname, "../../fixtures/spec-items.json");
  fs.writeFileSync(file, JSON.stringify(sorted, null, 1) + "\n");
});

import { createTestModInfo } from "@specs/Parser/mods";

it("dump spec mod infos", () => {
  const mods = createTestModInfo().map((m) => ({
    rawText: m.rawText,
    type: m.type,
    name: m.name,
    tier: m.tier,
    tags: m.tags,
    generation: m.generation,
  }));
  const file = path.resolve(__dirname, "../../fixtures/spec-mods.json");
  fs.writeFileSync(file, JSON.stringify(mods, null, 1) + "\n");
});
