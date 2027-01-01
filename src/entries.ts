import { onScrolled, scrollerOf } from "./flow";
import {
  Annotation,
  EditorSelection,
  EditorState,
  Facet,
  MapMode,
  type Extension,
  type Line,
  Prec,
  type Range,
  RangeSetBuilder,
  StateEffect,
  StateField,
  type Text,
  Transaction,
  type TransactionSpec,
} from "@codemirror/state";
import { type Command, Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate, WidgetType, keymap } from "@codemirror/view";
import { isPhone } from "./device";
import { keysHere } from "./keys";
import { ask } from "./dialog";
import { saysYear } from "./daytitle";
import { locale, t, tc } from "./i18n";
import { answerSources, sourcesEnding, sourcesOpen, toggleSources } from "./answersources";
import { clockFacet, clockTime } from "./clock";
import { isMailWord } from "./maildraft";
import { isPlanWord } from "./workflow";

// Shows a day log (see "Day log format" in docs/areas/day-log.md) as entries:
// each `<!-- entry ... -->` marker line is drawn as a quiet header instead of
// its raw text. The document is untouched; this is display plus a guard
// against edits that would break a marker.
//
// A reply (`<!-- reply ... -->`, the same grammar) belongs to the entry
// above it: its thread (docs/epics/done/threads.md). Replies are written in the
// thread's view, the same editor with the rest of the day hidden.
//
// `parseMarker` mirrors `parse_marker` and `parse_reply_marker` in
// core/src/daylog.rs, which are the reference. It runs here because the
// headers follow typing live.

export type MarkerKind = "entry" | "reply";
export type Marker = { kind: MarkerKind; created: string; edited: string | null; rest: string };

/** Whether `line` starts like a marker line: a cheap test before `parseMarker`. */
const markerStart = (line: string) => line.startsWith("<!-- entry ") || line.startsWith("<!-- reply ");

/**
 * An entry or reply marker line. Whether a reply marker counts depends on
 * where it is (only after the first entry); `markerSpans` decides that.
 */
export function parseMarker(line: string): Marker | null {
  const trimmed = line.trimEnd();
  // The length check keeps prefix and suffix from sharing the space in "<!-- entry -->".
  if (trimmed.length < "<!-- entry  -->".length) return null;
  if (!markerStart(trimmed) || !trimmed.endsWith(" -->")) return null;
  const kind: MarkerKind = trimmed.startsWith("<!-- entry ") ? "entry" : "reply";
  const inner = trimmed.slice("<!-- entry ".length, -" -->".length);
  if (inner.includes("--")) return null;
  const createdStamp = splitStamp(inner);
  if (!createdStamp) return null;
  let [created, rest] = createdStamp;
  let edited: string | null = null;
  const [word, after] = splitWord(rest);
  if (word === "edited") {
    const editedStamp = splitStamp(after);
    if (!editedStamp) return null;
    [edited, rest] = editedStamp;
  }
  return { kind, created, edited, rest };
}

/** Splits `[YYYY-MM-DD ]HH:MM` off the start of `s`; `stamp` in daylog.rs. */
export function splitStamp(s: string): [string, string] | null {
  const [first, afterFirst] = splitWord(s);
  if (isTime(first)) return [first, afterFirst];
  const [second, afterSecond] = splitWord(afterFirst);
  if (!isDate(first) || !isTime(second)) return null;
  return [`${first} ${second}`, afterSecond];
}

export function splitWord(s: string): [string, string] {
  const i = s.indexOf(" ");
  return i < 0 ? [s, ""] : [s.slice(0, i), s.slice(i + 1)];
}

function isTime(s: string): boolean {
  return /^([01][0-9]|2[0-3]):[0-5][0-9]$/.test(s);
}

function isDate(s: string): boolean {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(s)) return false;
  const [y, m, d] = s.split("-").map(Number);
  const date = new Date(Date.UTC(y, m - 1, d));
  return date.getUTCFullYear() === y && date.getUTCMonth() === m - 1 && date.getUTCDate() === d;
}

/** Document positions of a marker line, without its line break. */
export type Span = { from: number; to: number; marker: Marker };

/** Entry and reply markers; a reply marker before the first entry is text. */
function markerSpans(doc: Text): Span[] {
  const spans: Span[] = [];
  for (let n = 1; n <= doc.lines; n++) {
    const line = doc.line(n);
    // Cheap prefix test first; most lines are prose.
    if (!markerStart(line.text)) continue;
    const marker = parseMarker(line.text);
    if (marker && (marker.kind === "entry" || spans.length > 0)) spans.push({ from: line.from, to: line.to, marker });
  }
  return spans;
}

/** The entries' spans, without the replies'. */
const entrySpans = (spans: Span[]) => spans.filter((s) => s.marker.kind === "entry");

/** Where the entry whose marker starts at `from` ends, its thread included: the next entry's marker, or the end. */
function entryEnd(spans: Span[], from: number, docLength: number): number {
  return spans.find((s) => s.from > from && s.marker.kind === "entry")?.from ?? docLength;
}

/** The day's addenda, each its entry's marker start to the end of its thread; usually one, the last. */
export function addendumRanges(state: EditorState): { from: number; to: number }[] {
  const spans = state.field(markers, false)?.spans ?? [];
  return spans.filter((s) => s.marker.kind === "entry" && isAddendum(s.marker.rest)).map((s) => ({ from: s.from, to: entryEnd(spans, s.from, state.doc.length) }));
}

/** Whether `pos` is in an addendum's thread (its marker line to the end of its last reply). */
export function inAddendum(state: EditorState, pos: number): boolean {
  return addendumRanges(state).some((r) => pos >= r.from && pos <= r.to);
}

/** Whether the thread open in the editor's view is an addendum's: new replies start there on a past day. */
export function addendumOpen(state: EditorState): boolean {
  const thread = state.field(threadField, false);
  if (!thread) return false;
  const marker = parseMarker(state.doc.lineAt(thread.pos).text);
  return !!marker && marker.kind === "entry" && isAddendum(marker.rest);
}

/** `23:56`, or `2026-10-16 23:56` as `23:56, Oct 16`; on the 12-hour clock `11:56 pm` (clock.ts). */
function stampText(stamp: string): string {
  const [date, time] = stamp.split(" ");
  if (!time) return clockTime(stamp);
  const [y, m, d] = date.split("-").map(Number);
  const day = new Date(y, m - 1, d).toLocaleDateString(locale(), { month: "short", day: "numeric" });
  return `${clockTime(time)}, ${day}`;
}

/** Lucide's "trash-2", drawn at the header's text size. */
const TRASH =
  '<svg viewBox="0 0 24 24" width="1em" height="1em" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"/><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/><line x1="10" x2="10" y1="11" y2="17"/><line x1="14" x2="14" y1="11" y2="17"/></svg>';

/** Lucide's "pencil", drawn at the header's text size. */
const PENCIL =
  '<svg viewBox="0 0 24 24" width="1em" height="1em" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21.17 6.81a1 1 0 0 0-3.99-3.99L3.84 16.17a2 2 0 0 0-.5.83l-1.32 4.35a.5.5 0 0 0 .62.62l4.35-1.32a2 2 0 0 0 .83-.5z"/></svg>';

/** Lucide's "chevron-down" and "chevron-right", drawn at the header's text size. */
const CHEVRON_DOWN =
  '<svg viewBox="0 0 24 24" width="1em" height="1em" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>';
const CHEVRON_RIGHT =
  '<svg viewBox="0 0 24 24" width="1em" height="1em" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>';

/** The word in an entry's marker that folds its thread (the developer, 2026-11-06). */
const FOLDED = "folded";

/** Whether a marker's rest has `folded`: its thread shows as one line. */
export const isFolded = (rest: string) => rest.split(" ").includes(FOLDED);

/**
 * The word in an entry's marker that keeps its thread out of routing to
 * notes (TOP-11, "Don't route this thread"): the pod's router skips it.
 * It says "topics", as notes were called until 2026-11-28: it is written
 * in my day files, which the app doesn't rewrite for a word of its own.
 */
const NOTOPICS = "notopics";

/** Whether a marker's rest has `notopics`. */
export const isNoTopics = (rest: string) => rest.split(" ").includes(NOTOPICS);

/**
 * The word that marked a post done, by a round check at its header's end,
 * until 2026-12-13 (the developer: not used in days). Older days still
 * have it in their markers: the header leaves it out, and it means nothing.
 */
const CHECKED = "checked";

/**
 * The word in a post's marker that makes the whole post a request to the
 * agent, no trigger in its text (`requests::ASK` in the core): the header's
 * sparkle writes it (`askNow`), and the Ask row comes under the post as it
 * does for a trigger (send.ts).
 */
const ASK = "ask";

/**
 * The word in the marker of a past day's addendum (epic past-days.md): one
 * more thread at the end of the day, open to writing on any later day.
 */
export const ADDENDUM = "addendum";

/** Whether a marker's rest marks the day's addendum. */
export const isAddendum = (rest: string) => rest.split(" ").includes(ADDENDUM);

/** The word in an entry's marker for a reminder come due, posted by the pod (`due.rs`). */
const REMINDER = "reminder";

/** The word that holds a reminder's time in its marker: `due=2026-11-21T09:00` (core/src/remind.rs). */
const DUE = "due=";

/** Whether a marker's rest marks a reminder come due. */
export const isReminder = (rest: string) => rest.split(" ").includes(REMINDER);

/**
 * The word in the marker of an agent's post I haven't seen yet (agent jobs
 * epic, JOB-6): written by the pod with the post, drawn with an accent dot,
 * and taken out once the post has been on screen a moment (`seenNew`), so
 * a reply read on one device isn't new on the others.
 */
const NEW = "new";

/** Whether a marker's rest marks a post not seen yet. */
export const isNew = (rest: string) => rest.split(" ").includes(NEW);

/** How long a new post stays on screen before it counts as seen. */
export const SEEN_AFTER_MS = 1500;

/**
 * What a research's answer says of itself in its marker (`sources=12
 * took=18s`, `researched` in core/src/requests.rs): the pages it read and
 * the seconds it took, drawn as a muted label at the answer's end; `null`
 * for any other post.
 */
export function researchOf(rest: string): { sources: number; seconds: number | null } | null {
  const sources = /(?:^| )sources=(\d+)(?: |$)/.exec(rest);
  const took = /(?:^| )took=(\d+)s(?: |$)/.exec(rest);
  // Pages read without a research carry no time (`read_pages` in the core).
  return sources ? { sources: Number(sources[1]), seconds: took ? Number(took[1]) : null } : null;
}

/** Whether a marker's word is one of a research's (`researchOf`). */
const isResearchWord = (word: string) => /^(sources=\d+|took=\d+s)$/.test(word);

/**
 * The label at the end of an answer from the web: "12 sources · 18 s", or
 * "3 sources" without a research. With the pages listed under the answer
 * (`list`, the start of their `<!-- sources -->` line: answersources.ts) it
 * is the control that unfolds and folds them.
 */
class ResearchWidget extends WidgetType {
  constructor(
    readonly sources: number,
    readonly seconds: number | null,
    readonly list: number | null,
    readonly open: boolean,
  ) {
    super();
  }

  eq(other: ResearchWidget) {
    return other.sources === this.sources && other.seconds === this.seconds && other.list === this.list && other.open === this.open;
  }

  toDOM(view: EditorView) {
    const { list } = this;
    // A span, not a button: it goes to a row of its own by a line break of its own (Editor.tsx), which a button's box can't.
    const el = document.createElement("span");
    if (list !== null) el.setAttribute("role", "button");
    el.className = list === null ? "cm-research-note" : `cm-research-note cm-research-list${this.open ? " cm-research-list-open" : ""}`;
    const count = this.sources === 1 ? t("1 source") : t("{n} sources", { n: this.sources });
    el.textContent = this.seconds === null ? count : t("{count} · {seconds} s", { count, seconds: this.seconds });
    const read = this.sources === 1 ? t("Read 1 page on the web") : t("Read {n} pages on the web", { n: this.sources });
    const what = this.seconds === null ? read : t("{read}; answered in {seconds} seconds", { read, seconds: this.seconds });
    el.title = list === null ? what : this.open ? t("{what}. Hide them", { what }) : t("{what}. Show them", { what });
    if (list !== null) {
      // The cursor stays where it is; the click alone acts.
      el.onmousedown = (e) => e.preventDefault();
      el.onclick = () => view.dispatch({ effects: toggleSources.of(list) });
    }
    return el;
  }

  ignoreEvent() {
    return this.list !== null;
  }
}

/** The word in a post's marker for the answer to one of the agent's jobs (`jobs.rs` on the pod). */
const JOB = "job";

/** Whether a marker's rest marks a job's answer. */
export const isJob = (rest: string) => rest.split(" ").includes(JOB);

/** Lucide's "calendar-clock", drawn at the header's text size. */
const CALENDAR_CLOCK =
  '<svg viewBox="0 0 24 24" width="1.05em" height="1.05em" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 7.5V6a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h3.5"/><path d="M16 2v4"/><path d="M8 2v4"/><path d="M3 10h5"/><path d="M17.5 17.5 16 16.3V14"/><circle cx="16" cy="16" r="6"/></svg>';

/** Lucide's "bell", drawn at the header's text size. */
/** Lucide's "sticky-note", for a past day's addendum (the header's icon in App is the same). */
const STICKY_NOTE =
  '<svg viewBox="0 0 24 24" width="1.05em" height="1.05em" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 9a2.4 2.4 0 0 0-.706-1.706l-3.588-3.588A2.4 2.4 0 0 0 15 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2z"/><path d="M15 3v5a1 1 0 0 0 1 1h5"/></svg>';

const BELL =
  '<svg viewBox="0 0 24 24" width="1.1em" height="1.1em" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10.268 21a2 2 0 0 0 3.464 0"/><path d="M3.262 15.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673C19.41 13.956 18 12.499 18 8A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326"/></svg>';

/** Lucide's "sparkles", drawn at the header's text size: asking the agent with this post (markup.ts draws the same for a trigger). */
const SPARKLES =
  '<svg viewBox="0 0 24 24" width="1.1em" height="1.1em" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/><path d="M20 3v4"/><path d="M22 5h-4"/></svg>';

/**
 * A header's sparkle: none; one to press (a post of mine in a thread the
 * agent hasn't answered in); one pressed, which stays in sight, muted, while
 * its post waits for Ask or for its answer; or the one mark of a thread the
 * agent has answered in, on the thread's first log, lit and not to press.
 */
type Asks = "no" | "can" | "pressed" | "lit";

/** Who wrote an entry or reply, if not me. */
type Author = { id: string; name: string; agent: boolean };

class HeaderWidget extends WidgetType {
  readonly marker: Marker;
  /** The edit time to show (`shownEdit`), or `null`. */
  readonly edited: string | null;
  /** Inside a selection: drawn selected, since copying or deleting it takes the header along. */
  readonly selected: boolean;
  /** An entry emptied while it has replies (THR-3): it stays, and its header says so. Drawn only. */
  readonly deleted: boolean;
  /** Who wrote it, if not me (`by <id>` in the marker): shown by name. */
  readonly author: Author | null;
  /** An entry's replies: with any, its header can fold the thread. */
  readonly replies: number;
  /** The notes the entry is in: a dot in each one's colour. */
  readonly dots: NoteDot[];
  /**
   * Nothing written under it yet, and no replies: there is nothing to
   * delete, so no trash (the developer, 2026-11-15, on a reply just started).
   */
  readonly empty: boolean;
  /**
   * An entry after the day's first: a muted rule above it, since an entry
   * and its thread usually hold one idea (the developer, 2026-11-22).
   */
  readonly ruled: boolean;
  /** Its sparkle (`asksOf`). */
  readonly asks: Asks;
  /** The agent's name as the sparkle says it: a name that comes or changes draws the header again. */
  readonly asksWhom: string | null;
  /** The clock it was drawn with (clock.ts): a change draws it again. */
  readonly clock = clockTime("13:00");
  constructor(marker: Marker, edited: string | null, selected: boolean, deleted = false, author: Author | null = null, replies = 0, dots: NoteDot[] = [], empty = false, ruled = false, asks: Asks = "no", asksWhom: string | null = null) {
    super();
    this.asks = asks;
    this.asksWhom = asks === "no" ? null : asksWhom;
    this.ruled = ruled;
    this.dots = dots;
    this.empty = empty;
    this.marker = marker;
    this.edited = edited;
    this.selected = selected;
    this.deleted = deleted;
    this.author = author;
    this.replies = replies;
  }

  eq(other: HeaderWidget) {
    return this.empty === other.empty && this.same(other);
  }

  /**
   * The first letter under a header, or the last one gone, changes only
   * `empty`: the header drawn stays, with or without its trash (a class),
   * so nothing is redrawn beside a word being composed on a phone.
   */
  updateDOM(dom: HTMLElement, _view: EditorView, from?: WidgetType) {
    if (!(from instanceof HeaderWidget) || !this.same(from)) return false;
    dom.classList.toggle("cm-post-empty", this.empty);
    return true;
  }

  /** Whether `other` draws the same header, `empty` aside. */
  same(other: HeaderWidget) {
    const a = this.marker;
    const b = other.marker;
    return (
      a.kind === b.kind &&
      a.created === b.created &&
      this.edited === other.edited &&
      a.rest === b.rest &&
      this.selected === other.selected &&
      this.deleted === other.deleted &&
      this.author?.name === other.author?.name &&
      this.replies === other.replies &&
      this.asks === other.asks &&
      this.asksWhom === other.asksWhom &&
      this.ruled === other.ruled &&
      this.clock === other.clock &&
      this.dots.map((d) => `${d.note}:${d.color}`).join() === other.dots.map((d) => `${d.note}:${d.color}`).join()
    );
  }

  toDOM(view: EditorView) {
    const el = document.createElement("div");
    el.className = ["cm-entry-header", this.marker.kind === "reply" && "cm-reply-header", this.author?.agent && "cm-agent-header", this.ruled && "cm-entry-ruled", this.selected && "cm-selected"]
      .filter(Boolean)
      .join(" ");
    // Not seen yet (JOB-6): an accent dot before the name.
    if (isNew(this.marker.rest)) {
      el.classList.add("cm-new-post");
      const dot = el.appendChild(document.createElement("span"));
      dot.className = "cm-new-dot";
      dot.title = t("New");
      dot.setAttribute("aria-label", t("New"));
    }
    if (this.author) {
      const name = el.appendChild(document.createElement("span"));
      name.className = "cm-entry-author";
      name.textContent = this.author.name;
    }
    // A reminder come due, posted by the pod (REM-5): a bell and the word,
    // so it reads as a reminder at a glance (the developer, 2026-11-06).
    if (isReminder(this.marker.rest)) {
      el.classList.add("cm-reminder-header");
      const tag = el.appendChild(document.createElement("span"));
      tag.className = "cm-reminder-tag";
      tag.innerHTML = `${BELL}<span>${t("Reminder")}</span>`;
    }
    // A past day's addendum (past-days epic, PD-4): the note and the word,
    // so it reads as written later, looking back.
    if (this.marker.kind === "entry" && isAddendum(this.marker.rest)) {
      el.classList.add("cm-addendum-header");
      const tag = el.appendChild(document.createElement("span"));
      tag.className = "cm-addendum-tag";
      tag.innerHTML = `${STICKY_NOTE}<span>${tc("Later", "added to a day afterwards")}</span>`;
    }
    // The answer to one of the agent's jobs, posted at its time (agent jobs
    // epic, JOB-4): a small muted tag, so it reads as something it was asked
    // to do earlier.
    if (isJob(this.marker.rest)) {
      const tag = el.appendChild(document.createElement("span"));
      tag.className = "cm-job-tag";
      tag.title = t("A job the agent was given earlier");
      tag.innerHTML = `${CALENDAR_CLOCK}<span>${t("Job")}</span>`;
    }
    const time = el.appendChild(document.createElement("span"));
    time.className = "cm-entry-time";
    time.textContent = stampText(this.marker.created);
    // An entry's time folds its thread (its chevron did too, until 2026-12-13): a tap meant for
    // the header's buttons landed there and opened the entry to edit (the
    // developer, 2026-11-06).
    if (this.marker.kind === "entry" && this.replies > 0 && !view.state.readOnly) {
      time.classList.add("cm-entry-time-fold");
      time.title = isFolded(this.marker.rest) ? t("Unfold the thread") : t("Fold the thread");
      time.addEventListener("mousedown", (e) => {
        e.preventDefault();
        e.stopPropagation();
      });
      time.addEventListener("click", (e) => {
        e.preventDefault();
        e.stopPropagation();
        const span = spanOfHeader(view, el);
        if (span) toggleFold(view, span.from);
      });
    }
    // The notes it is in (TOP-2): a "T" in each one's colour, the note's
    // name in its tooltip, a click opening it (the developer, 2026-11-07:
    // a mark, as the phone's header has no room for a name).
    if (this.dots.length) {
      const dots = el.appendChild(document.createElement("span"));
      dots.className = "cm-note-dots";
      for (const dot of this.dots) {
        const button = dots.appendChild(document.createElement("button"));
        button.className = "cm-note-dot";
        button.title = dot.title || dot.note;
        button.setAttribute("aria-label", t("In the note {note}", { note: dot.title || dot.note }));
        // An "N" in the note's colour (a "T" until one kind of note, 2026-11-28; the developer,
        // 2026-11-07: a letter rather than a dot).
        button.textContent = "N";
        button.style.color = `var(--color-section-${dot.color ?? "neutral"})`;
        button.addEventListener("mousedown", (e) => {
          e.preventDefault();
          e.stopPropagation();
        });
        // Held on a phone, right-clicked on the desktop: its menu, with the
        // note's name and Take out (TOP-2, TOP-3); a tap opens the note.
        let held = false;
        let timer = 0;
        const menu = () => view.state.facet(noteDotMenuFacet)?.(dot.note, this.marker.created, button.getBoundingClientRect());
        button.addEventListener("pointerdown", () => {
          held = false;
          window.clearTimeout(timer);
          timer = window.setTimeout(() => {
            held = true;
            menu();
          }, HOLD_MS);
        });
        for (const end of ["pointerup", "pointerleave", "pointercancel"]) button.addEventListener(end, () => window.clearTimeout(timer));
        button.addEventListener("contextmenu", (e) => {
          e.preventDefault();
          e.stopPropagation();
          window.clearTimeout(timer);
          if (!held) menu();
          held = true;
        });
        button.addEventListener("click", (e) => {
          e.preventDefault();
          e.stopPropagation();
          if (held) {
            held = false;
            return;
          }
          view.state.facet(openNoteFacet)?.(dot.note);
        });
      }
    }
    // An edit shows as a small pencil, its time in the tooltip: a second
    // time on every header crowded the log.
    if (this.edited) {
      const edited = el.appendChild(document.createElement("span"));
      edited.className = "cm-entry-edited";
      edited.title = t("Edited {time}", { time: stampText(this.edited) });
      edited.setAttribute("aria-label", edited.title);
      edited.innerHTML = PENCIL;
    }
    // The rest without `by <id>` and its quoted name, which the name stands for.
    // And without `sent` and `done`, which are for the agent: a request sent
    // (send.ts), and one it answered by a suggestion alone; nor `folded`,
    // which the chevron shows.
    const named = this.author ? this.marker.rest.replace(new RegExp(`(^| )by ${this.author.id}( "[^"]+")?( |$)`), " ").trim() : this.marker.rest;
    // Nor a workflow plan's words (WF-4): its checklist and buttons say them.
    // Nor a reminder's time (`due=…`, core/src/remind.rs), which names the
    // entry for its writers: the header's own time says when it came due.
    const rest = named.split(" ").filter((w) => w && w !== "sent" && w !== "done" && w !== FOLDED && w !== CHECKED && w !== ASK && w !== REMINDER && w !== JOB && w !== NEW && w !== ADDENDUM && w !== "note" && !w.startsWith(DUE) && !isPlanWord(w) && !isMailWord(w) && !isResearchWord(w)).join(" ");
    const extra = [rest, this.deleted && t("Deleted")].filter(Boolean);
    if (extra.length) {
      const meta = el.appendChild(document.createElement("span"));
      meta.className = "cm-entry-meta";
      meta.textContent = extra.join(" · ");
    }
    // Its notes (TOP-1 to TOP-3): Route now, Add to…, Start a note from
    // this. In the log's header, not the editing bars, which are for text
    // (the developer, 2026-11-07); an entry's only, on a day.
    const notesMenu = view.state.facet(entryNotesFacet);
    // The sparkle before the →N: lit, it stays in sight while the →N is unseen until hover,
    // and after it stood past a hole (the developer's screenshot, 2026-12-13).
    if (this.asks === "lit") el.appendChild(litMark(view));
    // Not on an addendum: it isn't routed to notes (past-days epic).
    if (notesMenu && this.marker.kind === "entry" && !isAddendum(this.marker.rest)) el.appendChild(notesButton(view, el, notesMenu, isNoTopics(this.marker.rest)));
    // The row, as the developer chose it on 2026-12-13 ("crowded already" of the time, →N, a fold
    // chevron and the trash together): the time, the sparkle and →N at the left, where a post is
    // sent on from; the trash alone at the right end, away from a press that asks at once. No
    // chevron: the time folds a thread and its folded line opens it. All three unseen until hover on a computer.
    if (!view.state.readOnly) el.appendChild(deleteButton(view, el));
    if (this.empty) el.classList.add("cm-post-empty");
    return el;
  }

