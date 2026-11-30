import { useCallback, useRef, useState } from "react";
import { api, CATEGORY_META, Item, SeriesSummary, seriesTerms } from "../api";
import { usePrefs } from "../prefs";
import { usePromptRating } from "../ratePrompt";
import { gameRelease, stackLayout } from "../utils";
import Art from "./Art";
import DropdownMenu from "./DropdownMenu";
import type { CardDnd } from "./MediaCard";
import { TextPromptDialog } from "./SeriesDialogs";

/** Share of the card width exposed by each stacked entry. */
const PEEK = 9;
const MAX_BEHIND = 2;

interface Props {
  series: SeriesSummary;
  /** The entries the card stacks, in series order. At least two. */
  items: Item[];
  onOpen: (seriesId: number) => void;
  onOpenItem: (id: number) => void;
  onChanged: () => void;
  onError: (msg: string) => void;
  dnd?: CardDnd;
}

export default function SeriesCard({ series, items, onOpen, onOpenItem, onChanged, onError, dnd }: Props) {
  const [menuOpen, setMenuOpen] = useState(false);
  const [confirm, setConfirm] = useState<"ungroup" | "delete" | null>(null);
  const [renaming, setRenaming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [previewId, setPreviewId] = useState<number | null>(null);
  const btnRef = useRef<HTMLButtonElement>(null);
  const { seriesHoverPreview } = usePrefs();
  const promptRating = usePromptRating();

  const closeMenu = useCallback(() => { setMenuOpen(false); setConfirm(null); }, []);

  const run = async (fn: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await fn();
      onChanged();
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
      closeMenu();
    }
  };

  const terms = seriesTerms(series.category);
  const isBook = series.category === "book";
  const section = isBook ? series.section : items[0].section;
  const { main, behind, front } = stackLayout(items);
  const shownBehind = behind.slice(0, MAX_BEHIND);
  const inset = shownBehind.length * PEEK;
  const otherSections = CATEGORY_META[series.category].sections.filter((s) => s.key !== section);
  const releaseChip = series.category === "game" && section === "todo" ? gameRelease(main).chip : null;
  const allDone = items.every((i) => i.section === "done");
  const yearList = items.map((i) => i.releaseDate?.slice(0, 4)).filter((y): y is string => !!y && /^\d{4}$/.test(y)).sort();
  const years = yearList.length === 0 ? "" : yearList[0] === yearList[yearList.length - 1] ? yearList[0] : `${yearList[0]} - ${yearList[yearList.length - 1]}`;

  // Layers from back to front. Each is a real element, so its hit area always moves with it.
  const layers: { item: Item; kind: "behind" | "main" | "front"; rest: number; z: number }[] = [
    ...[...shownBehind].reverse().map((item, i) => ({ item, kind: "behind" as const, rest: i * PEEK, z: i + 1 })),
    { item: main, kind: "main" as const, rest: inset, z: 10 },
    ...(front ? [{ item: front, kind: "front" as const, rest: 100 - PEEK, z: 20 }] : []),
  ];
  const width = 100 - inset;
  const previewIndex = seriesHoverPreview ? layers.findIndex((l) => l.item.id === previewId) : -1;
  const previewed = previewIndex >= 0 ? layers[previewIndex] : null;

  /**
   * Resting layout, except that previewing a left card moves every layer above it off to its right,
   * and previewing the right card slides it left over the main card.
   */
  const leftOf = (idx: number): number => {
    if (!previewed) return layers[idx].rest;
    if (previewed.kind === "front") return idx === previewIndex ? inset : layers[idx].rest;
    if (idx <= previewIndex) return layers[idx].rest;
    return previewed.rest + width + (idx - previewIndex - 1) * PEEK;
  };

  return (
    <div
      className={`card series-card${dnd?.dragging ? " dragging" : ""}${dnd?.over ? " drop-target" : ""}`}
      onClick={() => onOpen(series.id)}
      draggable={!!dnd}
      onDragStart={(e) => {
        if (!dnd) return;
        e.dataTransfer.effectAllowed = "move";
        e.dataTransfer.setData("text/plain", `series-${series.id}`);
        dnd.onDragStart();
      }}
      onDragEnd={dnd?.onDragEnd}
      onDragOver={(e) => {
        if (!dnd) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "move";
      }}
      onDragEnter={(e) => {
        if (!dnd) return;
        e.stopPropagation();
        dnd.onDragEnter();
      }}
      onDrop={(e) => {
        if (!dnd) return;
        e.preventDefault();
        e.stopPropagation();
        dnd.onDrop();
      }}
    >
      <div className="card-art stack" onMouseLeave={() => setPreviewId(null)}>
        {layers.map((l, idx) => {
          const previewing = previewed === l;
          return (
            <div
              className={`stack-layer ${l.kind}${previewing ? " preview" : ""}`}
              key={l.item.id}
              title={l.item.title}
              style={{ left: `${leftOf(idx)}%`, width: `${width}%`, zIndex: previewing && l.kind === "front" ? 25 : l.z }}
              onMouseMove={() => {
                if (!seriesHoverPreview) return;
                const id = l.kind === "main" ? null : l.item.id;
                setPreviewId((cur) => (cur === id ? cur : id));
              }}
            >
              <Art src={l.item.imageUrl} title={l.item.title} />
            </div>
          );
        })}
        <span className="card-badge" title={`${items.length} ${terms.unit}s`}>
          {items.length} {terms.unit}s
        </span>
        {main.rating > 0 && <span className={`card-rating${releaseChip ? " above-chip" : ""}`}>★ {main.rating}</span>}
        {releaseChip && <span className={`card-chip ${releaseChip.tone}`}>{releaseChip.text.toUpperCase()}</span>}
        <span className="card-kind">SERIES</span>
      </div>
      <div className="card-title" title={series.title}>{series.title}</div>
      {(years || series.authors) && <div className="card-sub">{[years, series.authors].filter(Boolean).join(" · ")}</div>}

      <div className="card-controls" onClick={(e) => e.stopPropagation()}>
        <button ref={btnRef} className={`card-menu-btn ${menuOpen ? "open" : ""}`} title="Actions"
          onClick={() => (menuOpen ? closeMenu() : setMenuOpen(true))}>⋯</button>
        <DropdownMenu anchorRef={btnRef} open={menuOpen} onClose={closeMenu}>
          <button onClick={() => { closeMenu(); onOpen(series.id); }}>Open series</button>
          <button onClick={() => { closeMenu(); onOpenItem(main.id); }}>Open “{main.title}”</button>
          {isBook ? (
            <>
              {otherSections.map((s) => (
                <button key={s.key} disabled={busy}
                  onClick={() => run(() => api.moveEntry(series.category, { kind: "series", id: series.id }, s.key, null))}>
                  Move whole series to {s.label}
                </button>
              ))}
              <button disabled={busy} onClick={() => run(() => api.setSeriesRead(series.category, series.id, !allDone))}>
                {allDone ? `Mark all as ${terms.notDone.toLowerCase()}` : `Mark all as ${terms.done.toLowerCase()}`}
              </button>
            </>
          ) : (
            otherSections.map((s) => (
              <button key={s.key} disabled={busy} onClick={() => run(async () => {
                const moved = await api.setSection(series.category, main.id, s.key);
                if (main.section !== "done") promptRating(moved);
              })}>
                Move “{main.title}” to {s.label}
              </button>
            ))
          )}
          <button onClick={() => { closeMenu(); setRenaming(true); }}>Rename series…</button>
          <hr />
          {confirm === "ungroup" ? (
            <button disabled={busy} onClick={() => run(() => api.ungroupSeries(series.category, series.id))}>Confirm: ungroup (keep {terms.unit}s)</button>
          ) : (
            <button onClick={() => setConfirm("ungroup")}>Ungroup series</button>
          )}
          {confirm === "delete" ? (
            <button className="danger" disabled={busy} onClick={() => run(() => api.deleteSeries(series.category, series.id))}>
              Confirm: delete series and its {series.bookCount} {terms.unit}s
            </button>
          ) : (
            <button className="danger" onClick={() => setConfirm("delete")}>Remove series and all its {terms.unit}s</button>
          )}
        </DropdownMenu>
      </div>

      {renaming && (
        <TextPromptDialog
          title="Rename series"
          label="Series name"
          initial={series.title}
          onClose={() => setRenaming(false)}
          onSubmit={async (name) => { setRenaming(false); await run(() => api.renameSeries(series.category, series.id, name)); }}
        />
      )}
    </div>
  );
}
