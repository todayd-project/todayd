// @vitest-environment jsdom
//
// Copy link (copylink.ts, postmenu.ts): what is copied for a post, a note
// and a section, links pasted into a note rewritten from `notes/`, the
// right-click menu's words, and a phone's long press on a post's header.

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

let phone = false;
let ios = false;
vi.mock("./device", () => ({
  get isPhone() {
    return phone;
  },
  get isIOS() {
    return ios;
  },
}));
/** The lines Rust is asked to link, and what it answers. */
const asked: [string, number][] = [];
vi.mock("./api", () => ({
  api: {
    postLink: (date: string, _text: string, line: number) => {
      asked.push([date, line]);
      return Promise.resolve({ target: `${date}.md#09:00`, words: "Call the dentist" });
    },
  },
  isApiError: () => false,
}));

const { copyLabel, copyLinkAt, fromRootLinks, headingAt, linkAt, linkHome, slug, noteLink, pasteFromRoot } = await import("./copylink");
const { entries, dayLog, journalDate } = await import("./entries");
const { imageDir } = await import("./images");
const { postMenu } = await import("./postmenu");
const { journalFileOf } = await import("./memory");

const views: EditorView[] = [];
afterEach(() => {
  views.splice(0).forEach((v) => v.destroy());
  phone = ios = false;
  asked.length = 0;
});

const DAY = "<!-- entry 09:00 -->\nCall the dentist\n<!-- reply 09:10 -->\nDone.\n";

/** A past day, nothing stamped as it opens; `readOnly` as a frozen one is. */
function openDay(doc = DAY, readOnly = false): EditorView {
  const date = "2026-11-02";
  const state = EditorState.create({
    doc,
    extensions: [entries, dayLog({ date, today: date === journalDate(new Date(), 0), dayStart: () => 0 }), linkHome.of({ day: date }), postMenu(() => {}), EditorState.readOnly.of(readOnly)],
  });
  const view = new EditorView({ state, parent: document.body });
  views.push(view);
  return view;
}

function openNote(doc: string): EditorView {
  const state = EditorState.create({ doc, extensions: [imageDir.of("notes/"), linkHome.of({ note: "Kotor trip", title: "Kotor" }), pasteFromRoot] });
  const view = new EditorView({ state, parent: document.body });
  views.push(view);
  return view;
}

let clipboard: string[] = [];
beforeEach(() => {
  clipboard = [];
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: (t: string) => (clipboard.push(t), Promise.resolve()) } });
});