  // Clicks on the header go to the editor, which places the cursor next to it.
  ignoreEvent() {
    return false;
  }
}

/**
 * The span whose header is drawn by `el`, if any.
 */
function spanOfHeader(view: EditorView, el: HTMLElement): Span | null {
  let pos: number;
  try {
    pos = view.posAtDOM(el);
  } catch {
    return null;
  }
  return view.state.field(markers).spans.find((s) => s.from === pos) ?? null;
}

/**
 * The post whose header is drawn by `el`, for its long-press menu on a
 * phone (postmenu.ts): where its marker starts, and, for an entry with
 * replies, whether its thread is folded.
 */
export function postOfHeader(view: EditorView, el: HTMLElement): { from: number; folded: boolean | null } | null {
  const span = spanOfHeader(view, el);
  if (!span) return null;
  const thread = span.marker.kind === "entry" && (postRange(view.state, span.from)?.replies ?? 0) > 0;
  return { from: span.from, folded: thread ? isFolded(span.marker.rest) : null };
}

/**
 * The sparkle (the developer, 2026-12-13: typing the agent's name first is
 * "unnecessary annoyance" for a quick question). Two of them:
 *
 * To press, beside "Reply…" under a post of mine in a thread the agent
 * hasn't answered in (`replyAsk`, `ReplyWidget`): it makes the whole post a
 * request, as the name in its text would, and the row turns into the
 * pressed sparkle and "Ask Ada" (send.ts); the press sends nothing, and a
 * second one takes it back. Until 2026-12-25 it was in the post's header, after its
 * time: on a phone a tap up there and then one down at Ask, across the
 * post ("the click distance is ux pain").
 *
 * Lit, in the header of the first log of a thread the agent has answered
 * in, and only there (`litMark`): the thread's one mark that it is in the
 * conversation, where my replies get Ask by themselves. Never lit by a press
 * alone ("the spark is lit only if the agent ever answered in the thread").
 */
function litMark(view: EditorView): HTMLElement {
  const who = agentName(view.state) ?? t("the agent");
  const keep = (e: Event) => {
    // The editor would put the cursor at the header, and a phone bring its keyboard up.
    e.preventDefault();
    e.stopPropagation();
  };
  const mark = document.createElement("span");
  mark.className = "cm-ask cm-ask-lit";
  mark.title = t("{who} is in this thread", { who });
  mark.setAttribute("aria-label", mark.title);
  mark.innerHTML = SPARKLES;
  mark.addEventListener("mousedown", keep);
  mark.addEventListener("click", keep);
  return mark;
}

/**
 * The sparkle to press, at the left of "Reply…" and of "Ask Ada" (send.ts):
 * one switch in one place (the developer, 2026-12-25: "Just a log should be
 * replaced by the sparkle icon (active and inactive)"). Not pressed, beside
 * "Reply…": a press makes the post a request. Pressed, filled, beside "Ask
 * Ada": a press makes it a log again, as the words "Just a log" did there
 * until then.
 */
/**
 * When a sparkle was last pressed. The row is drawn again at a press and its sparkle moves ("Ask
 * Ada" is wider than "Reply…"), so the second tap of a double tap landed on whatever stood there
 * now: Ask under a day's entry, which sent it; the sparkle again under a note's comment, which
 * switched it back (seen driving the app, 2026-12-25). For a moment after a press, a tap on the
 * sparkle or on Ask does nothing.
 */
let sparkledAt = 0;
let sparkleRestMs = 450;
/** Whether a sparkle was pressed a moment ago: Ask (send.ts) and the sparkle leave a tap alone then. */
export const justSparkled = () => Date.now() - sparkledAt < sparkleRestMs;
/** For tests: how long a tap is left alone after a sparkle's press (0: never). */
export function setSparkleRest(ms: number) {
  sparkleRestMs = ms;
  sparkledAt = 0;
}

export function replyAsk(view: EditorView, pressed: boolean, press: () => void): HTMLElement {
  const who = agentName(view.state) ?? t("the agent");
  const button = document.createElement("button");
  button.className = pressed ? "cm-ask cm-reply-ask cm-ask-pressed" : "cm-ask cm-reply-ask";
  button.title = pressed ? t("For {who}: press again to keep it as a log", { who }) : keysHere(t("Ask {who} with this post (Alt+Enter asks at once)", { who }));
  button.setAttribute("aria-label", pressed ? t("Not for {who}", { who }) : t("Ask {who}", { who }));
  if (pressed) button.setAttribute("aria-pressed", "true");
  button.innerHTML = SPARKLES;
  // Keep the cursor where it is, and a phone's keyboard as it is.
  button.addEventListener("mousedown", (e) => e.preventDefault());
  button.addEventListener("click", (e) => {
    e.preventDefault();
    e.stopPropagation();
    if (justSparkled()) return;
    sparkledAt = Date.now();
    press();
  });
  return button;
}

/**
 * The post "Reply…" stands under, among those from `from` to `to` (the one
 * its last text is in), if its sparkle is one to press or pressed: where
 * the row's sparkle asks from.
 */
function askUnder(state: EditorState, from: number, to: number): { from: number; pressed: boolean; aside?: boolean } | null {
  const { spans } = state.field(markers);
  const line = state.doc.line(lastTextLine(state.doc, from, to));
  let i = -1;
  for (let k = 0; k < spans.length; k++) if (spans[k].from >= from && spans[k].from <= line.from) i = k;
  if (i < 0) return null;
  // A request I switched off (send.ts keeps those, on this device): the sparkle switches it on again.
  if (state.facet(asideAt).some((a) => a.at.includes(spans[i].from))) return { from: spans[i].from, pressed: false, aside: true };
  const asks = asksOf(state, spans)[i];
  return asks === "can" || asks === "pressed" ? { from: spans[i].from, pressed: asks === "pressed" } : null;
}

/**
 * Each post's sparkle, in the spans' order, thread by thread (an entry and
 * its replies). A thread the agent has answered in (a post of its own, or a
 * post of mine it marked `done`: the core's "joined", `requests::unanswered`)
 * has one, lit, on its first log when that is mine. In any other thread each
 * post of mine has one to press, with an agent to ask and on a day I can
 * write, or one pressed (`ask` in its marker); none in a past day's addendum.
 * A post with nothing written has one too: pressed first, then written.
 */
function asksOf(state: EditorState, spans: Span[]): Asks[] {
  const open = !state.readOnly && agentId(state) !== null;
  const out: Asks[] = new Array(spans.length).fill("no");
  for (let i = 0; i < spans.length; ) {
    let end = i + 1;
    while (end < spans.length && spans[end].marker.kind === "reply") end++;
    const first = spans[i].marker;
    // An addendum's thread asks nothing (core/src/requests.rs).
    if (!(first.kind === "entry" && isAddendum(first.rest))) {
      const mine = (k: number) => authorOf(spans[k].marker.rest) === null;
      const words = (k: number) => spans[k].marker.rest.split(" ");
      let joined = false;
      for (let k = i; k < end; k++) {
        const id = authorOf(spans[k].marker.rest);
        if (id === null ? words(k).includes("done") : isAgent(id)) joined = true;
      }
      if (joined) {
        // A note has one thread, about the whole of it, and its first comment is only its oldest:
        // there the lit sparkle is on the comments' line (`NoteFoldWidget`; the developer's
        // screenshot, 2026-12-13: it stood on "test comment", which asked nothing).
        if (mine(i) && !state.facet(noteThreads)) out[i] = "lit";
      } else {
        for (let k = i; k < end; k++) {
          if (!mine(k)) continue;
          if (words(k).includes(ASK)) out[k] = "pressed";
          else if (open) out[k] = "can";
        }
      }
    }
    i = end;
  }
  return out;
}

/**
 * On the change that puts `sent` in a post's marker (Ask, Alt+Enter): the app saves and syncs it at once
 * (`onEditorChange` in App.tsx), where any other edit waits for the autosave and for the folder to be quiet,
 * about 1.3 s in which the pod hadn't seen the request (2026-12-19).
 */
export const sending = Annotation.define<boolean>();

/**
 * A post just asked with, by its thread and its place in it (0 the entry's text, then its replies): its answer's
 * row says "sending…" at the press, until the pod says what it is doing (answers.ts).
 */
export type Asked = { entry: number; created: string; post: number };
export const asked = StateEffect.define<Asked>();

/**
 * The sparkle's press on the post whose marker starts at `from`: `ask` into
 * its marker, which makes it a request waiting for Ask (send.ts); one
 * undoable change. With `send` (Alt+Enter, which no stray tap makes), `sent`
 * goes in with it and the pod answers (`requests::unanswered`). Nothing for
 * a post with no sparkle to press, or sent with no text.
 */
export function askNow(view: EditorView, from: number, send = false): boolean {
  const { spans } = view.state.field(markers);
  const i = spans.findIndex((s) => s.from === from);
  if (i < 0 || asksOf(view.state, spans)[i] !== "can") return false;
  const span = spans[i];
  // Pressed on a post with nothing written yet, it waits for the words (the developer,
  // 2026-12-13: "press it first and start typing (asking in mind)"): the Ask row comes with
  // them, the core finding no request in an empty post. Sent at once, it needs them now: the
  // pod would answer the first words typed.
  if (send && !view.state.sliceDoc(span.to, spans[i + 1]?.from ?? view.state.doc.length).trim()) return false;
  const { created, edited, rest, kind } = span.marker;
  const words = rest.split(" ").filter(Boolean);
  // A post shared to the day came with `sent` (the pod looks at its link at once): out with it at
  // a press, or the press alone would send. Ask puts it back.
  const next = [...words.filter((w) => w !== "sent"), ASK, ...(send ? ["sent"] : [])];
  const heads = entrySpans(spans);
  const entry = heads.filter((s) => s.from <= from).length - 1;
  view.dispatch({
    changes: { from: span.from, to: span.to, insert: markerLine(created, edited, next.join(" "), kind) },
    annotations: send ? sending.of(true) : undefined,
    effects: send && entry >= 0 ? asked.of({ entry, created: heads[entry].marker.created, post: i - spans.indexOf(heads[entry]) }) : [],
  });
  return true;
}

/**
 * The pressed sparkle under a post the sparkle made a request (send.ts): `ask` out
 * of the marker starting at `from` again, while it isn't sent. The post is a
 * log as before, and its sparkle is there to press.
 */
export function takeBackAsk(view: EditorView, from: number): boolean {
  const span = view.state.field(markers).spans.find((s) => s.from === from);
  if (!span) return false;
  const { created, edited, rest, kind } = span.marker;
  const words = rest.split(" ").filter(Boolean);
  if (!words.includes(ASK) || words.includes("sent") || words.includes("done")) return false;
  view.dispatch({ changes: { from: span.from, to: span.to, insert: markerLine(created, edited, words.filter((w) => w !== ASK).join(" "), kind) } });
  return true;
}

/** Alt+Enter: asks the agent with the post the cursor is in, at once (send.ts binds it, after a request waiting there). */
export const askHere: Command = (view) => {
  const span = postAt(view.state);
  return span ? askNow(view, span.from, true) : false;
};

/** The post the cursor is in: its marker's span, or `null` before the first entry. */
export function postAt(state: EditorState, pos = state.selection.main.head): Span | null {
  const spans = state.field(markers, false)?.spans ?? [];
  let found: Span | null = null;
  for (const span of spans) {
    if (span.from > pos) break;
    found = span;
  }
  return found;
}

/**
 * Folds the thread of the entry whose marker starts at `from`, or unfolds
 * it: `folded` added to its marker or taken out, as one undoable change.
 * Kept in the day file, so it syncs (the developer's choice, 2026-11-06).
 */
export function toggleFold(view: EditorView, from: number): boolean {
  return toggleWord(view, from, FOLDED);
}

/**
 * Keeps the thread of the entry whose marker starts at `from` out of
 * routing to notes, or lets it be routed again: `notopics` added to its
 * marker or taken out, as one undoable change, in the file so the pod and
 * every device see it.
 */
export function toggleNoTopics(view: EditorView, from: number): boolean {
  return toggleWord(view, from, NOTOPICS);
}

/** `word` added to the marker of the entry starting at `from`, or taken out. */
function toggleWord(view: EditorView, from: number, word: string): boolean {
  const span = view.state.field(markers).spans.find((s) => s.from === from && s.marker.kind === "entry");
  if (!span) return false;
  const { created, edited, rest, kind } = span.marker;
  const words = rest.split(" ").filter(Boolean);
  const next = words.includes(word) ? words.filter((w) => w !== word) : [...words, word];
  view.dispatch({ changes: { from: span.from, to: span.to, insert: markerLine(created, edited, next.join(" "), kind) } });
  return true;
}

/**
 * What deleting the post whose marker starts at `from` takes: a reply up to
 * the next marker; an entry with its whole thread, up to the next entry.
 * With how many replies go along, for the question.
 */
export function postRange(state: EditorState, from: number): { from: number; to: number; replies: number; kind: MarkerKind } | null {
  const spans = state.field(markers).spans;
  const i = spans.findIndex((s) => s.from === from);
  if (i < 0) return null;
  const span = spans[i];
  // A note's thread is flat: its first post goes alone, as any other (`deletePost`).
  if (span.marker.kind === "reply" || state.facet(noteThreads)) return { from, to: spans[i + 1]?.from ?? state.doc.length, replies: 0, kind: "reply" };
  const to = entryEnd(spans, from, state.doc.length);
  return { from, to, replies: spans.filter((s) => s.from > from && s.from < to).length, kind: "entry" };
}

/** Deletes the post whose marker starts at `from` (`postRange`), as one undoable change. */
export function deletePost(view: EditorView, from: number): boolean {
  const range = postRange(view.state, from);
  if (!range) return false;
  // A note's first post, with posts after it: the next one takes its place as the file's entry.
  const spans = view.state.field(markers).spans;
  const i = spans.findIndex((s) => s.from === from);
  const next = spans[i + 1];
  const heir =
    view.state.facet(noteThreads) && spans[i].marker.kind === "entry" && next?.marker.kind === "reply"
      ? [{ from: next.from, to: next.to, insert: markerLine(next.marker.created, next.marker.edited, next.marker.rest, "entry") }]
      : [];
  // No user event: the edit stamps (`dayLog`'s filter) are for typing, and the
  // post they would stamp is gone.
  view.dispatch({ changes: [{ from: range.from, to: range.to }, ...heir] });
  return true;
}

/**
 * A small trash button after a header's time, shown on hover, which asks first
 * (the developer, 2026-11-05: a photo's delete was clicked by accident too
 * often): "Delete this reply?" with Delete and Cancel, in the header.
 */
function deleteButton(view: EditorView, header: HTMLElement): HTMLElement {
  const box = document.createElement("span");
  box.className = "cm-post-delete";
  const keep = (e: Event) => {
    // The editor would move the cursor to the header.
    e.preventDefault();
    e.stopPropagation();
  };
  const trash = () => {
    box.replaceChildren();
    const button = box.appendChild(document.createElement("button"));
    button.className = "cm-post-trash";
    button.title = t("Delete");
    button.setAttribute("aria-label", t("Delete"));
    button.innerHTML = TRASH;
    button.addEventListener("mousedown", keep);
    button.addEventListener("click", (e) => {
      keep(e);
      ask();
    });
  };
  const ask = () => {
    const span = spanOfHeader(view, header);
    const range = span && postRange(view.state, span.from);
    if (!range) return;
    box.replaceChildren();
    box.classList.add("cm-post-asking");
    const question = box.appendChild(document.createElement("span"));
    question.textContent =
      range.kind === "reply" ? t("Delete this reply?") : range.replies ? (range.replies === 1 ? t("Delete this entry and its reply?") : t("Delete this entry and its {n} replies?", { n: range.replies })) : t("Delete this entry?");
    const yes = box.appendChild(document.createElement("button"));
    yes.className = "cm-post-confirm";
    yes.textContent = t("Delete");
    const no = box.appendChild(document.createElement("button"));
    no.className = "cm-post-cancel";
    no.textContent = t("Cancel");
    for (const b of [yes, no]) b.addEventListener("mousedown", keep);
    yes.addEventListener("click", (e) => {
      keep(e);
      const now = spanOfHeader(view, header);
      // Back to the trash first: this header's element is drawn again for a
      // post that reads the same (a reply of the same minute after the one
      // deleted, `HeaderWidget.eq`), and the question stayed on it (the
      // developer, 2026-11-16).
      box.classList.remove("cm-post-asking");
      trash();
      if (now) deletePost(view, now.from);
    });
    no.addEventListener("click", (e) => {
      keep(e);
      box.classList.remove("cm-post-asking");
      trash();
    });
  };
  box.addEventListener("mousedown", keep);
  trash();
  return box;
}

/**
 * The "Merge" button, at the right end of the first line of selected text
 * when the selection spans two entries or more. It is drawn over the end of
 * that line (CSS), so it takes no room in the text.
 */
class MergeWidget extends WidgetType {
  eq() {
    return true;
  }

  toDOM(view: EditorView) {
    const button = document.createElement("button");
    button.className = "cm-merge-button";
    button.textContent = t("Merge");
    button.title = t("Merge into one entry");
    // Keep the selection: a mousedown would otherwise move the cursor.
    button.onmousedown = (e) => e.preventDefault();
    button.onclick = () => {
      mergeEntries(view);
      view.focus();
    };
    return button;
  }

  // Clicks stay with the button.
  ignoreEvent() {
    return true;
  }
}

// Decorations that replace whole lines ("block" decorations) change the
// layout, so CodeMirror requires them to come from a StateField rather than a
// ViewPlugin. The field keeps the marker spans and the decorations together.
type Markers = {
  spans: Span[];
  /** Where the Merge button is (`mergeAtIn`), if anywhere. */
  mergeAt: number | null;
  /** Which headers are drawn selected (`selectedKey`). */
  selected: string;
  decorations: DecorationSet;
  gaps: DecorationSet;
  /** The Merge button: an inline widget, kept apart from the headers, which are atomic. */
  merge: DecorationSet;
};

/**
 * Who wrote an entry or reply: the id after `by` in its marker's rest
 * (`<!-- reply 09:40 by a1 -->`); `null` for mine. Mirrors `author` in
 * core/src/requests.rs.
 */
export function authorOf(rest: string): string | null {
  const words = rest.split(" ").filter(Boolean);
  const i = words.indexOf("by");
  return i >= 0 && i + 1 < words.length ? words[i + 1] : null;
}

