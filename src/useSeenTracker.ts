import { RefObject, useEffect, useRef } from "react";

/** Share of an element that must be on screen to count. */
export const SEEN_MIN_RATIO = 0.6;
/** Time it must stay that visible, with the window focused. */
export const SEEN_DWELL_MS = 1500;
const FLUSH_MS = 2000;

interface Options {
  rootRef: RefObject<HTMLElement | null>;
  /** Matches the elements to watch; each carries a `data-seen-key`. */
  selector: string;
  /** Changes when the set of elements changes. */
  signature: string;
  /** Identifies the list being shown. Each key is reported once per generation. */
  generation: number;
  enabled: boolean;
  onSeen: (generation: number, keys: string[]) => void;
}

/** Reports elements that were mostly on screen for a short dwell, without any interaction. */
export function useSeenTracker({ rootRef, selector, signature, generation, enabled, onSeen }: Options) {
  const reported = useRef<{ generation: number; keys: Set<string> }>({ generation: -1, keys: new Set() });
  const onSeenRef = useRef(onSeen);
  onSeenRef.current = onSeen;

  useEffect(() => {
    const root = rootRef.current;
    if (!enabled || !root) return;
    if (reported.current.generation !== generation) reported.current = { generation, keys: new Set() };
    const done = reported.current.keys;

    const timers = new Map<Element, number>();
    const inView = new Set<Element>();
    const pending: string[] = [];
    let flushTimer: number | undefined;

    const flush = () => {
      window.clearTimeout(flushTimer);
      flushTimer = undefined;
      if (pending.length > 0) onSeenRef.current(generation, pending.splice(0));
    };
    const active = () => document.visibilityState === "visible" && document.hasFocus();
    const stop = (el: Element) => {
      window.clearTimeout(timers.get(el));
      timers.delete(el);
    };
    const start = (el: Element) => {
      const key = (el as HTMLElement).dataset.seenKey;
      if (!key || done.has(key) || timers.has(el) || !active()) return;
      timers.set(
        el,
        window.setTimeout(() => {
          timers.delete(el);
          done.add(key);
          pending.push(key);
          if (flushTimer === undefined) flushTimer = window.setTimeout(flush, FLUSH_MS);
        }, SEEN_DWELL_MS),
      );
    };

    const io = new IntersectionObserver(
      (entries) => {
        for (const e of entries) {
          if (e.isIntersecting && e.intersectionRatio >= SEEN_MIN_RATIO) {
            inView.add(e.target);
            start(e.target);
          } else {
            inView.delete(e.target);
            stop(e.target);
          }
        }
      },
      { threshold: [0, SEEN_MIN_RATIO] },
    );
    root.querySelectorAll(selector).forEach((el) => io.observe(el));

    const sync = () => {
      if (active()) {
        inView.forEach(start);
      } else {
        timers.forEach((t) => window.clearTimeout(t));
        timers.clear();
        flush();
      }
    };
    window.addEventListener("focus", sync);
    window.addEventListener("blur", sync);
    document.addEventListener("visibilitychange", sync);

    return () => {
      io.disconnect();
      timers.forEach((t) => window.clearTimeout(t));
      window.removeEventListener("focus", sync);
      window.removeEventListener("blur", sync);
      document.removeEventListener("visibilitychange", sync);
      flush();
    };
  }, [rootRef, selector, signature, generation, enabled]);
}
