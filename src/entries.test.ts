// @vitest-environment jsdom
//
// Edit stamps on entries (docs/areas/day-log.md): an edit that is taken
// back by hand leaves the stamp the entry had before. And the dots of the
// notes an entry is in (topics epic, TOP-2).

import { history, undo } from "@codemirror/commands";
import { EditorState, Transaction } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import { dayLog, entries, entryHere, researchOf, holdStarted, startEntryForInsert, entryNotesFacet, journalDate, mergeEntries, openNoteFacet, setNoteDots, stampAt, startEntry, noteDotMenuFacet, type EntryRouting } from "./entries";

const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((v) => v.destroy()));

/** A past day by default, so no new entries start on their own. */
function open(doc: string, today = false, openNote?: (name: string) => void): EditorView {
  const date = today ? journalDate(new Date(), 0) : "2026-01-01";
  const state = EditorState.create({
    doc,
    extensions: [history(), entries, dayLog({ date, today, dayStart: () => 0 }), openNote ? openNoteFacet.of(openNote) : []],
  });
  const view = new EditorView({ state, parent: document.body });
  views.push(view);
  return view;
}

const insert = (view: EditorView, pos: number, text: string) =>
  view.dispatch({ changes: { from: pos, insert: text }, userEvent: "input.type" });
const remove = (view: EditorView, from: number, to: number) =>
  view.dispatch({ changes: { from, to }, userEvent: "delete.backward" });
const text = (view: EditorView) => view.state.doc.toString();

describe("edit stamps", () => {
  const doc = "<!-- entry 07:00 -->\nhello\n<!-- entry 08:00 edited 08:30 -->\nworld\n";

  it("are taken back when the text is typed and deleted again", () => {
    const view = open(doc);
    const end = doc.indexOf("hello") + "hello".length;
    insert(view, end, " there");
    expect(text(view)).toMatch(/^<!-- entry 07:00 edited 20\d\d-\d\d-\d\d \d\d:\d\d -->\nhello there\n/);
    const at = text(view).indexOf(" there");
    remove(view, at + 3, at + 6);
    remove(view, at, at + 3);
    expect(text(view)).toBe(doc);
  });

  it("go back to the earlier stamp, and stay for a real change", () => {
    const view = open(doc);
    const end = doc.indexOf("world") + "world".length;
    insert(view, end, "!");
    expect(text(view)).not.toContain("edited 08:30");
    remove(view, text(view).indexOf("world!") + 5, text(view).indexOf("world!") + 6);
    expect(text(view)).toBe(doc);

    // A real change stays stamped.
    insert(view, text(view).indexOf("world") + 5, "!");
    insert(view, text(view).indexOf("world!") + 6, "?");
    remove(view, text(view).indexOf("?"), text(view).indexOf("?") + 1);
    expect(text(view)).toMatch(/edited 20\d\d-\d\d-\d\d \d\d:\d\d -->\nworld!\n$/);
  });
});

describe("blank lines", () => {
  const moveTo = (view: EditorView, pos: number) => view.dispatch({ selection: { anchor: pos }, userEvent: "select" });

  it("typed at the end of an entry stay when the cursor leaves it", () => {
    const doc = "<!-- entry 07:00 -->\nhello\n<!-- entry 08:00 -->\nworld\n";
    const view = open(doc);
    const end = doc.indexOf("hello") + "hello".length;
    view.dispatch({ changes: { from: end, insert: "\n\n" }, selection: { anchor: end + 2 }, userEvent: "input" });
    moveTo(view, text(view).length);
    expect(text(view)).toMatch(/ -->\nhello\n\n\n<!-- entry 08:00 -->\nworld\n$/);
  });

  it("above an empty last entry stay when that entry is deleted on leaving it", () => {
    const doc = "<!-- entry 07:00 -->\nhello\n\n<!-- entry 08:00 -->\n";
    const view = open(doc);
    moveTo(view, doc.length);
    moveTo(view, doc.indexOf("hello"));
    expect(text(view)).toBe("<!-- entry 07:00 -->\nhello\n\n");
  });

  it("don't keep an empty entry in the middle", () => {
    const doc = "<!-- entry 07:00 -->\nhello\n<!-- entry 08:00 -->\n\n<!-- entry 09:00 -->\nworld\n";
    const view = open(doc);
    moveTo(view, doc.indexOf("<!-- entry 09:00") - 1);
    moveTo(view, doc.indexOf("hello"));
    expect(text(view)).toBe("<!-- entry 07:00 -->\nhello\n<!-- entry 09:00 -->\nworld\n");
  });
});