/**
 * The name the writer had when it wrote, quoted after its id
 * (`by a1 "Otis"`), so a reply keeps it when the agent is renamed; `null`
 * for a marker written without one. Written by `by` in core/src/requests.rs.
 */
export function nameOf(rest: string): string | null {
  return /(?:^| )by \S+ "([^"]+)"/.exec(rest)?.[1] ?? null;
}

/** An agent's id is `a` and a number (agent epic); people will have others. */
export const isAgent = (id: string) => /^a\d+$/.test(id);

/** A note an entry is in (topics epic, TOP-2): its dot in the entry's header. */
export type NoteDot = { note: string; title?: string; color: string | null };

/** The day's entries in a note, by creation time as the marker has it (`note_dots` in Rust). */
export const setNoteDots = StateEffect.define<Record<string, NoteDot[]>>();

const noteDots = StateField.define<Record<string, NoteDot[]>>({
  create: () => ({}),
  update: (value, tr) => tr.effects.reduce((v, e) => (e.is(setNoteDots) ? e.value : v), value),
});

/** Opens a note, from a dot in an entry's header. */
export const openNoteFacet = Facet.define<(name: string) => void, ((name: string) => void) | null>({ combine: (values) => values[0] ?? null });

/**
 * A note's "T" held (a long press on a phone) or right-clicked (TOP-2,
 * TOP-3): the note, the entry's creation time as its marker has it, and
 * the "T"'s place, for a menu with the note's name and a way to take the
 * log out.
 */
export const noteDotMenuFacet = Facet.define<(note: string, created: string, at: DOMRect) => void, ((note: string, created: string, at: DOMRect) => void) | null>({
  combine: (values) => values[0] ?? null,
});

/**
 * An entry's routing (TOP-11): whether its thread is kept out of routing
 * (`notopics`), and a way to change that in its marker.
 */
export type EntryRouting = { off: boolean; toggle: () => void };

/** What an entry's notes menu is opened with. */
export type OpenEntryNotes = (created: string, label: string, at: DOMRect, routing: EntryRouting) => void;

/** Opens an entry's notes menu: its creation time as its marker has it, its first words, the button's place, and its routing. */
export const entryNotesFacet = Facet.define<OpenEntryNotes, OpenEntryNotes | null>({
  combine: (values) => values[0] ?? null,
});

/**
 * The button in an entry's header that opens its notes menu; struck
 * through when its thread isn't routed (`off`).
 */
function notesButton(view: EditorView, header: HTMLElement, open: OpenEntryNotes, off: boolean): HTMLElement {
  const button = document.createElement("button");
  button.className = off ? "cm-entry-notes cm-entry-notes-off" : "cm-entry-notes";
  button.title = off ? t("Not routed to notes: change it, or put it in a note") : t("Notes: route this log, or put it in a note");
  button.setAttribute("aria-label", t("Notes"));
  // "→N": to a note, beside the "N"s of those it is in (the developer, 2026-11-07, as "→T").
  button.textContent = "→N";
  button.addEventListener("mousedown", (e) => {
    e.preventDefault();
    e.stopPropagation();
  });
  button.addEventListener("click", (e) => {
    e.preventDefault();
    e.stopPropagation();
    const span = spanOfHeader(view, header);
    if (!span) return;
    const entry = entryHere(view.state.update({ selection: { anchor: Math.min(span.to + 1, view.state.doc.length) } }).state);
    const from = span.from;
    if (entry) open(entry.created, entry.label, button.getBoundingClientRect(), { off: isNoTopics(span.marker.rest), toggle: () => void toggleNoTopics(view, from) });
  });
  return button;
}

/** How long a press on a "T" is held to show its menu, in ms. */
const HOLD_MS = 500;

/**
 * The entry the cursor is in, or the entry of the reply it is in: its
 * creation time as its marker has it, and its first words, for a note's
 * New ("Add to note…", TOP-3); `null` before the first entry.
 */
