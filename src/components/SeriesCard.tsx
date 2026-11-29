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
  /** The series' entries in this section, in series order. At least two. */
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
  const section = items[0].section;
  const { main, behind, front } = stackLayout(items, section);
  const shownBehind = behind.slice(0, MAX_BEHIND);
  const inset = shownBehind.length * PEEK;
  const otherSections = CATEGORY_META[series.category].sections.filter((s) => s.key !== section);
  const releaseChip = series.category === "game" && section === "todo" ? gameRelease(main).chip : null;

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
      <div className="card-art stack">
        {[...shownBehind].reverse().map((it, i) => (
          <div className="stack-layer behind" key={it.id} style={{ left: `${i * PEEK}%`, zIndex: i + 1 }}>
            <Art src={it.imageUrl} title={it.title} />
          </div>
        ))}
        <div className="stack-layer main" style={{ left: `${inset}%`, right: 0, zIndex: 10 }}>
          <Art src={main.imageUrl} title={main.title} />
        </div>
        {front && (
          <div className="stack-layer front" style={{ left: `${100 - PEEK}%`, zIndex: 20 }}>
            <Art src={front.imageUrl} title={front.title} />
          </div>
        )}
        <span className="card-badge" title={`${items.length} ${terms.unit}s in this section`}>
          {items.length} {terms.unit}s
        </span>
        {main.rating > 0 && <span className={`card-rating${releaseChip ? " above-chip" : ""}`}>★ {main.rating}</span>}
        {releaseChip && <span className={`card-chip ${releaseChip.tone}`}>{releaseChip.text.toUpperCase()}</span>}
        <span className="card-kind">SERIES</span>
      </div>
      <div className="card-title" title={main.title}>{main.title}</div>
      <div className="card-sub">{series.title}</div>

      <div className="card-controls" onClick={(e) => e.stopPropagation()}>
        <button ref={btnRef} className={`card-menu-btn ${menuOpen ? "open" : ""}`} title="Actions"
          onClick={() => (menuOpen ? closeMenu() : setMenuOpen(true))}>⋯</button>
        <DropdownMenu anchorRef={btnRef} open={menuOpen} onClose={closeMenu}>
          <button onClick={() => { closeMenu(); onOpen(series.id); }}>Open series</button>
          <button onClick={() => { closeMenu(); onOpenItem(main.id); }}>Open “{main.title}”</button>
          {otherSections.map((s) => (
            <button key={s.key} disabled={busy} onClick={() => run(() => api.setSection(series.category, main.id, s.key))}>
              Move “{main.title}” to {s.label}
            </button>
          ))}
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
