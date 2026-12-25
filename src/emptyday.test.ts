// @vitest-environment jsdom
//
// An empty day's one quiet line (emptyday.ts): there while no line of the
// day has a word, after the cursor, and never part of the text.

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { emptyDay, emptyDayAt, emptyDayWords } from "./emptyday";

const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((v) => v.destroy()));
const at = (doc: string) => emptyDayAt(EditorState.create({ doc }));

describe("an empty day's line", () => {
  it("is drawn on the first empty line after the last marker, only while nothing is written", () => {
    expect(at("")).toBe(0);
    const empty = "<!-- entry 09:00 -->\n";
    expect(at(empty)).toBe(empty.length);
    expect(at("<!-- entry 09:00 -->\n\n\n")).toBe("<!-- entry 09:00 -->\n".length);
    expect(at("<!-- entry 09:00 -->\nmilk\n")).toBeNull();
    expect(at("<!-- entry 09:00 -->\nmilk\n<!-- entry 10:00 -->\n")).toBeNull();
    // A day that starts with sections has words of its own.
    expect(at("## Plan\n<!-- entry 09:00 -->\n")).toBeNull();
  });

  it("says how to ask the agent once its name and ask word are known", () => {
    expect(emptyDayWords("//", "Juno")).toBe("Write what's on your mind. Start a line with // to ask Juno.");
    expect(emptyDayWords(null, "Juno")).toBe("Write what's on your mind.");
    expect(emptyDayWords("//", null)).toBe("Write what's on your mind.");
  });

  it("goes at the first letter and is not in the text", () => {
    const view = new EditorView({ state: EditorState.create({ doc: "<!-- entry 09:00 -->\n", extensions: emptyDay }), parent: document.body });
    views.push(view);
    const line = () => view.contentDOM.querySelector(".cm-empty-day");
    expect(line()?.textContent).toBe("Write what's on your mind.");
    expect(view.state.doc.toString()).toBe("<!-- entry 09:00 -->\n");
    view.dispatch({ changes: { from: view.state.doc.length, insert: "m" } });
    expect(line()).toBeNull();
    view.dispatch({ changes: { from: view.state.doc.length - 1, to: view.state.doc.length } });
    expect(line()).not.toBeNull();
  });
});
