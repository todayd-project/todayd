// A past day's log can't be changed (epic docs/epics/done/past-days.md, PD-1).
//
// Text can be edited only on the day it was written. Once the open day is no
// longer the journal's today (its day start passed), typing, pasting and
// deleting inside its entries, replies, sections and preamble are dropped.
// Still allowed: deleting whole posts, the changes that carry no user event
// (done, fold, seen, a section's colour, an image shown, sync), approving a
// conflict or a suggestion, and undo.
//
// The post I'm writing when the day ends stays writable until I leave it: the
// cursor moves out of it or the note loses the focus (on a phone, the keyboard
// closing blurs the note). That is the "grace" phase.
//
// Nothing is written to the file: the freeze is how the app treats a day that
// isn't today. The editor stays mounted across the switch, so the check reads
// the clock live (as `startEntry` does), not the `today` the editor was
// opened with.

import { EditorState, type Extension, Facet, MapMode, StateEffect, StateField, Transaction } from "@codemirror/state";
import { EditorView, ViewPlugin, type ViewUpdate } from "@codemirror/view";
import { addendumRanges, journalDate, postSpans } from "./entries";

/** `open`: today, anything goes. `grace`: past, but the post at `post` is still being written. `frozen`: past. */
export type Phase = "open" | "grace" | "frozen";

type Freeze = {
  phase: Phase;
  /** In `grace`, the marker start of the post still being written. */
  post: number | null;
  /** Whether the note has the focus, as last told. */
  focused: boolean;
};

/** A change of phase; `post` is in the coordinates of the transaction's start. */
const setPhase = StateEffect.define<{ phase: Phase; post: number | null }>();
const setFocus = StateEffect.define<boolean>();

/** How often an idle editor looks whether the day has ended. */
const LOOK_EVERY = 5_000;

/** The body of the post whose marker starts at `post`: from after its marker line to the next marker, or the end. */
function bodyOf(state: EditorState, post: number): { from: number; to: number } | null {
  const spans = postSpans(state);
  const i = spans.findIndex((s) => s.from === post);
  if (i < 0) return null;
  return { from: Math.min(spans[i].to + 1, state.doc.length), to: spans[i + 1]?.from ?? state.doc.length };
}

/** The post the cursor is in, by its marker start; `null` in the preamble or sections. */
function postAt(state: EditorState, pos: number): number | null {
  return postSpans(state).filter((s) => s.from < pos).at(-1)?.from ?? null;
}

/** What the phase becomes when the day ends in `state`: grace for the post being written, if any. */
function ending(state: EditorState, focused: boolean): { phase: Phase; post: number | null } {
  const { main } = state.selection;
  const post = focused && main.empty ? postAt(state, main.head) : null;
  return post === null ? { phase: "frozen", post: null } : { phase: "grace", post };
}

/**
 * Whether a change in a frozen day is allowed: inside `body` (the post still
 * being written), or a deletion of whole posts (a selection across them).
 */
function allowed(state: EditorState, body: { from: number; to: number } | null, fromA: number, toA: number, inserted: string): boolean {
  if (body && fromA >= body.from && toA <= body.to) return true;
  // The addendum's thread is open at any time (PD-3): its text, not its marker line.
  if (addendumText(state).some((r) => fromA >= r.from && toA <= r.to)) return true;
  return inserted === "" && removesWholePosts(state, fromA, toA);
}

/** The text of each addendum's thread: after its entry's marker line to the end of its thread. */
function addendumText(state: EditorState): { from: number; to: number }[] {
  return addendumRanges(state).map((r) => ({ from: Math.min(state.doc.lineAt(r.from).to + 1, state.doc.length), to: r.to }));
}

/**
 * Whether deleting `fromA..toA` takes whole posts and nothing else: each post
 * whose marker it takes goes with all its text (an entry with its thread),
 * and whatever else it takes is blank (the line breaks around them). The
 * marker guard (`protectHeaders`) wants a header taken with text beyond its
 * line breaks, so such a selection starts at the end of the text above.
 */
function removesWholePosts(state: EditorState, fromA: number, toA: number): boolean {
  const { doc } = state;
  const spans = postSpans(state);
  const taken: { from: number; to: number }[] = [];
  spans.forEach((s, i) => {
    if (s.from < fromA || s.to > toA) return;
    let j = i + 1;
    if (s.marker.kind === "entry") while (j < spans.length && spans[j].marker.kind === "reply") j++;
    taken.push({ from: s.from, to: spans[j]?.from ?? doc.length });
  });
  if (taken.length === 0) return false;
  for (const t of taken) {
    const lastText = t.from + doc.sliceString(t.from, t.to).trimEnd().length;
    if (lastText > toA) return false;
  }
  let pos = fromA;
  for (const t of taken) {
    if (t.from > pos && doc.sliceString(pos, Math.min(t.from, toA)).trim() !== "") return false;
    pos = Math.max(pos, t.to);
  }
  return pos >= toA || doc.sliceString(pos, toA).trim() === "";
}

/** Whether the open day is over, read live; one per day editor. */
const pastFacet = Facet.define<() => boolean, (() => boolean) | null>({ combine: (values) => values[0] ?? null });

