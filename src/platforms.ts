import type { Item } from "./api";

export interface PlatformDef {
  label: string;
  /** IGDB platform name. */
  name: string;
  /** Names of older-generation platforms whose games this one also plays. */
  includes?: string[];
  /** Lowercase spellings seen in a game's stored platform list. */
  aliases: string[];
}

/** The platforms shown up front. Everything else is reached through search. */
export const CURATED: PlatformDef[] = [
  { label: "PC", name: "PC (Microsoft Windows)", aliases: ["pc", "pc (microsoft windows)", "windows"] },
  { label: "Mac", name: "Mac", aliases: ["mac"] },
  { label: "Linux", name: "Linux", aliases: ["linux"] },
  { label: "PlayStation 5", name: "PlayStation 5", includes: ["PlayStation 4"], aliases: ["ps5", "playstation 5"] },
  { label: "PlayStation 4", name: "PlayStation 4", aliases: ["ps4", "playstation 4"] },
  { label: "Xbox Series X|S", name: "Xbox Series X|S", includes: ["Xbox One"], aliases: ["series x|s", "xsx", "xbox series x|s"] },
  { label: "Xbox One", name: "Xbox One", aliases: ["xone", "xbox one"] },
  { label: "Switch 2", name: "Nintendo Switch 2", includes: ["Nintendo Switch"], aliases: ["switch 2", "nintendo switch 2"] },
  { label: "Switch", name: "Nintendo Switch", aliases: ["switch", "nsw", "nintendo switch"] },
  { label: "iOS", name: "iOS", aliases: ["ios"] },
  { label: "Android", name: "Android", aliases: ["android"] },
];

export function platformLabel(name: string): string {
  return CURATED.find((p) => p.name === name)?.label ?? name;
}

/** Selected names plus the older platforms they can also play. */
function effective(selected: string[]): Set<string> {
  const out = new Set(selected);
  for (const d of CURATED) if (out.has(d.name)) d.includes?.forEach((n) => out.add(n));
  return out;
}

/** True when nothing is selected (all platforms) or the game is on a selected platform. */
export function matchesPlatforms(gamePlatforms: string[], selected: string[]): boolean {
  if (selected.length === 0) return true;
  const want = effective(selected);
  return gamePlatforms.some((p) => want.has(p));
}

/** Curated platforms that appear in a good share of the library's games. A starting suggestion only. */
export function inferPlatforms(games: Item[]): string[] {
  const lists = games
    .map((g) => g.extra?.facts?.find((f) => f.label === "Platforms")?.value)
    .filter((v): v is string => !!v)
    .map((v) => v.split(",").map((s) => s.trim().toLowerCase()));
  if (lists.length === 0) return [];
  return CURATED.filter((d) => lists.filter((l) => l.some((t) => d.aliases.includes(t))).length / lists.length >= 0.3).map((d) => d.name);
}

type Family = "pc" | "playstation" | "xbox" | "nintendo" | "mobile" | "other";

const FAMILY_ORDER: Family[] = ["pc", "playstation", "xbox", "nintendo", "mobile", "other"];

const FAMILY_PATTERNS: [Family, RegExp][] = [
  ["pc", /^(pc|windows|win|mac|macos|linux|dos|steamos|pc \(microsoft windows\))$/],
  ["playstation", /^(ps\d?|psp|ps vita|vita|psvr2?|playstation( \d| vita| portable)?)$/],
  ["xbox", /^(xbox( 360| one| series x\|s)?|x360|xone|xsx|series x\|s)$/],
  ["nintendo", /^(switch( 2)?|nsw2?|wii( u)?|wiiu|n64|nes|snes|gb|gbc|gba|ds|3ds|nintendo .+)$/],
  ["mobile", /^(ios|android)$/],
];

/** Oldest to newest within a console line. */
const GENERATIONS = [
  "pc", "mac", "linux", "ps", "ps2", "psp", "ps3", "ps vita", "vita", "ps4", "psvr", "ps5", "psvr2",
  "xbox", "x360", "xbox 360", "xone", "xbox one", "xsx", "series x|s",
  "nes", "snes", "n64", "gb", "gbc", "gba", "ds", "3ds", "wii", "wii u", "wiiu", "switch", "nsw", "switch 2", "nsw2",
];

function familyOf(token: string): Family | null {
  const t = token.toLowerCase();
  return FAMILY_PATTERNS.find(([, re]) => re.test(t))?.[0] ?? null;
}

export interface PlatformTag {
  text: string;
  selected: boolean;
}

const MAX_TAGS = 6;

/** Rough popularity of each line, most played first. */
const POPULARITY: Family[] = ["pc", "playstation", "xbox", "nintendo", "mobile", "other"];

/** Compact card text for a full IGDB platform name. */
export function shortPlatform(name: string): string {
  if (name === "PC (Microsoft Windows)") return "PC";
  if (name === "Xbox Series X|S") return "Series X|S";
  return name.replace(/^PlayStation (\d)/, "PS$1").replace(/^Nintendo (?=Switch)/, "");
}

interface Tag extends PlatformTag {
  index: number;
  family: Family;
}

function orderTags(tags: Tag[]): PlatformTag[] {
  const rank = (t: Tag) => {
    const i = GENERATIONS.indexOf(t.text.toLowerCase());
    return i < 0 ? Number.MAX_SAFE_INTEGER : i;
  };
  const wanted = new Set<Family>(tags.filter((t) => t.selected).map((t) => t.family));
  const lineOrder = (f: Family) => (wanted.has(f) ? 0 : 1000) + POPULARITY.indexOf(f);
  const first = new Map<Family, number>();
  for (const t of tags) if (!first.has(t.family)) first.set(t.family, t.index);
  const cmp = (a: Tag, b: Tag) =>
    lineOrder(a.family) - lineOrder(b.family) || (a.family === "other" ? (first.get(a.family) ?? 0) - (first.get(b.family) ?? 0) : 0) ||
    rank(a) - rank(b) || a.index - b.index;
  let keep = [...tags].sort(cmp);
  if (keep.length > MAX_TAGS) {
    const extra = keep.filter((t) => !t.selected);
    const room = Math.max(MAX_TAGS - keep.filter((t) => t.selected).length, 0);
    const dropped = new Set(extra.slice(room));
    keep = keep.filter((t) => !dropped.has(t));
  }
  return keep.map(({ text, selected }) => ({ text, selected }));
}

/** Short, ordered platform tags for a game's full platform names, flagging the selected ones. */
export function arrangePlatforms(platformNames: string[], selected: string[]): PlatformTag[] {
  const chosen = new Set(selected);
  const tags: Tag[] = [];
  platformNames.forEach((name, index) => {
    const text = shortPlatform(name);
    if (tags.some((t) => t.text === text)) return;
    tags.push({ text, index, family: familyOf(text) ?? "other", selected: chosen.has(name) });
  });
  return orderTags(tags);
}