export function entryHere(state: EditorState): { created: string; label: string } | null {
  const spans = state.field(markers, false)?.spans ?? [];
  const pos = state.selection.main.head;
  let i = -1;
  for (let k = 0; k < spans.length && spans[k].from <= pos; k++) if (spans[k].marker.kind === "entry") i = k;
  if (i < 0) return null;
  const span = spans[i];
  const next = spans[i + 1];
  const body = state.doc.sliceString(Math.min(span.to + 1, state.doc.length), next ? next.from : state.doc.length);
  const line = body.split("\n").map((l) => l.trim()).find((l) => l !== "") ?? "";
  const image = /^!\[([^\]]*)\]/.exec(line);
  const words = (image ? image[1] : line.replace(/^[#>*\-\s]+/, "").replace(/^\/\/\s*/, "")).replace(/[[\]`*]/g, "").trim();
  return { created: span.marker.created, label: [...words].slice(0, 60).join("") };
}

/** The names of the ids replies are written by (`by a1`), from the pod: the agent's, so far. */
export const setAuthors = StateEffect.define<Record<string, string>>();

const authors = StateField.define<Record<string, string>>({
  create: () => ({}),
  update: (value, tr) => tr.effects.reduce((v, e) => (e.is(setAuthors) ? e.value : v), value),
});

/** The agent's id, as the pod gave it; `null` before it is known. */
export function agentId(state: EditorState): string | null {
  const names = state.field(authors, false) ?? {};
  return Object.keys(names).find(isAgent) ?? null;
}

/** The agent's name, as the pod gave it; `null` before it is known. */
export function agentName(state: EditorState): string | null {
  const names = state.field(authors, false) ?? {};
  return Object.entries(names).find(([id]) => isAgent(id))?.[1] ?? null;
}

/** The day's entry and reply markers, in file order; none in an editor without them. */
export function postSpans(state: EditorState): Span[] {
  return state.field(markers, false)?.spans ?? [];
}

const markers = StateField.define<Markers>({
  create: (state) => {
    const spans = markerSpans(state.doc);
    return build(state, mergeAtIn(spans, state), spans);
  },
  update: (value, tr) => {
    const spans = tr.docChanged ? markerSpans(tr.state.doc) : value.spans;
    const mergeAt = mergeAtIn(spans, tr.state);
    const threadChanged = tr.effects.some((e) => e.is(setThread) || e.is(setAuthors) || e.is(setNoteDots) || e.is(toggleSources)) || tr.startState.facet(clockFacet) !== tr.state.facet(clockFacet);
    if (
      !tr.docChanged &&
      !threadChanged &&
      mergeAt === value.mergeAt &&
      selectedKey(spans, tr.state) === value.selected
    ) {
      return value;
    }
    return build(tr.state, mergeAt, spans);
  },
  provide: (field) => [
    EditorView.decorations.from(field, (value) => value.decorations),
    EditorView.decorations.from(field, (value) => value.gaps),
    EditorView.decorations.from(field, (value) => value.merge),
    // The cursor jumps over a header instead of stepping through its text.
    EditorView.atomicRanges.from(field, (value) => () => value.decorations),
  ],
});

/**
 * The thread of the entry at `entry` (its place among the day's entries)
 * created at `created`, or the first created then if the place has moved:
 * where it ends (after its last line of text), or where its `post` does
 * (its entry's text, 0, or its reply `post - 1`), and how many replies the
 * agent has in it. For the agent's answers being written (answers.ts).
 */
/**
 * The marker of a post in the thread of the entry at `entry` created at
 * `created` (as `threadEnd` finds it): its entry's (0) or its reply
 * `post - 1`'s. For Send (send.ts), which marks it `sent`.
 */
export function postMarker(state: EditorState, entry: number, created: string, post: number): Span | null {
  const spans = state.field(markers).spans;
  const heads = entrySpans(spans);
  const head = heads[entry]?.marker.created === created ? heads[entry] : heads.find((s) => s.marker.created === created);
  if (!head) return null;
  if (post === 0) return head;
  const threadStop = entryEnd(spans, head.from, state.doc.length);
  return spans.filter((s) => s.from > head.from && s.from < threadStop)[post - 1] ?? null;
}

export function threadEnd(state: EditorState, entry: number, created: string, post?: number): { end: number; agentReplies: number } | null {
  const spans = state.field(markers).spans;
  const heads = entrySpans(spans);
  const head = heads[entry]?.marker.created === created ? heads[entry] : heads.find((s) => s.marker.created === created);
  if (!head) return null;
  const doc = state.doc;
  const threadStop = entryEnd(spans, head.from, doc.length);
  const replies = spans.filter((s) => s.from > head.from && s.from < threadStop);
  const stop = post === undefined ? threadStop : (replies[post]?.from ?? threadStop);
  let line = doc.lineAt(stop === doc.length ? stop : stop - 1);
  while (line.from > head.to && line.text.trim() === "") line = doc.line(line.number - 1);
  const agentReplies = replies.filter((s) => isAgent(authorOf(s.marker.rest) ?? "")).length;
  return { end: Math.max(line.to, head.to), agentReplies };
}

/** The entry whose header or body holds `pos`, or -1 before the first one. */
function entryAt(spans: Span[], pos: number, docLength: number): number {
  for (let i = spans.length - 1; i >= 0; i--) {
    const end = i + 1 < spans.length ? spans[i + 1].from : docLength;
    if (pos >= spans[i].from && pos <= end) return i;
  }
  return -1;
}

// Blank lines just above a header are drawn short, so entries sit closer
// together than paragraphs inside an entry. The file keeps its blank lines.
const gap = Decoration.line({ class: "cm-entry-gap" });

const replyLine = Decoration.line({ class: "cm-reply-line" });
// An agent's reply looks its own (AGT-2).
const agentLine = Decoration.line({ class: "cm-reply-line cm-agent-line" });
// And so does an entry it posted (the post skill, 2026-11-06).
const agentEntryLine = Decoration.line({ class: "cm-agent-entry-line" });
// A reminder come due: the accent's tint and a bar at its left.
const reminderEntryLine = Decoration.line({ class: "cm-agent-entry-line cm-reminder-line" });
// A past day's addendum (PD-4): its text set apart, written looking back.
const addendumLine = Decoration.line({ class: "cm-addendum-line" });
// Its replies keep a thread's look, in the addendum's type.
const addendumReplyLine = Decoration.line({ class: "cm-addendum-reply" });
// A blank line inside the agent's post, between its paragraphs: short, so
// markdown's paragraph breaks don't spread it out (the developer, 2026-11-06).
const agentGap = Decoration.line({ class: "cm-agent-gap" });

/** The last line with text of a post running from the line after `to` to line `last`. */
function lastText(doc: Text, to: number, last: number): number {
  let end = last;
  while (end > doc.lineAt(to).number && !doc.line(end).text.trim()) end--;
  return end;
}

/**
 * How long after an entry's creation an edit has to come for its header to
 * show it (`shownEdit`). It was the new-entry pause setting until that went
 * (2026-11-08).
 */
const EDIT_SHOWN_AFTER = 15 * 60_000;

/**
 * The edit time a header shows: the marker's `edited` if it is at least
 * `EDIT_SHOWN_AFTER` after the creation time, or later than the next entry's
 * creation (`next`). Edits made while the entry was still being written are
 * kept in the file but aren't shown: "Edited" means the entry was changed
 * after you moved on from it, by waiting or by starting another entry.
 */
function shownEdit(state: EditorState, marker: Marker, next: Marker | undefined): string | null {
  const { created, edited } = marker;
  const date = state.facet(fileDate);
  if (!edited || !date) return edited;
  const at = stampTime(edited, date).getTime();
  if (next && at > stampTime(next.created, date).getTime()) return edited;
  return at - stampTime(created, date).getTime() >= EDIT_SHOWN_AFTER ? edited : null;
}

/** A line the day carries about itself: its subtitle or its summary (`about_day` in the core). */
const aboutDay = (text: string) => /^\uFEFF?<!-- (subtitle|summary) .*\S.* -->$/.test(text);

/**
 * The day's subtitle and summary lines, `<!-- subtitle Coffee Sorcery -->`
 * and `<!-- summary You shipped it. -->`, if it has them: the file's first
 * one or two lines, kept out of sight and out of reach of edits. The day
 * list shows them (`Day::subtitle`, `Day::summary` in the core).
 */
function subtitleLine(state: EditorState): Protected | null {
  const doc = state.doc;
  let last = 0;
  while (last < 2 && last + 1 < doc.lines && aboutDay(doc.line(last + 1).text)) last++;
  return last ? { from: 0, to: doc.line(last).to } : null;
}

function build(state: EditorState, mergeAt: number | null, spans: Span[]): Markers {
  const doc = state.doc;
  const builder = new RangeSetBuilder<Decoration>();
  const lines: Range<Decoration>[] = [];
  const names = state.field(authors, false) ?? {};
  const dotsOf = state.field(noteDots, false) ?? {};
  const inThread = !!state.field(threadField, false);
  // A note's thread is flat: the note is the entry, and every post under it is drawn as a reply to it.
  const flat = state.facet(noteThreads);
  const subtitle = subtitleLine(state);
  let entries = 0;
  const asks = asksOf(state, spans);
  const whom = agentName(state);
  if (subtitle) builder.add(subtitle.from, subtitle.to, Decoration.replace({ block: true }));
  for (const [i, span] of spans.entries()) {
    const { from, to } = span;
    const marker: Marker = flat && span.marker.kind === "entry" ? { ...span.marker, kind: "reply" } : span.marker;
    for (let n = doc.lineAt(from).number - 1; n >= 1 && doc.line(n).text.trim() === ""; n--) {
      lines.push(gap.range(doc.line(n).from));
    }
    const id = authorOf(marker.rest);
    // The name it had then; the pod's name for it now for a reply written without one.
    const author = id === null ? null : { id, name: nameOf(marker.rest) ?? names[id] ?? id, agent: isAgent(id) };
    if (marker.kind === "reply") {
      // A reply's text is set in a little, under its header.
      const last = i + 1 < spans.length ? doc.lineAt(spans[i + 1].from).number - 1 : doc.lines;
      const line = author?.agent ? agentLine : replyLine;
      // An answer's text ends over its list of sources, where its label goes.
      const listed = author?.agent ? sourcesEnding(doc, doc.lineAt(to).number + 1, lastText(doc, to, last)) : null;
      const end = listed ? listed.textEnd : author?.agent ? lastText(doc, to, last) : last;
      // In the day view, the blank lines under the day's last reply are where
      // a new entry starts, not part of the thread: drawn with the reply's
      // bar, indent and tint, the cursor there looked inside the thread, and
      // what was meant as a reply was written as an entry (the developer's
      // screenshot, 2026-11-14). In the thread's view they are the reply's.
      const drawn = i + 1 === spans.length && !inThread ? lastText(doc, to, last) : last;
      for (let n = doc.lineAt(to).number + 1; n <= drawn; n++) {
        lines.push(line.range(doc.line(n).from));
        if (author?.agent && n < end && !doc.line(n).text.trim()) lines.push(agentGap.range(doc.line(n).from));
      }
      // An answer from the web: its count and time under its last line of text (Editor.tsx).
      const research = author?.agent ? researchOf(marker.rest) : null;
      if (research && end > doc.lineAt(to).number) {
        const list = listed ? doc.line(listed.marker).from : null;
        const open = list !== null && sourcesOpen(state, list);
        // The last thing on its row: after what answersources.ts hides there (the folded list whole, an
        // open one's own line).
        const at = !listed ? doc.line(end).to : open ? doc.line(listed.marker).to : doc.line(lastText(doc, to, last)).to;
        lines.push(Decoration.widget({ widget: new ResearchWidget(research.sources, research.seconds, list, open), side: 1 }).range(at));
      }
    } else if (author?.agent) {
      // An entry the agent posted: its own text, to its first reply, tinted
      // without breaks; blank lines after it are the gap to the next post.
      const last = lastText(doc, to, i + 1 < spans.length ? doc.lineAt(spans[i + 1].from).number - 1 : doc.lines);
      const tint = isReminder(marker.rest) ? reminderEntryLine : agentEntryLine;
      for (let n = doc.lineAt(to).number + 1; n <= last; n++) {
        lines.push(tint.range(doc.line(n).from));
        if (!doc.line(n).text.trim()) lines.push(agentGap.range(doc.line(n).from));
      }
    }
    if (marker.kind === "entry" && isAddendum(marker.rest)) {
      // The addendum's own text, then its replies' (their indent stays).
      const end = entryEnd(spans, from, doc.length);
      const lastLine = lastText(doc, to, end >= doc.length ? doc.lines : doc.lineAt(end).number - 1);
      const firstReply = spans[i + 1]?.marker.kind === "reply" ? doc.lineAt(spans[i + 1].from).number : lastLine + 1;
      for (let n = doc.lineAt(to).number + 1; n <= lastLine; n++) {
        if (n < firstReply) lines.push(addendumLine.range(doc.line(n).from));
        else if (!parseMarker(doc.line(n).text)) lines.push(addendumReplyLine.range(doc.line(n).from));
      }
    }
    const next = spans[i + 1];
    const deleted = marker.kind === "entry" && next?.marker.kind === "reply" && doc.sliceString(to, next.from).trim() === "";
    let replies = 0;
    if (marker.kind === "entry") while (spans[i + 1 + replies]?.marker.kind === "reply") replies++;
    const widget = new HeaderWidget(marker, shownEdit(state, marker, next?.marker), selects(state, from, to), deleted, author, replies, marker.kind === "entry" ? (dotsOf[marker.created] ?? []) : [], replies === 0 && doc.sliceString(to, next ? next.from : doc.length).trim() === "", marker.kind === "entry" && entries++ > 0, asks[i], whom);
    builder.add(from, to, Decoration.replace({ widget, block: true }));
  }
  const merge = mergeAt === null ? Decoration.none : Decoration.set([Decoration.widget({ widget: new MergeWidget(), side: 1 }).range(mergeAt)]);
  return { spans, mergeAt, selected: selectedKey(spans, state), decorations: builder.finish(), gaps: Decoration.set(lines, true), merge };
}

/**
 * Whether a selection takes in all of `from`..`to`, a header drawn as one
 * block. The cursor can't stop inside a header, so a selection either
 * takes a header whole or not at all; one that ends at a header's start
 * doesn't take it.
 */
export function selects(state: EditorState, from: number, to: number): boolean {
  return state.selection.ranges.some((r) => !r.empty && r.from <= from && r.to >= to);
}

/** The headers a selection takes in, as a string to compare. */
function selectedKey(spans: Span[], state: EditorState): string {
  return spans.filter((s) => selects(state, s.from, s.to)).map((s) => s.from).join(" ");
}

// Copy, cut and drag put readable text on the clipboard: an entry's marker
// line becomes its time, as the header shows it, so the text pastes cleanly
// into other apps. Pasting it back makes no entries.
const readableCopy = EditorView.clipboardOutputFilter.of((text) =>
  text
    .split("\n")
    .map((line) => {
      const marker = markerStart(line) ? parseMarker(line) : null;
      if (!marker) return line;
      return marker.kind === "reply" ? `↳ ${stampText(marker.created)}` : stampText(marker.created);
    })
    .join("\n"),
);

/** Whole lines drawn as a header (`from` at a line start, `to` at a line end). */
export type Protected = { from: number; to: number };

/**
 * Keeps edits from breaking header lines (entry markers here, section bars
 * in sections.ts) by accident:
 * - Typing at a header is moved into the text next to it: at its end, into
 *   the text below; at its start, onto the end of the text above.
 * - A deletion may remove a header only together with text around it (for
 *   example a selection across entries). Backspace at the start of the text
 *   under a header, or Delete at the end of the text above, does nothing.
 * - Any other change that touches a header's lines or its line breaks is dropped.
 */
export function protectHeaders(headers: (state: EditorState, tr: Transaction) => Protected[]): Extension {
  return EditorState.transactionFilter.of((tr) => guardHeaders(tr, headers(tr.startState, tr)));
}

function guardHeaders(tr: Transaction, spans: Protected[]): Transaction | TransactionSpec | readonly TransactionSpec[] {
  // Undo and redo only restore earlier text; programmatic changes carry no
  // user event. Neither is the user's typing, so neither is guarded.
  const event = tr.annotation(Transaction.userEvent);
  if (!tr.docChanged || !event || tr.isUserEvent("undo") || tr.isUserEvent("redo")) return tr;
  const doc = tr.startState.doc;
  if (spans.length === 0) return tr;

  const changes: { fromA: number; toA: number; text: string }[] = [];
  tr.changes.iterChanges((fromA, toA, _fromB, _toB, inserted) =>
    changes.push({ fromA, toA, text: inserted.toString() }),
  );
  // Dragging a selection carries its readable text (see `readableCopy`),
  // without markers, so moving one that takes in a header would lose it.
  if (tr.isUserEvent("move.drop") && changes.some((c) => spans.some((s) => c.fromA <= s.from && c.toA >= s.to))) {
    return [];
  }

  let redirect: TransactionSpec | null = null;
  for (const { fromA, toA, text } of changes) {
    for (const { from, to } of spans) {
      if (fromA === toA) {
        if (fromA < from || fromA > to) continue;
        // Only a single plain insertion (ordinary typing) is moved.
        redirect = changes.length === 1 ? moveInsert(doc, spans, fromA, text) : null;
        if (!redirect) return [];
        continue;
      }
      // The marker line plus the line breaks on either side of it.
      const lo = from > 0 ? from - 1 : from;
      const hi = to < doc.length ? to + 1 : to;
      if (toA <= lo || fromA >= hi) continue;
      const removesWhole = fromA <= from && toA >= to;
      const reachesBeyond = fromA < lo || toA > hi;
      if (!(removesWhole && reachesBeyond)) return [];
    }
  }
  return redirect ?? tr;
}

const guard = protectHeaders((state) => {
  const subtitle = subtitleLine(state);
  const { spans } = state.field(markers);
  return subtitle ? [subtitle, ...spans] : spans;
});

/**
 * The agent's posts are its words: read-only to typing, pasting, dropping
 * and deleting (the developer, 2026-11-06: "i was able to edit the agent's
 * reply. I should not."), and so are mine it answered (`answeredTextRanges`). Only the text itself is held, up to its last
 * character: a line break typed at its very end goes through, as that is
 * how a new post starts after it. A deletion that takes the whole post
 * with its header (the trash, a selection across posts) isn't typing in
 * it, nor are changes with no user event (sync, the agent's own answers),
 * undo and redo.
 */
export function agentTextRanges(state: EditorState): { from: number; to: number }[] {
  const { spans } = state.field(markers);
  const doc = state.doc;
  const out: { from: number; to: number }[] = [];
  spans.forEach((span, i) => {
    if (!isAgent(authorOf(span.marker.rest) ?? "")) return;
    const from = Math.min(span.to + 1, doc.length);
    const end = i + 1 < spans.length ? spans[i + 1].from : doc.length;
    const text = doc.sliceString(from, end);
    const to = from + text.trimEnd().length;
    if (to > from) out.push({ from, to });
  });
  return out;
}

/**
 * Whether `pos` is in the text of an agent's post, where a click opens a
 * link rather than placing a cursor (links.ts): nothing there is mine to
 * edit. False in an editor without posts (a reminder list, a memory file).
 */
export function inAgentText(state: EditorState, pos: number): boolean {
  if (!state.field(markers, false)) return false;
  return agentTextRanges(state).some((r) => r.from <= pos && pos < r.to);
}

/**
 * My posts the agent has answered: those in a thread before the agent's
 * last post in it. Read-only like the agent's (the developer, 2026-11-07:
 * "it's wrong to allow editing the question that the agent already
 * answered"): the answer was to those words. Their text only, as for the
 * agent's; a new question is a new reply.
 */
export function answeredTextRanges(state: EditorState): { from: number; to: number; post: number }[] {
  const { spans } = state.field(markers);
  const doc = state.doc;
  const out: { from: number; to: number; post: number }[] = [];
  for (const k of answeredPosts(spans)) {
    const from = Math.min(spans[k].to + 1, doc.length);
    const text = doc.sliceString(from, spans[k + 1].from);
    const to = from + text.trimEnd().length;
    if (to > from) out.push({ from, to, post: spans[k].from });
  }
  return out;
}

/** My posts before the agent's last post in their thread, by their place in `spans`. */
function answeredPosts(spans: Span[]): number[] {
  const out: number[] = [];
  let start = 0;
  for (let i = 0; i <= spans.length; i++) {
    if (i < spans.length && (i === start || spans[i].marker.kind === "reply")) continue;
    // spans[start..i) is one thread.
    let lastAgent = -1;
    for (let k = start; k < i; k++) if (isAgent(authorOf(spans[k].marker.rest) ?? "")) lastAgent = k;
    for (let k = start; k < lastAgent; k++) if (!isAgent(authorOf(spans[k].marker.rest) ?? "")) out.push(k);
    start = i;
  }
  return out;
}

/** The post `pos` is in, by its place in `spans`; -1 before the first. */
function postIndexAt(spans: Span[], pos: number): number {
  let at = -1;
  for (let i = 0; i < spans.length && spans[i].from <= pos; i++) at = i;
  return at;
}

/**
 * My post still being written when a post of the agent's landed after it
 * (its marker's start), which would make it read as answered: it stays mine
 * to finish until the cursor leaves it (the developer, 2026-11-12: "was
 * typing the reply while the agent think then the field became readonly";
 * a link's summary had come in under the reply). Only a post not yet sent:
 * one I sent is finished, and the answer is to those words. The pod puts
 * its answers before such a reply where it can (`insert_reply_after`); this
 * holds whatever it does.
 */
const stillWriting = StateField.define<number | null>({
  create: () => null,
  update(value, tr) {
    if (!tr.docChanged && !tr.selection) return value;
    const spans = tr.state.field(markers).spans;
    const here = postIndexAt(spans, tr.state.selection.main.head);
    if (value !== null) {
      const at = tr.changes.mapPos(value, 1, MapMode.TrackDel);
      return at !== null && here >= 0 && spans[here].from === at ? at : null;
    }
    // A change that isn't mine: sync, the agent's answer.
    if (!tr.docChanged || tr.annotation(Transaction.userEvent) || here < 0) return null;
    const words = spans[here].marker.rest.split(" ");
    if (words.includes("sent") || words.includes("done") || !answeredPosts(spans).includes(here)) return null;
    const before = tr.startState.field(markers).spans;
    const was = postIndexAt(before, tr.startState.selection.main.head);
    if (was < 0 || answeredPosts(before).includes(was)) return null;
    return tr.changes.mapPos(before[was].from, 1) === spans[here].from ? spans[here].from : null;
  },
});

const agentReadOnly = EditorState.transactionFilter.of((tr) => {
  if (!tr.docChanged || !tr.annotation(Transaction.userEvent) || tr.isUserEvent("undo") || tr.isUserEvent("redo")) return tr;
  const typing = ["input.type", "input.paste", "input.drop", "input.complete", "delete", "move"].some((e) => tr.isUserEvent(e));
  if (!typing) return tr;
  // A Backspace or Delete with nothing selected: next to a folded thread,
  // CodeMirror widens it over the hidden replies (an atomic range), which
  // is never meant (the developer, 2026-11-07: an answer gone with a key).
  const key = tr.isUserEvent("delete") && tr.startState.selection.ranges.every((r) => r.empty);
  if (key && tr.startState.field(wholeField, false) !== undefined) {
    let hidden = false;
    const cut = cutShort(tr.startState);
    tr.changes.iterChanges((fromA, toA) => {
      cut.between(fromA, toA, (from, to) => {
        if (fromA < to && toA > from) hidden = true;
      });
    });
    if (hidden) return [];
  }
  const writing = tr.startState.field(stillWriting);
  const ranges = [...agentTextRanges(tr.startState), ...answeredTextRanges(tr.startState).filter((r) => r.post !== writing)];
  if (ranges.length === 0) return tr;
  const headers = tr.startState.field(markers).spans;
  let blocked = false;
  tr.changes.iterChanges((fromA, toA, _fromB, _toB, inserted) => {
    for (const r of ranges) {
      // A deletion that takes the post's header with all its text removes
      // the post (a selection across posts), which its text doesn't stop.
      const header = headers.find((h) => h.to + 1 === r.from || h.to === r.from);
      if (header && fromA <= header.from && toA >= r.to && !key) continue;
      const inside = fromA < r.to && toA > r.from;
      const atEdge = fromA === toA && fromA >= r.from && fromA <= r.to && !(fromA === r.to && inserted.toString().startsWith("\n"));
      if (inside || atEdge) blocked = true;
    }
  });
  return blocked ? [] : tr;
});

// The thread view (docs/epics/done/threads.md): one entry and its replies, with
// the rest of the day hidden. It is the same editor on the same text, so
// saving, sync and conflicts work as they do for the day. Replies are written
// only here: "Reply…" under the last one or Ctrl+Enter starts a new reply.
// In the day view a thread is read, not written.

/** `from`, in a note's thread: where its first post shown starts, the earlier ones behind one line; none when all are shown. */
type Thread = { pos: number; created: string; from?: number };

/** Opens a thread (its entry's marker start and creation time) or closes it (`null`). */
const setThread = StateEffect.define<Thread | null>();

/**
 * Set for a note's thread (docs/epics/note-threads.md): the file under a
 * note's document, `notes/<name>/threads.md`. A note has one thread, about
 * the whole of it: the note is what an entry is on a day, and every post in
 * the file is a reply to it. It is folded to one line when the note opens,
 * and unfolded by a click on that line or by a new reply (Ctrl+Enter).
 */
export const noteThreads = Facet.define<boolean, boolean>({ combine: (values) => values.some(Boolean) });

/**
 * A note's thread: the file's first entry. The posts of a later entry (two
 * devices each started the thread before they synced) are shown with it, as
 * the thread's scope runs to the file's end (`threadScope`).
 */
function noteThread(doc: Text): Thread | null {
  const first = markerSpans(doc).find((s) => s.marker.kind === "entry");
  return first ? { pos: first.from, created: first.marker.created } : null;
}

/** A note's replies of the last day show when its thread unfolds; the earlier ones are behind one line. */
const RECENT_MS = 24 * 60 * 60 * 1000;

/** The stamp of `RECENT_MS` before `now`, as a note's markers have theirs (they compare as text). */
function recentSince(now: number): string {
  const d = new Date(now - RECENT_MS);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/**
 * A note's thread as it unfolds: from its first reply of the last 24 hours,
 * the earlier ones behind one line; `null` (the whole of it) when it has
 * none that recent. By the replies' times, not by which I have seen (the
 * developer, 2026-11-30: an answer read long ago in the chat still counted
 * as new). Until 2026-12-04 a note opened with such a thread unfolded; now
 * it opens folded, its Sources and Linked from too (the developer: "a clean
 * view of note when I open").
 */
function recentThread(doc: Text, now = Date.now()): Thread | null {
  const thread = noteThread(doc);
  if (!thread) return null;
  const since = recentSince(now);
  const spans = markerSpans(doc);
  const first = spans.findIndex((s) => s.marker.created >= since);
  if (first < 0) return null;
  return first > 0 ? { ...thread, from: spans[first].from } : thread;
}

/** A plan's post not finished, by its marker's words (`planState` in workflow.ts, which imports this file). */
const unfinishedPlan = (rest: string) => {
  const words = rest.split(" ");
  return words.includes("workflow") && ["planned", "running", "waiting", "paused"].some((s) => words.includes(s));
};

/**
 * A note's thread as it opens: folded (`recentThread` unfolds it), but
 * unfolded while a plan in it isn't finished, from that plan's post or its
 * last day's replies, whichever starts first: its buttons and what it
 * waits on are where I come back to (the developer, 2026-12-04: approving
 * on another note's page and coming back, the plan was folded away).
 */
function openingThread(state: EditorState, now = Date.now()): Thread | null {
  if (!state.facet(noteThreads)) return null;
  const thread = noteThread(state.doc);
  if (!thread) return null;
  const spans = markerSpans(state.doc);
  const plan = spans.findIndex((s) => unfinishedPlan(s.marker.rest));
  if (plan < 0) return null;
  const since = recentSince(now);
  const recent = spans.findIndex((s) => s.marker.created >= since);
  const first = recent >= 0 ? Math.min(plan, recent) : plan;
  return first > 0 ? { ...thread, from: spans[first].from } : thread;
}

/** Whether a note's thread is folded: it has posts, and none is shown. */
function noteFolded(state: EditorState): boolean {
  return state.facet(noteThreads) && !state.field(threadField, false) && state.field(markers).spans.length > 0;
}

/** The entry whose thread is open; `null` in the day view. */
const threadField = StateField.define<Thread | null>({
  // A note opens with its thread folded (`recentThread`), unless a plan in it isn't finished (`openingThread`).
  create: (state) => openingThread(state),
  update(value, tr) {
    if (value && tr.docChanged) {
      const pos = tr.changes.mapPos(value.pos, 1, MapMode.TrackDel);
      const marker = pos === null ? null : parseMarker(tr.newDoc.lineAt(pos).text);
      // Gone with its marker (an undo, a change from another device): back to the day.
      const kept = pos !== null && tr.newDoc.lineAt(pos).from === pos && marker?.kind === "entry" && marker.created === value.created;
      // Where a note's earlier replies end follows the text; gone with its marker, all are shown.
      const from = value.from === undefined ? null : tr.changes.mapPos(value.from, 1, MapMode.TrackDel);
      const cut = from !== null && tr.newDoc.lineAt(from).from === from && parseMarker(tr.newDoc.lineAt(from).text) ? from : undefined;
      // A note's first post taken out: the thread stays open on what is left.
      value = kept ? { pos, created: value.created, from: cut } : tr.startState.facet(noteThreads) ? noteThread(tr.newDoc) : null;
    }
    for (const e of tr.effects) if (e.is(setThread)) value = e.value;
    // A note's thread, folded or not there yet: a post started in it unfolds it.
    if (!value && tr.startState.facet(noteThreads) && tr.effects.some((e) => e.is(entryStarted))) value = noteThread(tr.newDoc);
    return value;
  },
});

/** Whether a thread is open in this state. */
export const threadOpen = (state: EditorState) => !!state.field(threadField, false);

/** The open thread's entry, by its creation time as its marker has it; `null` on the day's view. */
export const openThreadEntry = (state: EditorState): string | null => state.field(threadField, false)?.created ?? null;

/** The open thread's text: its entry's marker to the next entry's, or the end; `null` in the day view. */
export function threadScope(state: EditorState): { from: number; to: number } | null {
  const thread = state.field(threadField, false);
  if (!thread) return null;
  // A note's thread is its whole file.
  if (state.facet(noteThreads)) return { from: thread.pos, to: state.doc.length };
  return { from: thread.pos, to: entryEnd(state.field(markers).spans, thread.pos, state.doc.length) };
}

/** Where new text goes in this view: the thread, or the whole day; and the kind of marker it starts. */
function scopeOf(state: EditorState): { from: number; to: number; kind: MarkerKind } {
  const thread = threadScope(state);
  return thread ? { ...thread, kind: "reply" } : { from: 0, to: state.doc.length, kind: "entry" };
}

/** Where the cursor may be in a thread: from its entry's text to its last line's end. */
function threadBounds(state: EditorState, scope: { from: number; to: number }): { min: number; max: number } {
  const marker = state.doc.lineAt(scope.from);
  return {
    min: Math.min(marker.to + 1, state.doc.length),
    max: scope.to === state.doc.length ? scope.to : scope.to - 1,
  };
}

/**
 * The open thread's last line with text, when the blank lines under it are
 * hidden (`threadHidden`): there are some, and the cursor isn't in them.
 * `null` when they are drawn or there are none.
 */
function hiddenTail(state: EditorState, scope: { from: number; to: number }): Line | null {
  const { doc } = state;
  const n = lastTextLine(doc, scope.from, scope.to);
  const text = doc.line(n);
  const blank = n < doc.lines && (scope.to === doc.length || doc.line(n + 1).from < scope.to);
  return blank && state.selection.main.head <= text.to ? text : null;
}

/**
 * Opens the thread of the entry whose marker starts at `pos`. With `reply`,
 * a new reply is started in it at once (`startEntry`), as Reply does.
 */
function openThread(view: EditorView, pos: number, start: () => boolean): boolean {
  const marker = parseMarker(view.state.doc.lineAt(pos).text);
  if (marker?.kind !== "entry") return false;
  view.dispatch({ effects: setThread.of({ pos, created: marker.created }) });
  start();
  view.focus();
  return true;
}

/**
 * For going to `pos` from elsewhere (a search result): opens the thread whose
 * replies hold it, or closes an open thread it is outside of. The cursor
 * isn't moved, and the keyboard stays as it is.
 */
export function showThreadAt(state: EditorState, pos: number): StateEffect<unknown>[] {
  const spans = state.field(markers, false)?.spans;
  if (!spans) return [];
  const open = state.field(threadField, false);
  const entry = threadAt(spans, pos, state.doc.length);
  if (entry === null) {
    const inside = open && pos >= open.pos && pos <= entryEnd(spans, open.pos, state.doc.length);
    return open && !inside ? [setThread.of(null)] : [];
  }
  if (open?.pos === entry) return [];
  const marker = parseMarker(state.doc.lineAt(entry).text);
  return marker ? [setThread.of({ pos: entry, created: marker.created })] : [];
}

/**
 * Opens the thread of the entry whose marker starts at `pos`, for a way back
 * to a thread I left (`threadBack` in App.tsx). `showThreadAt` doesn't: an
 * entry's own line is in no thread's replies.
 */
export function showThreadOf(state: EditorState, pos: number): StateEffect<unknown>[] {
  if (pos < 0 || pos > state.doc.length) return [];
  const line = state.doc.lineAt(pos);
  const marker = parseMarker(line.text);
  if (marker?.kind !== "entry" || state.field(threadField, false)?.pos === line.from) return [];
  return [setThread.of({ pos: line.from, created: marker.created })];
}

/** Back to the day, with the cursor at the end of the thread's entry text; a note's thread folds. */
export function closeThread(view: EditorView): boolean {
  const thread = view.state.field(threadField, false);
  if (!thread) return false;
  if (view.state.facet(noteThreads)) {
    // A note's thread folds: there is no day to go back to. A reply started and left empty goes first.
    dropEmptyPost(view);
    view.dispatch({ effects: setThread.of(null) });
    return true;
  }
  const { doc } = view.state;
  const spans = view.state.field(markers).spans;
  const next = spans.find((s) => s.from > thread.pos);
  const n = lastTextLine(doc, thread.pos, next ? next.from : doc.length);
  const anchor = doc.line(n).to;
  view.dispatch({ effects: [setThread.of(null), EditorView.scrollIntoView(anchor, { y: "center" })], selection: { anchor } });
  return true;
}

/**
 * Starts a new reply at the end of the open thread, as Ctrl+Enter does there
 * (`startEntry`); set by `dayLog`.
 */
const threadReplier = Facet.define<(view: EditorView) => boolean, ((view: EditorView) => boolean) | null>({ combine: (values) => values[0] ?? null });

/**
 * The other parts of a note's foot line (epic links, NoteLinks.tsx): its
 * Sources and Linked from, drawn on its comments' line ahead of them, so a
 * note ends in one line (the developer, 2026-12-04: three folded lines under
 * the text, one under the other, were "not good"). The page sets them
 * (`setFootParts`) and is told of a press (`footEvents`); with no comments
 * the page draws the line itself (`footEvents.drawn`).
 */
export interface FootPart {
  key: string;
  label: string;
  open: boolean;
}
export const setFootParts = StateEffect.define<FootPart[]>();
const footParts = StateField.define<FootPart[]>({
  create: () => [],
  update(value, tr) {
    for (const e of tr.effects) if (e.is(setFootParts)) value = e.value;
    return value;
  },
});
export interface FootEvents {
  /** A part's key pressed, or `comments` for the comments' own. */
  press(key: string): void;
  /** Whether the thread draws the foot line: it does while it has a post. */
  drawn(drawn: boolean): void;
}
export const footEvents = Facet.define<FootEvents, FootEvents | null>({ combine: (values) => values.at(-1) ?? null });
const footDrawn = (state: EditorState) => state.facet(noteThreads) && state.field(markers).spans.length > 0;
const footReporter = ViewPlugin.define((view) => {
  let last = footDrawn(view.state);
  view.state.facet(footEvents)?.drawn(last);
  return {
    update(u: ViewUpdate) {
      const now = footDrawn(u.state);
      if (now !== last) u.state.facet(footEvents)?.drawn((last = now));
    },
  };
});

/**
 * A part of the foot line: its chevron, then its words. The unfolded one is
 * filled, in the text's colour (`aria-expanded`; the developer, 2026-12-04:
 * by its chevron alone it was "hard to notice which one" was unfolded).
 */
export function footButton(open: boolean, label: string): HTMLButtonElement {
  const button = document.createElement("button");
  button.innerHTML = `${open ? CHEVRON_DOWN : CHEVRON_RIGHT}<span></span>`;
  button.lastElementChild!.textContent = label;
  button.setAttribute("aria-expanded", String(open));
  button.onmousedown = (e) => e.preventDefault();
  return button;
}

/**
 * How long ago a marker's stamp (`YYYY-MM-DD HH:MM`, local) was, in few
 * words: `now`, `5m ago`, `12h ago`, `4d ago`, then the day, `Nov 29` (with
 * its year in another one). The foot line's (the developer, 2026-12-04: "too
 * many words", the last comment's author and exact time).
 */
export function sinceText(stamp: string, now = new Date()): string {
  const [date, time = "00:00"] = stamp.split(" ");
  const [y, m, d] = date.split("-").map(Number);
  const [h, min] = time.split(":").map(Number);
  const then = new Date(y, m - 1, d, h, min);
  const minutes = Math.floor((now.getTime() - then.getTime()) / 60_000);
  if (minutes < 1) return t("now");
  if (minutes < 60) return t("{n}m ago", { n: minutes });
  if (minutes < 24 * 60) return t("{n}h ago", { n: Math.floor(minutes / 60) });
  if (minutes < 7 * 24 * 60) return t("{n}d ago", { n: Math.floor(minutes / (24 * 60)) });
  return then.toLocaleDateString(locale(), { month: "short", day: "numeric", ...(saysYear(then, now) ? { year: "numeric" } : {}) });
}

/**
 * A note's thread as one line (docs/epics/note-threads.md): folded, the line
 * is all of it, "12 replies · Ada 14:02", as a folded thread's is on a day,
 * and a click unfolds it; over the unfolded thread, the same line folds it.
 * The foot's other parts come first on it (`FootPart`).
 */
class NoteFoldWidget extends WidgetType {
  constructor(
    /** `folded`: the line is all of the thread; `earlier`: over its replies of the last day, for the ones before; `open`: over the whole thread. */
    readonly mode: "folded" | "earlier" | "open",
    readonly count: number,
    /** How long ago the last post was (`sinceText`). */
    readonly last: string,
    readonly parts: FootPart[],
    /** The agent has answered in the note's comments: its name, for the lit sparkle on the line (`asksOf` says why here). */
    readonly lit: string | null = null,
  ) {
    super();
  }

  eq(other: NoteFoldWidget) {
    return other.mode === this.mode && other.count === this.count && other.last === this.last && other.lit === this.lit && JSON.stringify(other.parts) === JSON.stringify(this.parts);
  }

  toDOM(view: EditorView) {
    const { mode } = this;
    const el = document.createElement("div");
    el.className = "cm-note-fold";
    const events = view.state.facet(footEvents);
    for (const part of this.parts) {
      const button = el.appendChild(footButton(part.open, part.label));
      button.dataset.footPart = part.key;
      button.onclick = () => events?.press(part.key);
    }
    // "Comments" on a note, where a day's thread has replies (the developer, 2026-11-30): they are about the note, not answers to a post.
    const replies = mode === "earlier" ? (this.count === 1 ? t("1 earlier comment") : t("{n} earlier comments", { n: this.count })) : this.count === 1 ? t("1 comment") : t("{n} comments", { n: this.count });
    const button = el.appendChild(footButton(mode === "open", mode === "folded" ? `${replies} · ${this.last}` : replies));
    button.title = mode === "open" ? t("Fold the comments (Esc)") : mode === "earlier" ? t("Show the earlier comments") : t("Unfold the comments");
    if (this.lit !== null) {
      // In the comments' own button, after its words: the one mark of the note's thread, folded or open.
      const mark = button.appendChild(document.createElement("span"));
      mark.className = "cm-fold-lit";
      mark.title = t("{who} is in these comments", { who: this.lit });
      mark.setAttribute("aria-label", mark.title);
      mark.innerHTML = SPARKLES;
    }
    button.onclick = () => {
      if (mode !== "earlier") events?.press("comments");
      if (mode === "open") closeThread(view);
      else if (mode === "earlier") showEarlier(view);
      else if (showNoteThread(view)) view.focus();
    };
    return el;
  }

  ignoreEvent() {
    return true;
  }
}

/** The line for a note's thread in `mode`, standing for `count` replies; `null` with no post. */
function noteFold(state: EditorState, mode: "folded" | "earlier" | "open", count: number): NoteFoldWidget | null {
  const last = state.field(markers).spans.at(-1)?.marker;
  if (!last) return null;
  const answered = state.field(markers).spans.some((s) => {
    const id = authorOf(s.marker.rest);
    return id === null ? s.marker.rest.split(" ").includes("done") : isAgent(id);
  });
  return new NoteFoldWidget(mode, count, sinceText(last.created), state.field(footParts, false) ?? [], answered ? (agentName(state) ?? t("The agent")) : null);
}

/** Shows a note's earlier replies with the ones of the last day, the text in view where it is. */
function showEarlier(view: EditorView) {
  const thread = view.state.field(threadField, false);
  if (thread) view.dispatch({ effects: setThread.of({ pos: thread.pos, created: thread.created }) });
}

/** Unfolds a note's thread (its last day's replies, or `whole`), the cursor at the end of its text. `false` with no thread. */
export function showNoteThread(view: EditorView, whole = false): boolean {
  const { state } = view;
  const thread = noteThread(state.doc);
  if (!state.facet(noteThreads) || !thread) return false;
  const recent = whole ? null : recentThread(state.doc);
  const anchor = state.doc.line(lastTextLine(state.doc)).to;
  view.dispatch({ effects: setThread.of(recent ?? thread), selection: { anchor } });
  return true;
}

/**
 * Unfolds a note's thread at the post written at `created` (its marker's
 * time) and brings it into view: a link to a note's thread, followed.
 * `false` when the thread has no such post any more.
 */
export function showNoteThreadAt(view: EditorView, created: string): boolean {
  const post = view.state.field(markers).spans.find((s) => s.marker.created === created);
  if (!post || !showNoteThread(view, true)) return false;
  view.dispatch({ selection: { anchor: Math.min(post.to + 1, view.state.doc.length) } });
  view.dom.scrollIntoView({ block: "start" });
  return true;
}

/**
 * Where the posts waiting for Ask start (their markers), as send.ts finds
 * them: the thread's foot offers no "Reply…" while one of its own waits.
 */
export const askingAt = Facet.define<number[], number[]>({ combine: (values) => values.flat() });

/**
 * The requests whose sparkle I switched off (send.ts: set aside, the day left as it is), by their
 * posts' marker starts, and the way to switch one on again: the sparkle beside "Reply…" does.
 */
export const asideAt = Facet.define<{ at: number[]; back: (view: EditorView, from: number) => void }>();

/**
 * Whether the open thread's foot offers "Reply…": the thread takes a reply
 * now, and no empty reply of mine is open at its end with the cursor in it
 * (one just started: the line to write in is that reply). Under a last reply
 * with text it stays, mine or the agent's, wherever the cursor is. Until
 * 2026-11-21 it went whenever the cursor was in a last reply of mine, text
 * or not: on a phone a tap in that reply opens the thread with the cursor
 * there, and a tap under the thread lands there too, so the thread had no
 * way to a new reply, with no cursor to explain it once the keyboard was
 * down (the developer: "no Reply button in the thread anymore"). It is
 * the thread view's one way to a new reply: the new post's header
 * (`newShown`) is the day view's only.
 */
export function offersThreadReply(state: EditorState): boolean {
  const thread = state.field(threadField, false);
  const scope = threadScope(state);
  if (!thread || !scope || state.readOnly || state.facet(threadReplier) === null || !offersReply(state, thread.pos)) return false;
  // A post of the thread waits for Ask (send.ts): its row (the pressed sparkle, "Ask …") is the thread's
  // end, one choice there, not two (the developer, 2026-11-21: both showed after the change above).
  if (state.facet(askingAt).some((at) => at >= scope.from && at < scope.to)) return false;
  const last = state.field(markers).spans.filter((s) => s.from >= scope.from && s.from < scope.to).at(-1);
  if (!last || last.marker.kind !== "reply" || isAgent(authorOf(last.marker.rest) ?? "")) return true;
  if (state.sliceDoc(last.to, scope.to).trim() !== "") return true;
  const head = state.selection.main.head;
  return head < last.from || head > scope.to;
}

/**
 * Under the thread's last reply: the way back to the day (above it, a long thread had to be scrolled back up; the developer's finding, 2026-11-04).
 * "Reply…" is not in it: it is the same word in the same place as the day
 * view's, after the thread's last text (`ReplyWidget`).
 */
class ThreadBarWidget extends WidgetType {
  eq() {
    return true;
  }

  toDOM(view: EditorView) {
    const el = document.createElement("div");
    el.className = "cm-thread-bar";
    const back = el.appendChild(document.createElement("button"));
    back.className = "cm-thread-back";
    back.textContent = t("← Back to the day");
    back.title = t("Back to the day (Esc)");
    back.onmousedown = (e) => e.preventDefault();
    back.onclick = () => {
      closeThread(view);
      view.focus();
    };
    return el;
  }

  ignoreEvent() {
    return true;
  }
}

/**
 * "Reply…": one word, one look and one place in both views (the developer,
 * 2026-11-24: "the same behavior both for original log and reply"): muted,
 * under the last row of the entry's text or of its last reply's, at the
 * right end (Editor.tsx), where it doesn't move as I write.
 * In the day view (`entry`, its marker's start) it opens the thread with a
 * new reply; in the thread's view (`null`) it starts one at the thread's end.
 * Until then the thread's view had a row of its own for it in the rail, in
 * the accent colour, and the day view the word after the last letter.
 * An empty reply kept open in the file instead would be a marker I didn't write.
 */
class ReplyWidget extends WidgetType {
  constructor(
    readonly entry: number | null,
    /** The post its sparkle asks with, and whether it is pressed (`askUnder`); `null`: no sparkle. */
    readonly ask: { from: number; pressed: boolean; aside?: boolean } | null = null,
    /** The agent's name, in the sparkle's words: one that comes or changes draws the row again. */
    readonly whom: string | null = null,
  ) {
    super();
  }

  eq(other: ReplyWidget) {
    return other.entry === this.entry && other.ask?.from === this.ask?.from && other.ask?.pressed === this.ask?.pressed && other.ask?.aside === this.ask?.aside && other.whom === this.whom;
  }

  toDOM(view: EditorView) {
    const { entry } = this;
    // A row of its own under the text, the word at its right end. In the day
    // view the row has no height (Editor.tsx): the word hangs in the gap under
    // the entry and moves nothing as it comes and goes.
    const row = document.createElement("div");
    row.className = entry === null ? "cm-reply-row cm-reply-row-thread" : "cm-reply-row";
    // The row's right end: the sparkle, then the word, a finger's width apart (the developer,
    // 2026-12-25: "put this sparkle button right left to the Reply").
    const end = row.appendChild(document.createElement("span"));
    end.className = "cm-reply-end";
    const { ask } = this;
    if (ask) {
      end.appendChild(
        replyAsk(view, ask.pressed, () => {
          if (ask.aside) for (const a of view.state.facet(asideAt)) a.back(view, ask.from);
          else if (ask.pressed) takeBackAsk(view, ask.from);
          else askNow(view, ask.from);
        }),
      );
    }
    const button = end.appendChild(document.createElement("button"));
    button.className = entry === null ? "cm-thread-write" : "cm-thread-write cm-thread-reply";
    // Under a note it is a comment on the note.
    const note = view.state.facet(noteThreads);
    if (note) row.classList.add("cm-comment-row");
    button.textContent = note ? t("Comment…") : t("Reply…");
    button.title = keysHere(note ? t("Write a comment (Ctrl+Enter)") : entry === null ? t("Write a reply (Ctrl+Enter)") : t("Reply in a thread (Ctrl+Shift+Enter)"));
    button.onmousedown = (e) => e.preventDefault();
    button.onclick = () => {
      if (entry !== null) view.state.facet(replyStarter)?.(view, entry);
      else if (view.state.facet(threadReplier)?.(view)) view.focus();
    };
    // Under a note's comments, at the row's other end: all of them deleted in one press, asked first
    // (the developer, 2026-12-05).
    if (note && entry === null) {
      const clear = row.insertBefore(document.createElement("button"), end);
      clear.className = "cm-thread-write cm-comments-clear";
      clear.textContent = t("Clear comments");
      clear.title = t("Delete all of this note's comments");
      clear.onmousedown = (e) => e.preventDefault();
      clear.onclick = () => void askClearComments(view);
    }
    return row;
  }

  ignoreEvent() {
    return true;
  }
}

/**
 * Whether the agent is writing an answer in this text now (answers.ts). Its request deleted, the
 * pod stops the run (`drop_deleted`): clearing a note's comments says so before it does.
 */
export const answering = Facet.define<boolean, boolean>({ combine: (values) => values.some(Boolean) });

/** Asks before `clearComments`, saying how many go, and that the agent stops if it is answering. */
async function askClearComments(view: EditorView) {
  const n = view.state.field(markers).spans.length;
  const agent = agentName(view.state) ?? t("the agent");
  const message = view.state.facet(answering)
    ? n === 1
      ? t("The note's comment is deleted, on every device, and {agent} stops answering. The note itself stays as it is.", { agent })
      : t("The note's {n} comments are deleted, on every device, and {agent} stops answering. The note itself stays as it is.", { n, agent })
    : n === 1
      ? t("The note's comment is deleted, on every device. The note itself stays as it is.")
      : t("The note's {n} comments are deleted, on every device. The note itself stays as it is.", { n });
  const sure = await ask({
    title: t("Clear all comments?"),
    message,
    ok: t("Clear"),
    cancel: t("Keep them"),
  });
  if (sure) clearComments(view);
}

/**
 * Deletes every comment of a note's thread, and anything after the first,
 * folding the thread. Text before the first comment, if the file has any, is
 * kept. No user event: the marker guard leaves it alone, and one undo brings
 * the comments back while the note is open.
 */
export function clearComments(view: Pick<EditorView, "state" | "dispatch">): boolean {
  const { state } = view;
  const first = state.field(markers).spans[0];
  if (!first || state.readOnly || !state.facet(noteThreads)) return false;
  const before = state.sliceDoc(0, first.from).trimEnd();
  view.dispatch({ changes: { from: 0, to: state.doc.length, insert: before ? `${before}\n` : "" }, effects: setThread.of(null) });
  return true;
}

/**
 * "Reply…" under the last text of the posts from `from` to `to`, or nothing
 * when that is a marker's line (a post with no text yet). A block under the
 * line, not a widget in it (the developer's screenshots from the phone,
 * 2026-11-24): in the line, at its right end, it lay over the end of a row of
 * text that reached it, and the phone drew the cursor beside the word instead
 * of at the text's end.
 */
function replyAfterText(state: EditorState, from: number, to: number, entry: number | null, drawnTo = 0) {
  const line = state.doc.line(lastTextLine(state.doc, from, to));
  if (parseMarker(line.text)) return null;
  // `drawnTo`: the end of the blank lines drawn under the text, the cursor in them (a post going on
  // over several lines): the row goes under those too, not between the lines of the post being
  // written (the developer's screenshot, 2026-12-07: "Clear comments" and "Comment…" under a
  // comment's first line, the cursor two lines below them).
  const ask = askUnder(state, from, to);
  return Decoration.widget({ widget: new ReplyWidget(entry, ask, ask ? agentName(state) : null), side: 2, block: true }).range(Math.max(line.to, drawnTo));
}

/** In the thread view, the day before and after the thread, hidden, and the bar under it. */
// Ahead of the headers' decorations: the hidden range after the thread starts
// where the next entry's header does, and the header would win otherwise.
// The selection is read for the bar's "Reply…" (`offersThreadReply`).
const threadHidden = Prec.highest(EditorView.decorations.compute([threadField, "doc", "selection", markers, askingAt, asideAt, authors, clockFacet, footParts], (state) => {
  const note = state.facet(noteThreads);
  const scope = threadScope(state);
  if (!scope) {
    // A note's thread, folded: one line for all of it.
    const fold = noteFolded(state) ? noteFold(state, "folded", state.field(markers).spans.length) : null;
    return fold ? Decoration.set([Decoration.replace({ widget: fold, block: true }).range(0, state.doc.length)]) : Decoration.none;
  }
  const { doc } = state;
  // The blank lines under the thread's last text are hidden with the day
  // after it unless the cursor is in them (a reply just started, or the arrow
  // keys took it there): an empty line stood between the text and "Reply…"
  // (the developer, 2026-11-16).
  const text = hiddenTail(state, scope);
  const hide = text !== null;
  const hiddenFrom = text ? doc.line(text.number + 1).from : scope.to;
  const end = text ? text.to : scope.to === doc.length ? doc.length : scope.to - 1;
  // Side 2: after anything else drawn at the thread's end, Send above all
  // (send.ts, side 1; the developer, 2026-11-06). A note's thread has no day
  // to go back to: the line over it folds it.
  const ranges = note ? [] : [Decoration.widget({ widget: new ThreadBarWidget(), block: true, side: 2 }).range(end)];
  const reply = offersThreadReply(state) ? replyAfterText(state, scope.from, scope.to, null, hide ? 0 : end) : null;
  if (reply) ranges.unshift(reply);
  if (scope.from > 0) ranges.unshift(Decoration.replace({ block: true }).range(0, scope.from - 1));
  if (hide || scope.to < doc.length) ranges.push(Decoration.replace({ block: true }).range(hiddenFrom, doc.length));
  if (note) {
    const spans = state.field(markers).spans;
    const from = state.field(threadField)?.from;
    // The replies from before the last day, behind one line; or the line that folds the thread.
    const earlier = from === undefined ? null : noteFold(state, "earlier", spans.filter((s) => s.from < from).length);
    const fold = earlier ? null : noteFold(state, "open", spans.length);
    if (earlier && from !== undefined) ranges.push(Decoration.replace({ widget: earlier, block: true }).range(scope.from, from - 1));
    if (fold) ranges.push(Decoration.widget({ widget: fold, block: true, side: -2 }).range(scope.from));
  }
  return Decoration.set(ranges, true);
}));

/**
 * When a touch last ended in an editor. On a phone the browser sets the
 * cursor after a tap, and CodeMirror marks that selection `select.pointer`
 * only within 50 ms of the touch's start, so a slower one came as a plain
 * `select`: the thread didn't open, and typing into the reply was refused
 * (the developer's finding on the phone, 2026-11-07: "sometimes" a tap in a
 * reply didn't let them edit it). A plain `select` this soon after a touch
 * is the tap's.
 */
let touchedAt = 0;
const TAP_SELECTS_WITHIN_MS = 600;
const touchTracker = EditorView.domEventObservers({
  touchend() {
    touchedAt = Date.now();
  },
});

/** Whether `tr` moves the cursor by the pointer: a click, or a tap's selection set by the browser. */
function byPointer(tr: Transaction): boolean {
  return tr.isUserEvent("select.pointer") || (tr.annotation(Transaction.userEvent) === "select" && Date.now() - touchedAt < TAP_SELECTS_WITHIN_MS);
}

/** For tests: when a touch last ended (now, or 0 for long ago). */
export function touchedNow(at = Date.now()) {
  touchedAt = at;
}

/**
 * Keeps the thread view to its thread and the day view off replies, for the
 * user's edits: in a thread the cursor stays in it and edits outside it are
 * dropped; in the day view an edit into a thread is dropped (a thread is
 * read there, and written in its view), unless it takes whole threads along
 * (a selection across entries). Undo, redo and programmatic changes pass.
 */
const threadGuard = Prec.high(
  EditorState.transactionFilter.of((tr) => {
    const event = tr.annotation(Transaction.userEvent);
    if (tr.docChanged && event && !tr.isUserEvent("undo") && !tr.isUserEvent("redo")) {
      const start = tr.startState;
      const scope = threadScope(start);
      let refused = false;
      if (scope) {
        const { min, max } = threadBounds(start, scope);
        tr.changes.iterChangedRanges((fromA, toA) => {
          if (fromA < min || toA > max) refused = true;
        });
      } else {
        const spans = start.field(markers).spans;
        const threads = spans.filter((s, i) => s.marker.kind === "reply" && spans[i - 1]?.marker.kind === "entry");
        tr.changes.iterChangedRanges((fromA, toA) => {
          for (const reply of threads) {
            const end = entryEnd(spans, reply.from, start.doc.length);
            const whole = fromA <= reply.from && toA >= end;
            // Text added at the next entry's marker ends the thread's last reply.
            const into = fromA === toA ? fromA > reply.from && fromA <= end : fromA < end && toA > reply.from;
            if (into && !whole) refused = true;
          }
        });
      }
      if (refused) return [];
    }
    if (!tr.selection && !tr.docChanged) return tr;
    // In the day view, a click or tap in a reply opens its thread there, to
    // go on writing it. Not the arrow keys: moving through the day by
    // keyboard isn't drawn into threads.
    if (byPointer(tr) && !threadScope(tr.startState)) {
      const entry = threadAt(tr.state.field(markers).spans, tr.state.selection.main.head, tr.state.doc.length);
      const marker = entry === null ? null : parseMarker(tr.state.doc.lineAt(entry).text);
      if (entry !== null && marker) return [tr, { effects: setThread.of({ pos: entry, created: marker.created }), sequential: true }];
    }
    const scope = threadScope(tr.state);
    if (!scope) return tr;
    const bounds = threadBounds(tr.state, scope);
    const { min } = bounds;
    // A click or tap can't put the cursor in the blank lines under the
    // thread's last text while they are hidden: one under the thread (the
    // page's empty space, the foot's row) was clamped into them, and they
    // came up as a gap over "Reply…" that looked random (the developer,
    // 2026-11-18). It lands at the end of the text. The keys still go there
    // (Enter, the arrows), and so does a tap once they are drawn. An empty
    // post's line is never hidden so: its marker is the last text.
    const start = threadScope(tr.startState);
    const tail = !tr.docChanged && byPointer(tr) && start ? hiddenTail(tr.startState, start) : null;
    const max = tail && parseMarker(tail.text) === null ? Math.min(bounds.max, tail.to) : bounds.max;
    const sel = tr.state.selection;
    const clamp = (pos: number) => Math.max(min, Math.min(max, pos));
    if (sel.ranges.every((r) => clamp(r.anchor) === r.anchor && clamp(r.head) === r.head)) return tr;
    const ranges = sel.ranges.map((r) => EditorSelection.range(clamp(r.anchor), clamp(r.head)));
    return [tr, { selection: EditorSelection.create(ranges, sel.mainIndex), sequential: true }];
  }),
);


/** The marker start of the entry whose replies hold `pos` (a reply's header or text), or `null`. */
function threadAt(spans: Span[], pos: number, docLength: number): number | null {
  const entries = entrySpans(spans);
  const i = entryAt(entries, pos, docLength);
  if (i < 0) return null;
  const end = i + 1 < entries.length ? entries[i + 1].from : docLength;
  const first = spans.find((s) => s.from > entries[i].from && s.from < end);
  return first && pos >= first.from && pos < Math.max(end, first.to + 1) ? entries[i].from : null;
}

// "Reply…" in the day view, on one entry at a time, after its last text (the
// end of its own, or of its thread's last reply); it opens the thread with a
// new reply. Which entry is read from what is there now, with nothing kept
// from what I did before:
// - with a mouse, the entry under the pointer (`hoveredField`);
// - on a phone, which has no pointer, the entry the cursor is in (`replyTarget`).
// Until 2026-11-24 it was also shown at a tap and taken away at a typed
// letter, and for a few hours kept away from the entry I had typed in until
// the cursor left it: rules about what came before, each with its own way to
// go stale ("added & deleted the replies and that reply button is gone";
// on the phone "sometimes it show up sometimes it doesn't"). They were there
// to keep the word out of the way of writing when it stood after the last
// letter; at the right end of the row (Editor.tsx) it is out of the way.

const hoverThread = StateEffect.define<number | null>();

/** For tests: the pointer over the entry whose marker starts at `entry`, or off the day (`null`). */
export const hoverEntry = (view: EditorView, entry: number | null) => view.dispatch({ effects: hoverThread.of(entry) });

/** The entry under the pointer, by marker start. */
const hoveredField = StateField.define<number | null>({
  create: () => null,
  update(value, tr) {
    // Carried through a change; whether it is still an entry's marker is checked where it is drawn.
    if (value !== null && tr.docChanged) value = tr.changes.mapPos(value, 1, MapMode.TrackDel);
    for (const e of tr.effects) if (e.is(hoverThread)) value = e.value;
    return value;
  },
  provide: (field) =>
    EditorView.decorations.compute([field, "doc", "selection", threadField, askingAt, asideAt, markers, authors], (state) => {
      if (threadOpen(state) || state.readOnly) return Decoration.none;
      const entry = isPhone ? replyTarget(state) : state.field(field);
      if (entry === null || !offersReply(state, entry)) return Decoration.none;
      const spans = state.field(markers).spans;
      if (!spans.some((s) => s.from === entry && s.marker.kind === "entry")) return Decoration.none;
      const end = entryEnd(spans, entry, state.doc.length);
      // The entry's own request waiting for Ask (send.ts): its row is the entry's end, one choice
      // there, as in a thread's view. A reply's Ask row is its thread's, not drawn in the day.
      if (state.facet(askingAt).includes(entry)) return Decoration.none;
      // So with a reply the row's sparkle made a request: its Ask row is drawn in the day too (send.ts).
      const ask = askUnder(state, entry, end);
      if (ask?.pressed && state.facet(askingAt).includes(ask.from)) return Decoration.none;
      const reply = replyAfterText(state, entry, end, entry);
      return reply ? Decoration.set([reply]) : Decoration.none;
    }),
});

/** How much of an entry's header, in pixels from its top, counts as the entry above: the room where that entry's "Reply…" hangs, on the rule at 14px, its box ending at about 22px (`.cm-entry-ruled`, `.cm-thread-write` in Editor.tsx). */
const RULE_ROOM = 24;

const hoverTracker = ViewPlugin.fromClass(
  class {
    constructor(readonly view: EditorView) {}

    show(entry: number | null) {
      if (this.view.state.field(hoveredField) !== entry) this.view.dispatch({ effects: hoverThread.of(entry) });
    }
  },
  {
    eventHandlers: {
      mousemove(event) {
        const { state } = this.view;
        if (threadOpen(state) || state.facet(replyStarter) === null) return;
        // Over the button itself, the thread stays hovered.
        if (event.target instanceof Element && event.target.closest(".cm-reply-end")) return;
        const pos = this.view.posAtCoords({ x: event.clientX, y: event.clientY }, false);
        const entries = entrySpans(state.field(markers).spans);
        let i = entryAt(entries, pos, state.doc.length);
        // The room over an entry's rule is drawn by its header, and is where the entry above has its
        // "Reply…": the pointer there is still on the entry above. Otherwise the few pixels between
        // an entry's last row and the word counted as the next entry, and the word went as the
        // pointer came to it (the developer, 2026-11-26: "sometimes hovering over the Reply button
        // doesn't make it clickable").
        const ruled = event.target instanceof Element ? event.target.closest(".cm-entry-ruled") : null;
        if (ruled && i > 0 && event.clientY - ruled.getBoundingClientRect().top < RULE_ROOM) i--;
        this.show(i < 0 ? null : entries[i].from);
      },
      mouseleave() {
        this.show(null);
      },
    },
  },
);

// A long thread cut short in the day view: its last `SHOWN_REPLIES` replies
// show, and the earlier ones are one line, "5 earlier replies", which shows
// them all (the developer's wish, 2026-11-04: opening the thread's view for
// it was tried first). Display only, like the headers. A thread shown whole
// is cut short again once its earlier replies are scrolled out of sight and
// scrolling has stopped, so the day doesn't stay long. (Also at the scroll's
// top or end was tried: awkward.)

const SHOWN_REPLIES = 3;

/** Shows a cut-short thread whole: its entry's marker start. */
const showWhole = StateEffect.define<number>({ map: (pos, mapping) => mapping.mapPos(pos) });

/** Cuts threads shown whole short again: their entries' marker starts. */
const cutAgain = StateEffect.define<readonly number[]>();

/** The entries whose threads show whole, by marker start, following the document. */
const wholeField = StateField.define<readonly number[]>({
  create: () => [],
  update(value, tr) {
    let next = tr.docChanged ? value.map((pos) => tr.changes.mapPos(pos, 1)) : value;
    for (const e of tr.effects) {
      if (e.is(showWhole)) next = [...next, e.value];
      if (e.is(cutAgain)) next = next.filter((pos) => !e.value.includes(pos));
    }
    return next;
  },
});

/**
 * Where a thread's earlier replies are (those cut short): from its first
 * reply's marker to the end of the line before the first one shown; `null`
 * if it has no more than `SHOWN_REPLIES`.
 */
function earlierReplies(spans: Span[], entry: number): { from: number; to: number; count: number } | null {
  const i = spans.findIndex((s) => s.from === entry);
  if (i < 0) return null;
  let k = i + 1;
  while (k < spans.length && spans[k].marker.kind === "reply") k++;
  const replies = spans.slice(i + 1, k);
  const count = replies.length - SHOWN_REPLIES;
  return count > 0 ? { from: replies[0].from, to: replies[count].from - 1, count } : null;
}

/**
 * Cuts a thread shown whole short again once its earlier replies (the ones
 * that were cut) are out of sight. It waits until scrolling has stopped, and
 * keeps the text at the top of the view where it is, so the day doesn't jump
 * under the reader (the developer's finding, 2026-11-04).
 */
const cutWhenScrolled = ViewPlugin.fromClass(
  class {
    timer = 0;
    readonly onScroll = () => {
      window.clearTimeout(this.timer);
      if (this.view.state.field(wholeField).length) this.timer = window.setTimeout(() => this.check(), SCROLL_SETTLED_MS);
    };

    readonly stop: () => void;

    constructor(readonly view: EditorView) {
      this.stop = onScrolled(view, this.onScroll);
    }

    check() {
      const { view } = this;
      const whole = view.state.field(wholeField);
      if (whole.length === 0) return;
      const box = scrollerOf(view).getBoundingClientRect();
      const spans = view.state.field(markers).spans;
      const gone = whole.filter((pos) => {
        const earlier = earlierReplies(spans, pos);
        if (!earlier) return true;
        const top = view.documentTop + view.lineBlockAt(earlier.from).top;
        const bottom = view.documentTop + view.lineBlockAt(earlier.to).bottom;
        return bottom < box.top || top > box.bottom;
      });
      if (gone.length === 0) return;
      // The line at the top of the view, and how far above the view's top it starts.
      const anchor = view.lineBlockAtHeight(box.top - view.documentTop);
      const offset = view.documentTop + anchor.top - box.top;
      view.dispatch({ effects: [cutAgain.of(gone), EditorView.scrollIntoView(anchor.from, { y: "start", yMargin: offset })] });
    }

    destroy() {
      window.clearTimeout(this.timer);
      this.stop();
    }
  },
);

/** How long scrolling must have stopped before a thread is cut short again. */
const SCROLL_SETTLED_MS = 400;

class EarlierRepliesWidget extends WidgetType {
  constructor(
    readonly entry: number,
    readonly count: number,
  ) {
    super();
  }

  eq(other: EarlierRepliesWidget) {
    return other.entry === this.entry && other.count === this.count;
  }

  toDOM(view: EditorView) {
    const el = document.createElement("div");
    el.className = "cm-earlier-replies";
    const button = el.appendChild(document.createElement("button"));
    button.textContent = t("+{n} earlier", { n: this.count });
    button.title = this.count === 1 ? t("Show the 1 earlier reply") : t("Show the {n} earlier replies", { n: this.count });
    button.onmousedown = (e) => e.preventDefault();
    button.onclick = () => view.dispatch({ effects: showWhole.of(this.entry) });
    return el;
  }

  ignoreEvent() {
    return true;
  }
}

/** A folded thread's replies, as one muted line; a click unfolds it. */
class FoldedWidget extends WidgetType {
  constructor(
    readonly entry: number,
    readonly count: number,
    /** The last reply's author, if not me, and its time. */
    readonly last: string,
    /** Of the replies, those not seen yet (JOB-6). */
    readonly fresh = 0,
  ) {
    super();
  }

  eq(other: FoldedWidget) {
    return other.entry === this.entry && other.count === this.count && other.last === this.last && other.fresh === this.fresh;
  }

  toDOM(view: EditorView) {
    const el = document.createElement("div");
    el.className = this.fresh ? "cm-folded cm-folded-new" : "cm-folded";
    const button = el.appendChild(document.createElement("button"));
    // New replies in it stand out (the developer, 2026-11-06: a reply in a
    // folded or done thread is easily missed): "1 new reply · Iris 23:36".
    const what = this.fresh
      ? this.count > this.fresh
        ? (this.fresh === 1 ? t("1 new reply of {count}", { count: this.count }) : t("{n} new replies of {count}", { n: this.fresh, count: this.count }))
        : (this.fresh === 1 ? t("1 new reply") : t("{n} new replies", { n: this.fresh }))
      : (this.count === 1 ? t("1 reply") : t("{n} replies", { n: this.count }));
    // The name is as the day file has it (`by a1 "…"`), a synced file's
    // too: set as text, never as markup.
    button.innerHTML = CHEVRON_RIGHT;
    button.appendChild(document.createElement("span")).textContent = `${what} · ${this.last}`;
    button.title = t("Unfold the thread");
    button.onmousedown = (e) => e.preventDefault();
    button.onclick = () => toggleFold(view, this.entry);
    return el;
  }

  ignoreEvent() {
    return true;
  }
}

/**
 * A folded thread's replies: from its first reply's marker to the end of
 * its last reply's text (blank lines after it stay, as the gap before the
 * next entry); `null` if the entry has none.
 */
function foldedReplies(state: EditorState, spans: Span[], entry: number): { from: number; to: number; replies: Span[] } | null {
  const i = spans.findIndex((s) => s.from === entry);
  let k = i + 1;
  while (k < spans.length && spans[k].marker.kind === "reply") k++;
  const replies = spans.slice(i + 1, k);
  if (i < 0 || replies.length === 0) return null;
  const doc = state.doc;
  let line = doc.lineAt(k < spans.length ? spans[k].from - 1 : doc.length);
  while (line.from > replies[replies.length - 1].to && line.text.trim() === "") line = doc.line(line.number - 1);
  return { from: replies[0].from, to: line.to, replies };
}

/**
 * Each folded thread's replies, and the earlier replies of each long
 * thread, in the day view: replaced by one line.
 */
function cutShort(state: EditorState): DecorationSet {
  if (threadOpen(state) || state.facet(noteThreads)) return Decoration.none;
  const spans = state.field(markers).spans;
  const whole = state.field(wholeField);
  const names = state.field(authors, false) ?? {};
  const ranges: Range<Decoration>[] = [];
  for (const entry of spans) {
    if (entry.marker.kind === "entry" && isFolded(entry.marker.rest)) {
      const folded = foldedReplies(state, spans, entry.from);
      if (!folded) continue;
      const last = folded.replies[folded.replies.length - 1].marker;
      const id = authorOf(last.rest);
      const by = id === null ? "" : `${nameOf(last.rest) ?? names[id] ?? id} `;
      const fresh = folded.replies.filter((r) => isNew(r.marker.rest)).length;
      const widget = new FoldedWidget(entry.from, folded.replies.length, `${by}${stampText(last.created)}`, fresh);
      ranges.push(Decoration.replace({ widget, block: true }).range(folded.from, folded.to));
      continue;
    }
    if (entry.marker.kind !== "entry" || whole.includes(entry.from)) continue;
    const earlier = earlierReplies(spans, entry.from);
    if (!earlier) continue;
    const widget = new EarlierRepliesWidget(entry.from, earlier.count);
    ranges.push(Decoration.replace({ widget, block: true }).range(earlier.from, earlier.to));
  }
  return Decoration.set(ranges);
}

/** The cut-short replies, drawn over the headers in them (as `threadHidden`). */
const cutShortDrawn = Prec.highest(EditorView.decorations.compute([threadField, wholeField, authors, clockFacet, "doc"], cutShort));

/**
 * A folded note's thread takes no typing: its text isn't drawn, so a key
 * would change what I can't see. Changes that aren't mine (a sync, the
 * agent's answer, a reply started) go through.
 */
const foldedNoteGuard = EditorState.transactionFilter.of((tr) => {
  if (!tr.docChanged || !noteFolded(tr.startState)) return tr;
  return tr.isUserEvent("input") || tr.isUserEvent("delete") || tr.isUserEvent("move") ? [] : tr;
});

/** The hidden parts of the day while a thread is open, as ranges the cursor steps over. */
function hiddenRanges(state: EditorState): DecorationSet {
  const scope = threadScope(state);
  const hidden = Decoration.mark({});
  // A note's thread, folded: all of it.
  if (!scope) return noteFolded(state) && state.doc.length > 0 ? Decoration.set([hidden.range(0, state.doc.length)]) : Decoration.none;
  const ranges: Range<Decoration>[] = [];
  if (scope.from > 0) ranges.push(hidden.range(0, scope.from - 1));
  // A note's replies from before the last day, behind their line.
  const from = state.field(threadField, false)?.from;
  if (from !== undefined && from > scope.from) ranges.push(hidden.range(scope.from, from - 1));
  if (scope.to < state.doc.length) ranges.push(hidden.range(scope.to, state.doc.length));
  return Decoration.set(ranges);
}

/**
 * The text that isn't drawn now: a folded thread's replies, a long thread's
 * earlier ones, the day around an open thread. For what another file draws
 * under a line: a block widget at the end of a hidden range is outside it,
 * and a folded thread's last picture stayed on the page (the developer,
 * 2026-12-13). `notDrawnDeps` is what the ranges are computed from.
 */
export function notDrawn(state: EditorState): { from: number; to: number }[] {
  if (!state.field(markers, false)) return [];
  const ranges: { from: number; to: number }[] = [];
  for (const set of [cutShort(state), hiddenRanges(state)]) {
    for (const cursor = set.iter(); cursor.value; cursor.next()) ranges.push({ from: cursor.from, to: cursor.to });
  }
  return ranges;
}
export const notDrawnDeps = [threadField, wholeField, markers, "doc"] as const;

/**
 * The changes that take `new` out of the posts on screen (JOB-6): each new
 * post that `visible` says is in sight, given where it starts (its marker)
 * and where its last line with text ends, and that isn't hidden by a folded
 * or cut-short thread, or by an open thread around another. Empty if none.
 */
export function seenNewChanges(state: EditorState, visible: (from: number, to: number) => boolean): { from: number; to: number; insert: string }[] {
  const spans = state.field(markers, false)?.spans ?? [];
  const fresh = spans.filter((s) => isNew(s.marker.rest));
  if (fresh.length === 0) return [];
  const hidden = [cutShort(state), hiddenRanges(state)];
  const covered = (pos: number) =>
    hidden.some((set) => {
      let inside = false;
      set.between(pos, pos, (from, to) => {
        if (from <= pos && pos < to) inside = true;
      });
      return inside;
    });
  const { doc } = state;
  const end = (s: Span) => {
    const next = spans.find((o) => o.from > s.from);
    return doc.line(lastTextLine(doc, s.from, next ? next.from : doc.length)).to;
  };
  return fresh
    .filter((s) => !covered(s.from) && visible(s.from, end(s)))
    .map((s) => {
      const { created, edited, rest, kind } = s.marker;
      const words = rest.split(" ").filter((w) => w && w !== NEW);
      return { from: s.from, to: s.to, insert: markerLine(created, edited, words.join(" "), kind) };
    });
}

/**
 * Whether a post drawn from `top` to `bottom` is in sight in a box from
 * `boxTop` to `boxBottom`: two lines of it are (of `line` px each), or all
 * of it when it is shorter. Any part of it, not its header alone (the
 * developer, 2026-12-06, "why does this keep showing": a long answer read
 * from its middle or its end, as a thread's view opens at its end, never had
 * its header on screen and stayed new).
 */
export function inSight(top: number, bottom: number, boxTop: number, boxBottom: number, line: number): boolean {
  const shown = Math.min(bottom, boxBottom) - Math.max(top, boxTop);
  return shown > 0 && shown >= Math.min(bottom - top, 2 * line);
}

/**
 * Takes `new` out of the agent's posts once they have been on screen for
 * `SEEN_AFTER_MS` while the window is in view (JOB-6): a change to the
 * markers only, outside the undo history, which saves and syncs as any
 * change does, so the post is seen on every device. The timer starts again
 * on each scroll, change or resize, so a post scrolled past isn't counted.
 */
const seenNew = ViewPlugin.fromClass(
  class {
    timer = 0;
    constructor(readonly view: EditorView) {
      this.schedule();
    }
    update(u: ViewUpdate) {
      if (u.docChanged || u.viewportChanged || u.geometryChanged || u.focusChanged) this.schedule();
    }
    schedule() {
      window.clearTimeout(this.timer);
      const spans = this.view.state.field(markers, false)?.spans ?? [];
      if (this.view.state.readOnly || !spans.some((s) => isNew(s.marker.rest))) return;
      this.timer = window.setTimeout(() => this.check(), SEEN_AFTER_MS);
    }
    check() {
      if (document.visibilityState !== "visible") return this.schedule();
      const box = scrollerOf(this.view).getBoundingClientRect();
      // By the editor's blocks, not `coordsAtPos`: that has nothing for a line outside what is drawn.
      const { view } = this;
      const visible = (from: number, to: number) =>
        inSight(view.documentTop + view.lineBlockAt(from).top, view.documentTop + view.lineBlockAt(to).bottom, box.top, box.bottom, view.defaultLineHeight);
      const changes = seenNewChanges(this.view.state, visible);
      if (changes.length) this.view.dispatch({ changes, annotations: Transaction.addToHistory.of(false) });
    }
    destroy() {
      window.clearTimeout(this.timer);
    }
  },
  {
    eventObservers: {
      scroll() {
        this.schedule();
      },
    },
  },
);

/** The thread view's parts; `replyStarter` and the keys come with `dayLog`. */
const threads: Extension = [
  threadField,
  footParts,
  footReporter,
  hoveredField,
  hoverTracker,
  threadHidden,
  touchTracker,
  threadGuard,
  foldedNoteGuard,
  // The cursor can't step into the hidden day.
  EditorView.atomicRanges.of((view) => hiddenRanges(view.state)),
  wholeField,
  cutWhenScrolled,
  answerSources,
  cutShortDrawn,
  EditorView.atomicRanges.of((view) => cutShort(view.state)),
  seenNew,
  keymap.of([{ key: "Escape", run: closeThread }]),
];

/** Opens the thread of the entry at `pos` with a new reply (Reply); today only. */
type ReplyStarter = (view: EditorView, pos: number) => boolean;

const replyStarter = Facet.define<ReplyStarter, ReplyStarter | null>({ combine: (values) => values[0] ?? null });

/** Whether the entry whose marker starts at `pos` takes a reply now: on today, or a past day's addendum. */
const replyable = Facet.define<(state: EditorState, pos: number) => boolean, ((state: EditorState, pos: number) => boolean) | null>({
  combine: (values) => values[0] ?? null,
});

/** Whether Reply is offered for the entry at `entry` (its marker start). */
const offersReply = (state: EditorState, entry: number) => state.facet(replyStarter) !== null && (state.facet(replyable)?.(state, entry) ?? true);

/**
 * The entry the cursor is in, by marker start, if Reply can answer it: one
 * with text of its own, in the day view of today. Not an empty entry (one
 * just started, say), which would be left "Deleted" with a thread.
 */
function replyTarget(state: EditorState, head = state.selection.main.head): number | null {
  if (!state.facet(replyStarter) || threadOpen(state)) return null;
  const spans = state.field(markers).spans;
  const entries = entrySpans(spans);
  const i = entryAt(entries, head, state.doc.length);
  if (i < 0) return null;
  const entry = entries[i];
  if (!offersReply(state, entry.from)) return null;
  const next = spans.find((s) => s.from > entry.from);
  return state.sliceDoc(entry.to, next ? next.from : state.doc.length).trim() ? entry.from : null;
}

/** Whether Reply would answer the entry the cursor is in. */
export const canReplyHere = (state: EditorState) => replyTarget(state) !== null;

/**
 * Reply to the entry the cursor is in: its thread's view opens with a new
 * reply (Ctrl+Shift+Enter). Today only.
 */
export const replyHere: Command = (view) => {
  const entry = replyTarget(view.state);
  return entry !== null && view.state.facet(replyStarter)!(view, entry);
};

/** Where text typed at `pos`, on a header's edge, should go instead. */
function moveInsert(doc: Text, spans: Protected[], pos: number, text: string): TransactionSpec | null {
  const span = spans.find((s) => pos >= s.from && pos <= s.to)!;
  if (pos === span.from) {
    // At the start of a header: the text ends the entry above.
    return insertAt(span.from, text + "\n", text.length);
  }
  if (pos !== span.to) return null;
  if (span.to === doc.length) return insertAt(span.to, "\n" + text, text.length + 1);
  const next = span.to + 1;
  // An empty entry followed directly by another header: give the text a line.
  if (spans.some((s) => s.from === next)) return insertAt(next, text + "\n", text.length);
  return insertAt(next, text, text.length);
}

function insertAt(pos: number, insert: string, cursorOffset: number): TransactionSpec {
  return {
    changes: { from: pos, insert },
    selection: { anchor: pos + cursorOffset },
    scrollIntoView: true,
    userEvent: "input",
  };
}

// Starting new entries. The time comes from the webview's clock, not Rust:
// an entry that starts on a keystroke has to appear in that same keystroke.


/** A marker line, without line break; mirrors `marker_line` and `reply_marker_line` in daylog.rs. */
export function markerLine(created: string, edited: string | null = null, rest = "", kind: MarkerKind = "entry"): string {
  let line = `<!-- ${kind} ${created}`;
  if (edited) line += ` edited ${edited}`;
  if (rest) line += ` ${rest}`;
  return line + " -->";
}

const pad = (n: number) => String(n).padStart(2, "0");
const localDate = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
const localTime = (d: Date) => `${pad(d.getHours())}:${pad(d.getMinutes())}`;

/**
 * The journal's day at `now`: the local date, except that before `dayStart`
 * (an hour, 0-23) it is still the previous day. Mirrors `day_of` in
 * journal.rs, which decides what "today" is.
 */
export function journalDate(now: Date, dayStart: number): string {
  if (now.getHours() >= dayStart) return localDate(now);
  return localDate(new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1));
}

/**
 * The whole minutes left, rounded up, before the day of `date` ends at the
 * journal's day start (`dayStart`, an hour) the next calendar day; `null`
 * once it has ended or for a key that isn't a date. For "10 min left"
 * (past-days epic, PD-2).
 */
export function minutesLeft(date: string, now: Date, dayStart: number): number | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
  if (!m) return null;
  const end = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]) + 1, dayStart);
  const left = Math.ceil((end.getTime() - now.getTime()) / 60_000);
  return left > 0 ? left : null;
}

