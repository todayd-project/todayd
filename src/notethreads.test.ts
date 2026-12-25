// @vitest-environment jsdom
//
// A note's thread (docs/epics/note-threads.md): the file under a note's
// document. A note has one thread, about the whole of it: the note is what
// an entry is on a day, and every post a reply to it. Folded to one line
// when the note opens.

import { history, undo } from "@codemirror/commands";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { clearComments, closeThread, dayLog, deletePost, entries, footEvents, noteThreads, openThreadEntry, setAuthors, setFootParts, setSparkleRest, showNoteThreadAt, sinceText, startEntry, threadOpen } from "./entries";
import { type FindUnsent, forgetAsides, sendButtons } from "./send";
import { answers, applyAnswers } from "./answers";
import { ask, type Question } from "./dialog";
import { mailDrafts } from "./maildraft";

// The app's dialog, answered by each test.
vi.mock("./dialog", () => ({ ask: vi.fn() }));

const views: EditorView[] = [];
// Noon on Nov 30: the last 24 hours start at noon on Nov 29.
beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2026, 10, 30, 12, 0));
});
afterEach(() => {
  views.splice(0).forEach((v) => v.destroy());
  vi.useRealTimers();
});

/** The key that stands for a date in a note's thread. */
const KEY = "notes/Kotor trip/threads";

function open(doc: string): EditorView {
  const state = EditorState.create({
    doc,
    extensions: [history(), entries, noteThreads.of(true), dayLog({ date: KEY, today: true, dayStart: () => 0 })],
  });
  const view = new EditorView({ state, parent: document.body });
  views.push(view);
  return view;
}

const text = (view: EditorView) => view.state.doc.toString();
/** The lines of text drawn: none while the thread is folded. */
const shown = (view: EditorView) => [...view.dom.querySelectorAll(".cm-line")].map((l) => l.textContent).join("\n");
const fold = (view: EditorView) => view.dom.querySelector<HTMLElement>(".cm-note-fold button");

const THREAD = "<!-- entry 2026-11-20 09:00 -->\nWhich resort?\n<!-- reply 2026-11-20 09:01 by a1 -->\nThe one by the river.\n<!-- reply 2026-11-28 12:31 -->\nThe second night isn't booked.\n";

