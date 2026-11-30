import { useEffect, useState } from "react";
import { api, AppInfo, Category, CATEGORY_META, Settings } from "../api";

const FIELDS: { key: Exclude<keyof Settings, "seriesHoverPreview">; label: string; help: string; secret: boolean }[] = [
  { key: "tmdbKey", label: "TMDB API Key or Read Access Token", help: "themoviedb.org → Settings → API", secret: true },
  { key: "igdbClientId", label: "IGDB (Twitch) Client ID", help: "dev.twitch.tv/console/apps → your app", secret: false },
  { key: "igdbClientSecret", label: "IGDB (Twitch) Client Secret", help: "dev.twitch.tv/console/apps → New Secret", secret: true },
  { key: "hardcoverToken", label: "Hardcover API Token", help: "hardcover.app/account/api", secret: true },
];

const REGIONS: { key: string; label: string }[] = [
  { key: "na", label: "North America" },
  { key: "eu", label: "Europe" },
  { key: "au", label: "Australia" },
  { key: "nz", label: "New Zealand" },
  { key: "jp", label: "Japan" },
  { key: "cn", label: "China" },
  { key: "kr", label: "Korea" },
  { key: "asia", label: "Asia (other)" },
  { key: "br", label: "Brazil" },
  { key: "ww", label: "Worldwide" },
];

const CATEGORIES: Category[] = ["movie", "tv", "book", "game"];

interface Props {
  /** Called after settings are saved so the app can apply them. */
  onSaved: () => void;
}

export default function SettingsPage({ onSaved }: Props) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [reveal, setReveal] = useState<Record<string, boolean>>({});
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [specific, setSpecific] = useState<Category>("movie");

  useEffect(() => {
    api.getSettings().then((s) => {
      setSettings(s);
      if (s.startupCategory !== "last") setSpecific(s.startupCategory as Category);
    }).catch((e) => setError(String(e)));
    api.appInfo().then(setInfo).catch(() => {});
  }, []);

  async function save() {
    if (!settings) return;
    setError(null);
    try {
      await api.saveSettings(settings);
      onSaved();
      setStatus("Saved ✓");
      window.setTimeout(() => setStatus(null), 2500);
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <div className="view settings">
      <header className="view-header"><h1>⚙️ Settings</h1></header>
      {error && <div className="error-banner"><span>{error}</span></div>}
      {!settings ? (
        <p className="muted">Loading…</p>
      ) : (
        <>
        <div className="settings-card">
          <h2>App settings</h2>
          <label className="check-row">
            <input
              type="checkbox"
              checked={settings.seriesHoverPreview}
              onChange={(e) => setSettings({ ...settings, seriesHoverPreview: e.target.checked })}
            />
            <span>Enable series hover preview</span>
          </label>
          <span className="muted small">Hovering the cards peeking out of a series stack slides them into view.</span>
          <div className="setting-field">
            <span className="setting-label">Startup behavior</span>
            <label className="check-row">
              <input
                type="radio"
                name="startup"
                checked={settings.startupCategory === "last"}
                onChange={() => setSettings({ ...settings, startupCategory: "last" })}
              />
              <span>Load last viewed category</span>
            </label>
            <label className="check-row">
              <input
                type="radio"
                name="startup"
                checked={settings.startupCategory !== "last"}
                onChange={() => setSettings({ ...settings, startupCategory: specific })}
              />
              <span>Load specific category:</span>
              <select
                className="inline"
                value={specific}
                onChange={(e) => {
                  const c = e.target.value as Category;
                  setSpecific(c);
                  setSettings({ ...settings, startupCategory: c });
                }}
              >
                {CATEGORIES.map((c) => <option key={c} value={c}>{CATEGORY_META[c].label}</option>)}
              </select>
            </label>
          </div>
          <div className="settings-actions">
            <button className="btn primary" onClick={save}>Save</button>
            {status && <span className="ok">{status}</span>}
          </div>
        </div>

        <div className="settings-card">
          <h2>API credentials</h2>
          <p className="muted small">Stored locally in your MediaSpot database. TVMaze needs no key.</p>
          {FIELDS.map((f) => (
            <label key={f.key} className="setting-field">
              <span className="setting-label">{f.label}</span>
              <div className="setting-input">
                <input
                  type={f.secret && !reveal[f.key] ? "password" : "text"}
                  value={settings[f.key]}
                  onChange={(e) => setSettings({ ...settings, [f.key]: e.target.value })}
                  spellCheck={false}
                  autoComplete="off"
                />
                {f.secret && (
                  <button type="button" className="btn small" onClick={() => setReveal({ ...reveal, [f.key]: !reveal[f.key] })}>
                    {reveal[f.key] ? "Hide" : "Show"}
                  </button>
                )}
              </div>
              <span className="muted small">{f.help}</span>
            </label>
          ))}
          <label className="setting-field">
            <span className="setting-label">Game release region</span>
            <div className="setting-input">
              <select
                value={settings.igdbRegion || "na"}
                onChange={(e) => setSettings({ ...settings, igdbRegion: e.target.value })}
              >
                {REGIONS.map((r) => <option key={r.key} value={r.key}>{r.label}</option>)}
              </select>
            </div>
            <span className="muted small">
              Release dates for games come from this region, then worldwide. Detected from your system language
              on first launch. Refresh a game to apply a change.
            </span>
          </label>
          <div className="settings-actions">
            <button className="btn primary" onClick={save}>Save</button>
            {status && <span className="ok">{status}</span>}
          </div>
        </div>
        </>
      )}

      {info && (
        <div className="settings-card">
          <h2>About</h2>
          <p className="small">MediaSpot v{info.version}</p>
          <p className="small muted">Database: <code>{info.dbPath}</code></p>
          <p className="small muted">
            Data provided by TMDB, TVMaze, Hardcover, and IGDB with no affiliation.
          </p>
        </div>
      )}
    </div>
  );
}
