import {
  EditorState,
  type Extension,
  Facet,
  Prec,
  type Range,
  StateEffect,
  StateField,
  Text,
  Transaction,
} from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, WidgetType } from "@codemirror/view";
import type { SectionRun, SectionView } from "./api";
import { isPhone } from "./device";
import { t } from "./i18n";
import { closeThread, dropHeldStamp, fileDate, heldStamps, isEdit, parseMarker, protectHeaders, sameText, selects, splitStamp, splitWord, stampAt, withStamps } from "./entries";

// Shows the daily template's sections (see "Sections in the editor" in
// docs/areas/templates.md) at the top of a day: each section's marker line
// and heading are drawn as one quiet header bar with a stripe of the
// section's colour (click it to pick another), hidden sections are chips in
// one row above all the sections, and a divider separates the sections from
// the log.
//
// Tool output (runner.rs) arrives as `section-run` events. While a run
// goes, its text so far is drawn over the section's body, which can't be
// edited; the document changes only when the run ends, outside the undo
// history: the final text, `filled` set, `pending` and `edited` cleared. So
// autosave never writes half an output, and a refresh that is cut short
// leaves the old text.
//
// `parseSectionMarker` mirrors `parse_section_marker` in
// src-tauri/src/daylog.rs, which is the reference; `sectionMarkerLine`
// mirrors `section_marker_line`. Change both sides together.

export type SectionFields = {
  id: string;
  /** The tool or skill that fills the section; `plugin=` is the word in the file. */
  plugin: string | null;
  /** The inputs given to it, `key=value` words right after `plugin=<name>`, in the order written (`days=7`). */
  inputs: [string, string][];
  color: string | null;
  filled: string | null;
  edited: string | null;
  pending: boolean;
  hidden: boolean;
  rest: string;
};

/**
 * The colours a section can have (`color=<name>`), as `COLORS` in
 * template.rs; others get the neutral one. CSS: `--color-section-<name>`
 * in index.css.
 */
export const COLORS = ["blue", "green", "amber", "purple", "teal", "red", "olive", "indigo", "orange", "pink"];

/** `[a-z0-9-]+`: a section id, tool or colour name. */
const isName = (s: string) => /^[a-z0-9-]+$/.test(s);

/** A word that gives a tool or skill an input, `key=value` (`input_word` in daylog.rs), or `null`. */
export function inputWord(word: string): [string, string] | null {
  const m = /^([a-z][a-z0-9_]*)=(.+)$/.exec(word);
  return m && m[1] !== "plugin" && m[1] !== "color" ? [m[1], m[2]] : null;
}

export function parseSectionMarker(line: string): SectionFields | null {
  const trimmed = line.trimEnd();
  if (trimmed.length < "<!-- section  -->".length) return null;
  if (!trimmed.startsWith("<!-- section ") || !trimmed.endsWith(" -->")) return null;
  const inner = trimmed.slice("<!-- section ".length, -" -->".length);
  if (inner.includes("--")) return null;
  let [id, rest] = splitWord(inner);
  if (!isName(id)) return null;
  const fields: SectionFields = { id, plugin: null, inputs: [], color: null, filled: null, edited: null, pending: false, hidden: false, rest: "" };
  // Each optional field is taken only in its place in the grammar.
  const named = (key: "plugin" | "color"): boolean => {
    const [word, after] = splitWord(rest);
    const name = word.startsWith(`${key}=`) ? word.slice(key.length + 1) : "";
    if (!isName(name)) return false;
    fields[key] = name;
    rest = after;
    return true;
  };
  if (named("plugin")) {
    // Its inputs: every `key=value` word up to the first that isn't one.
    for (;;) {
      const [word, after] = splitWord(rest);
      const input = inputWord(word);
      if (!input) break;
      fields.inputs.push(input);
      rest = after;
    }
  }
  named("color");
  for (const key of ["filled", "edited"] as const) {
    const [word, after] = splitWord(rest);
    if (word !== key) continue;
    const stamp = splitStamp(after);
    if (!stamp) return null;
    [fields[key], rest] = stamp;
  }
  for (const key of ["pending", "hidden"] as const) {
    const [word, after] = splitWord(rest);
    if (word === key) {
      fields[key] = true;
      rest = after;
    }
  }
  fields.rest = rest;
  return fields;
}

/** A section marker line, without line break. */
export function sectionMarkerLine(f: SectionFields): string {
  let line = `<!-- section ${f.id}`;
  if (f.plugin) line += ` plugin=${f.plugin}`;
  if (f.plugin) for (const [key, value] of f.inputs) line += ` ${key}=${value}`;
  if (f.color) line += ` color=${f.color}`;
  if (f.filled) line += ` filled ${f.filled}`;
  if (f.edited) line += ` edited ${f.edited}`;
  if (f.pending) line += " pending";
  if (f.hidden) line += " hidden";
  if (f.rest) line += ` ${f.rest}`;
  return line + " -->";
}

/** A heading line as `split_heading` in daylog.rs sees one: `#` to `######`, then a space or nothing. */
const isHeading = (line: string) => /^#{1,6}([ \t]|$)/.test(line.trimEnd());

/** Document positions of one section. */
export type SectionSpan = {
  fields: SectionFields;
  /** Start of the marker line. */
  from: number;
  /** End of the bar: of the heading line, or of the marker line without a heading. */
  barTo: number;
  /** The heading's text, or the id when there is no heading. */
  title: string;
  /** End of the section's last line with text (`barTo` if the body is blank). */
  textEnd: number;
  /** Where the section ends: the next section's marker, the first entry, or the end. */
  end: number;
  /** Whether this is the first section with its id, the one tools and refresh act on. */
  first: boolean;
};

/**
 * The sections of a day: section markers before the first entry marker,
 * each running to the next section marker, the first entry or the end.
 */
