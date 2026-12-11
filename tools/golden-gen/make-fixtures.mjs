// Generates fixtures/items/<lang>/<name>.txt (dev-only, see README.md).
//
//  1. every `new TestItem(`...`)` of renderer/specs/Parser/items.ts (the real clipboard
//     texts used by the Vitest specs), verbatim, under fixtures/items/en/spec-*.txt
//  2. a few hand written edge cases (errors, unidentified, ...)
//  3. synthetic items built deterministically from the data files of each language
//     (item names, stat matchers and client strings of that language). They are NOT
//     real game output: their only purpose is to exercise the parser paths. The
//     expected result always comes from the original TS code (golden-gen).
//
// Usage: node tools/golden-gen/make-fixtures.mjs
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, "../..");
const dataDir = path.join(repo, "renderer/public/data");
const outDir = path.join(repo, "fixtures/items");

// ---------------------------------------------------------------- helpers
function mulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const kebab = (s) =>
  s
    .replace(/([a-z0-9])([A-Z])/g, "$1-$2")
    .replace(/[^A-Za-z0-9]+/g, "-")
    .replace(/^-|-$/g, "")
    .toLowerCase();

fs.rmSync(outDir, { recursive: true, force: true });
let written = 0;
function write(lang, name, text) {
  const dir = path.join(outDir, lang);
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, `${name}.txt`), text.endsWith("\n") ? text : text + "\n");
  written += 1;
}

// ---------------------------------------------------------------- 1. spec items
{
  const src = fs.readFileSync(path.join(repo, "renderer/specs/Parser/items.ts"), "utf8");
  const re = /export const (\w+) = new TestItem\(`([\s\S]*?)`\);/g;
  let m;
  while ((m = re.exec(src))) {
    if (m[2].includes("${") || m[2].includes("\\")) throw new Error(`unexpected escape in ${m[1]}`);
    write("en", `spec-${kebab(m[1])}`, m[2]);
  }
}
// inline items of sectionUnit/other specs are only fragments; mods.ts blocks are wrapped below.

// ---------------------------------------------------------------- 2. hand written
const enHeader = (cls, rarity, name, base) =>
  `Item Class: ${cls}\nRarity: ${rarity}\n${name}${base ? `\n${base}` : ""}\n--------\n`;
