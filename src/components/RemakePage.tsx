import { useEffect, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api, Category, CATEGORY_META, Item, ItemPreview, sectionLabel } from "../api";
import { factLabel, fmtDate } from "../utils";
import Art from "./Art";

interface Props {
  category: Category;
  /** The library entry this remake is an alternative to. */
  parentId: number;
  source: string;
  externalId: string;
  onBack: () => void;
  /** Called after the library changed. */
  onChanged: () => void;
}

/** Provider details for a remake, with options to add it or swap it in for the original. */
export default function RemakePage({ category, parentId, source, externalId, onBack, onChanged }: Props) {
  const meta = CATEGORY_META[category];
  const [preview, setPreview] = useState<ItemPreview | null>(null);
  const [parent, setParent] = useState<Item | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.previewDetails(category, source, externalId).then(setPreview).catch((e) => setError(String(e)));
    api.getItem(category, parentId).then(setParent).catch((e) => setError(String(e)));
  }, [category, source, externalId, parentId]);

  async function add(replace: boolean) {
    if (!parent) return;
    setBusy(true);
    setError(null);
    try {
      await api.addFromSearch(category, source, externalId, parent.section, parent.seriesId);
      if (replace) await api.removeItem(category, parent.id);
      onChanged();
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  }

  const facts = preview?.extra?.facts ?? [];
  const genres = preview?.extra?.genres ?? [];
  const links = preview?.extra?.links ?? [];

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
      {!preview ? (
        !error && <p className="muted">Loading…</p>
      ) : (
        <div className="details-top">
          <div className="details-art"><Art src={preview.imageUrl} title={preview.title} /></div>
          <div className="details-info">
            <div className="details-kicker">
              {meta.label} · Not in your library · via {meta.provider}
              {parent && <> · Remake of {parent.title}</>}
            </div>
            <h1 className="details-title">{preview.title}</h1>
            {preview.subtitle && <div className="details-sub">{preview.subtitle}</div>}
            {genres.length > 0 && <div className="chips">{genres.map((g) => <span className="chip" key={g}>{g}</span>)}</div>}
            {facts.length > 0 && (
              <dl className="facts">
                {facts.map((f, i) => <div className="fact" key={i}><dt>{factLabel(f.label, f.value)}</dt><dd>{f.value}</dd></div>)}
              </dl>
            )}
            {links.length > 0 && (
              <div className="links">
                {links.map((l) => (
                  <button key={l.url} className="btn small link-btn" title={l.url} onClick={() => openUrl(l.url).catch((e) => setError(String(e)))}>
                    ↗ {l.label}
                  </button>
                ))}
              </div>
            )}
            <p className="summary">{preview.summary || "No description available."}</p>
            <div className="details-actions">
              <button className="btn primary" disabled={busy || !parent} onClick={() => add(false)}>
                {parent ? `Add to ${sectionLabel(category, parent.section)}` : "Add"}
              </button>
              <button className="btn" disabled={busy || !parent} onClick={() => add(true)}>
                {parent ? `Replace “${parent.title}”` : "Replace"}
              </button>
            </div>
            {preview.releaseDate && <div className="muted small">Release date {fmtDate(preview.releaseDate)}</div>}
          </div>
        </div>
      )}
    </div>
  );
}