describe("line breaks", () => {
  const doc = "<!-- entry 07:00 -->\nhello\nthere\n<!-- entry 08:00 -->\nworld\n";

  it("stamp an entry, and taking them back takes back the stamp", () => {
    const view = open(doc);
    const at = doc.indexOf("there");
    insert(view, at, "\n");
    expect(text(view)).toMatch(/^<!-- entry 07:00 edited 20\d\d-\d\d-\d\d \d\d:\d\d -->\nhello\n\nthere\n/);
    const blank = text(view).indexOf("\n\nthere");
    remove(view, blank, blank + 1);
    expect(text(view)).toBe(doc);
  });

  it("stamp for blank lines typed at the end of an entry", () => {
    const view = open(doc);
    insert(view, doc.indexOf("there") + "there".length, "\n");
    expect(text(view)).toMatch(/^<!-- entry 07:00 edited /);
  });

  it("but spaces alone don't", () => {
    const view = open(doc);
    insert(view, doc.indexOf("there"), "  ");
    expect(text(view)).toMatch(/^<!-- entry 07:00 -->/);
  });

  it("after today's last text don't stamp: that is where a new entry starts", () => {
    const view = open(doc, true);
    insert(view, doc.length - 1, "\n\n");
    expect(text(view)).toBe(doc.replace("world\n", "world\n\n\n"));
  });
});

describe("the Edited time on a header", () => {
  const shown = (view: EditorView) =>
    [...view.dom.querySelectorAll(".cm-entry-header")].map((h) => h.querySelector<HTMLElement>(".cm-entry-edited")?.title ?? "");

  it("shows for an edit after the next entry was created, even within 15 minutes", () => {
    const view = open("<!-- entry 07:00 edited 07:05 -->\na\n<!-- entry 07:03 edited 07:10 -->\nb\n<!-- entry 07:04 -->\nc\n");
    expect(shown(view)).toEqual(["Edited 07:05", "Edited 07:10", ""]);
  });

  it("doesn't show for edits made while the entry was being written", () => {
    const view = open("<!-- entry 07:00 edited 07:03 -->\na\n<!-- entry 07:03 edited 07:17 -->\nb\n");
    // The first was edited in the minute the next began; the last within 15 minutes of its creation.
    expect(shown(view)).toEqual(["", ""]);
  });
});

