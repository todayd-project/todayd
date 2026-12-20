// @vitest-environment jsdom
//
// The line after a merge or a take-out (NoteMerged in NoteList.tsx): what
// changed, and an Undo that says what it undoes.

import { act } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, it, vi } from "vitest";

const set: string[] = [];
vi.mock("./api", () => ({ api: { setNoteField: async (name: string, key: string, value: string) => void set.push(`${name} ${key}=${value}`) }, isApiError: () => false }));
const { NoteMerged } = await import("./NoteList");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

async function line(props: Parameters<typeof NoteMerged>[0]) {
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  await act(async () => root.render(<NoteMerged {...props} />));
  const text = host.textContent;
  const button = host.querySelector("[data-undo]")?.textContent ?? null;
  return { text, button, host, root };
}

describe("a merge's line", () => {
  it("names the one log merged, a link to it, and Undo says it undoes the merge", async () => {
    const opened: string[] = [];
    const { text, button, host, root } = await line({ merged: 1, log: { label: "Osaka in late December", target: "2026-11-07.md#20:11" }, onOpenLog: (t) => opened.push(t), onUndo: () => {} });
    expect(text).toContain("Merged \u201cOsaka in late December\u201d into the document.");
    expect(button).toBe("Undo the merge");
    await act(async () => (host.querySelector("[title='Open the log in its day']") as HTMLElement).click());
    expect(opened).toEqual(["2026-11-07.md#20:11"]);
    root.unmount();
  });

  it("has a Dismiss beside Undo that puts it away", async () => {
    let dismissed = 0;
    const { host, root } = await line({ merged: 2, onUndo: () => {}, onDismiss: () => dismissed++ });
    await act(async () => (host.querySelector("button[aria-label='Dismiss']") as HTMLButtonElement).click());
    expect(dismissed).toBe(1);
    // Last in the notice (its top right), not in the wrapping row with Undo.
    expect(host.querySelector("[role='status']")!.lastElementChild!.getAttribute("aria-label")).toBe("Dismiss");
    root.unmount();
  });

  it("counts several", async () => {
    expect((await line({ merged: 3, onUndo: () => {} })).text).toContain("Merged 3 logs into the document.");
  });

  it("says Undo the take-out after a take-out", async () => {
    expect((await line({ merged: 0, tookOut: true, onUndo: () => {} })).button).toBe("Undo the take-out");
  });

  it("has no Undo when nothing was merged", async () => {
    expect((await line({ merged: 0, leftOut: 1, onUndo: () => {} })).button).toBeNull();
  });
});
