import { useEffect, useMemo, useRef, useState, type FormEvent, type ReactNode } from "react";
import { ChevronLeft, ChevronRight, X } from "lucide-react";
import { api, type Day, type Settings } from "./api";
import { isPhone } from "./device";
import { currentLanguage, locale, msg, t } from "./i18n";

/** What the picker shows: a year's months, or one month's days (`month` 1 to 12). */
export type PickerView = { year: number; month: number | null };

/** The journal's first day of the week (`week_start` in its settings). */
export type WeekStart = Settings["week_start"];
/** Sunday first, as JavaScript counts days. */
const WEEKDAY_NAMES: WeekStart[] = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];

/** How many days after Sunday the week starts: 0 for Sunday, 1 for Monday. */
export const weekOffset = (weekStart: WeekStart) => WEEKDAY_NAMES.indexOf(weekStart);

type Props = {
  days: Day[];
  today: string;
  /** The calendar's first column. */
  weekStart: WeekStart;
  activeDate: string | null;
  start: PickerView;
  /** Put the focus in the box for a typed date (opened on a computer). */
  typing: boolean;
  onPick: (date: string) => void;
  onClose: () => void;
};

const MONTHS = [msg("Jan"), msg("Feb"), msg("Mar"), msg("Apr"), msg("May"), msg("Jun"), msg("Jul"), msg("Aug"), msg("Sep"), msg("Oct"), msg("Nov"), msg("Dec")];
const MONTH_NAMES = [msg("January"), msg("February"), msg("March"), msg("April"), msg("May"), msg("June"), msg("July"), msg("August"), msg("September"), msg("October"), msg("November"), msg("December")];
/** From Sunday, as JavaScript counts days; the calendar starts at the journal's week start. */
const WEEKDAYS = ["S", "M", "T", "W", "T", "F", "S"];
/** A weekday's letter, `day` from Sunday: the table's in English, the language's own narrow name in another (two days share a letter, so they are no keys). */
const weekdayLetter = (day: number) => (currentLanguage() === "en" ? WEEKDAYS[day] : new Date(Date.UTC(2023, 0, 1 + day)).toLocaleDateString(locale(), { timeZone: "UTC", weekday: "narrow" }));

const pad = (n: number) => String(n).padStart(2, "0");
const ymd = (year: number, month: number, day: number) => `${year}-${pad(month)}-${pad(day)}`;
const yearOf = (date: string) => Number(date.slice(0, 4));
const monthOf = (date: string) => Number(date.slice(5, 7));

/**
 * Go to a date, in the day list's place: a year's twelve months, then a
 * month's days as a calendar (weeks from the journal's week start, like the list's lines).
 * Days with a log stand out; days of only the template's sections are
 * muted; days without a file can't be picked. Esc (a phone's back button)
 * goes from the month to the year, then back to the list.
 */
