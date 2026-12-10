import { useCallback, useEffect, useRef, useState } from "react";
import { api, Category, CATEGORY_META, DiscoverResult, Recommendation, Section, YearRange } from "../api";
import { useSeenTracker } from "../useSeenTracker";
import { arrangePlatforms, inferPlatforms, matchesPlatforms } from "../platforms";
import { usePromptRating } from "../ratePrompt";
import Art from "./Art";
import IgnoredDialog from "./IgnoredDialog";
import YearRangeFilter from "./YearRangeFilter";
import PlatformPicker, { PlatformChips } from "./PlatformPicker";

const SHOWN = 100;
/** Fewer picks left than this asks for more, when the list says more can be matched. */
const LOW_WATER = 30;

function Subtitle({ developer, selected, platforms }: { developer: string | null; selected: string[]; platforms: string[] }) {
  const tags = arrangePlatforms(platforms, selected);
  return (
    <div className="muted small">
      {developer}
      {developer && tags.length > 0 && ", "}
      {tags.map((t, i) => (
        <span key={t.text}>
          {i > 0 && ", "}
          {t.selected ? <span className="platform-selected">{t.text}</span> : t.text}
        </span>
      ))}
    </div>
  );
}

interface Props {
  category: Category;
  onAdded: () => void;
  onOpen: (source: string, externalId: string) => void;
  addedKeys: Set<string>;
}

