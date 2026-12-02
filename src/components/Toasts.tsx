import { CATEGORY_META, HistoryEntry } from "../api";

export default function Toasts({
  toasts,
  onOpen,
  onDismiss,
}: {
  toasts: HistoryEntry[];
  onOpen: (e: HistoryEntry) => void;
  onDismiss: (id: number) => void;
}) {
  if (toasts.length === 0) return null;
  return (
    <div className="toasts">
      {toasts.map((t) => (
        <div className="toast" key={t.id} role="status" onClick={() => onOpen(t)}>
          <span className="toast-icon">{CATEGORY_META[t.category].icon}</span>
          <div className="toast-body">
            <div className="toast-title">{t.title}</div>
            <div className="toast-text">{t.summary}</div>
          </div>
          <button
            className="toast-close"
            title="Dismiss"
            onClick={(ev) => { ev.stopPropagation(); onDismiss(t.id); }}
          >✕</button>
        </div>
      ))}
    </div>
  );
}