describe("a new entry each time I come back", () => {
  const doc = "<!-- entry 07:00 -->\nhello\n";
  const now = () => stampAt(new Date(), journalDate(new Date(), 0));

  /** Types at the cursor as typing arrives (the input handlers first, as the view does). */
  function typeHere(view: EditorView, text: string) {
    const at = view.state.selection.main.head;
    const handled = view.state.facet(EditorView.inputHandler).some((h) => h(view, at, at, text, () => view.state.update({})));
    if (!handled) view.dispatch({ changes: { from: at, insert: text }, selection: { anchor: at + text.length }, userEvent: "input.type" });
  }
  /** The note gets the focus from the keyboard or another window, or by a click putting the cursor at `click`. */
  function focus(view: EditorView, click?: number) {
    if (click !== undefined) {
      view.contentDOM.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
      view.dispatch({ selection: { anchor: click } });
    }
    view.contentDOM.dispatchEvent(new FocusEvent("focus"));
    vi.advanceTimersByTime(1);
  }
  const header = (view: EditorView) => view.dom.querySelector(".cm-new-label")?.textContent ?? null;

  it("shows the new entry's time only while the cursor is where it would start (the developer's screenshot, 2026-11-16)", () => {
    vi.useFakeTimers();
    const two = "<!-- entry 07:00 -->\nhello\n<!-- entry 08:00 -->\nlater\n";
    const view = open(two, true);
    // A click in an earlier entry: no row at the day's end.
    focus(view, two.indexOf("hello") + 2);
    expect(header(view)).toBe(null);
    // The cursor under the last text: it is up, and typing there starts the entry.
    view.dispatch({ selection: { anchor: two.length } });
    expect(header(view)).toBe(now());
    // Back up in the text: gone again.
    view.dispatch({ selection: { anchor: two.indexOf("later") } });
    expect(header(view)).toBe(null);
    vi.useRealTimers();
  });

  it("draws the new entry's rule before I type, as its header will have it (the developer, 2026-11-23)", () => {
    vi.useFakeTimers();
    const view = open(doc, true);
    view.dispatch({ selection: { anchor: doc.length } });
    focus(view);
    expect(view.dom.querySelector(".cm-new-label")!.closest(".cm-entry-header")!.classList.contains("cm-entry-ruled")).toBe(true);
    // The day's first entry has none.
    const empty = open("", true);
    focus(empty);
    expect(empty.dom.querySelector(".cm-new-label")?.closest(".cm-entry-header")?.classList.contains("cm-entry-ruled") ?? false).toBe(false);
    vi.useRealTimers();
  });

  it("continues the last entry until I come back, then starts a new one with its time", () => {
    vi.useFakeTimers();
    const view = open(doc, true);
    view.dispatch({ selection: { anchor: doc.length } });
    typeHere(view, "more");
    expect(text(view)).toMatch(/^<!-- entry 07:00 (edited [\d:]+ )?-->\nhello\nmore$/);
    focus(view);
    expect(header(view)).toBe(now());
    typeHere(view, "Lunch.");
    expect(text(view)).toMatch(new RegExp(`\nmore\n<!-- entry ${now()} -->\nLunch\\.$`));
    expect(header(view)).toBe(null);
    vi.useRealTimers();
  });

  it("keeps the new entry going through blank lines, as one writing", () => {
    vi.useFakeTimers();
    const view = open(doc, true);
    view.dispatch({ selection: { anchor: doc.length } });
    focus(view);
    typeHere(view, "Lunch.");
    typeHere(view, "\n\n");
    typeHere(view, "Then coffee.");
    expect(text(view).match(/<!-- entry /g)!.length).toBe(2);
    expect(text(view)).toMatch(/Lunch\.\n\nThen coffee\.$/);
    vi.useRealTimers();
  });

  /** Pastes `text` at the cursor, as Ctrl+V or the menu's Paste does: a paste event with the clipboard's text. */
  function paste(view: EditorView, text: string) {
    const event = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: { types: ["text/plain"], getData: (type: string) => (type === "text/plain" ? text : "") } });
    view.contentDOM.dispatchEvent(event);
  }

  it("puts pasted text in the new entry, also after an entry with a thread", () => {
    vi.useFakeTimers();
    for (const before of [doc, "<!-- entry 07:00 -->\nhello\n<!-- reply 07:01 -->\nyes\n"]) {
      const view = open(before, true);
      view.dispatch({ selection: { anchor: before.length } });
      focus(view);
      expect(header(view)).toBe(now());
      paste(view, "https://x.com/a");
      expect(text(view)).toBe(`${before}<!-- entry ${now()} -->\nhttps://x.com/a`);
      expect(header(view)).toBe(null);
    }
    vi.useRealTimers();
  });

  it("pastes into the last entry when I'm still writing it", () => {
    vi.useFakeTimers();
    const view = open(doc, true);
    focus(view, doc.indexOf("hello") + 5);
    paste(view, " world");
    expect(text(view)).toMatch(/^<!-- entry 07:00 (edited [\d:]+ )?-->\nhello world\n$/);
    vi.useRealTimers();
  });

  it("not when the focus comes back from the image picker: photos for the text go with it", () => {
    vi.useFakeTimers();
    const view = open(doc, true);
    view.dispatch({ selection: { anchor: doc.length } });
    typeHere(view, "more");
    view.dispatch({ effects: holdStarted.of(true) });
    focus(view);
    document.dispatchEvent(new Event("visibilitychange"));
    expect(startEntryForInsert(view)).toBe(false);
    view.dispatch({ effects: holdStarted.of(false) });
    expect(header(view)).toBe(null);
    expect(text(view)).toMatch(/^<!-- entry 07:00 (edited [\d:]+ )?-->\nhello\nmore$/);
    vi.useRealTimers();
  });

  it("not after a click in the last entry's text, which goes on writing it", () => {
    vi.useFakeTimers();
    const view = open(doc, true);
    focus(view, doc.indexOf("hello") + 5);
    expect(header(view)).toBe(null);
    typeHere(view, "\n");
    typeHere(view, "and more");
    expect(text(view)).toMatch(/^<!-- entry 07:00 (edited [\d:]+ )?-->\nhello\nand more\n$/);
    vi.useRealTimers();
  });
});

