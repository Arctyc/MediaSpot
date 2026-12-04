import { useCallback, useEffect, useRef, useState } from "react";
import { api, Category, CATEGORY_META, EntryRef, hasSeries, Item, LibraryData, Section, SeriesSummary, seriesTerms } from "../api";
import { useTabScroll } from "../useTabScroll";
import { bySeriesOrder, stackLayout } from "../utils";
import type { TvTab } from "../App";
import SearchBar from "./SearchBar";
import MediaCard, { CardDnd } from "./MediaCard";
import SeriesCard from "./SeriesCard";
import WatchNext from "./WatchNext";
import Upcoming from "./Upcoming";
import { SeriesPickerDialog } from "./SeriesDialogs";
import DiscoverView from "./DiscoverView";
import { usePromptRating } from "../ratePrompt";

/** A section card: a loose item, a lone entry of a series, or a stack of two or more entries of a series. */
type Entry =
  | { kind: "stack"; series: SeriesSummary; items: Item[] }
  | { kind: "item"; item: Item; series: SeriesSummary | null };

interface Props {
  category: Category;
  reloadKey: number;
  onReload: () => void;
  onOpenItem: (id: number) => void;
  onOpenSeries: (id: number) => void;
  onOpenRemake: (parent: Item, remake: { id: string }) => void;
  tvTab: TvTab;
  setTvTab: (t: TvTab) => void;
  tvSyncing: boolean;
  onOpenPreview: (source: string, externalId: string) => void;
  /** Discovery picks added from outside the discovery list. */
  addedKeys: Set<string>;
}

