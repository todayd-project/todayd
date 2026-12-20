// Highlights a search result's matches in the opened day (SRCH-1) and
// scrolls to it. The positions come from Rust (`search_locate`), as lines
// and columns; CodeMirror counts positions in UTF-16 code units, as the
// columns do.
import { StateEffect, StateField, type Text } from "@codemirror/state";
import { Decoration, EditorView, type DecorationSet } from "@codemirror/view";
import type { MatchSpan } from "./api";
import { showThreadAt } from "./entries";

/** Sets the matches to highlight; an empty list clears them. */
export const setSearchMarks = StateEffect.define<{ from: number; to: number }[]>();

const mark = Decoration.mark({ class: "cm-search-hit" });

/** The highlighted matches. They move with edits, and stay until replaced or cleared. */
export const searchMarks = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(marks, tr) {
    marks = marks.map(tr.changes);
    for (const effect of tr.effects) {
      if (effect.is(setSearchMarks)) {
        marks = Decoration.set(
          effect.value.map((r) => mark.range(r.from, r.to)),
          true,
        );
      }
    }
    return marks;
  },
  provide: (field) => EditorView.decorations.from(field),
});

/** Document positions of the spans; ones that don't fit the text are left out. */
export function spanRanges(doc: Text, spans: MatchSpan[]): { from: number; to: number }[] {
  const ranges = [];
  for (const span of spans) {
    if (span.line < 1 || span.line > doc.lines) continue;
    const line = doc.line(span.line);
    if (span.from >= span.to || span.to > line.length) continue;
    ranges.push({ from: line.from + span.from, to: line.from + span.to });
  }
  return ranges;
}

/**
 * Highlights the matches and scrolls so that the result's first line (its
 * entry header or section bar) is near the top, with the cursor at the
 * first match. A first match in a reply opens its thread (THR-5).
 */
export function reveal(view: EditorView, line: number, spans: MatchSpan[]) {
  const doc = view.state.doc;
  const ranges = spanRanges(doc, spans);
  const top = doc.line(Math.min(Math.max(line, 1), doc.lines)).from;
  view.dispatch({
    effects: [
      ...(ranges.length > 0 ? showThreadAt(view.state, ranges[0].from) : []),
      setSearchMarks.of(ranges),
      EditorView.scrollIntoView(top, { y: "start", yMargin: 48 }),
    ],
    // A spread of an empty object adds nothing: without a match the
    // cursor stays where it was.
    ...(ranges.length > 0 ? { selection: { anchor: ranges[0].from } } : {}),
  });
}

/** Clears the highlighted matches. */
export function clearSearchMarks(view: EditorView) {
  view.dispatch({ effects: setSearchMarks.of([]) });
}

/**
 * Scrolls a line (1-based: an entry's or a section's marker, opened from a
 * day link) near the top, opening its thread if it is in one, and flashes
 * what is drawn there, so the eye lands on it. The cursor stays.
 */
export function revealLine(view: EditorView, line: number) {
  const doc = view.state.doc;
  const from = doc.line(Math.min(Math.max(line, 1), doc.lines)).from;
  view.dispatch({ effects: [...showThreadAt(view.state, from), EditorView.scrollIntoView(from, { y: "start", yMargin: 48 })] });
  flashAt(view, from);
}

/** How long the flash lasts, in ms: the animation's length in index.css (`.cm-link-flash`). */
const FLASH_MS = 1600;

/**
 * Flashes what is drawn at `from`, a line's start: the line's element, or
 * the header or bar drawn in its place. It starts once the element is
 * drawn and has stopped moving, and stays on whatever is drawn there until
 * it ends (the developer, 2026-12-11: opened from a link on today, an
 * article's passage flashed "too fast", where a note's was seen). A page
 * that has just opened is still being laid out and scrolled to the line
 * when the first frame comes, the flash's bright start going by unseen;
 * and the editor draws a line anew as it measures a long text, dropping a
 * class put on the old element.
 */
function flashAt(view: EditorView, from: number) {
  const drawn = () => {
    const el = [...view.contentDOM.children].find((e) => {
      try {
        return view.posAtDOM(e) === from;
      } catch {
        return false;
      }
    });
    return el instanceof HTMLElement ? el : null;
  };
  let began = 0;
  // On the element there now, from where the flash had got to: one drawn anew goes on, it doesn't start over.
  const hold = () => {
    if (!view.dom.isConnected) return;
    const elapsed = performance.now() - began;
    const el = drawn();
    if (elapsed >= FLASH_MS) {
      el?.classList.remove("cm-link-flash");
      if (el) el.style.animationDelay = "";
      return;
    }
    if (el && !el.classList.contains("cm-link-flash")) {
      el.style.animationDelay = `-${Math.round(elapsed)}ms`;
      el.classList.add("cm-link-flash");
    }
    requestAnimationFrame(hold);
  };
  // Still for two frames running, or a second gone by: then it starts.
  let last: number | null = null;
  const settle = (tries: number) => {
    if (!view.dom.isConnected) return;
    const el = drawn();
    const top = el ? Math.round(el.getBoundingClientRect().top) : null;
    if (el && (top === last || tries <= 0)) {
      el.classList.remove("cm-link-flash");
      el.style.animationDelay = "";
      void el.offsetWidth; // restarts the animation on a second open
      el.classList.add("cm-link-flash");
      began = performance.now();
      requestAnimationFrame(hold);
      return;
    }
    last = top;
    if (tries > 0) requestAnimationFrame(() => settle(tries - 1));
  };
  requestAnimationFrame(() => settle(60));
}
