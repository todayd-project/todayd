// @vitest-environment jsdom
//
// Threads (docs/epics/done/threads.md): a reply marker inside the entry it
// answers, written in the thread's view, read in the day view.

import { history, undo } from "@codemirror/commands";
import { EditorState, Transaction } from "@codemirror/state";
import { EditorView, runScopeHandlers } from "@codemirror/view";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { hideMarkup, markLinkKinds } from "./markup";
import {
  askHere,
  askNow,
  takeBackAsk,
  authorOf,
  closeThread,
  dropEmptyPost,
  nameOf,
  dayLog,
  entries,
  journalDate,
  mergeEntries,
  hoverEntry,
  setSparkleRest,
  parseMarker,
  seenNewChanges,
  inSight,
  showThreadAt,
  showThreadOf,
  setAuthors,
  stampAt,
  startEntry,
  startNewEntry,
  threadOpen,
  touchedNow,
} from "./entries";

/** The text of the line "Reply…" is under: its row comes right after that line. */
const repliedLine = (word: Element) => word.closest(".cm-reply-row")!.previousElementSibling!.textContent;
/** The text of the last line over the thread's bar, "Reply…"'s row aside. */
const lineText = (bar: Element) => {
  let e = bar.previousElementSibling!;
  if (e.classList.contains("cm-reply-row")) e = e.previousElementSibling!;
  return e.textContent;
};

const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((v) => v.destroy()));
// A sparkle pressed twice in a row here is two presses, not a double tap: its own test sets the rest.
beforeEach(() => setSparkleRest(0));

const today = journalDate(new Date(), 0);
const now = stampAt(new Date(), today);

/** Today. */
function open(doc: string): EditorView {
  const state = EditorState.create({
    doc,
    extensions: [history(), entries, dayLog({ date: today, today: true, dayStart: () => 0 })],
  });
  const view = new EditorView({ state, parent: document.body });
  views.push(view);
  return view;
}

const text = (view: EditorView) => view.state.doc.toString();
const head = (view: EditorView) => view.state.selection.main.head;
const type = (view: EditorView, insert: string, at = head(view)) =>
  view.dispatch({ changes: { from: at, insert }, selection: { anchor: at + insert.length }, userEvent: "input.type" });
const moveTo = (view: EditorView, pos: number) => view.dispatch({ selection: { anchor: pos }, userEvent: "select" });
const key = (view: EditorView, init: KeyboardEventInit) => runScopeHandlers(view, new KeyboardEvent("keydown", init), "editor");

/** Reply to the entry the cursor is in: Ctrl+Shift+Enter. */
function reply(view: EditorView, at: number) {
  moveTo(view, at);
  expect(key(view, { key: "Enter", ctrlKey: true, shiftKey: true })).toBe(true);
}

describe("reply markers", () => {
  it("parse like entry markers, with their kind", () => {
    expect(parseMarker("<!-- reply 11:05 edited 11:20 via phone -->")).toEqual({ kind: "reply", created: "11:05", edited: "11:20", rest: "via phone" });
    expect(parseMarker("<!-- entry 09:12 -->")?.kind).toBe("entry");
    for (const line of ["<!-- reply 9:12 -->", "<!-- Reply 09:12 -->", "<!-- replies 09:12 -->", "<!-- reply 09:12 a -- b -->"]) {
      expect(parseMarker(line), line).toBeNull();
    }
  });
});

describe("replying", () => {
  const doc = `<!-- entry 09:12 -->\nA week of history or a month?\n<!-- entry 10:30 -->\nLunch.\n`;

  it("opens the thread with a new reply after the entry's text", () => {
    const view = open(doc);
    reply(view, doc.indexOf("week"));
    expect(threadOpen(view.state)).toBe(true);
    type(view, "A week is enough.");
    expect(text(view)).toBe(`<!-- entry 09:12 -->\nA week of history or a month?\n<!-- reply ${now} -->\nA week is enough.\n<!-- entry 10:30 -->\nLunch.\n`);
  });

  it("starts another reply with Ctrl+Enter, keeping blank lines before the next entry", () => {
    const spaced = doc.replace("\n<!-- entry 10:30", "\n\n<!-- entry 10:30");
    const view = open(spaced);
    reply(view, spaced.indexOf("week"));
    type(view, "one");
    startEntry(view, today, 0);
    type(view, "two");
    expect(text(view)).toBe(
      `<!-- entry 09:12 -->\nA week of history or a month?\n<!-- reply ${now} -->\none\n<!-- reply ${now} -->\ntwo\n\n<!-- entry 10:30 -->\nLunch.\n`,
    );
  });

  it("the big + starts a new entry on the day from a thread's view, not a reply (2026-11-29)", () => {
    const view = open(doc);
    reply(view, doc.indexOf("week"));
    type(view, "one");
    startNewEntry(view, today, 0);
    type(view, "Next.");
    expect(threadOpen(view.state)).toBe(false);
    expect(text(view)).toBe(`<!-- entry 09:12 -->\nA week of history or a month?\n<!-- reply ${now} -->\none\n<!-- entry 10:30 -->\nLunch.\n<!-- entry ${now} -->\nNext.`);
  });

  it("at the end of the day works the same, and Ctrl+Enter on an empty reply stays in it", () => {
    const view = open(doc);
    reply(view, doc.indexOf("Lunch"));
    startEntry(view, today, 0);
    type(view, "Good.");
    expect(text(view)).toBe(`${doc}<!-- reply ${now} -->\nGood.`);
  });

  it("goes on with my last reply for what I type under it, however I came to the thread (2026-11-16)", () => {
    const thread = `<!-- entry 09:12 -->\nQ?\n<!-- reply ${now} -->\nA.\n`;
    /** Types `insert` at the end, as typing arrives (the input handlers); whether one took it. */
    const typeBelow = (view: EditorView, insert: string) => {
      const at = view.state.doc.length;
      moveTo(view, at);
      const took = view.state.facet(EditorView.inputHandler).some((h) => h(view, at, at, insert, () => view.state.update({})));
      if (!took) type(view, insert, at);
      return took;
    };
    const view = open(thread);
    reply(view, 3);
    undo(view); // the thread stays open, with no new reply
    expect(typeBelow(view, "B")).toBe(false);
    expect(text(view)).toMatch(/\nA\.\nB$/);
    expect(text(view).match(/<!-- reply/g)!.length).toBe(1);
    // A new paragraph of the entry, in a thread with no reply, stays the entry's.
    const alone = open(`<!-- entry 09:12 -->\nQ?\n`);
    alone.dispatch({ effects: showThreadOf(alone.state, 0) });
    expect(typeBelow(alone, "more")).toBe(false);
    expect(text(alone)).toMatch(/^<!-- entry 09:12[^\n]*-->\nQ\?\nmore$/);
  });

  it("starts a reply of mine for what I type under the agent's answer, and never adds to the answer", () => {
    // The developer, 2026-11-14: a letter typed as the answer landed under
    // my reply stayed at the answer's end.
    const mine = `<!-- entry 09:12 -->\nQ?\n<!-- reply ${now} -->\nstill typing`;
    const view = open(mine);
    reply(view, 3);
    undo(view); // the thread is open, the cursor at its end
    type(view, "!", view.state.doc.length); // written in: text here goes on in my reply
    // The answer lands under it, as a sync brings it: no user event.
    const answer = `\n<!-- reply ${now} by a1 "Iris" -->\nIt holds 60 notes.\n`;
    view.dispatch({ changes: { from: view.state.doc.length, insert: answer }, selection: { anchor: view.state.doc.length + answer.length } });
    const at = view.state.doc.length;
    const took = view.state.facet(EditorView.inputHandler).some((h) => h(view, at, at, "i", () => view.state.update({})));
    expect(took).toBe(true);
    expect(text(view)).toBe(`${mine}!${answer}<!-- reply ${now} -->\ni`);
  });

  it("is taken back by undo", () => {
    const view = open(doc);
    reply(view, doc.indexOf("week"));
    type(view, "x");
    undo(view);
    undo(view);
    expect(text(view)).toBe(doc);
  });
});

