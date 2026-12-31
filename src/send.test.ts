// @vitest-environment jsdom
//
// Send under a request to the agent: shown where the core says a request
// waits for it, and marking its post `sent`, which the pod answers.

import { EditorState } from "@codemirror/state";
import { EditorView, runScopeHandlers } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import { type Asked, asked, dayLog, entries, journalDate, newEntryAt, sending, setAuthors, showThreadAt, threadOpen, hoverEntry, setSparkleRest } from "./entries";

// No Tauri under jsdom: the day log listens to it as it starts.
vi.hoisted(() => {
  (window as unknown as { __TAURI_INTERNALS__: object }).__TAURI_INTERNALS__ = { transformCallback: () => 0, invoke: () => Promise.resolve(null) };
});
import { type FindUnsent, focusSend, forgetAsides, sendButtons, setWayToPod, unsentShown } from "./send";
import { setOnline } from "./online";

const views: EditorView[] = [];
afterEach(() => {
  setSparkleRest(0);
  views.splice(0).forEach((v) => v.destroy());
  forgetAsides();
  setWayToPod(null);
});

const doc = `<!-- entry 09:00 -->\nThinking.\n<!-- reply 09:02 -->\n// a name for a cat?\nmaybe short\n\n<!-- entry 09:30 -->\nLunch.\n`;

/** The first thread's view, where Ask shows (2026-11-21: not in the day log's). */
async function open(find: FindUnsent, named = true, text = doc): Promise<EditorView> {
  const state = EditorState.create({ doc: text, extensions: [entries, sendButtons(find)] });
  const view = new EditorView({ state, parent: document.body });
  if (named) view.dispatch({ effects: setAuthors.of({ a1: "Otis" }) });
  view.dispatch({ effects: showThreadAt(view.state, text.indexOf("\n", text.indexOf("<!-- reply")) + 1) });
  views.push(view);
  await vi.waitFor(() => expect(find).toHaveBeenCalled());
  await new Promise((r) => setTimeout(r, 200));
  return view;
}

