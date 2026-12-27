// @vitest-environment jsdom
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { secondPress } from "./secondpress";
import { tables } from "./tables";

const views: EditorView[] = [];
beforeEach(() => void vi.useFakeTimers());
afterEach(() => {
  views.splice(0).forEach((v) => v.destroy());
  vi.advanceTimersByTime(60_000);
  vi.useRealTimers();
});

/** A page drawn now, a table at its end. */
function page() {
  const doc = "Beds\n\n| a | b |\n| --- | --- |\n| 1 | 2 |";
  const view = new EditorView({ state: EditorState.create({ doc, extensions: [markdown({ base: markdownLanguage }), tables, secondPress] }), parent: document.body });
  views.push(view);
  return view;
}
const press = (el: Element, x: number, y: number) => el.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true, button: 0, clientX: x, clientY: y }));
const cell = (view: EditorView) => view.dom.querySelector(".cm-table td")!;
const editing = (view: EditorView) => view.dom.querySelector(".cm-table") === null;

it("drops a press where the link was, on the page it has just opened", () => {
  press(document.body, 100, 200);
  vi.advanceTimersByTime(1500);
  const view = page();
  vi.advanceTimersByTime(200);
  press(cell(view), 104, 198);
  expect(editing(view)).toBe(false);
});

it("takes a press elsewhere, one a moment later, and one on a page no press opened", () => {
  press(document.body, 100, 200);
  let view = page();
  press(cell(view), 100, 400);
  expect(editing(view)).toBe(true);

  press(document.body, 100, 200);
  view = page();
  vi.advanceTimersByTime(700);
  press(cell(view), 100, 200);
  expect(editing(view)).toBe(true);

  vi.advanceTimersByTime(10_000);
  view = page();
  press(cell(view), 100, 200);
  expect(editing(view)).toBe(true);
});
