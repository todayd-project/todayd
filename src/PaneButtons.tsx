// The round buttons in a page's bottom-left corner (the developer,
// 2026-11-08 on a day; 2026-11-09 on a note's page and a reminder list):
// one for each of the other places, never the one I'm on. A day has Notes
// and Reminders, opening the left pane on that tab; a note's page has
// Today and Reminders; a reminder list, Today and Notes ("ok if the
// header's Today duplicates one of them"). Beside them, the workflows'
// sign, filled in the accent, opens the workflows' view.

import type { ReactNode } from "react";
import { BellDot, FileText, NotebookPen, Workflow } from "lucide-react";
import { isPhone } from "./device";
import { t } from "./i18n";

/** Unfinished workflows, as the corner shows them. */
export type WorkflowsSign = { count: number; needsYou: boolean; label: string; open: () => void };

/** Where the corner is, and what its buttons do. */
export type Corner = {
  /** The page it is on: its own button is left out. */
  here: "day" | "note" | "reminders";
  /** Opens the left pane on Notes or Reminders. */
  openPane: (tab: "notes" | "reminders") => void;
  /** Opens today's log. */
  openToday: () => void;
  workflows?: WorkflowsSign | null;
};

export function PaneButtons({ corner }: { corner: Corner }) {
  const { here, openPane, openToday, workflows } = corner;
  const button = (label: string, icon: ReactNode, run: () => void) => (
    <button
      title={label}
      aria-label={label}
      // On hover the accent fills it, the icon in the page's colour (the developer, 2026-11-09).
      className={`flex items-center justify-center rounded-full border border-accent/30 bg-float/70 text-fg backdrop-blur-md shadow-lg shadow-black/40 transition-colors hover:border-accent hover:bg-accent hover:text-bg ${
        isPhone ? "size-12" : "size-10"
      }`}
      onMouseDown={(e) => e.preventDefault()}
      onClick={run}
    >
      {icon}
    </button>
  );
  const size = isPhone ? 22 : 18;
  return (
    <div className={`absolute z-10 flex gap-2 ${isPhone ? "left-4 bottom-5" : "left-6 bottom-7"}`}>
      {/* In the pane's tab order: Days (today), Notes, Reminders. */}
      {here !== "day" && button(t("Today"), <NotebookPen size={size} />, openToday)}
      {here !== "note" && button(t("Notes"), <FileText size={size} />, () => openPane("notes"))}
      {here !== "reminders" && button(t("Reminders"), <BellDot size={size} />, () => openPane("reminders"))}
      {/* Unfinished workflows: filled in the accent, so it stands out from the two beside it; a count when more than one. */}
      {workflows && (
        <button
          title={workflows.label}
          aria-label={workflows.label}
          data-workflows-indicator
          className={`relative flex items-center justify-center rounded-full bg-accent text-bg shadow-lg shadow-black/40 hover:brightness-110 ${isPhone ? "size-12" : "size-10"} ${workflows.needsYou ? "ring-2 ring-accent/50 ring-offset-2 ring-offset-bg" : ""}`}
          onMouseDown={(e) => e.preventDefault()}
          onClick={workflows.open}
        >
          <Workflow size={size} />
          {workflows.count > 1 && (
            <span className="absolute -top-1 -right-1 flex size-4.5 items-center justify-center rounded-full border border-bg bg-fg text-[0.625rem] font-semibold text-bg">{workflows.count}</span>
          )}
        </button>
      )}
    </div>
  );
}