describe("merging entries", () => {
  it("keeps the earliest creation time and stamps the merge", () => {
    const doc = "<!-- entry 07:30 -->\na\n<!-- entry 07:10 rest -->\nb\n<!-- entry 08:00 -->\nc\n";
    const view = open(doc);
    view.dispatch({ selection: { anchor: doc.indexOf("a"), head: doc.indexOf("b") } });
    expect(mergeEntries(view)).toBe(true);
    expect(text(view)).toMatch(/^<!-- entry 07:10 edited 20\d\d-\d\d-\d\d \d\d:\d\d -->\na\nb\n<!-- entry 08:00 -->\nc\n$/);
  });
});

describe("a selection across entries (UI-3)", () => {
  const doc = "<!-- entry 07:00 -->\nhello\n<!-- entry 2025-12-31 23:50 edited 08:00 -->\nworld\n";
  const selected = (view: EditorView) =>
    [...view.dom.querySelectorAll(".cm-entry-header")].map((h) => h.classList.contains("cm-selected"));
  const copied = (view: EditorView) =>
    view.state
      .facet(EditorView.clipboardOutputFilter)
      .reduce((text, filter) => filter(text, view.state), view.state.sliceDoc(view.state.selection.main.from, view.state.selection.main.to));

  it("draws the headers it takes in as selected", () => {
    const view = open(doc);
    view.dispatch({ selection: { anchor: doc.indexOf("llo"), head: doc.indexOf("rld") } });
    expect(selected(view)).toEqual([false, true]);
    // Ending at a header's start doesn't take it in.
    view.dispatch({ selection: { anchor: doc.indexOf("llo"), head: doc.indexOf("<!-- entry 2025") } });
    expect(selected(view)).toEqual([false, false]);
    view.dispatch({ selection: { anchor: 0, head: doc.length } });
    expect(selected(view)).toEqual([true, true]);
    view.dispatch({ selection: { anchor: 3 } });
    expect(selected(view)).toEqual([false, false]);
  });

  it("copies the headers as their times", () => {
    const view = open(doc);
    view.dispatch({ selection: { anchor: 0, head: doc.length } });
    expect(copied(view)).toBe("07:00\nhello\n23:50, Dec 31\nworld\n");
  });

  it("can still be deleted, joining the entries", () => {
    const view = open(doc);
    remove(view, doc.indexOf("llo"), doc.indexOf("rld"));
    expect(text(view)).toMatch(/^<!-- entry 07:00 edited [-\d: ]+ -->\nherld\n$/);
  });

  it("isn't moved by dragging, which would lose the headers", () => {
    const view = open(doc);
    const move = (from: number, to: number, at: number) =>
      view.dispatch({
        changes: [{ from, to }, { from: at, insert: view.state.sliceDoc(from, to) }],
        userEvent: "move.drop",
      });
    move(doc.indexOf("llo"), doc.indexOf("rld"), doc.length);
    expect(text(view)).toBe(doc);
    // Text alone moves as usual.
    move(doc.indexOf("he"), doc.indexOf("he") + 2, doc.length);
    expect(text(view)).toMatch(/\nllo\n<!-- entry 2025-12-31 23:50 edited [-\d: ]+ -->\nworld\nhe$/);
  });
});

