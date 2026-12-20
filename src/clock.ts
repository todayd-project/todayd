// Times as this device shows them: the 24-hour clock ("17:00") or, with the
// preference (prefs.rs, `clock_12`; the developer, 2026-11-22), the 12-hour
// one ("5:00 pm"). Only what is shown: files keep `HH:MM`. Reminder labels
// come from Rust (`reminders::clock`), which reads the same preference.
//
// A module-level setting rather than a prop: the editor's widgets and its
// copy filter format times without React. The editor redraws its headers
// when `clockFacet` changes (Editor.tsx reconfigures it with the preference).
import { Facet } from "@codemirror/state";

let twelve = false;

/** Sets the clock, from the preference; the caller redraws what it shows. */
export function setTwelveHour(on: boolean) {
  twelve = on;
}

/**
 * A `H:MM` or `HH:MM` time as shown: as it is on the 24-hour clock (each
 * place keeps its own form, "09:00" in a header, "9:00" on a reminder), or
 * "5:00 pm" on the 12-hour one. Anything else as it is.
 */
export function clockTime(time: string): string {
  const m = /^(\d{1,2}):(\d{2})$/.exec(time);
  if (!m || !twelve) return time;
  const hour = Number(m[1]);
  return `${hour % 12 || 12}:${m[2]} ${hour < 12 ? "am" : "pm"}`;
}

/** `YYYY-MM-DD HH:MM` with its time as shown (`clockTime`). */
export function clockStamp(stamp: string): string {
  const [date, time] = stamp.split(" ");
  return time ? `${date} ${clockTime(time)}` : stamp;
}

/** The clock in an editor's state, so decorations showing times are drawn again when it changes. */
export const clockFacet = Facet.define<boolean, boolean>({ combine: (values) => values[0] ?? false });
