import { useCallback, useEffect, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api, Category, CATEGORY_META, Episode, hasSeries, Item, Section, sectionLabel as labelFor } from "../api";
import { displaySubtitle, factLabel, fmtDate, fmtDateTime, parseDate } from "../utils";
import { usePromptRating } from "../ratePrompt";
import Art from "./Art";
import StarRating from "./StarRating";
import EpisodeList from "./EpisodeList";
import SeriesCollectionPanel from "./SeriesCollectionPanel";

function tvStatusLine(item: Item): string | null {
  const t = item.tv;
  if (!t) return null;
  if (t.total === 0) return "No episode information yet.";
  if (t.fullyComplete) return "✅ Series finished — every episode watched.";
  const unwatched = t.aired - t.watchedAired;
  if (unwatched > 0) return `▶ ${unwatched} unwatched episode${unwatched === 1 ? "" : "s"} available.`;
  if (t.caughtUp) {
    return t.nextAirdate
      ? `⏳ Up to date — next episode airs ${fmtDate(t.nextAirdate)}.`
      : `⏳ Up to date — waiting on new episodes (status: ${item.status ?? "unknown"}).`;
  }
  return null;
}

interface Props {
  id: number;
  category: Category;
  /** Changes when the library may have changed. */
  reloadKey: number;
  onBack: () => void;
  onOpenSeries: (seriesId: number) => void;
}