write("en", "edge-empty", "");
write("en", "edge-garbage", "hello world\nthis is not an item\n");
write("en", "edge-unknown-base", enHeader("Rings", "Rare", "Doom Loop", "Nonexistent Ring Base") + "Item Level: 80\n");
write(
  "en",
  "edge-wrong-language-ru",
  "Класс предмета: Кольца\nРедкость: Редкий\nПетля гибели\nПризматическое кольцо\n--------\nУровень предмета: 80\n",
);
write(
  "en",
  "edge-wrong-language-ko",
  "아이템 종류: 반지\n아이템 희귀도: 희귀\n운명의 고리\n프리즘 반지\n--------\n아이템 레벨: 80\n",
);
write("en", "edge-crlf", enHeader("Rings", "Rare", "Rune Loop", "Prismatic Ring").replace(/\n/g, "\r\n") + "Item Level: 79\r\n");
write(
  "en",
  "edge-unidentified-ring",
  enHeader("Rings", "Rare", "Prismatic Ring") + "Unidentified\n--------\nRequires: Level 45\n--------\nItem Level: 79\n",
);
write(
  "en",
  "edge-unidentified-tier",
  enHeader("Rings", "Magic", "Amethyst Ring") + "Unidentified (Tier 3)\n--------\nItem Level: 79\n",
);
write(
  "en",
  "edge-corrupted-mirrored",
  enHeader("Rings", "Rare", "Rune Loop", "Prismatic Ring") +
    "Requires: Level 45\n--------\nItem Level: 79\n--------\n{ Implicit Modifier — Elemental, Fire, Cold, Lightning, Resistance }\n+8(7-10)% to all Elemental Resistances\n--------\nMirrored\n--------\nCorrupted\n",
);
write(
  "en",
  "edge-sanctified-note",
  enHeader("Rings", "Rare", "Rune Loop", "Prismatic Ring") +
    "Item Level: 79\n--------\nSanctified\n--------\nNote: ~price 5 divine\n",
);
write(
  "en",
  "edge-cannot-use-item",
  "Item Class: Rings\nRarity: Rare\nYou cannot use this item. Its stats will be ignored\n--------\nRune Loop\nPrismatic Ring\n--------\nItem Level: 79\n",
);
write(
  "en",
  "edge-markup-name",
  enHeader("Rings", "Rare", "<<set:MS>><<set:M>><<set:S>>Rune Loop", "<<set:MS>><if:MS>{Prismatic Ring}") + "Item Level: 79\n",
);
write(
  "en",
  "edge-fixture-from-mods-ts",
  enHeader("Bows", "Rare", "Doom Storm", "Rider Bow") +
    "Item Level: 80\n--------\n" +
    [
      `{ Prefix Modifier "Crackling" (Tier: 7) — Damage, Elemental, Lightning, Attack }\nAdds 1(1-4) to 50(46-66) Lightning Damage`,
      `{ Suffix Modifier "of the Brute" (Tier: 8) — Attribute }\n+8(5-8) to Strength`,
      `{ Fractured Prefix Modifier "Electrocuting" (Tier: 2) — Damage, Elemental, Lightning, Attack }\nAdds 10(1-16) to 273(239-300) Lightning Damage`,
      `{ Desecrated Suffix Modifier "of Siphoning" (Tier: 3) — Mana }\nGain 21(21-27) Mana per enemy killed`,
      `{ Master Crafted Prefix Modifier "Overpowering" (Tier: 2) — Damage, Elemental, Attack }\n109(100-119)% increased Elemental Damage with Attacks`,
    ].join("\n") +
    "\n",
);
write(
  "en",
  "edge-grants-skill-and-enchant",
  enHeader("Sceptres", "Rare", "Doom Rod", "Rattling Sceptre") +
    "Spirit: 100\n--------\nItem Level: 80\n--------\nGrants Skill: Level 18 Cackling Companions\n--------\n45% increased Elemental Damage with Attacks (enchant)\n--------\n{ Enhancement }\nAllocates Core of the Guardian — Unscalable Value\n",
);
write(
  "en",
  "edge-augment-line-rune",
  enHeader("Bows", "Rare", "Doom Storm", "Rider Bow") +
    "Quality: +20% (augmented)\nPhysical Damage: 36-61\nCritical Hit Chance: 5.00%\nAttacks per Second: 1.20\n--------\nSockets: S S\n--------\nItem Level: 80\n--------\n18% increased Physical Damage (rune)\n20% increased Attack Speed (rune)\n",
);

// ---------------------------------------------------------------- 3. synthetic
const LANGS = ["en", "ru", "ko", "de", "fr", "ja", "cmn-Hant", "es", "pt"];
const COUNTS = { en: 1, ru: 0.22, ko: 0.22, de: 0.1, fr: 0.1, ja: 0.1, "cmn-Hant": 0.1, es: 0.1, pt: 0.1 };

const readNdjson = (f) =>
  fs
    .readFileSync(f, "utf8")
    .split("\n")
    .filter(Boolean)
    .map((l) => JSON.parse(l));