describe("Send in a thread's view", () => {
  it("is above the way back to the day, the day's last thread too", async () => {
    // As on a phone: the request is the day's last text, with no line after it.
    const last = "<!-- entry 09:00 -->\nThinking.\n<!-- reply 09:02 -->\n// a name for a cat?";
    const find = vi.fn<FindUnsent>(async () => [{ entry: 0, created: "09:00", post: 1, asked: true }]);
    const view = await open(find, true, last);
    view.dispatch({ effects: showThreadAt(view.state, last.indexOf("a name")) });
    await new Promise((r) => setTimeout(r, 50));
    const send = view.dom.querySelector(".cm-send-row")!;
    const back = view.dom.querySelector(".cm-thread-bar")!;
    expect(send && back).toBeTruthy();
    expect(send.compareDocumentPosition(back) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });
});

describe("Send in another thread's view", () => {
  it("isn't drawn there, only in its own thread's view (the developer's screenshot, 2026-11-21: it stood over another thread)", async () => {
    const text = `<!-- entry 09:00 -->\nThinking.\n<!-- reply 09:02 -->\nmaybe short\n\n<!-- entry 09:30 -->\nLunch.\n<!-- reply 09:31 -->\n// where?\n`;
    const find = vi.fn<FindUnsent>(async () => [
      { entry: 0, created: "09:00", post: 1, asked: false },
      { entry: 1, created: "09:30", post: 1, asked: true },
    ]);
    const view = await open(find, true, text);
    const rows = () => [...view.dom.querySelectorAll(".cm-send-row")].map((r) => r.textContent);
    expect(rows()).toEqual(["Ask Otis"]);
    view.dispatch({ effects: showThreadAt(view.state, text.indexOf("where?")) });
    expect(rows()).toEqual(["Ask Otis"]);
    view.dispatch({ effects: showThreadAt(view.state, text.indexOf("maybe")) });
    expect(rows()).toEqual(["Ask Otis"]);
  });
});

describe("Send at a thread's end", () => {
  it("is the thread's one choice there: no Reply… while a post waits for Ask, and Reply… once it doesn't (2026-11-21)", async () => {
    const today = journalDate(new Date(), 0);
    const text = `<!-- entry 09:00 -->\nA link.\n<!-- reply 09:01 by a1 -->\nIt says this.\n<!-- reply 09:02 -->\nwhy??\n`;
    let waiting = true;
    const find = vi.fn<FindUnsent>(async () => (waiting ? [{ entry: 0, created: "09:00", post: 2, asked: false }] : []));
    const state = EditorState.create({ doc: text, extensions: [entries, dayLog({ date: today, today: true, dayStart: () => 0 }), sendButtons(find)] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    view.dispatch({ effects: setAuthors.of({ a1: "Otis" }) });
    await vi.waitFor(() => expect(find).toHaveBeenCalled());
    view.dispatch({ effects: showThreadAt(view.state, text.indexOf("why")) });
    await vi.waitFor(() => expect(view.dom.querySelector(".cm-send-row")).not.toBeNull());
    expect(view.dom.querySelector(".cm-thread-write")).toBeNull();
    // Sent or a note: nothing waits, and Reply… is the way on.
    waiting = false;
    view.dispatch({ changes: { from: text.indexOf("why??") + 5, insert: "!" } });
    await vi.waitFor(() => expect(view.dom.querySelector(".cm-send-row")).toBeNull());
    expect(view.dom.querySelector(".cm-thread-write")).not.toBeNull();
  });

  it("isn't in the day view: Ask is the thread's, and a click there shows Reply… as on any thread (2026-11-21)", async () => {
    const today = journalDate(new Date(), 0);
    const text = `<!-- entry 09:00 -->\nA link.\n<!-- reply 09:01 by a1 -->\nIt says this.\n<!-- reply 09:02 -->\nwhy??\n`;
    const find = vi.fn<FindUnsent>(async () => [{ entry: 0, created: "09:00", post: 2, asked: false }]);
    const state = EditorState.create({ doc: text, extensions: [entries, dayLog({ date: today, today: true, dayStart: () => 0 }), sendButtons(find)] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    view.dispatch({ effects: setAuthors.of({ a1: "Otis" }) });
    await vi.waitFor(() => expect(find).toHaveBeenCalled());
    await new Promise((r) => setTimeout(r, 200));
    expect(view.dom.querySelector(".cm-send-row")).toBeNull();
    view.dispatch({ selection: { anchor: text.indexOf("A link") + 1 }, userEvent: "select.pointer" });
    hoverEntry(view, 0);
    expect(threadOpen(view.state)).toBe(false);
    expect(view.dom.querySelector(".cm-thread-reply")).not.toBeNull();
    // Its thread's view has it.
    view.dispatch({ effects: showThreadAt(view.state, text.indexOf("why")) });
    expect(view.dom.querySelector(".cm-send-row")).not.toBeNull();
  });
});

describe("Send under a post made a request by its sparkle (2026-12-13)", () => {
  it("says which change sends, by the button or Alt+Enter, so the app saves and syncs it at once (2026-12-19)", async () => {
    const text = "<!-- entry 07:25 -->\nA screenshot.\n<!-- reply 07:26 ask -->\nwhat model\n";
    const find = vi.fn<FindUnsent>(async () => [{ entry: 0, created: "07:25", post: 1, asked: true }]);
    // As Editor.tsx tells the app of each edit: whether it sent a post.
    const edits: boolean[] = [];
    // And the answer's row, at once, of the post asked with (2026-12-26).
    const rows: Asked[] = [];
    const told = EditorView.updateListener.of((update) => {
      if (update.docChanged) edits.push(update.transactions.some((tr) => tr.annotation(sending) === true));
      for (const e of update.transactions.flatMap((tr) => tr.effects)) if (e.is(asked)) rows.push(e.value);
    });
    const state = EditorState.create({ doc: text, extensions: [entries, sendButtons(find), told] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    view.dispatch({ effects: setAuthors.of({ a1: "Otis" }) });
    await vi.waitFor(() => expect(view.dom.querySelector(".cm-send")).not.toBeNull());
    view.dom.querySelector<HTMLButtonElement>(".cm-send")!.click();
    expect(view.state.doc.toString()).toContain("<!-- reply 07:26 ask sent -->");
    expect(edits).toEqual([true]);
    expect(rows).toEqual([{ entry: 0, created: "07:25", post: 1 }]);
    // Alt+Enter in a post that waits sends it the same way.
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } });
    await new Promise((r) => setTimeout(r, 250));
    view.dispatch({ selection: { anchor: text.indexOf("what model") } });
    view.focus();
    expect(runScopeHandlers(view, new KeyboardEvent("keydown", { key: "Enter", altKey: true }), "editor")).toBe(true);
    expect(view.state.doc.toString()).toContain("<!-- reply 07:26 ask sent -->");
    // Typing in between waited for the autosave, as any edit.
    expect(edits).toEqual([true, false, true]);
  });

  it("shows in the day view under a reply too, sends by its button or Alt+Enter, and its pressed sparkle takes the press back", async () => {
    const text = "<!-- entry 07:25 -->\nA screenshot.\n<!-- reply 07:26 ask -->\nwhat model\n";
    const find = vi.fn<FindUnsent>(async () => [{ entry: 0, created: "07:25", post: 1, asked: true }]);
    const state = EditorState.create({ doc: text, extensions: [entries, sendButtons(find)] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    view.dispatch({ effects: setAuthors.of({ a1: "Otis" }) });
    await vi.waitFor(() => expect(view.dom.querySelector(".cm-send")).not.toBeNull());
    expect(threadOpen(view.state)).toBe(false);
    expect(view.dom.querySelector(".cm-send")!.textContent).toBe("Ask Otis");
    // The pressed sparkle, left of Ask: `ask` out of the marker again, the day as it was before the press.
    expect([...view.dom.querySelector(".cm-send-row")!.children].map((c) => c.className)).toEqual(["cm-ask cm-reply-ask cm-ask-pressed", "cm-send"]);
    view.dom.querySelector<HTMLButtonElement>(".cm-send-row .cm-ask-pressed")!.click();
    expect(view.state.doc.toString()).toBe(text.replace(" ask -->", " -->"));
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } });
    await new Promise((r) => setTimeout(r, 250));
    // Alt+Enter in the post sends it, as the button would.
    view.dispatch({ selection: { anchor: text.indexOf("what model") } });
    view.focus();
    expect(runScopeHandlers(view, new KeyboardEvent("keydown", { key: "Enter", altKey: true }), "editor")).toBe(true);
    expect(view.state.doc.toString()).toContain("<!-- reply 07:26 ask sent -->");
  });

  it("stays under its own post when the cursor is on the line of the next, new entry (the developer's screenshot)", async () => {
    const text = "<!-- entry 08:05 ask -->\ndfdfddd\n\n";
    const find = vi.fn<FindUnsent>(async () => [{ entry: 0, created: "08:05", post: 0, asked: true }]);
    const under = async (fresh: number | null) => {
      const state = EditorState.create({ doc: text, selection: { anchor: text.length }, extensions: [entries, sendButtons(find), newEntryAt.of(fresh)] });
      const view = new EditorView({ state, parent: document.body });
      views.push(view);
      view.dispatch({ effects: setAuthors.of({ a1: "Otis" }) });
      await vi.waitFor(() => expect(view.dom.querySelector(".cm-send-row")).not.toBeNull());
      return view.dom.querySelector(".cm-send-row")!.previousElementSibling!.textContent;
    };
    // The blank line is the post's while I write it: the row follows the cursor under it.
    expect(await under(null)).toBe("");
    // With the new entry's header up on that line, the row is right under the post's words.
    expect(await under(text.length)).toBe("dfdfddd");
  });

  it("is not there under a reply with a trigger in the day view, as before", async () => {
    const text = "<!-- entry 07:25 -->\nA screenshot.\n<!-- reply 07:26 -->\n// what model\n";
    const find = vi.fn<FindUnsent>(async () => [{ entry: 0, created: "07:25", post: 1, asked: true }]);
    const state = EditorState.create({ doc: text, extensions: [entries, sendButtons(find)] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    view.dispatch({ effects: setAuthors.of({ a1: "Otis" }) });
    await vi.waitFor(() => expect(unsentShown(view.state)).toHaveLength(1));
    expect(view.dom.querySelector(".cm-send")).toBeNull();
  });
});

describe("Send by key", () => {
  it("is reached by Tab from the post it sends, and sends with a click there, back in the text", async () => {
    const find = vi.fn<FindUnsent>(async () => [{ entry: 0, created: "09:00", post: 1, asked: true }]);
    const view = await open(find);
    const tab = () => runScopeHandlers(view, new KeyboardEvent("keydown", { key: "Tab" }), "editor");
    // Elsewhere, Tab is Tab's.
    view.dispatch({ selection: { anchor: doc.indexOf("Thinking") } });
    expect(focusSend(view)).toBe(false);
    view.dispatch({ selection: { anchor: doc.indexOf("maybe short") + 3 } });
    view.focus();
    expect(tab()).toBe(true);
    const button = view.dom.querySelector<HTMLButtonElement>(".cm-send")!;
    expect(document.activeElement).toBe(button);
    // Escape comes back without sending.
    button.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(document.activeElement).toBe(view.contentDOM);
    expect(view.state.doc.toString()).toBe(doc);
    tab();
    find.mockImplementation(async () => []);
    button.click();
    expect(view.state.doc.toString()).toBe(doc.replace("<!-- reply 09:02 -->", "<!-- reply 09:02 sent -->"));
    expect(document.activeElement).toBe(view.contentDOM);
  });
});

describe("Send", () => {
  it("shows at the end of the post the request ends in, and marks that post sent", async () => {
    const find = vi.fn<FindUnsent>(async () => [{ entry: 0, created: "09:00", post: 1, asked: true }]);
    const view = await open(find);
    expect(find).toHaveBeenLastCalledWith(doc, "a1", "Otis");
    expect(unsentShown(view.state)).toEqual([{ entry: 0, created: "09:00", post: 1, asked: true }]);
    const button = view.dom.querySelector<HTMLButtonElement>(".cm-send");
    expect(button?.textContent).toBe("Ask Otis");
    // Asked outright, it can still be just a note (2026-11-21: a line naming the agent isn't always for it).
    expect(view.dom.querySelector(".cm-send-row .cm-ask-pressed")?.getAttribute("aria-label")).toBe("Not for Otis");
    expect(button?.title).toBe("Send to Otis");
    // Under the post's last line of text, not after the blank line after it.
    const above = button!.closest(".cm-send-row")?.previousElementSibling;
    expect(above?.textContent).toContain("maybe short");

    find.mockImplementation(async () => []);
    button!.click();
    expect(view.state.doc.toString()).toBe(doc.replace("<!-- reply 09:02 -->", "<!-- reply 09:02 sent -->"));
    expect(view.dom.querySelector(".cm-send")).toBeNull();
  });

  it("follows the cursor onto a blank line under the post, so it stays under what I write (2026-11-11)", async () => {
    const find = vi.fn<FindUnsent>(async () => [{ entry: 0, created: "09:00", post: 1, asked: true }]);
    const view = await open(find);
    const blank = doc.indexOf("maybe short\n") + "maybe short\n".length;
    view.dispatch({ selection: { anchor: blank } });
    const row = () => view.dom.querySelector(".cm-send-row")!;
    expect(row().previousElementSibling?.textContent).toBe("");
    expect(row().previousElementSibling?.previousElementSibling?.textContent).toContain("maybe short");
    // Off the blank line: back under the text.
    view.dispatch({ selection: { anchor: doc.indexOf("Thinking") } });
    expect(row().previousElementSibling?.textContent).toContain("maybe short");
  });

  it("keeps what the marker had, and doesn't show `sent` in the header", async () => {
    const edited = doc.replace("<!-- entry 09:00 -->\nThinking.\n<!-- reply 09:02 -->", "<!-- entry 09:00 edited 09:05 via phone -->\n// q");
    const find = vi.fn<FindUnsent>(async () => [{ entry: 0, created: "09:00", post: 0, asked: true }]);
    const state = EditorState.create({ doc: edited, extensions: [entries, sendButtons(find)] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    view.dispatch({ effects: setAuthors.of({ a1: "Otis" }) });
    await vi.waitFor(() => expect(view.dom.querySelector(".cm-send")).not.toBeNull());
    view.dom.querySelector<HTMLButtonElement>(".cm-send")!.click();
    expect(view.state.doc.toString().startsWith("<!-- entry 09:00 edited 09:05 via phone sent -->\n// q")).toBe(true);
    const header = view.dom.querySelector(".cm-entry-header");
    expect(header?.textContent).toContain("via phone");
    expect(header?.textContent).not.toContain("sent");
    // Nor `done`, which the pod writes in its place.
    view.dispatch({ changes: { from: 0, to: view.state.doc.line(1).to, insert: "<!-- entry 09:00 edited 09:05 via phone done -->" } });
    expect(view.dom.querySelector(".cm-entry-header")?.textContent).not.toContain("done");
  });

  it("sets a request aside with its pressed sparkle, the day left as it is, through what I write in it after, until the sparkle is pressed again", async () => {
    localStorage.clear();
    const find = vi.fn<FindUnsent>(async () => [{ entry: 0, created: "09:00", post: 1, asked: false }]);
    // Today, which takes a reply: "Reply…" is at the thread's foot when no Ask row is.
    const today = () => {
      const state = EditorState.create({ doc, extensions: [entries, dayLog({ date: journalDate(new Date(), 0), today: true, dayStart: () => 0 }), sendButtons(find)] });
      const made = new EditorView({ state, parent: document.body });
      views.push(made);
      made.dispatch({ effects: setAuthors.of({ a1: "Otis" }) });
      made.dispatch({ effects: showThreadAt(made.state, doc.indexOf("maybe short")) });
      return made;
    };
    const view = today();
    await vi.waitFor(() => expect(view.dom.querySelector(".cm-send-row")).not.toBeNull());
    view.dom.querySelector<HTMLButtonElement>(".cm-send-row .cm-ask-pressed")!.click();
    // Nothing written: the row goes, and Reply… is the thread's end again, its sparkle not pressed.
    expect(view.state.doc.toString()).toBe(doc);
    expect(view.dom.querySelector(".cm-send-row")).toBeNull();
    const off = view.dom.querySelector<HTMLButtonElement>(".cm-reply-end .cm-ask")!;
    expect(off.className).toBe("cm-ask cm-reply-ask");
    // Pressed, the request is on again, the day still as it is; and off once more for what follows.
    off.click();
    expect(view.state.doc.toString()).toBe(doc);
    expect(view.dom.querySelector(".cm-send")?.textContent).toBe("Ask Otis");
    expect(view.dom.querySelector(".cm-reply-end")).toBeNull();
    view.dom.querySelector<HTMLButtonElement>(".cm-send-row .cm-ask-pressed")!.click();
    expect(view.dom.querySelector(".cm-send-row")).toBeNull();
    // Set aside on this device: another editor on the same day doesn't bring it back.
    const later = today();
    await new Promise((r) => setTimeout(r, 250));
    expect(later.dom.querySelector(".cm-send-row")).toBeNull();
    // Another day with a thread at the same time isn't that post: asked about there.
    const other = await open(find);
    expect(other.dom.querySelector(".cm-send-row")).not.toBeNull();
    // Its words changed: still off (until 2026-12-25 any letter typed in it brought Ask back).
    later.dispatch({ changes: { from: doc.indexOf("maybe short"), insert: "well, " } });
    await new Promise((r) => setTimeout(r, 250));
    expect(later.dom.querySelector(".cm-send-row")).toBeNull();
  });

  it("isn't sent by the second tap of a double tap on the sparkle, which stood where Ask is now", async () => {
    const text = "<!-- entry 07:25 -->\nA screenshot.\n<!-- reply 07:26 ask -->\nwhat model\n";
    const find = vi.fn<FindUnsent>(async () => [{ entry: 0, created: "07:25", post: 1, asked: true }]);
    const view = new EditorView({ state: EditorState.create({ doc: text, extensions: [entries, sendButtons(find)] }), parent: document.body });
    views.push(view);
    view.dispatch({ effects: setAuthors.of({ a1: "Otis" }) });
    await vi.waitFor(() => expect(view.dom.querySelector(".cm-send")).not.toBeNull());
    // A sparkle pressed just now (off, then the row is back by undo): Ask leaves the tap alone.
    setSparkleRest(60_000);
    view.dom.querySelector<HTMLButtonElement>(".cm-send-row .cm-ask-pressed")!.click();
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } });
    await vi.waitFor(() => expect(view.dom.querySelector(".cm-send")).not.toBeNull());
    view.dom.querySelector<HTMLButtonElement>(".cm-send")!.click();
    expect(view.state.doc.toString()).toBe(text);
    // Later it sends.
    setSparkleRest(0);
    view.dom.querySelector<HTMLButtonElement>(".cm-send")!.click();
    expect(view.state.doc.toString()).toContain("ask sent -->");
  });

  it("isn't asked for without an agent", async () => {
    const find = vi.fn<FindUnsent>(async () => [{ entry: 0, created: "09:00", post: 1, asked: true }]);
    const state = EditorState.create({ doc, extensions: [entries, sendButtons(find)] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    await new Promise((r) => setTimeout(r, 200));
    expect(find).not.toHaveBeenCalled();
    expect(view.dom.querySelector(".cm-send")).toBeNull();
  });
});

describe("Send offline", () => {
  it("still sends, saying it goes once the pod is back, and is plain Ask again when it is (2026-11-10)", async () => {
    const find = vi.fn<FindUnsent>(async () => [{ entry: 0, created: "09:00", post: 1, asked: true }]);
    const view = await open(find);
    const button = () => view.dom.querySelector<HTMLButtonElement>(".cm-send")!;
    expect(button().textContent).toBe("Ask Otis");
    setOnline(false);
    expect(button().textContent).toBe("Ask Otis once back online");
    expect(button().classList.contains("cm-send-offline")).toBe(true);
    setOnline(true);
    expect(button().textContent).toBe("Ask Otis");
    setOnline(false);
    find.mockImplementation(async () => []);
    button().click();
    expect(view.state.doc.toString()).toContain("<!-- reply 09:02 sent -->");
    setOnline(true);
  });

  it("says the service is full when that is why the pod is out of reach, and offline when it isn't (SLOT-3)", async () => {
    const view = await open(vi.fn<FindUnsent>(async () => [{ entry: 0, created: "09:00", post: 1, asked: true }]));
    const button = () => view.dom.querySelector<HTMLButtonElement>(".cm-send")!;
    setOnline(false, true);
    expect(button().textContent).toBe("Ask Otis once the service has room");
    expect(button().title).toBe("The service is full: Otis answers once your pod starts");
    // The next try can't reach the service at all.
    setOnline(false);
    expect(button().textContent).toBe("Ask Otis once back online");
    setOnline(true);
    expect(button().textContent).toBe("Ask Otis");
  });
});

describe("A request with no pod", () => {
  it("is shown the way to one, quietly, where it is asked outright, and not once the row is set aside", async () => {
    let opened = 0;
    setWayToPod(() => void opened++);
    const find = vi.fn<FindUnsent>(async () => [{ entry: 0, created: "09:00", post: 1, asked: true }]);
    // No agent is known: the journal has no pod to name one.
    const view = await open(find, false);
    // Found as the first agent's with no name: only a `//` line asks.
    expect(find.mock.calls[0].slice(1)).toEqual(["a1", ""]);
    const row = view.dom.querySelector(".cm-send-row")!;
    expect(row.textContent).toBe("Just a logThe AI assistant needs a pod…");
    const button = row.querySelector<HTMLButtonElement>(".cm-send")!;
    expect(button.className).toContain("cm-send-offline");
    button.click();
    expect(opened).toBe(1);
    // Where an agent program is found on this computer, the way is to it, in its own words.
    setWayToPod(() => void opened++, "Pick an AI assistant…");
    const here = await open(find, false);
    expect(here.dom.querySelector(".cm-send-row")!.textContent).toBe("Just a logPick an AI assistant…");
    setWayToPod(() => void opened++);
    // Nothing is marked sent: there is no one to answer.
    expect(view.state.doc.toString()).toBe(doc);
    row.querySelector<HTMLButtonElement>(".cm-send-note")!.click();
    expect(view.dom.querySelector(".cm-send-row")).toBeNull();
  });

  it("says nothing under a post that only might be for the assistant, nor in a journal whose pod isn't known yet", async () => {
    setWayToPod(() => {});
    const find = vi.fn<FindUnsent>(async () => [{ entry: 0, created: "09:00", post: 1, asked: false }]);
    const view = await open(find, false);
    expect(view.dom.querySelector(".cm-send-row")).toBeNull();
    setWayToPod(null);
    const asked = vi.fn<FindUnsent>(async () => [{ entry: 0, created: "09:00", post: 1, asked: true }]);
    const state = EditorState.create({ doc, extensions: [entries, sendButtons(asked)] });
    const other = new EditorView({ state, parent: document.body });
    views.push(other);
    await new Promise((r) => setTimeout(r, 250));
    expect(asked).not.toHaveBeenCalled();
    expect(other.dom.querySelector(".cm-send-row")).toBeNull();
  });
});
