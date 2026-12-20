// @vitest-environment jsdom
//
// A comment on text selected in a note's document (comment.ts): the
// selection is quoted in a new comment of the note's one thread, with its
// section's link, and the cursor waits under it.

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("./api", () => ({ api: new Proxy({}, { get: () => () => Promise.resolve(null) }), isApiError: () => false }));
const { commentQuote, commentWith, quoted, quoteOnDay, selectedText, MAX_QUOTE } = await import("./comment");
const { markdown } = await import("@codemirror/lang-markdown");
const { articleSectionLink } = await import("./articles");
const { noteLink } = await import("./copylink");
const { dayLog, entries, noteThreads } = await import("./entries");

const KEY = "notes/Kyoto trip/threads";
const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((v) => v.destroy()));

function thread(doc: string, readOnly = false) {
  const view = new EditorView({
    state: EditorState.create({ doc, extensions: [entries, noteThreads.of(true), dayLog({ date: KEY, today: true, dayStart: () => 0 }), EditorState.readOnly.of(readOnly)] }),
    parent: document.body,
  });
  views.push(view);
  return view;
}
const NOW = new Date(2026, 11, 9, 10, 30);

describe("the quote a comment starts with", () => {
  it("is the selection as a blockquote, its section's link under it, a line to write under", () => {
    const link = noteLink("Kyoto trip", "Kyoto trip", "Where to eat");
    expect(commentQuote("Ramen near the station.\n\n- Ichiran\n", link)).toBe("> Ramen near the station.\n>\n> - Ichiran\n\n[Kyoto trip › Where to eat](notes/Kyoto%20trip.md#where-to-eat)\n\n");
    // The link is under the quote, not in it: it isn't the note's words.
    expect(commentQuote("One line", null)).toBe("> One line\n\n");
  });

  it("is cut when long: the rest is in the note", () => {
    // A passage quoted where it stands is quoted once, however much of its line was selected.
    expect(commentQuote("> Said by another.\n>\n> And more.", null)).toBe("> Said by another.\n>\n> And more.\n\n");
    expect(commentQuote("by another.\n>\n> And more.", null)).toBe("> by another.\n>\n> And more.\n\n");
    const quote = commentQuote("a".repeat(MAX_QUOTE + 50), null);
    expect(quote).toBe(`> ${"a".repeat(MAX_QUOTE)}…\n\n`);
  });

  it("reads the main selection, trimmed, and nothing from a cursor", () => {
    const doc = "# Kyoto\n\n  Ramen near the station.  \n";
    expect(selectedText(EditorState.create({ doc, selection: { anchor: 9, head: doc.length } }))).toBe("Ramen near the station.");
    expect(selectedText(EditorState.create({ doc, selection: { anchor: 9 } }))).toBe("");
  });
});

describe("a comment on a selection", () => {
  it("is the note's first comment, the quote in it and the cursor under it", () => {
    const view = thread("");
    expect(commentWith(view, KEY, 0, commentQuote("Ramen near the station.", null), NOW)).toBe(true);
    expect(view.state.doc.toString()).toBe("<!-- entry 2026-12-09 10:30 -->\n> Ramen near the station.\n\n");
    expect(view.state.selection.main.head).toBe(view.state.doc.length);
  });

  it("is a new comment after the ones there, which stay as they are", () => {
    const before = "<!-- entry 2026-12-01 09:00 -->\nIs this still right?\n<!-- reply 2026-12-01 09:01 by a1 \"Ada\" -->\nYes.\n";
    const view = thread(before);
    expect(commentWith(view, KEY, 0, commentQuote("Ichiran", null), NOW)).toBe(true);
    const doc = view.state.doc.toString();
    expect(doc.startsWith(before)).toBe(true);
    expect(doc.slice(before.length)).toMatch(/^<!-- (entry|reply) 2026-12-09 10:30 -->\n> Ichiran\n\n$/);
  });

  it("isn't started in a thread that can't be written", () => {
    const view = thread("", true);
    expect(commentWith(view, KEY, 0, commentQuote("Ichiran", null), NOW)).toBe(false);
    expect(view.state.doc.toString()).toBe("");
  });
});