describe("a note's thread", () => {
  it("is folded to one line when the note opens: its replies and the last one's time", () => {
    const view = open(THREAD);
    expect(threadOpen(view.state)).toBe(false);
    expect(shown(view)).not.toContain("Which resort?");
    expect(shown(view)).not.toContain("The second night isn't booked.");
    expect(fold(view)!.textContent).toMatch(/^3 comments · 1d ago$/);
    expect(view.dom.textContent).not.toContain("Back to the day");
  });

  it("has its lit sparkle on the comments' line once the agent answered, not on its oldest comment (2026-12-13)", () => {
    const view = open(THREAD);
    // Folded, and open: on the line, in its button, with no word added to it.
    expect(fold(view)!.querySelector(".cm-fold-lit")).not.toBeNull();
    fold(view)!.click();
    expect(fold(view)!.querySelector(".cm-fold-lit")).not.toBeNull();
    expect(fold(view)!.textContent).toBe("3 comments");
    expect(view.dom.querySelector(".cm-entry-header .cm-ask-lit")).toBeNull();
    // Comments the agent never answered: none.
    const mine = open("<!-- entry 2026-11-20 09:00 -->\nWhich resort?\n<!-- reply 2026-11-28 12:31 ask -->\nAnd the trains?\n");
    expect(fold(mine)!.querySelector(".cm-fold-lit")).toBeNull();
  });

  describe("the sparkle beside Comment… (2026-12-25)", () => {
    /** A note's thread with an agent to ask, and the requests the core would find in it. */
    const asking = (doc: string, unsent: Awaited<ReturnType<FindUnsent>> = []) => {
      const find = vi.fn<FindUnsent>(async () => unsent);
      const state = EditorState.create({ doc, extensions: [history(), entries, noteThreads.of(true), dayLog({ date: KEY, today: true, dayStart: () => 0 }), sendButtons(find)] });
      const view = new EditorView({ state, parent: document.body });
      views.push(view);
      view.dispatch({ effects: setAuthors.of({ a1: "Ada" }) });
      fold(view)!.click();
      return view;
    };
    const row = (view: EditorView) => [...(view.dom.querySelector(".cm-comment-row, .cm-send-row")?.querySelectorAll("button") ?? [])].map((b) => b.textContent || b.className);
    const sparkle = (view: EditorView) => view.dom.querySelector<HTMLButtonElement>(".cm-reply-end .cm-ask, .cm-send-row .cm-ask")!;
    beforeEach(() => {
      setSparkleRest(0);
      forgetAsides();
      localStorage.clear();
    });

    it("is to press under my last comment where the agent hasn't answered, and makes that comment a request", () => {
      const doc = "<!-- entry 2026-11-20 09:00 -->\nWhich resort?\n<!-- reply 2026-11-28 12:31 -->\nAnd the trains?\n";
      const view = asking(doc);
      expect(row(view)).toEqual(["Clear comments", "cm-ask cm-reply-ask", "Comment…"]);
      sparkle(view).click();
      expect(text(view)).toBe(doc.replace("12:31 -->", "12:31 ask -->"));
      // Until the Ask row is up the row's own sparkle is the pressed one; a press takes it back.
      expect(sparkle(view).className).toBe("cm-ask cm-reply-ask cm-ask-pressed");
      sparkle(view).click();
      expect(text(view)).toBe(doc);
      // Nothing in a header: a note's lit mark is on the comments' line.
      expect(view.dom.querySelector(".cm-entry-header .cm-ask")).toBeNull();
    });

    it("is pressed by itself on my comment where the agent has answered, off at a press with the note as it is, and on again", async () => {
      const view = asking(THREAD, [{ entry: 0, created: "2026-11-20 09:00", post: 2, asked: false }]);
      await vi.waitFor(() => expect(view.dom.querySelector(".cm-send")).not.toBeNull());
      expect(row(view)).toEqual(["cm-ask cm-reply-ask cm-ask-pressed", "Ask Ada"]);
      sparkle(view).click();
      expect(text(view)).toBe(THREAD);
      expect(row(view)).toEqual(["Clear comments", "cm-ask cm-reply-ask", "Comment…"]);
      sparkle(view).click();
      expect(text(view)).toBe(THREAD);
      expect(row(view)).toEqual(["cm-ask cm-reply-ask cm-ask-pressed", "Ask Ada"]);
    });

    it("has none under the agent's comment, or with no agent", () => {
      const view = asking("<!-- entry 2026-11-20 09:00 done -->\nWhich resort?\n<!-- reply 2026-11-20 09:01 by a1 -->\nThe one by the river.\n");
      expect(row(view)).toEqual(["Clear comments", "Comment…"]);
      const none = open("<!-- entry 2026-11-20 09:00 -->\nWhich resort?\n");
      fold(none)!.click();
      expect([...none.dom.querySelectorAll(".cm-comment-row button")].map((b) => b.textContent)).toEqual(["Clear comments", "Comment…"]);
    });
  });

  it("unfolds by a click on its line, every post a reply to the note, and folds again by the line or Esc", () => {
    const view = open(THREAD);
    fold(view)!.click();
    expect(threadOpen(view.state)).toBe(true);
    expect(shown(view)).toContain("Which resort?");
    expect(shown(view)).toContain("The one by the river.");
    expect(shown(view)).toContain("The second night isn't booked.");
    // The cursor is at the end of its text: a reply goes there.
    expect(view.state.selection.main.head).toBe(THREAD.length - 1);
    expect(fold(view)!.textContent).toBe("3 comments");
    expect(view.dom.querySelector(".cm-thread-back")).toBeNull();
    // Flat: the first post is drawn as a reply to the note, as the others, with no thread of its own to fold.
    expect(view.dom.querySelectorAll(".cm-entry-header").length).toBe(3);
    expect(view.dom.querySelectorAll(".cm-entry-header:not(.cm-reply-header)").length).toBe(0);
    expect(view.dom.querySelector(".cm-fold")).toBeNull();
    fold(view)!.click();
    expect(threadOpen(view.state)).toBe(false);
    expect(shown(view)).not.toContain("Which resort?");
    fold(view)!.click();
    // What closes a day's thread (Esc) folds it.
    expect(closeThread(view)).toBe(true);
    expect(threadOpen(view.state)).toBe(false);
    expect(text(view)).toBe(THREAD);
  });

  it("draws a mail's draft with Send and Discard in the comments, and Send puts its word on the marker there (2026-12-07)", async () => {
    // The developer: a mail asked for under a note is drafted in its comments, as in a day's thread.
    const doc = '<!-- entry 2026-11-30 11:00 done -->\n// mail this note to pat@example.org\n<!-- reply 2026-11-30 11:01 by a1 "Ada" mail-draft mail=19a -->\nTo: pat@example.org\nSubject: Kotor\n\nThe plan.\n';
    const state = EditorState.create({ doc, extensions: [history(), entries, noteThreads.of(true), dayLog({ date: KEY, today: true, dayStart: () => 0 }), mailDrafts()] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    fold(view)!.click();
    const buttons = () => [...view.dom.querySelectorAll<HTMLButtonElement>(".cm-mail-row button")];
    expect(buttons().map((b) => b.textContent)).toEqual(["Send", "Discard"]);
    vi.mocked(ask).mockResolvedValueOnce(true);
    buttons()[0].click();
    await new Promise((r) => setTimeout(r));
    expect(text(view)).toBe(doc.replace("mail=19a -->", "mail=19a mail-send -->"));
  });

  it("keeps Clear comments and Comment… under a comment going on over blank lines (2026-12-07)", () => {
    // The developer's screenshot: Enter twice after a comment's first line, and the row stood under that
    // line, the cursor two lines below it.
    const view = open(THREAD);
    fold(view)!.click();
    const under = () => {
      const row = view.dom.querySelector(".cm-comment-row")!;
      const lines = [...view.dom.querySelectorAll(".cm-line")];
      return (lines[lines.length - 1].compareDocumentPosition(row) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0;
    };
    expect(under()).toBe(true);
    const end = view.state.doc.length;
    view.dispatch({ changes: { from: end, insert: "\n\n" }, selection: { anchor: end + 2 } });
    expect(under()).toBe(true);
    // The cursor back in the text: the blank lines aren't drawn, and the row is under the text.
    view.dispatch({ selection: { anchor: end - 1 } });
    expect(under()).toBe(true);
  });

  it("clears every comment in one press, asked first, and one undo brings them back", async () => {
    // The developer, 2026-12-05: "a clear comment button at the end of the comments … delete all comments in one press".
    const view = open("Before any comment\n\n" + THREAD);
    fold(view)!.click();
    const clear = view.dom.querySelector<HTMLButtonElement>(".cm-comment-row .cm-comments-clear")!;
    // At the row's other end from "Comment…".
    expect([...clear.parentElement!.querySelectorAll("button")].map((b) => b.textContent)).toEqual(["Clear comments", "Comment…"]);
    const asked: Question[] = [];
    vi.mocked(ask).mockImplementation(async (q) => (asked.push(q), false));
    clear.click();
    await Promise.resolve();
    expect(asked.map((q) => [q.title, q.message, q.ok, q.cancel])).toEqual([["Clear all comments?", "The note's 3 comments are deleted, on every device. The note itself stays as it is.", "Clear", "Keep them"]]);
    expect(text(view)).toBe("Before any comment\n\n" + THREAD);
    vi.mocked(ask).mockResolvedValue(true);
    view.dom.querySelector<HTMLButtonElement>(".cm-comments-clear")!.click();
    for (let i = 0; i < 3; i++) await Promise.resolve();
    expect(text(view)).toBe("Before any comment\n");
    expect(threadOpen(view.state)).toBe(false);
    expect(fold(view)).toBeNull();
    undo(view);
    expect(text(view)).toBe("Before any comment\n\n" + THREAD);
    // Read-only (an archived note's): nothing to clear.
    const frozen = new EditorView({ state: EditorState.create({ doc: THREAD, extensions: [entries, noteThreads.of(true), EditorState.readOnly.of(true)] }), parent: document.body });
    views.push(frozen);
    expect(clearComments(frozen)).toBe(false);
    expect(text(frozen)).toBe(THREAD);
  });

  it("says the agent stops when its comments are cleared while it answers in them (2026-12-21)", async () => {
    const state = EditorState.create({ doc: THREAD, extensions: [entries, noteThreads.of(true), dayLog({ date: KEY, today: true, dayStart: () => 0 }), answers(() => {})] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    fold(view)!.click();
    applyAnswers(view, [{ date: KEY, entry: 0, created: "2026-11-20 09:00", state: "writing", replies: [], post: 2, thinking: "", stop: true }], false);
    const asked: Question[] = [];
    vi.mocked(ask).mockImplementation(async (q) => (asked.push(q), false));
    view.dom.querySelector<HTMLButtonElement>(".cm-comments-clear")!.click();
    await Promise.resolve();
    expect(asked[0].message).toBe("The note's 3 comments are deleted, on every device, and the agent stops answering. The note itself stays as it is.");
    // Ended: as before.
    applyAnswers(view, [{ date: KEY, entry: 0, created: "2026-11-20 09:00", state: "ended" }], false);
    view.dom.querySelector<HTMLButtonElement>(".cm-comments-clear")!.click();
    await Promise.resolve();
    expect(asked[1].message).toBe("The note's 3 comments are deleted, on every device. The note itself stays as it is.");
  });

  it("takes a new reply while folded: it unfolds, and the reply is at its end with the date in its marker", () => {
    const view = open(THREAD);
    expect(startEntry(view, KEY, 0, new Date(2026, 10, 30, 9, 5))).toBe(true);
    expect(text(view)).toBe(`${THREAD}<!-- reply 2026-11-30 09:05 -->\n`);
    expect(openThreadEntry(view.state)).toBe("2026-11-20 09:00");
    // Folded with the reply left empty: the reply goes.
    expect(closeThread(view)).toBe(true);
    expect(text(view).trimEnd()).toBe(THREAD.trimEnd());
  });

  it("has no line for an empty file, and the first thing written there starts the thread, unfolded", () => {
    const view = open("");
    expect(threadOpen(view.state)).toBe(false);
    expect(fold(view)).toBeNull();
    expect(startEntry(view, KEY, 0, new Date(2026, 10, 30, 9, 5))).toBe(true);
    expect(text(view)).toBe("<!-- entry 2026-11-30 09:05 -->\n");
    expect(openThreadEntry(view.state)).toBe("2026-11-30 09:05");
  });

  it("takes no typing while folded, and still takes a change that isn't mine", () => {
    const view = open(THREAD);
    view.dispatch({ changes: { from: 0, insert: "x" }, userEvent: "input.type" });
    view.dispatch({ changes: { from: 0, to: 5 }, userEvent: "delete.backward" });
    expect(text(view)).toBe(THREAD);
    // As a sync or the agent's answer comes: no user event.
    view.dispatch({ changes: { from: THREAD.length, insert: "<!-- reply 2026-11-30 10:00 by a1 new -->\nBooked.\n" } });
    expect(threadOpen(view.state)).toBe(false);
    expect(fold(view)!.textContent).toBe("4 comments · 2h ago");
  });

  it("shows the posts of a second entry with it: two devices each started the thread", () => {
    const view = open(`${THREAD}<!-- entry 2026-11-29 08:00 -->\nFrom the phone.\n`);
    expect(fold(view)!.textContent).toMatch(/^4 comments · /);
    fold(view)!.click();
    expect(shown(view)).toContain("Which resort?");
    expect(shown(view)).toContain("From the phone.");
    expect(startEntry(view, KEY, 0, new Date(2026, 10, 30, 9, 5))).toBe(true);
    expect(text(view).endsWith("From the phone.\n<!-- reply 2026-11-30 09:05 -->\n")).toBe(true);
  });

  it("opens unfolded while a plan in it isn't finished, from the plan's post; folded once it is", () => {
    // The developer, 2026-12-04: approving on another note's page and coming back, the plan was folded away.
    const plan = (state: string) => `${THREAD}<!-- reply 2026-11-28 12:40 by a1 "Ada" workflow ${state} -->\n**Plan: Split it**\n○ 1. Move the ideas ⟵ waits for you\n`;
    const waiting = open(plan("waiting"));
    expect(threadOpen(waiting.state)).toBe(true);
    expect(shown(waiting)).toContain("**Plan: Split it**");
    expect(shown(waiting)).not.toContain("Which resort?");
    for (const state of ["planned", "running", "paused"]) expect(threadOpen(open(plan(state)).state)).toBe(true);
    expect(threadOpen(open(plan("finished")).state)).toBe(false);
  });

  it("opens folded though it has replies of the last 24 hours; unfolded, those shown, the earlier ones behind one line", () => {
    // A clean view of the note when it opens (the developer, 2026-12-04); until then it opened unfolded.
    const view = open(`${THREAD}<!-- reply 2026-11-29 13:00 -->\nBooked it.\n<!-- reply 2026-11-30 09:00 by a1 new -->\nGood.\n`);
    expect(threadOpen(view.state)).toBe(false);
    expect(fold(view)!.textContent).toBe("5 comments · 3h ago");
    fold(view)!.click();
    expect(threadOpen(view.state)).toBe(true);
    expect(shown(view)).toContain("Booked it.");
    expect(shown(view)).toContain("Good.");
    expect(shown(view)).not.toContain("Which resort?");
    expect(shown(view)).not.toContain("The second night isn't booked.");
    expect(fold(view)!.textContent).toBe("3 earlier comments");
    // The earlier ones by a click; then the line folds the whole thread.
    fold(view)!.click();
    expect(shown(view)).toContain("Which resort?");
    expect(fold(view)!.textContent).toBe("5 comments");
    fold(view)!.click();
    expect(threadOpen(view.state)).toBe(false);
    expect(fold(view)!.textContent).toBe("5 comments · 3h ago");
  });

  it("deletes its first post alone: the next one becomes the file's entry, and the thread stays open", () => {
    const view = open(THREAD);
    fold(view)!.click();
    expect(deletePost(view, 0)).toBe(true);
    expect(text(view)).toBe(THREAD.slice(THREAD.indexOf("<!-- reply 2026-11-20 09:01")).replace("<!-- reply 2026-11-20 09:01 by a1 -->", "<!-- entry 2026-11-20 09:01 by a1 -->"));
    expect(threadOpen(view.state)).toBe(true);
    expect(shown(view)).not.toContain("Which resort?");
  });

  it("folds when its file is emptied under it", () => {
    const view = open(THREAD);
    fold(view)!.click();
    view.dispatch({ changes: { from: 0, to: THREAD.length } });
    expect(threadOpen(view.state)).toBe(false);
    expect(fold(view)).toBeNull();
  });

  it("unfolds at the post a link names, and not for one that is gone", () => {
    const view = open(THREAD);
    view.dom.scrollIntoView = () => {};
    expect(showNoteThreadAt(view, "2026-11-01 09:00")).toBe(false);
    expect(threadOpen(view.state)).toBe(false);
    expect(showNoteThreadAt(view, "2026-11-20 09:01")).toBe(true);
    expect(threadOpen(view.state)).toBe(true);
    expect(view.state.selection.main.head).toBe(THREAD.indexOf("The one by the river."));
  });

  it("carries the note's links' parts ahead of its comments on its one line, and says whether it draws the line", () => {
    // The note's foot line (epic links; NoteLinks.tsx): "› 2 sources  › linked from 1  › 3 comments · …".
    const pressed: string[] = [];
    const drawn: boolean[] = [];
    const events = footEvents.of({ press: (k) => pressed.push(k), drawn: (d) => drawn.push(d) });
    const state = EditorState.create({ doc: THREAD, extensions: [history(), entries, noteThreads.of(true), events, dayLog({ date: KEY, today: true, dayStart: () => 0 })] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    expect(drawn).toEqual([true]);
    view.dispatch({ effects: setFootParts.of([{ key: "sources", label: "2 sources", open: false }, { key: "linked_from", label: "linked from 1", open: true }]) });
    const buttons = () => [...view.dom.querySelectorAll<HTMLElement>(".cm-note-fold button")];
    expect(buttons().map((b) => b.textContent)).toEqual(["2 sources", "linked from 1", "3 comments · 1d ago"]);
    buttons()[0].click();
    buttons()[2].click();
    expect(pressed).toEqual(["sources", "comments"]);
    expect(threadOpen(view.state)).toBe(true);
    // Open, the line over the thread has them too.
    expect(buttons().map((b) => b.textContent)).toEqual(["2 sources", "linked from 1", "3 comments"]);
    // The unfolded part is marked (filled in the theme): Linked from's list here, the comments too.
    expect(buttons().map((b) => b.getAttribute("aria-expanded"))).toEqual(["false", "true", "true"]);
    // Its posts gone, the page draws the line.
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: "" } });
    expect(drawn).toEqual([true, false]);
  });

  it("says how long ago its last post was in few words", () => {
    const now = new Date(2026, 10, 30, 12, 0);
    expect(["2026-11-30 12:00", "2026-11-30 11:55", "2026-11-30 00:01", "2026-11-29 12:00", "2026-11-23 12:01", "2026-11-23 12:00", "2025-12-25 09:00"].map((t) => sinceText(t, now))).toEqual([
      "now",
      "5m ago",
      "11h ago",
      "1d ago",
      "6d ago",
      "Nov 23",
      "Dec 25, 2025",
    ]);
  });

  it("unfolds whole for a link to an earlier post, not only its last day's replies", () => {
    const view = open(`${THREAD}<!-- reply 2026-11-30 09:00 by a1 -->\nGood.\n`);
    view.dom.scrollIntoView = () => {};
    expect(showNoteThreadAt(view, "2026-11-20 09:00")).toBe(true);
    expect(shown(view)).toContain("Which resort?");
    expect(shown(view)).toContain("Good.");
  });
});