describe("a link copied", () => {
  it("of a post, by Rust's words and anchor, from the line of its marker", async () => {
    const view = openDay();
    expect(await linkAt(view.state, DAY.indexOf("Done."))).toBe("[Call the dentist](2026-11-02.md#09:00)");
    // The reply's marker is line 3.
    expect(asked).toEqual([["2026-11-02", 3]]);
  });

  it("of a note, or its section under the cursor, from the journal's root", async () => {
    const doc = "Intro\n\n## Where to stay\n\nA resort.\n";
    const view = openNote(doc);
    expect(await linkAt(view.state, 0)).toBe("[Kotor](notes/Kotor%20trip.md)");
    expect(await linkAt(view.state, doc.indexOf("A resort"))).toBe("[Kotor › Where to stay](notes/Kotor%20trip.md#where-to-stay)");
    expect(noteLink("Kotor trip", "Kotor [2026]")).toBe("[Kotor 2026](notes/Kotor%20trip.md)");
  });

  it("is named in the right-click menu by what it links", () => {
    const day = openDay();
    day.dispatch({ selection: { anchor: DAY.indexOf("Done.") } });
    expect(copyLabel(day.state)).toBe("Copy link to this post");
    const note = openNote("Intro\n## Stay\nx\n");
    expect(copyLabel(note.state)).toBe("Copy link to this note");
    note.dispatch({ selection: { anchor: note.state.doc.length } });
    expect(copyLabel(note.state)).toBe("Copy link to this section");
    expect(copyLabel(EditorState.create({ doc: "x" }))).toBeNull();
  });

  it("goes to the clipboard, and the post's time says so for a moment", async () => {
    vi.useFakeTimers();
    try {
      const view = openDay();
      await copyLinkAt(view, 0, () => {});
      expect(clipboard).toEqual(["[Call the dentist](2026-11-02.md#09:00)"]);
      const time = view.contentDOM.querySelector(".cm-entry-time")!;
      expect(time.textContent).toBe("Link copied");
      vi.advanceTimersByTime(1600);
      expect(time.textContent).toBe("09:00");
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("a heading's anchor", () => {
  it("is GitHub's: lowercased, words joined by -, marks left out, any script kept", () => {
    expect(slug("Where to stay?")).toBe("where-to-stay");
    expect(slug("  Day 2: Budva & Risan ")).toBe("day-2-budva--risan");
    expect(slug("코토르 식당")).toBe("코토르-식당");
  });

  it("is the nearest heading above", () => {
    const state = EditorState.create({ doc: "a\n# One\nb\n### Two ###\nc\n" });
    expect(headingAt(state, 0)).toBeNull();
    expect(headingAt(state, 4)).toBe("One");
    expect(headingAt(state, state.doc.length)).toBe("Two");
  });

  it("opens the note at its section", () => {
    expect(journalFileOf("notes/Kotor%20trip.md#where-to-stay")).toEqual({ kind: "note", name: "Kotor trip", anchor: "where-to-stay" });
    expect(journalFileOf("Kotor%20trip.md#stay", true)).toEqual({ kind: "note", name: "Kotor trip", anchor: "stay" });
    expect(journalFileOf("notes/Kotor.md")).toEqual({ kind: "note", name: "Kotor" });
    // A thread under a note (docs/epics/note-threads.md), and the note's History before a change.
    expect(journalFileOf("notes/Kotor%20trip/threads.md#2026-11-30T12:31")).toEqual({ kind: "note", name: "Kotor trip", thread: "2026-11-30 12:31" });
    expect(journalFileOf("notes/Kotor/threads.md")).toEqual({ kind: "note", name: "Kotor" });
    expect(journalFileOf("todayd:history/Kotor%20trip/412")).toEqual({ kind: "history", name: "Kotor trip", rev: 412 });
    expect(journalFileOf("todayd:history/Kotor/latest")).toBeNull();
  });
});

describe("a link pasted into a note", () => {
  it("is written from notes/: a day up and over, a note beside it", () => {
    const pasted = "See [the dentist](2026-11-02.md#09:00-2), [Kotor](notes/Kotor.md#stay) and ![x](attachments/2026-11-02/a.png).";
    expect(fromRootLinks(pasted, "notes/")).toBe("See [the dentist](../2026-11-02.md#09:00-2), [Kotor](Kotor.md#stay) and ![x](../attachments/2026-11-02/a.png).");
  });

  it("leaves the web, links written from notes/ already, and a day's own paste alone", () => {
    const text = "[w](https://x.com/2026-11-02.md) [d](../2026-11-02.md) [t](Kotor.md)";
    expect(fromRootLinks(text, "notes/")).toBe(text);
    expect(fromRootLinks("[d](2026-11-02.md)", "")).toBe("[d](2026-11-02.md)");
  });

  it("is rewritten by the editor's paste", () => {
    const view = openNote("");
    const data = { getData: (type: string) => (type === "text/plain" ? "[d](2026-11-02.md#09:00)" : ""), types: ["text/plain"] };
    const event = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: data });
    view.contentDOM.dispatchEvent(event);
    expect(view.state.doc.toString()).toBe("[d](../2026-11-02.md#09:00)");
  });
});

describe("a post's menu on a phone", () => {
  const press = (view: EditorView, n = 0) => {
    const header = view.contentDOM.querySelectorAll(".cm-entry-header")[n];
    const event = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 });
    header.dispatchEvent(event);
    return event;
  };
  const items = () => [...document.querySelectorAll('[role="menuitem"]')].map((b) => b.textContent);

  it("opens on a long press on a header: Copy link, and on a thread of a day that can change, Fold", async () => {
    phone = true;
    press(openDay());
    expect(items()).toEqual(["Copy link", "Fold the thread"]);
    // A reply: no thread of its own to fold.
    press(openDay(), 1);
    expect(items()).toEqual(["Copy link"]);
    // A day that can't change: Copy link only.
    const view = openDay(DAY, true);
    expect(press(view).defaultPrevented).toBe(true);
    expect(items()).toEqual(["Copy link"]);
    document.querySelector<HTMLButtonElement>('[role="menuitem"]')!.click();
    expect(document.querySelector('[role="menu"]')).toBeNull();
    await vi.waitFor(() => expect(clipboard).toEqual(["[Call the dentist](2026-11-02.md#09:00)"]));
  });

  it("stays open when the page scrolls, and closes on a touch elsewhere", () => {
    phone = true;
    const view = openDay();
    press(view);
    // The keyboard coming up scrolls the cursor's line into view: it closed the menu as it opened.
    view.scrollDOM.dispatchEvent(new Event("scroll"));
    window.dispatchEvent(new Event("scroll"));
    expect(document.querySelector('[role="menu"]')).not.toBeNull();
    return new Promise<void>((done) =>
      setTimeout(() => {
        document.body.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
        expect(document.querySelector('[role="menu"]')).toBeNull();
        done();
      }, 5),
    );
  });

  it("gives the focus back when the note hadn't it, so no keyboard comes up under the menu", () => {
    phone = true;
    const view = openDay();
    const header = view.contentDOM.querySelector(".cm-entry-header")!;
    header.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
    // Android focuses the note during the press.
    view.focus();
    header.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    expect(view.hasFocus).toBe(false);
    document.body.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
  });

  it("opens on a touch held still on an iPhone, which sends no contextmenu", () => {
    phone = ios = true;
    vi.useFakeTimers();
    try {
      const view = openDay();
      const header = view.contentDOM.querySelector(".cm-entry-header")!;
      const touch = (type: string, clientX = 50) => header.dispatchEvent(Object.assign(new MouseEvent(type, { bubbles: true, cancelable: true, clientX, clientY: 20 }), { pointerType: "touch" }));
      const menu = () => document.querySelector('[role="menu"]');
      // A tap, and a finger that moves on (a scroll), open nothing.
      touch("pointerdown");
      touch("pointerup");
      vi.advanceTimersByTime(1000);
      expect(menu()).toBeNull();
      touch("pointerdown");
      touch("pointermove", 80);
      vi.advanceTimersByTime(1000);
      expect(menu()).toBeNull();
      touch("pointerdown");
      touch("pointermove", 53);
      vi.advanceTimersByTime(600);
      expect(menu()).not.toBeNull();
      // The finger's lift is no tap on the header, and leaves the menu open.
      touch("pointerup");
      expect(header.dispatchEvent(new Event("touchend", { bubbles: true, cancelable: true }))).toBe(false);
      expect(header.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }))).toBe(false);
      expect(menu()).not.toBeNull();
      document.body.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
      expect(menu()).toBeNull();
      // The focus iOS gives the note after such a touch goes again, so no keyboard comes up; a later one stays.
      touch("pointerdown");
      vi.advanceTimersByTime(600);
      touch("pointerup");
      view.contentDOM.focus();
      expect(document.activeElement).not.toBe(view.contentDOM);
      vi.advanceTimersByTime(1000);
      view.contentDOM.focus();
      expect(document.activeElement).toBe(view.contentDOM);
    } finally {
      vi.useRealTimers();
    }
  });

  it("is the browser's own on the desktop, and off a header", () => {
    const view = openDay();
    expect(press(view).defaultPrevented).toBe(false);
    phone = true;
    const text = view.contentDOM.querySelector(".cm-line:not(:has(.cm-entry-header))") ?? view.contentDOM;
    const event = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
    text.dispatchEvent(event);
    expect(document.querySelector('[role="menu"]')).toBeNull();
  });
});

describe("a link to a reply, opened", () => {
  it("opens its thread", async () => {
    const { showThreadAt, threadOpen } = await import("./entries");
    const view = openDay();
    const reply = view.state.doc.line(3).from;
    view.dispatch({ effects: showThreadAt(view.state, reply) });
    expect(threadOpen(view.state)).toBe(true);
  });
});
