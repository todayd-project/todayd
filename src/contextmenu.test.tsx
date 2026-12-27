// @vitest-environment jsdom
//
// The note's right-click menu, drawn by the app (ContextMenu.tsx): what it
// holds where, an item doing its work, and closing.

import { act } from "react";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";

// No Tauri under jsdom: modules that listen to it as they load get a stub; and CodeMirror's measuring a range.
// `never_read_here` answers for the addresses never read in the app (Rust's list); every other call, nothing.
const invoked: string[] = [];
(window as unknown as { __TAURI_INTERNALS__: object }).__TAURI_INTERNALS__ = {
  transformCallback: () => 0,
  invoke: (command: string, args?: { link?: string }) => {
    invoked.push(`${command} ${args?.link ?? ""}`.trim());
    return Promise.resolve(command === "never_read_here" ? /\/\/x\.com\//.test(args?.link ?? "") : null);
  },
};
Range.prototype.getClientRects = () => ({ length: 0, item: () => null, [Symbol.iterator]: [][Symbol.iterator] }) as unknown as DOMRectList;
Range.prototype.getBoundingClientRect = () => new DOMRect();
const { openContextMenu } = await import("./ContextMenu");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const views: EditorView[] = [];
afterEach(async () => {
  await act(async () => document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
  await act(async () => new Promise((r) => setTimeout(r, 0)));
  views.splice(0).forEach((v) => v.destroy());
});

function open(doc: string, readOnly = false): EditorView {
  const view = new EditorView({ state: EditorState.create({ doc, selection: { anchor: 0, head: 5 }, extensions: EditorState.readOnly.of(readOnly) }), parent: document.body });
  views.push(view);
  return view;
}

const labels = () => [...document.querySelectorAll('[role="menu"] button')].map((b) => b.getAttribute("aria-label") ?? b.textContent);

describe("the right-click menu", () => {
  it("holds the format icons, what the click is on, and the clipboard", async () => {
    const view = open("hello world");
    await act(async () => openContextMenu({ view, x: 10, y: 10, link: "https://x.com", onOpenLink: () => {}, copy: "Copy link to this post", onCopyLink: () => {} }));
    expect(labels()).toEqual([
      "Bold", "Italic", "Strikethrough", "Code", "Link", "Heading", "Bullet list", "Checklist", "Quote",
      "Open link", "Copy link to this post", "Insert table",
      "CutCtrl+X", "CopyCtrl+C", "PasteCtrl+V",
    ]);
  });

  it("draws Open link with the icon of where it goes: the open-outside square for the web alone", async () => {
    // The developer, 2026-12-05: the square read as "opens outside the app" on a link that opens a log in it.
    const view = open("hello world");
    const icon = async (link: string) => {
      await act(async () => openContextMenu({ view, x: 10, y: 10, link, onOpenLink: () => {} }));
      const item = [...document.querySelectorAll<HTMLElement>('[role="menu"] button')].find((b) => b.textContent === "Open link")!;
      return [...item.querySelector("svg")!.classList].find((c) => c.startsWith("lucide-") && c !== "lucide-icon");
    };
    expect([await icon("https://x.com"), await icon("2026-11-09.md#08:00"), await icon("notes/kotor-trip.md"), await icon("reminders/Errands.md")]).toEqual([
      "lucide-square-arrow-out-up-right", "lucide-notebook-pen", "lucide-file-text", "lucide-bell-dot",
    ]);
  });

  it("offers a kept article's page in the browser, and any other page to read here", async () => {
    // docs/epics/reader.md: the usual action opens the article here; the browser is one click away, both ways.
    const { setKept } = await import("./articles");
    setKept({ "essays.example/p/an-essay": "An essay" });
    const view = open("hello world", true);
    const items = async (link: string) => {
      await act(async () => openContextMenu({ view, x: 10, y: 10, link, onOpenLink: () => {}, onReadHere: (target) => invoked.push(`read ${target}`) }));
      await act(async () => new Promise((r) => setTimeout(r, 0)));
      return labels().filter((l) => !/^(Cut|Copy|Paste)/.test(l ?? ""));
    };
    const opened: string[] = [];
    await act(async () => openContextMenu({ view, x: 10, y: 10, link: "https://essays.example/p/an-essay", onOpenLink: (target) => opened.push(target) }));
    [...document.querySelectorAll<HTMLElement>('[role="menu"] button')].find((b) => b.textContent === "All articles")!.click();
    expect(opened).toEqual(["articles/"]);
    expect(await items("https://www.essays.example/p/an-essay?utm_source=x")).toEqual(["Open article", "Open in browser", "All articles"]);
    invoked.length = 0;
    [...document.querySelectorAll<HTMLElement>('[role="menu"] button')].find((b) => b.textContent === "Open in browser")!.click();
    expect(invoked).toEqual(["open_link https://www.essays.example/p/an-essay?utm_source=x"]);
    // Not kept: the browser is the usual action, and the reader is asked for.
    expect(await items("https://news.example/2026/12/04/story.html")).toEqual(["Open link", "Read here"]);
    [...document.querySelectorAll<HTMLElement>('[role="menu"] button')].find((b) => b.textContent === "Read here")!.click();
    expect(invoked.at(-1)).toBe("read https://news.example/2026/12/04/story.html");
    // A tweet is never read here; a day's link, a mail's and an article's file have no such items.
    expect(await items("https://x.com/a/status/1")).toEqual(["Open link"]);
    expect(await items("2026-11-09.md#08:00")).toEqual(["Open link"]);
    expect(await items("mailto:a@example.com")).toEqual(["Open link"]);
    expect(await items("articles/An%20essay.md")).toEqual(["Open link"]);
    // A kept page that reads better on the web: its link is the web's, and its saved text is here.
    const { setOnWeb } = await import("./articles");
    setOnWeb(["An essay"]);
    expect(await items("https://essays.example/p/an-essay")).toEqual(["Open link", "Open saved text", "All articles"]);
    const saved: string[] = [];
    await act(async () => openContextMenu({ view, x: 10, y: 10, link: "https://essays.example/p/an-essay", onOpenLink: (target) => saved.push(target) }));
    // The menu it replaced goes at the next tick: until then its items were the first found here.
    await act(async () => new Promise((r) => setTimeout(r, 0)));
    [...document.querySelectorAll<HTMLElement>('[role="menu"] button')].find((b) => b.textContent === "Open saved text")!.click();
    expect(saved).toEqual(["articles/An%20essay.md"]);
    setOnWeb([]);
    setKept({});
  });

  it("runs an item on the note and closes", async () => {
    const view = open("hello world");
    await act(async () => openContextMenu({ view, x: 10, y: 10 }));
    await act(async () => document.querySelector<HTMLButtonElement>('[aria-label="Bold"]')!.click());
    expect(view.state.doc.toString()).toBe("**hello** world");
    await act(async () => new Promise((r) => setTimeout(r, 0)));
    expect(document.querySelector('[role="menu"]')).toBeNull();
  });

  it("offers a comment on the selection where the page gives one, and starts it", async () => {
    const view = open("Ramen near the station.");
    await act(async () => openContextMenu({ view, x: 10, y: 10 }));
    expect(labels()).not.toContain("Comment on selection");
    let asked = 0;
    await act(async () => openContextMenu({ view, x: 10, y: 10, onComment: () => asked++ }));
    const item = [...document.querySelectorAll('[role="menu"] button')].find((b) => b.textContent === "Comment on selection") as HTMLElement;
    await act(async () => item.click());
    expect(asked).toBe(1);
    // An article's selection is posted to today, and takes no comment.
    let posts = 0;
    await act(async () => openContextMenu({ view, x: 10, y: 10, onPost: () => posts++ }));
    expect(labels()).toContain("Post selection to today");
    expect(labels()).not.toContain("Comment on selection");
    // A note has both: the comment, which stays on the page, then the post, then the link to the place.
    await act(async () => openContextMenu({ view, x: 10, y: 10, onComment: () => asked++, onPost: () => posts++, copy: "Copy link to this section", onCopyLink: () => {} }));
    expect(labels().slice(9, 13)).toEqual(["Comment on selection", "Post selection to today", "Copy link to this section", "Insert table"]);
    await act(async () => ([...document.querySelectorAll('[role="menu"] button')].find((b) => b.textContent === "Post selection to today") as HTMLElement).click());
    expect([asked, posts]).toEqual([1, 1]);
    await act(async () => openContextMenu({ view, x: 10, y: 10 }));
    await act(async () => document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
    await act(async () => new Promise((r) => setTimeout(r, 0)));
    expect(document.querySelector('[role="menu"]')).toBeNull();
  });

  it("offers a misspelled word's corrections first, and puts one in", async () => {
    const view = open("helo world");
    const word = { from: 0, to: 4, text: "helo" };
    await act(async () => openContextMenu({ view, x: 10, y: 10, spelling: { word, corrections: ["hello", "help"] } }));
    expect(labels().slice(0, 2)).toEqual(["hello", "help"]);
    await act(async () => document.querySelector<HTMLButtonElement>('[role="menu"] button')!.click());
    expect(view.state.doc.toString()).toBe("hello world");
  });

  it("has only Copy and what it links on a note that can't change, and table items in a table", async () => {
    const fixed = open("hello world", true);
    await act(async () => openContextMenu({ view: fixed, x: 10, y: 10, copy: "Copy link to this post", onCopyLink: () => {} }));
    expect(labels()).toEqual(["Copy link to this post", "CopyCtrl+C"]);
    const view = open("| a | b |\n| - | - |\n| 1 | 2 |\n");
    await act(async () => openContextMenu({ view, x: 10, y: 10, table: true }));
    expect(labels().filter((l) => /column|row|table/i.test(l ?? ""))).toEqual(["Add column", "Delete row", "Delete column"]);
  });

  it("closes on a click elsewhere or Esc, and one at a time", async () => {
    const view = open("hello");
    await act(async () => openContextMenu({ view, x: 10, y: 10 }));
    await act(async () => openContextMenu({ view, x: 20, y: 20 }));
    await act(async () => new Promise((r) => setTimeout(r, 0)));
    expect(document.querySelectorAll('[role="menu"]').length).toBe(1);
    await act(async () => document.body.dispatchEvent(new MouseEvent("mousedown", { bubbles: true })));
    await act(async () => new Promise((r) => setTimeout(r, 0)));
    expect(document.querySelector('[role="menu"]')).toBeNull();
  });
});
