/**
 * One row of a journal's settings (pods-and-journals): a label, a short
 * value, and the row's actions as small buttons at its end; what opens
 * from it (a form, a code, a problem) goes under it, indented to where the
 * values start. Every row has the same shape, so they line up and read top
 * to bottom. An action is a button everywhere in settings (2026-11-20: as
 * muted links, wrapped under their row on a phone, they read as captions);
 * it goes to a line of its own only when the row has no room for it.
 */
import { isPhone } from "./device";
import type { ReactNode } from "react";

/** A row's action: a small button, a little larger for a finger on a phone. */
export const rowAction = `rounded bg-hover whitespace-nowrap text-fg hover:bg-line disabled:opacity-50 ${
  // A finger's size by the device, not the window's width: an iPad and an open iPhone Duo are wide (2026-12-25).
  isPhone ? "px-3 py-2 text-sm" : "px-2 py-0.5 max-sm:px-3 max-sm:py-2 max-sm:text-sm"
}`;

/** A line of such buttons under the rows they act on. */
export const actionLine = "mt-3 flex flex-wrap items-center gap-2 text-xs";

/** Where a row's value starts: its label's width and the gap after it, for what goes under it. */
const under = "pl-[5.75rem] max-sm:pl-0";

export function Row({ label, value, actions, children }: { label: string; value: ReactNode; actions?: ReactNode; children?: ReactNode }) {
  return (
    <div className="mt-2.5 first:mt-0">
      <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
        <span className="w-20 shrink-0 text-muted">{label}</span>
        <span className="min-w-0 flex-1">{value}</span>
        {actions && <span className="flex shrink-0 flex-wrap gap-2 text-xs">{actions}</span>}
      </div>
      {children && <div className={`mt-1 ${under}`}>{children}</div>}
    </div>
  );
}