export function sectionSpans(doc: Text): SectionSpan[] {
  const spans: SectionSpan[] = [];
  const ids = new Set<string>();
  let n = 1;
  for (; n <= doc.lines; n++) {
    const line = doc.line(n);
    if (line.text.startsWith("<!-- entry ") && parseMarker(line.text)) break;
    const fields = line.text.startsWith("<!-- section ") ? parseSectionMarker(line.text) : null;
    if (fields) {
      if (spans.length) spans[spans.length - 1].end = line.from;
      const next = n < doc.lines ? doc.line(n + 1) : null;
      const heading = next && !parseSectionMarker(next.text) && isHeading(next.text) ? next : null;
      const barTo = heading ? heading.to : line.to;
      const title = heading ? heading.text.replace(/^#+/, "").trim() : "";
      const first = !ids.has(fields.id);
      ids.add(fields.id);
      spans.push({ fields, from: line.from, barTo, title: title || fields.id, textEnd: barTo, end: doc.length, first });
      if (heading) n++;
    } else if (spans.length && line.text.trim() !== "") {
      spans[spans.length - 1].textEnd = line.to;
    }
  }
  if (spans.length && n <= doc.lines) spans[spans.length - 1].end = doc.line(n).from;
  return spans;
}

/** Where a section's body is in the document: from the line after the bar through its last line of text. */
function contentRange(doc: Text, span: SectionSpan): { from: number; to: number } {
  const from = span.barTo < doc.length ? span.barTo + 1 : span.barTo;
  const to = span.textEnd > span.barTo ? Math.min(span.textEnd + 1, doc.length) : from;
  return { from, to };
}

/**
 * The row an empty section keeps in its card, to start writing in: the line
 * under its bar, when that line is blank and the section's own (a marker
 * follows it). Without it the card ended with its bar and the line to type
 * on was drawn outside it (the developer, 2026-12-19). `null` for a section
 * with text, and for one whose bar is followed directly by a marker or by
 * the file's last line, which is the log's.
 */
export function emptyRow(doc: Text, span: SectionSpan): { from: number; to: number } | null {
  if (span.textEnd > span.barTo || span.barTo >= doc.length) return null;
  const line = doc.lineAt(span.barTo + 1);
  return line.to < span.end ? { from: line.from, to: line.to } : null;
}

// What the editor knows about tool runs, per section id.

type Run = {
  /** The run's id; `null` for a refresh whose first event hasn't come yet. */
  runId: number | null;
  status: "running" | "error";
  /** Running: the output so far. */
  body: string;
  /** Error: what went wrong. */
  message: string;
};

type Runs = {
  runs: Map<string, Run>;
  /** The newest run id seen per section; events of older runs are ignored. */
  latest: Map<string, number>;
};

const setRun = StateEffect.define<{ id: string; run: Run | null; runId?: number }>();

const runsField = StateField.define<Runs>({
  create: () => ({ runs: new Map(), latest: new Map() }),
  update: (value, tr) => {
    for (const e of tr.effects) {
      if (!e.is(setRun)) continue;
      const { id, run, runId } = e.value;
      const runs = new Map(value.runs);
      const latest = new Map(value.latest);
      if (run) runs.set(id, run);
      else runs.delete(id);
      if (runId !== undefined) latest.set(id, Math.max(runId, latest.get(id) ?? 0));
      value = { runs, latest };
    }
    return value;
  },
});

/** The day the editor shows, for what the bars offer. */
export type SectionDay = {
  /** Tools run for today only: refresh, retry, and running `pending` sections. */
  today: boolean;
  /** Tool sections with nothing to refresh from: no refresh button (Rust decides, `no_refresh`). */
  noRefresh: readonly string[];
  /** What an emptied section starts again with, by section id: the active template's text for it (`refill`). */
  starts?: Readonly<Record<string, string>>;
  /** Called by the refresh and retry buttons. */
  refresh: (view: EditorView, sectionId: string) => void;
  /** Called after a colour is picked on today's bar, to save it in the template too. */
  colorPicked?: (sectionId: string, color: string) => void;
  /** Which sections are hidden as the editor opens (`viewField`). */
  view?: SectionView;
  /** Called when a click hides or shows sections, to keep the new view. */
  viewChanged?: (view: SectionView) => void;
  /**
   * Set when this is a week's plan, not a day (plan.ts): its sections are
   * the week's list and its days, each day's id its date. Every card shows,
   * whole: none is hidden or folded, and no log follows them. `today`
   * marks today's card and mutes the days before it.
   */
  plan?: { today: string; /** Which of its emojis each weekday shows, Sunday first. */ emoji?: number[]; /** An emoji was picked: all seven picks, to keep. */ emojiPicked?: (picks: number[]) => void };
};

export const sectionDay = Facet.define<SectionDay, SectionDay>({
  combine: (values) => values[0] ?? { today: false, noRefresh: [], refresh: () => {} },
});

const setView = StateEffect.define<SectionView>();

// Which sections are hidden: on every day alike, and kept outside the day
// files, so that looking at a day never changes it. "Show all" and "Hide all"
// set the default, which also covers sections on no day seen yet; a section
// shown or hidden on its own is an exception to it. A `hidden` left in a marker
// by an earlier version is kept as written and means nothing.
const viewField = StateField.define<SectionView>({
  create: (state) => state.facet(sectionDay).view ?? { hidden_by_default: false, except: [] },
  update: (value, tr) => tr.effects.reduce((view, e) => (e.is(setView) ? e.value : view), value),
});

/**
 * The most lines of a section shown, unless its marker says (`lines=15`;
 * `template::SECTION_LINES` in Rust: a tool or skill that fills a section
 * is asked for no more). A longer body
 * is folded after them, with a row that opens it; the file keeps every
 * line. A section is shown whole while the cursor is in its body (I am
 * writing there), and once opened it stays open until the day is left.
 */
export const SECTION_LINES = 10;

/** The lines a section shows: its marker's `lines` input (1 to 50, `inputs::lines` in Rust), or the usual. */
export function linesOf(fields: SectionFields): number {
  const given = fields.inputs.find(([key]) => key === "lines")?.[1] ?? "";
  const n = /^\d+$/.test(given) ? Number(given) : 0;
  return n >= 1 && n <= 50 ? n : SECTION_LINES;
}

/**
 * Places in the day that must be seen: a section that holds one is shown
 * whole, though hidden or longer than its fold, for as long as it holds it.
 * A change waiting for me there (an agent's suggestion, a merge conflict:
 * conflicts.ts) would otherwise be drawn out of sight (the developer,
 * 2026-11-13). What is hidden (`viewField`) doesn't change, so the section
 * goes back out of view once the change is approved or rejected.
 */
export const heldOpen = Facet.define<readonly number[], readonly number[]>({
  combine: (values) => (values.length === 1 ? values[0] : values.flat()),
});

function isHeld(state: EditorState, span: SectionSpan): boolean {
  return state.facet(heldOpen).some((pos) => span.from <= pos && pos < span.end);
}

const openFold = StateEffect.define<string>();

/** The ids of the sections opened past their fold, in this editor. */
const openedField = StateField.define<readonly string[]>({
  create: () => [],
  update: (value, tr) => tr.effects.reduce((ids, e) => (e.is(openFold) && !ids.includes(e.value) ? [...ids, e.value] : ids), value),
});

/** The folded part of a shown section's body, and how many lines it holds; `null` when all of it shows. */
export function foldOf(state: EditorState, span: SectionSpan): { from: number; to: number; lines: number } | null {
  const { doc } = state;
  if (state.facet(sectionDay).plan) return null;
  if (span.textEnd <= span.barTo || state.field(openedField).includes(span.fields.id) || isHeld(state, span)) return null;
  const first = doc.lineAt(span.barTo).number + 1;
  const last = doc.lineAt(span.textEnd).number;
  const shown = linesOf(span.fields);
  if (last - first + 1 <= shown) return null;
  const { head } = state.selection.main;
  if (head > span.barTo && head <= span.textEnd) return null;
  return { from: doc.line(first + shown).from, to: span.textEnd, lines: last - first + 1 - shown };
}

/** Which sections are folded, as a string to compare. */
function foldKey(state: EditorState): string {
  return sectionsOf(state)
    .map((span) => (!isHidden(state, span) && foldOf(state, span) ? "1" : "0"))
    .join("");
}

function isHidden(state: EditorState, span: SectionSpan): boolean {
  if (state.facet(sectionDay).plan || isHeld(state, span)) return false;
  const { hidden_by_default, except } = state.field(viewField);
  return hidden_by_default !== except.includes(span.fields.id);
}

/** Follows a view that changed outside this editor (the saved one, once loaded). */
export function followSectionView(view: EditorView, next: SectionView) {
  const now = view.state.field(viewField, false);
  if (now && JSON.stringify(now) !== JSON.stringify(next)) view.dispatch({ effects: setView.of(next) });
}

function changeView(view: EditorView, next: SectionView) {
  view.dispatch({ effects: setView.of(next) });
  view.state.facet(sectionDay).viewChanged?.(next);
}

/** Whether a tool is writing the section: a refresh, or a `pending` section on today. */
function running(state: EditorState, span: SectionSpan): boolean {
  if (!span.first) return false;
  const run = state.field(runsField).runs.get(span.fields.id);
  if (run) return run.status === "running";
  return span.fields.pending && state.facet(sectionDay).today;
}

/**
 * Each weekday's three emojis on a week's plan, Sunday first, in the place of
 * a day card's colour dot (the developer, 2026-12-27: "creative (funny)
 * emojis for each day of the week", then "3 candidate emojis for each day
 * and let me pick by tapping on the emoji"). The first of each is shown until
 * another is picked; the pick is a preference of the app (`day_emoji`), and
 * the plan's file holds none.
 */
export const DAY_EMOJI = [
  ["🛋️", "🥞", "😴"],
  ["🫠", "☕", "🐌"],
  ["🌮", "🐢", "🤹"],
  ["🐪", "🐸", "🧗"],
  ["🤞", "🍻", "🦖"],
  ["🎉", "🕺", "🍕"],
  ["🦥", "🏖️", "🛼"],
];

/** The weekday (0 is Sunday) of the day a plan's card is for (its id, a date); `null` for the week's own list. */
export function weekdayOf(id: string): number | null {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(id)) return null;
  const day = new Date(`${id}T00:00:00Z`).getUTCDay();
  return Number.isNaN(day) ? null : day;
}

