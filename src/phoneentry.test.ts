// @vitest-environment jsdom
//
// A new entry on a phone: its marker goes in before the first letter, since
// one written during an input method's composition breaks the composition.

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import { canReplyHere, dayLog, entries, holdStarted, journalDate, replyHere, startEntry, threadOpen } from "./entries";

vi.mock("./device", () => ({ isPhone: true, isNarrow: () => true }));

const views: EditorView[] = [];
afterEach(() => {
  views.splice(0).forEach((v) => v.destroy());
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const date = () => journalDate(new Date(), 0);

function open(doc: string, anchor: number) {
  vi.useFakeTimers();
  const state = EditorState.create({
    doc,
    selection: { anchor },
    extensions: [entries, dayLog({ date: date(), today: true, dayStart: () => 0 })],
  });
  const view = new EditorView({ state, parent: document.body });
  views.push(view);
  vi.spyOn(view, "hasFocus", "get").mockReturnValue(true);
  return view;
}

/** Lets the view see its state: any update will do. */
function settle(view: EditorView) {
  view.dispatch({});
  vi.advanceTimersByTime(1);
}

describe("a new entry on a phone", () => {
  it("gets its marker when the cursor lands where it would start", () => {
    const view = open("hello\n", 6);
    settle(view);
    expect(view.state.doc.toString()).toMatch(/^hello\n<!-- entry [\d:]+ -->\n$/);
    expect(view.state.selection.main.head).toBe(view.state.doc.length);
  });

  it("gets none with the cursor in the text", () => {
    const view = open("hello\n", 2);
    settle(view);
    expect(view.state.doc.toString()).toBe("hello\n");
  });

  it("is taken back if the keyboard closes with nothing written", () => {
    const view = open("hello\n", 6);
    settle(view);
    view.contentDOM.dispatchEvent(new FocusEvent("blur"));
    expect(view.state.doc.toString()).toBe("hello\n");
  });

  it("started by a button is taken back too if the keyboard closes with nothing written", () => {
    const view = open("hello\n", 2);
    startEntry(view, date(), 0);
    settle(view);
    expect(view.state.doc.toString()).toMatch(/^hello\n<!-- entry [\d:]+ -->\n$/);
    view.contentDOM.dispatchEvent(new FocusEvent("blur"));
    expect(view.state.doc.toString()).toBe("hello\n");
  });

  it("stays once something is written", () => {
    const view = open("hello\n", 6);
    settle(view);
    view.dispatch({ changes: { from: view.state.doc.length, insert: "이" }, userEvent: "input.type.compose" });
    view.contentDOM.dispatchEvent(new FocusEvent("blur"));
    expect(view.state.doc.toString()).toMatch(/^hello\n<!-- entry [\d:]+ -->\n이$/);
  });
});

describe("a new reply on a phone", () => {
  const doc = "<!-- entry 09:12 -->\nA week or a month?\n<!-- reply 09:40 -->\nA week.\n\n<!-- entry 10:30 -->\nLunch.\n";
  const blank = doc.indexOf("\n\n<!-- entry 10:30") + 1;

  /** The first entry's thread open at 18:00 by Reply (the edit bar's button), "A month." written in the new reply. */
  function inThread() {
    const day = new Date();
    vi.useFakeTimers();
    vi.setSystemTime(new Date(day.getFullYear(), day.getMonth(), day.getDate(), 18, 0));
    const view = open(doc, doc.indexOf("week"));
    expect(replyHere(view)).toBe(true);
    expect(threadOpen(view.state)).toBe(true);
    const at = view.state.selection.main.head;
    view.dispatch({ changes: { from: at, insert: "A month." }, selection: { anchor: at + 8 }, userEvent: "input.type" });
    expect(view.state.doc.toString()).toBe(doc.replace("A week.\n", "A week.\n<!-- reply 18:00 -->\nA month.\n"));
    return view;
  }

  /** Back at 18:31: a tap at `pos`, which gets the focus again. */
  function tapAt(view: EditorView, pos: number) {
    view.contentDOM.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    view.dispatch({ selection: { anchor: pos } });
    view.contentDOM.dispatchEvent(new FocusEvent("focus"));
    vi.advanceTimersByTime(1);
    settle(view);
  }

  /** Back at 18:31: a tap in the entry's text, then "Reply…" under the thread's last reply. */
  function afterPause(view: EditorView) {
    vi.setSystemTime(new Date(Date.now() + 31 * 60_000));
    tapAt(view, doc.indexOf("week"));
    view.contentDOM.querySelector<HTMLButtonElement>(".cm-thread-write")!.click();
    settle(view);
  }

  it("gets no marker when the cursor lands under my reply's text: that goes on with it (2026-11-16)", () => {
    const view = inThread();
    const before = view.state.doc.toString();
    vi.setSystemTime(new Date(Date.now() + 31 * 60_000));
    tapAt(view, before.indexOf("\n\n<!-- entry 10:30") + 1);
    expect(view.state.doc.toString()).toBe(before);
  });

  it("is offered by Reply… after a tap in my own last reply, the keyboard up or down (2026-11-21)", () => {
    const view = inThread();
    tapAt(view, view.state.doc.toString().indexOf("month"));
    expect(view.contentDOM.querySelector(".cm-thread-write")).not.toBeNull();
    view.contentDOM.dispatchEvent(new FocusEvent("blur"));
    expect(view.contentDOM.querySelector(".cm-thread-write")).not.toBeNull();
    view.contentDOM.querySelector<HTMLButtonElement>(".cm-thread-write")!.click();
    settle(view);
    expect(view.state.doc.toString()).toContain("A month.\n<!-- reply 18:00 -->\n");
  });

  it("gets its marker from Reply… under the thread's last reply", () => {
    const view = inThread();
    afterPause(view);
    expect(view.state.doc.toString()).toBe(doc.replace("A week.\n", "A week.\n<!-- reply 18:00 -->\nA month.\n<!-- reply 18:31 -->\n\n"));
    expect(view.state.doc.lineAt(view.state.selection.main.head).text).toBe("");
  });

  it("is taken back if the keyboard closes with nothing written, blank lines as they were", () => {
    const view = inThread();
    const before = view.state.doc.toString();
    afterPause(view);
    view.contentDOM.dispatchEvent(new FocusEvent("blur"));
    expect(view.state.doc.toString()).toBe(before);
  });

  it("taken back under the day's last thread leaves no blank line between its text and Reply…", () => {
    // The developer's screenshots, 2026-11-20: Reply…, then the keyboard closed with nothing written, left
    // the cursor on the file's last line, which was then drawn in the agent's reply as an empty line.
    const last = `<!-- entry 21:14 -->\nWhen?\n<!-- reply 21:16 by a1 "Iris" -->\nOn the 25th.\n`;
    const view = open(last, last.indexOf("25th"));
    view.dispatch({ selection: { anchor: last.indexOf("25th") }, userEvent: "select.pointer" });
    expect(threadOpen(view.state)).toBe(true);
    view.contentDOM.querySelector<HTMLButtonElement>(".cm-thread-write")!.click();
    settle(view);
    expect(view.state.doc.toString()).toMatch(/<!-- reply [\d:]+ -->\n$/);
    view.contentDOM.dispatchEvent(new FocusEvent("blur"));
    expect(view.state.doc.toString()).toBe(last);
    expect(view.state.selection.main.head).toBe(last.indexOf("25th.") + 5);
    const lines = [...view.contentDOM.querySelectorAll(".cm-reply-line")].map((e) => e.textContent);
    expect(lines).toEqual(["On the 25th."]);
    expect(view.contentDOM.querySelector(".cm-thread-write")).not.toBeNull();
  });

  it("started by a button is taken back too if the keyboard closes with nothing written", () => {
    const view = open("hello\n", 2);
    startEntry(view, date(), 0);
    settle(view);
    expect(view.state.doc.toString()).toMatch(/^hello\n<!-- entry [\d:]+ -->\n$/);
    view.contentDOM.dispatchEvent(new FocusEvent("blur"));
    expect(view.state.doc.toString()).toBe("hello\n");
  });

  it("stays for a photo while the picker has the focus, and is taken back after if nothing came", () => {
    const view = inThread();
    afterPause(view);
    const started = view.state.doc.toString();
    view.dispatch({ effects: holdStarted.of(true) });
    view.contentDOM.dispatchEvent(new FocusEvent("blur"));
    expect(view.state.doc.toString()).toBe(started);
    // The photo goes into the new reply, not the one before.
    const at = view.state.selection.main.head;
    view.dispatch({ changes: { from: at, insert: "![photo](attachments/a.png)" }, userEvent: "input.drop" });
    view.dispatch({ effects: holdStarted.of(false) });
    expect(view.state.doc.toString()).toBe(started.replace("<!-- reply 18:31 -->\n\n", "<!-- reply 18:31 -->\n![photo](attachments/a.png)\n"));
    // Nothing picked: let go, and the next blur takes it back.
    const again = inThread();
    const before = again.state.doc.toString();
    afterPause(again);
    again.dispatch({ effects: holdStarted.of(true) });
    again.contentDOM.dispatchEvent(new FocusEvent("blur"));
    again.dispatch({ effects: holdStarted.of(false) });
    again.contentDOM.dispatchEvent(new FocusEvent("blur"));
    expect(again.state.doc.toString()).toBe(before);
  });

  it("stays once something is written", () => {
    const view = inThread();
    afterPause(view);
    const at = view.state.selection.main.head;
    view.dispatch({ changes: { from: at, insert: "이" }, selection: { anchor: at + 1 }, userEvent: "input.type.compose" });
    view.contentDOM.dispatchEvent(new FocusEvent("blur"));
    expect(view.state.doc.toString()).toBe(doc.replace("A week.\n", "A week.\n<!-- reply 18:00 -->\nA month.\n<!-- reply 18:31 -->\n이\n"));
  });

  it("isn't started on an entry without text, such as one just started", () => {
    const view = open(doc, doc.indexOf("week"));
    expect(canReplyHere(view.state)).toBe(true);
    const fresh = doc + "<!-- entry 18:00 -->\n";
    const view2 = open(fresh, fresh.length);
    expect(canReplyHere(view2.state)).toBe(false);
    expect(replyHere(view2)).toBe(false);
    expect(view2.state.doc.toString()).toBe(fresh);
    expect(threadOpen(view2.state)).toBe(false);
  });

  it("isn't started by Reply inside a thread", () => {
    const view = inThread();
    expect(replyHere(view)).toBe(false);
  });

  it("isn't started by Reply on another day", () => {
    const state = EditorState.create({ doc, selection: { anchor: blank }, extensions: [entries, dayLog({ date: "2000-01-01", today: false, dayStart: () => 0 })] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    expect(replyHere(view)).toBe(false);
  });

  it("shows Reply… on the entry the cursor is in, with no tap or typing to bring it or lose it (the developer, 2026-11-24)", () => {
    const doc = `<!-- entry 08:00 -->\nBefore.\n<!-- entry 09:12 -->\nAfter.\n`;
    const view = open(doc, doc.indexOf("Before.") + 2);
    // The line its row is under.
    const line = () => view.contentDOM.querySelector(".cm-thread-reply")?.closest(".cm-reply-row")?.previousElementSibling?.textContent;
    expect(line()).toBe("Before.");
    // Typing leaves it there.
    view.dispatch({ changes: { from: doc.indexOf("Before.") + 2, insert: "x" }, selection: { anchor: doc.indexOf("Before.") + 3 }, userEvent: "input.type" });
    expect(line()).toBe("Bexfore.");
    // The cursor in another entry, however it came there: that entry's.
    view.dispatch({ selection: { anchor: view.state.doc.toString().indexOf("After.") } });
    expect(line()).toBe("After.");
  });
});