/**
 * Whether the file of `date` takes new entries at `now`: today's day, or a
 * note's chat (TOP-5), whose key (`notes/<name>/chat`) stands for a date
 * and is never over. Its markers all carry their date, as the key is none.
 */
export function isLive(date: string, now: Date, dayStart: number): boolean {
  return date.startsWith("notes/") || journalDate(now, dayStart) === date;
}

/** `now` as a marker stamp in the file of `fileDate`: the time, plus the date if it is another. */
export function stampAt(now: Date, fileDate: string): string {
  return localDate(now) === fileDate ? localTime(now) : `${localDate(now)} ${localTime(now)}`;
}

/**
 * `stamp` (`HH:MM`, or `YYYY-MM-DD HH:MM`), or the first minute after it
 * no entry of the day was created at, as the core's `daylog::free_stamp`:
 * an entry is known by its minute (its links, a note's New,
 * its "N"s), so two in one minute were taken for one (the developer's
 * finding, 2026-11-11: a screenshot logged in the minute of a question
 * showed the question's notes). As it is when the day's last minute is
 * taken too.
 */
export function freeStamp(state: EditorState, stamp: string): string {
  const taken = new Set(state.field(markers).spans.filter((s) => s.marker.kind === "entry").map((s) => s.marker.created));
  const at = stamp.lastIndexOf(" ");
  const [day, time] = at < 0 ? ["", stamp] : [stamp.slice(0, at), stamp.slice(at + 1)];
  const [h, m] = time.split(":").map(Number);
  if (!Number.isInteger(h) || !Number.isInteger(m)) return stamp;
  for (let minute = h * 60 + m; minute < 24 * 60; minute++) {
    const t = `${pad(Math.floor(minute / 60))}:${pad(minute % 60)}`;
    const candidate = day ? `${day} ${t}` : t;
    if (!taken.has(candidate)) return candidate;
  }
  return stamp;
}