/** The emoji of the day a plan's card is for, by the picks (one per weekday); `null` for the week's own list. */
export function dayEmoji(id: string, picks: readonly number[] = []): string | null {
  const day = weekdayOf(id);
  return day === null ? null : (DAY_EMOJI[day][picks[day] ?? 0] ?? DAY_EMOJI[day][0]);
}

const setEmoji = StateEffect.define<number[]>();

/** Which emoji each weekday shows on a week's plan. */
const emojiField = StateField.define<number[]>({
  create: (state) => state.facet(sectionDay).plan?.emoji ?? [],
  update: (value, tr) => tr.effects.reduce((picks, e) => (e.is(setEmoji) ? e.value : picks), value),
});

/** Shows the picks the preferences now hold (they are read after the page opens). */
export function followDayEmoji(view: EditorView, picks: number[]) {
  const now = view.state.field(emojiField, false);
  if (now && now.join() !== picks.join()) view.dispatch({ effects: setEmoji.of(picks) });
}

/** Shows a day's three emojis under its bar; picking one shows it on that weekday from now on. A click elsewhere closes it. */
function openEmojis(view: EditorView, el: HTMLElement, bar: HTMLElement) {
  const day = weekdayOf(sectionsOf(view.state).find((s) => s.from === view.posAtDOM(el))?.fields.id ?? "");
  if (day === null || bar.querySelector(".cm-section-palette")) return;
  const palette = bar.appendChild(document.createElement("div"));
  palette.className = "cm-section-palette cm-section-emojis";
  const close = (e: MouseEvent) => {
    if (e.target instanceof Node && palette.contains(e.target)) return;
    palette.remove();
    document.removeEventListener("mousedown", close, true);
  };
  document.addEventListener("mousedown", close, true);
  DAY_EMOJI[day].forEach((emoji, pick) => {
    palette.appendChild(button("cm-section-emoji-pick", emoji, "", () => {
      document.removeEventListener("mousedown", close, true);
      palette.remove();
      const picks = Array.from({ length: 7 }, (_, i) => (i === day ? pick : (view.state.field(emojiField)[i] ?? 0)));
      view.dispatch({ effects: setEmoji.of(picks) });
      view.state.facet(sectionDay).plan?.emojiPicked?.(picks);
    }));
  });
}

class BarWidget extends WidgetType {
  constructor(
    readonly fields: SectionFields,
    readonly title: string,
    /** "writing…", "Didn't finish" or an error message, if any. */
    readonly status: string | null,
    readonly error: boolean,
    /** Which button the tool part offers: refresh, retry after an error, or none. */
    readonly action: "refresh" | "retry" | null,
    /** Inside a selection: drawn selected, as entry headers are. */
    readonly selected: boolean,
    /** No body is drawn under it: the card ends with the bar. */
    readonly alone: boolean,
    /** On a week's plan: today's card, a day before it, or another card; `null` on a day. */
    readonly plan: "today" | "past" | "ahead" | null = null,
    /** On a week's plan: a day's emoji, in the colour swatch's place. */
    readonly emoji: string | null = null,
    /** Whether the page is today's: its plan section is drawn as today's card is. */
    readonly today = false,
  ) {
    super();
  }

  eq(other: BarWidget) {
    return (
      this.title === other.title &&
      this.alone === other.alone &&
      this.plan === other.plan &&
      this.emoji === other.emoji &&
      this.today === other.today &&
      this.status === other.status &&
      this.error === other.error &&
      this.action === other.action &&
      this.selected === other.selected &&
      sectionMarkerLine(this.fields) === sectionMarkerLine(other.fields)
    );
  }

  toDOM(view: EditorView) {
    const { fields } = this;
    // The spacing around the bar is the outer element's padding: CodeMirror
    // measures a block widget without its margins, so a margin would put
    // every click below the bar off by that much.
    const el = document.createElement("div");
    el.className = ["cm-section-bar", this.selected && "cm-selected", this.alone && "cm-section-alone", this.plan && "cm-section-planned", this.plan === "past" && "cm-section-past"].filter(Boolean).join(" ");
    // The card's colour, for the swatch, the title and the tint.
    el.style.setProperty("--swatch", cardColor(fields, this.plan, this.today));
    const bar = el.appendChild(document.createElement("div"));
    bar.className = "cm-section-bar-inner";
    // The bar's position now: earlier edits may have moved it.
    const toggle = () => toggleHidden(view, view.posAtDOM(el));

    if (this.emoji) bar.appendChild(button("cm-section-emoji", this.emoji, t("Pick the day's emoji"), () => openEmojis(view, el, bar)));
    else bar.appendChild(button("cm-section-swatch", "", t("Change the colour"), () => openPalette(view, el, bar)));

    const title = bar.appendChild(document.createElement("span"));
    title.className = "cm-section-title";
    title.textContent = this.title;
    if (this.plan === "today") {
      const today = bar.appendChild(document.createElement("span"));
      today.className = "cm-section-today";
      today.textContent = t("Today");
    }
    if (this.status) {
      const status = bar.appendChild(document.createElement("span"));
      status.className = this.error ? "cm-section-state cm-section-error" : "cm-section-state";
      status.textContent = this.status;
    }
    const buttons = bar.appendChild(document.createElement("span"));
    buttons.className = "cm-section-buttons";
    const refresh = () => view.state.facet(sectionDay).refresh(view, fields.id);
    if (this.action === "retry") buttons.append(button("cm-section-button cm-section-retry", t("Retry"), t("Run the tool again"), refresh));
    // A plan's cards are the page: none is hidden.
    if (this.plan) return el;
    // A phone has no hover to keep these out of sight, and on every bar they
    // are a lot to look at: there they wait behind one button.
    if (isPhone) {
      buttons.append(moreButton(this.action === "refresh" ? [[t("Refresh"), refresh], [t("Hide"), toggle]] : [[t("Hide"), toggle]]));
      return el;
    }
    if (this.action === "refresh") buttons.append(button("cm-section-button", t("Refresh"), t("Run the tool again"), refresh));
    buttons.append(button("cm-section-button", t("Hide"), t("Hide the section on every day"), toggle));
    return el;
  }

