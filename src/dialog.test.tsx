// @vitest-environment jsdom
//
// The app's own yes-or-no dialog (dialog.tsx): the answer comes from its
// buttons, and Esc or a click outside answers no. And the modal box a click
// outside cancels, asking first when something typed would be lost.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { useState } from "react";
import { ask, Dialogs, Modal, useUnsaved } from "./dialog";

// Tells React this is a test environment, so `act` waits for its updates.
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
const question = { title: "demo.md has problems", message: "Fix them.", ok: "Discard changes", cancel: "Keep editing" };
const button = (label: string) => [...document.querySelectorAll("button")].find((b) => b.textContent === label)!;

beforeEach(() => {
  const host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  act(() => root.render(<Dialogs />));
});

afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

describe("dialog", () => {
  it("shows the question with two buttons, the safe one focused, and answers yes from ok", async () => {
    let answer!: Promise<boolean>;
    act(() => {
      answer = ask(question);
    });
    expect(document.querySelector("h2")?.textContent).toBe("demo.md has problems");
    expect([...document.querySelectorAll("button")].map((b) => b.textContent)).toEqual(["Keep editing", "Discard changes"]);
    expect(document.activeElement).toBe(button("Keep editing"));
    act(() => button("Discard changes").click());
    expect(await answer).toBe(true);
    expect(document.querySelector("h2")).toBeNull();
  });

  it("answers no from cancel, Esc, or a click outside", async () => {
    for (const dismiss of [
      () => button("Keep editing").click(),
      () => window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" })),
      () => document.querySelector(".fixed")!.dispatchEvent(new MouseEvent("mousedown", { bubbles: true })),
    ]) {
      let answer!: Promise<boolean>;
      act(() => {
        answer = ask(question);
      });
      act(dismiss);
      expect(await answer).toBe(false);
    }
  });

  it("keeps Esc from the rest of the app while it is open", () => {
    let reached = false;
    const listener = () => (reached = true);
    window.addEventListener("keydown", listener);
    act(() => void ask(question));
    act(() => window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" })));
    window.removeEventListener("keydown", listener);
    expect(reached).toBe(false);
  });
});

describe("a modal box", () => {
  /** A form inside the modal, with a field that marks itself unsaved once typed in. */
  function Form() {
    const [text, setText] = useState("");
    useUnsaved(text !== "");
    return <input aria-label="name" value={text} onChange={(e) => setText(e.target.value)} />;
  }
  let cancelled: number;
  const show = (busy = false) => act(() => root.render(<><Modal busy={busy} onCancel={() => cancelled++}><div data-panel><Form /></div></Modal><Dialogs /></>));
  const backdrop = () => document.querySelector("[data-panel]")!.parentElement!;
  const press = (el: Element) => act(async () => void el.dispatchEvent(new MouseEvent("mousedown", { bubbles: true })));
  const typeIn = () =>
    act(() => {
      const field = document.querySelector<HTMLInputElement>('input[aria-label="name"]')!;
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(field, "Kotor");
      field.dispatchEvent(new Event("input", { bubbles: true }));
    });

  beforeEach(() => {
    cancelled = 0;
  });

  it("cancels at a click outside when nothing is typed, never at one inside", async () => {
    show();
    await press(document.querySelector("[data-panel]")!);
    expect(cancelled).toBe(0);
    await press(backdrop());
    expect(cancelled).toBe(1);
  });

  it("asks before a click outside throws away what is typed: Keep editing stays, Discard cancels", async () => {
    show();
    typeIn();
    await press(backdrop());
    expect(document.querySelector('[role="alertdialog"] h2')?.textContent).toBe("Discard what you wrote?");
    await act(async () => button("Keep editing").click());
    expect(cancelled).toBe(0);
    await press(backdrop());
    await act(async () => button("Discard").click());
    expect(cancelled).toBe(1);
  });

  it("does nothing at a click outside while it works", async () => {
    show(true);
    await press(backdrop());
    expect(cancelled).toBe(0);
  });
});
