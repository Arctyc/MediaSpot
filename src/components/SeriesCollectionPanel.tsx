import { useState } from "react";
import { api, CATEGORY_META, Item, SearchResult, Section } from "../api";
import { usePromptRating } from "../ratePrompt";
import Art from "./Art";

interface Props {
  item: Item;
  /** Called after the library changed so the page can reload. */
  onChanged: () => void;
  onError: (msg: string) => void;
  onNotice: (msg: string) => void;
}

/** Lists every entry of the item's provider series, with buttons to add them singly or all at once. */
export default function SeriesCollectionPanel({ item, onChanged, onError, onNotice }: Props) {
  const promptRating = usePromptRating();
  const collections = item.extra?.collections ?? [];
  const category = item.category;
  const sections = CATEGORY_META[category].sections;
  const noun = CATEGORY_META[category].noun;
  const [index, setIndex] = useState(0);
  const [games, setGames] = useState<SearchResult[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [adding, setAdding] = useState<string | null>(null);
  const [section, setSection] = useState<Section>(category === "game" ? "todo" : "active");

  if (collections.length === 0) return null;
  const collection = collections[Math.min(index, collections.length - 1)];

  async function load(i = index) {
    const c = collections[i];
    setLoading(true);
    try {
      setGames(await api.seriesGames(category, c.key));
    } catch (e) {
      onError(String(e));
    } finally {
      setLoading(false);
    }
  }

  async function addOne(g: SearchResult) {
    setAdding(g.externalId);
    try {
      const added = await api.addFromSearch(category, g.source, g.externalId, section);
      if (!g.inLibrary) promptRating(added);
      await load();
      onChanged();
    } catch (e) {
      onError(String(e));
    } finally {
      setAdding(null);
    }
  }

  async function addAll() {
    if (!games) return;
    setAdding("all");
    try {
      const r = await api.addCollectionAsSeries(category, collection.key, collection.name, games.map((g) => g.externalId), section);
      const parts = [`Added ${r.added} ${r.added === 1 ? noun.replace(/s$/, "") : noun}`];
      if (r.seriesId != null) parts.push(`${r.inSeries} in the “${collection.name}” series`);
      onNotice(parts.join(", ") + ".");
      if (r.failed.length > 0) onError(`${r.failed.length} could not be added: ${r.failed.join("; ")}`);
      await load();
      onChanged();
    } catch (e) {
      onError(String(e));
    } finally {
      setAdding(null);
    }
  }

  const missing = games?.filter((g) => !g.inLibrary).length ?? 0;

  return (
    <div className="series-panel">
      <div className="series-panel-header">
        <h2>{collection.name} series</h2>
        {collections.length > 1 && (
          <select value={index} onChange={(e) => { const i = Number(e.target.value); setIndex(i); setGames(null); }}>
            {collections.map((c, i) => <option key={c.key} value={i}>{c.name}</option>)}
          </select>
        )}
        {games == null ? (
          <button className="btn small" onClick={() => load()} disabled={loading}>
            {loading ? "Loading…" : `Show all ${noun} in this series`}
          </button>
        ) : (
          <>
            <span className="muted small">Add to</span>
            <select value={section} onChange={(e) => setSection(e.target.value as Section)}>
              {sections.map((s) => <option key={s.key} value={s.key}>{s.label}</option>)}
            </select>
            <button className="btn small primary" onClick={addAll} disabled={adding != null || games.length === 0}>
              {adding === "all" ? "Adding…" : missing > 0 ? `Add ${missing} missing & group as series` : "Group all as series"}
            </button>
            <button className="btn small" onClick={() => setGames(null)}>Hide</button>
          </>
        )}
      </div>

      {games != null && (
        games.length === 0 ? (
          <p className="empty">No other entries are listed for this series.</p>
        ) : (
          <div className="series-games">
            {games.map((g) => {
              const current = g.externalId === item.externalId;
              return (
                <div className={`series-game${current ? " current" : ""}`} key={g.externalId}>
                  <div className="series-game-thumb"><Art src={g.imageUrl} title={g.title} /></div>
                  <div className="series-game-info">
                    <div className="series-game-title" title={g.title}>{g.title}</div>
                    <div className="series-game-year">{[g.year, g.subtitle].filter(Boolean).join(" · ") || "Release date unknown"}</div>
                  </div>
                  {current ? (
                    <span className="pill">This {noun.replace(/s$/, "")}</span>
                  ) : g.inLibrary ? (
                    <span className="pill done">In library</span>
                  ) : (
                    <button className="btn small" disabled={adding != null} onClick={() => addOne(g)}>
                      {adding === g.externalId ? "Adding…" : "+ Add"}
                    </button>
                  )}
                </div>
              );
            })}
          </div>
        )
      )}
    </div>
  );
}
