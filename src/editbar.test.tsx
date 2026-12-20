// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { history } from "@codemirror/commands";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { EditBar } from "./EditBar";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root | null = null;
let box: HTMLElement;
const views: EditorView[] = [];

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  box?.remove();
  views.splice(0).forEach((view) => view.destroy());
});

function setup(doc: string, anchor: number, head: number) {
  const view = new EditorView({
    state: EditorState.create({ doc, selection: { anchor, head }, extensions: [history(), markdown({ base: markdownLanguage })] }),
  });
  views.push(view);
  return { current: view };
}

function show(viewRef: { current: EditorView }, onNewEntry?: () => void, onAddPhoto?: (from: "gallery" | "camera" | "files") => void) {
  box = document.body.appendChild(document.createElement("div"));
  root = createRoot(box);
  act(() => root!.render(<EditBar viewRef={viewRef} onNewEntry={onNewEntry} onAddPhoto={onAddPhoto} />));
}

const tool = (label: string) => box.querySelector<HTMLElement>(`[aria-label="${label}"]`)!;
const click = (el: HTMLElement) => act(() => el.click());

describe("EditBar", () => {
  it("runs a style on the selection", () => {
    const viewRef = setup("one two", 0, 3);
    show(viewRef);
    click(tool("Bold"));
    expect(viewRef.current.state.doc.toString()).toBe("**one** two");
  });

  it("inserts a table", () => {
    const viewRef = setup("", 0, 0);
    show(viewRef);
    click(tool("Table"));
    expect(viewRef.current.state.doc.toString()).toBe("|  |  |\n| --- | --- |\n|  |  |");
  });

  it("undoes", () => {
    const viewRef = setup("one", 3, 3);
    show(viewRef);
    viewRef.current.dispatch({ changes: { from: 3, insert: "!" }, userEvent: "input" });
    click(tool("Undo"));
    expect(viewRef.current.state.doc.toString()).toBe("one");
  });

  it("keeps the focus in the note: a press on it is cancelled", () => {
    show(setup("", 0, 0));
    const press = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    act(() => void tool("Bold").dispatchEvent(press));
    expect(press.defaultPrevented).toBe(true);
  });

  it("offers photos only when asked to; the camera only on a phone", () => {
    show(setup("", 0, 0));
    expect(tool("Add a photo")).toBeNull();
    act(() => root!.unmount());
    box.remove();
    const onAddPhoto = vi.fn();
    show(setup("", 0, 0), undefined, onAddPhoto);
    expect(tool("Add a photo").title).toBe("Add images or a file for the agent");
    expect(tool("Take a photo")).toBeNull();
    // One button for all of them on the desktop; the phone has one for files.
    expect(tool("Add a file")).toBeNull();
    click(tool("Add a photo"));
    expect(onAddPhoto.mock.calls).toEqual([["gallery"]]);
  });

  it("offers a new entry only when there is one to start", () => {
    show(setup("", 0, 0));
    expect(tool("New entry")).toBeNull();
    act(() => root!.unmount());
    box.remove();
    const onNewEntry = vi.fn();
    show(setup("", 0, 0), onNewEntry);
    click(tool("New entry"));
    expect(onNewEntry).toHaveBeenCalledOnce();
  });
});
