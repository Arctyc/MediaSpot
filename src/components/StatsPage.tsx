import { useCallback, useEffect, useRef, useState } from "react";
import { useTabScroll } from "../useTabScroll";
import { api, CATEGORY_META, CategoryStats, LibraryStats, StatChart } from "../api";

type Tab = CategoryStats["category"];

function tabLabel(t: Tab): string {
  return t === "all" ? "Overview" : CATEGORY_META[t].label;
}

function BarChart({ chart }: { chart: StatChart }) {
  const max = Math.max(...chart.bars.map((b) => b.value), 1);
  if (chart.bars.every((b) => b.value === 0)) return null;
  return (
    <section className="stats-card">
      <h3>{chart.title}</h3>
      {chart.columns ? (
        <div className="stats-columns">
          {chart.bars.map((b) => (
            <div className="stats-column" key={b.label} title={`${b.label}: ${b.value}`}>
              <span className="stats-column-value">{b.value > 0 ? b.value : ""}</span>
              <div className="stats-column-bar" style={{ height: `${(b.value / max) * 100}%` }} />
              <span className="stats-column-label">{b.label}</span>
            </div>
          ))}
        </div>
      ) : (
        <div className="stats-bars">
          {chart.bars.map((b) => (
            <div className="stats-bar-row" key={b.label}>
              <span className="stats-bar-label" title={b.label}>{b.label}</span>
              <div className="stats-bar-track"><div className="stats-bar-fill" style={{ width: `${(b.value / max) * 100}%` }} /></div>
              <span className="stats-bar-value">{b.value}</span>
            </div>
          ))}
        </div>
      )}
    </section>
  );
}

/** Library statistics for everything and for each category. */
export default function StatsPage({ reloadKey }: { reloadKey: number }) {
  const [stats, setStats] = useState<LibraryStats | null>(null);
  const [tab, setTab] = useState<Tab>("all");
  const [error, setError] = useState<string | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const rememberScroll = useTabScroll(rootRef, tab);

  const load = useCallback(() => {
    api.getStats().then(setStats).catch((e) => setError(String(e)));
  }, []);
  useEffect(() => { load(); }, [load, reloadKey]);

  const current = stats?.categories.find((c) => c.category === tab);

  return (
    <div className="view" ref={rootRef}>
      <div className="view-header">
        <h1>Stats</h1>
        <div className="subtabs">
          {stats?.categories.map((c) => (
            <button key={c.category} className={`subtab ${tab === c.category ? "active" : ""}`} onClick={() => { rememberScroll(tab); setTab(c.category); }}>
              {tabLabel(c.category)}
            </button>
          ))}
        </div>
      </div>
      {error && (
        <div className="error-banner">
          <span>{error}</span>
          <button onClick={() => setError(null)}>✕</button>
        </div>
      )}
      {!stats && !error && <p className="muted">Crunching numbers…</p>}
      {current && current.total === 0 && current.category !== "all" && (
        <p className="empty">Nothing in {tabLabel(current.category).toLowerCase()} yet.</p>
      )}
      {current && (current.total > 0 || current.category === "all") && (
        <>
          <div className="stats-groups">
            {current.groups.map((g) => (
              <section className="stats-card" key={g.title}>
                <h3>{g.title}</h3>
                <dl className="stats-list">
                  {g.stats.map((s) => (
                    <div className="stats-row" key={s.label}>
                      <dt>{s.label}</dt>
                      <dd>
                        <span className="stats-value">{s.value}</span>
                        {s.detail && <span className="muted small stats-detail">{s.detail}</span>}
                      </dd>
                    </div>
                  ))}
                </dl>
              </section>
            ))}
          </div>
          <div className="stats-groups">
            {current.charts.map((c) => <BarChart chart={c} key={c.title} />)}
          </div>
        </>
      )}
    </div>
  );
}
