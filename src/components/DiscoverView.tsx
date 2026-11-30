import { useCallback, useEffect, useRef, useState } from "react";
import { api, CATEGORY_META, DiscoverResult, Recommendation, Section } from "../api";
import { inferPlatforms, matchesPlatforms } from "../platforms";
import { usePromptRating } from "../ratePrompt";
import Art from "./Art";
import IgnoredDialog from "./IgnoredDialog";
import PlatformPicker, { PlatformChips } from "./PlatformPicker";

const SHOWN = 100;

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
  const [hidden, setHidden] = useState<Set<string>>(new Set());
  const [platforms, setPlatforms] = useState<string[] | null>(null);
  const [platformsKnown, setPlatformsKnown] = useState(false);
  const [draft, setDraft] = useState<string[]>([]);
  const [showIgnored, setShowIgnored] = useState(false);
  const [loading, setLoading] = useState(false);
  const [adding, setAdding] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const inFlight = useRef(false);
  const promptRating = usePromptRating();

  const load = useCallback(async (refresh: boolean) => {
    if (inFlight.current) return;
    inFlight.current = true;
    setLoading(true);
    setError(null);
    try {
      const r = await api.discoverGames(refresh);
      setResult(r);
    } catch (e) {
      setError(String(e));
    } finally {
      inFlight.current = false;
      setLoading(false);
    }
  }, []);

  useEffect(() => { load(false); }, [load]);

  useEffect(() => {
    (async () => {
      try {
        const saved = await api.getDiscoverPlatforms();
        setPlatforms(saved);
        if (saved === null) setDraft(inferPlatforms((await api.listLibrary("game")).items));
      } catch (e) {
        setError(String(e));
      } finally {
        setPlatformsKnown(true);
      }
    })();
  }, []);

  async function savePlatforms(next: string[]) {
    setPlatforms(next);
    try { await api.setDiscoverPlatforms(next); } catch (e) { setError(String(e)); }
  }

  async function ignore(r: Recommendation) {
    const key = `${r.source}:${r.externalId}`;
    setHidden((prev) => new Set(prev).add(key));
    setResult((prev) => (prev ? { ...prev, ignoredCount: prev.ignoredCount + 1 } : prev));
    try {
      await api.ignoreGame({ source: r.source, externalId: r.externalId, title: r.title, imageUrl: r.imageUrl, year: r.year });
    } catch (e) {
      setHidden((prev) => { const n = new Set(prev); n.delete(key); return n; });
      setResult((prev) => (prev ? { ...prev, ignoredCount: prev.ignoredCount - 1 } : prev));
      setError(String(e));
    }
  }

  async function add(r: Recommendation, section: Section) {
    const key = `${r.source}:${r.externalId}`;
    setAdding(key);
    setError(null);
    try {
      promptRating(await api.addFromSearch("game", r.source, r.externalId, section));
      setAdded((prev) => new Set(prev).add(key));
      onAdded();
    } catch (e) {
      setError(String(e));
    } finally {
      setAdding(null);
    }
  }

  const selected = platforms ?? [];
  const available = (result?.items ?? []).filter((r) => {
    const key = `${r.source}:${r.externalId}`;
    return !added.has(key) && !hidden.has(key);
  });
  const items = available.filter((r) => matchesPlatforms(r.platforms, selected));
  const visible = items.slice(0, SHOWN);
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
        {platformsKnown && platforms !== null && <PlatformPicker selected={platforms} onChange={savePlatforms} />}
        {result && result.ignoredCount > 0 && (
          <button className="btn small" onClick={() => setShowIgnored(true)} title="View and restore ignored games">
            Ignored ({result.ignoredCount})
          </button>
        )}
        <button
          className="btn small"
          disabled={!canRefresh}
          title={result && result.refreshIn > 0 ? `Available again in ${Math.ceil(result.refreshIn / 60)} min` : "Rebuild the list from your current library"}
          onClick={() => load(true)}
        >
          ⟳ Refresh picks
        </button>
      </div>

      {platformsKnown && platforms === null && result && result.generatedAt > 0 && (
        <div className="discover-banner">
          <div><strong>Which platforms do you play on?</strong> <span className="muted small">Games you can't play there are hidden. Older platforms can be added later from the Platforms menu.</span></div>
          <PlatformChips selected={draft} onChange={setDraft} />
          <div className="discover-banner-actions">
            <button className="btn small primary" onClick={() => savePlatforms(draft)}>Save</button>
            <button className="btn small" onClick={() => savePlatforms([])}>Show all platforms</button>
          </div>
        </div>
      )}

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
        <p className="empty">
          {available.length > 0
            ? "No picks match your platforms. Add more platforms, or refresh picks later for a wider search."
            : "No recommendations left. Try again after the next refresh."}
        </p>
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
                <button className="link card-ignore" title="Never recommend this game again" onClick={() => ignore(r)}>Ignore</button>
              </div>
            </div>
          );
        })}
      </div>

      {showIgnored && (
        <IgnoredDialog
          onClose={() => setShowIgnored(false)}
          onUnignored={() => { setHidden(new Set()); load(false); }}
        />
      )}
    </div>
  );
}
