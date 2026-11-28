import { useCallback, useEffect, useRef, useState } from "react";
import { api, Category, CATEGORY_META, EntryRef, hasSeries, Item, LibraryData, Section, SeriesSummary, seriesTerms } from "../api";
import type { TvTab } from "../App";
import SearchBar from "./SearchBar";
import MediaCard, { CardDnd } from "./MediaCard";
import SeriesCard from "./SeriesCard";
import WatchNext from "./WatchNext";
import Upcoming from "./Upcoming";
import { SeriesPickerDialog } from "./SeriesDialogs";

type Entry = { kind: "series"; series: SeriesSummary } | { kind: "item"; item: Item };

interface Props {
  category: Category;
  reloadKey: number;
  onReload: () => void;
  onOpenItem: (id: number) => void;
  onOpenSeries: (id: number) => void;
  tvTab: TvTab;
  setTvTab: (t: TvTab) => void;
  tvSyncing: boolean;
}

export default function CategoryView({ category, reloadKey, onReload, onOpenItem, onOpenSeries, tvTab, setTvTab, tvSyncing }: Props) {
  const meta = CATEGORY_META[category];
  const [data, setData] = useState<LibraryData | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [refreshingAll, setRefreshingAll] = useState(false);
  const [grouping, setGrouping] = useState(false);
  const [pickerItem, setPickerItem] = useState<Item | null>(null);
  const [dragging, setDragging] = useState(false);
  const [overKey, setOverKey] = useState<string | null>(null);
  const [overSection, setOverSection] = useState<Section | null>(null);
  const dragRef = useRef<EntryRef | null>(null);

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
  const tab: TvTab = isTv ? tvTab : "library";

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

  function endDrag() {
    dragRef.current = null;
    setDragging(false);
    setOverKey(null);
    setOverSection(null);
  }

  /** Drops the dragged card onto `target`'s slot, or at the end of the section when there is no target. */
  async function dropOn(section: Section, target: EntryRef | null) {
    const dragged = dragRef.current;
    endDrag();
    if (!dragged || (target && target.kind === dragged.kind && target.id === dragged.id)) return;
    try {
      await api.moveEntry(category, dragged, section, target);
      onReload();
    } catch (e) {
      setError(String(e));
    }
  }

  function startDrag(ref: EntryRef) {
    dragRef.current = ref;
    window.setTimeout(() => { if (dragRef.current === ref) setDragging(true); }, 0);
  }

  const keyOf = (ref: EntryRef) => `${ref.kind}-${ref.id}`;

  /** Series cards and loose items of a section in manual order (series first on ties). */
  const entriesOf = (sec: Section): Entry[] => {
    const entries: Entry[] = [
      ...(data?.series.filter((s) => s.section === sec) ?? []).map((series): Entry => ({ kind: "series", series })),
      ...(data?.items.filter((i) => i.section === sec) ?? []).map((item): Entry => ({ kind: "item", item })),
    ];
    const rank = (e: Entry) => (e.kind === "series" ? 0 : 1);
    const tie = (e: Entry) => (e.kind === "series" ? e.series.id : -e.item.id);
    const order = (e: Entry) => (e.kind === "series" ? e.series.sortOrder : e.item.sortOrder);
    return entries.sort((x, y) => order(x) - order(y) || rank(x) - rank(y) || tie(x) - tie(y));
  };

  const cardDnd = (ref: EntryRef, sec: Section): CardDnd => ({
    dragging: dragging && dragRef.current?.kind === ref.kind && dragRef.current.id === ref.id,
    over: overKey === keyOf(ref) && keyOf(dragRef.current ?? { kind: "item", id: -1 }) !== keyOf(ref),
    onDragStart: () => startDrag(ref),
    onDragEnd: endDrag,
    onDragEnter: () => { setOverKey(keyOf(ref)); setOverSection(null); },
    onDrop: () => dropOn(sec, ref),
  });

  return (
    <div className="view">
      <header className="view-header">
        <h1>{meta.icon} {meta.label}</h1>
        <SearchBar category={category} onAdded={onReload} />
        {isTv && (
          <div className="subtabs">
            <button className={`subtab ${tab === "library" ? "active" : ""}`} onClick={() => setTvTab("library")}>Library</button>
            <button className={`subtab ${tab === "next" ? "active" : ""}`} onClick={() => setTvTab("next")}>Watch Next</button>
            <button className={`subtab ${tab === "upcoming" ? "active" : ""}`} onClick={() => setTvTab("upcoming")}>Upcoming</button>
            <div className="spacer" />
            <button className="btn small" onClick={refreshAll} disabled={refreshingAll || tvSyncing}>
              {refreshingAll || tvSyncing ? "Refreshing shows…" : "⟳ Refresh all shows"}
            </button>
          </div>
        )}
        {hasSeries(category) && (
          <div className="subtabs">
            <span className="muted small">
              {category === "game"
                ? "Series are detected from IGDB collections. Use a card's ⋯ menu to group manually."
                : "Series are detected from Hardcover data and similar titles. Use a card's ⋯ menu to group manually."}
            </span>
            <div className="spacer" />
            <button className="btn small" onClick={autoGroup} disabled={grouping}>
              {grouping ? "Detecting…" : "⧉ Auto-group series"}
            </button>
          </div>
        )}
      </header>

      {error && (
        <div className="error-banner">
          <span>{error}</span>
          <button onClick={() => setError(null)}>✕</button>
        </div>
      )}

      {tab === "library" && data && (
        <>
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
                  <h2>{label}</h2>
                  <span className="count">{entries.length}</span>
                </div>
                {entries.length === 0 ? (
                  <p className="empty">
                    {secIndex === 0
                      ? `Nothing in ${label} yet. Use the search bar above to add ${meta.noun}.`
                      : `Nothing in ${label} yet.`}
                  </p>
                ) : (
                  <div className="card-grid">
                    {entries.map((e) =>
                      e.kind === "series" ? (
                        <SeriesCard
                          key={`s${e.series.id}`}
                          series={e.series}
                          onOpen={onOpenSeries}
                          onChanged={onReload}
                          onError={setError}
                          dnd={cardDnd({ kind: "series", id: e.series.id }, sec)}
                        />
                      ) : (
                        <MediaCard
                          key={e.item.id}
                          item={e.item}
                          onOpen={onOpenItem}
                          onChanged={onReload}
                          onError={setError}
                          onAddToSeries={hasSeries(category) ? setPickerItem : undefined}
                          dnd={cardDnd({ kind: "item", id: e.item.id }, sec)}
                        />
                      )
                    )}
                  </div>
                )}
              </section>
            );
          })}
        </>
      )}
      {tab === "next" && <WatchNext onOpen={onOpenItem} reloadKey={reloadKey} onChanged={onReload} />}
      {tab === "upcoming" && <Upcoming onOpen={onOpenItem} reloadKey={reloadKey} />}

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