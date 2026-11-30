import { useCallback, useEffect, useRef, useState } from "react";
import { api, CATEGORY_META, DiscoverResult, Recommendation, Section } from "../api";
import Art from "./Art";

const PAGE = 10;

function ago(unix: number): string {
  const mins = Math.max(0, Math.round((Date.now() / 1000 - unix) / 60));
  if (mins < 1) return "just now";
  if (mins < 60) return `${mins} min ago`;
  const hours = Math.round(mins / 60);
  return hours < 48 ? `${hours} h ago` : `${Math.round(hours / 24)} days ago`;
}

export default function DiscoverView({ onAdded }: { onAdded: () => void }) {
  const [result, setResult] = useState<DiscoverResult | null>(null);
  const [added, setAdded] = useState<Set<string>>(new Set());
  const [shown, setShown] = useState(PAGE);
  const [loading, setLoading] = useState(false);
  const [adding, setAdding] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const inFlight = useRef(false);

  const load = useCallback(async (refresh: boolean) => {
    if (inFlight.current) return;
    inFlight.current = true;
    setLoading(true);
    setError(null);
    try {
      const r = await api.discoverGames(refresh);
      setResult(r);
      if (refresh) setShown(PAGE);
    } catch (e) {
      setError(String(e));
    } finally {
      inFlight.current = false;
      setLoading(false);
    }
  }, []);

  useEffect(() => { load(false); }, [load]);

  async function add(r: Recommendation, section: Section) {
    const key = `${r.source}:${r.externalId}`;
    setAdding(key);
    setError(null);
    try {
      await api.addFromSearch("game", r.source, r.externalId, section);
      setAdded((prev) => new Set(prev).add(key));
      onAdded();
    } catch (e) {
      setError(String(e));
    } finally {
      setAdding(null);
    }
  }

  const items = (result?.items ?? []).filter((r) => !added.has(`${r.source}:${r.externalId}`));
  const visible = items.slice(0, shown);
  const sections = [...CATEGORY_META.game.sections].sort((a, b) => Number(b.key === "todo") - Number(a.key === "todo"));
  const canRefresh = !loading && !!result && result.refreshIn <= 0;

  return (
    <div className="discover">
      <div className="discover-bar">
        <span className="muted small">
          {result && result.generatedAt > 0
            ? `Picked from your library and ratings, which stay on this computer. Updated ${ago(result.generatedAt)}.`
            : "Picked from your library and ratings, which stay on this computer."}
        </span>
        <div className="spacer" />
        <button
          className="btn small"
          disabled={!canRefresh}
          title={result && result.refreshIn > 0 ? `Available again in ${Math.ceil(result.refreshIn / 60)} min` : "Rebuild the list from your current library"}
          onClick={() => load(true)}
        >
          ⟳ Refresh picks
        </button>
      </div>

      {error && (
        <div className="error-banner">
          <span>{error}</span>
          <button onClick={() => setError(null)}>✕</button>
        </div>
      )}

      {!result && loading && <p className="muted">Building recommendations… this takes a few seconds.</p>}
      {result && loading && <p className="muted">Refreshing recommendations…</p>}

      {result && result.generatedAt === 0 && !loading && (
        <p className="empty">Add a few games to your library, ideally with ratings, and recommendations will appear here.</p>
      )}
      {result && result.generatedAt > 0 && items.length === 0 && !loading && (
        <p className="empty">No recommendations left. Try again after the next refresh.</p>
      )}

      <div className="ep-feed">
        {visible.map((r) => {
          const key = `${r.source}:${r.externalId}`;
          return (
            <div className="ep-card discover-card" key={key}>
              <div className="ep-thumb discover-thumb"><Art src={r.imageUrl} title={r.title} /></div>
              <div className="ep-info">
                <div className="discover-title">
                  {r.title} {r.year && <span className="muted">({r.year})</span>}
                </div>
                {r.subtitle && <div className="muted small">{r.subtitle}</div>}
                <div className="discover-reason">{r.reason}</div>
                {r.summary && <div className="result-summary">{r.summary}</div>}
                {(r.genres.length > 0 || r.rating != null) && (
                  <div className="chips">
                    {r.rating != null && <span className="chip">★ {r.rating} / 100</span>}
                    {r.genres.map((g) => <span className="chip" key={g}>{g}</span>)}
                  </div>
                )}
              </div>
              <div className="result-actions">
                {sections.map((s, i) => (
                  <button
                    key={s.key}
                    className={`btn small${i === 0 ? " primary" : ""}`}
                    disabled={adding !== null}
                    onClick={() => add(r, s.key)}
                  >
                    {i === 0 && adding === key ? "Adding…" : `+ ${s.label}`}
                  </button>
                ))}
              </div>
            </div>
          );
        })}
      </div>

      {visible.length > 0 && (
        <div className="discover-more">
          {shown < items.length ? (
            <button className="btn" onClick={() => setShown((n) => n + PAGE)}>Load more</button>
          ) : (
            <span className="muted small">That's everything for now.</span>
          )}
        </div>
      )}
    </div>
  );
}
