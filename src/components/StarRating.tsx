import { useState } from "react";

export default function StarRating({ value, onChange, bare = false }: { value: number; onChange: (v: number) => void; bare?: boolean }) {
  const [hover, setHover] = useState(0);
  const shown = hover || value;
  return (
    <div className="stars" onMouseLeave={() => setHover(0)}>
      {Array.from({ length: 10 }, (_, i) => i + 1).map((n) => (
        <button
          key={n}
          className={`star ${n <= shown ? "filled" : ""} ${hover ? "previewing" : ""}`}
          onMouseEnter={() => setHover(n)}
          onClick={() => onChange(n)}
          title={`${n} / 10`}
          aria-label={`Rate ${n} out of 10`}
        >
          {n <= shown ? "★" : "☆"}
        </button>
      ))}
      {!bare && <span className="rating-label">{value ? `${value}/10` : "Not rated"}</span>}
      {!bare && value > 0 && (
        <button className="link small" onClick={() => onChange(0)}>Clear</button>
      )}
    </div>
  );
}
