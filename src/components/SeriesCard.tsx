import { useCallback, useRef, useState } from "react";
import { api, SeriesSummary, seriesTerms } from "../api";
import Art from "./Art";
import DropdownMenu from "./DropdownMenu";
import type { CardDnd } from "./MediaCard";
import { TextPromptDialog } from "./SeriesDialogs";

interface Props {
  series: SeriesSummary;
  onOpen: (id: number) => void;
  onChanged: () => void;
  onError: (msg: string) => void;
  dnd?: CardDnd;
}

export default function SeriesCard({ series, onOpen, onChanged, onError, dnd }: Props) {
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

  const allRead = series.section === "done";
  const terms = seriesTerms(series.category);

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
      <div className="card-art stacked">
        <Art src={series.imageUrl} title={series.title} />
        <span className={`card-badge ${allRead ? "subtle" : ""}`} title={`${terms.unit}s ${terms.progress}`}>
          {allRead ? `✓ ${terms.allDone}` : `${series.readCount}/${series.bookCount} ${terms.progress}`}
        </span>
        <span className="card-kind">SERIES</span>
        {series.bookCount > 0 && (
          <div className="card-progress"><div style={{ width: `${Math.round((series.readCount / series.bookCount) * 100)}%` }} /></div>
        )}
      </div>
      <div className="card-title" title={series.title}>{series.title}</div>
      <div className="card-sub">{series.bookCount} {terms.unit}{series.bookCount === 1 ? "" : "s"}{series.authors ? ` · ${series.authors}` : ""}</div>

      <div className="card-controls" onClick={(e) => e.stopPropagation()}>
        <button ref={btnRef} className={`card-menu-btn ${menuOpen ? "open" : ""}`} title="Actions"
          onClick={() => (menuOpen ? closeMenu() : setMenuOpen(true))}>⋯</button>
        <DropdownMenu anchorRef={btnRef} open={menuOpen} onClose={closeMenu}>
          <button onClick={() => { closeMenu(); onOpen(series.id); }}>Open series</button>
          <button disabled={busy} onClick={() => run(() => api.setSeriesRead(series.category, series.id, !allRead))}>
            {allRead ? `Mark all as ${terms.notDone.toLowerCase()}` : `Mark all as ${terms.done.toLowerCase()}`}
          </button>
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