  // Clicks on the bar go to the editor, which places the cursor next to it;
  // clicks on its buttons stay with the buttons.
  ignoreEvent(event: Event) {
    return event.target instanceof Element && event.target.closest("button") !== null;
  }
}

/** A section's colour, as a CSS value. */
const colorOf = (fields: SectionFields) =>
  `var(--color-section-${fields.color && COLORS.includes(fields.color) ? fields.color : "neutral"})`;

/**
 * A card's colour as it is drawn. On a week's plan a day's card is quiet, in
 * the muted colour of the colour set in use, and today's alone is in its
 * accent, and so is that list where a day's page shows it (today's in the accent, a past day's quiet): seven cards in one green said nothing, and today's was told only by
 * its pill (the developer, 2026-12-28, on seeing it: "ok better"). The week's own list keeps its marker's
 * colour, and so does every section on a day. The file's `color=` is not
 * changed.
 */
function cardColor(fields: SectionFields, plan: "today" | "past" | "ahead" | null, today = false): string {
  // On a day's page, the section that shows the day's list of the week's plan is that card, and looks it
  // (the developer, 2026-12-31: the starter's green was the calendar's too, and no longer the plan's).
  if (!plan && fields.plugin === PLAN_TOOL) return today ? "var(--color-accent)" : "var(--color-muted)";
  if (!plan || !/^\d{4}-\d{2}-\d{2}$/.test(fields.id)) return colorOf(fields);
  return plan === "today" ? "var(--color-accent)" : "var(--color-muted)";
}

/** The tool that shows a day's list of the week's plan (core `plans::DAY_TOOL`). */
const PLAN_TOOL = "plan";

/**
 * Shows the colours to pick from under a bar's stripe. Picking one changes
 * the section's marker (undoable, saved with the day) and, on today, the
 * template's. A click elsewhere closes it; so does any change, which draws
 * the bar again.
 */
function openPalette(view: EditorView, el: HTMLElement, bar: HTMLElement) {
  if (view.state.readOnly || bar.querySelector(".cm-section-palette")) return;
  const palette = bar.appendChild(document.createElement("div"));
  palette.className = "cm-section-palette";
  const close = (e: MouseEvent) => {
    if (e.target instanceof Node && palette.contains(e.target)) return;
    palette.remove();
    document.removeEventListener("mousedown", close, true);
  };
  document.addEventListener("mousedown", close, true);
  for (const color of COLORS) {
    const dot = palette.appendChild(button("cm-section-color", "", color, () => {
      document.removeEventListener("mousedown", close, true);
      setColor(view, view.posAtDOM(el), color);
    }));
    dot.style.backgroundColor = `var(--color-section-${color})`;
  }
}

/** Sets the colour of the section whose bar starts at `pos`. */
function setColor(view: EditorView, pos: number, color: string) {
  const span = sectionsOf(view.state).find((s) => s.from === pos);
  if (!span || view.state.readOnly) return;
  const line = view.state.doc.lineAt(span.from);
  if (span.fields.color !== color) {
    view.dispatch({ changes: { from: line.from, to: line.to, insert: sectionMarkerLine({ ...span.fields, color }) } });
  }
  const day = view.state.facet(sectionDay);
  if (day.today) day.colorPicked?.(span.fields.id, color);
}

/** Hides or shows every section, on every day. */
function setAllHidden(view: EditorView, hidden: boolean) {
  changeView(view, { hidden_by_default: hidden, except: [] });
}

/**
 * A bar's "more" button, which opens `items` in a column under it. A touch
 * elsewhere only closes the column: it doesn't also start editing there.
 */
function moreButton(items: [label: string, run: () => void][]) {
  const box = document.createElement("div");
  box.className = "cm-section-more-box";
  let shut: (() => void) | null = null;
  const open = () => {
    const menu = box.appendChild(document.createElement("div"));
    menu.className = "cm-section-menu";
    const elsewhere = (e: MouseEvent) => {
      if (e.target instanceof Node && box.contains(e.target)) return;
      // Drawn again meanwhile: the column went with the bar, and this touch is an ordinary one.
      if (box.isConnected) {
        e.preventDefault();
        e.stopPropagation();
      }
      shut?.();
    };
    shut = () => {
      menu.remove();
      document.removeEventListener("mousedown", elsewhere, true);
      shut = null;
    };
    document.addEventListener("mousedown", elsewhere, true);
    for (const [label, run] of items) {
      menu.append(button("cm-section-menu-item", label, label, () => {
        shut?.();
        run();
      }));
    }
  };
  box.append(button("cm-section-more", "⋮", t("More"), () => (shut ? shut() : open())));
  return box;
}

function button(className: string, text: string, title: string, onClick: () => void) {
  const b = document.createElement("button");
  b.className = className;
  b.textContent = text;
  b.title = title;
  // Keep the cursor where it is.
  b.onmousedown = (e) => e.preventDefault();
  b.onclick = onClick;
  return b;
}

/**
 * A hidden section's chip: which section (its place among the day's), its
 * title, colour, what its bar would say, and whether a selection takes in
 * the hidden text.
 */
type Chip = { index: number; title: string; color: string; summary: string | null; status: string | null; error: boolean; selected: boolean };

/** A checklist's ticked items out of all, `2/5`, or `null` for a section without one. */
function checklistSummary(text: string): string | null {
  const boxes = [...text.matchAll(/^\s*[-*+] \[([ xX])\]/gm)];
  if (!boxes.length) return null;
  return `${boxes.filter((b) => b[1] !== " ").length}/${boxes.length}`;
}

// Lucide's "eye" and "eye-off".
const ICON = (paths: string) =>
  `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${paths}</svg>`;
const EYE = ICON('<path d="M2.06 12.35a1 1 0 0 1 0-.7 10.75 10.75 0 0 1 19.88 0 1 1 0 0 1 0 .7 10.75 10.75 0 0 1-19.88 0"/><circle cx="12" cy="12" r="3"/>');
const EYE_OFF = ICON(
  '<path d="M10.73 5.08A10.43 10.43 0 0 1 12 5c4.84 0 8.4 2.85 9.94 6.65a1 1 0 0 1 0 .7 10.75 10.75 0 0 1-1.44 2.49"/><path d="M14.08 14.16a3 3 0 0 1-4.24-4.24"/><path d="M17.48 17.5a10.75 10.75 0 0 1-15.42-5.15 1 1 0 0 1 0-.7 10.75 10.75 0 0 1 4.45-5.14"/><path d="m2 2 20 20"/>',
);

