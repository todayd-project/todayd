// @vitest-environment jsdom
//
// The page's slot in a note's document (noteslot.ts): the logs proposed in its
// New are drawn under the scope line, above the rest of the document.

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it } from "vitest";
import { noteSlot } from "./noteslot";

function editor(doc: string, el: HTMLElement) {
  const parent = document.body.appendChild(document.createElement("div"));
  return new EditorView({ parent, state: EditorState.create({ doc, extensions: [noteSlot(el)] }) });
}

/** The text of what is drawn, top to bottom: each line, and the slot as `[slot]`. */
const drawn = (view: EditorView) => [...view.contentDOM.children].map((c) => (c.classList.contains("cm-note-slot") ? "[slot]" : c.textContent));

describe("the slot under a note's scope line", () => {
  const slot = () => Object.assign(document.createElement("div"), { className: "cm-note-slot", textContent: "New · 2" });

  it("is placed after the scope line, above the document", () => {
    const el = slot();
    const view = editor("> Recipes to try this month:\n> soups and a few breads.\n\n- Lentil soup\n", el);
    expect(drawn(view)).toEqual(["> Recipes to try this month:", "> soups and a few breads.", "[slot]", "", "- Lentil soup", ""]);
    // The same element through an edit: what the page drew in it stays.
    view.dispatch({ changes: { from: view.state.doc.length, insert: "- More\n" } });
    expect(view.contentDOM.querySelector(".cm-note-slot")).toBe(el);
    // The scope line deleted: before everything. Written again: under it.
    view.dispatch({ changes: { from: 0, to: view.state.doc.line(4).from } });
    expect(drawn(view).slice(0, 2)).toEqual(["[slot]", "- Lentil soup"]);
    view.dispatch({ changes: { from: 0, insert: "> A scope\n\n" } });
    expect(drawn(view).slice(0, 2)).toEqual(["> A scope", "[slot]"]);
    // Nothing of it is in the document.
    expect(view.state.doc.toString()).not.toContain("New");
    view.destroy();
  });

  it("is first in a document with no scope line, an empty one too", () => {
    for (const doc of ["", "## Plan\n\nA line.\n"]) {
      const view = editor(doc, slot());
      expect(drawn(view)[0]).toBe("[slot]");
      view.destroy();
    }
  });
});
