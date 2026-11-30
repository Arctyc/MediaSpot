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
