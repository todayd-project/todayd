// The head of a week's plan (plan.ts): which week it is, the weeks beside
// it, any other week from a month to pick in, and the way back to today.

import { useEffect, useRef, useState } from "react";
import { ArrowDown, ArrowLeft, ArrowUp, CalendarDays, ChevronLeft, ChevronRight } from "lucide-react";
import type { PlanWeek } from "./api";
import { Calendar } from "./Calendar";
import { isPhone } from "./device";
import { locale, t } from "./i18n";

type Props = {
  plan: PlanWeek;
  /** Opens the plan of the week `date` is in; of this week, without one. */
  onWeek: (date?: string) => void;
  onToday: () => void;
};

export function PlanHeader({ plan, onWeek, onToday }: Props) {
  const [picking, setPicking] = useState(false);
  const picker = useRef<HTMLDivElement>(null);
  // Another week opened: the month goes away.
  useEffect(() => setPicking(false), [plan.week]);
  // A press anywhere else, or Esc, puts the month away.
  useEffect(() => {
    if (!picking) return undefined;
    const away = (e: Event) => {
      if (e instanceof KeyboardEvent ? e.key === "Escape" : !picker.current?.contains(e.target as Node)) setPicking(false);
    };
    window.addEventListener("pointerdown", away, true);
    window.addEventListener("keydown", away, true);
    return () => {
      window.removeEventListener("pointerdown", away, true);
      window.removeEventListener("keydown", away, true);
    };
  }, [picking]);
  const arrow = `grid shrink-0 place-items-center rounded-full text-muted hover:bg-accent/12 hover:text-fg ${isPhone ? "size-9" : "size-7"}`;
  const word = "flex shrink-0 items-center gap-1 rounded-md font-semibold whitespace-nowrap text-accent hover:underline";
  return (
    <header data-plan-header className={`mx-auto w-full max-w-(--page-width) shrink-0 ${isPhone ? "pt-2 pr-4 pb-2 pl-12" : "pt-12 pr-(--page-gutter) pb-1 pl-(--page-gutter)"}`}>
      {/* One line (the developer, 2026-12-27: the head had too many buttons; "I care about this week or next week", and the dates are on
          the days' cards): the week in a word, the weeks beside it, a month to pick any week from, and the way back to today. */}
      <div className={`relative flex items-center gap-1 ${isPhone ? "h-9" : ""}`} ref={picker}>
        <h1 data-plan-week className={`shrink-0 font-bold whitespace-nowrap text-fg ${isPhone ? "pr-1 text-xl" : "pr-2 text-3xl"}`} title={plan.title}>
          {weekWord(plan)}
        </h1>
        <button className={arrow} title={t("The week before")} aria-label={t("The week before")} onClick={() => onWeek(plan.before)}>
          <ChevronLeft size={isPhone ? 20 : 16} />
        </button>
        <button className={arrow} title={t("The week after")} aria-label={t("The week after")} onClick={() => onWeek(plan.after)}>
          <ChevronRight size={isPhone ? 20 : 16} />
        </button>
        {/* Any week, from a month: the arrows are slow to one far off (the developer, 2026-12-27). The day list's own icon for going to a date. */}
        <button data-plan-pick className={`${arrow} ${picking ? "bg-accent/12 text-accent" : ""}`} title={t("Pick a week")} aria-label={t("Pick a week")} aria-expanded={picking} onClick={() => setPicking((p) => !p)}>
          <CalendarDays size={isPhone ? 19 : 15} />
        </button>
        <span className="flex-1" />
        <button className={word} onClick={onToday}>
          <ArrowLeft size={14} /> {t("Today")}
        </button>
        {picking && (
          <div data-plan-picker className="absolute top-full left-0 z-30 mt-1 w-64 rounded-xl border border-line bg-panel p-3 shadow-lg">
            <Calendar value={plan.week} today={plan.today} onPick={(day) => onWeek(day)} />
            {plan.week !== plan.this_week && (
              <button data-plan-this-week className={`mt-2 ${word}`} onClick={() => onWeek()}>
                {t("This week")}
              </button>
            )}
          </div>
        )}
      </div>
    </header>
  );
}

/**
 * The way to today's card, over the foot of the plan's page: there only while some of the card is out of
 * sight, so the page can open at its top, where the week's own list is, late in a week too.
 */
export function PlanJump({ plan, away, onJump }: { plan: PlanWeek; away: "up" | "down" | null | undefined; onJump: () => void }) {
  if (plan.week !== plan.this_week || !away) return null;
  return (
    <button
      data-plan-jump
      className="absolute bottom-20 left-1/2 z-10 flex -translate-x-1/2 items-center gap-1 rounded-full border border-line bg-panel px-3.5 py-1.5 font-semibold whitespace-nowrap text-accent shadow-md hover:bg-accent/12"
      onClick={onJump}
    >
      {away === "up" ? <ArrowUp size={14} /> : <ArrowDown size={14} />} {new Date(`${plan.today}T12:00:00`).toLocaleDateString(locale(), { weekday: "long" })}
    </button>
  );
}

/** A week in a word: this one and the ones beside it by name, another by its first day. */
export function weekWord(plan: PlanWeek): string {
  const days = Math.round((Date.parse(`${plan.week}T12:00:00Z`) - Date.parse(`${plan.this_week}T12:00:00Z`)) / 86400000);
  if (days === 0) return t("This week");
  if (days === 7) return t("Next week");
  if (days === -7) return t("Last week");
  return t("Week of {date}", { date: new Date(`${plan.week}T12:00:00`).toLocaleDateString(locale(), { month: "short", day: "numeric" }) });
}