export default function CategoryView({ category, reloadKey, onReload, onOpenItem, onOpenSeries, onOpenRemake, tvTab, setTvTab, tvSyncing, onOpenPreview, addedKeys }: Props) {
  const meta = CATEGORY_META[category];
  const [data, setData] = useState<LibraryData | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [refreshingAll, setRefreshingAll] = useState(false);
  const [grouping, setGrouping] = useState(false);
  const [pickerItem, setPickerItem] = useState<Item | null>(null);
  const [dragging, setDragging] = useState(false);
  const [overKey, setOverKey] = useState<string | null>(null);
  const [overSection, setOverSection] = useState<Section | null>(null);
  const promptRating = usePromptRating();
  const collapseKey = `mediaspot.collapsed.${category}`;
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>(() => {
    try { return JSON.parse(localStorage.getItem(collapseKey) ?? "{}"); } catch { return {}; }
  });
  const dragRef = useRef<EntryRef | null>(null);
  const dragKeyRef = useRef<string | null>(null);

  const load = useCallback(async () => {
    try {
      setData(await api.listLibrary(category));
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }, [category]);

  useEffect(() => { load(); }, [load, reloadKey]);

  const isTv = category === "tv";
  const [libTab, setLibTab] = useState<"library" | "discover">("library");
  const discoverEnabled = category === "game" || category === "movie";
  const tab: TvTab | "discover" = isTv ? tvTab : libTab;
  const rootRef = useRef<HTMLDivElement>(null);
  const rememberScroll = useTabScroll(rootRef, tab);
  const [visited, setVisited] = useState<Set<string>>(() => new Set([tab]));
  const selectTab = (next: TvTab | "discover") => {
    if (next === tab) return;
    rememberScroll(tab);
    setVisited((v) => new Set(v).add(next));
    if (isTv) setTvTab(next as TvTab);
    else setLibTab(next as "library" | "discover");
  };
  const panel = (key: string) => (tab === key ? undefined : { display: "none" });

  async function refreshAll() {
    setRefreshingAll(true);
    setError(null);
    try {
      const s = await api.refreshAllTv(null);
      if (s.failed > 0) setError(`${s.failed} show(s) failed to refresh: ${s.errors.join("; ")}`);
      onReload();
    } catch (e) {
      setError(String(e));
    } finally {
      setRefreshingAll(false);
    }
  }

  async function autoGroup() {
    setGrouping(true);
    setError(null);
    try {
      const n = await api.autoGroupSeries(category);
      if (n === 0) setError(`No new series detected. You can group ${seriesTerms(category).unit}s manually from a card's ⋯ menu.`);
      onReload();
    } catch (e) {
      setError(String(e));
    } finally {
      setGrouping(false);
    }
  }

  const toggleCollapsed = (sec: Section) => {
    setCollapsed((prev) => {
      const next = { ...prev, [sec]: !prev[sec] };
      try { localStorage.setItem(collapseKey, JSON.stringify(next)); } catch { /* storage unavailable */ }
      return next;
    });
  };

  // While a card is held, scroll the page near its top and bottom edges.
  useEffect(() => {
    if (!dragging) return;
    const scroller = document.querySelector<HTMLElement>(".slot.active");
    if (!scroller) return;
    const ZONE = 110;
    const MAX = 26;
    let y: number | null = null;
    let frame = 0;
    const onOver = (e: DragEvent) => { y = e.clientY; };
    const tick = () => {
      if (y != null) {
        const rect = scroller.getBoundingClientRect();
        const top = rect.top + (scroller.querySelector<HTMLElement>(".view-header")?.offsetHeight ?? 0);
        const bottom = rect.bottom;
        let dy = 0;
        if (y < top + ZONE) dy = -MAX * Math.min(1, (top + ZONE - y) / ZONE);
        else if (y > bottom - ZONE) dy = MAX * Math.min(1, (y - (bottom - ZONE)) / ZONE);
        if (dy !== 0) scroller.scrollTop += Math.sign(dy) * Math.max(1, Math.round(Math.abs(dy)));
      }
      frame = requestAnimationFrame(tick);
    };
    document.addEventListener("dragover", onOver, true);
    frame = requestAnimationFrame(tick);
    return () => {
      document.removeEventListener("dragover", onOver, true);
      cancelAnimationFrame(frame);
    };
  }, [dragging]);

  function endDrag() {
    dragRef.current = null;
    dragKeyRef.current = null;
    setDragging(false);
    setOverKey(null);
    setOverSection(null);
  }

  /** Drops the dragged card onto `target`'s slot, or at the end of the section when there is no target. */
  async function dropOn(section: Section, target: EntryRef | null) {
    const dragged = dragRef.current;
    endDrag();
    if (!dragged) return;
    try {
      await api.moveEntry(category, dragged, section, target);
      if (section === "done" && dragged.kind === "item") {
        const moved = data?.items.find((i) => i.id === dragged.id);
        const bulk = category === "book" && moved?.seriesId != null && (data?.series.find((s) => s.id === moved.seriesId)?.bookCount ?? 0) > 1;
        if (moved && moved.section !== "done" && !bulk) promptRating({ ...moved, section: "done" });
      }
      onReload();
    } catch (e) {
      setError(String(e));
    }
  }

  function startDrag(ref: EntryRef, key: string) {
    dragRef.current = ref;
    dragKeyRef.current = key;
    window.setTimeout(() => { if (dragRef.current === ref) setDragging(true); }, 0);
  }

  /**
   * Cards of a section in manual order. A series appears in every section that holds one of its
   * entries, ordered by the series' own slot; series come before loose items on ties.
   */
  const entriesOf = (sec: Section): Entry[] => {
    const seriesById = new Map((data?.series ?? []).map((s) => [s.id, s]));
    // Book series are one card in their most active section; game and movie series split by section.
    const wholeSeries = category === "book";
    const inSection = (data?.items ?? []).filter((i) => {
      const series = i.seriesId != null ? seriesById.get(i.seriesId) : undefined;
      return wholeSeries && series ? series.section === sec : i.section === sec;
    });
    const groups = new Map<number, Item[]>();
    const entries: Entry[] = [];
    for (const item of inSection) {
      const series = item.seriesId != null ? seriesById.get(item.seriesId) ?? null : null;
      if (!series) entries.push({ kind: "item", item, series: null });
      else groups.set(series.id, [...(groups.get(series.id) ?? []), item]);
    }
    for (const [sid, items] of groups) {
      const series = seriesById.get(sid)!;
      const sorted = [...items].sort(bySeriesOrder);
      entries.push(sorted.length > 1 ? { kind: "stack", series, items: sorted } : { kind: "item", item: sorted[0], series });
    }
    const rank = (e: Entry) => (e.series ? 0 : 1);
    const tie = (e: Entry) => (e.series ? e.series.id : -(e as { item: Item }).item.id);
    const order = (e: Entry) => (e.series ? e.series.sortOrder : (e as { item: Item }).item.sortOrder);
    return entries.sort((x, y) => order(x) - order(y) || rank(x) - rank(y) || tie(x) - tie(y));
  };

  const entryKey = (e: Entry, sec: Section) => (e.series ? `series-${e.series.id}@${sec}` : `item-${(e as { item: Item }).item.id}@${sec}`);

  /**
   * Drag wiring for one card. Dropping onto a series' card targets the series; dragging any card
   * of a series moves just its visible entry.
   */
  const cardDnd = (key: string, dragged: EntryRef, target: EntryRef, sec: Section): CardDnd => ({
    dragging: dragging && dragKeyRef.current === key,
    over: overKey === key && dragKeyRef.current !== key,
    onDragStart: () => startDrag(dragged, key),
    onDragEnd: endDrag,
    onDragEnter: () => { setOverKey(key); setOverSection(null); },
    onDrop: () => (dragKeyRef.current === key ? endDrag() : dropOn(sec, target)),
  });

  return (
    <div className="view" ref={rootRef}>
      <header className="view-header">
        <h1>{meta.icon} {meta.label}</h1>
        <SearchBar category={category} onAdded={onReload} />
        {isTv && (
          <div className="subtabs">
            <button className={`subtab ${tab === "library" ? "active" : ""}`} onClick={() => selectTab("library")}>Library</button>
            <button className={`subtab ${tab === "next" ? "active" : ""}`} onClick={() => selectTab("next")}>Watch Next</button>
            <button className={`subtab ${tab === "upcoming" ? "active" : ""}`} onClick={() => selectTab("upcoming")}>Upcoming</button>
            <button className="subtab" disabled title="Coming soon">Discover</button>
            <div className="spacer" />
            <button className="btn small" onClick={refreshAll} disabled={refreshingAll || tvSyncing}>
              {refreshingAll || tvSyncing ? "Refreshing shows…" : "⟳ Refresh all shows"}
            </button>
          </div>
        )}
        {!isTv && (
          <div className="subtabs">
            <button className={`subtab ${tab === "library" ? "active" : ""}`} onClick={() => selectTab("library")}>Library</button>
            <button
              className={`subtab ${tab === "discover" ? "active" : ""}`}
              disabled={!discoverEnabled}
              title={discoverEnabled ? undefined : "Coming soon"}
              onClick={() => selectTab("discover")}
            >Discover</button>
            <div className="spacer" />
            {hasSeries(category) && tab === "library" && (
              <button className="btn small" onClick={autoGroup} disabled={grouping}>
                {grouping ? "Detecting…" : "⧉ Auto-group series"}
              </button>
            )}
          </div>
        )}
        {hasSeries(category) && tab === "library" && (
          <div className="muted small subtabs-hint">
            {category === "game" || category === "movie"
              ? `Series are detected from ${category === "game" ? "IGDB" : "TMDB"} collections. Use a card's ⋯ menu to group manually.`
              : category === "tv"
                ? "Series are detected from shared franchise titles. Use a card's ⋯ menu to group manually."
                : "Series are detected from Hardcover data and similar titles. Use a card's ⋯ menu to group manually."}
          </div>
        )}
      </header>

      {error && (
        <div className="error-banner">
          <span>{error}</span>
          <button onClick={() => setError(null)}>✕</button>
        </div>
      )}

      {data && (
        <div style={panel("library")}>
          {meta.sections.map(({ key: sec, label }, secIndex) => {
            const entries = entriesOf(sec);
            const zone = dragging && overSection === sec && overKey === null;
            return (
              <section
                className={`library-section${zone ? " drop-zone" : ""}`}
                key={sec}
                onDragOver={(e) => {
                  if (!dragRef.current) return;
                  e.preventDefault();
                  e.dataTransfer.dropEffect = "move";
                }}
                onDragEnter={() => { if (dragRef.current) { setOverSection(sec); setOverKey(null); } }}
                onDrop={(e) => { e.preventDefault(); dropOn(sec, null); }}
              >
                <div className="section-header">
                  <button
                    className="section-toggle"
                    aria-expanded={!collapsed[sec]}
                    title={collapsed[sec] ? `Expand ${label}` : `Collapse ${label}`}
                    onClick={() => toggleCollapsed(sec)}
                  >
                    {collapsed[sec] ? "▸" : "▾"}
                  </button>
                  <h2>{label}</h2>
                  <span className="count">{entries.length}</span>
                </div>
                {collapsed[sec] ? null : entries.length === 0 ? (
                  <p className="empty">
                    {secIndex === 0
                      ? `Nothing in ${label} yet. Use the search bar above to add ${meta.noun}.`
                      : `Nothing in ${label} yet.`}
                  </p>
                ) : (
                  <div className="card-grid">
                    {entries.map((e) => {
                      const key = entryKey(e, sec);
                      if (e.kind === "stack") {
                        const main = stackLayout(e.items).main;
                        const dragged: EntryRef = category === "book" ? { kind: "series", id: e.series.id } : { kind: "item", id: main.id };
                        return (
                          <SeriesCard
                            key={key}
                            series={e.series}
                            items={e.items}
                            onOpen={onOpenSeries}
                            onOpenItem={onOpenItem}
                            onChanged={onReload}
                            onError={setError}
                            dnd={cardDnd(key, dragged, { kind: "series", id: e.series.id }, sec)}
                          />
                        );
                      }
                      const target: EntryRef = e.series ? { kind: "series", id: e.series.id } : { kind: "item", id: e.item.id };
                      return (
                        <MediaCard
                          key={key}
                          item={e.item}
                          onOpen={onOpenItem}
                          onOpenSeries={e.series ? onOpenSeries : undefined}
                          onOpenRemake={onOpenRemake}
                          onChanged={onReload}
                          onError={setError}
                          onAddToSeries={hasSeries(category) && !e.series ? setPickerItem : undefined}
                          dnd={cardDnd(key, { kind: "item", id: e.item.id }, target, sec)}
                        />
                      );
                    })}
                  </div>
                )}
              </section>
            );
          })}
        </div>
      )}
      {visited.has("discover") && (
        <div style={panel("discover")}>
          <DiscoverView category={category} onAdded={onReload} onOpen={onOpenPreview} addedKeys={addedKeys} />
        </div>
      )}
      {visited.has("next") && (
        <div style={panel("next")}>
          <WatchNext onOpen={onOpenItem} reloadKey={reloadKey} onChanged={onReload} />
        </div>
      )}
      {visited.has("upcoming") && (
        <div style={panel("upcoming")}>
          <Upcoming onOpen={onOpenItem} reloadKey={reloadKey} />
        </div>
      )}

      {pickerItem && (
        <SeriesPickerDialog
          item={pickerItem}
          onClose={() => setPickerItem(null)}
          onDone={() => { setPickerItem(null); onReload(); }}
        />
      )}
    </div>
  );
}