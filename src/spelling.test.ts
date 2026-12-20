// @vitest-environment jsdom
//
// The spelling underlines (spelling.ts): drawn again only when they change.
// An update for nothing, at every change of the viewport, could change the
// viewport again: on a phone a shown photo at a day's end flipped it every
// frame, the page jumping between two places (2026-11-21).

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("./api", () => ({
  api: {
    checkSpelling: (words: string[]) => Promise.resolve(words.map((w) => w !== "teh")),
    suggestSpelling: () => Promise.resolve([]),
  },
}));
const { spelling } = await import("./spelling");

const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((v) => v.destroy()));

describe("the spelling underlines", () => {
  it("are drawn again only when they change", async () => {
    const view = new EditorView({ state: EditorState.create({ doc: "the cat sat on teh mat", extensions: spelling }), parent: document.body });
    views.push(view);
    const plugin = () => view.plugin(spelling) as unknown as { refresh(): void };
    await vi.waitFor(() => expect(view.contentDOM.querySelector(".cm-misspelled")?.textContent).toBe("teh"));
    const dispatch = vi.spyOn(view, "dispatch");
    // As after a viewport change: nothing new to underline, no update.
    plugin().refresh();
    plugin().refresh();
    expect(dispatch).not.toHaveBeenCalled();
  });

  it("draws a new underline once its word is known misspelled", async () => {
    const v2 = new EditorView({ state: EditorState.create({ doc: "teh end", extensions: spelling }), parent: document.body });
    views.push(v2);
    await vi.waitFor(() => expect(v2.contentDOM.querySelector(".cm-misspelled")?.textContent).toBe("teh"));
  });
});
