// @vitest-environment jsdom
//
// A passage of an article quoted on today (the developer, 2026-12-11: "I'm
// reading an article and I want to select the texts and comment about it in
// my daily journal", "copy and post the selected text with the link to the
// section of the article"). The reader hands the quote with its section's
// link to the page, which posts it (comment.test.ts); a link to a section
// opens the article at that heading; a phone, with no right-click menu, has
// a chip under the selection.

import { act, StrictMode, useEffect, useRef } from "react";
import { createRoot, type Root } from "react-dom/client";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { markdown } from "@codemirror/lang-markdown";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// jsdom lays nothing out (as in readerkeyboard.test.tsx).
for (const proto of [Range.prototype, Element.prototype] as unknown as { getClientRects?: () => unknown; getBoundingClientRect?: () => unknown }[]) {
  proto.getClientRects ??= () => ({ length: 0, item: () => null, [Symbol.iterator]: [][Symbol.iterator] });
  proto.getBoundingClientRect ??= () => ({ top: 0, bottom: 0, left: 0, right: 0, width: 0, height: 0 });
}

const TEXT = "Opening words, before any heading.\n\n## Why now\n\nThe marginal cost of a [second look](https://example.com/second) is nearly zero.\n\n## What's *next*\n\nThe end.\n";
const meta = { url: "https://example.com/looking", title: "The Cost of Looking", site: "Example", author: null, published: null, kept: "2026-12-05", read: "2026-12-06", words: 2500, from: null, paid: false, also: [], lost: 0, web: false };
vi.mock("./api", () => ({
  isApiError: () => false,
  api: new Proxy(
    {
      articles: () => Promise.resolve([]),
      readArticle: (name: string) => Promise.resolve({ name, file: { content: TEXT, line_ending: "lf", mtime: 1 }, meta, minutes: 10 }),
      articleLinks: () => Promise.resolve([]),
    },
    { get: (real: Record<string, unknown>, key: string) => real[key] ?? (() => Promise.resolve(null)) },
  ),
}));
vi.mock("./device", async (actual) => ({ ...(await actual<typeof import("./device")>()), isPhone: true }));

// The editor's part, in its place: a view on the article's text, and the menu's "Post selection to today" as a call.
let view: EditorView | null = null;
let commentOn: ((quote: string, heading: string | null) => void) | undefined;
vi.mock("./Editor", () => ({
  Editor: ({ file, viewRef, onPostOn, onReady }: { file: { content: string }; viewRef: { current: EditorView | null }; onPostOn?: (quote: string, heading: string | null) => void; onReady?: (view: EditorView) => void }) => {
    const host = useRef<HTMLDivElement>(null);
    commentOn = onPostOn;
    useEffect(() => {
      const made = new EditorView({ state: EditorState.create({ doc: file.content, extensions: [markdown(), EditorState.readOnly.of(true)] }), parent: host.current! });
      view = made;
      viewRef.current = made;
      // As the editor does: ready a moment later, and not for a view thrown away by then.
      let gone = false;
      queueMicrotask(() => !gone && onReady?.(made));
      return () => {
        gone = true;
        made.destroy();
        viewRef.current = null;
      };
    }, []);
    return <div ref={host} />;
  },
}));
const { ReaderLayer } = await import("./Reader");

let root: Root;
let host: HTMLDivElement;
let quotes: string[];
let places: ({ x: number; y: number } | undefined)[];
const open = async (section?: string, passage?: { start: string; end: string | null }) => {
  await act(async () =>
    // As the app runs in development: every editor is mounted, thrown away and mounted again, and a link has to
    // land in the one that stays (the developer, 2026-12-11: "it still link to the top of article").
    root.render(<StrictMode><ReaderLayer stack={[{ article: "The Cost of Looking", section, passage }]} onBack={() => {}} onOpen={() => {}} onReplace={() => {}} dark={false} sectionView={{} as never} onSectionView={() => {}} onDayLink={() => {}} onFileLink={() => {}} onOpenFrom={() => {}} onQuote={(text, at) => (quotes.push(text), places.push(at))} onError={() => {}} /></StrictMode>),
  );
  await act(async () => new Promise((r) => setTimeout(r, 0)));
};
/** Selects `words` of the article as a long press and its handles do: the page's own selection, which the page is told of. */
const select = async (words: string | null, upTo = words) => {
  const sel = document.getSelection()!;
  sel.removeAllRanges();
  if (words) {
    const from = TEXT.indexOf(words);
    const a = view!.domAtPos(from);
    const b = view!.domAtPos(TEXT.indexOf(upTo!) + upTo!.length);
    const range = document.createRange();
    range.setStart(a.node, a.offset);
    range.setEnd(b.node, b.offset);
    sel.addRange(range);
  }
  await act(async () => void document.dispatchEvent(new Event("selectionchange")));
};
const chip = () => host.querySelector<HTMLElement>("[data-quote-chip]");

