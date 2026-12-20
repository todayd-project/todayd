// @vitest-environment jsdom
//
// The marks on what changed in a note's document since I last read it
// (changemarks.ts, TOP-10).

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it } from "vitest";
import { addChangeMarks, changeMarks, lineRanges } from "./changemarks";

const marked = (view: EditorView) => [...view.dom.querySelectorAll(".cm-changed")].map((l) => l.textContent);

describe("change marks", () => {
  it("mark the lines of what changed, skip blank ones, and move with edits", () => {
    const doc = "## Hotels\n\nHarbor Osaka.\nCheck-in 3pm.\n\n## Food\n\n- Ramen\n";
    const view = new EditorView({ state: EditorState.create({ doc, extensions: [changeMarks] }), parent: document.body });
    view.dispatch({ effects: addChangeMarks.of(lineRanges(view.state.doc, [[3, 5], [8, 8], [40, 41]])) });
    expect(marked(view)).toEqual(["Harbor Osaka.", "Check-in 3pm.", "- Ramen"]);
    // Typing above keeps them on their lines; marking a line twice marks it once.
    view.dispatch({ changes: { from: 0, insert: "Intro.\n\n" } });
    view.dispatch({ effects: addChangeMarks.of(lineRanges(view.state.doc, [[10, 10]])) });
    expect(marked(view)).toEqual(["Harbor Osaka.", "Check-in 3pm.", "- Ramen"]);
    view.destroy();
  });
});