describe("the Merge button", () => {
  const doc = "<!-- entry 07:00 -->\nfirst line\nsecond line\n<!-- entry 08:00 -->\nworld\n";
  const lineWithButton = (view: EditorView) =>
    view.dom.querySelector(".cm-merge-button")?.closest(".cm-line")?.textContent?.replace("Merge", "") ?? null;

  it("sits on the first line of selected text", () => {
    const view = open(doc);
    view.dispatch({ selection: { anchor: doc.indexOf("second") + 3, head: doc.indexOf("world") } });
    expect(lineWithButton(view)).toBe("second line");
    // Selected from below works the same.
    view.dispatch({ selection: { anchor: doc.indexOf("world"), head: doc.indexOf("second") + 3 } });
    expect(lineWithButton(view)).toBe("second line");
  });

  it("goes below a header the selection starts at", () => {
    const view = open(doc);
    view.dispatch({ selection: { anchor: 0, head: doc.length } });
    expect(lineWithButton(view)).toBe("first line");
  });

  it("isn't there for a selection inside one entry", () => {
    const view = open(doc);
    view.dispatch({ selection: { anchor: doc.indexOf("first"), head: doc.indexOf("second") } });
    expect(view.dom.querySelector(".cm-merge-button")).toBeNull();
  });
});

describe("a change taken in from disk (SYNC-4)", () => {
  // As App.tsx's `takeIn` applies what a sync or another editor wrote.
  const takeIn = (view: EditorView, changes: { from: number; to: number; insert: string }[]) =>
    view.dispatch({ changes, annotations: Transaction.addToHistory.of(false) });
  const doc = "<!-- entry 07:00 -->\nhello\n";

  it("goes in as written: no stamp, and markers aren't guarded", () => {
    const view = open(doc);
    const added = "<!-- entry 09:00 -->\nfrom the laptop\n";
    takeIn(view, [
      { from: doc.indexOf("hello"), to: doc.indexOf("hello") + 5, insert: "hello, edited elsewhere" },
      { from: doc.length, to: doc.length, insert: added },
    ]);
    expect(text(view)).toBe("<!-- entry 07:00 -->\nhello, edited elsewhere\n" + added);
  });

  it("is not undone with the edits typed here", () => {
    const view = open(doc);
    insert(view, doc.indexOf("hello") + 5, "!");
    takeIn(view, [{ from: text(view).length, to: text(view).length, insert: "<!-- entry 09:00 -->\nlater\n" }]);
    undo(view);
    expect(text(view)).toBe(doc + "<!-- entry 09:00 -->\nlater\n");
  });
});

describe("edit stamps while an input method composes", () => {
  const doc = "<!-- entry 07:00 -->\nhello\n";
  const end = doc.indexOf("hello") + "hello".length;
  const compose = (view: EditorView, pos: number, insert: string) =>
    view.dispatch({ changes: { from: pos, insert }, userEvent: "input.type.compose" });

  afterEach(() => vi.useRealTimers());

  it("wait until it is quiet, so the marker line doesn't change under the composition", () => {
    vi.useFakeTimers();
    const view = open(doc);
    compose(view, end, "ㅇ");
    expect(text(view)).toBe("<!-- entry 07:00 -->\nhelloㅇ\n");
    vi.advanceTimersByTime(1000);
    expect(text(view)).toMatch(/^<!-- entry 07:00 edited 20\d\d-\d\d-\d\d \d\d:\d\d -->\nhelloㅇ\n$/);
  });

  it("are dropped when the composed text is taken back", () => {
    vi.useFakeTimers();
    const view = open(doc);
    compose(view, end, "ㅇ");
    remove(view, end, end + 1);
    vi.advanceTimersByTime(1000);
    expect(text(view)).toBe(doc);
  });

  it("leave a stamp of an ordinary edit alone", () => {
    vi.useFakeTimers();
    const view = open(doc);
    compose(view, end, "ㅇ");
    insert(view, end + 1, "!");
    const stamped = text(view);
    expect(stamped).toMatch(/edited/);
    vi.advanceTimersByTime(1000);
    expect(text(view)).toBe(stamped);
  });
});

