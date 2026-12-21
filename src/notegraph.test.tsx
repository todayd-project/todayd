// @vitest-environment jsdom
//
// The graph of notes (docs/epics/done/topic-indexes.md, TI-7): the nodes and
// edges are read from what the pane has (`graphOf`), a click on a note opens
// it and one on an index shows it in the pane (`trailTo`), the same journal
// draws the same picture, and the pane has the button that opens it.

import { StrictMode, act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Note, NoteIndex, NotesPane } from "./api";

vi.mock("./api", () => ({ api: {}, isApiError: () => false }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const { NoteGraph, graphOf, trailTo } = await import("./NoteGraph");
const { NoteList } = await import("./NoteList");

const note = (name: string, more: Partial<Note> = {}): Note => ({ name, title: name, summary: "", status: "active", color: null, new: 0, ...more });
const index = (name: string, rows: string[], more: Partial<NoteIndex> = {}): NoteIndex => ({ name, title: name, rows, waiting: 0, unread: 0, review: false, ...more });

const notes = [
  note("Kotor trip", { new: 2, oldest: "2020-01-01", color: "blue" }),
  note("Ostia"),
  note("Budget", { title: "Money" }),
  note("Scratch"),
  note("Loose"),
  note("Old trip", { status: "archived" }),
];
const pane: NotesPane = {
  indexes: [
    index("index", ["Travel", "Budget", "Old trip", "Gone"]),
    index("Travel", ["Trips", "Kotor trip", "Scratch"]),
    // In two indexes, and a loop back to Travel.
    index("Trips", ["Kotor trip", "Ostia", "Travel", "Trips"]),
    index("Shelf", []),
  ],
  unsorted: ["Loose", "Shelf"],
};

describe("graphOf", () => {
  const g = graphOf(pane, notes);
  const node = (name: string) => g.nodes.find((n) => n.name === name);
  const edges = g.edges.map((e) => `${e.from} > ${e.to}`);

  it("has a node for each index and note, once, and none for the archived", () => {
    expect(g.nodes.map((n) => n.name).sort()).toEqual(["Budget", "Kotor trip", "Loose", "Ostia", "Scratch", "Shelf", "Travel", "Trips", "index"]);
    expect(node("index")).toMatchObject({ kind: "top", title: "Top" });
    expect(node("Travel")?.kind).toBe("index");
    expect(node("Scratch")?.kind).toBe("note");
    expect(node("Budget")).toMatchObject({ kind: "note", title: "Money" });
  });

  it("has an edge for each row, so a note in two indexes has two and a loop is two edges", () => {
    expect(edges).toEqual(["index > Travel", "index > Budget", "Travel > Trips", "Travel > Kotor trip", "Travel > Scratch", "Trips > Kotor trip", "Trips > Ostia", "Trips > Travel"]);
  });

  it("gives no edge to an archived note, a file that is gone, or an index's link to itself", () => {
    expect(edges.some((e) => /Old trip|Gone|Trips > Trips/.test(e))).toBe(false);
  });

  it("draws a note linking another as a muted edge of its own (epic links, LINK-8), not to an archived note", () => {
    const linked = graphOf({ ...pane, links: [{ from: "Kotor trip", to: "Ostia" }, { from: "Ostia", to: "Old trip" }] }, notes);
    expect(linked.edges.filter((e) => e.kind === "note")).toEqual([{ from: "Kotor trip", to: "Ostia", kind: "note" }]);
    expect(linked.edges.filter((e) => e.kind !== "note").length).toBe(g.edges.length);
  });

  it("leaves what nothing links without an edge", () => {
    expect(edges.some((e) => /Loose|Shelf/.test(e))).toBe(false);
  });

  it("carries a note's colour and its logs waiting", () => {
    expect(node("Kotor trip")).toMatchObject({ color: "blue", waiting: 2, stale: false });
    expect(node("Ostia")).toMatchObject({ waiting: 0, stale: false });
  });
});

describe("trailTo", () => {
  it("is the way down from the top index, and one step for an index the top doesn't reach", () => {
    expect(trailTo(pane, "Travel")).toEqual(["Travel"]);
    expect(trailTo(pane, "Trips")).toEqual(["Travel", "Trips"]);
    expect(trailTo(pane, "Shelf")).toEqual(["Shelf"]);
  });
});

describe("the graph", () => {
  let host: HTMLElement;
  let root: Root;
  let opened: string[];
  let shown: string[];
  let closed: number;

  beforeEach(() => {
    host = document.body.appendChild(document.createElement("div"));
    root = createRoot(host);
    opened = [];
    shown = [];
    closed = 0;
  });
  afterEach(() => {
    act(() => root.unmount());
    host.remove();
  });

  const draw = (more: { pane?: NotesPane; notes?: Note[] } = {}) =>
    act(async () =>
      root.render(<NoteGraph notes={more.notes ?? notes} pane={more.pane ?? pane} active="Ostia" onOpen={(n) => opened.push(n)} onIndex={(n) => shown.push(n)} onClose={() => closed++} />),
    );
  const node = (name: string) => host.querySelector<SVGGElement>(`[data-node="${name}"]`)!;
  // jsdom's events carry no pointerId: one is set on the event.
  const pointer = async (el: Element, type: string, id: number, x: number, y: number) => {
    const e = new MouseEvent(type, { bubbles: true, clientX: x, clientY: y });
    Object.defineProperty(e, "pointerId", { value: id });
    await act(async () => el.dispatchEvent(e));
  };
  /** A press and a lift in one place, as a mouse click or a tap sends them. */
  const tap = async (el: Element) => {
    await pointer(el, "pointerdown", 1, 50, 50);
    await pointer(el, "pointerup", 1, 50, 50);
  };
  const click = (el: Element) => act(async () => el.dispatchEvent(new MouseEvent("click", { bubbles: true })));
  const places = () => [...host.querySelectorAll("[data-node]")].map((n) => `${n.getAttribute("data-node")} ${n.getAttribute("transform")}`);

  it("draws every node and edge, each node at a place of its own", async () => {
    await draw();
    expect(host.querySelectorAll("[data-node]").length).toBe(9);
    expect(host.querySelectorAll("line").length).toBe(8);
    expect(new Set(places().map((p) => p.split(" translate")[1])).size).toBe(9);
    expect(host.textContent).toContain("5 notes · 3 indexes");
  });

  it("draws the same journal the same way each time", async () => {
    await draw();
    const first = places();
    act(() => root.unmount());
    root = createRoot(host);
    await draw();
    expect(places()).toEqual(first);
  });

  it("opens a note on a click, and shows an index in the pane", async () => {
    await draw();
    await tap(node("Kotor trip"));
    await tap(node("Scratch"));
    await tap(node("Trips"));
    await tap(node("index"));
    expect(opened).toEqual(["Kotor trip", "Scratch"]);
    expect(shown).toEqual(["Trips", "index"]);
  });

  it("rings a note with logs waiting, and no other", async () => {
    await draw();
    expect(node("Kotor trip").querySelectorAll("circle").length).toBe(2);
    expect(node("Kotor trip").querySelector("circle")!.getAttribute("class")).toContain("stroke-accent");
    expect(node("Ostia").querySelectorAll("circle").length).toBe(1);
  });

  it("keeps the nodes where they are when only a count changes", async () => {
    await draw();
    const first = places();
    await draw({ notes: notes.map((t) => (t.name === "Ostia" ? { ...t, new: 1 } : t)) });
    expect(places()).toEqual(first);
    expect(node("Ostia").querySelectorAll("circle").length).toBe(2);
  });

  it("takes in a note filed while it is open", async () => {
    await draw();
    await draw({ pane: { ...pane, indexes: pane.indexes.map((i) => (i.name === "Shelf" ? { ...i, rows: ["Loose"] } : i)) } });
    expect(host.querySelectorAll("line").length).toBe(9);
  });

  it("zooms in as two fingers part, and a tap after it still opens", async () => {
    await draw();
    const svg = host.querySelector("svg")!;
    const width = () => Number(svg.getAttribute("viewBox")!.split(" ")[2]);
    // jsdom's events carry no pointerId: the two fingers are told apart by one set on the event.
    const press = async (type: string, id: number, x: number, y: number) => {
      const e = new MouseEvent(type, { bubbles: true, clientX: x, clientY: y });
      Object.defineProperty(e, "pointerId", { value: id });
      await act(async () => svg.dispatchEvent(e));
    };
    const before = width();
    await press("pointerdown", 1, 100, 100);
    await press("pointerdown", 2, 140, 100);
    await press("pointermove", 2, 180, 100);
    expect(width()).toBeCloseTo(before / 2, 5);
    await press("pointerup", 2, 180, 100);
    await press("pointerup", 1, 100, 100);
    await press("pointerdown", 1, 100, 100);
    await press("pointerup", 1, 100, 100);
    await tap(node("Ostia"));
    expect(opened).toEqual(["Ostia"]);
  });

  // The dev build draws under React's StrictMode, which works a layout out twice and keeps one: the
  // drag has to move the one drawn (the developer, 2026-11-15: no drag on the desktop, a drag on the phone's release build).
  it("moves a node dragged, under StrictMode too", async () => {
    await act(async () =>
      root.render(
        <StrictMode>
          <NoteGraph notes={notes} pane={pane} active={null} onOpen={(n) => opened.push(n)} onIndex={(n) => shown.push(n)} onClose={() => {}} />
        </StrictMode>,
      ),
    );
    const before = node("Travel").getAttribute("transform");
    await pointer(node("Travel"), "pointerdown", 1, 100, 100);
    await pointer(node("Travel"), "pointermove", 1, 160, 140);
    await act(async () => new Promise((done) => setTimeout(done, 120)));
    expect(node("Travel").getAttribute("transform")).not.toBe(before);
    await pointer(node("Travel"), "pointerup", 1, 160, 140);
    expect(opened).toEqual([]);
    expect(shown).toEqual([]);
  });

  it("closes by its button", async () => {
    await draw();
    await click(host.querySelector('[aria-label="Close the graph"]')!);
    expect(closed).toBe(1);
  });

  it("says so when there is nothing to draw", async () => {
    await draw({ pane: { indexes: [], unsorted: [] }, notes: [] });
    expect(host.textContent).toContain("No notes yet.");
  });

  it("is opened from the pane, by a button on the pen's line", async () => {
    let asked = 0;
    await act(async () => root.render(<NoteList notes={notes} pane={pane} active={null} onOpen={() => {}} onCreated={() => {}} onError={() => {}} onGraph={() => asked++} />));
    await click(host.querySelector('[aria-label="Show the graph of notes"]')!);
    expect(asked).toBe(1);
    // Inside an index there is none: the graph is the whole journal's.
    await act(async () => root.render(<NoteList notes={notes} pane={pane} trail={["Travel"]} active={null} onOpen={() => {}} onCreated={() => {}} onError={() => {}} onGraph={() => asked++} />));
    expect(host.querySelector('[aria-label="Show the graph of notes"]')).toBeNull();
  });
});
