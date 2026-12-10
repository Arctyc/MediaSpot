import { ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, Category, HistoryEntry, HISTORY_ADDED_EVENT, Item } from "./api";
import Sidebar from "./components/Sidebar";
import CategoryView from "./components/CategoryView";
import DetailsPage from "./components/DetailsPage";
import SeriesPage from "./components/SeriesPage";
import PreviewPage from "./components/PreviewPage";
import RemakePage from "./components/RemakePage";
import SettingsPage from "./components/SettingsPage";
import HistoryPage from "./components/HistoryPage";
import StatsPage from "./components/StatsPage";
import Toasts from "./components/Toasts";
import { PrefsContext } from "./prefs";
import { RatePromptProvider } from "./ratePrompt";

export type TvTab = "library" | "next" | "upcoming" | "discover";
export type Page = Category | "settings" | "history" | "stats";

/** Simple navigation stack so "Back" always returns to where you came from. */
export type View =
  | { kind: "library"; category: Category }
  | { kind: "series"; id: number; category: Category }
  | { kind: "item"; id: number; category: Category }
  | { kind: "remake"; category: Category; parentId: number; source: string; externalId: string }
  | { kind: "preview"; category: Category; source: string; externalId: string }
  | { kind: "settings" }
  | { kind: "stats" }
  | { kind: "history"; entryId: number | null };

interface Nav {
  active: Page;
  stacks: Partial<Record<Page, View[]>>;
}

function rootView(p: Page): View {
  if (p === "settings") return { kind: "settings" };
  if (p === "history") return { kind: "history", entryId: null };
  if (p === "stats") return { kind: "stats" };
  return { kind: "library", category: p };
}

function viewKey(v: View): string {
  switch (v.kind) {
    case "library": return `library-${v.category}`;
    case "series": return `series-${v.category}-${v.id}`;
    case "item": return `item-${v.category}-${v.id}`;
    case "remake": return `remake-${v.parentId}-${v.externalId}`;
    case "preview": return `preview-${v.source}-${v.externalId}`;
    case "settings": return "settings";
    case "stats": return "stats";
    case "history": return `history-${v.entryId ?? "list"}`;
  }
}

