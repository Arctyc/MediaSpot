import { useEffect, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api, Category, CATEGORY_META, ItemPreview, Section } from "../api";
import { usePromptRating } from "../ratePrompt";
import { factLabel, fmtDate } from "../utils";
import Art from "./Art";

interface Props {
  category: Category;
  source: string;
  externalId: string;
  onBack: () => void;
  /** Called after the entry was added to the library. */
  onAdded: () => void;
}

/** Provider details for an entry that is not in the library yet, with add buttons. */
export default function PreviewPage({ category, source, externalId, onBack, onAdded }: Props) {
  const meta = CATEGORY_META[category];
  const promptRating = usePromptRating();
  const [preview, setPreview] = useState<ItemPreview | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.previewDetails(category, source, externalId).then(setPreview).catch((e) => setError(String(e)));
  }, [category, source, externalId]);

  async function add(section: Section) {
    setBusy(true);
    setError(null);
    try {
      promptRating(await api.addFromSearch(category, source, externalId, section));
      onAdded();
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  }

  const facts = preview?.extra?.facts ?? [];
  const genres = preview?.extra?.genres ?? [];
  const links = preview?.extra?.links ?? [];
  const sections = [...meta.sections].sort((a, b) => Number(b.key === "todo") - Number(a.key === "todo"));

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
            <div className="details-kicker">{meta.label} · Not in your library · via {meta.provider}</div>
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
              {sections.map((s, i) => (
                <button key={s.key} className={`btn${i === 0 ? " primary" : ""}`} disabled={busy} onClick={() => add(s.key)}>
                  + {s.label}
                </button>
              ))}
            </div>
            {preview.releaseDate && <div className="muted small">Release date {fmtDate(preview.releaseDate)}</div>}
          </div>
        </div>
      )}
    </div>
  );
}