describe("a day's subtitle line", () => {
  const doc = "<!-- subtitle Coffee Sorcery -->\n<!-- entry 07:00 -->\nhello\n";

  it("stays as it is when the day is edited", () => {
    const view = open(doc);
    insert(view, doc.indexOf("hello"), "oh ");
    expect(text(view).split("\n")[0]).toBe("<!-- subtitle Coffee Sorcery -->");
  });

  it("isn't drawn", () => {
    const view = open(doc);
    expect(view.contentDOM.textContent).not.toContain("subtitle");
  });

  it("can't be typed into", () => {
    const view = open(doc);
    insert(view, 3, "x");
    expect(text(view).split("\n")[0]).toBe("<!-- subtitle Coffee Sorcery -->");
  });

  it("hides the summary after it too, kept as it is", () => {
    const summed = doc.replace("\n", "\n<!-- summary You said hello early. -->\n");
    const view = open(summed);
    expect(view.contentDOM.textContent).not.toContain("summary");
    expect(view.contentDOM.textContent).not.toContain("hello early");
    insert(view, summed.indexOf("hello\n"), "oh ");
    insert(view, summed.indexOf("summary"), "x");
    expect(text(view).split("\n").slice(0, 2)).toEqual(["<!-- subtitle Coffee Sorcery -->", "<!-- summary You said hello early. -->"]);
  });
});

