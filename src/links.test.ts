// @vitest-environment jsdom
//
// Links to a day of the journal (`2026-10-12.md#09:12`, daylinks.rs): opened
// in the app, the day scrolled to the entry, which flashes; other links go
// to the browser as before.

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";

const opened: string[] = [];
vi.mock("./api", () => ({
  api: {
    // daylinks::parse, simplified.
    dayLink: (target: string) => {
      const m = /^(\d{4}-\d{2}-\d{2})\.md(?:#(.+))?$/.exec(target);
      return Promise.resolve(m ? { date: m[1], anchor: m[2] ?? null } : null);
    },
    openLink: (target: string) => Promise.resolve(void opened.push(target)),
  },
  isApiError: () => false,
}));
const { openTarget } = await import("./links");
const { revealLine } = await import("./searchmarks");
const { entries, threadOpen } = await import("./entries");

const views: EditorView[] = [];
afterEach(() => {
  views.splice(0).forEach((v) => v.destroy());
  opened.length = 0;
});

describe("a link in a note", () => {
  it("to a day opens it in the app, with its anchor", async () => {
    const days: unknown[] = [];
    await openTarget("2026-10-12.md#09:12", (link) => days.push(link));
    await openTarget("2026-10-12.md", (link) => days.push(link));
    expect(days).toEqual([
      { date: "2026-10-12", anchor: "09:12" },
      { date: "2026-10-12", anchor: null },
    ]);
    expect(opened).toEqual([]);
  });

  it("to the agent's memory or a note opens that file in the app", async () => {
    const files: string[] = [];
    const open = (f: { kind: string; name: string }) => void files.push(`${f.kind} ${f.name}`);
    await openTarget("memory/About%20me.md", () => {}, false, open);
    await openTarget("<memory/Memories.md>".slice(1, -1), () => {}, false, open);
    await openTarget("memory/Other.md", () => {}, false, open);
    // WF-1: a post from a note's chat links back to the note.
    await openTarget("notes/Kyoto%20trip.md", () => {}, false, open);
    await openTarget("../notes/Origami.md", () => {}, false, open);
    await openTarget("notes/Kyoto trip/chat.md", () => {}, false, open);
    expect(files).toEqual(["memory About me", "memory Memories", "note Kyoto trip", "note Origami"]);
    expect(opened).toEqual(["memory/Other.md", "notes/Kyoto trip/chat.md"]);
  });

  it("to anything else goes to the browser", async () => {
    const days: unknown[] = [];
    await openTarget("https://example.com", (link) => days.push(link));
    expect(days).toEqual([]);
    expect(opened).toEqual(["https://example.com"]);
  });
});

describe("revealing a linked entry", () => {
  // jsdom has no layout; CodeMirror's scrolling asks for some.
  const proto = Range.prototype as unknown as Record<string, unknown>;
  proto.getClientRects ??= () => ({ length: 0, item: () => null, [Symbol.iterator]: [][Symbol.iterator] });
  proto.getBoundingClientRect ??= () => ({ top: 0, left: 0, right: 0, bottom: 0, width: 0, height: 0, x: 0, y: 0 });
  const day = "<!-- entry 09:12 -->\nA week or a month?\n<!-- reply 09:40 -->\nA month.\n<!-- entry 10:30 -->\nLunch.\n";

  function open() {
    const view = new EditorView({ state: EditorState.create({ doc: day, extensions: [entries] }), parent: document.body });
    views.push(view);
    return view;
  }

  it("flashes the entry's header and leaves the cursor", async () => {
    const view = open();
    const cursor = view.state.selection.main.head;
    revealLine(view, 5);
    await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
    const flashed = [...view.contentDOM.querySelectorAll(".cm-link-flash")];
    expect(flashed).toHaveLength(1);
    expect(view.posAtDOM(flashed[0])).toBe(day.indexOf("<!-- entry 10:30"));
    expect(view.state.selection.main.head).toBe(cursor);
    expect(threadOpen(view.state)).toBe(false);
  });

  it("keeps the flash on a line the editor draws anew, from where it had got to", async () => {
    const view = open();
    revealLine(view, 5);
    const frames = (n: number) => new Promise<void>((done) => { const next = (k: number) => (k ? requestAnimationFrame(() => next(k - 1)) : done()); next(n); });
    await frames(3);
    const el = view.contentDOM.querySelector<HTMLElement>(".cm-link-flash")!;
    // As a redraw leaves it: the class gone.
    el.classList.remove("cm-link-flash");
    await frames(3);
    expect(el.classList.contains("cm-link-flash")).toBe(true);
    expect(el.style.animationDelay).toMatch(/^-\d+ms$/);
  });

  it("past the day's end lands on its last line", () => {
    const view = open();
    expect(() => revealLine(view, 99)).not.toThrow();
  });
});

// A plain click opens a link in the agent's posts, which can't be edited;
// in my own text it places the cursor, and Ctrl+click opens (2026-11-06).
describe("a click on a link", () => {
  it("opens it in an agent's post, and needs Ctrl in my own text", async () => {
    const { clickOpens, linkAt } = await import("./links");
    const { inAgentText } = await import("./entries");
    const doc = "<!-- entry 09:00 -->\nSee [mine](https://a.example).\n<!-- reply 09:06 by a1 \"Iris\" -->\nYour [Nov 3 entry](2026-11-03.md#07:01).\n";
    const { markdown, markdownLanguage } = await import("@codemirror/lang-markdown");
    const { ensureSyntaxTree } = await import("@codemirror/language");
    const state = EditorState.create({ doc, extensions: [markdown({ base: markdownLanguage }), entries] });
    ensureSyntaxTree(state, doc.length, 1000);
    const theirs = doc.indexOf("Nov 3");
    const mine = doc.indexOf("mine");
    expect(linkAt(state, theirs)?.target).toBe("2026-11-03.md#07:01");
    expect(linkAt(state, mine)?.target).toBe("https://a.example");
    expect(inAgentText(state, theirs)).toBe(true);
    expect(inAgentText(state, mine)).toBe(false);
    const click = (pos: number, ctrl: boolean) => clickOpens({ ctrl, readOnly: inAgentText(state, pos), phoneReading: false });
    expect(click(theirs, false)).toBe(true);
    expect(click(mine, false)).toBe(false);
    expect(click(mine, true)).toBe(true);
    // An editor without posts (a reminder list): never read-only.
    expect(inAgentText(EditorState.create({ doc }), theirs)).toBe(false);
  });
});

describe("a click on a link in a note's document (read first)", () => {
  it("opens with a plain click while reading, and needs Ctrl once editing", async () => {
    const { clickOpens, reading } = await import("./links");
    const click = (ctrl: boolean, focused: boolean) => clickOpens({ ctrl, readOnly: false, phoneReading: reading(false, true, focused) });
    expect(click(false, false)).toBe(true);
    expect(click(false, true)).toBe(false);
    expect(click(true, true)).toBe(true);
    // A day on the desktop is as it was: Ctrl, focused or not.
    expect(clickOpens({ ctrl: false, readOnly: false, phoneReading: reading(false, false, false) })).toBe(false);
  });
});

// A line that ends with a link: the empty rest of the line is nearest to the
// link's hidden `](url)`, so the place found there is inside the link. Only
// a click on the link's drawn words opens it (the developer, from the phone,
// 2026-12-09: a tap to write on at the line's end opened the link). jsdom
// has no layout: the place and the words' box are given. Seen with layout in
// Chromium the same day.
describe("a click beside a link at a line's end", () => {
  it("opens the link on its words only", async () => {
    const { linkClicks } = await import("./links");
    const { markdown, markdownLanguage } = await import("@codemirror/lang-markdown");
    const { ensureSyntaxTree } = await import("@codemirror/language");
    const doc = "See [the note](https://a.example)";
    const view = new EditorView({
      state: EditorState.create({ doc, extensions: [markdown({ base: markdownLanguage }), linkClicks(() => {}, () => {}, false, undefined, () => true)] }),
      parent: document.body,
    });
    views.push(view);
    ensureSyntaxTree(view.state, doc.length, 1000);
    // The words "the note" are drawn from x=30 to x=100, on a line 20 tall.
    const box = { left: 30, right: 100, top: 0, bottom: 20, width: 70, height: 20 };
    const createRange = vi.spyOn(document, "createRange").mockReturnValue({ setStart() {}, setEnd() {}, getClientRects: () => [box] } as unknown as Range);
    // Where the last word ends, before the hidden `](url)`: what a click anywhere right of the words finds.
    vi.spyOn(view, "posAtCoords").mockReturnValue(doc.indexOf("]"));
    const click = (x: number) => view.contentDOM.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true, button: 0, clientX: x, clientY: 10 }));
    click(250);
    await Promise.resolve();
    await Promise.resolve();
    expect(opened).toEqual([]);
    click(95);
    await vi.waitFor(() => expect(opened).toEqual(["https://a.example"]));
    createRange.mockRestore();
  });
});
