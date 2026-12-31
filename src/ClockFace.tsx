// A clock to pick a time on, as the phone's (Android's time dialog, themed in
// the app's colours): the desktop's reminder menu has it in place of the
// webview's time field, which there is only typed digits, "09:00 AM" (the
// developer, 2026-11-21: "make it consistent with the phone app").
//
// As the phone's face: 1 to 12 on one ring and AM or PM beside the digits
// (a 24-hour face, 0 and 13 to 23 on an inner ring, was tried first and read
// as clutter, the developer, 2026-11-21). The hour comes first; an hour
// picked turns the face to the minutes, by fives; a minute picked is the
// end (`onDone`). The digits on top switch between the two, as the phone's
// do, and take typing too: a time like 7:42 is typed, not clicked.
//
// Times are `HH:MM` strings, as a time field's value is.

import { useState, type KeyboardEvent } from "react";
import { clockTime } from "./clock";
import { t } from "./i18n";

const pad = (n: number) => String(n).padStart(2, "0");

/** A time as the app words it: "9:00", "14:30", or "2:30 pm" on the 12-hour clock (clock.ts). */
export function timeWords(time: string): string {
  const m = /^(\d{1,2}):(\d{2})$/.exec(time);
  return m ? clockTime(`${Number(m[1])}:${m[2]}`) : t("Pick a time");
}

/** A 24-hour hour on a 12-hour face: its number there, and whether it is after noon. */
export function twelve(hour: number): { hour: number; pm: boolean } {
  return { hour: hour % 12 || 12, pm: hour >= 12 };
}

/** The 24-hour hour of `hour` (1 to 12) on the face, before or after noon. */
export function fromTwelve(hour: number, pm: boolean): number {
  return (hour % 12) + (pm ? 12 : 0);
}

const SIZE = 216;
/** The marks' ring, inside the face's edge. */
const RING = 84;

function at(turn: number, radius: number) {
  const a = turn * 2 * Math.PI;
  return { x: SIZE / 2 + radius * Math.sin(a), y: SIZE / 2 - radius * Math.cos(a) };
}

export function Clock({ value, onPick, onDone }: { value: string; onPick: (time: string) => void; onDone: () => void }) {
  const [h, m] = /^(\d{1,2}):(\d{2})$/.test(value) ? value.split(":").map(Number) : [9, 0];
  const { hour: h12, pm } = twelve(h);
  const [mode, setMode] = useState<"hour" | "minute">("hour");
  const set = (hour: number, minute: number) => onPick(`${pad(hour)}:${pad(minute)}`);

  // The hand: to the hour, or to the minute (between two marks when typed off the fives).
  const hand = at(mode === "hour" ? (h12 % 12) / 12 : m / 60, RING);

  /** A digit field on top: a click turns the face to it; typing sets it, Enter is the end. */
  const digits = (which: "hour" | "minute") => {
    const shown = which === "hour" ? String(h12) : pad(m);
    return (
      <input
        aria-label={which === "hour" ? t("Hour") : t("Minute")}
        inputMode="numeric"
        maxLength={2}
        value={shown}
        size={2}
        // Selected on focus so typing replaces it; the selection unseen, the digits' brightness saying which.
        className={`w-[1.3em] rounded bg-transparent text-4xl tabular-nums outline-none selection:bg-transparent ${which === "hour" ? "text-right" : "text-left"} ${
          mode === which ? "text-fg" : "text-muted hover:text-fg"
        }`}
        onFocus={(e) => {
          setMode(which);
          e.target.select();
        }}
        onChange={(e) => {
          const n = Number(e.target.value.replace(/\D/g, ""));
          if (e.target.value === "" || Number.isNaN(n)) return;
          if (which === "hour" && n >= 1 && n <= 12) set(fromTwelve(n, pm), m);
          else if (which === "minute" && n <= 59) set(h, n);
        }}
        onKeyDown={(e: KeyboardEvent) => {
          if (e.key === "Enter") {
            e.preventDefault();
            onDone();
          }
        }}
      />
    );
  };

  const mark = (label: string, turn: number, picked: boolean, pick: () => void) => {
    const p = at(turn, RING);
    return (
      <button
        key={label}
        aria-label={label}
        aria-pressed={picked}
        className={`absolute grid size-8 -translate-x-1/2 -translate-y-1/2 place-items-center rounded-full text-sm tabular-nums ${
          picked ? "bg-accent font-semibold text-bg" : "text-fg hover:bg-line"
        }`}
        style={{ left: p.x, top: p.y }}
        onClick={pick}
      >
        {label}
      </button>
    );
  };
  const half = (word: "AM" | "PM", after: boolean) => (
    <button
      aria-label={word}
      aria-pressed={pm === after}
      className={`text-sm font-semibold ${pm === after ? "text-fg" : "text-muted hover:text-fg"}`}
      onClick={() => set(fromTwelve(h12, after), m)}
    >
      {word}
    </button>
  );

  return (
    <div className="flex flex-col items-center select-none" role="group" aria-label={t("Pick a time")}>
      <div className="mb-3 flex items-center gap-3">
        <div className="flex items-baseline">
          {digits("hour")}
          <span className="text-4xl text-muted">:</span>
          {digits("minute")}
        </div>
        <div className="flex flex-col items-start leading-tight">
          {half("AM", false)}
          {half("PM", true)}
        </div>
      </div>
      <div className="relative rounded-full bg-hover" style={{ width: SIZE, height: SIZE }}>
        <svg className="pointer-events-none absolute inset-0" width={SIZE} height={SIZE} aria-hidden>
          <line x1={SIZE / 2} y1={SIZE / 2} x2={hand.x} y2={hand.y} stroke="var(--color-accent)" strokeWidth={2} />
          <circle cx={SIZE / 2} cy={SIZE / 2} r={3} fill="var(--color-accent)" />
        </svg>
        {mode === "hour"
          ? Array.from({ length: 12 }, (_, i) => {
              const hour = i === 0 ? 12 : i;
              return mark(String(hour), i / 12, h12 === hour, () => {
                set(fromTwelve(hour, pm), m);
                setMode("minute");
              });
            })
          : Array.from({ length: 12 }, (_, i) =>
              mark(pad(i * 5), i / 12, m === i * 5, () => {
                set(h, i * 5);
                onDone();
              }),
            )}
      </div>
    </div>
  );
}