/**
 * The number of the last line with text from `from` up to `to` (a line's
 * start, or the end), or 0 if every line there is blank.
 */
function lastTextLine(doc: Text, from = 0, to = doc.length): number {
  const first = doc.lineAt(from).number;
  const last = to >= doc.length ? doc.lines : doc.lineAt(to).number - 1;
  for (let n = last; n >= first; n--) if (doc.line(n).text.trim() !== "") return n;
  return 0;
}

/**
 * Starts a new entry stamped `now` at the end of the document and puts the
 * cursor under it, wherever the cursor was. The marker goes on the line right
 * after the last text, dropping blank lines after it. If the last entry is still empty, the cursor goes there instead
 * of adding another one. Does nothing and returns false once the journal's
 * day (see `journalDate`) is no longer `date`: the open day was today, but
 * the day has ended. After midnight and before a later day start, the marker
 * carries the calendar date.
 *
 * In a thread's view it starts a new reply at the end of the thread instead,
 * the same way; when entries follow the thread, the blank lines before them
 * stay, and the new reply gets a line of its own.
 */
/** Set on the transaction of `startEntry`: on a phone, a marker started and not yet written under (`phoneEntry`). */
const entryStarted = StateEffect.define<null>();

/**
 * Set while the app's own image picker is open (true) and after its images
 * are in (false). The picker takes the focus from the page, and:
 * - on a phone, the blur would drop the empty reply or entry the photo is
 *   for (`phoneEntry`), putting the photo in the one before (the developer,
 *   2026-11-07);
 * - the focus coming back from it is not my coming back to the log
 *   (`newPrompt`): text, then photos for it, made the photos a new entry
 *   (the developer, 2026-11-08).
 */
