// @vitest-environment jsdom
//
// A note's times in words (notetimes.ts), drawn at the bottom right of its document.

import { describe, expect, it } from "vitest";
import { noteTimes } from "./notetimes";

describe("a note's times", () => {
  const today = "2026-11-19";

  it("says when it was made and when its document last changed", () => {
    expect(noteTimes("2026-11-03", "2026-11-17", today)).toBe("Created 3 Nov · updated 2 days ago");
    expect(noteTimes("2026-11-03", "2026-11-19", today)).toBe("Created 3 Nov · updated today");
    expect(noteTimes("2026-11-03", "2026-11-18", today)).toBe("Created 3 Nov · updated yesterday");
    expect(noteTimes("2026-10-01", "2026-11-05", today)).toBe("Created 1 Oct · updated on 5 Nov");
  });

  it("names the year when it isn't this one", () => {
    expect(noteTimes("2019-04-01", "2025-12-30", today)).toBe("Created 1 Apr 2019 · updated on 30 Dec 2025");
    // Across the new year, a week is still counted in days.
    expect(noteTimes(null, "2026-12-30", "2027-01-02")).toBe("Updated 3 days ago");
  });

  it("says one when it has one, and nothing for neither", () => {
    expect(noteTimes("2026-11-19", "2026-11-19", today)).toBe("Created 19 Nov");
    expect(noteTimes(null, "2026-11-12", today)).toBe("Updated on 12 Nov");
    expect(noteTimes("2026-11-12", null, today)).toBe("Created 12 Nov");
    expect(noteTimes(null, null, today)).toBe("");
  });
});

describe("a note's times at its foot", async () => {
  const { EditorState } = await import("@codemirror/state");
  const { EditorView } = await import("@codemirror/view");
  const { setNoteFoot, noteFoot } = await import("./notetimes");

  it("draws them after the last line, changes them, and writes nothing", () => {
    const doc = "## Stay\n\nA resort.\n";
    const view = new EditorView({ state: EditorState.create({ doc, extensions: noteFoot("Created 3 Nov") }), parent: document.body });
    const foot = () => view.contentDOM.querySelector(".cm-note-times");
    expect(foot()?.textContent).toBe("Created 3 Nov");
    expect(view.contentDOM.lastElementChild).toBe(foot());
    view.dispatch({ effects: setNoteFoot.of("Created 3 Nov · updated today") });
    expect(foot()?.textContent).toBe("Created 3 Nov · updated today");
    view.dispatch({ effects: setNoteFoot.of("") });
    expect(foot()).toBeNull();
    expect(view.state.doc.toString()).toBe(doc);
    view.destroy();
  });

  it("draws nothing under an empty note: the times come with its first words (2026-12-01)", () => {
    const view = new EditorView({ state: EditorState.create({ doc: "", extensions: noteFoot("Created 1 Dec") }), parent: document.body });
    const foot = () => view.contentDOM.querySelector(".cm-note-times");
    expect(foot()).toBeNull();
    view.dispatch({ changes: { from: 0, insert: " \n" } });
    expect(foot()).toBeNull();
    view.dispatch({ changes: { from: 0, insert: "Kotor" } });
    expect(foot()?.textContent).toBe("Created 1 Dec");
    view.dispatch({ changes: { from: 0, to: view.state.doc.length } });
    expect(foot()).toBeNull();
    view.destroy();
  });
});