/**
 * The row above all the sections: a chip for each hidden section (clicking
 * one shows it), then "Show all" when any is hidden and "Hide all" when any
 * is shown. Hidden sections take no other room. In a thread's view the
 * sections are out of sight with the rest of the day, so the row's buttons
 * go back to the day first, and a chip's section is scrolled to.
 */
class TopRowWidget extends WidgetType {
  constructor(
    readonly chips: readonly Chip[],
    readonly anyShown: boolean,
  ) {
    super();
  }

  eq(other: TopRowWidget) {
    return this.anyShown === other.anyShown && JSON.stringify(this.chips) === JSON.stringify(other.chips);
  }

  toDOM(view: EditorView) {
    const el = document.createElement("div");
    el.className = "cm-section-top";
    for (const chip of this.chips) {
      const show = () => {
        const left = closeThread(view);
        const span = sectionsOf(view.state)[chip.index];
        if (!span || !toggleHidden(view, span.from)) return;
        if (left) view.dispatch({ effects: EditorView.scrollIntoView(span.from, { y: "start", yMargin: 16 }) });
      };
      const tip = chip.status ? t("Show {title} ({status})", { title: chip.title, status: chip.status }) : t("Show {title}", { title: chip.title });
      const className = ["cm-section-chip", chip.error && "cm-section-error", chip.selected && "cm-selected"].filter(Boolean).join(" ");
      const b = el.appendChild(button(className, chip.title, tip, show));
      b.style.setProperty("--swatch", chip.color);
      // Drawn by CSS (`::after`), so the chip's text stays its title.
      if (chip.summary) b.dataset.summary = chip.summary;
    }
    // Icons, not words: the row is about the chips.
    const all = (label: string, icon: string, tip: string, hide: boolean) => {
      const b = el.appendChild(
        button("cm-section-all", "", tip, () => {
          closeThread(view);
          setAllHidden(view, hide);
        }),
      );
      b.setAttribute("aria-label", label);
      b.innerHTML = icon;
    };
    if (this.chips.length) all(t("Show all"), EYE, t("Show every section on every day"), false);
    if (this.anyShown) all(t("Hide all"), EYE_OFF, t("Hide every section on every day"), true);
    return el;
  }

  ignoreEvent(event: Event) {
    return event.target instanceof Element && event.target.closest("button") !== null;
  }
}

/**
 * The document range a hidden section takes out of view: its marker
 * through the line before the next section, so no gap is left where it
 * was; the last section keeps its blank lines, which lead to the log.
 */
function hiddenRange(spans: SectionSpan[], i: number): { from: number; to: number } {
  const span = spans[i];
  return { from: span.from, to: i + 1 < spans.length ? span.end - 1 : span.textEnd };
}

/** What a selection can take in of each section: a hidden section's text, or a bar. */
function blockRange(state: EditorState, spans: SectionSpan[], i: number): { from: number; to: number } {
  return isHidden(state, spans[i]) ? hiddenRange(spans, i) : { from: spans[i].from, to: spans[i].barTo };
}

/** The sections a selection takes in (`blockRange`), as a string to compare. */
function selectedKey(state: EditorState): string {
  const spans = sectionsOf(state);
  return spans
    .map((_, i) => blockRange(state, spans, i))
    .map(({ from, to }) => (selects(state, from, to) ? "1" : "0"))
    .join("");
}

/** A running section's output so far, or "Loading <title>…" before there is any. */
class StreamWidget extends WidgetType {
  constructor(
    readonly text: string,
    readonly title: string,
    readonly color: string,
  ) {
    super();
  }

  eq(other: StreamWidget) {
    return this.text === other.text && this.title === other.title && this.color === other.color;
  }

  toDOM() {
    const el = document.createElement("div");
    el.className = this.text ? "cm-section-stream" : "cm-section-stream cm-section-loading";
    el.style.setProperty("--swatch", this.color);
    el.textContent = this.text || t("Loading {title}…", { title: this.title });
    return el;
  }
}

/** The row that ends a folded section: how many lines are under it, and a click opens them. */
class FoldWidget extends WidgetType {
  constructor(
    readonly lines: number,
    readonly id: string,
    readonly color: string,
  ) {
    super();
  }

  eq(other: FoldWidget) {
    return this.lines === other.lines && this.id === other.id && this.color === other.color;
  }

  toDOM(view: EditorView) {
    const el = document.createElement("div");
    el.className = "cm-section-fold";
    el.style.setProperty("--swatch", this.color);
    const more = document.createElement("button");
    more.type = "button";
    more.className = "cm-section-unfold";
    more.textContent = this.lines === 1 ? t("1 more line") : t("{n} more lines", { n: this.lines });
    more.title = t("Show the whole section");
    // On mousedown, before the editor moves the cursor for the click.
    more.addEventListener("mousedown", (e) => {
      e.preventDefault();
      view.dispatch({ effects: openFold.of(this.id) });
    });
    el.appendChild(more);
    return el;
  }

  ignoreEvent() {
    return true;
  }
}

/** A signed change, `+0.36%`, `-0.38%` or `(+27.52)`. */
const CHANGE = /(?<=^|[\s(])([+\-−])\d[\d,]*(?:\.\d+)?%?(?=[\s),]|$)/g;

/**
 * A shown section's body as the rest of its card: each line tinted with
 * its colour, the last rounded off; gains in green and losses in red.
 */
function cardLines(state: EditorState, span: SectionSpan, color: string, out: Range<Decoration>[], foldFrom: number | null = null) {
  const { doc } = state;
  const first = doc.lineAt(span.barTo).number + 1;
  // A folded body's lines stop before the fold, whose row ends the card.
  const last = foldFrom === null ? doc.lineAt(span.textEnd).number : doc.lineAt(foldFrom).number - 1;
  const style = `--swatch: ${color}`;
  for (let n = first; n <= last; n++) {
    const line = doc.line(n);
    const ends = n === last && foldFrom === null;
    out.push(Decoration.line({ class: ends ? "cm-section-body cm-section-body-last" : "cm-section-body", attributes: { style } }).range(line.from));
    for (const m of line.text.matchAll(CHANGE)) {
      const from = line.from + m.index;
      out.push(Decoration.mark({ class: m[1] === "+" ? "cm-gain" : "cm-loss" }).range(from, from + m[0].length));
    }
  }
}

class DividerWidget extends WidgetType {
  eq() {
    return true;
  }

  toDOM() {
    // Padding, not margins, around the line, as for the section bars.
    const el = document.createElement("div");
    el.className = "cm-log-divider";
    el.appendChild(document.createElement("div"));
    return el;
  }
}

/**
 * Hides or shows the section whose bar holds `pos`, on every day. The day's
 * text doesn't change, so there is nothing to save or undo.
 */
export function toggleHidden(view: EditorView, pos: number): boolean {
  const { state } = view;
  const span = sectionsOf(state).find((s) => s.from <= pos && pos <= s.barTo);
  if (!span) return false;
  const { id } = span.fields;
  const { hidden_by_default, except } = state.field(viewField);
  // Shown only for what waits in it (`heldOpen`): it is hidden already, and goes out of view by itself.
  if (isHeld(state, span) && hidden_by_default !== except.includes(id)) return false;
  changeView(view, { hidden_by_default, except: except.includes(id) ? except.filter((i) => i !== id) : [...except, id] });
  return true;
}

