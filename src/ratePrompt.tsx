import { createContext, ReactNode, useCallback, useContext, useEffect, useState } from "react";
import { api, Item } from "./api";
import StarRating from "./components/StarRating";

const PromptContext = createContext<(item: Item) => void>(() => {});

/** Asks for a rating of one unrated entry that was just finished. No-op when the setting is off. */
export const usePromptRating = () => useContext(PromptContext);

export function RatePromptProvider({ enabled, onRated, children }: { enabled: boolean; onRated: () => void; children: ReactNode }) {
  const [item, setItem] = useState<Item | null>(null);
  const [error, setError] = useState<string | null>(null);

  const prompt = useCallback((it: Item) => {
    if (enabled && it.section === "done" && it.rating === 0) {
      setError(null);
      setItem(it);
    }
  }, [enabled]);

  useEffect(() => {
    if (!item) return;
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") setItem(null); };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [item]);

  async function rate(n: number) {
    if (!item || n <= 0) return;
    try {
      await api.setRating(item.category, item.id, n);
      setItem(null);
      onRated();
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <PromptContext.Provider value={prompt}>
      {children}
      {item && (
        <div className="rate-backdrop" onMouseDown={() => setItem(null)}>
          <div className="rate-dialog" onMouseDown={(e) => e.stopPropagation()}>
            <button className="rate-close" title="Skip" onClick={() => setItem(null)}>✕</button>
            <div className="rate-title">Did you like <strong>{item.title}</strong>?</div>
            <StarRating value={0} onChange={rate} bare />
            {error && <div className="muted small">{error}</div>}
          </div>
        </div>
      )}
    </PromptContext.Provider>
  );
}
