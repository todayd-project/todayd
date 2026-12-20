// @vitest-environment jsdom
//
// A past day's log can't be changed (epic docs/epics/done/past-days.md, PD-1),
// and the post being written when the day ends stays writable until left.

import { history, undo } from "@codemirror/commands";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import { dayLog, deletePost, entries, showThreadAt } from "./entries";
import { pastDay } from "./pastday";

// jsdom has no layout: CodeMirror measures text after a scroll (as conflicts.test.ts stubs it).
for (const proto of [Range.prototype, Element.prototype] as unknown as { getClientRects?: () => unknown; getBoundingClientRect?: () => unknown }[]) {
  proto.getClientRects ??= () => ({ length: 0, item: () => null, [Symbol.iterator]: [][Symbol.iterator] });
  proto.getBoundingClientRect ??= () => ({ top: 0, bottom: 0, left: 0, right: 0, width: 0, height: 0 });
}

const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((v) => v.destroy()));

const DATE = "2026-03-10";
const doc = "Preamble\n<!-- entry 09:00 -->\nfirst\n<!-- entry 10:00 -->\nsecond\n<!-- reply 10:05 -->\nanswer\n";

/** The clock the guard reads; tests move it. */
let clock = new Date(2026, 2, 11, 9, 0);

function open(text = doc, onGrace?: (open: boolean) => void): EditorView {
  const state = EditorState.create({
    doc: text,
    extensions: [history(), entries, dayLog({ date: DATE, today: false, dayStart: () => 0 }), pastDay({ date: DATE, dayStart: () => 0, onGrace, now: () => clock })],
  });
  const view = new EditorView({ state, parent: document.body });
  views.push(view);
  return view;
}

const type = (view: EditorView, pos: number, text: string) => view.dispatch({ changes: { from: pos, insert: text }, selection: { anchor: pos + text.length }, userEvent: "input.type" });
const cut = (view: EditorView, from: number, to: number) => view.dispatch({ changes: { from, to }, userEvent: "delete.selection" });
const moveTo = (view: EditorView, pos: number) => view.dispatch({ selection: { anchor: pos }, userEvent: "select" });
const text = (view: EditorView) => view.state.doc.toString();
/** CodeMirror tells the state of a focus change a moment later. */
const settled = () => new Promise((r) => setTimeout(r, 30));
const after = (view: EditorView, word: string) => text(view).indexOf(word) + word.length;

describe("a past day", () => {
  it("takes no typing, pasting or deleting in entries, replies or the preamble", () => {
    clock = new Date(2026, 2, 11, 9, 0);
    const view = open();
    type(view, after(view, "first"), "!");
    type(view, after(view, "answer"), "!");
    type(view, after(view, "Preamble"), "!");
    view.dispatch({ changes: { from: after(view, "second"), insert: "pasted" }, userEvent: "input.paste" });
    cut(view, text(view).indexOf("first"), after(view, "first"));
    expect(text(view)).toBe(doc);
  });

  it("lets whole posts go: Delete on a header, or a selection across whole entries", () => {
    clock = new Date(2026, 2, 11, 9, 0);
    const view = open();
    deletePost(view, text(view).indexOf("<!-- reply"));
    expect(text(view)).not.toContain("answer");
    // A selection across the first entry, as the marker guard takes it: from the end of the text above.
    cut(view, after(view, "Preamble"), after(view, "first"));
    expect(text(view)).toBe("Preamble\n<!-- entry 10:00 -->\nsecond\n");
    // Not part of one.
    cut(view, after(view, "Preamble"), after(view, "sec"));
    expect(text(view)).toBe("Preamble\n<!-- entry 10:00 -->\nsecond\n");
  });

  it("lets changes without a user event through, and a conflict approved, and undo", () => {
    clock = new Date(2026, 2, 11, 9, 0);
    const view = open();
    view.dispatch({ changes: { from: after(view, "first"), insert: " (synced)" } });
    view.dispatch({ changes: { from: after(view, "second"), insert: " (approved)" }, userEvent: "input.conflict" });
    expect(text(view)).toContain("first (synced)");
    expect(text(view)).toContain("second (approved)");
    cut(view, after(view, "Preamble"), after(view, "first (synced)"));
    expect(text(view)).not.toContain("first");
    undo(view);
    expect(text(view)).toContain("first (synced)");
  });
});

describe("a thread's view", () => {
  it("takes no typing in a past day's replies, as it does on today", () => {
    clock = new Date(2026, 2, 11, 9, 0);
    const past = open();
    past.dispatch({ effects: showThreadAt(past.state, text(past).indexOf("answer")) });
    type(past, after(past, "answer"), "!");
    expect(text(past)).toBe(doc);

    clock = new Date(2026, 2, 10, 15, 0);
    const today = open();
    today.dispatch({ effects: showThreadAt(today.state, text(today).indexOf("answer")) });
    type(today, after(today, "answer"), "!");
    expect(text(today)).toContain("answer!");
  });
});

