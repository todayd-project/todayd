// @vitest-environment jsdom
//
// Recent, over the Notes pane's top index (docs/epics/proposals.md, BL-4 and
// BL-5): the notes by what last changed what they know, and a note's
// proposed logs kept or dropped in its row. The order and the reasons
// are Rust's (core/src/proposals.rs): here the pane is given what Rust
// would answer.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Note, NotesPane, RecentNote } from "./api";

vi.mock("./api", () => ({ api: {}, isApiError: () => false }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const { NoteList } = await import("./NoteList");

const pad = (n: number) => String(n).padStart(2, "0");
/** `days` before today, as `YYYY-MM-DD`, on this device's clock as the pane reads it. */
function day(days: number): string {
  const d = new Date();
  d.setDate(d.getDate() - days);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

const note = (name: string): Note => ({ name, title: name, summary: "", status: "active", color: null, new: 0 });
const recent = (name: string, why: RecentNote["why"], days: number, threads: string[] = []): RecentNote => ({
  name,
  title: name,
  color: "blue",
  at: `${day(days)} 09:10`,
  why,
  new: 0,
  proposals: threads.map((t, i) => ({ thread: `${day(1)}.md#${t}`, note: name, words: `Thread ${t}`, line: i === 0 ? "adds how long the starter rests" : "", proposed: `${day(0)} 00:05` })),
});

const names = ["Sourdough", "Issues and bugs", "Hiking trails", "Feature ideas", "Kotor trip", "Garden Ideas", "Old one", "Older still", "Checked late", "Kept late"];
const notes = names.map(note);
const pane: NotesPane = { indexes: [{ name: "index", title: "index", rows: ["Folder", ...names], waiting: 0, unread: 0, review: false }, { name: "Folder", title: "Folder", rows: [], waiting: 0, unread: 0, review: false }], unsorted: [] };
const list: RecentNote[] = [
  recent("Sourdough", "check", 0, ["07:56", "07:30"]),
  recent("Issues and bugs", "changed", 0),
  recent("Hiking trails", "comment", 1),
  // Two logs I put there with →N: counted as the agent's are.
  { ...recent("Feature ideas", "log", 1), new: 2 },
  recent("Kotor trip", "changed", 40),
  recent("Garden Ideas", "changed", 41),
  recent("Old one", "changed", 50),
  recent("Older still", "changed", 60),
  // Past the six, with a proposal to check: it shows all the same.
  recent("Checked late", "check", 5, ["10:07"]),
  // And one with a log I kept myself.
  { ...recent("Kept late", "log", 6), new: 1 },
];

let host: HTMLElement;
let root: Root;
let did: string[];
let trail: string[];

let folded = false;
const show = (given: RecentNote[] = list) =>
  act(async () =>
    root.render(
      <NoteList
        notes={notes}
        pane={pane}
        trail={trail}
        onTrail={(next) => {
          trail = next;
          void show(given);
        }}
        active="Issues and bugs"
        onOpen={(name) => did.push(`open ${name}`)}
        onCreated={() => {}}
        onError={(e) => {
          throw e;
        }}
        recent={given}
        recentFolded={folded}
        onFoldRecent={() => {
          folded = !folded;
          did.push(folded ? "fold" : "unfold");
          void show(given);
        }}
      />,
    ),
  );

const rowsOf = () => [...host.querySelectorAll<HTMLElement>("[data-recent-row]")];
const row = (name: string) => host.querySelector<HTMLElement>(`[data-recent-row="${name}"]`)!;
const click = (el: Element) => act(async () => void (el as HTMLElement).click());
const button = (within: ParentNode, text: string) => [...within.querySelectorAll("button")].find((b) => b.textContent === text)!;

beforeEach(() => {
  host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
  did = [];
  trail = [];
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

describe("Recent, over the top index", () => {
  it("lists six notes as given, by their titles, and those to check past them", async () => {
    await show();
    expect(rowsOf().map((r) => r.dataset.recentRow)).toEqual(["Sourdough", "Issues and bugs", "Hiking trails", "Feature ideas", "Kotor trip", "Garden Ideas", "Checked late", "Kept late"]);
    // The number its page says in "New · 2": the agent's suggestions and the logs I kept alike.
    expect([row("Sourdough").textContent, row("Feature ideas").textContent, row("Checked late").textContent]).toEqual(["Sourdough2 new", "Feature ideas2 new", "Checked late1 new"]);
    // The others have their day alone: what happened on it is the tooltip, not words to read down the list.
    expect([row("Issues and bugs").textContent, row("Hiking trails").textContent]).toEqual(["Issues and bugstoday", "Hiking trailsyesterday"]);
    expect(row("Kotor trip").textContent).toMatch(/^Kotor trip[A-Z][a-z]{2} \d{1,2}$/);
    expect([row("Issues and bugs").title, row("Hiking trails").title]).toEqual(["edited today", "comment yesterday"]);
    expect(row("Kotor trip").title).toMatch(/^edited [A-Z][a-z]{2} \d{1,2}$/);
    // No icon for the indexes it is in: Recent isn't one.
    expect(row("Sourdough").querySelector("[data-also-in]")).toBeNull();
    // The open note's row is marked, as in the list under it; a click opens a note.
    expect(row("Issues and bugs").className).toContain("bg-accent/20");
    await click(row("Hiking trails"));
    // One with logs to check opens the same way: they wait on its page, nothing unfolds here.
    await click(row("Sourdough"));
    expect(did).toEqual(["open Hiking trails", "open Sourdough"]);
    expect(host.querySelector("[data-proposal]")).toBeNull();
    // "more" shows the rest, "less" folds them again.
    await click(button(host, "more"));
    expect(rowsOf().length).toBe(10);
    await click(button(host, "less"));
    expect(rowsOf().length).toBe(8);
    // The index's own rows are under it, as they were.
    expect([...host.querySelectorAll("[data-note-row]")].length).toBe(11);
  });

  it("folds to its heading and unfolds, the fold the app's to keep", async () => {
    folded = false;
    await show();
    const heading = () => button(host, "Recent");
    expect(heading().getAttribute("aria-expanded")).toBe("true");
    await click(heading());
    // Its heading alone: no rows, no "more".
    expect(did).toEqual(["fold"]);
    expect(rowsOf().length).toBe(0);
    expect(host.querySelector("[data-recent]")!.textContent).toBe("Recent");
    expect(heading().getAttribute("aria-expanded")).toBe("false");
    // The index under it is as it was.
    expect([...host.querySelectorAll("[data-note-row]")].length).toBe(11);
    await click(heading());
    expect(rowsOf().length).toBe(8);
    folded = false;
  });

  it("shows nothing with nothing recent, and stays out of an index's list", async () => {
    await show([]);
    expect(host.querySelector("[data-recent]")).toBeNull();
    trail = ["Folder"];
    await show();
    expect(host.querySelector("[data-recent]")).toBeNull();
  });
});