export const holdStarted = StateEffect.define<boolean>();

export function startEntry(view: EditorView, date: string, dayStart: number, now = new Date()): boolean {
  if (!isLive(date, now, dayStart) && !addendumOpen(view.state)) return false;
  // A note's thread, folded: unfolded, and the reply goes at its end.
  if (noteFolded(view.state)) showNoteThread(view);
  const doc = view.state.doc;
  const scope = scopeOf(view.state);
  const n = lastTextLine(doc, scope.from, scope.to);
  const stamp = stampAt(now, date);
  const marker = markerLine(scope.kind === "entry" ? freeStamp(view.state, stamp) : stamp, null, "", scope.kind);
  const empty = n > 0 && parseMarker(doc.line(n).text)?.kind === scope.kind;
  if (scope.to < doc.length) {
    // A thread with entries after it; its marker line has text, so n > 0.
    const line = doc.line(n);
    const below = doc.line(Math.min(n + 1, doc.lines));
    const spec: TransactionSpec =
      empty && below.from < scope.to && below.number > n
        ? { selection: { anchor: below.from } }
        : empty
          ? { changes: { from: line.to, insert: "\n" }, selection: { anchor: line.to + 1 } }
          : { changes: { from: line.to, insert: `\n${marker}\n` }, selection: { anchor: line.to + marker.length + 2 } };
    view.dispatch({ ...spec, effects: entryStarted.of(null), scrollIntoView: true });
    return true;
  }
  let from = doc.length;
  let insert: string;
  if (empty) {
    insert = n === doc.lines ? "\n" : "";
  } else if (n === 0) {
    // Only blank lines: the marker goes on a line of its own.
    insert = (doc.line(doc.lines).length > 0 ? "\n" : "") + marker + "\n";
  } else {
    // Right under the last text; blank lines after it go.
    if (n < doc.lines) from = doc.line(n + 1).from;
    insert = (n === doc.lines ? "\n" : "") + marker + "\n";
  }
  // No user event: the guard above would move text typed at a marker's edge.
  view.dispatch({
    changes: { from, to: doc.length, insert },
    selection: { anchor: from + insert.length },
    effects: entryStarted.of(null),
    scrollIntoView: true,
  });
  return true;
}

/**
 * The big "+": always a new entry on the day, never a reply. A thread's
 * view left open is closed first, or `startEntry` would start a reply in it
 * (the developer's finding, 2026-11-29); Ctrl+Enter keeps starting a reply
 * there. A past day's addendum thread stays open: there the "+" adds to it.
 */
export function startNewEntry(view: EditorView, date: string, dayStart: number, now = new Date()): boolean {
  if (!addendumOpen(view.state)) closeThread(view);
  return startEntry(view, date, dayStart, now);
}

/**
 * The addendum's icon (past-days epic, PD-3): starts the day's addendum at
 * the end of the file, dated now, with the cursor in its text, in the day
 * view; if the day has one, scrolls to it instead. Not in its thread's
 * view: there, writing under an empty entry starts a reply, which left the
 * entry "Deleted" with my text in a reply (the developer, 2026-11-10).
 * Reply opens its thread, as on today. Programmatic, so
 * the past day's freeze lets it through; left empty, it goes as an empty
 * entry does (`tidyLeftEntry`, or on a phone `phoneEntry`).
 */
export function addAddendum(view: EditorView, date: string, now = new Date()): boolean {
  const { state } = view;
  const there = addendumRanges(state).at(-1);
  if (there) {
    view.dispatch({ effects: EditorView.scrollIntoView(there.from, { y: "start", yMargin: 48 }) });
    return true;
  }
  const doc = state.doc;
  const lead = doc.length === 0 || doc.sliceString(doc.length - 1) === "\n" ? "" : "\n";
  const marker = markerLine(stampAt(now, date), null, ADDENDUM, "entry");
  const insert = `${lead}${marker}\n`;
  view.dispatch({
    changes: { from: doc.length, insert },
    selection: { anchor: doc.length + insert.length },
    effects: [entryStarted.of(null), ...(state.field(threadField, false) ? [setThread.of(null)] : [])],
    scrollIntoView: true,
  });
  view.focus();
  return true;
}

/**
 * Starts a new entry, as typing there would, when content arrives at `from`
 * on today when one is due (see `dayLog`). Returns whether it did.
 */
type EntryStarter = (view: EditorView, from: number, now: Date) => boolean;

const entryStarter = Facet.define<EntryStarter, EntryStarter | null>({ combine: (values) => values[0] ?? null });

/**
 * For content added other than by typing (a dropped image): starts a new
 * entry first if typing at the cursor would. Only today has the rule; on
 * other days this does nothing.
 */
export function startEntryForInsert(view: EditorView, now = new Date()): boolean {
  const start = view.state.facet(entryStarter);
  return start ? start(view, view.state.selection.main.head, now) : false;
}

/** A marker stamp (`HH:MM`, or `YYYY-MM-DD HH:MM`) in the file of `fileDate`, as a local time. */
function stampTime(stamp: string, fileDate: string): Date {
  const [day, time] = stamp.includes(" ") ? stamp.split(" ") : [fileDate, stamp];
  const [y, m, d] = day.split("-").map(Number);
  const [h, min] = time.split(":").map(Number);
  return new Date(y, m - 1, d, h, min);
}

/**
 * Set when I come back to the log (`returned` in `dayLog`): true when the
 * note gets the focus other than by a click in the last entry, the page
 * comes back into view, or a click lands below the last text; false when
 * a click lands in the last entry's text.
 */
const cameBack = StateEffect.define<boolean>();

/**
 * Whether text added at the end of today's log now starts a new entry: I
 * came back to the log and haven't written in its last entry since
 * (`returned`), or the day has no entry yet. Not when the last entry is
 * still empty (its header is the last text): the text goes into it instead.
 * Until 2026-11-08 this was a pause of 15 minutes after the last entry's
 * update time; with threads holding a subject, a log is short, and the
 * pause made it hard to tell where typing would go (the developer).
 */
function newEntryDue(state: EditorState, returned: boolean): boolean {
  const doc = state.doc;
  const scope = scopeOf(state);
  const n = lastTextLine(doc, scope.from, scope.to);
  if (n > 0 && parseMarker(doc.line(n).text)?.kind === scope.kind) return false;
  const last = state.field(markers).spans.filter((s) => s.from >= scope.from && s.from < scope.to).at(-1);
  if (!last) return true;
  // A thread's view: a reply starts from "Reply…" or Ctrl+Enter, and text
  // typed at its end goes on with the post it is under, come back or not.
  // Until 2026-11-16 it started a reply as at the day's end, by `returned`,
  // which nothing in a thread shows: the same keys went on with my reply or
  // started another by where I had last clicked, and a new paragraph of the
  // entry became a reply. Under the agent's post alone it is a reply of
  // mine: its words are its own, so it can't be more of them.
  if (scope.kind === "reply") return isAgent(authorOf(last.marker.rest) ?? "");
  // The day view: the last entry has a thread, which is answered in its own
  // view, so the day goes on in a new entry. A thread's view without replies:
  // text at its end is the first reply.
  if (last.marker.kind !== scope.kind) return true;
  // The last post is the agent's: its words are its own (`agentReadOnly`),
  // so what I type under it is a new post of mine, come back or not (the
  // developer, 2026-11-14: a letter typed as the answer landed under my
  // reply stayed at the answer's end).
  if (isAgent(authorOf(last.marker.rest) ?? "")) return true;
  return returned;
}

/** The last entry of the open scope (the day, or the open thread's replies), if it is of the scope's kind. */
function lastOfScope(state: EditorState) {
  const scope = scopeOf(state);
  const last = state.field(markers).spans.filter((s) => s.from >= scope.from && s.from < scope.to).at(-1);
  return last && last.marker.kind === scope.kind ? last : undefined;
}

/**
 * Whether a user edit writes in the last entry of the open scope (a
 * continuation of it): line breaks and spaces below its text don't count,
 * since that is where a new entry is about to start.
 */
function wroteInLast(tr: Transaction): boolean {
  if (!tr.docChanged || !tr.annotation(Transaction.userEvent) || tr.isUserEvent("undo") || tr.isUserEvent("redo")) return false;
  const start = tr.startState;
  const last = lastOfScope(start);
  if (!last) return false;
  const scope = scopeOf(start);
  const n = lastTextLine(start.doc, scope.from, scope.to);
  const logEnd = n > 0 ? start.doc.line(n).to : scope.to;
  let wrote = false;
  tr.changes.iterChanges((fromA, toA, _fromB, _toB, inserted) => {
    if (fromA >= logEnd && !inserted.toString().trim() && !start.sliceDoc(fromA, toA).trim()) return;
    if (toA > last.to && fromA <= scope.to) wrote = true;
  });
  return wrote;
}

/**
 * Where the new entry's header is drawn now (`newShown`): the start of the line a new entry
 * would be written on, or `null` with no header up. For send.ts: an Ask row under the day's
 * last post stays over that line, which is the next entry's, not the post's.
 */
export const newEntryAt = Facet.define<number | null, number | null>({ combine: (values) => values.find((v) => v !== null) ?? null });

// The new entry's header: once a new entry is due (see `newEntryDue`) and the
// note has focus, a header with the time it will get is drawn on the line below the last text,
// and that line is where the new entry is written. The header is display
// only; the real marker is written with the first character typed there. The
// end of the last text itself still belongs to the last entry. If the log
// ends right after its last character, a line break is added at the end so
// that the new entry has a line of its own (just a final line break; not an
// edit). Focusing the note from the keyboard or another window moves the
// cursor under the header; a click puts the cursor where it lands, and the
// header stays until a new entry is written or the last one is updated again.

/** Puts the new entry's header up with this time (`HH:MM`), or takes it down (null). */
const showNew = StateEffect.define<string | null>();

/**
 * Where the "new" header goes: above the first line below the last text
 * (`below`), or at the very end until a line break is added there. `null` in
 * a thread with entries after it and no blank line under its text.
 */
function newLine(state: EditorState): { pos: number; below: boolean } | null {
  const { doc } = state;
  const scope = scopeOf(state);
  const n = lastTextLine(doc, scope.from, scope.to);
  const below = n < doc.lines && (scope.to === doc.length || doc.line(n + 1).from < scope.to);
  if (below) return { pos: doc.line(n + 1).from, below };
  return scope.to === doc.length ? { pos: doc.length, below } : null;
}

class NewEntryWidget extends WidgetType {
  /**
   * `ruled`: the rule an entry after the day's first has (`HeaderWidget`),
   * drawn already, so typing the first letter doesn't push the line down
   * (the developer, 2026-11-23).
   */
  constructor(readonly time: string, readonly ruled = false) {
    super();
  }

  /** The clock it was drawn with (clock.ts). */
  readonly clock = clockTime("13:00");

  eq(other: NewEntryWidget) {
    return other.time === this.time && other.clock === this.clock && other.ruled === this.ruled;
  }

  toDOM(view: EditorView) {
    const el = document.createElement("div");
    el.className = this.ruled ? "cm-entry-header cm-entry-ruled" : "cm-entry-header";
    const label = el.appendChild(document.createElement("span"));
    label.className = "cm-entry-time cm-new-label";
    // The time the entry will get (the developer, 2026-11-08: "new" said
    // nothing about when; the log should just have its time), as headers
    // show it: "21:51, Nov 10" on another day (a past day's addendum).
    label.textContent = stampText(this.time);
    // A click on it puts the cursor on the line under it, where it writes.
    el.onmousedown = (event) => {
      event.preventDefault();
      view.dispatch({ selection: { anchor: view.state.doc.length } });
      view.focus();
    };
    return el;
  }

  ignoreEvent() {
    return true;
  }
}

/** An entry's text and `edited` before its first stamp in this session; `pos` is its marker's start. */
type Baseline = { pos: number; body: string; edited: string | null };

const addBaseline = StateEffect.define<Baseline>();
const dropBaseline = StateEffect.define<number>();

/** Baselines of the entries stamped in this session, following the document; dropped with their marker. */
const baselines = StateField.define<Baseline[]>({
  create: () => [],
  update: (value, tr) => {
    let next = value;
    if (tr.docChanged) {
      next = value.flatMap((b) => {
        // Restamping replaces the marker line, so it is checked for, not tracked.
        const pos = tr.changes.mapPos(b.pos, -1);
        const line = tr.newDoc.lineAt(pos);
        return line.from === pos && parseMarker(line.text) ? [{ ...b, pos }] : [];
      });
    }
    for (const e of tr.effects) {
      if (e.is(addBaseline)) next = [...next.filter((b) => b.pos !== e.value.pos), e.value];
      if (e.is(dropBaseline)) next = next.filter((b) => b.pos !== e.value);
    }
    return next;
  },
});

/** Whether text added or removed is an edit that stamps: anything but spaces and tabs (a line break counts, 2026-10-24). */
export const isEdit = (text: string) => /[^ \t]/.test(text);

/** A text without the spaces and tabs that `isEdit` ignores: runs of them as one space, none at line ends. */
const squeeze = (s: string) => s.replace(/[ \t]+/g, " ").replace(/ (?=\n|$)/g, "").replace(/(^|\n) /g, "$1");

/** Whether two texts differ in spaces and tabs only. */
export const sameText = (a: string, b: string) => squeeze(a) === squeeze(b);

// A stamp waits while an input method composes: rewriting the marker line in
// the transaction of a composing keystroke makes Gboard start over, so Korean
// "이" is saved as "ㅇㅣ". The waiting stamp goes in after a quiet moment, on
// its own and outside the undo history.
type HeldStamp = { from: number; to: number; insert: string };
const holdStamps = StateEffect.define<readonly HeldStamp[]>({
  map: (held, mapping) => held.map((h) => ({ ...h, from: mapping.mapPos(h.from), to: mapping.mapPos(h.to) })),
});
/** Drops the stamp waiting for the marker at this position: the text is back to what it was. */
export const dropHeldStamp = StateEffect.define<number>({ map: (pos, mapping) => mapping.mapPos(pos) });
const clearHeldStamps = StateEffect.define<null>();

const heldField = StateField.define<readonly HeldStamp[]>({
  create: () => [],
  update(value, tr) {
    let held = value;
    if (tr.docChanged) {
      // A marker changed meanwhile has what it should: its own stamp, or none.
      held = held
        .filter((h) => !tr.changes.touchesRange(h.from, h.to))
        .map((h) => ({ ...h, from: tr.changes.mapPos(h.from), to: tr.changes.mapPos(h.to) }));
    }
    for (const e of tr.effects) {
      if (e.is(clearHeldStamps)) held = [];
      if (e.is(dropHeldStamp)) held = held.filter((h) => h.from !== e.value);
      if (e.is(holdStamps)) held = [...held.filter((h) => !e.value.some((n) => n.from === h.from)), ...e.value];
    }
    return held;
  },
});

const HELD_STAMP_MS = 1000;

const writeHeldStamps = ViewPlugin.fromClass(
  class {
    timer = 0;
    constructor(readonly view: EditorView) {}

    update(update: ViewUpdate) {
      if (!update.docChanged && this.timer) return;
      if (update.state.field(heldField).length === 0) return;
      window.clearTimeout(this.timer);
      this.timer = window.setTimeout(() => this.write(), HELD_STAMP_MS);
    }

    write() {
      window.clearTimeout(this.timer);
      this.timer = 0;
      const held = this.view.state.field(heldField);
      if (held.length === 0) return;
      if (this.view.composing) {
        this.timer = window.setTimeout(() => this.write(), HELD_STAMP_MS);
        return;
      }
      this.view.dispatch({ changes: [...held], effects: clearHeldStamps.of(null), annotations: Transaction.addToHistory.of(false) });
    }

    destroy() {
      window.clearTimeout(this.timer);
    }
  },
  {
    eventHandlers: {
      blur() {
        this.write();
      },
    },
  },
);

/** Stamps waiting for a composition to end; both kinds of stamp use it (see `withStamps`). */
export const heldStamps: Extension = [heldField, writeHeldStamps];

/** The result of a stamp filter: the edit with its marker changes, which wait if it is composing. */
export function withStamps(tr: Transaction, changes: readonly HeldStamp[], effects: readonly StateEffect<unknown>[]): Transaction | TransactionSpec[] {
  if (changes.length === 0 && effects.length === 0) return tr;
  if (tr.isUserEvent("input.type.compose")) return [tr, { effects: [...effects, holdStamps.of(changes)], sequential: true }];
  return [tr, { changes: [...changes], effects: [...effects], sequential: true }];
}

/**
 * Entry behaviour that depends on the day and on time: edit stamps for every
 * day, and new entries each time I come back, for today (`today`).
 *
 * Edit stamps: a user edit to an entry's text (`isEdit`: more than spaces
 * and tabs; on today not line breaks after the last text) sets `edited` in its marker to
 * now, with the date when that is not the calendar date of the file. The
 * marker change joins the edit's transaction, so Ctrl+Z takes back both.
 * Today's last entry is stamped too, so the file records when it was last
 * written; an edit in the minute the entry was
 * created adds no stamp. Undo, redo and programmatic changes are
 * not stamped, and neither is text before the first entry, which has no
 * marker. An edit that brings an entry's text back to what it was before
 * its first stamp in this session (spaces and tabs aside) puts back the stamp it
 * had then (`baselines`), so typing and deleting it again leaves no trace.
 *
 * New entries each time I come back (today only): when a new entry is due
 * (see `newEntryDue`), text typed at the end of the log (below the last
 * line with text) gets a new entry header first, and a header with the
 * time shows there while the note has focus. Spaces alone don't start one.
 * The header and the typed text are separate undo steps: Ctrl+Z takes back the
 * text, then the header. Only typed text and inserted images
 * (`startEntryForInsert`) and pasted text count.
 */