describe("the thread view", () => {
  const doc = `<!-- entry 08:00 -->\nBefore.\n<!-- entry 09:12 -->\nQ?\n<!-- reply 09:40 -->\nA.\n<!-- entry 10:30 -->\nAfter.\n`;

  it("keeps the cursor and edits inside the thread", () => {
    const view = open(doc);
    reply(view, doc.indexOf("Q?"));
    moveTo(view, 0);
    expect(head(view)).toBe(doc.indexOf("Q?"));
    moveTo(view, text(view).length);
    expect(head(view)).toBe(text(view).indexOf("\n<!-- entry 10:30"));
    const before = text(view);
    view.dispatch({ changes: { from: 0, insert: "x" }, userEvent: "input.type" });
    view.dispatch({ changes: { from: before.indexOf("After"), insert: "x" }, userEvent: "input.type" });
    expect(text(view)).toBe(before);
  });

  it("opens again from its entry's own line, on a way back", () => {
    const view = open(doc);
    const entry = doc.indexOf("<!-- entry 09:12");
    // An entry's line is in no thread's replies: going there as a search result does opens none.
    view.dispatch({ effects: showThreadAt(view.state, entry) });
    expect(threadOpen(view.state)).toBe(false);
    view.dispatch({ effects: showThreadOf(view.state, entry) });
    expect(threadOpen(view.state)).toBe(true);
    // The cursor is held to that thread.
    moveTo(view, 0);
    expect(head(view)).toBe(doc.indexOf("Q?"));
    // Open already, or not an entry's line: nothing to do.
    expect(showThreadOf(view.state, entry)).toEqual([]);
    expect(showThreadOf(view.state, doc.indexOf("A."))).toEqual([]);
  });

  it("stamps an edited reply, not its entry", () => {
    const view = open(doc);
    reply(view, doc.indexOf("Q?"));
    // Leave the new empty reply: it goes.
    moveTo(view, text(view).indexOf("A."));
    expect(text(view)).toBe(doc);
    type(view, "Yes. ", text(view).indexOf("A."));
    expect(text(view)).toContain(`<!-- entry 09:12 -->\nQ?\n<!-- reply 09:40 edited ${now} -->\nYes. A.\n`);
  });

  it("closes with Esc, the cursor at the end of the entry's text, and an empty reply goes", () => {
    const view = open(doc);
    reply(view, doc.indexOf("Q?"));
    expect(key(view, { key: "Escape" })).toBe(true);
    expect(threadOpen(view.state)).toBe(false);
    expect(text(view)).toBe(doc);
    expect(head(view)).toBe(doc.indexOf("Q?") + 2);
    expect(closeThread(view)).toBe(false);
  });

  it("loses an empty reply when the page is left with the cursor in it", () => {
    const view = open(doc);
    reply(view, doc.indexOf("Q?"));
    expect(text(view)).toContain(`<!-- reply ${now} -->`);
    expect(dropEmptyPost(view)).toBe(true);
    expect(text(view)).toBe(doc);
    // Taken out with the page, not by me: nothing to undo.
    undo(view);
    undo(view);
    expect(text(view)).not.toContain(`<!-- reply ${now} -->`);
  });

  it("keeps what has text, and an emptied entry with replies, when the page is left", () => {
    const view = open(doc);
    reply(view, doc.indexOf("Q?"));
    type(view, "More.");
    const written = text(view);
    expect(dropEmptyPost(view)).toBe(false);
    closeThread(view);
    const emptied = `<!-- entry 09:12 -->\n<!-- reply 09:40 -->\nA.\n`;
    const other = open(emptied);
    moveTo(other, emptied.indexOf("\n"));
    expect(dropEmptyPost(other)).toBe(false);
    expect(text(view)).toBe(written);
    expect(text(other)).toBe(emptied);
  });

  it("loses an empty entry when the page is left, and nothing in an editor without a log", () => {
    const view = open(doc);
    startEntry(view, today, 0);
    expect(text(view)).not.toBe(doc);
    expect(dropEmptyPost(view)).toBe(true);
    expect(text(view)).toBe(doc);
    const plain = new EditorView({ state: EditorState.create({ doc: "A note.\n" }), parent: document.body });
    views.push(plain);
    expect(dropEmptyPost(plain)).toBe(false);
  });

  it("closes when its entry goes", () => {
    const view = open(doc);
    reply(view, doc.indexOf("Q?"));
    view.dispatch({ changes: { from: 0, to: text(view).length, insert: "gone\n" } });
    expect(threadOpen(view.state)).toBe(false);
  });
});

