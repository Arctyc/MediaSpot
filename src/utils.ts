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

/** Past and future wording for fact labels that hold a date. */
const TENSE_LABELS: Record<string, [past: string, future: string]> = {
  Released: ["Released", "Releases"],
  Releases: ["Released", "Releases"],
  Premiered: ["Premiered", "Premieres"],
  Premieres: ["Premiered", "Premieres"],
  Published: ["Published", "Publishes"],
  Publishes: ["Published", "Publishes"],
};

/** A fact label worded for whether its date is in the future. Stored labels may be out of date. */
export function factLabel(label: string, value: string): string {
  const pair = TENSE_LABELS[label];
  if (!pair) return label;
  const m = /^(\d{4})(?:-(\d{2})-(\d{2}))?/.exec(value.trim());
  if (!m) return pair[0];
  const now = new Date();
  const future = m[2]
    ? new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3])).getTime() > new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime()
    : Number(m[1]) > now.getFullYear();
  return future ? pair[1] : pair[0];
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

export interface StackLayout {
  main: Item;
  /** Earlier entries, nearest to the main card first. */
  behind: Item[];
  /** The next later entry, shown overlapping the main card. */
  front: Item | null;
}

/**
 * Card art layout for a stack of series entries given in series order. A book stack holds the
 * whole series and leads with the entry being read, else the first unread, else the last.
 * A game stack holds one section's entries: Completed leads with the latest, others the earliest.
 */
export function stackLayout(items: Item[]): StackLayout {
  let mainIndex: number;
  if (items[0].category === "book") {
    const reading = items.findIndex((i) => i.section === "active");
    const unread = items.findIndex((i) => i.section === "todo");
    mainIndex = reading >= 0 ? reading : unread >= 0 ? unread : items.length - 1;
  } else {
    mainIndex = items[0].section === "done" ? items.length - 1 : 0;
  }
  return {
    main: items[mainIndex],
    behind: items.slice(0, mainIndex).reverse(),
    front: items[mainIndex + 1] ?? null,
  };
}

/** Series order: position, then release date, then title. */
export function bySeriesOrder(a: Item, b: Item): number {
  if ((a.seriesPosition == null) !== (b.seriesPosition == null)) return a.seriesPosition == null ? 1 : -1;
  if (a.seriesPosition != null && b.seriesPosition != null && a.seriesPosition !== b.seriesPosition) {
    return a.seriesPosition - b.seriesPosition;
  }
  const da = a.releaseDate ?? "";
  const db = b.releaseDate ?? "";
  if (da !== db) return da === "" ? 1 : db === "" ? -1 : da < db ? -1 : 1;
  return a.title.localeCompare(b.title, undefined, { sensitivity: "base" });
}
