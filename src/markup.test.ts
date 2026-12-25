// @vitest-environment jsdom
//
// Rendered markdown (markup.ts): the cursor's line shows its markdown while
// I write, and is drawn like the rest once the note loses the focus.

import { keptChanged, setKept } from "./articles";
import { Compartment, EditorState } from "@codemirror/state";
import { asideAt } from "./entries";
import { EditorView } from "@codemirror/view";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { afterEach, describe, expect, it } from "vitest";
import { askedBy, asksAt, hideMarkup, markLinkKinds, OPEN_LINK_EVENT, setTriggers } from "./markup";
import { linkKind } from "./memory";

const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((v) => v.destroy()));

const checkboxes = (view: EditorView) => view.contentDOM.querySelectorAll(".cm-md-checkbox").length;
const settled = () => new Promise((resolve) => setTimeout(resolve));

describe("the cursor's line", () => {
  it("shows its markdown while writing, and is drawn once the note loses the focus", async () => {
    const doc = "- [ ] call the bank\n- [ ] tidy up";
    const view = new EditorView({
      state: EditorState.create({ doc, selection: { anchor: 5 }, extensions: [markdown({ base: markdownLanguage }), hideMarkup] }),
      parent: document.body,
    });
    views.push(view);
    // Just opened, not yet written in: every line drawn, the cursor's too.
    expect(checkboxes(view)).toBe(2);
    view.contentDOM.dispatchEvent(new FocusEvent("focus"));
    await settled();
    expect(checkboxes(view)).toBe(1);

    view.contentDOM.dispatchEvent(new FocusEvent("blur"));
    await settled();
    expect(checkboxes(view)).toBe(2);

    // A click or key is writing again.
    view.dispatch({ selection: { anchor: 6 }, userEvent: "select.pointer" });
    expect(checkboxes(view)).toBe(1);
  });
});

describe("a request to the agent", () => {
  it("draws a log's trigger as a sparkle, later in a log too, but on the cursor's line and in code", () => {
    const doc = [
      "<!-- entry 09:00 -->",
      "// what's a cat's name?",
      "not // this",
      "// and this, later in the log",
      "    // set in: code",
      "Back from the dentist. Salai, when is the next one?",
      "I told Salai about it",
      "<!-- reply 09:01 -->",
      "//",
      "<!-- reply 09:02 -->",
      "```",
      "// code",
      "```",
      "<!-- reply 09:03 -->",
      "",
      "   //   spaces before it",
      "<!-- reply 09:04 -->",
      "salai, a word keeps its letters",
      "<!-- reply 09:05 -->",
      "Heya isn't a trigger",
      "end",
      "<!-- reply 09:06 -->",
      "Hello world",
      "salai",
      "<!-- reply 09:07 -->",
      "Hello world hey ",
      "<!-- reply 09:08 -->",
      "Hey",
    ].join("\n");
    const view = new EditorView({
      state: EditorState.create({ doc, selection: { anchor: doc.length }, extensions: [markdown({ base: markdownLanguage }), hideMarkup] }),
      parent: document.body,
    });
    views.push(view);
    view.dispatch({ effects: setTriggers.of(["//", "Salai", "Hey"]) });
    const lines = () => [...view.contentDOM.querySelectorAll(".cm-line")].filter((l) => l.querySelector(".cm-md-ask")).map((l) => l.textContent);
    // A word alone on a later line, or ending one, asks; a post that is only the word doesn't.
    const after = ["salai", "Hello world hey "];
    expect(lines()).toEqual(["what's a cat's name?", "and this, later in the log", "Back from the dentist. Salai, when is the next one?", "   spaces before it", "salai, a word keeps its letters", ...after]);
    // On the cursor's line, as written.
    view.dispatch({ selection: { anchor: doc.indexOf("what") }, userEvent: "select.pointer" });
    expect(lines()).toEqual(["and this, later in the log", "Back from the dentist. Salai, when is the next one?", "   spaces before it", "salai, a word keeps its letters", ...after]);
    expect(view.state.doc.toString()).toBe(doc);
  });

  it("draws a trigger as written in a request I switched off, as in any log (2026-12-25)", () => {
    const doc = "<!-- entry 09:00 -->\n// hello\n\n<!-- entry 09:05 -->\n// what's a cat's name?\n\n<!-- entry 09:06 -->\nLater.";
    const off = new Compartment();
    const view = new EditorView({
      state: EditorState.create({ doc, selection: { anchor: doc.length }, extensions: [markdown({ base: markdownLanguage }), hideMarkup, off.of([])] }),
      parent: document.body,
    });
    views.push(view);
    view.dispatch({ effects: setTriggers.of(["//"]) });
    const lines = () => [...view.contentDOM.querySelectorAll(".cm-line")].filter((l) => l.querySelector(".cm-md-ask")).map((l) => l.textContent);
    expect(lines()).toEqual(["hello", "what's a cat's name?"]);
    // The first one's sparkle pressed off (send.ts sets it aside): its `//` is drawn again; back on, the sparkle is.
    view.dispatch({ effects: off.reconfigure(asideAt.of({ at: [0], back: () => {} })) });
    expect(lines()).toEqual(["what's a cat's name?"]);
    expect(view.contentDOM.querySelectorAll(".cm-line")[1].textContent).toBe("// hello");
    view.dispatch({ effects: off.reconfigure([]) });
    expect(lines()).toEqual(["hello", "what's a cat's name?"]);
  });

  it("matches a trigger as the core does", () => {
    const t = ["//", "Salai", "Hey"];
    expect(askedBy("  Hey, there", t)).toEqual({ from: 2, to: 6 + 1, word: true });
    expect(askedBy("//now", t)).toEqual({ from: 0, to: 2, word: false });
    expect(askedBy("HEY: you", t)?.word).toBe(true);
    for (const text of ["Heya", "Hey", "Hey,  ", "// ", "say Hey you", "Salaid x"]) expect(askedBy(text, t)).toBeNull();
    expect(askedBy("살라이, 날씨", ["살라이"])).toEqual({ from: 0, to: 5, word: true });
    // A word starting a sentence in the line; `//` only at its start.
    expect(asksAt("Done. Salai, what's left?", t)).toEqual({ from: 6, to: 13, word: true });
    expect(asksAt("So tired! hey what's on", t)?.from).toBe(10);
    for (const text of ["I told Salai about it", "see x.org. // not this", "v1.salai is a host", "We went to Nevada", "notes //"]) expect(asksAt(text, t)).toBeNull();
    // A word ending the line after a space, with stops after it.
    expect(asksAt("Hello world hey ", t)).toEqual({ from: 12, to: 15, word: true });
    expect(asksAt("Told her. Salai?", t)?.from).toBe(10);
    expect(asksAt("salai", t)?.from).toBe(0);
  });
});

