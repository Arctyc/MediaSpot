import { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api";
import { CURATED, platformLabel } from "../platforms";

function toggle(selected: string[], name: string): string[] {
  return selected.includes(name) ? selected.filter((n) => n !== name) : [...selected, name];
}

/** Toggle chips for the main platforms. */
export function PlatformChips({ selected, onChange }: { selected: string[]; onChange: (next: string[]) => void }) {
  return (
    <div className="chips platform-chips">
      {CURATED.map((p) => (
        <button
          key={p.name}
          className={`chip chip-toggle${selected.includes(p.name) ? " on" : ""}`}
          onClick={() => onChange(toggle(selected, p.name))}
        >
          {p.label}
        </button>
      ))}
    </div>
  );
}

/** Compact platform menu: the main platforms as chips and a search for older ones. */
export default function PlatformPicker({ selected, onChange }: { selected: string[]; onChange: (next: string[]) => void }) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [all, setAll] = useState<string[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const wrap = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => { if (wrap.current && !wrap.current.contains(e.target as Node)) setOpen(false); };
    document.addEventListener("mousedown", onDown);
    return () => document.removeEventListener("mousedown", onDown);
  }, [open]);

  async function loadAll() {
    if (all) return;
    try { setAll(await api.listPlatforms()); setError(null); } catch (e) { setError(String(e)); }
  }

  const curatedNames = useMemo(() => new Set(CURATED.map((p) => p.name)), []);
  const others = selected.filter((n) => !curatedNames.has(n));
  const q = query.trim().toLowerCase();
  const matches = q && all
    ? all.filter((n) => !curatedNames.has(n) && !selected.includes(n) && n.toLowerCase().includes(q)).slice(0, 8)
    : [];

  const names = selected.map(platformLabel);
  const summary = names.length === 0 ? "All platforms" : names.length <= 2 ? names.join(", ") : `${names.slice(0, 2).join(", ")} +${names.length - 2}`;

  return (
    <div className="platform-picker" ref={wrap}>
      <button className="btn small" onClick={() => setOpen((o) => !o)} title="Choose the platforms you play on">
        Platforms: {summary} ▾
      </button>
      {open && (
        <div className="platform-pop">
          <PlatformChips selected={selected} onChange={onChange} />
          {others.length > 0 && (
            <div className="chips platform-chips">
              {others.map((n) => (
                <button key={n} className="chip chip-toggle on" title="Remove" onClick={() => onChange(toggle(selected, n))}>{n} ✕</button>
              ))}
            </div>
          )}
          <input
            className="platform-search"
            placeholder="Search older platforms…"
            value={query}
            onFocus={loadAll}
            onChange={(e) => { setQuery(e.target.value); loadAll(); }}
          />
          {error && <div className="muted small">{error}</div>}
          {q && all && matches.length === 0 && <div className="muted small">No other platforms match.</div>}
          {matches.map((n) => (
            <button key={n} className="platform-match" onClick={() => { onChange([...selected, n]); setQuery(""); }}>+ {n}</button>
          ))}
          <div className="platform-foot muted small">
            <span>PS5 also covers PS4 games, Series X|S covers Xbox One, and Switch 2 covers Switch.</span>
            {selected.length > 0 && <button className="link" onClick={() => onChange([])}>All platforms</button>}
          </div>
        </div>
      )}
    </div>
  );
}
