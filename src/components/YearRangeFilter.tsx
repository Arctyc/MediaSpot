import { useEffect, useRef, useState } from "react";
import type { YearRange } from "../api";

const MIN_YEAR = 1950;
const MAX_YEAR = 2100;

/** A blank box means no limit. Anything else must be a year. */
function parse(text: string): number | null | "invalid" {
  const t = text.trim();
  if (t === "") return null;
  const n = Number(t);
  return /^\d{4}$/.test(t) && n >= MIN_YEAR && n <= MAX_YEAR ? n : "invalid";
}

/** Earliest and latest release year. Changes apply shortly after typing stops. */
export default function YearRangeFilter({ value, onChange }: { value: YearRange; onChange: (r: YearRange) => void }) {
  const [min, setMin] = useState(value.min?.toString() ?? "");
  const [max, setMax] = useState(value.max?.toString() ?? "");
  const timer = useRef<number | null>(null);
  const applied = useRef(value);

  const apply = (a: string, b: string) => {
    timer.current = null;
    const lo = parse(a);
    const hi = parse(b);
    if (lo === "invalid" || hi === "invalid") return;
    const next = lo != null && hi != null && lo > hi ? { min: hi, max: lo } : { min: lo, max: hi };
    if (next.min === applied.current.min && next.max === applied.current.max) return;
    applied.current = next;
    setMin(next.min?.toString() ?? "");
    setMax(next.max?.toString() ?? "");
    onChange(next);
  };

  const edit = (a: string, b: string) => {
    if (timer.current != null) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => apply(a, b), 900);
  };

  useEffect(() => () => { if (timer.current != null) window.clearTimeout(timer.current); }, []);

  const bad = (s: string) => parse(s) === "invalid";

  return (
    <div className="year-range" title="Only recommend games released in these years. Leave a box empty for no limit.">
      <span className="muted small">Released</span>
      <input
        className={bad(min) ? "invalid" : ""}
        inputMode="numeric"
        placeholder="Any"
        value={min}
        onChange={(e) => { setMin(e.target.value); edit(e.target.value, max); }}
        onBlur={() => apply(min, max)}
        onKeyDown={(e) => { if (e.key === "Enter") apply(min, max); }}
      />
      <span className="muted small">to</span>
      <input
        className={bad(max) ? "invalid" : ""}
        inputMode="numeric"
        placeholder="Any"
        value={max}
        onChange={(e) => { setMax(e.target.value); edit(min, e.target.value); }}
        onBlur={() => apply(min, max)}
        onKeyDown={(e) => { if (e.key === "Enter") apply(min, max); }}
      />
    </div>
  );
}
