import { ReactNode, useCallback, useRef, useState } from "react";
import { usePromptRating } from "../ratePrompt";
import { api, CATEGORY_META, hasSeries, Item, sectionLabel } from "../api";
import { displaySubtitle, gameRelease } from "../utils";
import Art from "./Art";
import DropdownMenu from "./DropdownMenu";

export interface CardDnd {
  dragging: boolean;
  over: boolean;
  onDragStart: () => void;
  onDragEnd: () => void;
  onDragEnter: () => void;
  onDrop: () => void;
}

interface Props {
  item: Item;
  /** "library": normal card. "series": card shown inside a book series page. */
  mode?: "library" | "series";
  onOpen: (id: number) => void;
  onChanged: () => void;
  onError: (msg: string) => void;
  onAddToSeries?: (item: Item) => void;
  /** Offered for an item that belongs to a series. */
  onOpenSeries?: (seriesId: number) => void;
  /** Opens the remake of a To-Play game. */
  onOpenRemake?: (item: Item, remake: { id: string; name: string; year?: string | null }) => void;
  /** Present when the card can be dragged and dropped onto. */
  dnd?: CardDnd;
}

export default function MediaCard({ item, mode = "library", onOpen, onChanged, onError, onAddToSeries, onOpenSeries, onOpenRemake, dnd }: Props) {
  const meta = CATEGORY_META[item.category];
  const [menuOpen, setMenuOpen] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [busy, setBusy] = useState(false);
  const btnRef = useRef<HTMLButtonElement>(null);
  const promptRating = usePromptRating();

  const closeMenu = useCallback(() => { setMenuOpen(false); setConfirmRemove(false); }, []);
  const otherSections = meta.sections.filter((s) => s.key !== item.section);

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

  const remake = item.category === "game" && item.section === "todo" ? item.extra?.remakes?.[0] : undefined;
  const tv = item.tv;
  const unwatched = tv ? tv.aired - tv.watchedAired : 0;
  let badge: ReactNode = null;
  if (tv && item.section === "active") {
    if (unwatched > 0) badge = <span className="card-badge" title="Unwatched episodes">{unwatched}</span>;
    else if (tv.caughtUp && !tv.fullyComplete) badge = <span className="card-badge subtle">Up to date</span>;
  }
  if (mode === "series") {
    const label = sectionLabel(item.category, item.section);
    badge = item.section === "done"
      ? <span className="card-badge subtle">✓ {label}</span>
      : <span className="card-badge outline">{label}</span>;
  }
  const releaseChip = mode === "library" && item.category === "game" && item.section === "todo"
    ? gameRelease(item).chip
    : null;
  const subtitle = displaySubtitle(item);
  const pct = tv && tv.aired > 0 ? Math.round((tv.watchedAired / tv.aired) * 100) : 0;
  const position = item.seriesPosition;

  return (
    <div
      className={`card${dnd?.dragging ? " dragging" : ""}${dnd?.over ? " drop-target" : ""}`}
      onClick={() => onOpen(item.id)}
      draggable={!!dnd}
      onDragStart={(e) => {
        if (!dnd) return;
        e.dataTransfer.effectAllowed = "move";
        e.dataTransfer.setData("text/plain", String(item.id));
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
      <div className="card-art">
        <Art src={item.imageUrl} title={item.title} />
        {badge}
        {remake && onOpenRemake && (
          <button
            className={`card-warn${badge ? " below-badge" : ""}`}
            title={`Alternative: ${remake.name}${remake.year ? ` (${remake.year})` : ""}`}
            onClick={(e) => { e.stopPropagation(); onOpenRemake(item, remake); }}
          >
            ⚠
          </button>
        )}
        {mode === "series" && position != null && (
          <span className="card-position" title="Position in series">#{Number.isInteger(position) ? position : position.toFixed(1)}</span>
        )}
        {releaseChip && (
          <span className={`card-chip ${releaseChip.tone}`}>{releaseChip.text.toUpperCase()}</span>
        )}
        {item.rating > 0 && <span className={`card-rating${releaseChip ? " above-chip" : ""}`}>★ {item.rating}</span>}
        {tv && tv.aired > 0 && item.section === "active" && (
          <div className="card-progress"><div style={{ width: `${pct}%` }} /></div>
        )}
      </div>
      <div className="card-title" title={item.title}>{item.title}</div>
      {subtitle && <div className="card-sub">{subtitle}</div>}

      <div className="card-controls" onClick={(e) => e.stopPropagation()}>
        <button
          ref={btnRef}
          className={`card-menu-btn ${menuOpen ? "open" : ""}`}
          title="Actions"
          onClick={() => (menuOpen ? closeMenu() : setMenuOpen(true))}
        >
          ⋯
        </button>
        <DropdownMenu anchorRef={btnRef} open={menuOpen} onClose={closeMenu}>
          <button onClick={() => { closeMenu(); onOpen(item.id); }}>Open details</button>

          {otherSections.map((s) => (
            <button key={s.key} disabled={busy} onClick={() => run(async () => {
              const moved = await api.setSection(item.category, item.id, s.key);
              if (item.section !== "done") promptRating(moved);
            })}>
              Move to {s.label}
            </button>
          ))}

          {item.category === "tv" && unwatched > 0 && (
            <button disabled={busy} onClick={() => run(async () => {
              const updated = await api.markAllWatched(item.id);
              if (item.section !== "done") promptRating(updated);
            })}>
              Mark all aired episodes watched
            </button>
          )}

          {mode === "library" && item.seriesId != null && onOpenSeries && (
            <button onClick={() => { closeMenu(); onOpenSeries(item.seriesId!); }}>Open series</button>
          )}
          {hasSeries(item.category) && mode === "library" && item.seriesId == null && onAddToSeries && (
            <button onClick={() => { closeMenu(); onAddToSeries(item); }}>Add to series…</button>
          )}
          {mode === "series" && (
            <button disabled={busy} onClick={() => run(() => api.removeFromSeries(item.category, item.id))}>Remove from series</button>
          )}

          {item.source !== "manual" && (
            <button disabled={busy} onClick={() => run(() => api.refreshItem(item.category, item.id))}>
              {busy ? "Working…" : "Refresh info"}
            </button>
          )}
          <hr />
          {confirmRemove ? (
            <button className="danger" disabled={busy} onClick={() => run(() => api.removeItem(item.category, item.id))}>
              Click again to confirm removal
            </button>
          ) : (
            <button className="danger" onClick={() => setConfirmRemove(true)}>Remove from library</button>
          )}
        </DropdownMenu>
      </div>
    </div>
  );
}