describe("threads in the day view", () => {
  const doc = `<!-- entry 09:12 -->\nQ?\n<!-- reply 09:40 -->\nA.\n<!-- entry 10:30 -->\nAfter.\n`;

  it("are read, not written", () => {
    const view = open(doc);
    type(view, "x", doc.indexOf("A."));
    // At the next entry's start, typing would end the thread's last reply.
    type(view, "x", doc.indexOf("<!-- entry 10:30"));
    expect(text(view)).toBe(doc);
    // The entry's own text is written as ever.
    type(view, "!", doc.indexOf("Q?") + 2);
    expect(text(view)).toContain("Q?!\n<!-- reply 09:40 -->\nA.\n");
  });

  it("open in their view at a click in a reply, there to go on writing it", () => {
    const view = open(doc);
    const at = doc.indexOf("A.") + 2;
    view.dispatch({ selection: { anchor: at }, userEvent: "select.pointer" });
    expect(threadOpen(view.state)).toBe(true);
    expect(head(view)).toBe(at);
    type(view, " Yes.");
    expect(text(view)).toMatch(/<!-- reply 09:40 edited [^>]+ -->\nA. Yes.\n<!-- entry 10:30 -->/);
  });

  it("open at a tap whose cursor the browser sets late, as a phone's does", () => {
    const view = open(doc);
    // A plain select, as CodeMirror marks a tap's after its 50 ms.
    touchedNow();
    view.dispatch({ selection: { anchor: doc.indexOf("A.") + 2 }, userEvent: "select" });
    expect(threadOpen(view.state)).toBe(true);
    type(view, " Yes.");
    expect(text(view)).toContain("A. Yes.\n");
    touchedNow(0);
  });

  it("stay closed when the keyboard or a click in the entry's own text moves the cursor", () => {
    const view = open(doc);
    view.dispatch({ selection: { anchor: doc.indexOf("A.") }, userEvent: "select" });
    view.dispatch({ selection: { anchor: doc.indexOf("Q?") }, userEvent: "select.pointer" });
    view.dispatch({ selection: { anchor: doc.indexOf("After") }, userEvent: "select.pointer" });
    expect(threadOpen(view.state)).toBe(false);
  });

  it("go along with their entry when a selection takes them whole", () => {
    const view = open(doc);
    view.dispatch({ changes: { from: doc.indexOf("Q?"), to: doc.indexOf("After") }, userEvent: "delete.selection" });
    expect(text(view)).toMatch(/^<!-- entry 09:12 edited [^>]+ -->\nAfter.\n$/);
  });

  it("keep an emptied entry while it has replies", () => {
    const view = open(doc);
    view.dispatch({ changes: { from: doc.indexOf("Q?"), to: doc.indexOf("Q?") + 2 }, userEvent: "delete.backward" });
    moveTo(view, text(view).indexOf("After"));
    expect(text(view)).toMatch(/^<!-- entry 09:12 edited [^>]+ -->\n\n<!-- reply 09:40 -->\nA.\n<!-- entry 10:30 -->\nAfter.\n$/);
  });

  it("show an emptied entry as deleted in its header, in the view only", () => {
    const meta = (view: EditorView) => view.contentDOM.querySelector(".cm-entry-header .cm-entry-meta")?.textContent ?? "";
    const view = open(doc);
    expect(meta(view)).not.toContain("Deleted");
    const at = doc.indexOf("Q?");
    view.dispatch({ changes: { from: at, to: at + 2 }, selection: { anchor: at }, userEvent: "delete.backward" });
    expect(meta(view)).toBe("Deleted");
    expect(text(view)).not.toContain("Deleted");
    // Typing there brings the text back.
    type(view, "Back.", text(view).indexOf("\n\n") + 1);
    expect(meta(view)).not.toContain("Deleted");
    // With no line left between the two headers too.
    expect(meta(open(doc.replace("Q?\n", "")))).toBe("Deleted");
  });

  it("end the day's last entry: text below starts a new entry", () => {
    const last = `<!-- entry 09:12 -->\nQ?\n<!-- reply ${now} -->\nA.\n`;
    const view = open(last);
    startEntry(view, today, 0);
    expect(text(view)).toBe(`${last}<!-- entry ${now} -->\n`);
  });

  it("aren't merged into another entry", () => {
    const view = open(doc);
    view.dispatch({ selection: { anchor: doc.indexOf("Q?"), head: doc.indexOf("After") + 3 } });
    expect(mergeEntries(view)).toBe(false);
    // The last of the merged entries may have one: it goes along.
    const later = `<!-- entry 08:00 -->\nFirst.\n${doc}`;
    const view2 = open(later);
    view2.dispatch({ selection: { anchor: 22, head: later.indexOf("A.") } });
    expect(mergeEntries(view2)).toBe(true);
    expect(text(view2)).toMatch(/^<!-- entry 08:00 edited [^>]+ -->\nFirst.\nQ\?\n<!-- reply 09:40 -->\nA.\n/);
  });
});