describe("today", () => {
  it("is written as before", () => {
    clock = new Date(2026, 2, 10, 15, 0);
    const view = open();
    type(view, after(view, "first"), "!");
    expect(text(view)).toContain("first!");
  });
});

describe("the day ending while I write", () => {
  /** Opens today with the cursor at the end of `word`, the note focused. */
  async function writing(word: string, onGrace?: (open: boolean) => void) {
    clock = new Date(2026, 2, 10, 23, 59);
    const view = open(doc, onGrace);
    view.focus();
    moveTo(view, after(view, word));
    await settled();
    return view;
  }

  it("keeps the post I'm in writable, and only that one", async () => {
    const view = await writing("second");
    clock = new Date(2026, 2, 11, 0, 1);
    type(view, after(view, "second"), " more");
    expect(text(view)).toContain("second more");
    type(view, after(view, "first"), "!");
    expect(text(view)).not.toContain("first!");
  });

  it("freezes the post once the cursor leaves it", async () => {
    const view = await writing("second");
    clock = new Date(2026, 2, 11, 0, 1);
    type(view, after(view, "second"), " more");
    moveTo(view, after(view, "first"));
    moveTo(view, after(view, "second more"));
    type(view, after(view, "second more"), " again");
    expect(text(view)).not.toContain("again");
  });

  it("freezes the post once the note loses the focus, and tells the banner", async () => {
    const told: boolean[] = [];
    const view = await writing("second", (open) => told.push(open));
    clock = new Date(2026, 2, 11, 0, 1);
    type(view, after(view, "second"), " more");
    expect(told).toEqual([true]);
    view.contentDOM.blur();
    await settled();
    type(view, after(view, "second more"), " again");
    expect(text(view)).not.toContain("again");
    expect(told).toEqual([true, false]);
  });

  it("freezes an idle note at the day start, the post I was in still writable", () => {
    vi.useFakeTimers();
    try {
      clock = new Date(2026, 2, 10, 23, 59);
      const told: boolean[] = [];
      const view = open(doc, (o) => told.push(o));
      view.focus();
      moveTo(view, after(view, "first"));
      vi.advanceTimersByTime(50);
      clock = new Date(2026, 2, 11, 0, 1);
      vi.advanceTimersByTime(6_000);
      expect([told, view.hasFocus]).toEqual([[true], true]);
      type(view, after(view, "first"), "!");
      type(view, after(view, "second"), "!");
      expect(text(view)).toContain("first!");
      expect(text(view)).not.toContain("second!");
    } finally {
      vi.useRealTimers();
    }
  });

  it("freezes everything when the note didn't have the focus", () => {
    clock = new Date(2026, 2, 10, 23, 59);
    const view = open();
    moveTo(view, after(view, "second"));
    clock = new Date(2026, 2, 11, 0, 1);
    type(view, after(view, "second"), " more");
    expect(text(view)).toBe(doc);
  });

  it("follows a later day start", () => {
    clock = new Date(2026, 2, 11, 2, 0);
    const state = EditorState.create({ doc, extensions: [entries, pastDay({ date: DATE, dayStart: () => 4, now: () => clock })] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    type(view, after(view, "first"), "!");
    expect(text(view)).toContain("first!");
  });
});

describe("the minutes left in a day (PD-2)", () => {
  it("count down to the day start the next calendar day, and stop once it has passed", async () => {
    const { minutesLeft } = await import("./entries");
    expect(minutesLeft(DATE, new Date(2026, 2, 10, 23, 50), 0)).toBe(10);
    expect(minutesLeft(DATE, new Date(2026, 2, 10, 23, 50, 30), 0)).toBe(10);
    expect(minutesLeft(DATE, new Date(2026, 2, 10, 23, 59, 1), 0)).toBe(1);
    expect(minutesLeft(DATE, new Date(2026, 2, 11, 0, 0), 0)).toBeNull();
    // A 04:00 day start: the day runs past midnight.
    expect(minutesLeft(DATE, new Date(2026, 2, 11, 3, 55), 4)).toBe(5);
    expect(minutesLeft(DATE, new Date(2026, 2, 10, 23, 55), 4)).toBe(245);
    expect(minutesLeft("notes/Car/chat", new Date(2026, 2, 10, 23, 55), 0)).toBeNull();
  });
});

describe("the addendum (PD-3)", () => {
  const later = new Date(2026, 2, 12, 9, 30);

  it("starts at the end of a past day, dated now, its own text written in the day view", async () => {
    const { addAddendum, addendumRanges, threadOpen } = await import("./entries");
    clock = later;
    const view = open();
    addAddendum(view, DATE, later);
    expect(text(view)).toBe(doc + "<!-- entry 2026-03-12 09:30 addendum -->\n");
    expect(threadOpen(view.state)).toBe(false);
    // The focus settles: still its own text, not a reply (the developer, 2026-11-10: "Deleted").
    await settled();
    type(view, view.state.selection.main.head, "Looking back");
    // Its own text, not a reply; the edit stamp is the real clock's, the creation the test's.
    expect(text(view).slice(doc.length)).toMatch(/^<!-- entry 2026-03-12 09:30( edited [^>]*)? addendum -->\nLooking back$/);
    // The rest of the day stays frozen.
    type(view, after(view, "first"), "!");
    expect(text(view)).not.toContain("first!");
    // A second click goes to it rather than starting another.
    addAddendum(view, DATE, later);
    expect(addendumRanges(view.state)).toHaveLength(1);
  });

  it("takes new replies in its thread on a later day", async () => {
    const { replyHere, startEntry } = await import("./entries");
    clock = later;
    const withAddendum = doc + "<!-- entry 2026-03-11 20:00 addendum -->\nLooking back\n";
    const view = open(withAddendum);
    // Its entry's own text can be changed at any time.
    type(view, after(view, "Looking back"), ", again");
    expect(text(view)).toContain("Looking back, again");
    // Reply opens its thread with a new reply, as on today.
    moveTo(view, after(view, "again"));
    expect(replyHere(view)).toBe(true);
    type(view, view.state.selection.main.head, "And more");
    expect(text(view)).toMatch(/<!-- reply \d{4}-\d\d-\d\d \d\d:\d\d -->\nAnd more$/);
    // And another, the thread open.
    expect(startEntry(view, DATE, 0, later)).toBe(true);
    type(view, view.state.selection.main.head, "Last");
    expect(text(view)).toMatch(/<!-- reply 2026-03-12 09:30( edited [^>]*)? -->\nLast$/);
  });

  it("is the only thread a new reply starts in on a past day", async () => {
    const { replyHere, startEntry, showThreadAt } = await import("./entries");
    clock = later;
    const view = open();
    moveTo(view, after(view, "first"));
    expect(replyHere(view)).toBe(false);
    view.dispatch({ effects: showThreadAt(view.state, text(view).indexOf("answer")) });
    expect(startEntry(view, DATE, 0, later)).toBe(false);
    expect(text(view)).toBe(doc);
  });

  it("is deleted whole from its header, as any thread", async () => {
    clock = later;
    const withAddendum = doc + "<!-- entry 2026-03-11 20:00 addendum -->\nLooking back\n<!-- reply 2026-03-11 20:05 -->\nmore\n";
    const view = open(withAddendum);
    deletePost(view, text(view).indexOf("<!-- entry 2026-03-11"));
    expect(text(view)).toBe(doc);
  });
});

describe("the addendum's look (PD-4)", () => {
  it("has no notes button: it isn't routed (the developer, 2026-11-10)", async () => {
    const { entryNotesFacet } = await import("./entries");
    clock = new Date(2026, 2, 12, 9, 30);
    const state = EditorState.create({
      doc: doc + "<!-- entry 2026-03-11 20:00 addendum -->\nLooking back\n",
      extensions: [entries, dayLog({ date: DATE, today: false, dayStart: () => 0 }), entryNotesFacet.of(() => {})],
    });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    expect(view.dom.querySelectorAll(".cm-entry-notes").length).toBe(2);
    expect(view.dom.querySelector(".cm-addendum-header .cm-entry-notes")).toBeNull();
  });

  it("has its tag in the header and its own lines, its replies kept apart", () => {
    clock = new Date(2026, 2, 12, 9, 30);
    const view = open(doc + "<!-- entry 2026-03-11 20:00 addendum -->\nLooking back\n<!-- reply 2026-03-11 20:05 -->\nmore\n");
    const tags = [...view.dom.querySelectorAll(".cm-addendum-tag")].map((t) => t.textContent);
    expect(tags).toEqual(["Addendum"]);
    expect([...view.dom.querySelectorAll(".cm-addendum-line")].map((l) => l.textContent)).toEqual(["Looking back"]);
    // The header shows the tag, not the word.
    expect(view.dom.querySelector(".cm-addendum-header .cm-entry-meta")).toBeNull();
    expect(view.dom.querySelectorAll(".cm-addendum-line").length).toBe(1);
  });
});

describe("an addendum's thread view", () => {
  it("offers Reply… under its last reply, with no header of a reply to come (2026-11-16)", async () => {
    const { showThreadAt } = await import("./entries");
    clock = new Date(2026, 2, 12, 9, 30);
    const view = open(doc + "<!-- entry 2026-03-11 20:00 addendum -->\nLooking back\n<!-- reply 2026-03-11 20:05 -->\nmore\n");
    view.dispatch({ effects: showThreadAt(view.state, text(view).indexOf("more")) });
    view.focus();
    await settled();
    expect(view.dom.querySelector(".cm-new-label")).toBeNull();
    expect(view.dom.querySelector(".cm-thread-write")).not.toBeNull();
  });
});
