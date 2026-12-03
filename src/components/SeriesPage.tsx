import { useCallback, useEffect, useState } from "react";
import { api, Category, CATEGORY_META, Item, SeriesDetail, seriesTerms } from "../api";
import SearchBar from "./SearchBar";
import MediaCard from "./MediaCard";
import { AddExistingBooksDialog, TextPromptDialog } from "./SeriesDialogs";

interface Props {
  id: number;
  category: Category;
  /** Changes when the library may have changed. */
  reloadKey: number;
  onBack: () => void;
  onOpenBook: (id: number) => void;
  onOpenRemake: (parent: Item, remake: { id: string }) => void;
}

export default function SeriesPage({ id, category, reloadKey, onBack, onOpenBook, onOpenRemake }: Props) {
  const terms = seriesTerms(category);
  const meta = CATEGORY_META[category];
  const [data, setData] = useState<SeriesDetail | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [gone, setGone] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [addingExisting, setAddingExisting] = useState(false);
  const [confirmUngroup, setConfirmUngroup] = useState(false);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      setData(await api.getSeries(category, id));
      setError(null);
    } catch (e) {
      const msg = String(e);
      if (msg.includes("Series not found")) setGone(true);
      else setError(msg);
    }
  }, [id, category]);

  useEffect(() => { load(); }, [load, reloadKey]);

  async function run(fn: () => Promise<unknown>) {
    setBusy(true);
    try {
      await fn();
      await load();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  if (gone) {
    return (
      <div className="view">
        <div className="details-topbar"><button className="btn" onClick={onBack}>← Back</button></div>
        <p className="empty">This series no longer exists (it had no {terms.unit}s left, so it was removed).</p>
      </div>
    );
  }
  if (!data) {
    return (
      <div className="view">
        <div className="details-topbar"><button className="btn" onClick={onBack}>← Back</button></div>
        {error ? <div className="error-banner"><span>{error}</span></div> : <p className="muted">Loading…</p>}
      </div>
    );
  }

  const { series, books } = data;
  const allRead = series.section === "done";

  return (
    <div className="view">
      <header className="view-header">
        <div className="details-topbar"><button className="btn" onClick={onBack}>← Back to {meta.label}</button></div>
        <div className="series-header">
          <div>
            <div className="details-kicker">{terms.unit[0].toUpperCase() + terms.unit.slice(1)} series</div>
            <h1 className="details-title">
              {series.title}
              <button className="icon-btn" title="Rename" onClick={() => setRenaming(true)}>✎</button>
            </h1>
            <div className="muted">
              {series.bookCount} {terms.unit}{series.bookCount === 1 ? "" : "s"} · {series.readCount} {terms.progress}
              {series.authors ? ` · ${series.authors}` : ""}
            </div>
          </div>
          <div className="spacer" />
          <div className="details-actions">
            <button className="btn" disabled={busy} onClick={() => run(() => api.setSeriesRead(category, series.id, !allRead))}>
              {allRead ? `Mark all ${terms.notDone.toLowerCase()}` : `Mark all ${terms.done.toLowerCase()}`}
            </button>
            <button
              className="btn"
              disabled={busy}
              title={`Refresh every ${terms.unit} in this series from ${meta.provider}`}
              onClick={() => run(async () => {
                const r = await api.refreshSeries(category, series.id);
                if (r.failed > 0) await load();
                if (r.failed > 0) throw new Error(`${r.failed} ${terms.unit}(s) failed to refresh: ${r.errors.join("; ")}`);
              })}
            >
              {busy ? "Working…" : "⟳ Refresh series"}
            </button>
            <button className="btn" onClick={() => setAddingExisting(true)}>+ Add from library</button>
            {confirmUngroup ? (
              <>
                <button className="btn danger solid" disabled={busy} onClick={() => run(async () => { await api.ungroupSeries(category, series.id); onBack(); })}>
                  Confirm ungroup
                </button>
                <button className="btn" onClick={() => setConfirmUngroup(false)}>Cancel</button>
              </>
            ) : (
              <button className="btn danger" onClick={() => setConfirmUngroup(true)} title={`${terms.unit[0].toUpperCase() + terms.unit.slice(1)}s go back to the library as individual entries`}>
                Ungroup
              </button>
            )}
          </div>
        </div>
        <SearchBar
          category={category}
          seriesId={series.id}
          sections={terms.sections}
          onAdded={load}
        />
      </header>

      {error && (
        <div className="error-banner"><span>{error}</span><button onClick={() => setError(null)}>✕</button></div>
      )}

      <section className="library-section">
        <div className="section-header">
          <h2>{terms.unit[0].toUpperCase() + terms.unit.slice(1)}s in this series</h2>
          <span className="count">{books.length}</span>
          <span className="muted small">Ordered by series position</span>
        </div>
        {books.length === 0 ? (
          <p className="empty">No {terms.unit}s yet. Search above to add some, or add from your library.</p>
        ) : (
          <div className="card-grid">
            {books.map((b) => (
              <MediaCard key={b.id} item={b} mode="series" onOpen={onOpenBook} onOpenRemake={onOpenRemake} onChanged={load} onError={setError} />
            ))}
          </div>
        )}
      </section>

      {renaming && (
        <TextPromptDialog
          title="Rename series"
          label="Series name"
          initial={series.title}
          onClose={() => setRenaming(false)}
          onSubmit={(name) => { setRenaming(false); run(() => api.renameSeries(category, series.id, name)); }}
        />
      )}
      {addingExisting && (
        <AddExistingBooksDialog
          category={category}
          seriesId={series.id}
          onClose={() => setAddingExisting(false)}
          onDone={() => { setAddingExisting(false); load(); }}
        />
      )}
    </div>
  );
}