export function DatePicker({ days, today, weekStart, activeDate, start, typing, onPick, onClose }: Props) {
  const [view, setView] = useState(start);
  const [text, setText] = useState("");
  const [note, setNote] = useState("");
  const box = useRef<HTMLInputElement>(null);

  const byDate = useMemo(() => new Map(days.map((day) => [day.date, day])), [days]);
  const firstYear = useMemo(() => Math.min(yearOf(today), ...days.map((day) => yearOf(day.date))), [days, today]);
  const lastYear = yearOf(today);
  const lastMonth = monthOf(today);

  useEffect(() => setView(start), [start]);
  useEffect(() => {
    if (typing) box.current?.focus();
  }, [typing, start]);

  // Esc goes up a level. Taken before the app's own Esc (closing the
  // list), which skips a key already handled; the note's own Esc (closing
  // its find box) is left to it.
  const viewRef = useRef(view);
  viewRef.current = view;
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      if (e.target instanceof Element && e.target.closest(".cm-editor")) return;
      e.preventDefault();
      const { year, month } = viewRef.current;
      if (month !== null) {
        setNote("");
        setView({ year, month: null });
      } else onClose();
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [onClose]);

  const canOpen = (date: string) => date === today || byDate.has(date);

  /** Goes where a typed date points: its day, or the month or year it names. */
  async function go(e: FormEvent) {
    e.preventDefault();
    setNote("");
    const range = text.trim() ? await api.readDate(text).catch(() => null) : null;
    if (!range) {
      setNote(t("Not a date I know. Try “mar 14”, “last friday” or “2025-03”."));
      return;
    }
    const { from, to } = range;
    if (from === to) {
      if (canOpen(from)) {
        onPick(from);
        return;
      }
      setNote(t("No day kept for {date}.", { date: new Date(`${from}T00:00:00Z`).toLocaleDateString(locale(), { timeZone: "UTC", weekday: "short", month: "short", day: "numeric", year: "numeric" }) }));
    }
    // A whole year shows its months; a month, a week or a day, the month it starts in.
    const wholeYear = from.endsWith("-01-01") && to === `${from.slice(0, 4)}-12-31`;
    setView({ year: yearOf(from), month: wholeYear ? null : monthOf(from) });
  }

  const { year, month } = view;
  const step = (by: number) => {
    setNote("");
    if (month === null) setView({ year: year + by, month: null });
    else {
      const index = year * 12 + (month - 1) + by;
      setView({ year: Math.floor(index / 12), month: (index % 12) + 1 });
    }
  };
  const canGoBack = month === null ? year > firstYear : year > firstYear || month > 1;
  const canGoOn = month === null ? year < lastYear : year < lastYear || month < lastMonth;

  return (
    <div className="flex min-h-0 flex-1 flex-col p-1.5">
      {!isPhone && (
        <form onSubmit={(e) => void go(e)} className="px-1 pt-1 pb-2">
          <input
            ref={box}
            value={text}
            onChange={(e) => setText(e.target.value)}
            placeholder={t("Go to: mar 14, last friday…")}
            spellCheck={false}
            className="w-full rounded border border-line bg-bg px-2 py-1 text-fg outline-none placeholder:text-muted focus:border-accent"
          />
        </form>
      )}
      <div className="flex items-center gap-1 px-1 pb-2">
        <NavButton label={month === null ? t("Previous year") : t("Previous month")} disabled={!canGoBack} onClick={() => step(-1)}>
          <ChevronLeft size={isPhone ? 22 : 16} />
        </NavButton>
        {/* The month's title leads back to its year. */}
        <button
          className="flex-1 rounded py-1 font-semibold text-accent hover:bg-hover disabled:hover:bg-transparent"
          disabled={month === null}
          onClick={() => setView({ year, month: null })}
        >
          {month === null ? year : t("{month} {year}", { month: t(MONTH_NAMES[month - 1]), year })}
        </button>
        <NavButton label={month === null ? t("Next year") : t("Next month")} disabled={!canGoOn} onClick={() => step(1)}>
          <ChevronRight size={isPhone ? 22 : 16} />
        </NavButton>
        <NavButton label={t("Back to the list (Esc)")} onClick={onClose}>
          <X size={isPhone ? 20 : 14} />
        </NavButton>
      </div>
      {month === null ? (
        <div className="grid grid-cols-3 gap-1">
          {MONTHS.map((name, i) => {
            const m = i + 1;
            if (year === lastYear && m > lastMonth) return <span key={name} />;
            const prefix = `${year}-${pad(m)}-`;
            const inMonth = days.filter((day) => day.date.startsWith(prefix));
            const logged = inMonth.some((day) => day.has_log);
            const here = year === lastYear && m === lastMonth;
            return (
              <button
                key={name}
                data-month-cell
                className={`rounded py-3 hover:bg-hover ${logged ? "font-medium text-fg" : inMonth.length ? "text-muted" : "text-muted opacity-40"} ${
                  here ? "ring-1 ring-accent" : ""
                }`}
                onClick={() => setView({ year, month: m })}
              >
                {t(name)}
              </button>
            );
          })}
        </div>
      ) : (
        <Month year={year} month={month} today={today} offset={weekOffset(weekStart)} activeDate={activeDate} byDate={byDate} canOpen={canOpen} onPick={onPick} />
      )}
      {note && <p className="px-2 pt-3 text-xs text-muted">{note}</p>}
    </div>
  );
}

function Month(props: {
  year: number;
  month: number;
  today: string;
  /** How many days after Sunday the week starts. */
  offset: number;
  activeDate: string | null;
  byDate: Map<string, Day>;
  canOpen: (date: string) => boolean;
  onPick: (date: string) => void;
}) {
  const { year, month, today, offset } = props;
  // The blank cells before the 1st: its place in a week that starts `offset` days after Sunday.
  const first = (new Date(Date.UTC(year, month - 1, 1)).getUTCDay() - offset + 7) % 7;
  const length = new Date(Date.UTC(year, month, 0)).getUTCDate();
  return (
    <div className="grid grid-cols-7 gap-0.5 text-center">
      {WEEKDAYS.map((_, i) => (
        <span key={i} data-weekday className="pb-1 text-xs text-muted">
          {weekdayLetter((i + offset) % 7)}
        </span>
      ))}
      {Array.from({ length: first }, (_, i) => (
        <span key={`blank ${i}`} />
      ))}
      {Array.from({ length }, (_, i) => {
        const date = ymd(year, month, i + 1);
        if (date > today) return <span key={date} />;
        const day = props.byDate.get(date);
        const logged = day?.has_log ?? false;
        return (
          <button
            key={date}
            data-day={date}
            title={day?.summary || day?.subtitle || undefined}
            disabled={!props.canOpen(date)}
            className={`relative rounded tabular-nums ${isPhone ? "py-2.5" : "py-1"} ${
              logged ? "font-medium text-fg" : day ? "text-muted" : "text-muted opacity-40"
            } ${date === props.activeDate ? "bg-hover" : "enabled:hover:bg-hover"}`}
            onClick={() => props.onPick(date)}
          >
            {i + 1}
            {date === today && <span className="absolute bottom-0.5 left-1/2 size-1 -translate-x-1/2 rounded-full bg-accent" />}
          </button>
        );
      })}
    </div>
  );
}

function NavButton(props: { label: string; disabled?: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button
      title={props.label}
      aria-label={props.label}
      disabled={props.disabled}
      className={`rounded text-muted enabled:hover:bg-hover enabled:hover:text-fg disabled:opacity-30 ${isPhone ? "p-2" : "p-1"}`}
      onClick={props.onClick}
    >
      {props.children}
    </button>
  );
}
