// @vitest-environment jsdom
//
// A tap on a link on a phone (links.ts): a finger is not a pointer. A tap a
// little off the words, or on the icon after them, missed the link and put
// the cursor in it, and its line turned into the link as written (the
// developer, from the phone, 2026-12-11: "when I tap it shows the full link
// text", "to click the link icon correctly … I often end up tapping the
// text area"). The empty rest of the line still doesn't open it
// (2026-12-09). jsdom has no layout: the place and the boxes are given.

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, expect, it, vi } from "vitest";

const opened: string[] = [];
vi.mock("./api", () => ({ isApiError: () => false, api: { dayLink: () => Promise.resolve(null), openLink: (target: string) => (opened.push(target), Promise.resolve()) } }));
vi.mock("./device", async (actual) => ({ ...(await actual<typeof import("./device")>()), isPhone: true }));
const { linkClicks } = await import("./links");
const { markdown, markdownLanguage } = await import("@codemirror/lang-markdown");
const { ensureSyntaxTree } = await import("@codemirror/language");

const doc = "See [the note](https://a.example)";
let view: EditorView;
afterEach(() => {
  view.destroy();
  vi.restoreAllMocks();
  opened.length = 0;
});

/** A day on a phone, read (not focused), its link's words drawn from x=30 to x=100 on a line from y=40 to y=59. */
function reading() {
  view = new EditorView({ state: EditorState.create({ doc, extensions: [markdown({ base: markdownLanguage }), linkClicks(() => {}, () => {})] }), parent: document.body });
  ensureSyntaxTree(view.state, doc.length, 1000);
  const box = { left: 30, right: 100, top: 40, bottom: 59, width: 70, height: 19 };
  vi.spyOn(document, "createRange").mockReturnValue({ setStart() {}, setEnd() {}, getClientRects: () => [box] } as unknown as Range);
}
const tap = async (x: number, y: number, pos: number) => {
  vi.spyOn(view, "posAtCoords").mockReturnValue(pos);
  opened.length = 0;
  view.contentDOM.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true, button: 0, clientX: x, clientY: y }));
  // Opening asks Rust first whether the link is a day's: a few turns.
  await new Promise((r) => setTimeout(r, 10));
  return [...opened];
};

it("opens the link for a tap a little off its words, in the gap between two lines too", async () => {
  reading();
  expect(await tap(106, 65, doc.indexOf("]"))).toEqual(["https://a.example"]);
});

it("leaves the rest of the line to the cursor", async () => {
  reading();
  expect(await tap(250, 50, doc.indexOf("]"))).toEqual([]);
  expect(await tap(60, 80, doc.indexOf("the"))).toEqual([]);
});

it("opens the link for a tap on the icon after it, where the nearest place is the link's end", async () => {
  reading();
  // The icon as markup.ts draws it after the link, from x=104 to x=117; the tap's place is the line's end.
  const icon = document.createElement("span");
  icon.className = "cm-link-kind";
  icon.getBoundingClientRect = () => ({ left: 104, right: 117, top: 43, bottom: 56, width: 13, height: 13 }) as DOMRect;
  view.contentDOM.querySelector(".cm-line")!.append(icon);
  vi.spyOn(view, "posAtDOM").mockImplementation((node) => (node === icon ? doc.length : 0));
  expect(await tap(122, 50, doc.length)).toEqual(["https://a.example"]);
  // Past the icon and its slack: the line's end, to write on at.
  expect(await tap(140, 50, doc.length)).toEqual([]);
});

it("places the cursor while I am writing, as before", async () => {
  reading();
  view.contentDOM.focus();
  expect(view.hasFocus).toBe(true);
  expect(await tap(60, 50, doc.indexOf("the"))).toEqual([]);
});
