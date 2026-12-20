// A place in a note's document for something of the page's: the logs proposed
// in its New, drawn right under the note's scope line (the `>` paragraph
// at its top) and above the rest of the document (the developer,
// 2026-12-02: "move the scope line at top above the New matches"; until
// then New stood over the whole document, in the page's header, so the
// line that says what the note is for came after the logs matched by it).
//
// The slot is an element the app owns and fills (a React portal, App.tsx);
// the editor only places it. Nothing of it is in the document.
//
// CodeMirror idiom: a block widget (`Decoration.widget` with `block`) is an
// element of ours on a line of its own between two lines of text. The
// decoration is computed from the document in a StateField, so it follows
// the scope line as it is written or deleted. The widget always answers
// the same element (`eq` is true, `toDOM` gives it back), so what the app
// drew there, and what I typed in it, outlive every edit. CodeMirror
// estimates heights, so it is told to measure again when the slot's own
// height changes (a row unfolded): a ResizeObserver in a ViewPlugin.
import { type EditorState, type Extension, StateField } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, ViewPlugin, WidgetType } from "@codemirror/view";
import { summaryLines } from "./notesummary";

class Slot extends WidgetType {
  constructor(readonly el: HTMLElement) {
    super();
  }
  eq(other: Slot) {
    return other.el === this.el;
  }
  toDOM() {
    return this.el;
  }
  /** What happens in it is its own: a click or a key there never moves the document's cursor. */
  ignoreEvent() {
    return true;
  }
}

/** Where the slot goes: after the scope line's last line, or before everything in a document without one. */
function placed(state: EditorState, el: HTMLElement): DecorationSet {
  const lines = summaryLines(state);
  const widget = new Slot(el);
  if (lines.length === 0) return Decoration.set([Decoration.widget({ widget, block: true, side: -1 }).range(0)]);
  return Decoration.set([Decoration.widget({ widget, block: true, side: 1 }).range(state.doc.line(lines[lines.length - 1]).to)]);
}

/** Places `el` under the document's scope line. */
export function noteSlot(el: HTMLElement): Extension {
  const field = StateField.define<DecorationSet>({
    create: (state) => placed(state, el),
    update: (value, tr) => (tr.docChanged ? placed(tr.state, el) : value),
    provide: (f) => EditorView.decorations.from(f),
  });
  const measure = ViewPlugin.define((view) => {
    const seen = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(() => view.requestMeasure());
    seen?.observe(el);
    return { destroy: () => seen?.disconnect() };
  });
  return [field, measure];
}