async function loadLang(lang) {
  const cs = (await import(pathToFileURL(path.join(dataDir, lang, "client_strings.js")).href + `?${lang}`)).default;
  const items = readNdjson(path.join(dataDir, lang, "items.ndjson"));
  const stats = readNdjson(path.join(dataDir, lang, "stats.ndjson"));
  // words embedded in regexes of the client strings
  const tierWord = /\\\((.+?)\(\?<tier>/.exec(cs.MODIFIER_LINE.source)?.[1] ?? "Tier: ";
  const levelWord = /\(\?:(.+?)\[\^\\d,\]\*\(\?<level>/.exec(cs.REQUIRES_LINE.source)?.[1] ?? "Level";
  const strWord = /\(\?<str>\\d\+\)\[\^\\d,\]\*\(([^|)]+)/.exec(cs.REQUIRES_LINE.source)?.[1] ?? "Str";
  const dexWord = /\(\?<dex>\\d\+\)\[\^\\d,\]\*\(([^|)]+)/.exec(cs.REQUIRES_LINE.source)?.[1] ?? "Dex";
  const intWord = /\(\?<int>\\d\+\)\[\^\\d,\]\*\(([^|)]+)/.exec(cs.REQUIRES_LINE.source)?.[1] ?? "Int";
  return { lang, cs, items, stats, tierWord, levelWord, strWord, dexWord, intWord };
}

function makeGen(L, rng) {
  const { cs } = L;
  const pick = (a) => a[Math.floor(rng() * a.length)];
  const int = (lo, hi) => lo + Math.floor(rng() * (hi - lo + 1));
  const byCat = new Map();
  for (const i of L.items) {
    const k = i.craftable?.category ?? i.namespace;
    if (!k) continue;
    if (!byCat.has(k)) byCat.set(k, []);
    byCat.get(k).push(i);
  }
  const explicitStats = L.stats.filter(
    (s) => s.trade.ids?.explicit && s.matchers.some((m) => m.value == null && !m.negate && m.string.includes("#") && !m.string.includes("\n")),
  );
  const implicitStats = L.stats.filter(
    (s) => s.trade.ids?.implicit && s.matchers.some((m) => m.value == null && !m.negate && m.string.includes("#") && !m.string.includes("\n")),
  );
  const noValueStats = L.stats.filter(
    (s) => s.trade.ids?.explicit && s.matchers.every((m) => !m.string.includes("#") && !m.string.includes("\n")) && !s.trade.option,
  );
  const optionStats = L.stats.filter((s) => s.trade.ids?.explicit && s.trade.option && s.matchers.some((m) => m.value != null));

  const tagsPool = ["Damage", "Elemental", "Life", "Mana", "Defences", "Attribute", "Attack", "Caster", "Speed", "Resistance"];
  const modHeader = (kind, name, tier, tags) => {
    const t = tags.length ? ` — ${tags.join(", ")}` : "";
    switch (kind) {
      case "prefix": return `{ ${cs.PREFIX_MODIFIER} "${name}" (${L.tierWord}${tier})${t} }`;
      case "suffix": return `{ ${cs.SUFFIX_MODIFIER} "${name}" (${L.tierWord}${tier})${t} }`;
      case "implicit": return `{ ${cs.IMPLICIT_MODIFIER}${t} }`;
      case "unique": return `{ ${cs.UNIQUE_MODIFIER}${t} }`;
      case "desecrated": return `{ ${cs.DESECRATED_MODIFIER} ${cs.PREFIX_MODIFIER} "${name}" (${L.tierWord}${tier})${t} }`;
      case "fractured": return `{ ${cs.FRACTURED_MODIFIER} ${cs.SUFFIX_MODIFIER} "${name}" (${L.tierWord}${tier})${t} }`;
      case "crafted": return `{ ${cs.CRAFTED_MODIFIER} ${cs.SUFFIX_MODIFIER} "${name}" (${L.tierWord}${tier})${t} }`;
    }
  };
  const rollText = (matcher, withRange = true) => {
    let n = 0;
    const dec = rng() < 0.15;
    return matcher.replace(/#/g, () => {
      n += 1;
      const lo = int(2, 30);
      const hi = lo + int(0, 25);
      const v = int(lo, hi);
      const fmt = (x) => (dec ? `${x}.${int(1, 9)}` : `${x}`);
      const sign = n === 1 && /^(\+|-)/.test(matcher) ? "" : rng() < 0.2 ? "+" : "";
      return withRange ? `${sign}${fmt(v)}(${fmt(lo)}-${fmt(hi)})` : `${sign}${fmt(v)}`;
    });
  };
  const statLine = (s) => {
    const m = pick(s.matchers.filter((x) => x.value == null && !x.negate && x.string.includes("#") && !x.string.includes("\n")));
    return rollText(m.string);
  };
  const mods = (kind, n, pool, tagged = true) => {
    const out = [];
    for (let i = 0; i < n; i += 1) {
      const s = pick(pool);
      const tags = tagged ? [pick(tagsPool), pick(tagsPool)].filter((v, j, a) => a.indexOf(v) === j) : [];
      out.push(modHeader(kind, `Name${int(1, 99)}`, int(1, 9), tags));
      out.push(statLine(s));
    }
    return out.join("\n");
  };
  const requires = (cat) => {
    const parts = [`${L.levelWord} ${int(1, 80)}`];
    const attr = cat === "str" ? L.strWord : cat === "dex" ? L.dexWord : cat === "int" ? L.intWord : null;
    if (attr) parts.push(`${int(10, 150)} ${attr}`);
    return `${cs.REQUIRES}${parts.join(", ")}`;
  };
  const header = (cls, rarity, name, base) =>
    `${cs.ITEM_CLASS}${cls}\n${cs.RARITY}${rarity}\n${name}${base ? `\n${base}` : ""}\n--------\n`;

  const out = []; // [name, text]
  const add = (name, text) => out.push([name, text]);
  const rarities = [
    ["normal", cs.RARITY_NORMAL],
    ["magic", cs.RARITY_MAGIC],
    ["rare", cs.RARITY_RARE],
  ];

  // ---- armour
  for (const cat of ["Helmet", "Body Armour", "Gloves", "Boots", "Shield", "Focus", "Buckler"]) {
    const bases = (byCat.get(cat) ?? []).filter((b) => b.armour);
    if (!bases.length) continue;
    for (const [rk, rname] of rarities) {
      const b = pick(bases);
      const a = b.armour;
      const props = [];
      if (rng() < 0.3) props.push(`${cs.QUALITY}+${int(1, 20)}% (augmented)`);
      if (a.ar) props.push(`${cs.ARMOUR}${int(a.ar[0], a.ar[1])}${rng() < 0.5 ? " (augmented)" : ""}`);
      if (a.ev) props.push(`${cs.EVASION}${int(a.ev[0], a.ev[1])}`);
      if (a.es) props.push(`${cs.ENERGY_SHIELD}${int(a.es[0], a.es[1])}`);
      if (cat === "Shield" || cat === "Buckler") props.push(`${cs.BLOCK_CHANCE}${int(20, 35)}%`);
      let name = b.name;
      let sections = [props.join("\n"), requires(pick(["str", "dex", "int"])), `${cs.ITEM_LEVEL}${int(1, 84)}`];
      if (rk === "normal") name = `${rng() < 0.5 ? "" : "Superior "}${b.name}`.trim();
      if (rk !== "normal") sections.push(mods("implicit", 1, implicitStats, true));
      if (rk === "magic") {
        name = `Pulsing ${b.name} of Nourishment`;
        sections.push(mods("prefix", 1, explicitStats) + "\n" + mods("suffix", 1, explicitStats));
      }
      if (rk === "rare") {
        sections.push(mods("prefix", int(1, 3), explicitStats) + "\n" + mods("suffix", int(1, 3), explicitStats));
      }
      if (rng() < 0.15) sections.push(cs.CORRUPTED);
      const rareName = `Doom ${pick(["Veil", "Crest", "Grip", "Wrap"])}`;
      add(
        `${kebab(cat)}-${rk}`,
        header(cat, rname, rk === "rare" ? rareName : name, rk === "rare" ? b.name : undefined) + sections.filter(Boolean).join("\n--------\n") + "\n",
      );
    }
  }

  // ---- weapons
  const weaponCats = ["Bow", "Crossbow", "One Hand Mace", "Two Hand Mace", "One Hand Sword", "Two Hand Sword", "One Hand Axe", "Dagger", "Spear", "Flail", "Staff", "Warstaff", "Wand", "Sceptre", "Talisman", "Quiver", "Claw"];
  for (const cat of weaponCats) {
    const bases = byCat.get(cat);
    if (!bases) continue;
    for (const [rk, rname] of rarities.filter((_, i) => i > 0 || rng() < 0.5)) {
      const b = pick(bases);
      const props = [];
      if (cat !== "Quiver") {
        if (rng() < 0.5) props.push(`${cs.QUALITY}+${int(1, 20)}% (augmented)`);
        if (!["Staff", "Wand", "Sceptre"].includes(cat)) {
          props.push(`${cs.PHYSICAL_DAMAGE}${int(5, 40)}${cs.HYPHEN}${int(41, 140)}${rng() < 0.5 ? " (augmented)" : ""}`);
          if (rng() < 0.5) props.push(`${cs.ELEMENTAL_DAMAGE}${int(5, 30)}${cs.HYPHEN}${int(31, 60)} (fire), ${int(2, 9)}${cs.HYPHEN}${int(10, 20)} (cold)`);
          props.push(`${cs.CRIT_CHANCE}${int(5, 9)}.${int(0, 99).toString().padStart(2, "0")}%`);
          props.push(`${cs.ATTACK_SPEED}1.${int(0, 99).toString().padStart(2, "0")}`);
          if (cat === "Crossbow") props.push(`${cs.RELOAD_SPEED}0.${int(60, 99)}`);
        } else if (cat === "Sceptre") {
          props.push(`${cs.BASE_SPIRIT}${int(50, 120)}`);
        }
      }
      const sockets = rng() < 0.4 ? `${cs.SOCKETS}${pick(["S", "S S", "S S S"])}` : "";
      const sections = [props.join("\n"), requires(pick(["str", "dex", "int"])), sockets, `${cs.ITEM_LEVEL}${int(1, 84)}`];
      let name = b.name;
      if (rk === "magic") {
        name = `Reaver's ${b.name} of Stunning`;
        sections.push(mods("prefix", 1, explicitStats) + "\n" + mods("suffix", 1, explicitStats));
      } else if (rk === "rare") {
        sections.push(mods("implicit", 1, implicitStats));
        sections.push(
          mods("prefix", int(1, 3), explicitStats) + "\n" + mods("suffix", int(1, 3), explicitStats) + (rng() < 0.4 ? "\n" + mods("desecrated", 1, explicitStats) : ""),
        );
      }
      if (rng() < 0.2) sections.push(cs.CORRUPTED);
      add(`${kebab(cat)}-${rk}`, header(cat, rname, rk === "rare" ? "Doom Storm" : name, rk === "rare" ? b.name : undefined) + sections.filter(Boolean).join("\n--------\n") + "\n");
    }
  }

  // ---- jewellery, flasks, charms, jewels, tablets, relics
  for (const cat of ["Ring", "Amulet", "Belt", "Flask", "Charm", "Jewel", "TowerAugment", "Relic"]) {
    const bases = byCat.get(cat);
    if (!bases) continue;
    for (const [rk, rname] of rarities.filter((_, i) => i > 0)) {
      const b = pick(bases);
      const props = [];
      if (["Ring", "Amulet", "Belt", "Jewel"].includes(cat) && rng() < 0.5) props.push(`${cs.QUALITY}+${int(1, 20)}% (augmented)`);
      if (cat === "Belt") props.push(`${cs.CHARM_SLOTS}${int(1, 3)}`);
      if (cat === "Flask" || cat === "Charm") props.push(`${cs.QUALITY}+${int(1, 20)}% (augmented)`);
      const sections = [props.join("\n"), cat === "Ring" || cat === "Amulet" ? `${cs.REQUIRES}${L.levelWord} ${int(1, 80)}` : "", `${cs.ITEM_LEVEL}${int(1, 84)}`];
      if (rng() < 0.6) sections.push(mods("implicit", 1, implicitStats));
      if (rk === "magic") sections.push(mods("prefix", 1, explicitStats) + "\n" + mods("suffix", 1, explicitStats));
      else sections.push(mods("prefix", int(1, 3), explicitStats) + "\n" + mods("suffix", int(1, 3), explicitStats) + (rng() < 0.3 ? "\n" + mods("fractured", 1, explicitStats) : "") + (rng() < 0.3 ? "\n" + mods("crafted", 1, explicitStats) : ""));
      if (rng() < 0.2) sections.push(`${cs.PRICE_NOTE}~b/o ${int(1, 99)} exalted`);
      if (rng() < 0.15) sections.push(cs.CORRUPTED);
      if (rng() < 0.1) sections.push(cs.MIRRORED);
      add(`${kebab(cat)}-${rk}`, header(cat, rname, rk === "rare" ? "Doom Loop" : `Pulsing ${b.name} of Warmth`, rk === "rare" ? b.name : undefined) + sections.filter(Boolean).join("\n--------\n") + "\n");
    }
  }

  // ---- waystones
  for (const b of (byCat.get("Map") ?? []).filter((_, i) => i % 5 === 0).slice(0, 3)) {
    const tier = b.map?.tier ?? 1;
    const props = [
      `${cs.WAYSTONE_REVIVES}${int(0, 6)} (augmented)`,
      `${cs.WAYSTONE_PACK_SIZE}+${int(10, 60)}% (augmented)`,
      `${cs.WAYSTONE_MAGIC_MONSTERS}+${int(10, 60)}% (augmented)`,
      `${cs.WAYSTONE_RARE_MONSTERS}+${int(10, 60)}% (augmented)`,
      `${cs.WAYSTONE_DROP_CHANCE}+${int(10, 120)}% (augmented)`,
      `${cs.WAYSTONE_RARITY}+${int(5, 30)}% (augmented)`,
    ].join("\n");
    add(`waystone-t${tier}`, header(cat0("Waystones"), cs.RARITY_RARE, "Desolate Route", b.name) + [props, `${cs.ITEM_LEVEL}${int(60, 82)}`, mods("prefix", 2, explicitStats, false) + "\n" + mods("suffix", 2, explicitStats, false)].join("\n--------\n") + "\n");
  }
  function cat0(x) { return x; }

  // ---- currency & misc stackables
  for (const b of (byCat.get("Currency") ?? []).filter((_, i) => i % 40 === 0).slice(0, 5)) {
    add(`currency-${kebab(b.refName).slice(0, 24)}`, header(cat0("Stackable Currency"), cs.RARITY_CURRENCY, b.name) + `${cs.STACK_SIZE}${int(1, 9)}${pick(["", ",", " "])}${int(0, 9)}/${pick([10, 20, 40])}\n`.replace(/^([^\n]*)\n$/, "$1\n") + "--------\nSomething happens when used.\n");
  }
  for (const cat of ["Omen", "TowerAugment", "PinnacleKey", "VaultKey", "BrequelFruit", "Breachstone", "MiscMapItem"]) {
    const bases = byCat.get(cat);
    if (!bases) continue;
    const b = pick(bases);
    add(`misc-${kebab(cat)}`, header(cat0(cat), cs.RARITY_CURRENCY, b.name) + `${cs.STACK_SIZE}${int(1, 5)}/10\n--------\n${cs.AREA_LEVEL}${int(60, 80)}\n${cs.TRIAL_COUNT}${int(1, 4)}\n--------\nUse it somewhere.\n`);
  }
  for (const b of (byCat.get("MiscMapItem") ?? []).filter((b) => b.refName === "Djinn Barya" || b.refName === "Inscribed Ultimatum")) {
    add(`trial-${kebab(b.refName)}`, header(cat0("Miscellaneous Map Items"), cs.RARITY_NORMAL, b.name) + `${cs.AREA_LEVEL}${int(60, 80)}\n${cs.TRIAL_COUNT}${int(1, 4)}\n${b.refName === "Inscribed Ultimatum" ? cs.ULTIMATUM_VICTORIOUS : ""}\n--------\nText.\n`);
  }
  for (const b of (byCat.get("Uncut Skill Gem") ?? byCat.get("UncutSkillGem") ?? []).slice(0, 2)) {
    add(`uncut-${kebab(b.refName)}-${int(1, 99)}`, header(cat0("Uncut Skill Gems"), cs.RARITY_CURRENCY, `${b.name} (Level ${int(1, 20)})`) + "Creates a Skill Gem\n--------\nRight click.\n");
  }

  // ---- gems
  for (const cat of ["Active Skill Gem", "Support Skill Gem", "MetaSkillGem"]) {
    for (const b of Array.from({ length: 2 }, () => pick(byCat.get(cat) ?? [{ name: "x", refName: "x" }]))) {
      const lines = [`Spell, AoE, Fire`, `${cs.GEM_LEVEL}${int(1, 20)}${rng() < 0.3 ? " (Max)" : ""}`, `${cs.QUALITY}+${int(1, 20)}% (augmented)`].join("\n");
      add(`gem-${kebab(cat)}-${int(1, 99)}`, header(cat0("Skill Gems"), cs.RARITY_GEM, b.name) + [lines, requires("int"), "Deals fire damage.", `${cs.SOCKETS}${pick(["G G", "G G G"])}`].join("\n--------\n") + "\n");
    }
  }

  // ---- uniques
  const uniques = L.items.filter((i) => i.namespace === "UNIQUE" && i.name && i.unique);
  const baseTrans = new Map(L.items.filter((i) => i.namespace === "ITEM").map((i) => [i.refName, i.name]));
  for (let k = 0; k < 14; k += 1) {
    const u = pick(uniques);
    const base = baseTrans.get(u.unique.base);
    if (!base) { k -= 0; continue; }
    const baseItem = L.items.find((i) => i.namespace === "ITEM" && i.refName === u.unique.base);
    const props = [];
    const a = baseItem?.armour;
    if (a?.ar) props.push(`${cs.ARMOUR}${int(a.ar[0], a.ar[1])} (augmented)`);
    if (a?.es) props.push(`${cs.ENERGY_SHIELD}${int(a.es[0], a.es[1])}`);
    const sections = [props.join("\n"), `${cs.ITEM_LEVEL}${int(1, 84)}`, mods("unique", int(2, 5), explicitStats) , rng() < 0.2 ? cs.CORRUPTED : "", rng() < 0.1 ? cs.FOIL_UNIQUE : ""];
    add(`unique-${kebab(u.refName).slice(0, 28)}-${k}`, header(cat0(baseItem?.craftable?.category ?? "Items"), cs.RARITY_UNIQUE, u.name, base) + sections.filter(Boolean).join("\n--------\n") + "\n");
  }

  // ---- special stat shapes: option stats, no-value stats, multi-line
  add("rare-option-and-flag-stats", header(cat0("Amulets"), cs.RARITY_RARE, "Doom Charm", pick(byCat.get("Amulet") ?? [{ name: "x" }]).name) + [`${cs.ITEM_LEVEL}${int(1, 84)}`, [modHeader("prefix", "Odd", 3, ["Misc"]), ...Array.from({ length: 2 }, () => pick(noValueStats).matchers[0].string), ...Array.from({ length: 2 }, () => pick(optionStats).matchers.find((m) => m.value != null).string)].join("\n")].join("\n--------\n") + "\n");
  add("rare-unscalable-reminder", header(cat0("Amulets"), cs.RARITY_RARE, "Doom Charm", pick(byCat.get("Amulet") ?? [{ name: "x" }]).name) + [`${cs.ITEM_LEVEL}${int(1, 84)}`, [modHeader("suffix", "Odd", 3, []), statLine(pick(explicitStats)) + cs.UNSCALABLE_VALUE, "(Reminder text in parentheses)", statLine(pick(explicitStats))].join("\n")].join("\n--------\n") + "\n");

  return out;
}

for (const lang of LANGS) {
  const L = await loadLang(lang);
  const rng = mulberry32(0xc0ffee + lang.length * 977 + lang.charCodeAt(0));
  const all = makeGen(L, rng);
  // en: everything; others: a deterministic subset
  const keep = COUNTS[lang];
  const seen = new Map();
  for (const [name, text] of all) {
    if (keep < 1 && rng() > keep) continue;
    const n = (seen.get(name) ?? 0) + 1;
    seen.set(name, n);
    write(lang, `syn-${name}${n > 1 ? `-${n}` : ""}`, text);
  }
}

console.log(`wrote ${written} fixtures to ${path.relative(repo, outDir)}`);
