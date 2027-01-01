// A month to pick a day from, in the app's colours: the desktop's reminder
// menu has it in place of the webview's date field, whose calendar is
// WebKitGTK's own, cramped and in GTK's blue, and can't be styled from the
// page (the developer, 2026-11-21: "the date picker is ugly"). A phone keeps
// its system dialog, themed from the Android side (`areas/android.md`).
//
// Dates are `YYYY-MM-DD` strings, as a date field's value is; the arithmetic
// is on local dates at noon, so a change of clocks never moves a day.

import { useState } from "react";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { saysYear } from "./daytitle";
import { currentLanguage, locale, t } from "./i18n";

const WEEKDAYS = ["S", "M", "T", "W", "T", "F", "S"];
/** The letter over each column, Sunday first: in Korean the weekday's own (일, 월…), read from the locale (2023-01-01 was a Sunday). */
const weekdays = () => (currentLanguage() === "ko" ? WEEKDAYS.map((_, i) => new Date(2023, 0, 1 + i, 12).toLocaleDateString(locale(), { weekday: "narrow" })) : WEEKDAYS);

const pad = (n: number) => String(n).padStart(2, "0");
/** A date as `YYYY-MM-DD`. */
export const isoDay = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
/** `YYYY-MM-DD` as a local date at noon; `null` if it isn't one. */
export function parseDay(day: string): Date | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(day);
  return m ? new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]), 12) : null;
}

/** A day in the app's words, "Sun 22 Nov", with its year where the date alone could be another year's (`saysYear`). */
export function dayWords(day: string, now = new Date()): string {
  const d = parseDay(day);
  if (!d) return t("Pick a day");
  // Korean has its own order, "11월 22일 (일)", the year first.
  if (currentLanguage() === "ko") return d.toLocaleDateString(locale(), { ...(saysYear(d, now) ? { year: "numeric" } : {}), month: "short", day: "numeric", weekday: "short" });
  const words = `${d.toLocaleDateString("en-GB", { weekday: "short" })} ${d.getDate()} ${d.toLocaleDateString("en-GB", { month: "short" })}`;
  return saysYear(d, now) ? `${words} ${d.getFullYear()}` : words;
}

/** The weeks of `month`'s grid, Sunday first: each day, or `null` for a blank before the 1st or after the last. */
export function monthGrid(year: number, month: number): (string | null)[][] {
  const first = new Date(year, month, 1, 12).getDay();
  const days = new Date(year, month + 1, 0, 12).getDate();
  const cells: (string | null)[] = [...Array(first).fill(null)];
  for (let d = 1; d <= days; d++) cells.push(`${year}-${pad(month + 1)}-${pad(d)}`);
  while (cells.length % 7) cells.push(null);
  const weeks = [];
  for (let i = 0; i < cells.length; i += 7) weeks.push(cells.slice(i, i + 7));
  return weeks;
}

export function Calendar({ value, onPick, today = isoDay(new Date()) }: { value: string; onPick: (day: string) => void; today?: string }) {
  const start = parseDay(value) ?? parseDay(today)!;
  const [shown, setShown] = useState({ year: start.getFullYear(), month: start.getMonth() });
  const move = (by: number) => {
    const d = new Date(shown.year, shown.month + by, 1, 12);
    setShown({ year: d.getFullYear(), month: d.getMonth() });
  };
  const title = new Date(shown.year, shown.month, 1, 12).toLocaleDateString(locale("en-GB"), { month: "long", year: "numeric" });
  const arrow = "grid size-7 place-items-center rounded text-muted hover:bg-hover hover:text-fg";
  return (
    <div className="select-none" role="group" aria-label={t("Pick a day")}>
      <div className="mb-1 flex items-center">
        <button className={arrow} title={t("The month before")} aria-label={t("The month before")} onClick={() => move(-1)}>
          <ChevronLeft size={15} />
        </button>
        <span className="flex-1 text-center text-sm font-semibold text-fg">{title}</span>
        <button className={arrow} title={t("The month after")} aria-label={t("The month after")} onClick={() => move(1)}>
          <ChevronRight size={15} />
        </button>
      </div>
      <div className="grid grid-cols-7 text-center text-xs text-muted">
        {weekdays().map((w, i) => (
          <span key={i} className="py-1">
            {w}
          </span>
        ))}
      </div>
      {monthGrid(shown.year, shown.month).map((week, i) => (
        <div key={i} className="grid grid-cols-7 place-items-center">
          {week.map((day, j) =>
            day ? (
              <button
                key={j}
                aria-label={dayWords(day)}
                aria-pressed={day === value}
                className={`grid size-8 place-items-center rounded-full text-sm tabular-nums ${
                  day === value ? "bg-accent font-semibold text-bg" : day === today ? "font-semibold text-accent hover:bg-hover" : "text-fg hover:bg-hover"
                }`}
                onClick={() => onPick(day)}
              >
                {Number(day.slice(8))}
              </button>
            ) : (
              <span key={j} className="size-8" />
            ),
          )}
        </div>
      ))}
    </div>
  );
}
