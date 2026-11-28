import type { Item } from "./api";

export function initials(title: string): string {
  const parts = title.split(/\s+/).filter(Boolean).slice(0, 2);
  return parts.map((w) => w.charAt(0).toUpperCase()).join("") || "?";
}

export function parseDate(s?: string | null): Date | null {
  if (!s) return null;
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(s);
  if (m) return new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]));
  const d = new Date(s);
  return isNaN(d.getTime()) ? null : d;
}

export function fmtDate(s?: string | null): string {
  const d = parseDate(s);
  return d ? d.toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" }) : "TBA";
}

export function fmtDateTime(s?: string | null): string {
  const d = parseDate(s);
  return d ? d.toLocaleString() : "";
}

export function relativeDays(s?: string | null): string {
  const d = parseDate(s);
  if (!d) return "";
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  const day = new Date(d);
  day.setHours(0, 0, 0, 0);
  const n = Math.round((day.getTime() - today.getTime()) / 86400000);
  if (n === 0) return "today";
  if (n === 1) return "tomorrow";
  if (n === -1) return "yesterday";
  return n > 0 ? `in ${n} days` : `${-n} days ago`;
}

const pad2 = (n: number) => n.toString().padStart(2, "0");

export function epCode(season: number, number: number | null): string {
  return `S${pad2(season)}E${number == null ? "??" : pad2(number)}`;
}

export function epDate(ep: { airstamp: string | null; airdate: string | null }): string | null {
  return ep.airstamp ?? ep.airdate;
}

export interface ReleaseInfo {
  text: string;
  /** Chip for the card art: green "Released", or the status for alpha, beta and early access. */
  chip: { text: string; tone: "released" | "status" } | null;
}

const PRE_RELEASE = ["Alpha", "Beta", "Early Access"];
const NOT_AVAILABLE = ["Cancelled", "Delisted", "Offline", "Rumored"];

/** Release wording for a game, computed from its stored date and status. */
export function gameRelease(item: Item): ReleaseInfo {
  const date = item.releaseDate;
  const status = item.status;
  const precision = item.extra?.releasePrecision ?? "day";
  const dateText = date ? (precision === "day" ? fmtDate(date) : item.extra?.releaseLabel ?? fmtDate(date)) : null;
  const today = new Date();
  const todayIso = `${today.getFullYear()}-${pad2(today.getMonth() + 1)}-${pad2(today.getDate())}`;
  const released = date ? date <= todayIso : status === "Released";

  let text: string;
  if (dateText) text = `${released ? "Released" : "Releasing"} ${dateText}`;
  else text = released ? "Released" : "Release date TBD";
  if (status && (PRE_RELEASE.includes(status) || NOT_AVAILABLE.includes(status))) text += ` (${status})`;

  let chip: ReleaseInfo["chip"] = null;
  if (released && !(status && NOT_AVAILABLE.includes(status))) {
    chip = status && PRE_RELEASE.includes(status) ? { text: status, tone: "status" } : { text: "Released", tone: "released" };
  }
  return { text, chip };
}

/** Games in To-Play show their release info in place of the stored subtitle. */
export function displaySubtitle(item: Item): string | null {
  return item.category === "game" && item.section === "todo" ? gameRelease(item).text : item.subtitle;
}