/** Keeps a view mounted while hidden and restores its scroll position when it is shown again. */
function Slot({ active, onReveal, children }: { active: boolean; onReveal: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const scroll = useRef(0);
  const wasActive = useRef(active);
  useLayoutEffect(() => {
    if (!active) { wasActive.current = false; return; }
    if (ref.current) ref.current.scrollTop = scroll.current;
    if (!wasActive.current) onReveal();
    wasActive.current = true;
  }, [active]);
  return (
    <div
      ref={ref}
      className={`slot${active ? " active" : ""}`}
      style={active ? undefined : { display: "none" }}
      onScroll={(e) => { if (active) scroll.current = e.currentTarget.scrollTop; }}
    >
      {children}
    </div>
  );
}

const MAX_TOASTS = 5;
const TOAST_MS = 8000;

export default function App() {
  // Null until the startup category is known. Every visited page keeps its own stack of live views.
  const [nav, setNav] = useState<Nav | null>(null);
  const [previewAdded, setPreviewAdded] = useState<Set<string>>(new Set());
  const [seriesHoverPreview, setSeriesHoverPreview] = useState(true);
  const [ratingPrompt, setRatingPrompt] = useState(true);
  const [tvTab, setTvTab] = useState<TvTab>("library");
  const [reloadKey, setReloadKey] = useState(0);
  const [tvSyncing, setTvSyncing] = useState(false);
  const [toasts, setToasts] = useState<HistoryEntry[]>([]);
  const [historyKey, setHistoryKey] = useState(0);
  const started = useRef(false);
  const listenerReady = useRef<Promise<unknown>>(Promise.resolve());

  const bump = () => setReloadKey((k) => k + 1);
  const push = (v: View) =>
    setNav((n) => (n ? { ...n, stacks: { ...n.stacks, [n.active]: [...(n.stacks[n.active] ?? []), v] } } : n));
  const back = () =>
    setNav((n) => {
      const st = n?.stacks[n.active];
      return n && st && st.length > 1 ? { ...n, stacks: { ...n.stacks, [n.active]: st.slice(0, -1) } } : n;
    });
  const navigate = (p: Page) => {
    if (p !== "settings" && p !== "history" && p !== "stats") api.setLastCategory(p).catch(() => {});
    setNav((n) => {
      if (!n) return n;
      const st = n.stacks[p];
      if (p === n.active && st) return { ...n, stacks: { ...n.stacks, [p]: st.slice(0, 1) } };
      return { active: p, stacks: { ...n.stacks, [p]: st ?? [rootView(p)] } };
    });
  };
  const dismissToast = (id: number) => setToasts((t) => t.filter((x) => x.id !== id));
  const onHistoryAdded = (e: HistoryEntry) => {
    setHistoryKey((k) => k + 1);
    setToasts((t) => [...t.filter((x) => x.id !== e.id), e].slice(-MAX_TOASTS));
    window.setTimeout(() => dismissToast(e.id), TOAST_MS);
  };
  const openHistoryEntry = (entryId: number) =>
    setNav((n) => {
      if (!n) return n;
      const cur = n.stacks.history ?? [rootView("history")];
      const top = cur[cur.length - 1];
      const next: View = { kind: "history", entryId };
      const st = top.kind === "history" && top.entryId != null ? [...cur.slice(0, -1), next] : [...cur, next];
      return { active: "history", stacks: { ...n.stacks, history: st } };
    });
  const loadPrefs = () =>
    api.getSettings().then((s) => { setSeriesHoverPreview(s.seriesHoverPreview); setRatingPrompt(s.ratingPrompt); }).catch(() => {});

  useEffect(() => {
    let off: (() => void) | undefined;
    let cancelled = false;
    listenerReady.current = listen<HistoryEntry>(HISTORY_ADDED_EVENT, (ev) => onHistoryAdded(ev.payload))
      .then((unlisten) => { if (cancelled) unlisten(); else off = unlisten; })
      .catch(() => {});
    return () => { cancelled = true; off?.(); };
  }, []);

  useEffect(() => {
    if (started.current) return;
    started.current = true;
    api.initRegion(navigator.language).catch(() => {});
    loadPrefs();
    api
      .startupCategory()
      .catch((): Category => "movie")
      .then((c) => {
        api.setLastCategory(c).catch(() => {});
        setNav({ active: c, stacks: { [c]: [rootView(c)] } });
      });
    setTvSyncing(true);
    listenerReady.current
      .then(() => api.refreshAllTv(12))
      .then((s) => { if (s.refreshed > 0) bump(); })
      .catch(() => {})
      .finally(() => setTvSyncing(false));
  }, []);

  if (!nav) return <div className="app" />;
  const activeStack = nav.stacks[nav.active] ?? [];
  const top = activeStack[activeStack.length - 1];
  const activePage: Page = top.kind === "settings" || top.kind === "history" || top.kind === "stats" ? top.kind : top.category;

  const openRemake = (parent: Item, remake: { id: string }) =>
    push({ kind: "remake", category: parent.category, parentId: parent.id, source: "igdb", externalId: remake.id });

  const renderView = (current: View): ReactNode => {
  let content;
  switch (current.kind) {
    case "settings":
      content = <SettingsPage onSaved={loadPrefs} />;
      break;
    case "stats":
      content = <StatsPage reloadKey={reloadKey} />;
      break;
    case "history":
      content = (
        <HistoryPage
          key={`history-${current.entryId ?? "list"}`}
          entryId={current.entryId}
          reloadKey={historyKey}
          onOpenEntry={openHistoryEntry}
          onOpenItem={(category, id) => push({ kind: "item", id, category })}
          onBack={back}
        />
      );
      break;
    case "library":
      content = (
        <CategoryView
          key={current.category}
          category={current.category}
          reloadKey={reloadKey}
          onReload={bump}
          onOpenItem={(id) => push({ kind: "item", id, category: current.category })}
          onOpenSeries={(id) => push({ kind: "series", id, category: current.category })}
          onOpenRemake={openRemake}
          tvTab={tvTab}
          setTvTab={setTvTab}
          addedKeys={previewAdded}
          onOpenPreview={(source, externalId) => push({ kind: "preview", category: current.category, source, externalId })}
          tvSyncing={tvSyncing}
        />
      );
      break;
    case "series":
      content = (
        <SeriesPage
          key={`${current.category}-${current.id}`}
          id={current.id}
          category={current.category}
          reloadKey={reloadKey}
          onBack={back}
          onOpenBook={(id) => push({ kind: "item", id, category: current.category })}
          onOpenRemake={openRemake}
        />
      );
      break;
    case "remake":
      content = (
        <RemakePage
          key={`${current.parentId}-${current.externalId}`}
          category={current.category}
          parentId={current.parentId}
          source={current.source}
          externalId={current.externalId}
          onBack={back}
          onChanged={() => { bump(); back(); }}
        />
      );
      break;
    case "preview":
      content = (
        <PreviewPage
          key={`${current.source}-${current.externalId}`}
          category={current.category}
          source={current.source}
          externalId={current.externalId}
          onBack={back}
          onAdded={() => {
            setPreviewAdded((prev) => new Set(prev).add(`${current.source}:${current.externalId}`));
            bump();
            back();
          }}
        />
      );
      break;
    case "item":
      content = (
        <DetailsPage
          key={`${current.category}-${current.id}`}
          id={current.id}
          category={current.category}
          reloadKey={reloadKey}
          onBack={back}
          onOpenSeries={(sid) => push({ kind: "series", id: sid, category: current.category })}
        />
      );
      break;
  }
  return content;
  };

  return (
    <div className="app">
      <Sidebar page={activePage} onNavigate={navigate} />
      <PrefsContext.Provider value={{ seriesHoverPreview, ratingPrompt }}>
        <RatePromptProvider enabled={ratingPrompt} onRated={bump}>
          <main className="main">
            {Object.entries(nav.stacks).flatMap(([page, st]) =>
              (st ?? []).map((v, i) => (
                <Slot
                  key={`${page}:${i}:${viewKey(v)}`}
                  active={page === nav.active && i === (st?.length ?? 0) - 1}
                  onReveal={bump}
                >
                  {renderView(v)}
                </Slot>
              )),
            )}
          </main>
        </RatePromptProvider>
      </PrefsContext.Provider>
      <Toasts
        toasts={toasts}
        onOpen={(t) => { dismissToast(t.id); openHistoryEntry(t.id); }}
        onDismiss={dismissToast}
      />
    </div>
  );
}