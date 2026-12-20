// @vitest-environment jsdom
//
// A note's title on its page (NoteList.tsx, WF-2 in epics/done/agent-workflows.md):
// a click renames it in place; its file keeps its name, so the title is a field.

import { act } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, it, vi } from "vitest";

const setNoteField = vi.fn(async () => {});
vi.mock("./api", () => ({ api: { setNoteField }, isApiError: () => false }));
const { NoteTitle } = await import("./NoteList");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const type = (input: HTMLInputElement, text: string) => {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, text);
  input.dispatchEvent(new Event("input", { bubbles: true }));
};
const key = (input: HTMLInputElement, key: string) => input.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));

describe("a note's title", () => {
  it("shows its title or its name, and is renamed in place", async () => {
    const host = document.body.appendChild(document.createElement("div"));
    const root = createRoot(host);
    let saved = 0;
    await act(async () => root.render(<NoteTitle name="Product issues" title="" onSaved={() => saved++} onError={() => {}} />));
    expect(host.textContent).toBe("Product issues");
    await act(async () => host.querySelector<HTMLButtonElement>('button[title="Rename"]')!.click());
    const input = host.querySelector<HTMLInputElement>('input[aria-label="The note\'s title"]')!;
    expect(input.value).toBe("Product issues");
    // Escape leaves it as it was.
    await act(async () => key(input, "Escape"));
    expect(setNoteField).not.toHaveBeenCalled();

    await act(async () => host.querySelector<HTMLButtonElement>('button[title="Rename"]')!.click());
    const again = host.querySelector<HTMLInputElement>("input")!;
    await act(async () => type(again, "  Issues   and bugs "));
    await act(async () => key(again, "Enter"));
    expect(setNoteField).toHaveBeenLastCalledWith("Product issues", "title", "Issues and bugs");
    expect(saved).toBe(1);

    // A title shows in the name's place; set back to the file's name, the field goes.
    await act(async () => root.render(<NoteTitle name="Product issues" title="Issues and bugs" onSaved={() => saved++} onError={() => {}} />));
    expect(host.textContent).toBe("Issues and bugs");
    await act(async () => host.querySelector<HTMLButtonElement>('button[title="Rename"]')!.click());
    const back = host.querySelector<HTMLInputElement>("input")!;
    await act(async () => type(back, "Product issues"));
    await act(async () => key(back, "Enter"));
    expect(setNoteField).toHaveBeenLastCalledWith("Product issues", "title", "");
    root.unmount();
  });
});