export function dayLog(opts: {
  date: string;
  today: boolean;
  /** The journal's day start, read when needed: it can change while the day is open. */
  dayStart: () => number;
}): Extension {
  const { date, today, dayStart } = opts;

  // Whether I came back to the log and haven't written in its last entry
  // since (`cameBack`). Opening a thread's view, or going back to the day,
  // is coming back too.
  const returned = StateField.define<boolean>({
    create: () => false,
    update: (value, tr) => {
      for (const e of tr.effects) if (e.is(cameBack) || e.is(setThread)) value = e.is(cameBack) ? e.value : true;
      return value && wroteInLast(tr) ? false : value;
    },
  });
  const due = (state: EditorState) => newEntryDue(state, state.field(returned));

  // Runs after the marker guard: CodeMirror applies transaction filters from
  // the lowest precedence to the highest.
  const stamp = Prec.highest(
    EditorState.transactionFilter.of((tr) => {
      if (!tr.docChanged && tr.selection) return tidyLeftEntry(tr);
      if (!tr.docChanged || !tr.annotation(Transaction.userEvent)) return tr;
      if (tr.isUserEvent("undo") || tr.isUserEvent("redo")) return tr;
      const start = tr.startState;
      const spans = start.field(markers).spans;
      if (spans.length === 0) return tr;
      const edited = stampAt(new Date(), date);

      // Entry i's body runs from the end of its marker line to the next marker.
      const touched = new Set<number>();
      // On today, line breaks after the last text are where a new entry is
      // about to start: they don't stamp the last entry: the file keeps
      // the time it was last written.
      const scope = scopeOf(start);
      const n = lastTextLine(start.doc, scope.from, scope.to);
      const logEnd = today && n > 0 ? start.doc.line(n).to : start.doc.length + 1;
      tr.changes.iterChanges((fromA, toA, _fromB, _toB, inserted) => {
        const removed = start.sliceDoc(fromA, toA);
        if (!isEdit(inserted.toString()) && !isEdit(removed)) return;
        if (fromA >= logEnd && !inserted.toString().trim() && !removed.trim()) return;
        spans.forEach((span, i) => {
          const last = i === spans.length - 1;
          const bodyEnd = last ? start.doc.length : spans[i + 1].from;
          // Text inserted right before the next marker still ends this entry;
          // a deletion starting there belongs to the next one.
          const inBody = fromA < bodyEnd || (fromA === bodyEnd && (last || fromA === toA));
          if (inBody && toA > span.to) touched.add(i);
        });
      });

      const changes: { from: number; to: number; insert: string }[] = [];
      const effects: StateEffect<unknown>[] = [];
      const known = start.field(baselines);
      for (const i of touched) {
        const span = spans[i];
        const last = i === spans.length - 1;
        const bodyEnd = last ? start.doc.length : spans[i + 1].from;
        const pos = tr.changes.mapPos(span.from);
        const base = known.find((b) => b.pos === span.from);
        const body = tr.newDoc.sliceString(tr.changes.mapPos(span.to, -1), last ? tr.newDoc.length : tr.changes.mapPos(bodyEnd, 1));
        if (base && sameText(body, base.body)) {
          // Back to the text before the first stamp: back to its stamp.
          effects.push(dropBaseline.of(pos), dropHeldStamp.of(pos));
          if (span.marker.edited !== base.edited && !tr.changes.touchesRange(span.from, span.to)) {
            changes.push({ from: pos, to: tr.changes.mapPos(span.to), insert: markerLine(span.marker.created, base.edited, span.marker.rest, span.marker.kind) });
          }
          continue;
        }
        if (span.marker.edited === edited) continue;
        if (!span.marker.edited && span.marker.created === edited) continue;
        // A marker removed or changed by this edit is left alone.
        if (tr.changes.touchesRange(span.from, span.to)) continue;
        changes.push({
          from: tr.changes.mapPos(span.from),
          to: tr.changes.mapPos(span.to),
          insert: markerLine(span.marker.created, edited, span.marker.rest, span.marker.kind),
        });
        if (!base) effects.push(addBaseline.of({ pos, body: start.sliceDoc(span.to, bodyEnd), edited: span.marker.edited }));
      }
      return withStamps(tr, changes, effects);
    }),
  );

  // The rest starts new entries and replies. Installed on every day: on a
  // past day each part checks first whether the day is live or its
  // addendum's thread is open (`startEntry`, `newPrompt`, `reply`), so only
  // the addendum takes new replies there (past-days epic, PD-3).

  /** Whether `pos` is below all the text (of the open thread, in its view), where a new entry or reply is written. */
  const atEnd = (state: EditorState, pos: number) => {
    const scope = scopeOf(state);
    const n = lastTextLine(state.doc, scope.from, scope.to);
    return n === 0 || (pos > state.doc.line(n).to && pos <= scope.to);
  };

  const autoStart: EntryStarter = (view, from, now) => {
    if (noteFolded(view.state) || !due(view.state) || !atEnd(view.state, from)) return false;
    return startEntry(view, date, dayStart(), now);
  };

  const autoEntry = EditorView.inputHandler.of((view, from, to, text) => {
    if (from !== to || view.state.selection.ranges.length > 1) return false;
    // A space doesn't start an entry; the first real character does.
    if (!text.trim() || !autoStart(view, from, new Date())) return false;
    const end = view.state.selection.main.head;
    view.dispatch({
      changes: { from: end, insert: text },
      selection: { anchor: end + text.length },
      scrollIntoView: true,
      userEvent: "input.type",
    });
    return true;
  });

  // Pasted text starts the new entry as typing does: its header is up, so
  // that is where it goes (the developer, 2026-11-08: a paste there did
  // nothing until a letter was typed; it went into the last entry, and
  // after a thread it was refused, its replies being guarded). The entry is
  // put in first; CodeMirror's own paste then puts the text at the cursor,
  // which is in it. Ctrl+V and the menu's Paste both come here.
  const pasteEntry = EditorView.domEventHandlers({
    paste(event, view) {
      const text = event.clipboardData?.getData("text/plain") ?? "";
      const { ranges, main } = view.state.selection;
      if (text.trim() && ranges.length === 1 && main.empty) autoStart(view, main.head, new Date());
      return false;
    },
  });

  // On a phone every word is an input method's composition, and a marker
  // written during one makes Gboard start over: Korean "이" is saved as "ㅇㅣ".
  // So there the marker goes in when the cursor lands where a new entry (a
  // new reply, in a thread's view) would start, before any letter, and comes
  // out again if the keyboard closes with nothing written. So does a marker
  // put in by a button (the "+", the edit bar's new entry, Reply).
  const phoneEntry = ViewPlugin.fromClass(
    class {
      /** The marker put in here and not written under yet: its start, following the document. */
      started: number | null = null;
      /** Held by `holdStarted`: a blur leaves the started marker alone. */
      held = false;
      timer = 0;

      constructor(readonly view: EditorView) {}

      ready() {
        const { state, hasFocus, composing } = this.view;
        const { main } = state.selection;
        return hasFocus && !composing && main.empty && !noteFolded(state) && atEnd(state, main.head) && due(state);
      }

      update(update: ViewUpdate) {
        for (const tr of update.transactions) for (const e of tr.effects) if (e.is(holdStarted)) this.held = e.value;
        if (update.transactions.some((tr) => tr.effects.some((e) => e.is(entryStarted)))) {
          const head = update.state.selection.main.head;
          this.started = update.state.field(markers).spans.filter((s) => s.from < head).at(-1)?.from ?? null;
        } else if (this.started !== null && update.docChanged) {
          this.started = update.changes.mapPos(this.started, 1);
        }
        if (this.timer || !this.ready()) return;
        // An update can't dispatch another.
        this.timer = window.setTimeout(() => {
          this.timer = 0;
          if (this.ready()) startEntry(this.view, date, dayStart());
        });
      }

      destroy() {
        window.clearTimeout(this.timer);
      }
    },
    {
      eventHandlers: {
        blur() {
          const pos = this.started;
          if (pos === null || this.held) return;
          this.started = null;
          const { state } = this.view;
          const spans = state.field(markers).spans;
          const i = spans.findIndex((s) => s.from === pos);
          if (i < 0) return;
          const next = spans[i + 1];
          const end = next ? next.from : state.doc.length;
          if (state.sliceDoc(spans[i].to, end).trim() !== "") return;
          // A reply before the next entry went in on a line of its own after
          // the thread's text (`startEntry`): that line goes, the blank lines stay.
          const changes = next ? { from: pos - 1, to: spans[i].to + 1 } : { from: pos, to: end };
          // At the day's end in a thread's view, the cursor goes back to the end of the thread's text: left
          // where the reply was, on the file's last line, it drew that blank line under the text, over
          // "Reply…" (the developer's screenshots, 2026-11-20: "still extra margin due to empty new line").
          const selection = !next && threadOpen(state) ? { anchor: state.sliceDoc(0, pos).trimEnd().length } : undefined;
          this.view.dispatch({ changes, selection, annotations: Transaction.addToHistory.of(false) });
        },
      },
    },
  );

  // The time on the new entry's header while it is up. It goes once a new
  // entry is no longer due. The day view only: a thread's view has "Reply…"
  // under its last reply (`ThreadBarWidget`) and no header for a reply to
  // come. It had one until 2026-11-16: drawn as an empty reply's is, it came
  // up where a reply just left empty had gone and read as that reply still
  // there, with "Reply…" under it (the developer).
  const newShown = StateField.define<string | null>({
    create: () => null,
    update: (value, tr) => {
      for (const e of tr.effects) if (e.is(showNew)) value = e.value;
      if (value !== null && (!due(tr.state) || threadOpen(tr.state))) value = null;
      return value;
    },
    provide: (field) => [
      // Above the first line below the last text (or at the very end, until
      // the line break below has been added).
      // Only while the cursor is there, where typing starts the entry: up
      // with the cursor in an earlier entry, it read as an empty entry left
      // at the day's end (the developer's screenshot, 2026-11-16).
      EditorView.decorations.compute([field, threadField, clockFacet, "doc", "selection"], (state) => {
        const time = state.field(field);
        const { main } = state.selection;
        if (time === null || !main.empty || !atEnd(state, main.head)) return Decoration.none;
        const line = newLine(state);
        if (!line) return Decoration.none;
        const widget = Decoration.widget({ widget: new NewEntryWidget(time, scopeOf(state).kind === "entry" && postSpans(state).some((s) => s.marker.kind === "entry")), block: true, side: line.below ? -1 : 1 });
        return Decoration.set([widget.range(line.pos)]);
      }),
      // The same place, for whoever draws under the last post.
      newEntryAt.compute([field, threadField, "doc", "selection"], (state) => {
        const { main } = state.selection;
        if (state.field(field) === null || !main.empty || !atEnd(state, main.head)) return null;
        return newLine(state)?.pos ?? null;
      }),
    ],
  });

  // Notes my coming back (`cameBack`) and puts the new entry's header up:
  // when the note gets focus, when the page comes back into view with the
  // focus in the note, and when a click lands in it; the header's time
  // follows the clock (checked every 15 s).
  const newPrompt = ViewPlugin.fromClass(
    class {
      /** When the last mousedown in the editor was: a focus right after it comes from a click. */
      pointerAt = 0;
      /** The app's image picker is open (`holdStarted`): focus and view coming back from it are not my coming back. */
      picking = false;
      /**
       * When an entry was last started by the app (`entryStarted`: the "+",
       * a quote posted, a search gone on with). A focus given with it is not
       * my coming back: the cursor is in that entry, to write it. Without
       * this, a search's question put on today with text in it was left
       * behind for a new entry under it, as if posted (the developer,
       * 2026-12-12); an empty entry never showed it, being no entry "due".
       */
      startedAt = 0;
      timer: number;
      shown = () => {
        if (document.visibilityState === "visible" && this.view.hasFocus && !this.picking) this.check(true, false);
      };

      constructor(readonly view: EditorView) {
        this.timer = window.setInterval(() => this.tick(), 15_000);
        document.addEventListener("visibilitychange", this.shown);
      }

      update(update: ViewUpdate) {
        for (const tr of update.transactions)
          for (const e of tr.effects) {
            if (e.is(holdStarted)) this.picking = e.value;
            if (e.is(entryStarted)) this.startedAt = Date.now();
          }
      }

      /** Keeps the header's time with the clock. */
      tick() {
        const { state } = this.view;
        const time = state.field(newShown);
        // The day is over: no new entry is coming (past days, PD-1).
        if (time !== null && !isLive(date, new Date(), dayStart()) && !addendumOpen(state)) {
          this.view.dispatch({ effects: showNew.of(null) });
          return;
        }
        const now = stampAt(new Date(), date);
        if (time !== null && time !== now) this.view.dispatch({ effects: showNew.of(now) });
      }

      /**
       * After a focus or a click (`byClick`): coming back, unless a click put
       * the cursor in the last entry's text, which goes on writing it. Then
       * the header, if a new entry is due.
       */
      check(focusing: boolean, byClick: boolean) {
        const view = this.view;
        if (!view.hasFocus && !focusing) return;
        const now = new Date();
        if (!isLive(date, now, dayStart()) && !addendumOpen(view.state)) return;
        const { main } = view.state.selection;
        if (byClick && !main.empty) return;
        const last = lastOfScope(view.state);
        const back = !(byClick && last && main.head >= last.from && !atEnd(view.state, main.head));
        if (view.state.field(returned) !== back) view.dispatch({ effects: cameBack.of(back) });
        if (threadOpen(view.state) || noteFolded(view.state) || view.state.field(newShown) !== null || !due(view.state)) return;
        const moveCursor = focusing && !byClick;
        const { doc } = view.state;
        const line = newLine(view.state);
        // In a thread with entries after it and no blank line below: no line
        // for the new reply to show on. Typing on a new line still starts one.
        if (!line) return;
        // The new entry's line: a final line break, if the log has none yet.
        // Not an edit and not an undo step.
        const lineBreak = !line.below ? { from: doc.length, insert: "\n" } : undefined;
        const anchor = line.below && line.pos < doc.length && threadOpen(view.state) ? line.pos : doc.length + (lineBreak ? 1 : 0);
        view.dispatch({
          changes: lineBreak,
          effects: showNew.of(stampAt(now, date)),
          annotations: Transaction.addToHistory.of(false),
          ...(moveCursor ? { selection: { anchor }, scrollIntoView: true } : {}),
        });
      }

      destroy() {
        window.clearInterval(this.timer);
        document.removeEventListener("visibilitychange", this.shown);
      }
    },
    {
      eventHandlers: {
        mousedown() {
          this.pointerAt = Date.now();
          // A click in the note that has the focus already: after it has placed the cursor.
          if (this.view.hasFocus) window.setTimeout(() => this.check(false, true));
        },
        contextmenu() {
          // A phone's long press focuses the text with no mousedown: a press all the same, and the word it
          // selected stays (`heldword.ts`, 2026-12-26). The cursor went to the day's end.
          this.pointerAt = Date.now();
        },
        focus() {
          // Back from the image picker: the images go where I was writing.
          // Read now: the picker lets go before the check below runs.
          if (this.picking) return;
          // After the focus has settled (and a click has placed the cursor).
          // Not when the app has just started an entry and put the cursor in it.
          window.setTimeout(() => Date.now() - this.startedAt > 500 && this.check(true, Date.now() - this.pointerAt <= 500));
        },
      },
    },
  );

  // Reply: the thread's view opens with a new reply. On today, and in a
  // past day's addendum (past-days epic, PD-3).
  const reply: ReplyStarter = (view, pos) => {
    if (view.state.readOnly) return false;
    if (!isLive(date, new Date(), dayStart()) && !inAddendum(view.state, pos)) return false;
    return openThread(view, pos, () => startEntry(view, date, dayStart()));
  };
  const replyKeys = keymap.of([{ key: "Mod-Shift-Enter", run: replyHere }]);

  return [
    stamp,
    baselines,
    heldStamps,
    returned,
    isPhone ? phoneEntry : [],
    autoEntry,
    pasteEntry,
    newShown,
    newPrompt,
    fileDate.of(date),
    entryStarter.of(autoStart),
    replyStarter.of(reply),
    threadReplier.of((view) => !view.state.readOnly && startEntry(view, date, dayStart())),
    replyable.of((state, pos) => isLive(date, new Date(), dayStart()) || inAddendum(state, pos)),
    replyKeys,
  ];
}

// Blank lines at the end of an entry are the user's and stay (until
// 2026-10-24 they were trimmed when the cursor left the entry and before
// each save, which undid blank lines typed on purpose). New markers go
// right after the last text (`startEntry`), and merging drops the blank
// lines between the merged texts. An HTML comment line may follow a
// paragraph directly in markdown, so no blank line is needed before a marker.

/** The blank lines at the end of entry `i`, or `null` if none or its body is blank. */
function trailingBlank(doc: Text, spans: Span[], i: number): { from: number; to: number } | null {
  const span = spans[i];
  const next = spans[i + 1];
  const markerLineNo = doc.lineAt(span.to).number;
  let n = next ? doc.lineAt(next.from).number - 1 : doc.lines;
  while (n > markerLineNo && doc.line(n).text.trim() === "") n--;
  if (n === markerLineNo || n === doc.lines) return null;
  // The line break after the last text stays.
  const from = doc.line(n + 1).from;
  const to = next ? next.from : doc.length;
  return from < to ? { from, to } : null;
}

/**
 * The post the cursor is in, marker and all, if it has no text: what goes
 * when the cursor leaves it. `null` for one with text, and for an entry with
 * a thread, which stays while it has replies, however empty its text. Blank
 * lines above it belong to the post before, and aren't in the range.
 */
function emptyPostAtCursor(state: EditorState): { from: number; to: number } | null {
  const doc = state.doc;
  const spans = state.field(markers, false)?.spans;
  if (!spans) return null;
  const i = entryAt(spans, state.selection.main.head, doc.length);
  if (i < 0) return null;
  const span = spans[i];
  const next = spans[i + 1];
  const end = next ? next.from : doc.length;
  if (doc.sliceString(span.to, end).trim() !== "") return null;
  if (span.marker.kind === "entry" && next?.marker.kind === "reply") return null;
  return { from: span.from, to: end };
}

/**
 * Deletes the entry the cursor just left if it has no text, marker and
 * all, as one undo step: this is how an entry is deleted (empty it, then
 * move on), and it also drops a new entry that was started and left empty.
 * Any day, any entry.
 */
function tidyLeftEntry(tr: Transaction): Transaction | TransactionSpec[] {
  const empty = emptyPostAtCursor(tr.startState);
  if (!empty) return tr;
  const head = tr.newSelection.main.head;
  if (head >= empty.from && head <= empty.to) return tr;
  return [tr, { changes: empty, sequential: true }];
}

/**
 * Leaving the page (another one opens, the window closes): the empty post
 * the cursor is in goes, as it does when the cursor leaves it. The editor
 * is about to go, so no cursor move would ever take it out, and a reply
 * started and left stayed in the file as a bare time (the developer's
 * screenshot, 2026-11-13). Before the page's last save. Returns whether one
 * went. Not on a loss of focus: I may be back to write it.
 */
export function dropEmptyPost(view: EditorView): boolean {
  const empty = emptyPostAtCursor(view.state);
  if (!empty) return false;
  view.dispatch({ changes: empty, annotations: Transaction.addToHistory.of(false) });
  return true;
}

// Merging entries: a selection across two or more entries can join them into
// one (the Merge button in the first selected entry's header).

/**
 * The entries the main selection touches, as indexes `[first, last]`, or
 * `null` unless that is two or more. Whole entries count, wherever in them
 * the selection starts and ends; a selection reaching into the preamble
 * doesn't merge.
 */
function mergeRange(state: EditorState, all = state.field(markers).spans): [number, number] | null {
  const { from, to } = state.selection.main;
  if (from === to) return null;
  const spans = entrySpans(all);
  const first = entryAt(spans, from, state.doc.length);
  let last = entryAt(spans, to, state.doc.length);
  // Ending at the start of a header line doesn't take that entry in.
  if (last > first && to === spans[last].from) last--;
  if (first < 0 || last <= first) return null;
  // A thread stays with its entry: only the last of the merged entries may have one.
  const hasThread = (s: Span) => all[all.indexOf(s) + 1]?.marker.kind === "reply";
  return spans.slice(first, last).some(hasThread) ? null : [first, last];
}

/**
 * Joins the entries the selection touches into the first of them: the later
 * markers go, and their text follows on the next line, without the blank
 * lines that ended the entry before. The first marker takes the earliest
 * creation time of the merged entries and gets `edited` set to now. One undo step. Returns false if the selection
 * doesn't span two entries, so merging does nothing then.
 */
export function mergeEntries(view: EditorView, now = new Date()): boolean {
  const state = view.state;
  const date = state.facet(fileDate);
  const range = mergeRange(state);
  if (!range || state.readOnly) return false;
  const [first, last] = range;
  const { doc } = state;
  const spans = entrySpans(state.field(markers).spans);
  const head = spans[first];
  // The earliest creation time of the merged entries, which are usually but
  // not always in time order.
  const created = spans
    .slice(first, last + 1)
    .map((s) => s.marker.created)
    .reduce((a, b) => (stampTime(b, date) < stampTime(a, date) ? b : a));
  const changes = [{ from: head.from, to: head.to, insert: markerLine(created, stampAt(now, date), head.marker.rest) }];
  for (let k = first + 1; k <= last; k++) {
    const blank = trailingBlank(doc, spans, k - 1);
    changes.push({ from: blank ? blank.from : spans[k].from, to: Math.min(spans[k].to + 1, doc.length), insert: "" });
  }
  // No user event: the marker guard and the edit stamp leave it alone.
  view.dispatch({ changes, scrollIntoView: true });
  return true;
}

/**
 * Where the Merge button goes: the end of the first line of selected text,
 * that is the line where the selection starts, or the first line after it
 * that isn't a header when it starts at one.
 */
function mergeAtIn(spans: Span[], state: EditorState): number | null {
  if (state.readOnly || !mergeRange(state, spans)) return null;
  const { doc } = state;
  let line = doc.lineAt(state.selection.main.from);
  while (spans.some((s) => s.from === line.from) && line.number < doc.lines) line = doc.line(line.number + 1);
  return line.to;
}

/** The day of the file being edited, for stamps made outside `dayLog` (merging). */
export const fileDate = Facet.define<string, string>({ combine: (values) => values[0] ?? "" });

export const entries = [authors, noteDots, markers, guard, stillWriting, agentReadOnly, readableCopy, threads];