export default function DiscoverView({ category, onAdded, onOpen, addedKeys }: Props) {
  const meta = CATEGORY_META[category];
  const hasPlatforms = category === "game";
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
  const queued = useRef(false);
  const [years, setYears] = useState<YearRange | null>(null);
  const promptRating = usePromptRating();
  const feedRef = useRef<HTMLDivElement>(null);
  const shown = useRef(new Map<string, Recommendation>());

  const load = useCallback(async (refresh: boolean): Promise<void> => {
    if (inFlight.current) {
      queued.current = true;
      return;
    }
    inFlight.current = true;
    setLoading(true);
    setError(null);
    try {
      const r = await api.discover(category, refresh);
      setResult(r);
    } catch (e) {
      setError(String(e));
    } finally {
      inFlight.current = false;
      setLoading(false);
    }
    if (queued.current) {
      queued.current = false;
      await load(false);
    }
  }, [category]);

  useEffect(() => { load(false); }, [load]);

  useEffect(() => {
    if (!hasPlatforms) {
      setPlatformsKnown(true);
      return;
    }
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
  }, [hasPlatforms]);

  useEffect(() => { api.getDiscoverYears(category).then(setYears).catch((e) => setError(String(e))); }, [category]);

  async function saveYears(next: YearRange) {
    setYears(next);
    try {
      await api.setDiscoverYears(category, next);
      await load(false);
    } catch (e) {
      setError(String(e));
    }
  }

  async function savePlatforms(next: string[]) {
    setPlatforms(next);
    try { await api.setDiscoverPlatforms(next); } catch (e) { setError(String(e)); }
  }

  /** Asks for more picks once a list that can grow has run low. */
  function topUpIfLow() {
    if (result?.more && available.length - 1 < LOW_WATER) load(false);
  }

  async function ignore(r: Recommendation) {
    const key = `${r.source}:${r.externalId}`;
    setHidden((prev) => new Set(prev).add(key));
    setResult((prev) => (prev ? { ...prev, ignoredCount: prev.ignoredCount + 1 } : prev));
    try {
      await api.ignoreGame({ source: r.source, externalId: r.externalId, title: r.title, imageUrl: r.imageUrl, year: r.year });
      topUpIfLow();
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
      promptRating(await api.addFromSearch(category, r.source, r.externalId, section));
      setAdded((prev) => new Set(prev).add(key));
      onAdded();
      topUpIfLow();
    } catch (e) {
      setError(String(e));
    } finally {
      setAdding(null);
    }
  }

  const selected = platforms ?? [];
  const available = (result?.items ?? []).filter((r) => {
    const key = `${r.source}:${r.externalId}`;
    return !added.has(key) && !addedKeys.has(key) && !hidden.has(key);
  });
  const items = hasPlatforms ? available.filter((r) => matchesPlatforms(r.platforms, selected)) : available;
  const visible = items.slice(0, SHOWN);
  const sections = [...meta.sections].sort((a, b) => Number(b.key === "todo") - Number(a.key === "todo"));
  const canRefresh = !loading && !!result && result.refreshIn <= 0;
  visible.forEach((r) => shown.current.set(`${r.source}:${r.externalId}`, r));

  const reportSeen = useCallback((generation: number, keys: string[]) => {
    const games = keys.flatMap((k) => {
      const r = shown.current.get(k);
      return r ? [{ source: r.source, externalId: r.externalId, title: r.title }] : [];
    });
    if (games.length > 0) api.markDiscoverSeen(generation, games).catch(() => {});
  }, []);

  useSeenTracker({
    rootRef: feedRef,
    selector: "[data-seen-key]",
    signature: visible.map((r) => `${r.source}:${r.externalId}`).join("|"),
    generation: result?.generatedAt ?? 0,
    enabled: !!result && result.generatedAt > 0 && !showIgnored,
    onSeen: reportSeen,
  });

  return (
    <div className="discover">
      <div className="discover-bar">
        {hasPlatforms && platformsKnown && platforms !== null && <PlatformPicker selected={platforms} onChange={savePlatforms} />}
        {years && <YearRangeFilter value={years} onChange={saveYears} />}
        <div className="spacer" />
        {result && result.ignoredCount > 0 && (
          <button className="btn small" onClick={() => setShowIgnored(true)} title={`View and restore ignored ${meta.noun}`}>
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

      {hasPlatforms && platformsKnown && platforms === null && result && result.generatedAt > 0 && (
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

      {!result && loading && (
        <p className="muted">
          {category === "tv"
            ? "Building recommendations… the first time can take a minute while shows are matched between TMDB and TVMaze."
            : "Building recommendations… this takes a few seconds."}
        </p>
      )}
      {result && loading && <p className="muted">Refreshing recommendations…</p>}

      {result && result.generatedAt === 0 && !loading && (
        <p className="empty">Add a few {meta.noun} to your library, ideally with ratings, and recommendations will appear here.</p>
      )}
      {result && result.generatedAt > 0 && items.length === 0 && !loading && (
        <p className="empty">
          {available.length > 0 && hasPlatforms
            ? "No picks match your platforms. Add more platforms, or refresh picks later for a wider search."
            : years && (years.min != null || years.max != null)
              ? "No recommendations found for those release years. Try a wider range."
              : "No recommendations left. Try again after the next refresh."}
        </p>
      )}

      <div className="ep-feed" ref={feedRef}>
        {visible.map((r) => {
          const key = `${r.source}:${r.externalId}`;
          return (
            <div
              className="ep-card discover-card clickable"
              key={key}
              data-seen-key={key}
              role="button"
              tabIndex={0}
              onClick={() => onOpen(r.source, r.externalId)}
              onKeyDown={(e) => { if (e.key === "Enter" && e.target === e.currentTarget) onOpen(r.source, r.externalId); }}
            >
              <div className="ep-thumb discover-thumb"><Art src={r.imageUrl} title={r.title} /></div>
              <div className="ep-info">
                <div className="discover-title">
                  {r.title} {r.year && <span className="muted">({r.year})</span>}
                </div>
                {(r.developer || r.platforms.length > 0) && <Subtitle developer={r.developer} selected={selected} platforms={r.platforms} />}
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
                    onClick={(e) => { e.stopPropagation(); add(r, s.key); }}
                  >
                    {i === 0 && adding === key ? "Adding…" : `+ ${s.label}`}
                  </button>
                ))}
                <button className="link card-ignore" title={`Never recommend this ${meta.noun.replace(/s$/, "")} again`} onClick={(e) => { e.stopPropagation(); ignore(r); }}>Ignore</button>
              </div>
            </div>
          );
        })}
      </div>

      {showIgnored && (
        <IgnoredDialog
          category={category}
          onClose={() => setShowIgnored(false)}
          onUnignored={() => { setHidden(new Set()); load(false); }}
        />
      )}
    </div>
  );
}
