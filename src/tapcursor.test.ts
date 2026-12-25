// @vitest-environment jsdom
import { EditorState } from "@codemirror/state";
import { Decoration, EditorView, WidgetType } from "@codemirror/view";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { tapCursor } from "./tapcursor";

class Label extends WidgetType {
  toDOM() {
    const el = document.createElement("span");
    el.className = "label";
    // jsdom doesn't write the attribute for CodeMirror's `contentEditable = "false"`.
    el.setAttribute("contenteditable", "false");
    el.textContent = "label";
    return el;
  }
}

let view: EditorView;
// The phone's `selectionchange` comes after CodeMirror's update for the focus; jsdom's would come before it.
const late = (e: Event) => e.stopImmediatePropagation();
beforeEach(() => {
  vi.useFakeTimers();
  document.addEventListener("selectionchange", late, true);
});
afterEach(() => {
  document.removeEventListener("selectionchange", late, true);
  document.getSelection()!.removeAllRanges();
  view.destroy();
  document.body.replaceChildren();
  vi.useRealTimers();
});

function open(extensions: Parameters<typeof EditorState.create>[0] = {}) {
  view = new EditorView({ state: EditorState.create({ doc: "Lemon tree\nplain words", ...extensions }), parent: document.body });
}

/** A tap as iOS makes it: the focus, its own cursor, the click; `selectionchange` comes after CodeMirror's update. */
function tap(node: Node, offset: number) {
  view.contentDOM.focus();
  document.getSelection()!.collapse(node, offset);
  view.contentDOM.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  vi.advanceTimersByTime(20);
}
const line = (n: number) => view.contentDOM.querySelectorAll(".cm-line")[n].firstChild!;

it("puts the cursor where the first tap was", () => {
  open({ extensions: tapCursor() });
  tap(line(1), 11);
  expect(view.state.selection.main.head).toBe(22);
  expect(document.getSelection()!.anchorOffset).toBe(11);
});

it("leaves the cursor for a tap in a widget", () => {
  open({ extensions: [tapCursor(), EditorView.decorations.of(Decoration.set(Decoration.widget({ widget: new Label() }).range(11)))] });
  tap(view.contentDOM.querySelector(".label")!.firstChild!, 2);
  expect(view.state.selection.main.head).toBe(0);
});

it("leaves a later click alone", () => {
  open({ extensions: tapCursor() });
  view.contentDOM.focus();
  vi.advanceTimersByTime(500);
  document.getSelection()!.collapse(line(1), 3);
  view.contentDOM.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  expect(view.state.selection.main.head).toBe(0);
});
