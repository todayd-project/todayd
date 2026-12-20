// @vitest-environment jsdom
//
// A note's summary on its page (notesummary.ts, TC-8): the `>` paragraph
// at the document's top, muted with the agent's mark and tooltip, as Rust
// reads it (`notes::split_lead`); a placeholder on an empty document.

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { afterEach, describe, expect, it } from "vitest";
import { type RefreshSummary, summaryLines, noteSummary } from "./notesummary";

const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((v) => v.destroy()));

function open(doc: string): EditorView {
  // With markdown, as in the app: its own Enter carries a quote on.
  const view = new EditorView({ state: EditorState.create({ doc, extensions: [markdown({ base: markdownLanguage }), noteSummary("Juno")] }), parent: document.body.appendChild(document.createElement("div")) });
  views.push(view);
  return view;
}

const lines = (doc: string) => summaryLines(EditorState.create({ doc }));

describe("a note's summary (TC-8)", () => {
  it("is the quote at the document's top, up to its first other line", () => {
    // A research note: its line right above a heading.
    expect(lines("> Research on the historical cities of the Silk Road\n## Samarkand\n")).toEqual([1]);
    expect(lines("\n> One\n> two.\n\n> A quote.\n")).toEqual([2, 3]);
    expect(lines("Text\n\n> A quote.\n")).toEqual([]);
    expect(lines("")).toEqual([]);
  });

  it("has the agent's icon, its note opened and closed by a tap, and follows edits", () => {
    const view = open("> Places to eat in Seoul\n> and Busan.\n\n- Dalbit\n");
    expect(view.contentDOM.querySelectorAll(".cm-note-summary").length).toBe(2);
    const first = view.contentDOM.querySelector(".cm-note-summary-first") as HTMLElement;
    const icon = () => view.contentDOM.querySelector(".cm-note-summary-mark") as HTMLButtonElement;
    expect(first.contains(icon())).toBe(true);
    expect(view.contentDOM.querySelector(".cm-note-summary-note")).toBeNull();
    // A tap: the note under the paragraph, the cursor where it was, the document as it was.
    const before = view.state.selection.main.head;
    icon().click();
    const note = view.contentDOM.querySelector(".cm-note-summary-note") as HTMLElement;
    expect(note.textContent).toBe("The note's scope: what kind of log belongs here. Logs are matched to the note by it. Juno keeps it; edit it and it's yours, left as you wrote it. Delete it for a fresh one.");
    expect(icon().getAttribute("aria-expanded")).toBe("true");
    expect(note.previousElementSibling?.textContent).toContain("and Busan.");
    expect(view.state.selection.main.head).toBe(before);
    expect(view.state.doc.toString()).toBe("> Places to eat in Seoul\n> and Busan.\n\n- Dalbit\n");
    // Again: closed.
    icon().click();
    expect(view.contentDOM.querySelector(".cm-note-summary-note")).toBeNull();
    // Deleted: no summary, no icon; the list stays as it is.
    view.dispatch({ changes: { from: 0, to: view.state.doc.line(3).to + 1 } });
    expect(view.contentDOM.querySelector(".cm-note-summary, .cm-note-summary-mark")).toBeNull();
    expect(view.state.doc.toString()).toBe("- Dalbit\n");
  });

  it("hides the icon and its note while I write in the summary", async () => {
    const view = open("> Places to eat in Seoul\n\n- Dalbit\n");
    const icon = () => view.contentDOM.querySelector(".cm-note-summary-mark") as HTMLButtonElement | null;
    icon()!.click();
    // The cursor on the summary, unfocused (a note opens with it at the top): the icon stays.
    expect(icon()).not.toBeNull();
    view.focus();
    // CodeMirror tells the field of a focus a moment later.
    await new Promise((r) => setTimeout(r, 50));
    view.dispatch({ selection: { anchor: 5 } });
    expect(icon()).toBeNull();
    expect(view.contentDOM.querySelector(".cm-note-summary-note")).toBeNull();
    expect(view.contentDOM.querySelector(".cm-note-summary")).not.toBeNull();
    // On the list below: back, the note closed.
    view.dispatch({ selection: { anchor: view.state.doc.line(3).from } });
    expect(icon()).not.toBeNull();
    expect(icon()!.getAttribute("aria-expanded")).toBe("false");
    expect(view.contentDOM.querySelector(".cm-note-summary-note")).toBeNull();
  });

  it("asks for nothing on an empty document: only to write there (2026-12-01)", () => {
    const view = open("");
    expect(view.dom.querySelector(".cm-placeholder")?.textContent).toBe("Write here…");
  });

  describe("typed into an empty document (2026-12-01: the first words are the note's, not its scope)", () => {
    const type = async (view: EditorView, text: string, userEvent = "input.type") => {
      view.dispatch({ changes: { from: view.state.doc.length, insert: text }, selection: { anchor: view.state.doc.length + text.length }, userEvent });
      await new Promise((r) => setTimeout(r, 5));
    };

    it("stays as typed: no `> ` is put before it, and the note has no scope", async () => {
      const view = open("");
      await type(view, "P");
      expect(view.state.doc.toString()).toBe("P");
      await type(view, "laces to eat");
      expect(view.state.doc.toString()).toBe("Places to eat");
      expect(summaryLines(view.state)).toEqual([]);
    });

    it("a `>` line of my own at the top is still its scope", async () => {
      const view = open("");
      await type(view, "> Places to eat");
      expect(summaryLines(view.state)).toEqual([1]);
    });

    it("Enter at a scope's end leaves it: a blank line, then plain text (2026-11-21)", async () => {
      const view = open("");
      await type(view, "> Packing list");
      const enter = () => view.contentDOM.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
      enter();
      expect(view.state.doc.toString()).toBe("> Packing list\n\n");
      expect(view.state.selection.main.head).toBe(view.state.doc.length);
      await type(view, "passport");
      expect(view.state.doc.toString()).toBe("> Packing list\n\npassport");
      expect(summaryLines(view.state)).toEqual([1]);
    });

    it("Backspace right after `> ` takes both away", async () => {
      const view = open("");
      await type(view, "> ");
      view.contentDOM.dispatchEvent(new KeyboardEvent("keydown", { key: "Backspace", bubbles: true }));
      expect(view.state.doc.toString()).toBe("");
    });
  });

  describe("mine once I edit it (TC-9, 2026-11-12)", () => {
    /** An editor on `doc` with a pod that says the line is `whose`; `asked` counts the hand-backs. */
    const withOwner = async (doc: string, whose: string, asked: boolean[] = []) => {
      let now = whose;
      const owner = async (handBack?: boolean) => {
        asked.push(!!handBack);
        if (handBack) now = "agent";
        return now;
      };
      const view = new EditorView({ state: EditorState.create({ doc, extensions: noteSummary("Juno", () => async () => "unchanged", () => owner) }), parent: document.body.appendChild(document.createElement("div")) });
      views.push(view);
      await new Promise((r) => setTimeout(r, 0));
      return view;
    };
    const mark = (view: EditorView) => view.contentDOM.querySelector(".cm-note-summary-mark") as HTMLButtonElement;
    const note = (view: EditorView) => view.contentDOM.querySelector(".cm-note-summary-note") as HTMLElement | null;
    const give = (view: EditorView) => view.contentDOM.querySelector(".cm-note-summary-give") as HTMLButtonElement | null;

    it("shows a pin on a line of mine, and hands it back at my asking", async () => {
      const asked: boolean[] = [];
      const view = await withOwner("> Bugs and ideas for my app\n\n- one\n", "mine", asked);
      expect(mark(view).className).toContain("cm-note-summary-mine");
      mark(view).click();
      expect(note(view)!.firstChild!.textContent).toBe("The note's scope: what kind of log belongs here. Logs are matched to the note by it. It's yours: Juno leaves it as you wrote it.");
      expect(give(view)!.textContent).toBe("Let Juno keep it");
      // The refresh icon on mine only asks for a suggestion.
      expect((note(view)!.querySelector(".cm-note-summary-refresh") as HTMLButtonElement).title).toBe("Ask for a suggestion");
      give(view)!.click();
      await new Promise((r) => setTimeout(r, 0));
      expect(asked).toEqual([false, true]);
      expect(mark(view).className).not.toContain("cm-note-summary-mine");
      expect(give(view)).toBeNull();
      expect(note(view)!.textContent).toContain("Juno keeps it");
    });

    it("becomes mine as I type in the agent's line, not when a sync changes it", async () => {
      const asked: boolean[] = [];
      const view = await withOwner("> Bugs in my app\n\n- one\n", "agent", asked);
      expect(mark(view).className).not.toContain("cm-note-summary-mine");
      expect(give(view)).toBeNull();
      // A sync's change to the line: the pod is asked again.
      view.dispatch({ changes: { from: 2, insert: "All " } });
      await new Promise((r) => setTimeout(r, 0));
      expect(asked).toEqual([false, false]);
      expect(mark(view).className).not.toContain("cm-note-summary-mine");
      // Typing below it changes nothing; typing in it makes it mine at once.
      view.dispatch({ changes: { from: view.state.doc.length, insert: "- two\n" }, userEvent: "input.type" });
      expect(mark(view).className).not.toContain("cm-note-summary-mine");
      view.dispatch({ changes: { from: 2, insert: "Every " }, userEvent: "input.type" });
      expect(mark(view).className).toContain("cm-note-summary-mine");
      expect(asked.length).toBe(2);
    });

    it("has no pin and no hand-back without a pod", () => {
      const view = open("> Bugs in my app\n\n- one\n");
      view.dispatch({ changes: { from: 2, insert: "Every " }, userEvent: "input.type" });
      expect(mark(view).className).not.toContain("cm-note-summary-mine");
    });
  });

  describe("written again now, by the icon in its note (2026-11-11)", () => {
    const withRefresh = (doc: string, refresh?: RefreshSummary) => {
      const view = new EditorView({ state: EditorState.create({ doc, extensions: noteSummary("Juno", () => refresh) }), parent: document.body.appendChild(document.createElement("div")) });
      views.push(view);
      return view;
    };
    const icon = (view: EditorView) => view.contentDOM.querySelector(".cm-note-summary-refresh") as HTMLButtonElement | null;
    /** A tap on the agent's icon: the note comes down. */
    const open = (view: EditorView) => (view.contentDOM.querySelector(".cm-note-summary-mark") as HTMLButtonElement).click();

    it("isn't there without a pod", () => {
      expect(icon(withRefresh("> Places to eat\n\n- Dalbit\n"))).toBeNull();
    });

    it("asks once, turns while it works, and says when nothing changed", async () => {
      let answer: (outcome: string) => void = () => {};
      let asked = 0;
      const view = withRefresh("> Places to eat\n\n- Dalbit\n", () => {
        asked++;
        return new Promise((r) => (answer = r));
      });
      // Not there until the note is open; then at the note's end (the developer, 2026-11-12).
      expect(icon(view)).toBeNull();
      open(view);
      expect(icon(view)!.parentElement!.className).toBe("cm-note-summary-note");
      icon(view)!.click();
      expect(icon(view)!.disabled).toBe(true);
      expect(icon(view)!.className).toContain("cm-note-summary-refreshing");
      icon(view)!.click();
      expect(asked).toBe(1);
      answer("unchanged");
      await new Promise((r) => setTimeout(r, 0));
      expect(icon(view)!.disabled).toBe(false);
      expect(view.contentDOM.querySelector(".cm-note-summary-note")!.textContent).toBe("No change: Juno finds the line still fits the note.");
      // A rewrite shows on the line itself: the note is back to what the line is.
      icon(view)!.click();
      answer("written");
      await new Promise((r) => setTimeout(r, 0));
      expect(view.contentDOM.querySelector(".cm-note-summary-note")!.textContent).toContain("The note's scope");
    });

    it("says why it failed", async () => {
      const view = withRefresh("> Places to eat\n", async () => {
        throw { kind: "offline", message: "The pod can't be reached" };
      });
      open(view);
      icon(view)!.click();
      await new Promise((r) => setTimeout(r, 0));
      expect(view.contentDOM.querySelector(".cm-note-summary-note")!.textContent).toBe("The pod can't be reached");
    });
  });
});