describe("a reminder's context link", () => {
  it("draws no sparkle and no // once the agent answered the post: the thread's header has the one (2026-12-13)", () => {
    const day = `<!-- entry 09:00 -->\n// a name for a cat?\n<!-- reply 09:01 by a1 "Ada" -->\nMiso.\n<!-- reply 09:02 -->\nSalai, and a dog?\n\n<!-- entry 10:00 done -->\n// delete it\n\n<!-- entry 11:00 -->\n// not answered yet\n\n`;
    const state = EditorState.create({ doc: day, selection: { anchor: day.length }, extensions: [markdown({ base: markdownLanguage }), hideMarkup] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    view.dispatch({ effects: setTriggers.of(["//", "Salai"]) });
    const lines = [...view.contentDOM.querySelectorAll(".cm-line")].map((l) => [l.textContent, !!l.querySelector(".cm-md-ask")]);
    // Answered by a reply, and by `done` alone: the words without the slashes, no sparkle.
    expect(lines).toContainEqual(["a name for a cat?", false]);
    expect(lines).toContainEqual(["delete it", false]);
    // Not answered: the sparkle, as before (a word keeps its letters).
    expect(lines).toContainEqual(["Salai, and a dog?", true]);
    expect(lines.filter(([t]) => String(t).includes("not answered yet")).map(([t, lit]) => [String(t).trim(), lit])).toEqual([["not answered yet", true]]);
    // The file keeps what I wrote.
    expect(view.state.doc.toString()).toBe(day);
  });

  it("is an open icon off the cursor's line, and a click asks to open it", () => {
    const doc = "Reminder: Call mom ([context](2026-11-06.md#12:40))\nnext";
    const view = new EditorView({
      state: EditorState.create({ doc, selection: { anchor: doc.length }, extensions: [markdown({ base: markdownLanguage }), hideMarkup] }),
      parent: document.body,
    });
    views.push(view);
    const icon = view.contentDOM.querySelector<HTMLButtonElement>(".cm-md-context")!;
    expect(view.contentDOM.querySelector(".cm-line")!.textContent).toBe("Reminder: Call mom ");
    const opened: string[] = [];
    view.dom.addEventListener(OPEN_LINK_EVENT, (e) => opened.push((e as CustomEvent<string>).detail));
    icon.click();
    expect(opened).toEqual(["2026-11-06.md#12:40"]);
    // Other links keep their words.
    view.dispatch({ changes: { from: 0, to: doc.length, insert: "see [the dentist](2026-10-12.md#09:12)\nnext" }, selection: { anchor: 40 } });
    expect(view.contentDOM.querySelector(".cm-md-context")).toBeNull();
  });
});

describe("where a link goes", () => {
  it("is known from its target: a day, a note, a reminder list, the web, or none", () => {
    expect(linkKind("../2026-11-08.md#00:43")).toBe("day");
    expect(linkKind("2026-11-08.md")).toBe("day");
    expect(linkKind("2026-11-08.md#weekly")).toBe("day");
    expect(linkKind("notes/Garden%20plans%20for%20spring.md")).toBe("note");
    expect(linkKind("../notes/Kotor.md")).toBe("note");
    expect(linkKind("reminders/Reminders.md")).toBe("reminders");
    expect(linkKind("https://naver.me/xAbCdEfG")).toBe("web");
    expect(linkKind("www.example.com")).toBe("web");
    expect(linkKind("mailto:a@b.c")).toBe("web");
    expect(linkKind("memory/About%20me.md")).toBeNull();
    expect(linkKind("todayd:workflows")).toBeNull();
    expect(linkKind("notes.md")).toBeNull();
  });

  it("is marked after a link's words in a note's document, and a click on the mark opens it", () => {
    const doc = "- [네이버지도](https://naver.me/x) [log](../2026-11-08.md#00:43) [Kotor](../notes/Kotor.md) [Reminders](../reminders/Reminders.md) [me](../memory/About%20me.md)\nnext";
    const make = (on: "all" | "journal" | null, text = doc) => {
      const view = new EditorView({
        state: EditorState.create({ doc: text, selection: { anchor: text.length }, extensions: [markdown({ base: markdownLanguage }), hideMarkup, on ? markLinkKinds.of(on) : []] }),
        parent: document.body,
      });
      views.push(view);
      return view;
    };
    const view = make("all");
    const marks = [...view.contentDOM.querySelectorAll<HTMLElement>(".cm-link-kind")];
    expect(marks.map((m) => m.title)).toEqual(["A web page", "A day's log", "A note", "A reminder list"]);
    const opened: string[] = [];
    view.dom.addEventListener(OPEN_LINK_EVENT, (e) => opened.push((e as CustomEvent<string>).detail));
    marks[1].click();
    expect(opened).toEqual(["../2026-11-08.md#00:43"]);
    // On the cursor's line the link is written out: no mark.
    view.dispatch({ selection: { anchor: 3 }, userEvent: "select.pointer" });
    expect(view.contentDOM.querySelectorAll(".cm-link-kind").length).toBe(0);
    // Off where not asked for (a template, a list).
    expect(make(null).contentDOM.querySelectorAll(".cm-link-kind").length).toBe(0);
    // A day's: its links into the journal, from its root, not the web's (2026-11-21).
    const day = make("journal", "- [w](https://naver.me/x) [log](2026-11-08.md#00:43-2) [Kotor](notes/Kotor.md#stay)\nnext");
    expect([...day.contentDOM.querySelectorAll<HTMLElement>(".cm-link-kind")].map((m) => m.title)).toEqual(["A day's log", "A note"]);
  });

  it("marks a web address that has a kept article, written as a link or bare, since it opens here", () => {
    // docs/epics/reader.md: the link stays the address I wrote; the mark says a click opens the article in the app.
    const text = "- [the essay](https://www.essays.example/p/an-essay?utm_source=x) and [a page](https://other.example/p)\nhttps://essays.example/p/an-essay/ shared\nhttps://other.example/bare\nnext";
    const view = new EditorView({
      state: EditorState.create({ doc: text, selection: { anchor: text.length }, extensions: [markdown({ base: markdownLanguage }), hideMarkup, markLinkKinds.of("journal")] }),
      parent: document.body,
    });
    views.push(view);
    const titles = () => [...view.contentDOM.querySelectorAll<HTMLElement>(".cm-link-kind")].map((m) => m.title);
    expect(titles()).toEqual([]);
    // The article is kept (a sync brought it): the editor is told, and marks both ways it is written.
    setKept({ "essays.example/p/an-essay": "An essay" });
    view.dispatch({ effects: keptChanged.of(null) });
    expect(titles()).toEqual(["An article, read here", "An article, read here"]);
    const opened: string[] = [];
    view.dom.addEventListener(OPEN_LINK_EVENT, (e) => opened.push((e as CustomEvent<string>).detail));
    view.contentDOM.querySelectorAll<HTMLElement>(".cm-link-kind")[1].click();
    expect(opened).toEqual(["https://essays.example/p/an-essay/"]);
    // Deleted: plain web links again.
    setKept({});
    view.dispatch({ effects: keptChanged.of(null) });
    expect(titles()).toEqual([]);
  });
});

describe("a list's items", () => {
  it("have room above each but the first, on the cursor's line too", async () => {
    const doc = "Shopping:\n\n- milk\n- eggs\n  - brown\n  - white\n- tea\n\nDone.\n\n1. one\n2. two";
    const view = new EditorView({
      state: EditorState.create({ doc, selection: { anchor: doc.indexOf("eggs") }, extensions: [markdown({ base: markdownLanguage }), hideMarkup] }),
      parent: document.body,
    });
    views.push(view);
    const spaced = () => [...view.contentDOM.querySelectorAll(".cm-line.cm-md-item")].map((l) => l.textContent);
    expect(spaced()).toEqual(["• eggs", "  • white", "• tea", "2. two"]);
    // Written in, the cursor's line shows its `-` and keeps its room.
    view.contentDOM.dispatchEvent(new FocusEvent("focus"));
    await settled();
    expect(spaced()).toEqual(["- eggs", "  • white", "• tea", "2. two"]);
  });
});
