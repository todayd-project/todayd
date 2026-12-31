// The desktop's pop-up for a reminder that just came due (notifications
// epic, NOT-4): small, at the window's top right, shown only while the app
// is in use. Ignored, it goes by itself; clicked, the page opens its list.
// The phone has the system's notifications instead (notifications.rs).

import { useEffect, useRef } from "react";
import { BellDot, CalendarClock, X } from "lucide-react";
import type { JustDue } from "./api";
import { LAYER } from "./layers";
import { t } from "./i18n";

/** How long an ignored pop-up stays; the pointer on it holds it. */
export const POPUP_MS = 20_000;
/** At most this many at once, the newest kept. */
const MOST = 3;

/** One reminder of one journal: shown once per journal, time and words. */
export const popupKey = (journal: string, r: JustDue) => `${journal}\n${r.list}\n${r.when}\n${r.text}`;

/**
 * Of the reminders `found` just due in `journal`, those not shown yet,
 * marked shown in `shown`.
 */
export function takeNew(journal: string, found: JustDue[], shown: Set<string>): JustDue[] {
  const fresh = found.filter((r) => !shown.has(popupKey(journal, r)));
  for (const r of fresh) shown.add(popupKey(journal, r));
  return fresh;
}

/** The pop-ups showing, with a new batch added (at most `MOST`). */
export const withNew = (showing: JustDue[], fresh: JustDue[]) => [...showing, ...fresh].slice(-MOST);

export function ReminderPopups(props: { popups: JustDue[]; onOpen: (r: JustDue) => void; onDismiss: (r: JustDue) => void }) {
  if (props.popups.length === 0) return null;
  return (
    <div className={`fixed top-3 right-3 ${LAYER.top} flex w-72 flex-col gap-2`} role="status" aria-live="polite">
      {props.popups.map((r) => (
        <Popup key={`${r.list}\n${r.when}\n${r.text}`} reminder={r} onOpen={() => props.onOpen(r)} onDismiss={() => props.onDismiss(r)} />
      ))}
    </div>
  );
}

function Popup({ reminder, onOpen, onDismiss }: { reminder: JustDue; onOpen: () => void; onDismiss: () => void }) {
  const timer = useRef<number | undefined>(undefined);
  const dismiss = useRef(onDismiss);
  dismiss.current = onDismiss;
  const start = () => {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => dismiss.current(), POPUP_MS);
  };
  useEffect(() => {
    start();
    return () => window.clearTimeout(timer.current);
  }, []);
  return (
    <div
      className="flex items-start gap-2 rounded-lg border border-line border-l-2 border-l-accent bg-panel py-2 pr-1 pl-3 text-sm shadow-lg"
      onMouseEnter={() => window.clearTimeout(timer.current)}
      onMouseLeave={start}
    >
      <button className="flex min-w-0 flex-1 items-start gap-2 text-left" title={reminder.target ? t("Open the answer") : t("Open {name}", { name: reminder.list })} onClick={onOpen}>
        {/* A job's answer (JOB-5) has the job's icon; a reminder, the bell. */}
        {reminder.target ? <CalendarClock size={14} className="mt-0.5 shrink-0 text-accent" /> : <BellDot size={14} className="mt-0.5 shrink-0 text-accent" />}
        <span className="min-w-0">
          <span className="block break-words text-fg">{reminder.text}</span>
          <span className="block text-xs text-muted">{reminder.label}</span>
        </span>
      </button>
      <button title={t("Dismiss")} aria-label={t("Dismiss")} className="shrink-0 rounded p-1 text-muted hover:bg-hover hover:text-fg" onClick={onDismiss}>
        <X size={14} />
      </button>
    </div>
  );
}
