// The cursor goes where an iPhone's tap put it, on the first tap too.
//
// A tap that focuses the editor has iOS put its own cursor at the finger. CodeMirror, 10 ms after the focus, sets
// the page's cursor to the one it holds, and hears of the tap's only with the `selectionchange` after that: on a
// page just opened, a tap at a line's end left the cursor at the text's start, and what was typed went there (the
// iPhone 16e, 2026-12-25; a simulator hears of the tap in time). The tap's `click` comes before both, so the
// editor is told there.

import { EditorView } from "@codemirror/view";

/** How long after the focus a click is the tap that brought it. */
const SAME_TAP = 200;

/** Takes the cursor from the page at the click of the tap that focuses the editor. */
export function tapCursor() {
  let focused = 0;
  return EditorView.domEventObservers({
    focus() {
      focused = Date.now();
    },
    click(event, view) {
      if (Date.now() - focused > SAME_TAP || !view.hasFocus || event.defaultPrevented) return;
      focused = 0;
      const range = document.getSelection();
      const node = range?.anchorNode;
      if (!range?.isCollapsed || !node || !view.contentDOM.contains(node)) return;
      // In a widget (a header, a button) the tap is the widget's.
      const el = node instanceof Element ? node : node.parentElement;
      if (el?.closest("[contenteditable=false]")) return;
      const anchor = view.posAtDOM(node, range.anchorOffset);
      if (anchor !== view.state.selection.main.head || !view.state.selection.main.empty) view.dispatch({ selection: { anchor }, userEvent: "select.pointer" });
    },
  });
}
