import { RefObject, useLayoutEffect, useRef } from "react";

/**
 * Gives each tab of a page its own scroll position within the page's scroll container.
 * Call the returned function with the tab being left, before switching.
 */
export function useTabScroll(rootRef: RefObject<HTMLElement | null>, tab: string): (leaving: string) => void {
  const saved = useRef(new Map<string, number>());
  const scroller = () => rootRef.current?.closest<HTMLElement>(".slot") ?? null;

  useLayoutEffect(() => {
    const el = scroller();
    if (el) el.scrollTop = saved.current.get(tab) ?? 0;
  }, [tab]);

  return (leaving) => {
    const el = scroller();
    if (el) saved.current.set(leaving, el.scrollTop);
  };
}