describe("note dots (TOP-2)", () => {
  it("draws a T in each colour of the notes an entry is in, which opens it", () => {
    const opened: string[] = [];
    const view = open("<!-- entry 07:00 -->\nresort\n<!-- reply 07:05 -->\nbooked\n<!-- entry 08:00 -->\nlunch\n", false, (name) => opened.push(name));
    view.dispatch({ effects: setNoteDots.of({ "07:00": [{ note: "Kotor trip", color: "teal" }, { note: "Money", color: null }], "07:05": [{ note: "Wrong", color: "red" }] }) });
    const headers = [...view.dom.querySelectorAll(".cm-entry-header")];
    const dots = (i: number) => [...headers[i].querySelectorAll<HTMLButtonElement>(".cm-note-dot")];
    expect(dots(0).map((d) => d.title)).toEqual(["Kotor trip", "Money"]);
    expect(dots(0).map((d) => d.textContent)).toEqual(["N", "N"]);
    expect(dots(0)[0].style.color).toBe("var(--color-section-teal)");
    // A reply has none: the thread is in the note by its entry.
    expect(dots(1)).toEqual([]);
    expect(dots(2)).toEqual([]);
    dots(0)[0].click();
    expect(opened).toEqual(["Kotor trip"]);
  });

  it("shows its menu when held or right-clicked, and a held one doesn't open the note", () => {
    vi.useFakeTimers();
    try {
      const opened: string[] = [];
      const menus: string[] = [];
      const doc = "<!-- entry 07:00 -->\nresort\n";
      const state = EditorState.create({ doc, extensions: [entries, openNoteFacet.of((n) => opened.push(n)), noteDotMenuFacet.of((note, created) => menus.push(`${note} ${created}`))] });
      const view = new EditorView({ state, parent: document.body });
      views.push(view);
      view.dispatch({ effects: setNoteDots.of({ "07:00": [{ note: "Kotor trip", color: "teal" }] }) });
      const dot = () => view.dom.querySelector<HTMLButtonElement>(".cm-note-dot")!;
      dot().dispatchEvent(new Event("pointerdown"));
      vi.advanceTimersByTime(600);
      dot().dispatchEvent(new Event("pointerup"));
      dot().click();
      expect(menus).toEqual(["Kotor trip 07:00"]);
      expect(opened).toEqual([]);
      // A quick tap opens it.
      dot().dispatchEvent(new Event("pointerdown"));
      vi.advanceTimersByTime(100);
      dot().dispatchEvent(new Event("pointerup"));
      dot().click();
      expect(opened).toEqual(["Kotor trip"]);
      // A right-click shows the menu.
      dot().dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
      expect(menus).toHaveLength(2);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("an entry's notes button (TOP-1, TOP-3)", () => {
  it("is in an entry's header, not a reply's, and opens its menu with the entry's words", () => {
    const opened: string[] = [];
    const doc = "<!-- entry 07:00 -->\n// what's in origami 4.5?\n<!-- reply 07:05 -->\nplugins\n<!-- entry 08:00 -->\nlunch\n";
    const state = EditorState.create({ doc, extensions: [entries, entryNotesFacet.of((created, label) => opened.push(`${created} ${label}`))] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    const headers = [...view.dom.querySelectorAll(".cm-entry-header")];
    const button = (i: number) => headers[i].querySelector<HTMLButtonElement>(".cm-entry-notes");
    expect([button(0), button(1), button(2)].map((b) => b !== null)).toEqual([true, false, true]);
    button(2)!.click();
    button(0)!.click();
    expect(opened).toEqual(["08:00 lunch", "07:00 what's in origami 4.5?"]);
    // Without the facet (a note's chat, a template): none.
    expect(open(doc).dom.querySelector(".cm-entry-notes")).toBeNull();
  });

  it("keeps a thread out of routing by notopics on its marker, and back (TOP-11)", () => {
    let routing: EntryRouting | null = null;
    const doc = "<!-- entry 15:02 folded -->\nlatest issues\n<!-- reply 15:10 -->\nmore\n";
    const state = EditorState.create({ doc, extensions: [entries, entryNotesFacet.of((_c, _l, _a, r) => (routing = r))] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    const button = () => view.dom.querySelector<HTMLButtonElement>(".cm-entry-notes")!;
    button().click();
    expect(routing!.off).toBe(false);
    routing!.toggle();
    expect(view.state.doc.toString()).toBe("<!-- entry 15:02 folded notopics -->\nlatest issues\n<!-- reply 15:10 -->\nmore\n");
    expect(button().classList.contains("cm-entry-notes-off")).toBe(true);
    button().click();
    expect(routing!.off).toBe(true);
    routing!.toggle();
    expect(view.state.doc.toString()).toBe(doc);
  });
});

describe("the entry the cursor is in (TOP-3)", () => {
  it("is the entry of a reply too, with its first words", () => {
    const doc = "intro\n<!-- entry 07:00 -->\n// what's in **origami** 4.5?\n<!-- reply 07:05 by a1 -->\nplugins\n<!-- entry 2026-01-02 00:10 -->\n![IMG_1](attachments/a.jpg)\n";
    const at = (pos: number) => entryHere(EditorState.create({ doc, selection: { anchor: pos }, extensions: [entries] }));
    expect(at(2)).toBeNull();
    expect(at(doc.indexOf("origami"))).toEqual({ created: "07:00", label: "what's in origami 4.5?" });
    expect(at(doc.indexOf("plugins"))).toEqual({ created: "07:00", label: "what's in origami 4.5?" });
    expect(at(doc.length)).toEqual({ created: "2026-01-02 00:10", label: "IMG_1" });
  });
});

describe("a new entry's minute", () => {
  it("is the first one no entry of the day has, as an entry is known by it", () => {
    // The developer's finding, 2026-11-11: a log started in the minute of a
    // question showed the question's notes, and was taken for it.
    const today = journalDate(new Date(), 0);
    const now = new Date();
    const hm = (d: Date) => stampAt(d, today);
    const later = new Date(now.getTime() + 60_000);
    // Not near midnight: the day's last minute has no next.
    if (hm(later) <= hm(now)) return;
    const view = open(`<!-- entry ${hm(now)} sent -->\n// what's OpenCode\n<!-- reply ${hm(now)} by a1 "Salai" -->\nA coding agent.\n`, true);
    expect(startEntry(view, today, 0, now)).toBe(true);
    expect(text(view).endsWith(`<!-- entry ${hm(later)} -->\n`)).toBe(true);
  });
});

describe("a reminder's entry", () => {
  it("shows the bell and its time, not the time in its marker", () => {
    const view = open("<!-- entry 15:00 reminder due=2026-11-22T15:00 -->\nReminder: Hex movie\n");
    expect(view.dom.querySelector(".cm-reminder-tag")?.textContent).toBe("Reminder");
    expect(view.dom.querySelector(".cm-entry-meta")).toBeNull();
    expect(view.dom.querySelector(".cm-entry-header")?.textContent).not.toContain("due=");
  });
});

describe("a research's answer", () => {
  it("says how many pages it read and how long it took, at its end and not in its header", () => {
    const doc =
      '<!-- entry 07:00 done -->\n// look into naps\n<!-- reply 07:01 by a1 "Juno" sources=12 took=18s -->\nNaps help.\n\nBy the spindles.\n\n<!-- reply 07:02 by a1 "Juno" -->\nAnything else?\n';
    const view = open(doc);
    const notes = [...view.dom.querySelectorAll(".cm-research-note")];
    expect(notes.map((n) => n.textContent)).toEqual(["12 sources · 18 s"]);
    // After the answer's last line of text, not the blank one below it.
    expect(notes[0].closest(".cm-line")?.textContent).toContain("By the spindles.");
    expect(view.dom.querySelector(".cm-entry-meta")).toBeNull();
    expect(researchOf('by a1 "Juno" new sources=1 took=7s')).toEqual({ sources: 1, seconds: 7 });
    expect(researchOf('by a1 "Juno" new')).toBeNull();
    // Pages read without a research: the count alone.
    expect(researchOf('by a1 "Juno" new sources=3')).toEqual({ sources: 3, seconds: null });
  });
});

describe("the pages an answer read", () => {
  const doc =
    '<!-- entry 07:00 done -->\n// look into naps\n<!-- reply 07:01 by a1 "Juno" sources=2 took=18s -->\nNaps help.\n\nBy the spindles.\n\n<!-- sources -->\n- [Naps and memory](https://www.sleep.example/naps)\n- [Spindles](https://lab.example/s)\n\n<!-- entry 08:00 -->\nnext\n';

  it("are folded under its count, which unfolds them in place with each one's site, and folds them again", () => {
    const view = open(doc);
    const label = () => view.dom.querySelector<HTMLElement>(".cm-research-note")!;
    expect(label().getAttribute("role")).toBe("button");
    expect(label().textContent).toBe("2 sources · 18 s");
    // The label is at the end of the answer's text, not of the list.
    expect(label().closest(".cm-line")?.textContent).toContain("By the spindles.");
    expect(view.dom.textContent).not.toContain("Naps and memory");
    expect(view.dom.textContent).not.toContain("<!-- sources -->");
    label().click();
    const rows = [...view.dom.querySelectorAll(".cm-answer-source")];
    expect(rows).toHaveLength(2);
    // The site first, then the title; the whole title on the row for the pointer.
    expect(rows[0].textContent).toMatch(/sleep\.example.*Naps and memory/);
    expect(rows[0].getAttribute("title")).toBe("Naps and memory");
    expect(rows[0].classList.contains("cm-answer-source-first") && rows[1].classList.contains("cm-answer-source-last")).toBe(true);
    expect(rows.map((r) => r.querySelector(".cm-answer-source-site")?.textContent)).toEqual(["sleep.example", "lab.example"]);
    expect(view.dom.textContent).not.toContain("<!-- sources -->");
    expect(label().classList.contains("cm-research-list-open")).toBe(true);
    label().click();
    expect(view.dom.querySelectorAll(".cm-answer-source")).toHaveLength(0);
    expect(view.dom.textContent).not.toContain("Naps and memory");
    // Nothing of it is written.
    expect(text(view)).toBe(doc);
  });

  it("leave the label plain words on an answer with no list", () => {
    const view = open(doc.replace(/<!-- sources -->\n- .*\n- .*\n\n/, ""));
    expect(view.dom.querySelector(".cm-research-note")?.getAttribute("role")).toBeNull();
  });
});

describe("a note's chat (TOP-5)", () => {
  it("takes new entries whatever the day, each marker with its date", () => {
    const key = "notes/Kotor trip/chat";
    const state = EditorState.create({ doc: "", extensions: [history(), entries, dayLog({ date: key, today: true, dayStart: () => 0 })] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    expect(startEntry(view, key, 0, new Date(2026, 10, 7, 9, 5))).toBe(true);
    expect(text(view)).toBe("<!-- entry 2026-11-07 09:05 -->\n");
  });
});

describe("the rule between entries", () => {
  it("is above every entry after the first, not above a reply", () => {
    const view = open("<!-- entry 07:00 -->\none\n\n<!-- reply 07:05 -->\nreply\n\n<!-- entry 08:00 -->\ntwo\n\n<!-- entry 09:00 -->\nthree\n");
    const ruled = [...view.dom.querySelectorAll(".cm-entry-header")].map((h) => h.classList.contains("cm-entry-ruled"));
    expect(ruled).toEqual([false, false, true, true]);
  });
});