describe("drawing", () => {
  const headers = (view: EditorView) => [...view.contentDOM.querySelectorAll(".cm-entry-header .cm-entry-time")].map((e) => e.textContent);
  const replyButtons = (view: EditorView) => view.contentDOM.querySelectorAll(".cm-entry-header .cm-reply-button").length;
  const doc = `<!-- entry 08:00 -->\nBefore.\n<!-- entry 09:12 -->\nQ?\n<!-- reply 09:40 -->\nA.\n<!-- entry 10:30 -->\nAfter.\n`;

  it("shows only the thread in its view", () => {
    const view = open(doc);
    view.dispatch({ selection: { anchor: doc.indexOf("A.") }, userEvent: "select.pointer" });
    expect(headers(view)).toEqual(["09:12", "09:40"]);
    // The way back is under the last reply.
    const bar = view.contentDOM.querySelector(".cm-thread-bar")!;
    const last = [...view.contentDOM.querySelectorAll(".cm-reply-line")].at(-1)!;
    expect(last.compareDocumentPosition(bar) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("shows Reply… on the entry under the pointer, in the day view, whatever I do meanwhile", () => {
    const view = open(doc);
    const shown = () => view.contentDOM.querySelector<HTMLButtonElement>(".cm-thread-reply");
    expect(shown()).toBeNull();
    // With a mouse the cursor shows none, by key or by click: the pointer does.
    moveTo(view, doc.indexOf("Before."));
    view.dispatch({ selection: { anchor: doc.indexOf("After.") + 2 }, userEvent: "select.pointer" });
    expect(shown()).toBeNull();
    hoverEntry(view, doc.indexOf("<!-- entry 10:30"));
    expect(repliedLine(shown()!)).toBe("After.");
    // Typing in it doesn't take it away (2026-11-24: it is at the row's right end, out of the way).
    type(view, "x");
    expect(repliedLine(shown()!)).toBe("Afxter.");
    hoverEntry(view, null);
    expect(shown()).toBeNull();
    // It opens the thread with a new reply.
    hoverEntry(view, 0);
    shown()!.click();
    expect(threadOpen(view.state)).toBe(true);
    expect(text(view)).toContain(`Before.\n<!-- reply ${now} -->\n`);
  });

  it("offers Reply… again on an entry after a reply was written in its thread, and after one was deleted (the developer, 2026-11-24)", () => {
    const view = open(doc);
    const shown = () => view.contentDOM.querySelector<HTMLButtonElement>(".cm-thread-reply");
    const entry = doc.indexOf("<!-- entry 09:12");
    hoverEntry(view, entry);
    expect(shown()).not.toBeNull();
    // A reply written in the thread's view, and back to the day.
    shown()!.click();
    type(view, "More.");
    closeThread(view);
    hoverEntry(view, null);
    hoverEntry(view, entry);
    expect(shown()).not.toBeNull();
    // The reply taken out again, as its trash does: not my typing.
    const from = text(view).indexOf(`<!-- reply ${now}`);
    view.dispatch({ changes: { from, to: text(view).indexOf("<!-- entry 10:30") } });
    expect(shown()).not.toBeNull();
  });

  it("draws Reply… alike after an entry's text and after a reply's, in the day and in the thread (the developer, 2026-11-24)", () => {
    const view = open(doc);
    const word = () => view.contentDOM.querySelector<HTMLButtonElement>(".cm-thread-write")!;
    // The day: after the text of an entry with no replies, and after the last reply of one with some.
    hoverEntry(view, doc.indexOf("<!-- entry 08:00"));
    expect(repliedLine(word())).toBe("Before.");
    hoverEntry(view, doc.indexOf("<!-- entry 09:12"));
    expect(repliedLine(word())).toBe("A.");
    // The thread's view: the same word in the same place.
    view.dispatch({ effects: showThreadAt(view.state, doc.indexOf("A.")) });
    expect(threadOpen(view.state)).toBe(true);
    expect(repliedLine(word())).toBe("A.");
    expect(view.contentDOM.querySelectorAll(".cm-thread-write").length).toBe(1);
  });

  it("puts Reply… under the entry's last line, a link's icon left in the line (the developer's screenshots, 2026-11-23 and 24)", () => {
    const linked = `<!-- entry 09:12 -->\nQ?\n[Kotor](notes/Kotor.md)\n`;
    const view = new EditorView({
      state: EditorState.create({ doc: linked, extensions: [markdown({ base: markdownLanguage }), entries, dayLog({ date: today, today: true, dayStart: () => 0 }), hideMarkup, markLinkKinds.of("journal")] }),
      parent: document.body,
    });
    views.push(view);
    // A click on the entry's other line: the link's line is drawn, with its icon.
    view.dispatch({ selection: { anchor: linked.indexOf("Q?") }, userEvent: "select.pointer" });
    hoverEntry(view, 0);
    const row = view.contentDOM.querySelector(".cm-thread-reply")!.closest(".cm-reply-row")!;
    expect(row.previousElementSibling!.querySelector(".cm-link-kind")).not.toBeNull();
    // Not in a line: nothing of it is beside the text or the cursor.
    expect(view.contentDOM.querySelector(".cm-line .cm-thread-write")).toBeNull();
  });

  it("has no trash on a post with nothing in it yet", () => {
    const view = open(doc);
    reply(view, doc.indexOf("After."));
    const header = () => [...view.contentDOM.querySelectorAll<HTMLElement>(".cm-entry-header")].at(-1)!;
    const drawn = header();
    expect(drawn.classList.contains("cm-post-empty")).toBe(true);
    // The first letter brings it, on the header as drawn.
    type(view, "x");
    expect(header()).toBe(drawn);
    expect(drawn.classList.contains("cm-post-empty")).toBe(false);
    // The entry above has text: its trash is there.
    expect(view.contentDOM.querySelector(".cm-entry-header")!.classList.contains("cm-post-empty")).toBe(false);
  });

  it("offers a line to write a reply in under the last one, unless an empty reply of mine is open there", () => {
    const view = open(doc);
    const write = () => view.contentDOM.querySelector<HTMLButtonElement>(".cm-thread-write");
    // The day view has none.
    expect(write()).toBeNull();
    // In the thread, with the cursor in my last reply, which has text: it is there. A tap in that
    // reply is how its thread opens, and without the line the thread had no way to a new reply on
    // a phone (the developer, 2026-11-21).
    view.dispatch({ selection: { anchor: doc.indexOf("A.") }, userEvent: "select.pointer" });
    expect(write()).not.toBeNull();
    // Reading higher up as well, above the way back.
    moveTo(view, doc.indexOf("Q?"));
    const back = view.contentDOM.querySelector(".cm-thread-back")!;
    expect(write()!.compareDocumentPosition(back) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    // A click starts a reply at the thread's end, as Ctrl+Enter does, and the line goes.
    write()!.click();
    expect(text(view)).toBe(doc.replace("A.\n", `A.\n<!-- reply ${now} -->\n\n`));
    expect(head(view)).toBe(text(view).indexOf("<!-- entry 10:30") - 1);
    expect(write()).toBeNull();
    // With its first letter the new reply is the last one with text, and the line is back under it.
    view.dispatch({ changes: { from: head(view), insert: "x" }, selection: { anchor: head(view) + 1 }, userEvent: "input.type" });
    expect(write()).not.toBeNull();
    view.dispatch({ changes: { from: head(view) - 1, to: head(view) }, userEvent: "delete.backward" });
    expect(write()).toBeNull();
    // Back in the entry's text by a click, the empty reply goes and "Reply…" is back,
    // alone: no header of a reply to come at the thread's end, which read as the
    // empty reply still there (the developer's screenshot, 2026-11-16).
    const last = `<!-- entry 09:12 -->\nQ?\n`;
    const day = open(last);
    reply(day, last.indexOf("Q?"));
    expect(text(day)).toBe(`${last}<!-- reply ${now} -->\n`);
    vi.useFakeTimers();
    day.contentDOM.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    day.dispatch({ selection: { anchor: last.indexOf("Q?") }, userEvent: "select.pointer" });
    day.contentDOM.dispatchEvent(new FocusEvent("focus"));
    vi.advanceTimersByTime(1);
    vi.useRealTimers();
    expect(text(day)).toBe(last);
    expect(threadOpen(day.state)).toBe(true);
    expect(day.dom.querySelector(".cm-new-label")).toBeNull();
    expect(day.contentDOM.querySelector(".cm-thread-write")).not.toBeNull();
  });

  it("keeps Reply… under the agent's last reply with the cursor on the line below it", () => {
    const answered = `<!-- entry 09:12 -->\nQ?\n<!-- reply 09:40 by a1 -->\nA.\n\n`;
    const view = open(answered);
    view.dispatch({ selection: { anchor: answered.indexOf("A.") }, userEvent: "select.pointer" });
    expect(threadOpen(view.state)).toBe(true);
    moveTo(view, answered.length);
    expect(view.contentDOM.querySelector(".cm-thread-write")).not.toBeNull();
  });

  it("lands a tap under the thread's last text at the text's end, not in the hidden blank lines", () => {
    const answered = `<!-- entry 09:12 -->\nQ?\n<!-- reply 09:40 by a1 -->\nA.\n\n`;
    const view = open(answered);
    const replyLines = () => [...view.contentDOM.querySelectorAll(".cm-reply-line")].map((e) => e.textContent);
    const tap = (pos: number) => view.dispatch({ selection: { anchor: pos }, userEvent: "select.pointer" });
    tap(answered.indexOf("A."));
    expect(threadOpen(view.state)).toBe(true);
    // A tap past the text (the page's empty space) was clamped into the blank
    // lines, which then showed as a gap over "Reply…" (the developer, 2026-11-18).
    tap(answered.length);
    expect(head(view)).toBe(answered.indexOf("A.") + 2);
    expect(replyLines()).toEqual(["A."]);
    expect(lineText(view.contentDOM.querySelector(".cm-thread-bar")!)).toBe("A.");
    // The keys still go there, and a tap in the lines once they are drawn.
    moveTo(view, answered.length);
    expect(replyLines()).toEqual(["A.", "", ""]);
    tap(answered.length - 1);
    expect(head(view)).toBe(answered.length - 1);
    // An empty reply's own line takes a tap.
    const mine = `<!-- entry 09:12 -->\nQ?\n`;
    const day = open(mine);
    reply(day, mine.indexOf("Q?"));
    const end = text(day).length;
    day.dispatch({ selection: { anchor: end }, userEvent: "select.pointer" });
    expect(head(day)).toBe(end);
  });

  it("draws the line under the day's last thread as the day's, and as the reply's in the thread's view", () => {
    const last = `<!-- entry 09:12 -->\nQ?\n<!-- reply 09:40 by a1 -->\nA.\n\nMore.\n\n`;
    const view = open(last);
    const replyLines = () => [...view.contentDOM.querySelectorAll(".cm-reply-line")].map((e) => e.textContent);
    // A blank line inside the reply is its own; the ones after its text aren't.
    expect(replyLines()).toEqual(["A.", "", "More."]);
    view.dispatch({ selection: { anchor: last.indexOf("More.") }, userEvent: "select.pointer" });
    expect(threadOpen(view.state)).toBe(true);
    // The blank lines under its last text are hidden until the cursor is in them
    // (an empty line stood over "Reply…"; the developer, 2026-11-16).
    expect(replyLines()).toEqual(["A.", "", "More."]);
    const bar = () => view.contentDOM.querySelector(".cm-thread-bar")!;
    expect(lineText(bar())).toBe("More.");
    moveTo(view, last.length);
    expect(replyLines()).toEqual(["A.", "", "More.", "", ""]);
    expect(lineText(bar())).toBe("");
    closeThread(view);
    expect(replyLines()).toEqual(["A.", "", "More."]);
    // Before another entry, the blank lines stay with the thread, as they were.
    const mid = open(`<!-- entry 09:12 -->\nQ?\n<!-- reply 09:40 -->\nA.\n\n<!-- entry 10:30 -->\nAfter.\n`);
    expect(mid.contentDOM.querySelectorAll(".cm-reply-line").length).toBe(2);
  });

  it("draws every header in the day view, with no Reply on them (it shows after an entry's text)", () => {
    const view = open(doc);
    expect(headers(view)).toEqual(["08:00", "09:12", "09:40", "10:30"]);
    expect(replyButtons(view)).toBe(0);
  });

  it("cuts a long thread short to its last 3 replies, and shows it whole from the earlier ones", () => {
    const long = `<!-- entry 09:00 -->\nQ?\n${[1, 2, 3, 4, 5].map((n) => `<!-- reply 09:0${n} -->\nr${n}\n`).join("")}<!-- entry 10:30 -->\nAfter.\n`;
    const view = open(long);
    expect(headers(view)).toEqual(["09:00", "09:03", "09:04", "09:05", "10:30"]);
    const earlier = view.contentDOM.querySelector<HTMLButtonElement>(".cm-earlier-replies button")!;
    expect(earlier.textContent).toBe("+2 earlier");
    earlier.click();
    expect(threadOpen(view.state)).toBe(false);
    expect(headers(view)).toEqual(["09:00", "09:01", "09:02", "09:03", "09:04", "09:05", "10:30"]);
    expect(text(view)).toBe(long);
    // It stays whole as the day is edited.
    type(view, "!", long.indexOf("After.") + 6);
    expect(headers(view)).toHaveLength(7);
    // A thread of 3 shows whole.
    expect(headers(open(doc))).toEqual(["08:00", "09:12", "09:40", "10:30"]);
  });
});

describe("an entry the agent posted", () => {
  it("shows in its name, its text tinted as its replies are", () => {
    const view = open(`<!-- entry 09:00 -->\nMine.\n<!-- entry 09:05 by a1 "Iris" -->\n![dip](attachments/2026-11-06/dip.png)\nBuy the dip.\n`);
    const headers = [...view.contentDOM.querySelectorAll(".cm-entry-header")];
    expect(headers[1].querySelector(".cm-entry-author")?.textContent).toBe("Iris");
    expect(headers[1].classList.contains("cm-agent-header")).toBe(true);
    const tinted = [...view.contentDOM.querySelectorAll(".cm-agent-entry-line")].map((l) => l.textContent);
    expect(tinted).toEqual(["![dip](attachments/2026-11-06/dip.png)", "Buy the dip."]);
  });

  it("keeps its paragraphs close: a blank line between them is short, and tinted", () => {
    const view = open(`<!-- entry 09:05 by a1 "Iris" -->\nOne.\n\nTwo.\n\n<!-- entry 09:10 -->\nMine.\n\nStill mine.\n<!-- reply 09:11 by a1 "Iris" -->\nA.\n\nB.\n`);
    const lines = [...view.contentDOM.querySelectorAll(".cm-line")];
    const classes = (text: string, nth = 0) => lines.filter((l) => l.textContent === text)[nth]?.className ?? "";
    const blanks = lines.filter((l) => l.textContent === "");
    // The entry's: tinted and short; after it, the gap to the next entry, neither.
    expect(blanks[0].className).toContain("cm-agent-entry-line");
    expect(blanks[0].className).toContain("cm-agent-gap");
    expect(blanks[1].className).not.toContain("cm-agent");
    // Mine stays as it is; the agent's reply's is short too.
    expect(blanks[2].className).not.toContain("cm-agent-gap");
    expect(blanks[3].className).toContain("cm-agent-gap");
    expect(classes("Two.")).not.toContain("cm-agent-gap");
  });
});

describe("the sparkle (2026-12-13; beside Reply… since 2026-12-25)", () => {
  const day = `<!-- entry 07:25 -->\n![shot](attachments/2026-12-13/shot.png)\n<!-- reply 07:26 -->\nwhat model\n`;
  // The one to press, beside "Reply…"; none is left in a header.
  const asks = (view: EditorView) => [...view.dom.querySelectorAll<HTMLButtonElement>(".cm-reply-end .cm-ask")];
  const withAgent = (doc: string) => {
    const view = open(doc);
    view.dispatch({ effects: setAuthors.of({ a1: "Ada" }) });
    return view;
  };
  /** In the day view, with the pointer on the day's first entry: its "Reply…" row is up. */
  const hovered = (doc: string) => {
    const view = withAgent(doc);
    hoverEntry(view, 0);
    return view;
  };

  it("stands left of Reply…, under the post it asks with, and makes that post a request by its marker", () => {
    const view = hovered(day);
    expect(view.contentDOM.querySelector(".cm-entry-header .cm-ask")).toBeNull();
    // One, in the row, before the word: for the post the row is under (the last with text).
    expect(asks(view)).toHaveLength(1);
    expect([...view.dom.querySelector(".cm-reply-end")!.children].map((c) => c.className)).toEqual(["cm-ask cm-reply-ask", "cm-thread-write cm-thread-reply"]);
    expect(asks(view)[0].title).toBe("Ask Ada with this post (Alt+Enter asks at once)");
    asks(view)[0].click();
    // Not sent: the Ask row sends it (send.test.ts).
    const marked = day.replace("<!-- reply 07:26 -->", "<!-- reply 07:26 ask -->");
    expect(text(view)).toBe(marked);
    // Pressed, it is filled until the Ask row takes the row's place, and nothing is lit: only an answer lights a thread.
    expect(asks(view)[0].className).toBe("cm-ask cm-reply-ask cm-ask-pressed");
    expect(asks(view)[0].getAttribute("aria-pressed")).toBe("true");
    expect(view.contentDOM.querySelector(".cm-ask-lit")).toBeNull();
    // A second press takes it back.
    asks(view)[0].click();
    expect(text(view)).toBe(day);
    asks(view)[0].click();
    expect(text(view)).toBe(marked);
    expect(view.contentDOM.querySelectorAll(".cm-entry-header")[1].textContent).not.toMatch(/ask/);
    // Taken back (the pressed sparkle beside Ask, send.ts), or undone.
    expect(takeBackAsk(view, marked.indexOf("<!-- reply 07:26"))).toBe(true);
    expect(text(view)).toBe(day);
    expect(asks(view)[0].className).toBe("cm-ask cm-reply-ask");
    asks(view)[0].click();
    undo(view);
    expect(text(view)).toBe(day);
    // Sent, it isn't taken back.
    const sent = withAgent(day.replace("<!-- reply 07:26 -->", "<!-- reply 07:26 ask sent -->"));
    expect(takeBackAsk(sent, day.indexOf("<!-- reply 07:26"))).toBe(false);
    // A post with nothing written has no row, so none to press; Alt+Enter there needs its words.
    const empty = hovered(`${day}<!-- reply 07:27 -->\n`);
    expect(asks(empty)).toHaveLength(0);
    empty.dispatch({ selection: { anchor: empty.state.doc.length } });
    expect(askHere(empty)).toBe(false);
    expect(text(empty)).toBe(`${day}<!-- reply 07:27 -->\n`);
  });

  it("leaves the second tap of a double tap alone: it neither switches back nor reaches what stands there now", () => {
    vi.useFakeTimers();
    try {
      setSparkleRest(450);
      const view = hovered(day);
      const marked = day.replace("<!-- reply 07:26 -->", "<!-- reply 07:26 ask -->");
      asks(view)[0].click();
      asks(view)[0].click();
      expect(text(view)).toBe(marked);
      // A moment later it is a press again.
      vi.advanceTimersByTime(500);
      asks(view)[0].click();
      expect(text(view)).toBe(day);
    } finally {
      vi.useRealTimers();
    }
  });

  it("is at the thread's foot too, for its last post", () => {
    const doc = "<!-- entry 07:25 -->\nA log.\n<!-- reply 07:26 -->\nwhat model\n";
    const view = withAgent(doc);
    // A click in a reply opens its thread.
    view.dispatch({ selection: { anchor: doc.indexOf("what model") }, userEvent: "select.pointer" });
    expect(view.dom.querySelector(".cm-reply-row-thread")).not.toBeNull();
    expect(asks(view)).toHaveLength(1);
    asks(view)[0].click();
    expect(text(view)).toBe(doc.replace("<!-- reply 07:26 -->", "<!-- reply 07:26 ask -->"));
  });

  it("is asked at once by Alt+Enter from the post the cursor is in", () => {
    const view = withAgent(day);
    view.dispatch({ selection: { anchor: day.indexOf("what model") + 2 } });
    expect(askHere(view)).toBe(true);
    expect(text(view)).toContain("<!-- reply 07:26 ask sent -->");
    // A post shared to the day has `sent` already: a press takes it out, so Ask is still mine to press.
    const shared = hovered("<!-- entry 08:00 via share sent -->\nhttps://example.org/a\n");
    asks(shared)[0].click();
    expect(text(shared)).toBe("<!-- entry 08:00 via share ask -->\nhttps://example.org/a\n");
  });

  it("is lit once, on the first log of a thread the agent answered in, and not to press there", () => {
    const answered = `<!-- entry 09:00 -->\nQ?\n<!-- reply 09:01 ask done -->\nwhy?\n<!-- reply 09:02 by a1 "Ada" -->\nA.\n<!-- reply 09:03 -->\nand?\n\n<!-- entry 10:00 done -->\n// delete it\n\n<!-- entry 11:00 -->\nNew.\n<!-- reply 11:01 -->\nmore\n`;
    const view = withAgent(answered);
    const sparkles = () => [...view.contentDOM.querySelectorAll(".cm-entry-header")].map((h) => (h.querySelector(".cm-ask-lit") ? "lit" : h.querySelector(".cm-ask") ? "can" : ""));
    // The answered thread: its first log lit, nothing on its replies, mine or the agent's. One the
    // agent only acted on (`done`) too. The thread it isn't in: nothing in its headers.
    expect(sparkles()).toEqual(["lit", "", "", "", "lit", "", ""]);
    // Under an answered thread "Reply…" has no sparkle (a reply there gets Ask by itself); under the other it has.
    hoverEntry(view, 0);
    expect(view.dom.querySelector(".cm-thread-reply")).not.toBeNull();
    expect(asks(view)).toHaveLength(0);
    hoverEntry(view, answered.indexOf("<!-- entry 11:00"));
    expect(asks(view)).toHaveLength(1);
    hoverEntry(view, null);
    const lit = view.contentDOM.querySelector<HTMLElement>(".cm-ask-lit")!;
    expect(lit.tagName).toBe("SPAN");
    expect(lit.title).toBe("Ada is in this thread");
    lit.click();
    expect(askNow(view, 0)).toBe(false);
    expect(askNow(view, answered.indexOf("<!-- reply 09:03"))).toBe(false);
    expect(text(view)).toBe(answered);
    // A press alone lights nothing: only an answer does.
    const pressed = withAgent("<!-- entry 09:00 ask sent -->\nQ?\n<!-- reply 09:01 -->\nmore\n");
    expect(pressed.contentDOM.querySelector(".cm-ask-lit")).toBeNull();
    // No agent known: nothing to press; a thread it answered is lit all the same, on a past day too.
    const none = open(day);
    hoverEntry(none, 0);
    expect(none.dom.querySelector(".cm-thread-reply")).not.toBeNull();
    expect(asks(none)).toHaveLength(0);
    expect(open(answered).contentDOM.querySelectorAll(".cm-ask-lit")).toHaveLength(2);
    // An entry the agent posted itself has none; nor a past day's addendum.
    expect(withAgent('<!-- entry 07:00 by a1 "Ada" job -->\nThe week.\n<!-- reply 07:05 -->\nthanks\n').contentDOM.querySelector(".cm-ask")).toBeNull();
    expect(asks(hovered("<!-- entry 2026-11-12 10:00 addendum -->\nLooking back.\n<!-- reply 2026-11-12 10:05 -->\nmore\n"))).toHaveLength(0);
  });

  it("leaves a post checked in an older day as any other: the check is gone", () => {
    const view = open("<!-- entry 00:32 checked -->\nissues / features\n");
    expect(view.contentDOM.querySelector(".cm-check")).toBeNull();
    expect(view.contentDOM.querySelector(".cm-entry-header")!.textContent).not.toContain("checked");
  });
});

describe("a folded thread", () => {
  const long = `<!-- entry 09:00 -->\nQ?\n<!-- reply 09:01 -->\nr1\n<!-- reply 09:02 by a1 "Iris" -->\nr2\n\n<!-- entry 10:30 -->\nAfter.\n`;
  const fold = (view: EditorView, i = 0) => view.contentDOM.querySelectorAll<HTMLElement>(".cm-entry-header .cm-entry-time-fold")[i];
  const folded = (view: EditorView) => view.contentDOM.querySelector<HTMLButtonElement>(".cm-folded button");
  const headers = (view: EditorView) => [...view.contentDOM.querySelectorAll(".cm-entry-header .cm-entry-time")].map((e) => e.textContent);

  it("shows a name from the day file as text on the folded line, never as markup", () => {
    const view = open(`<!-- entry 09:00 folded -->\nQ?\n<!-- reply 09:02 by a1 "<img src=x><b>Iris</b>" -->\nr\n`);
    expect(folded(view)!.textContent).toBe("1 reply · <img src=x><b>Iris</b> 09:02");
    expect(folded(view)!.querySelector("img, b")).toBeNull();
  });

  it("folds from its entry's header to one line, kept in the marker, and unfolds from that line", () => {
    const view = open(long);
    // Only an entry with a thread folds, by its time: no chevron (2026-12-13).
    expect(view.contentDOM.querySelectorAll(".cm-entry-time-fold")).toHaveLength(1);
    expect(view.contentDOM.querySelector(".cm-fold")).toBeNull();
    expect(fold(view).title).toBe("Fold the thread");
    fold(view).click();
    expect(text(view)).toBe(long.replace("<!-- entry 09:00 -->", "<!-- entry 09:00 folded -->"));
    // The entry's text stays; its replies are one line, with the last one's author and time.
    expect(headers(view)).toEqual(["09:00", "10:30"]);
    expect(view.contentDOM.textContent).toContain("Q?");
    expect(folded(view)!.textContent).toBe("2 replies · Iris 09:02");
    // The header doesn't show the word.
    expect(view.contentDOM.querySelector(".cm-entry-header")!.textContent).not.toContain("folded");
    expect(fold(view).title).toBe("Unfold the thread");
    folded(view)!.click();
    expect(text(view)).toBe(long);
    expect(headers(view)).toEqual(["09:00", "09:01", "09:02", "10:30"]);
    expect(folded(view)).toBeNull();
  });

  it("folds and unfolds from its entry's time too, and the cursor stays where it was", () => {
    const view = open(long);
    moveTo(view, long.indexOf("After"));
    const time = () => view.contentDOM.querySelector<HTMLElement>(".cm-entry-header .cm-entry-time")!;
    time().dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    time().click();
    expect(text(view)).toBe(long.replace("<!-- entry 09:00 -->", "<!-- entry 09:00 folded -->"));
    expect(view.state.sliceDoc(head(view), head(view) + 5)).toBe("After");
    time().click();
    expect(text(view)).toBe(long);
    // A reply's time, or an entry's with no thread, doesn't fold.
    expect(view.contentDOM.querySelectorAll(".cm-entry-time-fold")).toHaveLength(1);
  });

  it("is one undoable change, and a file folded elsewhere shows folded", () => {
    const view = open(long);
    fold(view).click();
    undo(view);
    expect(text(view)).toBe(long);
    const synced = open(long.replace("<!-- entry 09:00 -->", "<!-- entry 09:00 edited 09:05 sent folded -->"));
    expect(headers(synced)).toEqual(["09:00", "10:30"]);
    expect(folded(synced)!.textContent).toBe("2 replies · Iris 09:02");
    // A folded thread of many isn't cut short too.
    const many = `<!-- entry 09:00 folded -->\nQ?\n${[1, 2, 3, 4, 5].map((n) => `<!-- reply 09:0${n} -->\nr${n}\n`).join("")}`;
    const manyView = open(many);
    expect(folded(manyView)!.textContent).toBe("5 replies · 09:05");
    expect(manyView.contentDOM.querySelector(".cm-earlier-replies")).toBeNull();
  });
});

describe("a reminder come due", () => {
  it("has a bell and the word in its header, and the accent's tint", () => {
    const view = open(`<!-- entry 19:00 by a1 "Iris" reminder -->\nReminder: Call mom ([context](2026-11-06.md#12:40))\n`);
    const header = view.contentDOM.querySelector(".cm-entry-header")!;
    expect(header.classList.contains("cm-reminder-header")).toBe(true);
    expect(header.querySelector(".cm-reminder-tag")!.textContent).toBe("Reminder");
    expect(header.querySelector(".cm-entry-meta")).toBeNull();
    expect(view.contentDOM.querySelectorAll(".cm-reminder-line")).toHaveLength(1);
  });
});

describe("a new reply stands out until seen (JOB-6)", () => {
  const thread = `<!-- entry 19:39 -->\n// check the S&P\n<!-- reply 19:40 by a1 "Iris" -->\nAt 23:35.\n<!-- reply 23:36 by a1 "Iris" new job -->\nDown 1.2%.\n\n<!-- entry 23:50 -->\nLater.\n`;
  const seen = (view: EditorView, visible: (pos: number) => boolean = () => true) =>
    view.dispatch({ changes: seenNewChanges(view.state, visible), annotations: Transaction.addToHistory.of(false) });

  it("has a dot in its header, its word hidden, and goes once on screen", () => {
    const view = open(thread);
    const headers = view.contentDOM.querySelectorAll(".cm-entry-header");
    expect([...headers].map((h) => h.classList.contains("cm-new-post"))).toEqual([false, false, true, false]);
    expect(headers[2].querySelector(".cm-new-dot")).not.toBeNull();
    expect(headers[2].querySelector(".cm-entry-meta")).toBeNull();
    // Not in sight: still new.
    expect(seenNewChanges(view.state, () => false)).toEqual([]);
    seen(view);
    expect(text(view)).toBe(thread.replace(" new job", " job"));
    expect(view.contentDOM.querySelector(".cm-new-dot")).toBeNull();
    // Outside the undo history: undo doesn't bring it back.
    undo(view);
    expect(text(view)).toBe(thread.replace(" new job", " job"));
  });

  it("counts in a folded thread's line, and isn't seen while folded", () => {
    const view = open(thread.replace("19:39 -->", "19:39 folded -->"));
    const line = view.contentDOM.querySelector<HTMLButtonElement>(".cm-folded button")!;
    expect(line.textContent).toBe("1 new reply of 2 · Iris 23:36");
    expect(view.contentDOM.querySelector(".cm-folded-new")).not.toBeNull();
    // Hidden by the fold: not seen, though the editor is on screen.
    expect(seenNewChanges(view.state, () => true)).toEqual([]);
    line.click();
    seen(view);
    expect(text(view)).not.toContain(" new ");
  });
});

describe("a new reply is seen by any part of it (2026-12-06)", () => {
  it("is asked about from its marker to the end of its last line with text", () => {
    const doc = `<!-- entry 19:39 -->\n// check the S&P\n<!-- reply 23:36 by a1 "Iris" new -->\nDown 1.2%.\n\nMore tomorrow.\n\n<!-- entry 23:50 -->\nLater.\n`;
    const view = open(doc);
    const asked: [number, number][] = [];
    seenNewChanges(view.state, (from, to) => (asked.push([from, to]), false));
    expect(asked).toEqual([[doc.indexOf("<!-- reply"), doc.indexOf("More tomorrow.") + "More tomorrow.".length]]);
  });

  it("counts two lines of a post on screen, or the whole of a shorter one", () => {
    // A long answer, 1,000 px tall, in a box from 100 to 700; a line is 20 px.
    expect(inSight(-900, 100, 100, 700, 20)).toBe(false); // above the box
    expect(inSight(-880, 120, 100, 700, 20)).toBe(false); // one line of its end
    expect(inSight(-860, 140, 100, 700, 20)).toBe(true); // two lines of its end: its header far above
    expect(inSight(-200, 800, 100, 700, 20)).toBe(true); // its middle fills the box
    expect(inSight(690, 1690, 100, 700, 20)).toBe(false); // half a line at the bottom
    // A one-line post: all of it.
    expect(inSight(680, 700, 100, 700, 20)).toBe(true);
    expect(inSight(690, 710, 100, 700, 20)).toBe(false);
  });
});

describe("a job's answer (JOB-4)", () => {
  it("has a small Job tag, its word hidden", () => {
    const view = open(`<!-- entry 23:36 by a1 "Iris" job -->\n**Check the S&P** ([context](2026-11-06.md#19:39))\n\nDown 1.2%.\n`);
    const header = view.contentDOM.querySelector(".cm-entry-header")!;
    expect(header.querySelector(".cm-job-tag")!.textContent).toBe("Job");
    expect(header.querySelector(".cm-entry-meta")).toBeNull();
  });
});

describe("an open thread taking in changes from disk (THR-5)", () => {
  // As App.tsx's `takeIn` applies what a sync or another editor wrote.
  const takeIn = (view: EditorView, changes: { from: number; to: number; insert: string }) =>
    view.dispatch({ changes, annotations: Transaction.addToHistory.of(false) });
  const doc = "<!-- entry 09:12 -->\nQ?\n<!-- reply 09:40 -->\nA.\n<!-- entry 10:30 -->\nAfter.\n";
  const shown = (view: EditorView) => [...view.contentDOM.querySelectorAll(".cm-entry-header .cm-entry-time")].map((e) => e.textContent);

  it("shows a reply written on another device", () => {
    const view = open(doc);
    reply(view, doc.indexOf("Q?"));
    const at = text(view).indexOf("<!-- entry 10:30");
    takeIn(view, { from: at, to: at, insert: "<!-- reply 09:50 via phone -->\nFrom the phone.\n" });
    expect(threadOpen(view.state)).toBe(true);
    expect(shown(view)).toEqual(["09:12", "09:40", now, "09:50"]);
  });

  it("closes when its entry goes", () => {
    const view = open(doc);
    reply(view, doc.indexOf("Q?"));
    const at = text(view).indexOf("<!-- entry 10:30");
    takeIn(view, { from: 0, to: at, insert: "" });
    expect(threadOpen(view.state)).toBe(false);
    expect(text(view)).toBe("<!-- entry 10:30 -->\nAfter.\n");
  });
});

describe("the agent's replies (AGT-2)", () => {
  const doc = `<!-- entry 09:12 -->\n// a name for a cat?\n<!-- reply 09:13 by a1 -->\nMiso.\n<!-- reply 09:20 via phone -->\nNice.\n`;
  const headers = (view: EditorView) => [...view.dom.querySelectorAll(".cm-reply-header")];

  it("show the agent's name, and a look of its own", () => {
    const view = open(doc);
    view.dispatch({ effects: setAuthors.of({ a1: "Hop" }) });
    const [agent, mine] = headers(view);
    expect(agent.classList.contains("cm-agent-header")).toBe(true);
    expect(agent.querySelector(".cm-entry-author")?.textContent).toBe("Hop");
    expect(agent.querySelector(".cm-entry-meta")).toBeNull();
    expect(mine.classList.contains("cm-agent-header")).toBe(false);
    expect(mine.querySelector(".cm-entry-author")).toBeNull();
    expect(mine.querySelector(".cm-entry-meta")?.textContent).toBe("via phone");
    const lines = [...view.dom.querySelectorAll(".cm-reply-line")].map((l) => [l.textContent, l.classList.contains("cm-agent-line")]);
    expect(lines).toEqual([
      ["Miso.", true],
      ["Nice.", false],
    ]);
    // The blank line after the day's last reply is the day's: a new entry starts there.
  });

  it("keep the name the agent had when it wrote, after a rename", () => {
    const view = open(`<!-- entry 09:12 -->\n// a name for a cat?\n<!-- reply 09:13 by a1 "Otis" via phone -->\nMiso.\n<!-- reply 09:14 by a1 -->\nOr Tofu.\n`);
    view.dispatch({ effects: setAuthors.of({ a1: "Hop" }) });
    const [then, unnamed] = headers(view);
    expect(then.querySelector(".cm-entry-author")?.textContent).toBe("Otis");
    // The rest of its marker still shows, without the name.
    expect(then.querySelector(".cm-entry-meta")?.textContent).toBe("via phone");
    expect(then.classList.contains("cm-agent-header")).toBe(true);
    // A reply written without a name has the agent's name now.
    expect(unnamed.querySelector(".cm-entry-author")?.textContent).toBe("Hop");
  });

  it("show the id until the name is known", () => {
    const view = open(doc);
    expect(headers(view)[0].querySelector(".cm-entry-author")?.textContent).toBe("a1");
  });

  it("read the writer from the marker's rest", () => {
    expect(authorOf("by a1")).toBe("a1");
    expect(authorOf("via phone by a2")).toBe("a2");
    expect(authorOf("via phone")).toBeNull();
    expect(authorOf("by")).toBeNull();
    expect(authorOf('by a1 "Sir Hop"')).toBe("a1");
    expect(nameOf('by a1 "Sir Hop"')).toBe("Sir Hop");
    expect(nameOf("by a1")).toBeNull();
    expect(nameOf('by a1 ""')).toBeNull();
  });
});