type Drawn = {
  /** Bars, hidden bodies and running bodies: drawn replaced, and the cursor steps over them. */
  replaced: DecorationSet;
  divider: DecorationSet;
  /** The cards' tinted body lines, and gains and losses (`+0.36%`) in green and red. */
  cards: DecorationSet;
  /** Which bars and hidden sections are drawn selected (`selectedKey`). */
  selected: string;
  /** Which sections are drawn folded (`foldKey`). */
  folded: string;
};

function draw(state: EditorState): Drawn {
  const spans = sectionsOf(state);
  const { runs } = state.field(runsField);
  const { today, noRefresh, plan } = state.facet(sectionDay);
  const replaced: Range<Decoration>[] = [];
  // On a week's plan a card whose id is a date is that day's.
  const planOf = (id: string) => (!plan ? null : !/^\d{4}-\d{2}-\d{2}$/.test(id) ? "ahead" : id === plan.today ? "today" : id < plan.today ? "past" : "ahead");
  const status = (span: SectionSpan) => {
    const run = span.first ? runs.get(span.fields.id) : undefined;
    if (running(state, span)) return t("writing…");
    if (run?.status === "error") return run.message;
    return span.fields.pending ? t("Didn't finish") : null;
  };
  const failed = (span: SectionSpan) => span.first && runs.get(span.fields.id)?.status === "error";
  const selected = selectedKey(state);
  const chips: Chip[] = [];
  const cards: Range<Decoration>[] = [];
  spans.forEach((span, index) => {
    if (!isHidden(state, span)) return;
    const body = state.doc.sliceString(span.barTo, span.textEnd);
    const chip = { title: span.title, color: cardColor(span.fields, planOf(span.fields.id), today), summary: checklistSummary(body), status: status(span), error: failed(span) };
    chips.push({ index, ...chip, selected: selected[index] === "1" });
    const { from, to } = hiddenRange(spans, index);
    replaced.push(Decoration.replace({ block: true }).range(from, to));
  });
  if (spans.length && !plan) {
    const row = new TopRowWidget(chips, chips.length < spans.length);
    replaced.push(Decoration.widget({ widget: row, block: true, side: -1 }).range(spans[0].from));
  }
  spans.forEach((span, index) => {
    const { fields } = span;
    if (isHidden(state, span)) return;
    const run = span.first ? runs.get(fields.id) : undefined;
    const writing = running(state, span);
    let action: "refresh" | "retry" | null = null;
    if (today && fields.plugin && span.first && !writing) {
      if (run?.status === "error") action = "retry";
      else if (!noRefresh.includes(fields.id)) action = "refresh";
    }
    const color = cardColor(fields, planOf(fields.id), today);
    // An empty section's card still has a row to write in (`emptyRow`).
    const row = writing ? null : emptyRow(state.doc, span);
    const alone = writing || (span.textEnd <= span.barTo && !row);
    if (row) cards.push(Decoration.line({ class: "cm-section-body cm-section-body-last", attributes: { style: `--swatch: ${color}` } }).range(row.from));
    // The week's own list is "Any day" on every week's page, whatever its heading in the file ("This week", which a page titled Next week made wrong: the developer, 2026-12-27).
    const bar = new BarWidget(fields, plan && fields.id === "week" ? t("Any day") : span.title, status(span), failed(span), action, selected[index] === "1", alone, planOf(fields.id), plan ? dayEmoji(fields.id, state.field(emojiField)) : null, today);
    replaced.push(Decoration.replace({ widget: bar, block: true }).range(span.from, span.barTo));
    const fold = writing ? null : foldOf(state, span);
    if (!writing) cardLines(state, span, color, cards, fold?.from ?? null);
    if (fold) replaced.push(Decoration.replace({ widget: new FoldWidget(fold.lines, fields.id, color), block: true }).range(fold.from, fold.to));

    if (writing) {
      // A run's text so far is drawn over the body. Before its first event,
      // a pending section shows the partial text it was written with.
      const shown = run?.status === "running" ? run.body : null;
      const partial = span.textEnd > span.barTo;
      if (shown === null && partial) return;
      const stream = new StreamWidget(shown ?? "", span.title, color);
      if (partial) replaced.push(Decoration.replace({ widget: stream, block: true }).range(span.barTo + 1, span.textEnd));
      else replaced.push(Decoration.widget({ widget: stream, block: true, side: 1 }).range(span.barTo));
    }
  });
  const last = spans[spans.length - 1];
  // Below the last card, which ends with its empty row when it has no text.
  const lastRow = last && !isHidden(state, last) && !running(state, last) ? emptyRow(state.doc, last) : null;
  const divider = last && !plan
    ? Decoration.set([Decoration.widget({ widget: new DividerWidget(), block: true, side: 2 }).range(lastRow?.to ?? last.textEnd)])
    : Decoration.none;
  return { replaced: Decoration.set(replaced, true), divider, cards: Decoration.set(cards, true), selected, folded: foldKey(state) };
}

// Block decorations (whole replaced lines) must come from a StateField, as
// for entry headers. The spans follow the document; the drawing also follows
// the runs.
const sectionsField = StateField.define<SectionSpan[]>({
  create: (state) => sectionSpans(state.doc),
  update: (value, tr) => (tr.docChanged ? sectionSpans(tr.state.doc) : value),
});

const drawnField = StateField.define<Drawn>({
  create: draw,
  update: (value, tr) =>
    tr.docChanged ||
    tr.state.field(runsField) !== tr.startState.field(runsField) ||
    tr.state.field(viewField) !== tr.startState.field(viewField) ||
    tr.state.field(emojiField) !== tr.startState.field(emojiField) ||
    tr.state.field(openedField) !== tr.startState.field(openedField) ||
    tr.state.facet(heldOpen) !== tr.startState.facet(heldOpen) ||
    (tr.selection && (selectedKey(tr.state) !== value.selected || foldKey(tr.state) !== value.folded))
      ? draw(tr.state)
      : value,
  provide: (field) => [
    EditorView.decorations.from(field, (value) => value.replaced),
    EditorView.decorations.from(field, (value) => value.divider),
    EditorView.decorations.from(field, (value) => value.cards),
    EditorView.atomicRanges.from(field, (value) => () => value.replaced),
  ],
});

/** The sections of the day in `state`. */
export function sectionsOf(state: EditorState): SectionSpan[] {
  return state.field(sectionsField);
}

/** The first section with `id`. */
function sectionById(state: EditorState, id: string): SectionSpan | undefined {
  return sectionsOf(state).find((s) => s.first && s.fields.id === id);
}

/**
 * Applies a `section-run` event to the editor. Events of runs older than
 * the newest seen are ignored, and so are results for a section that no
 * run here is writing (it was already filled when the day was created, or
 * the runner wrote it into the file); an error for one is only shown.
 */
