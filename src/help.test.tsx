// @vitest-environment jsdom
//
// The help dialog (Help.tsx): opened from the edit bar's "?", the markdown as
// typed and as shown, the keyboard shortcuts on a computer only, and Esc or
// its X closing it.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";

let phone = false;
vi.mock("./device", () => ({
  get isPhone() {
    return phone;
  },
}));
const { Help, showHelp } = await import("./Help");
const { EditBar } = await import("./EditBar");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
beforeEach(() => {
  root = createRoot(document.body.appendChild(document.createElement("div")));
  act(() => root.render(<Help />));
});
afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

const dialog = () => document.querySelector('[role="dialog"][aria-label="Help"]');
const typed = () => [...document.querySelectorAll('[data-help="markdown"] pre')].map((p) => p.textContent);

describe("the help dialog", () => {
  it("opens from the edit bar's ? and lists the markdown with the shortcuts", () => {
    phone = false;
    const view = new EditorView({ state: EditorState.create({ doc: "" }) });
    const bar = document.body.appendChild(document.createElement("div"));
    const barRoot = createRoot(bar);
    act(() => barRoot.render(<EditBar viewRef={{ current: view }} />));
    expect(dialog()).toBeNull();
    act(() => bar.querySelector<HTMLElement>('[aria-label="Markdown help"]')!.click());
    expect(dialog()).not.toBeNull();
    expect(typed()).toContain("**bold**");
    expect(typed()).toContain("- [ ] to do\n- [x] done");
    expect(document.querySelector('[data-help="shortcuts"]')?.textContent).toContain("Ctrl+Enter");
    act(() => barRoot.unmount());
    view.destroy();
  });

  it("has no keyboard shortcuts on a phone", () => {
    phone = true;
    act(() => showHelp());
    expect(typed()).toContain("# Title");
    expect(document.querySelector('[data-help="shortcuts"]')).toBeNull();
  });

  it("closes with Esc, ahead of the app's own Esc, and with its X", () => {
    phone = false;
    let appSawEsc = false;
    const app = () => (appSawEsc = true);
    window.addEventListener("keydown", app);
    act(() => showHelp());
    act(() => void window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" })));
    expect(dialog()).toBeNull();
    expect(appSawEsc).toBe(false);
    window.removeEventListener("keydown", app);
    act(() => showHelp());
    act(() => document.querySelector<HTMLElement>('[aria-label="Close"]')!.click());
    expect(dialog()).toBeNull();
  });
});
