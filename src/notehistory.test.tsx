// @vitest-environment jsdom
//
// A note's history (NoteHistory.tsx): its earlier versions from the pod,
// the newest shown first, what the document no longer has marked.

import { act } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, it, vi } from "vitest";

const versions = [
  { rev: 30, at: 1_794_000_000, agent: true },
  { rev: 20, at: 1_793_990_000, agent: false },
];
const asked: number[] = [];
let history = { versions, days: 30 };
vi.mock("./api", () => ({
  api: {
    noteHistory: async () => history,
    noteVersion: async (_name: string, rev: number) => {
      asked.push(rev);
      return rev === 30 ? { document: "## Stay\n\n- Booked.\n", gone: [] } : { document: "## Stay\n\n- Not booked.\n", gone: [[3, 3]] };
    },
  },
  isApiError: () => false,
}));
const { NoteHistory } = await import("./NoteHistory");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

async function open() {
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  let closed = 0;
  await act(async () => root.render(<NoteHistory name="Kotor" title="Kotor trip" agentName="Merry" onClose={() => closed++} />));
  await act(async () => {});
  const panel = () => document.querySelector("[role=dialog]") as HTMLElement;
  return { root, panel, closed: () => closed };
}

describe("a note's history", () => {
  it("shows the newest earlier version, says who wrote each, and steps to an older one with what is gone marked", async () => {
    const { root, panel } = await open();
    expect(panel().getAttribute("aria-label")).toBe("History of Kotor trip");
    const options = [...panel().querySelectorAll("option")].map((o) => o.textContent);
    expect(options).toHaveLength(2);
    expect(options[0]).toMatch(/· by Merry$/);
    expect(options[1]).toMatch(/· by me$/);
    expect(panel().querySelector("[data-version]")?.textContent).toContain("- Booked.");
    expect(panel().querySelector("[data-gone]")).toBeNull();
    expect((panel().querySelector("[aria-label=Newer]") as HTMLButtonElement).disabled).toBe(true);
    await act(async () => (panel().querySelector("[aria-label=Older]") as HTMLButtonElement).click());
    await act(async () => {});
    expect(asked).toEqual([30, 20]);
    expect(panel().querySelector("[data-gone]")?.textContent).toBe("- Not booked.");
    expect(panel().textContent).toContain("Marked: changed or taken out since.");
    expect((panel().querySelector("[aria-label=Older]") as HTMLButtonElement).disabled).toBe(true);
    root.unmount();
  });

  it("says so when there is no earlier version, and closes", async () => {
    history = { versions: [], days: 30 };
    const { root, panel, closed } = await open();
    expect(panel().textContent).toContain("No earlier version in the last 30 days");
    expect(panel().querySelector("select")).toBeNull();
    await act(async () => (panel().querySelector("[aria-label=Close]") as HTMLButtonElement).click());
    expect(closed()).toBe(1);
    root.unmount();
  });

  it("opens at the note as it was before a thread's change, and names where a version came from", async () => {
    history = {
      versions: [
        { rev: 30, at: 1_794_000_000, agent: false, from: { kind: "thread", label: "Should the resort go under Stay?", target: "notes/Kotor/threads.md#2026-11-30T12:31" } } as (typeof versions)[0],
        { rev: 20, at: 1_793_990_000, agent: false },
      ],
      days: 30,
    };
    asked.length = 0;
    const host = document.body.appendChild(document.createElement("div"));
    const root = createRoot(host);
    const opened: string[] = [];
    let closed = 0;
    // The thread's link carries the file's rev from before its change (25): the newest version up to it is rev 20.
    await act(async () => root.render(<NoteHistory name="Kotor" title="Kotor trip" before={25} onOpen={(t) => opened.push(t)} onClose={() => closed++} />));
    await act(async () => {});
    const panel = document.querySelectorAll("[role=dialog]");
    const dialog = panel[panel.length - 1] as HTMLElement;
    expect((dialog.querySelector("select") as HTMLSelectElement).value).toBe("1");
    expect(asked.at(-1)).toBe(20);
    expect(dialog.querySelector("[data-from]")).toBeNull();
    // The version after it holds the change: it says which thread, and the thread opens from there.
    await act(async () => (dialog.querySelector("[aria-label=Newer]") as HTMLElement).click());
    await act(async () => {});
    const from = dialog.querySelector("[data-from]") as HTMLElement;
    expect(from.textContent).toBe("From a thread on this note: Should the resort go under Stay?");
    await act(async () => from.querySelector("button")!.click());
    expect(opened).toEqual(["notes/Kotor/threads.md#2026-11-30T12:31"]);
    expect(closed).toBe(1);
    root.unmount();
    history = { versions, days: 30 };
  });
});
