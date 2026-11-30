import { useEffect, useState } from "react";
import { api, IgnoredGame } from "../api";
import Art from "./Art";

/** Ignored games with a search box, so they can be brought back. */
export default function IgnoredDialog({ onClose, onUnignored }: { onClose: () => void; onUnignored: (g: IgnoredGame) => void }) {
  const [games, setGames] = useState<IgnoredGame[] | null>(null);
  const [query, setQuery] = useState("");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.listIgnoredGames().then(setGames).catch((e) => setError(String(e)));
  }, []);

  async function restore(g: IgnoredGame) {
    try {
      await api.unignoreGame(g.source, g.externalId);
      setGames((prev) => prev?.filter((x) => !(x.source === g.source && x.externalId === g.externalId)) ?? null);
      onUnignored(g);
    } catch (e) {
      setError(String(e));
    }
  }

  const q = query.trim().toLowerCase();
  const shown = (games ?? []).filter((g) => !q || g.title.toLowerCase().includes(q));

  return (
    <div className="modal-backdrop" onMouseDown={onClose}>
      <div className="modal ignored-modal" onMouseDown={(e) => e.stopPropagation()}>
        <h2>Ignored games</h2>
        <input autoFocus placeholder="Search ignored games…" value={query} onChange={(e) => setQuery(e.target.value)} />
        {error && <div className="error-banner"><span>{error}</span></div>}
        <div className="ignored-list">
          {games === null && !error && <p className="muted">Loading…</p>}
          {games !== null && games.length === 0 && <p className="muted">No ignored games.</p>}
          {games !== null && games.length > 0 && shown.length === 0 && <p className="muted">No matches.</p>}
          {shown.map((g) => (
            <div className="result-row" key={`${g.source}:${g.externalId}`}>
              <div className="result-thumb"><Art src={g.imageUrl} title={g.title} /></div>
              <div className="result-info">
                <div className="result-title">{g.title} {g.year && <span className="muted">({g.year})</span>}</div>
              </div>
              <button className="btn small" onClick={() => restore(g)}>Unignore</button>
            </div>
          ))}
        </div>
        <div className="modal-actions"><button className="btn" onClick={onClose}>Close</button></div>
      </div>
    </div>
  );
}