const freeze = StateField.define<Freeze>({
  create: (state) => ({ phase: state.facet(pastFacet)?.() ? "frozen" : "open", post: null, focused: false }),
  update(value, tr) {
    let { phase, post, focused } = value;
    if (post !== null && tr.docChanged) {
      post = tr.changes.mapPos(post, 1, MapMode.TrackDel);
      // The post went (deleted, merged): nothing is left to finish.
      if (post === null) phase = "frozen";
    }
    for (const e of tr.effects) {
      if (e.is(setPhase)) {
        phase = e.value.phase;
        post = e.value.post === null ? null : tr.changes.mapPos(e.value.post, 1);
      } else if (e.is(setFocus)) {
        focused = e.value;
        if (!focused && phase === "grace") phase = "frozen";
      }
    }
    if (phase !== "grace") post = null;
    return phase === value.phase && post === value.post && focused === value.focused ? value : { phase, post, focused };
  },
});

/** The phase a transaction starting at `state` is judged by: the day may have just ended. */
function judged(state: EditorState, isPast: () => boolean): { phase: Phase; post: number | null } {
  const f = state.field(freeze);
  if (f.phase === "open" && isPast()) return ending(state, f.focused);
  return f;
}

/**
 * Whether text at `pos` can't be changed by typing: the day is over and
 * `pos` isn't in the post still being written. False in an editor that
 * isn't a day's (a note, a list).
 */
export function frozenAt(state: EditorState, pos: number): boolean {
  const isPast = state.facet(pastFacet);
  if (!isPast || !state.field(freeze, false)) return false;
  const { phase, post } = judged(state, isPast);
  if (phase === "open") return false;
  const body = post === null ? null : bodyOf(state, post);
  if (body && pos >= body.from && pos <= body.to) return false;
  return !addendumText(state).some((r) => pos >= r.from && pos <= r.to);
}

export function pastDay(opts: {
  date: string;
  /** The journal's day start, read when needed: it can change while the day is open. */
  dayStart: () => number;
  /** Told when the grace phase starts (`true`) and ends (`false`): the day-ended banner says so. */
  onGrace?: (open: boolean) => void;
  /** The clock; tests pass their own. */
  now?: () => Date;
}): Extension {
  const { date, dayStart, onGrace } = opts;
  const now = opts.now ?? (() => new Date());
  // Only a day's file: a note's chat has a key for a date and is never over.
  if (!/^\d{4}-\d{2}-\d{2}$/.test(date)) return [];
  const isPast = () => date < journalDate(now(), dayStart());


  const guard = EditorState.transactionFilter.of((tr) => {
    if (!tr.docChanged || !tr.annotation(Transaction.userEvent)) return tr;
    if (tr.isUserEvent("undo") || tr.isUserEvent("redo") || tr.isUserEvent("input.conflict")) return tr;
    const start = tr.startState;
    const { phase, post } = judged(start, isPast);
    if (phase === "open") return tr;
    const body = post === null ? null : bodyOf(start, post);
    let ok = true;
    tr.changes.iterChanges((fromA, toA, _fromB, _toB, inserted) => {
      if (!allowed(start, body, fromA, toA, inserted.toString())) ok = false;
    });
    return ok ? tr : [];
  });

  // Notes the day ending on the transaction that first sees it, and the
  // cursor leaving the post still being written.
  const track = EditorState.transactionExtender.of((tr) => {
    const start = tr.startState;
    const f = start.field(freeze);
    if (f.phase === "open") {
      if (!isPast()) return null;
      const next = ending(start, f.focused);
      // Already left, if this transaction takes the cursor out of it.
      if (next.post !== null && tr.selection && !inBody(start, next.post, tr)) return { effects: setPhase.of({ phase: "frozen", post: null }) };
      return { effects: setPhase.of(next) };
    }
    if (f.phase === "grace" && f.post !== null && tr.selection && !inBody(start, f.post, tr)) {
      return { effects: setPhase.of({ phase: "frozen", post: null }) };
    }
    return null;
  });

  /** Whether `tr`'s cursor is still in the body of the post at `post` (in the start's coordinates). */
  function inBody(start: EditorState, post: number, tr: Transaction): boolean {
    const body = bodyOf(start, post);
    if (!body || !tr.selection) return false;
    const from = tr.changes.mapPos(body.from, -1);
    const to = tr.changes.mapPos(body.to, 1);
    return tr.selection.ranges.every((r) => r.from >= from && r.to <= to);
  }

  // An idle editor still freezes at the day start, and the banner is told.
  const watch = ViewPlugin.fromClass(
    class {
      timer: number;
      constructor(readonly view: EditorView) {
        this.timer = window.setInterval(() => this.look(), LOOK_EVERY);
        // The focus the note has when it opens (focus events came before this).
        window.setTimeout(() => {
          if (view.hasFocus && !view.state.field(freeze).focused) view.dispatch({ effects: setFocus.of(true) });
        });
      }
      look() {
        const f = this.view.state.field(freeze);
        if (f.phase === "open" && isPast()) this.view.dispatch({ effects: setPhase.of(ending(this.view.state, this.view.hasFocus)) });
      }
      update(update: ViewUpdate) {
        const before = update.startState.field(freeze).phase;
        const after = update.state.field(freeze).phase;
        if (before !== after && (before === "grace" || after === "grace")) onGrace?.(after === "grace");
      }
      destroy() {
        window.clearInterval(this.timer);
        if (this.view.state.field(freeze).phase === "grace") onGrace?.(false);
      }
    },
  );

  return [pastFacet.of(isPast), freeze, guard, track, watch, EditorView.focusChangeEffect.of((_state, focusing) => setFocus.of(focusing))];
}