export default function DetailsPage({ id, category, reloadKey, onBack, onOpenSeries }: Props) {
  const [item, setItem] = useState<Item | null>(null);
  const [episodes, setEpisodes] = useState<Episode[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [editingDate, setEditingDate] = useState<string | null>(null);
  // undefined while looking up, null when the title has no trailer
  const [trailer, setTrailer] = useState<string | null | undefined>(undefined);
  const promptRating = usePromptRating();

  const loadEpisodes = useCallback(async () => {
    setEpisodes(await api.getEpisodes(id));
  }, [id]);

  const load = useCallback(async () => {
    try {
      const it = await api.getItem(category, id);
      setItem(it);
      if (it.category === "tv") await loadEpisodes();
    } catch (e) {
      setError(String(e));
    }
  }, [id, category, loadEpisodes]);

  useEffect(() => { load(); }, [load, reloadKey]);

  const hasTrailer = category === "movie" || category === "tv";
  useEffect(() => {
    if (!hasTrailer) return;
    let cancelled = false;
    setTrailer(undefined);
    api.getTrailer(category, id).then(
      (url) => { if (!cancelled) setTrailer(url); },
      () => { if (!cancelled) setTrailer(null); },
    );
    return () => { cancelled = true; };
  }, [category, id, hasTrailer]);

  useEffect(() => {
    if (!notice) return;
    const t = window.setTimeout(() => setNotice(null), 6000);
    return () => window.clearTimeout(t);
  }, [notice]);

  if (!item) {
    return (
      <div className="view details-view">
        <div className="details-topbar"><button className="btn" onClick={onBack}>← Back</button></div>
        {error ? <div className="error-banner"><span>{error}</span></div> : <p className="muted">Loading…</p>}
      </div>
    );
  }

  const meta = CATEGORY_META[item.category];
  const otherSections = meta.sections.filter((s) => s.key !== item.section);
  const facts = item.extra?.facts ?? [];
  const genres = item.extra?.genres ?? [];
  const links = item.extra?.links ?? [];
  const inSeries = hasSeries(item.category) && item.seriesId != null;
  const sectionLabel = (s: Section) => labelFor(item.category, s);

  function sectionChangeNotice(before: Section, after: Item) {
    if (before === after.section) return;
    setNotice(after.section === "done" ? `🎉 Moved to ${sectionLabel("done")}.` : `Moved to ${sectionLabel(after.section)}.`);
  }

  async function applyShowUpdate(updated: Item) {
    if (item) {
      sectionChangeNotice(item.section, updated);
      if (item.section !== "done") promptRating(updated);
    }
    setItem(updated);
    await loadEpisodes();
  }

  async function rate(r: number) {
    try { setItem(await api.setRating(category, id, r)); } catch (e) { setError(String(e)); }
  }

  async function saveDate() {
    if (!editingDate) return;
    try {
      setItem(await api.setDoneDate(category, id, editingDate));
      setEditingDate(null);
    } catch (e) { setError(String(e)); }
  }

  function startEditDate() {
    const d = parseDate(item?.completedAt);
    if (d) setEditingDate(`${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`);
  }

  async function refresh() {
    if (!item) return;
    setBusy(true);
    setError(null);
    try {
      const before = item.section;
      const it = await api.refreshItem(category, id);
      setItem(it);
      if (it.category === "tv") await loadEpisodes();
      if (before !== it.section) sectionChangeNotice(before, it);
      else setNotice("Details refreshed.");
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function move(section: Section) {
    try {
      const before = item?.section;
      const moved = await api.setSection(category, id, section);
      setItem(moved);
      if (before !== "done") promptRating(moved);
    } catch (e) { setError(String(e)); }
  }

  async function remove() {
    try { await api.removeItem(category, id); onBack(); } catch (e) { setError(String(e)); }
  }

  async function open(url: string) {
    try { await openUrl(url); } catch (e) { setError(String(e)); }
  }

  const tvLine = item.category === "tv" ? tvStatusLine(item) : null;

  return (
    <div className="view details-view">
      <div className="details-topbar">
        <button className="btn" onClick={onBack}>← Back</button>
      </div>
      {error && (
        <div className="error-banner">
          <span>{error}</span>
          <button onClick={() => setError(null)}>✕</button>
        </div>
      )}
      {notice && <div className="notice">{notice}</div>}

      <div className="details-top">
        <div className="details-side">
          <div className="details-art"><Art src={item.imageUrl} title={item.title} /></div>
          {hasTrailer && (
            <button
              className="btn trailer-btn"
              disabled={!trailer}
              title={trailer ? "Open the trailer on YouTube" : trailer === undefined ? "Looking for a trailer" : "No trailer found"}
              onClick={() => trailer && open(trailer)}
            >
              {trailer === undefined ? "…" : trailer ? "▶ Watch Trailer" : "No Trailer"}
            </button>
          )}
        </div>
        <div className="details-info">
          <div className="details-kicker">
            {meta.label} · <span className={`pill ${item.section}`}>{sectionLabel(item.section)}</span>
            {" · "}{item.source === "manual" ? "Manual entry" : `via ${meta.provider}`}
            {inSeries && (
              <>
                {" · "}Part of{" "}
                <button className="link" onClick={() => onOpenSeries(item.seriesId!)}>
                  {item.seriesTitle ?? "series"}
                </button>
                {item.seriesPosition != null && ` #${item.seriesPosition}`}
              </>
            )}
          </div>
          <h1 className="details-title">{item.title}</h1>
          {displaySubtitle(item) && <div className="details-sub">{displaySubtitle(item)}</div>}

          <StarRating value={item.rating} onChange={rate} />

          {genres.length > 0 && (
            <div className="chips">{genres.map((g) => <span className="chip" key={g}>{g}</span>)}</div>
          )}
          {tvLine && <div className="tv-status">{tvLine}</div>}

          {facts.length > 0 && (
            <dl className="facts">
              {facts.map((f, i) => (
                <div className="fact" key={i}><dt>{factLabel(f.label, f.value)}</dt><dd>{f.value}</dd></div>
              ))}
            </dl>
          )}

          {links.length > 0 && (
            <div className="links">
              {links.map((l) => (
                <button key={l.url} className="btn small link-btn" title={l.url} onClick={() => open(l.url)}>
                  ↗ {l.label}
                </button>
              ))}
            </div>
          )}

          <p className="summary">{item.summary || "No description available."}</p>

          <div className="details-actions">
            <button
              className="btn primary"
              onClick={refresh}
              disabled={busy || item.source === "manual"}
              title={item.source === "manual" ? "Manual entries have no online source" : "Fetch latest data"}
            >
              {busy ? "Refreshing…" : "⟳ Refresh"}
            </button>
            {otherSections.map((s) => (
              <button className="btn" key={s.key} onClick={() => move(s.key)}>Move to {s.label}</button>
            ))}
            {confirmRemove ? (
              <>
                <button className="btn danger solid" onClick={remove}>Confirm remove</button>
                <button className="btn" onClick={() => setConfirmRemove(false)}>Cancel</button>
              </>
            ) : (
              <button className="btn danger" onClick={() => setConfirmRemove(true)}>Remove</button>
            )}
          </div>
          {((item.section === "done" && item.completedAt) || item.lastRefreshed) && (
            <div className="muted small meta-line">
              {item.section === "done" && item.completedAt && (
                editingDate !== null ? (
                  <span className="date-edit-row">
                    {meta.doneDateLabel}
                    <input
                      className="date-input"
                      type="date"
                      autoFocus
                      value={editingDate}
                      max={new Date().toLocaleDateString("en-CA")}
                      onChange={(e) => setEditingDate(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") saveDate();
                        if (e.key === "Escape") setEditingDate(null);
                      }}
                    />
                    <button className="link" disabled={!editingDate} onClick={saveDate}>Save</button>
                    <button className="link" onClick={() => setEditingDate(null)}>Cancel</button>
                  </span>
                ) : (
                  <span>
                    {meta.doneDateLabel} {fmtDate(item.completedAt)}
                    <button className="date-edit" title={`Edit date`} aria-label="Edit date" onClick={startEditDate}>✎</button>
                  </span>
                )
              )}
              {item.section === "done" && item.completedAt && item.lastRefreshed && <span>·</span>}
              {item.lastRefreshed && <span>Refreshed {fmtDateTime(item.lastRefreshed)}</span>}
            </div>
          )}
        </div>
      </div>

      {(item.category === "game" || item.category === "movie") && (
        <SeriesCollectionPanel item={item} onChanged={load} onError={(m) => setError(m)} onNotice={setNotice} />
      )}

      {item.category === "tv" && (
        <EpisodeList
          item={item}
          episodes={episodes}
          onShowUpdated={applyShowUpdate}
          onEpisodesChanged={load}
          onError={(m) => setError(m)}
        />
      )}
    </div>
  );
}