export function applyRun(view: EditorView, event: SectionRun) {
  const { state } = view;
  const id = event.section_id;
  if (event.run_id < (state.field(runsField).latest.get(id) ?? 0)) return;
  const span = sectionById(state, id);
  if (!span) return;
  if (!running(state, span)) {
    // A run that couldn't start (an unknown tool) reports its error for a
    // section that was never pending: show it, leaving the text alone.
    if (event.kind === "error" && span.fields.plugin && state.facet(sectionDay).today) {
      const runId = event.run_id;
      view.dispatch({ effects: setRun.of({ id, runId, run: { runId, status: "error", body: "", message: event.message } }) });
    }
    return;
  }
  const own = state.field(runsField).runs.get(id);
  // A refresh takes the first run id it hears of after it started.
  if (own?.runId != null && own.runId !== event.run_id) return;
  const runId = event.run_id;

  if (event.kind === "progress") {
    view.dispatch({ effects: setRun.of({ id, runId, run: { runId, status: "running", body: event.body, message: "" } }) });
    return;
  }
  const { from, to } = contentRange(state.doc, span);
  const fields = { ...span.fields, pending: false };
  let content: string | null = null;
  if (event.kind === "done") {
    Object.assign(fields, { filled: stampAt(new Date(), state.facet(fileDate)), edited: null });
    content = event.body;
  } else if (span.fields.pending) {
    // A failed first run leaves the section empty; a failed refresh keeps
    // the old text, which was never replaced.
    content = "";
  }
  const markerLine = state.doc.lineAt(span.from);
  const changes = [{ from: markerLine.from, to: markerLine.to, insert: sectionMarkerLine(fields) }];
  if (content !== null) {
    // The bar on the file's last line: the body needs a line of its own.
    // Elsewhere it ends in a line break, since a marker may follow directly.
    const insert =
      from === span.barTo && content ? "\n" + content.replace(/\n$/, "") : content && !content.endsWith("\n") ? content + "\n" : content;
    changes.push({ from, to, insert });
  }
  const run: Run | null = event.kind === "error" ? { runId, status: "error", body: "", message: event.message } : null;
  view.dispatch({
    changes,
    effects: setRun.of({ id, runId, run }),
    // Not an undo step and not the user's edit: the refresh question was the safeguard.
    annotations: Transaction.addToHistory.of(false),
  });
}

/**
 * Marks the section `id` as being refreshed, before the run is started: its
 * text is drawn over by the new run's output as it comes, and the first run
 * id heard of is taken as the refresh's own (a quick tool can finish
 * before the command that started it returns).
 */
export function beginRefresh(view: EditorView, id: string) {
  view.dispatch({ effects: setRun.of({ id, run: { runId: null, status: "running", body: "", message: "" } }) });
}

/** Shows an error on the section's bar (a refresh that couldn't start). */
export function showRunError(view: EditorView, id: string, message: string) {
  view.dispatch({ effects: setRun.of({ id, run: { runId: null, status: "error", body: "", message } }) });
}

/** What the bar of section `id` needs to ask before a refresh, if anything. */
export function refreshQuestion(state: EditorState, id: string): string | null {
  const span = sectionById(state, id);
  if (!span?.fields.edited) return null;
  const [day, time] = span.fields.edited.includes(" ") ? span.fields.edited.split(" ") : [null, span.fields.edited];
  return day ? t("You edited {title} at {time} on {day}. Replace it with a new one?", { title: span.title, time, day }) : t("You edited {title} at {time}. Replace it with a new one?", { title: span.title, time });
}

// The body of a section a tool is writing (the lines it will replace)
// can't be edited: user changes that touch it are dropped. Blank lines
// after it stay free, so the log can be written below the last section
// meanwhile. Undo and redo aren't the user's typing.
const runningGuard = EditorState.transactionFilter.of((tr) => {
  if (!tr.docChanged || !tr.annotation(Transaction.userEvent) || tr.isUserEvent("undo") || tr.isUserEvent("redo")) return tr;
  const busy = sectionsOf(tr.startState).filter((span) => span.textEnd > span.barTo && running(tr.startState, span));
  let blocked = false;
  tr.changes.iterChangedRanges((fromA, toA) => {
    if (busy.some((span) => fromA <= span.textEnd && toA > span.barTo)) blocked = true;
  });
  return blocked ? [] : tr;
});

// An emptied section starts again as its template starts it: a deletion
// that leaves a section's body blank puts the template's text for it there
// (`SectionDay.starts`: `- [ ] ` under Today and This week in the starter),
// with the cursor at its end. Deleting every item of This week left a blank
// line with no box to fill (the developer, 2026-12-19: "the plugin's
// template has one empty checkbox always. The initial must follow that").
// So the box of an empty checklist can't be deleted: the section is at its
// start. A section the template gives no text keeps its empty row
// (`emptyRow`). It joins the deletion, so Ctrl+Z takes back both. Before the
// guards in `sections`, so it runs after them: a deletion they refuse is
// dropped whole.
const refill = EditorState.transactionFilter.of((tr) => {
  if (!tr.docChanged || !tr.isUserEvent("delete")) return tr;
  const start = tr.startState;
  const starts = start.facet(sectionDay).starts;
  if (!starts) return tr;
  const doc = tr.newDoc;
  for (const span of sectionsOf(start)) {
    const text = span.first ? starts[span.fields.id] : undefined;
    if (!text || span.textEnd <= span.barTo || tr.changes.touchesRange(span.from, span.barTo)) continue;
    const bar = tr.changes.mapPos(span.barTo, -1);
    if (doc.sliceString(bar, tr.changes.mapPos(span.end, 1)).trim() !== "") continue;
    // The line under the bar; a bar that now ends the file gets one.
    const line = bar < doc.length ? doc.lineAt(bar + 1) : null;
    const change = line ? { from: line.from, to: line.to, insert: text } : { from: bar, insert: "\n" + text };
    const anchor = (line ? line.from : bar + 1) + text.length;
    return [tr, { changes: change, selection: { anchor }, sequential: true }];
  }
  return tr;
});

/** A tool section's body and `edited` before its first stamp in this session; `pos` is its marker's start. */
type Baseline = { pos: number; body: string; edited: string | null };

const addBaseline = StateEffect.define<Baseline>();
const dropBaseline = StateEffect.define<number>();

/**
 * Baselines of the sections stamped in this session, following the
 * document, as entries.ts keeps them for entries; dropped with their
 * marker, and when a run writes the section anew.
 */
const baselines = StateField.define<Baseline[]>({
  create: () => [],
  update: (value, tr) => {
    let next = value;
    if (tr.docChanged) {
      next = value.flatMap((b) => {
        // Restamping replaces the marker line, so it is checked for, not tracked.
        const pos = tr.changes.mapPos(b.pos, -1);
        const line = tr.newDoc.lineAt(pos);
        return line.from === pos && parseSectionMarker(line.text) ? [{ ...b, pos }] : [];
      });
    }
    for (const e of tr.effects) {
      if (e.is(addBaseline)) next = [...next.filter((b) => b.pos !== e.value.pos), e.value];
      if (e.is(dropBaseline)) next = next.filter((b) => b.pos !== e.value);
      // A run's text replaces the body: the text before it is gone.
      if (e.is(setRun) && tr.docChanged) {
        const span = sectionSpans(tr.newDoc).find((s) => s.first && s.fields.id === e.value.id);
        if (span) next = next.filter((b) => b.pos !== span.from);
      }
    }
    return next;
  },
});

