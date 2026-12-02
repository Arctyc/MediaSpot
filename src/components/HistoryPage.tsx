import { useCallback, useEffect, useState } from "react";
import { api, Category, CATEGORY_META, Change, ChangeLine, HistoryEntry } from "../api";
import { fmtDate, fmtDateTime } from "../utils";
import Art from "./Art";

const ISO_DATE = /^\d{4}-\d{2}-\d{2}$/;

/** Formats ISO dates for display and leaves other text as is. */
const value = (v: string | null) => (v == null ? "TBA" : ISO_DATE.test(v) ? fmtDate(v) : v);

function ago(iso: string): string {
  const mins = Math.round((Date.now() - new Date(iso).getTime()) / 60000);
  if (mins < 1) return "just now";
  if (mins < 60) return `${mins} min ago`;
  const hours = Math.round(mins / 60);
  if (hours < 24) return `${hours} hr ago`;
  const days = Math.round(hours / 24);
  return days === 1 ? "yesterday" : `${days} days ago`;
}

function LineValue({ kind, line }: { kind: string; line: ChangeLine }) {
  if (kind === "added") return <>{line.to ? `Airs ${value(line.to)}` : "Air date TBA"}</>;
  if (kind === "removed") return <>{line.from ? `Was ${value(line.from)}` : "No air date"}</>;
  return (
    <>
      <span className="muted">{value(line.from)}</span> <span className="history-arrow">→</span> {value(line.to)}
    </>
  );
}

function ChangeBlock({ change }: { change: Change }) {
  return (
    <section className="history-change">
      <h3>{change.summary}</h3>
      <div className="history-lines">
        {change.lines.map((l, i) => (
          <div className="history-line" key={i}>
            <span className="history-line-label">{l.label}</span>
            <span className="history-line-value"><LineValue kind={change.kind} line={l} /></span>
          </div>
        ))}
      </div>
    </section>
  );
}

interface Props {
  /** Shows one entry in detail; the list otherwise. */
  entryId: number | null;
  reloadKey: number;
  onOpenEntry: (id: number) => void;
  onOpenItem: (category: Category, id: number) => void;
  onBack: () => void;
}

export default function HistoryPage({ entryId, reloadKey, onOpenEntry, onOpenItem, onBack }: Props) {
  const [entries, setEntries] = useState<HistoryEntry[] | null>(null);
  const [entry, setEntry] = useState<HistoryEntry | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      if (entryId == null) setEntries(await api.listHistory());
      else setEntry(await api.getHistoryEntry(entryId));
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }, [entryId]);

  useEffect(() => { load(); }, [load, reloadKey]);

  async function clearAll() {
    try {
      await api.clearHistory();
      setEntries([]);
    } catch (e) {
      setError(String(e));
    }
  }

  if (entryId != null) {
    return (
      <div className="view">
        <div className="details-topbar"><button className="btn" onClick={onBack}>← Back</button></div>
        {error && <div className="error-banner"><span>{error}</span></div>}
        {!entry && !error && <p className="muted">Loading…</p>}
        {entry && (
          <>
            <div className="history-head">
              <div className="ep-thumb" onClick={() => onOpenItem(entry.category, entry.itemId)}>
                <Art src={entry.imageUrl} title={entry.title} />
              </div>
              <div className="ep-info">
                <div className="details-kicker">{CATEGORY_META[entry.category].label} · {fmtDateTime(entry.createdAt)}</div>
                <h1 className="history-title">{entry.title}</h1>
                <button className="btn small" onClick={() => onOpenItem(entry.category, entry.itemId)}>
                  View details
                </button>
              </div>
            </div>
            {entry.changes.map((c, i) => <ChangeBlock key={i} change={c} />)}
          </>
        )}
      </div>
    );
  }

  return (
    <div className="view">
      <header className="view-header">
        <div className="history-header-row">
          <h1>🕘 History</h1>
          <div className="spacer" />
          {entries && entries.length > 0 && <button className="btn small danger" onClick={clearAll}>Clear history</button>}
        </div>
        <div className="muted small">Changes detected when entries are refreshed.</div>
      </header>
      {error && <div className="error-banner"><span>{error}</span></div>}
      {!entries && !error && <p className="muted">Loading…</p>}
      {entries && entries.length === 0 && <p className="empty">No changes detected yet. They appear here after a refresh finds something new.</p>}
      {entries && entries.length > 0 && (
        <div className="ep-feed">
          {entries.map((e) => (
            <div className="ep-card history-row" key={e.id} onClick={() => onOpenEntry(e.id)}>
              <div className="ep-thumb"><Art src={e.imageUrl} title={e.title} /></div>
              <div className="ep-info">
                <span className="show-link">{e.title}</span>
                <div className="ep-title">{e.summary}</div>
                <div className="muted small">
                  {CATEGORY_META[e.category].icon} {CATEGORY_META[e.category].label} · {ago(e.createdAt)}
                  {e.changes.length > 1 && ` · ${e.changes.length} changes`}
                </div>
              </div>
              <span className="chev">›</span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
