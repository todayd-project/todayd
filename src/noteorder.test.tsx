// @vitest-environment jsdom
//
// Notes put in order by hand, in the index the pane shows (the top one
// here): a handle on each active note's row, dragged
// to where it should go, or moved a place with the arrow keys (the
// developer, 2026-11-10; up and down arrows before, 2026-11-08). On a phone
// the handles show only while "Reorder" is on.

import { act } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Note } from "./api";

vi.mock("./api", () => ({ api: {}, isApiError: () => false }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// jsdom lays nothing out: rows 40px tall, pointer capture a no-op, and
// every box 800px tall. With jsdom's empty boxes the list's bottom was at 0,
// so a pointer at y 196 was past it: the drag scrolled the list a step each
// frame, and under a full run's load enough frames came for a row more.
Object.defineProperty(HTMLElement.prototype, "offsetHeight", { configurable: true, get: () => 40 });
HTMLElement.prototype.getBoundingClientRect = () => DOMRect.fromRect({ x: 0, y: 0, width: 300, height: 800 });
HTMLElement.prototype.setPointerCapture = () => {};

const note = (name: string, status: Note["status"] = "active"): Note => ({ name, title: name, summary: name, status, color: null, new: 0 });
const notes = [note("Kotor"), note("Issues"), note("Ideas"), note("X posts"), note("Old", "archived")];

async function show(onMove: (name: string, to: number) => void) {
  const { NoteList } = await import("./NoteList");
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  const pane = { indexes: [{ name: "index", title: "index", rows: notes.map((t) => t.name), waiting: 0, unread: 0, review: false }], unsorted: [] };
  await act(async () => root.render(<NoteList notes={notes} pane={pane} active={null} onOpen={() => {}} onCreated={() => {}} onError={() => {}} onMove={(index, name, to) => index === "index" && onMove(name, to)} />));
  const handle = (name: string) => host.querySelector<HTMLButtonElement>(`[aria-label^="Move ${name}:"]`);
  const order = () => [...host.querySelectorAll("[data-note-row] [data-row]")].map((r) => r.textContent);
  return { host, root, handle, order };
}

const pointer = (type: string, y: number) => new PointerEvent(type, { bubbles: true, clientY: y, pointerId: 1, pointerType: "touch", button: 0 });

afterEach(() => {
  document.body.innerHTML = "";
  vi.resetModules();
});

describe("the notes' order on the desktop", () => {
  it("drags a note by its handle to where it is dropped, shown at once", async () => {
    const moved: string[] = [];
    const { root, handle, order } = await show((name, to) => moved.push(`${name} ${to}`));
    // Kotor, from the top, dragged down past two rows (2.4 rows of 40px).
    await act(async () => void handle("Kotor")!.dispatchEvent(pointer("pointerdown", 100)));
    await act(async () => void handle("Kotor")!.dispatchEvent(pointer("pointermove", 196)));
    await act(async () => void handle("Kotor")!.dispatchEvent(pointer("pointerup", 196)));
    expect(moved).toEqual(["Kotor 2"]);
    expect(order()).toEqual(["Issues", "Ideas", "Kotor", "X posts"]);
    // Dropped where it was: nothing moves.
    await act(async () => void handle("Issues")!.dispatchEvent(pointer("pointerdown", 100)));
    await act(async () => void handle("Issues")!.dispatchEvent(pointer("pointerup", 110)));
    expect(moved).toEqual(["Kotor 2"]);
    root.unmount();
  });

  it("moves a note a place with the arrow keys, none past an end; archived ones have no handle", async () => {
    const moved: string[] = [];
    const { root, handle } = await show((name, to) => moved.push(`${name} ${to}`));
    const key = (name: string, k: string) => act(async () => void handle(name)!.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true })));
    await key("Kotor", "ArrowUp");
    await key("X posts", "ArrowDown");
    await key("Issues", "ArrowUp");
    expect(moved).toEqual(["Issues 0"]);
    expect(handle("Old")).toBeNull();
    root.unmount();
  });
});

describe("the notes' order on a phone", () => {
  it("shows the handles only while Reorder is on", async () => {
    vi.doMock("./device", async (original) => ({ ...(await original<typeof import("./device")>()), isPhone: true }));
    const { host, root, handle } = await show(() => {});
    expect(handle("Kotor")).toBeNull();
    const reorder = () => host.querySelector<HTMLButtonElement>('button[title="Reorder"]')!;
    // At the top, on the line with the filter and the "+": seen without scrolling to the list's end.
    expect(reorder().parentElement!.querySelector('[aria-label="Make a note"]')).not.toBeNull();
    await act(async () => reorder().click());
    expect(handle("Kotor")).not.toBeNull();
    expect(reorder().textContent).toBe("Done");
    await act(async () => reorder().click());
    expect(handle("Kotor")).toBeNull();
    root.unmount();
  });
});