// Edit stamps for tool sections: a user change that adds or removes text
// in a tool section's body sets `edited` to now, as for entries, so a
// refresh asks before replacing it. Plain sections aren't stamped: nothing
// refreshes them. The marker change joins the edit, so Ctrl+Z takes back
// both. As for entries, an edit that brings the body back to what it was
// before its first stamp in this session (spaces and tabs aside) puts back
// the stamp it had then (`baselines`).
const stamp = Prec.highest(
  EditorState.transactionFilter.of((tr) => {
    if (!tr.docChanged || !tr.annotation(Transaction.userEvent) || tr.isUserEvent("undo") || tr.isUserEvent("redo")) return tr;
    const start = tr.startState;
    const spans = sectionsOf(start).filter((span) => span.fields.plugin);
    if (spans.length === 0) return tr;
    const edited = stampAt(new Date(), start.facet(fileDate));
    const touched = new Set<SectionSpan>();
    tr.changes.iterChanges((fromA, toA, _fromB, _toB, inserted) => {
      if (!isEdit(inserted.toString()) && !isEdit(start.sliceDoc(fromA, toA))) return;
      for (const span of spans) {
        // Text inserted right before the next section still ends this one.
        const inBody = fromA < span.end || (fromA === span.end && fromA === toA);
        if (inBody && toA > span.barTo) touched.add(span);
      }
    });
    const changes = [];
    const effects: StateEffect<unknown>[] = [];
    const known = start.field(baselines);
    for (const span of touched) {
      // A marker removed or changed by this edit is left alone.
      if (tr.changes.touchesRange(span.from, span.barTo)) continue;
      const line = start.doc.lineAt(span.from);
      const pos = tr.changes.mapPos(line.from);
      const marker = (stamp: string | null) => ({ from: pos, to: tr.changes.mapPos(line.to), insert: sectionMarkerLine({ ...span.fields, edited: stamp }) });
      const base = known.find((b) => b.pos === span.from);
      const body = tr.newDoc.sliceString(tr.changes.mapPos(span.barTo, -1), tr.changes.mapPos(span.end, 1));
      if (base && sameText(body, base.body)) {
        // Back to the text before the first stamp: back to its stamp.
        effects.push(dropBaseline.of(pos), dropHeldStamp.of(pos));
        if (span.fields.edited !== base.edited) changes.push(marker(base.edited));
        continue;
      }
      if (span.fields.edited === edited) continue;
      changes.push(marker(edited));
      if (!base) effects.push(addBaseline.of({ pos, body: start.sliceDoc(span.barTo, span.end), edited: span.fields.edited }));
    }
    return withStamps(tr, changes, effects);
  }),
);

// A hidden section is guarded together with the bar after it (or to its
// end, when it is the last): typing where it was goes above it or below the
// next bar, never into the hidden text. An approved suggestion
// (`input.conflict`, conflicts.ts) may change a hidden section's body: it was
// shown as a diff and approved, and dropping it lost the text (the developer,
// 2026-11-11: an approved weekly todo vanished while the section was hidden).
const guard = protectHeaders((state, tr) => {
  const spans = sectionsOf(state);
  const guarded: { from: number; to: number }[] = [];
  let hiddenFrom: number | null = null;
  const approved = tr.isUserEvent("input.conflict");
  spans.forEach((span, i) => {
    if (!approved && isHidden(state, span)) {
      hiddenFrom ??= span.from;
      if (i === spans.length - 1) guarded.push({ from: hiddenFrom, to: hiddenRange(spans, i).to });
      return;
    }
    guarded.push({ from: hiddenFrom ?? span.from, to: span.barTo });
    hiddenFrom = null;
  });
  return guarded;
});

// Copy, cut and drag leave out section marker lines, as entries.ts does
// with entry markers: a bar's heading line stays, as its title.
const readableCopy = EditorView.clipboardOutputFilter.of((text) =>
  text
    .split("\n")
    .filter((line) => !(line.startsWith("<!-- section ") && parseSectionMarker(line)))
    .join("\n"),
);

/**
 * On a week's plan the cursor never rests on a card's bar. There it was drawn
 * as a line as tall as the bar and the gap above it, at the card's left edge
 * (the developer, 2026-12-27: "What's that vertical line"). A click in the
 * gap, or an arrow onto the bar, goes on to the end of the card's first row; coming
 * back up from that row, to the end of the card before.
 */
/** The end of the first row of the card `span`: after its words, where the cursor shows the row as it is drawn and not its `- [ ]`. */
const firstRowEnd = (doc: Text, span: SectionSpan) => (span.barTo < doc.length ? doc.lineAt(span.barTo + 1).to : doc.length);

/** Where the cursor is as a week's plan opens: the end of the first card's first row, not its bar (`planCursor`). */
export function planStart(text: string): number {
  const doc = Text.of(text.split(/\r\n?|\n/));
  const first = sectionSpans(doc)[0];
  return first && first.from === 0 ? firstRowEnd(doc, first) : 0;
}

const planCursor = EditorState.transactionFilter.of((tr) => {
  if (!tr.startState.facet(sectionDay).plan || !(tr.selection || tr.docChanged)) return tr;
  const selection = tr.newSelection;
  if (selection.ranges.length !== 1) return tr;
  const { anchor, head, empty } = selection.main;
  const span = (tr.docChanged ? sectionSpans(tr.newDoc) : sectionsOf(tr.startState)).find((s) => head >= s.from && head <= s.barTo);
  if (!span) return tr;
  // A selection's moving end is drawn as a cursor too: dragged or extended onto a bar, it goes on in
  // the way it was going, over the bar into the card or back to the end of the card before.
  const back = (empty ? tr.changes.mapPos(tr.startState.selection.main.head) > head : anchor > head) && span.from > 0;
  const to = back ? span.from - 1 : firstRowEnd(tr.newDoc, span);
  return [tr, { selection: empty ? { anchor: to } : { anchor, head: to }, sequential: true }];
});

/**
 * On a day the cursor on a section's bar isn't drawn. A day opens with it at
 * the text's start, which is the first section's bar, and there it was a line
 * as tall as the bar at the card's left edge, as on a week's plan before
 * `planCursor` (the developer, 2026-12-28: "Why does this cursor line
 * appear?"). It stays where it is, not moved into the card as on a plan: in a
 * section's body it would open a folded section each time a day opens. Typing
 * there still goes to a line of its own above the section (`guard`), and the
 * cursor shows again in that line. A hidden section's place is a bar's too.
 */
export function cursorOnBar(state: EditorState): boolean {
  if (state.facet(sectionDay).plan) return false;
  const { head } = state.selection.main;
  const spans = sectionsOf(state);
  return spans.some((span, i) => head >= span.from && (isHidden(state, span) ? head < hiddenRange(spans, i).to : head <= span.barTo));
}

/** `Editor.tsx` hides the drawn cursor under this class. */
const barCursor = EditorView.editorAttributes.of((view) => (cursorOnBar(view.state) ? { class: "cm-cursor-on-bar" } : null));

export const sections: Extension = [viewField, emojiField, planCursor, barCursor, openedField, sectionsField, runsField, drawnField, refill, guard, runningGuard, stamp, baselines, heldStamps, readableCopy];