beforeEach(() => {
  host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
  quotes = [];
  places = [];
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  document.getSelection()?.removeAllRanges();
});

it("hands the page the passage as a quote, with the link to its section", async () => {
  await open();
  act(() => commentOn!("The marginal cost of a [second look](https://example.com/second) is nearly zero.", "Why now"));
  expect(quotes).toEqual(["> The marginal cost of a [second look](https://example.com/second) is nearly zero.\n\n[The Cost of Looking › Why now](https://example.com/looking#why-now:~:text=The%20marginal%20cost%20of%20a%20second%20look%20is%20nearly%20zero.)\n\n"]);
});

it("links the article alone for a passage over its first heading, and a heading's words without their marks", async () => {
  await open();
  act(() => commentOn!("Opening words", null));
  act(() => commentOn!("The end.", "What's *next*"));
  expect(quotes).toEqual(["> Opening words\n\n[The Cost of Looking](https://example.com/looking#:~:text=Opening%20words)\n\n", "> The end.\n\n[The Cost of Looking › What's next](https://example.com/looking#whats-next:~:text=The%20end.)\n\n"]);
});

it("opens at the section its link names, that heading flashed", async () => {
  await open("whats-next");
  // Waited for, not timed: with every test file running at once, 80 ms was at times too short.
  for (let i = 0; i < 40 && !host.querySelector(".cm-link-flash"); i++) await act(async () => new Promise((r) => setTimeout(r, 25)));
  expect([...host.querySelectorAll(".cm-link-flash")].map((e) => e.textContent)).toEqual(["## What's *next*"]);
});

it("opens at the passage its link names, in an article with no heading over it; at the section when the words aren't there", async () => {
  await open(undefined, { start: "Opening words,", end: "any heading." });
  await act(async () => new Promise((r) => setTimeout(r, 80)));
  expect([...host.querySelectorAll(".cm-link-flash")].map((e) => e.textContent)).toEqual(["Opening words, before any heading."]);
  act(() => root.unmount());
  root = createRoot(host);
  await open("why-now", { start: "Words that were never there", end: null });
  await act(async () => new Promise((r) => setTimeout(r, 80)));
  expect([...host.querySelectorAll(".cm-link-flash")].map((e) => e.textContent)).toEqual(["## Why now"]);
});

it("opens at its start for a link with a site's own anchor", async () => {
  await open("comments");
  await act(async () => new Promise((r) => setTimeout(r, 80)));
  expect(host.querySelector(".cm-link-flash")).toBeNull();
});

it("on a phone shows a chip while words are selected, which quotes them", async () => {
  await open();
  expect(chip()).toBeNull();
  // From "cost" into the link's words: as drawn, "cost of a second".
  await select("cost", "[second");
  expect(chip()?.textContent).toContain("Post to today");
  // A press on it may drop the selection first: it still quotes what was selected, the link taken whole.
  await select(null);
  await act(async () => chip()!.click());
  expect(quotes).toEqual(["> cost of a [second look](https://example.com/second)\n\n[The Cost of Looking › Why now](https://example.com/looking#why-now:~:text=cost%20of%20a%20second%20look)\n\n"]);
  expect(chip()).toBeNull();
  // Where the chip was is where the page says the quote is posted.
  expect(places).toEqual([{ x: 0, y: 0 }]);
});

it("takes the chip away once nothing is selected, and shows none for a selection outside the article", async () => {
  await open();
  await select("Opening words");
  expect(chip()).not.toBeNull();
  await select(null);
  await act(async () => new Promise((r) => setTimeout(r, 350)));
  expect(chip()).toBeNull();
  // The title over the text isn't the article's text.
  const range = document.createRange();
  range.selectNodeContents(host.querySelector("[data-article-title]")!);
  document.getSelection()!.addRange(range);
  await act(async () => void document.dispatchEvent(new Event("selectionchange")));
  expect(chip()).toBeNull();
});
