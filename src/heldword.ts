// The word a long press selects, kept on a phone (2026-12-26).
//
// Android selects the word, focuses the editor and sends `contextmenu`, in one go. CodeMirror hears of a selection
// only after, and by then has set the page's selection to the cursor it holds: in a note never tapped in, its start.
// The word was no longer selected, and the keyboard coming up took the page to the note's top (`followWindow`,
// Editor.tsx). The editor takes the selection at the `contextmenu`, before any of that.
//
// On a day the focus alone is enough to lose it (the day's own extensions dispatch at it, which writes the cursor
// to the page, and today's puts a new entry's marker in), so the selection is read as the focus comes, ahead of them, and taken at the `contextmenu` after.

import { type EditorView, ViewPlugin } from "@codemirror/view";

type Held = { anchor: number; head: number };

/** What the page's selection holds of the text; `null` with nothing selected, or a selection reaching into a widget (a header, a grid): the press is the widget's. */
function selected(view: EditorView): Held | null {
  const range = document.getSelection();
  if (!range || range.isCollapsed || !range.anchorNode || !range.focusNode) return null;
  const mine = (node: Node) => view.contentDOM.contains(node) && !(node instanceof Element ? node : node.parentElement)?.closest("[contenteditable=false]");
  if (!mine(range.anchorNode) || !mine(range.focusNode)) return null;
  return { anchor: view.posAtDOM(range.anchorNode, range.anchorOffset), head: view.posAtDOM(range.focusNode, range.focusOffset) };
}

/** Takes the page's selection as the editor's at a long press on its text. */
export function heldWord() {
  return ViewPlugin.define((view) => {
    let atFocus: { held: Held; at: number } | null = null;
    const onFocus = () => {
      const held = selected(view);
      atFocus = held && { held, at: Date.now() };
    };
    const onContext = (e: Event) => {
      const before = atFocus && Date.now() - atFocus.at < 100 ? atFocus.held : null;
      atFocus = null;
      const held = e.defaultPrevented ? null : (selected(view) ?? before);
      const { main } = view.state.selection;
      if (held && (held.anchor !== main.anchor || held.head !== main.head)) view.dispatch({ selection: held, userEvent: "select.pointer" });
    };
    // On the editor's outer element, so ahead of what listens on its text.
    view.dom.addEventListener("focus", onFocus, true);
    view.contentDOM.addEventListener("contextmenu", onContext);
    return {
      update({ changes }) {
        if (atFocus) atFocus.held = { anchor: changes.mapPos(atFocus.held.anchor), head: changes.mapPos(atFocus.held.head) };
      },
      destroy() {
        view.dom.removeEventListener("focus", onFocus, true);
        view.contentDOM.removeEventListener("contextmenu", onContext);
      },
    };
  });
}