describe("a quote whose end falls inside a link or an emphasis", () => {
  const doc = "Read [the long report](https://example.com/report) and **think twice** about it.\n";
  const state = EditorState.create({ doc, extensions: [markdown()] });
  const at = (words: string) => doc.indexOf(words);

  it("takes the link whole, not half its address", () => {
    expect(quoted(state, at("Read"), at("long") + 4)).toBe("Read [the long report](https://example.com/report)");
    expect(quoted(state, at("report]"), at("and") + 3)).toBe("[the long report](https://example.com/report) and");
  });

  it("takes an emphasis whole, and leaves alone what it holds whole or doesn't touch", () => {
    expect(quoted(state, at("and"), at("think") + 5)).toBe("and **think twice**");
    expect(quoted(state, at("Read"), at(" about"))).toBe("Read [the long report](https://example.com/report) and **think twice**");
    expect(quoted(state, at("about"), doc.length)).toBe("about it.");
    expect(quoted(state, 4, 4)).toBe("");
  });
});

describe("a passage of an article quoted on today", () => {
  const text = commentQuote("The marginal cost of a second look is nearly zero.", articleSectionLink("The Cost of Looking", "https://example.com/looking", "Why now"));
  const day = (doc: string) => {
    const view = new EditorView({ state: EditorState.create({ doc, extensions: [entries, dayLog({ date: "2026-12-11", today: true, dayStart: () => 0 })] }), parent: document.body });
    views.push(view);
    return view;
  };

  it("is a new entry: the quote, under it and not in it its section's link, and the cursor under them", () => {
    const view = day("<!-- entry 08:00 -->\nMorning.\n");
    expect(quoteOnDay(view, "2026-12-11", 0, text, new Date(2026, 11, 11, 10, 30))).toBe(true);
    expect(view.state.doc.toString()).toBe(
      "<!-- entry 08:00 -->\nMorning.\n<!-- entry 10:30 -->\n> The marginal cost of a second look is nearly zero.\n\n[The Cost of Looking › Why now](https://example.com/looking#why-now)\n\n",
    );
    expect(view.state.selection.main.head).toBe(view.state.doc.length);
  });

  it("keeps the cursor in the entry when the editor is given the focus with it", () => {
    // The developer, 2026-12-12: a search's question put on today was left behind for a new
    // entry under it, as if posted. The focus counted as my coming back to the log.
    // Not the frame's timer: jsdom can't measure text for CodeMirror.
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
    vi.setSystemTime(new Date(2026, 11, 11, 10, 30));
    try {
      const view = day("<!-- entry 08:00 -->\nMorning.\n");
      view.focus();
      view.contentDOM.dispatchEvent(new FocusEvent("focus"));
      expect(quoteOnDay(view, "2026-12-11", 0, "> Search: kyoto\n>\n> May 12\n\n// ", new Date(2026, 11, 11, 10, 30))).toBe(true);
      const end = view.state.doc.length;
      vi.advanceTimersByTime(50);
      expect(view.state.doc.toString()).toBe("<!-- entry 08:00 -->\nMorning.\n<!-- entry 10:30 -->\n> Search: kyoto\n>\n> May 12\n\n// ");
      expect(view.state.selection.main.head).toBe(end);
      // A focus on its own, later, is coming back: the next entry's line is where the cursor goes.
      vi.advanceTimersByTime(1000);
      view.contentDOM.dispatchEvent(new FocusEvent("focus"));
      vi.advanceTimersByTime(50);
      expect(view.state.doc.toString().endsWith("// \n")).toBe(true);
      expect(view.state.selection.main.head).toBe(view.state.doc.length);
    } finally {
      vi.useRealTimers();
    }
  });

  it("is an entry of its own with a thread open, not a reply in it", () => {
    const view = day("<!-- entry 08:00 -->\nMorning.\n<!-- reply 08:05 -->\nA thought.\n");
    view.dispatch({ selection: { anchor: view.state.doc.length } });
    expect(quoteOnDay(view, "2026-12-11", 0, text, new Date(2026, 11, 11, 10, 30))).toBe(true);
    const doc = view.state.doc.toString();
    expect(doc.match(/<!-- entry /g)!.length, doc).toBe(2);
    expect(doc.indexOf("> The marginal")).toBeGreaterThan(doc.lastIndexOf("<!-- entry "));
    expect(doc.slice(doc.lastIndexOf("<!-- entry "))).not.toContain("<!-- reply");
  });
});
