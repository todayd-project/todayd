// @vitest-environment jsdom
import { EditorState } from "@codemirror/state";
import { Decoration, EditorView, WidgetType } from "@codemirror/view";
import { afterEach, expect, it } from "vitest";
import { dayLog, entries, journalDate } from "./entries";
import { heldWord } from "./heldword";

// CodeMirror measures the text; jsdom has no layout.
Range.prototype.getClientRects = () => [] as unknown as DOMRectList;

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
afterEach(() => {
  document.getSelection()!.removeAllRanges();
  view.destroy();
});

/** A long press as Android makes it: the word selected, then `contextmenu`. */
function hold(node: Node, from: number, to: number) {
  document.getSelection()!.setBaseAndExtent(node, from, node, to);
  node.parentElement!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
}

it("takes the word a long press selects", () => {
  view = new EditorView({ state: EditorState.create({ doc: "Lemon tree\nplain words", extensions: heldWord() }), parent: document.body });
  hold(view.contentDOM.querySelectorAll(".cm-line")[1].firstChild!, 6, 11);
  const { from, to } = view.state.selection.main;
  expect(view.state.sliceDoc(from, to)).toBe("words");
});

it("leaves a press on a widget to the widget", () => {
  const label = EditorView.decorations.of(Decoration.set(Decoration.widget({ widget: new Label() }).range(3)));
  view = new EditorView({ state: EditorState.create({ doc: "Lemon", extensions: [heldWord(), label] }), parent: document.body });
  hold(view.contentDOM.querySelector(".label")!.firstChild!, 0, 3);
  expect(view.state.selection.main.empty).toBe(true);
});

it("takes it where the focus itself puts the editor's cursor back on the page, as on a day", () => {
  view = new EditorView({
    state: EditorState.create({ doc: "Lemon tree\nplain words", extensions: [heldWord(), EditorView.domEventHandlers({ focus: (_, v) => {
      // Today's also puts a new entry's marker in, here above the word.
      v.dispatch({ changes: { from: 0, insert: "New\n" } });
      document.getSelection()!.removeAllRanges();
    } })] }),
    parent: document.body,
  });
  const line = view.contentDOM.querySelectorAll(".cm-line")[1];
  document.getSelection()!.setBaseAndExtent(line.firstChild!, 0, line.firstChild!, 5);
  view.contentDOM.dispatchEvent(new FocusEvent("focus"));
  line.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
  const { from, to } = view.state.selection.main;
  expect(view.state.sliceDoc(from, to)).toBe("plain");
});

it("keeps it on today, whose own focus takes the cursor to the day's end", async () => {
  const doc = "<!-- entry 09:00 -->\nLemon tree\n";
  const today = dayLog({ date: journalDate(new Date(), 0), today: true, dayStart: () => 0 });
  const mount = () => new EditorView({ state: EditorState.create({ doc, extensions: [heldWord(), entries, today] }), parent: document.body });
  const settle = () => new Promise((r) => setTimeout(r, 50));
  // The focus alone still does.
  view = mount();
  view.focus();
  await settle();
  expect(view.state.selection.main.head).toBe(view.state.doc.length);
  view.destroy();

  view = mount();
  const text = [...view.contentDOM.querySelectorAll(".cm-line")].find((l) => l.textContent === "Lemon tree")!.firstChild!;
  view.focus();
  hold(text, 0, 5);
  await settle();
  const { from, to } = view.state.selection.main;
  expect(view.state.sliceDoc(from, to)).toBe("Lemon");
});
