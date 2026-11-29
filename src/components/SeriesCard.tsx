import { useCallback, useRef, useState } from "react";
import { api, CATEGORY_META, Item, SeriesSummary, seriesTerms } from "../api";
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

  const farthestFirst = [...shownBehind].reverse();
  const width = 100 - inset;
  const previewBehind = farthestFirst.findIndex((it) => it.id === previewId);
  const previewFront = front != null && previewId === front.id;
  /** Shift that slides the layers above a previewed left card clear of it. */
  const slide = previewBehind >= 0 ? width + previewBehind * PEEK - inset : 0;

  /**
   * A left strip under the pointer previews that entry, wherever the current preview is. A
   * preview holds while the pointer is over its revealed art and clears over the strips that slid aside.
   */
  const onPreviewMove = (e: React.MouseEvent<HTMLDivElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const x = ((e.clientX - r.left) / r.width) * 100;
    const strip = (): number | null =>
      x < inset ? farthestFirst[Math.min(Math.floor(x / PEEK), farthestFirst.length - 1)].id : null;
    let id: number | null;
    if (x < inset) id = strip();
    else if (previewFront) id = previewId;
    else if (previewBehind >= 0) id = x < width + previewBehind * PEEK ? previewId : null;
    else id = front && x > 100 - PEEK ? front.id : null;
    setPreviewId((cur) => (cur === id ? cur : id));
  };

  const layer = (it: Item, cls: string, left: number, z: number) => {
    const previewing = previewId === it.id;
    return (
      <div
        className={`stack-layer ${cls}${previewing ? " preview" : ""}`}
        key={it.id}
        title={it.title}
        style={{ left: `${previewFront && previewing ? inset : left}%`, width: `${width}%`, zIndex: previewFront && previewing ? 25 : z }}
      >
        <Art src={it.imageUrl} title={it.title} />
      </div>
    );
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
      <div className="card-art stack" onMouseMove={onPreviewMove} onMouseLeave={() => setPreviewId(null)}>
        {farthestFirst.map((it, i) => layer(it, "behind", i * PEEK + (i > previewBehind ? slide : 0), i + 1))}
        <div className="stack-layer main" style={{ left: `${inset + slide}%`, width: `${width}%`, zIndex: 10 }}>
          <Art src={main.imageUrl} title={main.title} />
        </div>
        {front && layer(front, "front", 100 - PEEK + slide, 20)}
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
              <button key={s.key} disabled={busy} onClick={() => run(() => api.setSection(series.category, main.id, s.key))}>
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
