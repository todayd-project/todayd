// @vitest-environment jsdom
//
// A note's document over its thread (NoteDoc.tsx, docs/epics/note-threads.md):
// one editor as tall as its text, which the page scrolls, with nothing of
// its own around it; the changes the agent drafted to it are loaded again
// when its file or its suggestions change.

import { act } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, it, vi } from "vitest";

let loads = 0;
/** What the note's file holds, for the next load. */
let content = "## Stay\n\nA ryokan.\n";
let editorProps: Record<string, unknown> = {};
vi.mock("./api", () => ({
  api: {
    readNote: () => Promise.resolve({ file: { content, line_ending: "lf", mtime: 1 }, meta: {}, new: [] }),
    noteChanges: () => Promise.resolve([]),
    noteSeen: () => Promise.resolve(),
  },
  isApiError: () => false,
}));
vi.mock("./Editor", () => ({
  Editor: (props: { viewRef: { current: unknown } }) => {
    editorProps = props;
    props.viewRef.current = { dom: document.createElement("div"), scrollDOM: document.createElement("div") };
    return <div data-editor />;
  },
  loadConflicts: () => {
    loads++;
    return Promise.resolve([]);
  },
}));
const { NoteDoc } = await import("./NoteDoc");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

/** What the document said of itself, each time: whether it has text. */
const filled: boolean[] = [];

async function render(version = 0) {
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  const props = { name: "Kyoto", version, dark: false, sectionView: {} as never, onSectionView: () => {}, onDayLink: () => {}, onFileLink: () => {}, onTakeOutLog: () => Promise.resolve(), onError: () => {}, viewRef: { current: null }, today: "2026-11-21", onFilled: (f: boolean) => void filled.push(f) };
  await act(async () => root.render(<NoteDoc {...props} />));
  const again = (version: number) => act(async () => root.render(<NoteDoc {...props} version={version} />));
  return { host, root, again };
}

describe("a note's document over its thread", () => {
  it("is its editor alone, in flow: the page scrolls it, and it has no fold or width of its own", async () => {
    const { host, root } = await render();
    expect(host.firstElementChild?.hasAttribute("data-editor")).toBe(true);
    expect(host.querySelector("button")).toBeNull();
    expect(editorProps.flow).toBe(true);
    expect(editorProps.note).toBe("Kyoto");
    root.unmount();
  });

  it("says whether it has text, when it loads and as it is written: its comments wait for some (2026-12-01)", async () => {
    filled.length = 0;
    content = "";
    const { root } = await render();
    expect(filled).toEqual([false]);
    // Written in: the editor's view is the mock's, given a document for the change.
    const view = (editorProps.viewRef as { current: Record<string, unknown> }).current;
    const doc = (text: string) => ({ length: text.length, sliceString: (from: number, to: number) => text.slice(from, to), toString: () => text });
    view.state = { doc: doc("K") };
    await act(async () => (editorProps.onChange as () => void)());
    view.state = { doc: doc("  \n") };
    await act(async () => (editorProps.onChange as () => void)());
    expect(filled).toEqual([false, true, false]);
    root.unmount();
    content = "## Stay\n\nA ryokan.\n";
    filled.length = 0;
    const again = await render();
    expect(filled).toEqual([true]);
    again.root.unmount();
  });

  it("loads the agent's drafted changes again when its file or its suggestions change", async () => {
    const { root, again } = await render();
    const before = loads;
    await again(1);
    expect(loads).toBeGreaterThan(before);
    root.unmount();
  });
});
