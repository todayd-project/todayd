import { type Extension, StateEffect, StateField } from "@codemirror/state";
import { Decoration, EditorView, WidgetType } from "@codemirror/view";
import { saysYear } from "./daytitle";
import { currentLanguage, locale, t } from "./i18n";

/**
 * A note's times in words, for the muted line under its title: the day it
 * was made and the day its document last changed (`created:` and `updated:`
 * in its front matter, written by the core's `notes::stamped`). Both are
 * calendar dates, `YYYY-MM-DD`; `today` is too.
 *
 * "Created 3 Nov · updated 2 days ago". A date in another year carries it.
 * Empty when the note has neither (one from before the times, not changed since).
 */
export function noteTimes(created: string | null | undefined, updated: string | null | undefined, today: string): string {
  const made = created ? t("Created {day}", { day: onDay(created, today) }) : "";
  // Made and last changed the same day: the second says nothing more.
  const changed = updated && updated !== created ? updated : "";
  if (made && changed) return `${made} · ${ago(changed, today, false)}`;
  if (made) return made;
  return changed ? ago(changed, today, true) : "";
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** `3 Nov`, or `3 Nov 2025` where the date alone could be another year's (`saysYear`). */
function onDay(day: string, today: string): string {
  const [y, m, d] = day.split("-").map(Number);
  if (!y || !m || !d) return day;
  const [ty, tm, td] = today.split("-").map(Number);
  const year = saysYear(new Date(y, m - 1, d), new Date(ty, tm - 1, td));
  // Korean's own order: "11월 3일", "2025년 11월 3일".
  if (currentLanguage() === "ko") return new Date(Date.UTC(y, m - 1, d)).toLocaleDateString(locale(), { ...(year ? { year: "numeric" } : {}), month: "long", day: "numeric", timeZone: "UTC" });
  const words = `${d} ${MONTHS[m - 1]}`;
  return year ? `${words} ${y}` : words;
}

/** Days from `day` to `today`, by the calendar (no time zone or clock change in it). */
function daysBetween(day: string, today: string): number {
  const at = (s: string) => Date.UTC(Number(s.slice(0, 4)), Number(s.slice(5, 7)) - 1, Number(s.slice(8, 10)));
  return Math.round((at(today) - at(day)) / 86_400_000);
}

/** `updated today`, `updated yesterday`, `updated 5 days ago` within a week, else `updated on 3 Nov`; `first` when the line starts with it (`Updated…`). */
function ago(day: string, today: string, first: boolean): string {
  const n = daysBetween(day, today);
  if (n <= 0) return first ? t("Updated today") : t("updated today");
  if (n === 1) return first ? t("Updated yesterday") : t("updated yesterday");
  if (n < 7) return first ? t("Updated {n} days ago", { n }) : t("updated {n} days ago", { n });
  return first ? t("Updated on {day}", { day: onDay(day, today) }) : t("updated on {day}", { day: onDay(day, today) });
}

/**
 * Today's calendar date here, `YYYY-MM-DD`: what the core writes a note's
 * times by (`notes::today`, the local date, not the journal's day start).
 */
export function localToday(now = new Date()): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

/** Sets the words at the note's foot (`noteFoot`). */
export const setNoteFoot = StateEffect.define<string>();

const footField = (initial: string) =>
  StateField.define<string>({
    create: () => initial,
    update: (value, tr) => tr.effects.reduce((v, e) => (e.is(setNoteFoot) ? e.value : v), value),
  });

/** The times, small and muted, at the right under the document's last line. */
class FootWidget extends WidgetType {
  constructor(readonly text: string) {
    super();
  }

  eq(other: FootWidget) {
    return other.text === this.text;
  }

  toDOM() {
    const el = document.createElement("div");
    el.className = "cm-note-times";
    el.textContent = this.text;
    return el;
  }

  ignoreEvent() {
    return true;
  }
}

/**
 * A note's times at the bottom right of its document, after its last line
 * (the developer, 2026-11-19: in the header, on the title's line or under it,
 * they crowded it and didn't line up). Drawn only: nothing in the file. Set
 * again with `setNoteFoot` as the note changes.
 */
export function noteFoot(initial: string): Extension {
  const field = footField(initial);
  return [
    field,
    EditorView.decorations.compute([field, "doc"], (state) => {
      const text = state.field(field);
      if (!text) return Decoration.none;
      // Not under an empty note (the developer on a foldable phone, 2026-12-01: "Created 1 Dec" stood under "Write here…",
      // in the way of the first words): a note's times come with its text.
      if (!/\S/.test(state.sliceDoc(0, Math.min(state.doc.length, 2000)))) return Decoration.none;
      return Decoration.set([Decoration.widget({ widget: new FootWidget(text), block: true, side: 1 }).range(state.doc.length)]);
    }),
    // The right edge of the text: CodeMirror gives each line 2px on its right.
    // 8px above it: 28px read as a gap, on the phone and the desktop (the developer, 2026-11-19).
    EditorView.baseTheme({ ".cm-note-times": { textAlign: "right", fontSize: "0.75rem", lineHeight: "1rem", color: "var(--color-muted)", padding: "8px 2px 0 6px" } }),
  ];
}
