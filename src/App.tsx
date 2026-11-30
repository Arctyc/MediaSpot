import { useEffect, useRef, useState } from "react";
import { api, Category, Item } from "./api";
import Sidebar from "./components/Sidebar";
import CategoryView from "./components/CategoryView";
import DetailsPage from "./components/DetailsPage";
import SeriesPage from "./components/SeriesPage";
import RemakePage from "./components/RemakePage";
import SettingsPage from "./components/SettingsPage";
import { PrefsContext } from "./prefs";
import { RatePromptProvider } from "./ratePrompt";

export type TvTab = "library" | "next" | "upcoming";
export type Page = Category | "settings";

/** Simple navigation stack so "Back" always returns to where you came from. */
export type View =
  | { kind: "library"; category: Category }
  | { kind: "series"; id: number; category: Category }
  | { kind: "item"; id: number; category: Category }
  | { kind: "remake"; category: Category; parentId: number; source: string; externalId: string }
  | { kind: "settings" };

export default function App() {
  // Null until the startup category is known.
  const [stack, setStack] = useState<View[] | null>(null);
  const [seriesHoverPreview, setSeriesHoverPreview] = useState(true);
  const [ratingPrompt, setRatingPrompt] = useState(true);
  const [tvTab, setTvTab] = useState<TvTab>("library");
  const [reloadKey, setReloadKey] = useState(0);
  const [tvSyncing, setTvSyncing] = useState(false);
  const started = useRef(false);

  const bump = () => setReloadKey((k) => k + 1);
  const push = (v: View) => setStack((s) => [...(s ?? []), v]);
  const back = () => setStack((s) => (s && s.length > 1 ? s.slice(0, -1) : s));
  const navigate = (p: Page) => {
    if (p !== "settings") api.setLastCategory(p).catch(() => {});
    setStack([p === "settings" ? { kind: "settings" } : { kind: "library", category: p }]);
  };
  const loadPrefs = () =>
    api.getSettings().then((s) => { setSeriesHoverPreview(s.seriesHoverPreview); setRatingPrompt(s.ratingPrompt); }).catch(() => {});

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
        setStack([{ kind: "library", category: c }]);
      });
    setTvSyncing(true);
    api
      .refreshAllTv(12)
      .then((s) => { if (s.refreshed > 0) bump(); })
      .catch(() => {})
      .finally(() => setTvSyncing(false));
  }, []);

  if (!stack) return <div className="app" />;
  const current = stack[stack.length - 1];
  const activePage: Page = current.kind === "settings" ? "settings" : current.category;

  const openRemake = (parent: Item, remake: { id: string }) =>
    push({ kind: "remake", category: parent.category, parentId: parent.id, source: "igdb", externalId: remake.id });

  let content;
  switch (current.kind) {
    case "settings":
      content = <SettingsPage onSaved={loadPrefs} />;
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
    case "item":
      content = (
        <DetailsPage
          key={`${current.category}-${current.id}`}
          id={current.id}
          category={current.category}
          onBack={back}
          onOpenSeries={(sid) => push({ kind: "series", id: sid, category: current.category })}
        />
      );
      break;
  }

  return (
    <div className="app">
      <Sidebar page={activePage} onNavigate={navigate} />
      <PrefsContext.Provider value={{ seriesHoverPreview, ratingPrompt }}>
        <RatePromptProvider enabled={ratingPrompt} onRated={bump}>
          <main className="main">{content}</main>
        </RatePromptProvider>
      </PrefsContext.Provider>
    </div>
  );
}