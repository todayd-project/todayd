// @vitest-environment jsdom
//
// A long press in the middle of an article on a phone took the page back to
// the article's start (the developer, 2026-12-10): Android focuses the text
// during the press, the keyboard comes up, and the window's resize scrolled
// the cursor's line into view, the cursor of a text never typed in being at
// its start. An article asks for no keyboard, and a text that is only read
// follows no cursor.

import { act } from "react";
import { createRoot } from "react-dom/client";
import type { EditorView } from "@codemirror/view";
import { expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: () => Promise.resolve([]), convertFileSrc: (path: string) => path, Channel: class {} }));
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => {}), emit: () => Promise.resolve() }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: () => ({ onDragDropEvent: () => Promise.resolve(() => {}) }) }));
let ios = false;
vi.mock("./device", async (actual) => ({
  ...(await actual<typeof import("./device")>()),
  isPhone: true,
  get isIOS() {
    return ios;
  },
}));
const { Editor } = await import("./Editor");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// jsdom lays nothing out: the editor's measuring gets empty rectangles (as in pastday.test.ts).
for (const proto of [Range.prototype, Element.prototype] as unknown as { getClientRects?: () => unknown; getBoundingClientRect?: () => unknown }[]) {
  proto.getClientRects ??= () => ({ length: 0, item: () => null, [Symbol.iterator]: [][Symbol.iterator] });
  proto.getBoundingClientRect ??= () => ({ top: 0, bottom: 0, left: 0, right: 0, width: 0, height: 0 });
}

/** An editor on a phone, focused as a long press leaves it; then the keyboard comes up. What it dispatched at the resize. */
async function keyboardUp(article: string | undefined, cursorTop?: number): Promise<{ view: EditorView; dispatched: number; done: () => void }> {
  const viewRef = { current: null as EditorView | null };
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  await act(async () =>
    root.render(
      <Editor
        date={article ? "" : "2026-12-10"}
        article={article}
        flow={article !== undefined}
        frozen={article !== undefined}
        file={{ content: "<!-- entry 09:12 -->\nOne **bold** word.\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\nThree.\n", line_ending: "lf", mtime: 1 }}
        noRefresh={[]}
        dayStart={() => 0}
        cursorAtEnd={false}
        autoFocus={false}
        sectionView={{} as never}
        onSectionView={() => {}}
        dark={false}
        viewRef={viewRef}
        onChange={() => {}}
        onError={() => {}}
      />,
    ),
  );
  const view = viewRef.current!;
  view.contentDOM.focus();
  expect(view.hasFocus).toBe(true);
  if (cursorTop !== undefined) vi.spyOn(view, "coordsAtPos").mockReturnValue({ left: 0, right: 0, top: cursorTop, bottom: cursorTop + 20 });
  const dispatch = vi.spyOn(view, "dispatch");
  // The keyboard: the same width, much less height.
  (window as { innerHeight: number }).innerHeight -= 300;
  window.dispatchEvent(new Event("resize"));
  const dispatched = dispatch.mock.calls.length;
  dispatch.mockRestore();
  (window as { innerHeight: number }).innerHeight += 300;
  return { view, dispatched, done: () => root.unmount() };
}

it("asks for no keyboard in an article, and doesn't go to the cursor when the window resizes", async () => {
  const { view, dispatched, done } = await keyboardUp("An essay");
  expect(view.contentDOM.getAttribute("inputmode")).toBe("none");
  expect(dispatched).toBe(0);
  done();
});

it("still keeps the line being typed in sight on a day", async () => {
  const { view, dispatched, done } = await keyboardUp(undefined);
  expect(view.contentDOM.getAttribute("inputmode")).toBeNull();
  expect(dispatched).toBe(1);
  done();
});

it("stays where I am when the cursor is somewhere else: a long press in a text never tapped in (2026-12-26)", async () => {
  // Above what is on the screen, on it (under where the keyboard comes up), and below it.
  for (const [top, follows] of [[-1500, 0], [window.innerHeight - 100, 1], [window.innerHeight + 900, 0]]) {
    const { dispatched, done } = await keyboardUp(undefined, top);
    expect(dispatched).toBe(follows);
    done();
  }
});

/** What a tap in the bold line and then in the table leaves drawn: the text as shown, and the grids. */
async function tapped(article: string | undefined): Promise<{ text: string; grids: number }> {
  const { view, done } = await keyboardUp(article);
  const doc = view.state.doc.toString();
  view.dispatch({ selection: { anchor: doc.indexOf("bold") + 2 }, userEvent: "select.pointer" });
  const text = view.contentDOM.textContent ?? "";
  view.dispatch({ selection: { anchor: doc.indexOf("| 1") + 2 }, userEvent: "select.pointer" });
  const grids = view.contentDOM.querySelectorAll(".cm-table").length;
  done();
  return { text, grids };
}

it("keeps an article drawn where it is tapped: no `**`, and a table stays a grid", async () => {
  // The developer, 2026-12-10: a press mid-article "showed md markups like ** **".
  const { text, grids } = await tapped("An essay");
  expect(text).toContain("One bold word.");
  expect(text).not.toContain("**");
  expect(grids).toBe(1);
});

it("still shows the markdown of the line being written on a day", async () => {
  const { text, grids } = await tapped(undefined);
  expect(text).toContain("One **bold** word.");
  expect(grids).toBe(0);
});

it("ends the editing as Android's keyboard closes, and leaves that to an iPhone, whose keyboard also hides for an attached one", async () => {
  for (const [on, stays] of [[false, false], [true, true]]) {
    ios = on;
    const { view, done } = await keyboardUp(undefined);
    // keyboardUp gave the height back; the window says so.
    window.dispatchEvent(new Event("resize"));
    expect(view.hasFocus).toBe(stays);
    done();
  }
  ios = false;
});
