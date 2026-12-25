// @vitest-environment jsdom
//
// Note indexes in the Notes pane (docs/epics/done/topic-indexes.md): the pane
// draws the top index, an index's row drills in and Back follows the way I
// came (TI-2), what the top index doesn't lead to is under Unsorted (TI-1),
// an index's row counts the notes below it with logs waiting, the filter
// finds a note by its title whatever index holds it (TI-6), and a note's
// header files it by a checklist (TI-3). The reckoning itself (rows,
// Unsorted, counts) is Rust's, tested in core/src/indexes.rs: here the pane
// is given what Rust would answer.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Note, NoteIndex, NotesPane } from "./api";

const calls: string[] = [];
vi.mock("./api", () => ({
  api: {
    fileInIndex: (index: string, name: string, filed: boolean) => {
      calls.push(`${filed ? "file" : "take"} ${name} ${index}`);
      return Promise.resolve(true);
    },
    createNote: (title: string) => Promise.resolve(title),
    createIndex: (title: string, within: string) => {
      calls.push(`index ${title} in ${within}`);
      return Promise.resolve(title);
    },
  },
  isApiError: () => false,
}));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const { NoteList, NoteFiled, titleMatches, firstNoteShown, otherWays } = await import("./NoteList");

const note = (name: string, more: Partial<Note> = {}): Note => ({ name, title: name, summary: "", status: "active", color: null, new: 0, ...more });
const index = (name: string, rows: string[], more: Partial<NoteIndex> = {}): NoteIndex => ({ name, title: name, rows, waiting: 0, unread: 0, review: false, ...more });

const notes = [note("Kotor trip", { new: 2 }), note("Ostia"), note("Budget"), note("올해 가고 싶은 식당"), note("Loose"), note("Old trip", { status: "archived" })];
const pane: NotesPane = {
  indexes: [
    index("index", ["Travel", "Budget", "Old trip", "Gone"]),
    index("Travel", ["Trips", "Kotor trip", "올해 가고 싶은 식당"], { waiting: 1, oldest: "2020-01-01" }),
    index("Trips", ["Kotor trip", "Ostia", "Travel"], { waiting: 1, review: true }),
    index("Shelf", []),
  ],
  unsorted: ["Loose", "Shelf"],
};

let host: HTMLElement;
let root: Root;
let trail: string[];
let opened: string[];

const show = (more: { pane?: NotesPane; notes?: Note[] } = {}) =>
  act(async () =>
    root.render(
      <NoteList
        notes={more.notes ?? notes}
        pane={more.pane ?? pane}
        trail={trail}
        onTrail={(next) => {
          trail = next;
          void show(more);
        }}
        active={null}
        onOpen={(name) => opened.push(name)}
        onCreated={(name) => calls.push(`made ${name}`)}
        onChanged={() => calls.push("changed")}
        onError={(e) => {
          throw e;
        }}
      />,
    ),
  );

/** The rows of the list shown, top to bottom, by their titles. */
const rows = (within: ParentNode = host) => [...within.querySelectorAll("[data-row]")].map((r) => r.querySelector(".truncate")!.textContent);
const rowOf = (title: string) => [...host.querySelectorAll<HTMLButtonElement>("[data-row]")].find((r) => r.querySelector(".truncate")!.textContent === title)!;
const click = (el: Element) => act(async () => void (el as HTMLElement).click());

async function type(text: string) {
  const input = host.querySelector<HTMLInputElement>('input[aria-label="Find a note by its title"]')!;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, text);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
  return input;
}

beforeEach(() => {
  host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
  trail = [];
  opened = [];
  calls.length = 0;
});

afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

describe("the pane is the top index (TI-1)", () => {
  it("draws its rows in the file's order, then Unsorted, then Archived; an archived or missing file is no row", async () => {
    await show();
    expect(rows(host.querySelector("[data-unsorted]")!)).toEqual(["Loose", "Shelf"]);
    expect(rows()).toEqual(["Travel", "Budget", "Loose", "Shelf"]);
    expect(host.textContent).toContain("Unsorted · 2");
    expect(host.textContent).toContain("Archived · 1");
    // The archived one is under its fold, whatever index holds it.
    await click([...host.querySelectorAll("button")].find((b) => b.textContent?.startsWith("Archived"))!);
    expect(rows()).toContain("Old trip");
  });

  it("shows a journal with no top index as Unsorted alone, and files it all at a press", async () => {
    await show({ pane: { indexes: [], unsorted: ["Budget", "Kotor trip"] } });
    expect(rows()).toEqual(["Budget", "Kotor trip"]);
    await click([...host.querySelectorAll("button")].find((b) => b.textContent === "Add all")!);
    expect(calls).toEqual(["file Budget index", "file Kotor trip index", "changed"]);
  });
});

describe("an index, and drilling into it (TI-2)", () => {
  it("goes three levels down and back the way I came, a loop included", async () => {
    await show();
    await click(rowOf("Travel"));
    expect(trail).toEqual(["Travel"]);
    expect(rows()).toEqual(["Trips", "Kotor trip", "올해 가고 싶은 식당"]);
    expect(host.textContent).not.toContain("Unsorted");
    await click(rowOf("Trips"));
    // Trips links Travel back: its row is there, and going in starts the way over.
    expect(rows()).toEqual(["Kotor trip", "Ostia", "Travel"]);
    await click(rowOf("Travel"));
    expect(trail).toEqual(["Travel"]);
    await click(rowOf("Trips"));
    expect(trail).toEqual(["Travel", "Trips"]);
    await click(host.querySelector('[aria-label="Back from Trips"]')!);
    expect(trail).toEqual(["Travel"]);
    // The house on the back row goes to the top from any depth; the top itself has none.
    await click(rowOf("Trips"));
    await click(host.querySelector('[aria-label="Go to the top index"]')!);
    expect(trail).toEqual([]);
    expect(host.querySelector('[aria-label="Go to the top index"]')).toBeNull();
    await click(rowOf("Travel"));
    await click(host.querySelector('[aria-label="Back from Travel"]')!);
    expect(rows()).toEqual(["Travel", "Budget", "Loose", "Shelf"]);
  });

  it("opens a note from an index and stays on that index", async () => {
    trail = ["Travel"];
    await show();
    await click(rowOf("Kotor trip"));
    expect(opened).toEqual(["Kotor trip"]);
    expect(trail).toEqual(["Travel"]);
    expect(rows()[0]).toBe("Trips");
  });

  it("says a note's proposed logs as a muted count, and nothing on an index's row", async () => {
    await show();
    // Epic proposals: a log in New is no debt. Until it, a dot on the index (in the warning colour for a stale log).
    expect(rowOf("Travel").querySelector("[aria-label*=waiting]")).toBeNull();
    await click(rowOf("Travel"));
    const count = rowOf("Kotor trip").querySelector('[aria-label="2 logs proposed, not merged"]')!;
    expect(count.textContent).toBe("2");
    expect(count.className).toContain("text-muted");
  });

  it("falls back to the top when the index shown is gone, and marks one with changes to review", async () => {
    trail = ["Travel", "Deleted"];
    await show();
    expect(rows()[0]).toBe("Trips");
    // Trips has a sync's changes waiting: said on its row, and the mark opens it as a note.
    await click(host.querySelector('[aria-label="Trips has changes to review: open it as text"]')!);
    expect(opened).toEqual(["Trips"]);
    // The index shown opens as a note too.
    await click(host.querySelector('[aria-label="Open Travel as text"]')!);
    expect(opened).toEqual(["Trips", "Travel"]);
  });

  it("makes a note or an index in the index shown", async () => {
    trail = ["Travel"];
    await show();
    await click(host.querySelector('[aria-label="New index"]')!);
    const name = () => document.querySelector<HTMLInputElement>('[role="dialog"] input')!;
    const typeName = (text: string) =>
      act(async () => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(name(), text);
        name().dispatchEvent(new Event("input", { bubbles: true }));
      });
    expect(document.querySelector('[role="dialog"]')!.getAttribute("aria-label")).toBe("New index");
    await typeName("Jadran");
    await click([...document.querySelectorAll("button")].find((b) => b.textContent === "Create")!);
    expect(calls).toEqual(["index Jadran in Travel", "changed"]);
    calls.length = 0;
    // It says what it makes, not an icon alone.
    expect(host.querySelector('[aria-label="Make a note"]')!.textContent).toBe("Note");
    await click(host.querySelector('[aria-label="Make a note"]')!);
    expect(host.querySelector('[aria-label="Make a note"]')!.getAttribute("title")).toBe("New note in Travel");
    await typeName("Budva");
    await click([...document.querySelectorAll("button")].find((b) => b.textContent === "Create")!);
    await act(async () => {});
    expect(calls).toEqual(["file Budva Travel", "made Budva"]);
  });
});

describe("where else a row is filed", () => {
  const alsoOf = (title: string) => rowOf(title).querySelector<HTMLElement>("[data-also-in]");

  it("gives every other index holding it, by the shortest way down from the top", () => {
    expect(otherWays(pane, "Kotor trip", "Travel")).toEqual([{ index: "Trips", way: ["Travel", "Trips"] }]);
    expect(otherWays(pane, "Kotor trip", "Trips")).toEqual([{ index: "Travel", way: ["Travel"] }]);
    expect(otherWays(pane, "Travel", "Trips")).toEqual([{ index: "index", way: ["Top"] }]);
    expect(otherWays(pane, "Budget", "index")).toEqual([]);
    // An index the top doesn't lead to is named alone.
    const loose: NotesPane = { indexes: [index("index", ["Budget"]), index("Shelf", ["Budget"])], unsorted: ["Shelf"] };
    expect(otherWays(loose, "Budget", "index")).toEqual([{ index: "Shelf", way: ["Shelf"] }]);
  });

  it("marks only a row that is in another index too, and spells the ways out at a click without opening the row", async () => {
    await show();
    expect(alsoOf("Budget")).toBeNull();
    expect(alsoOf("Travel")).not.toBeNull();
    await click(rowOf("Travel"));
    expect(alsoOf("올해 가고 싶은 식당")).toBeNull();
    expect(host.querySelector("[data-also]")).toBeNull();
    await click(alsoOf("Kotor trip")!);
    expect(opened).toEqual([]);
    expect(host.querySelector("[data-also]")!.textContent).toBe("Also in Travel › Trips");
    expect(alsoOf("Kotor trip")!.getAttribute("aria-expanded")).toBe("true");
    // A second click folds it.
    await click(alsoOf("Kotor trip")!);
    expect(host.querySelector("[data-also]")).toBeNull();
  });

  it("shows the other index in the pane at a click on its way, the line closing", async () => {
    await show();
    await click(rowOf("Travel"));
    await click(alsoOf("Kotor trip")!);
    await click(host.querySelector("[data-also] button")!);
    expect(trail).toEqual(["Travel", "Trips"]);
    expect(host.querySelector("[data-also]")).toBeNull();
    // From Trips, Travel is also at the top: its way there empties the trail.
    await click(alsoOf("Travel")!);
    expect(host.querySelector("[data-also]")!.textContent).toBe("Also in Top");
    await click(host.querySelector("[data-also] button")!);
    expect(trail).toEqual([]);
  });

  it("has no mark on the filter's rows, which say their indexes already", async () => {
    await show();
    await type("kotor");
    expect(alsoOf("Kotor trip")).toBeNull();
  });
});

describe("a note by its name (TI-6)", () => {
  it("matches every word, in any case and order", () => {
    expect(titleMatches("Kotor trip", "kot")).toBe(true);
    expect(titleMatches("Kotor trip", "TRIP kotor")).toBe(true);
    expect(titleMatches("Kotor trip", "kotor ostia")).toBe(false);
    expect(titleMatches("올해 가고 싶은 식당", "식당")).toBe(true);
  });

  it("narrows the pane to the titles that match, over every index, and puts it back when emptied", async () => {
    trail = ["Travel"];
    await show();
    await type("tri");
    // The index first, then the notes, the archived last; each says the indexes it is in.
    expect(rows()).toEqual(["Trips", "Kotor trip", "Old trip"]);
    expect(rowOf("Kotor trip").textContent).toContain("Travel, Trips");
    expect(rowOf("Old trip").className).toContain("opacity-60");
    // One three levels down, one in Unsorted, a Korean title by part of it.
    await type("ostia");
    expect(rows()).toEqual(["Ostia"]);
    await type("loo");
    expect(rows()).toEqual(["Loose"]);
    await type("식당");
    expect(rows()).toEqual(["올해 가고 싶은 식당"]);
    await type("zzz");
    expect(rows()).toEqual([]);
    expect(host.querySelector("[data-found]")!.textContent).toBe("No note by that name.");
    // Emptied: the index it showed before.
    await type("");
    expect(rows()).toEqual(["Trips", "Kotor trip", "올해 가고 싶은 식당"]);
  });

  it("opens the first match at Enter, an index by drilling in, and clears at Escape", async () => {
    await show();
    const key = (input: HTMLInputElement, k: string) => act(async () => void input.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true })));
    await key(await type("kot"), "Enter");
    expect(opened).toEqual(["Kotor trip"]);
    const input = await type("trips");
    await key(input, "Enter");
    expect(trail).toEqual(["Trips"]);
    expect(input.value).toBe("");
    await key(await type("bud"), "Escape");
    expect(rows()).toEqual(["Kotor trip", "Ostia", "Travel"]);
  });
});

describe("filing a note from its header (TI-3)", () => {
  const filed = (name: string) => act(async () => root.render(<NoteFiled name={name} pane={pane} onChanged={() => calls.push("changed")} onError={(e) => { throw e; }} />));
  const boxes = () => [...host.querySelectorAll<HTMLInputElement>('[role="group"] input')].map((b) => `${b.parentElement!.textContent}${b.checked ? " ✓" : ""}`);

  it("says the indexes it is in and adds it to one or takes it out", async () => {
    await filed("Kotor trip");
    expect(host.textContent).toBe("In Travel · Trips");
    await click(host.querySelector("[data-filed] button")!);
    // As the pane has them: Trips under Travel, a step in; Shelf, which nothing leads to, last.
    expect(boxes()).toEqual(["Top", "Travel ✓", "Trips ✓", "Shelf"]);
    expect([...host.querySelectorAll<HTMLElement>('[role="group"] label')].map((l) => l.dataset.depth)).toEqual(["0", "0", "1", "0"]);
    const box = (title: string) => [...host.querySelectorAll<HTMLInputElement>('[role="group"] input')].find((b) => b.parentElement!.textContent === title)!;
    await click(box("Top"));
    await click(box("Travel"));
    expect(calls).toEqual(["file Kotor trip index", "changed", "take Kotor trip Travel", "changed"]);
  });

  it("makes a new index at the top from the list's end, with the note in it", async () => {
    await filed("Loose");
    await click(host.querySelector("[data-filed] button")!);
    await click([...host.querySelectorAll("button")].find((b) => b.textContent === "New index")!);
    const input = host.querySelector<HTMLInputElement>('input[aria-label="The new index\'s name"]')!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, "  Reading ");
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await act(async () => void input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })));
    expect(calls).toEqual(["index Reading in index", "file Loose Reading", "changed"]);
    // The field is gone, the way to another back.
    expect(host.querySelector('input[aria-label="The new index\'s name"]')).toBeNull();
  });

  it("says Unsorted for one in none, and leaves an index out of its own list", async () => {
    await filed("Loose");
    expect(host.textContent).toBe("Unsorted");
    await filed("Travel");
    expect(host.textContent).toBe("In Top · Trips");
    await click(host.querySelector("[data-filed] button")!);
    expect(boxes()).toEqual(["Top ✓", "Trips ✓", "Shelf"]);
  });
});

describe("finding an index in a long checklist", () => {
  const names = ["Albums", "Books", "Chess club", "Cycling", "Field trips", "Instruments", "Life", "Lists", "Roman ruins"];
  const long: NotesPane = { indexes: [index("index", ["Agents", "Life"]), index("Life", ["Books"]), ...names.filter((n) => n !== "Life").map((n) => index(n, []))], unsorted: [] };
  const filed = (pane: NotesPane) => act(async () => root.render(<NoteFiled name="Loose" pane={pane} onChanged={() => calls.push("changed")} onError={(e) => { throw e; }} />));
  const rows = () => [...host.querySelectorAll<HTMLElement>('[role="group"] label')].map((l) => `${l.dataset.depth} ${l.textContent}`);
  const field = () => host.querySelector<HTMLInputElement>('input[aria-label="Find an index"]');
  const type = (text: string) =>
    act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(field()!, text);
      field()!.dispatchEvent(new Event("input", { bubbles: true }));
    });

  it("has no field over a list its box shows whole", async () => {
    await filed(pane);
    await click(host.querySelector("[data-filed] button")!);
    expect(field()).toBeNull();
  });

  it("lists what the words match under the indexes that lead to it, and Enter files the note in the first match", async () => {
    await filed(long);
    await click(host.querySelector("[data-filed] button")!);
    expect(rows()).toHaveLength(10);
    expect(rows()).toContain("1 Books");
    // Books is in Life: Life is shown over it, though it doesn't match, and Enter passes it by.
    await type("oo");
    expect(rows()).toEqual(["0 Life", "1 Books"]);
    expect([...host.querySelectorAll('[role="group"] label span')].map((s) => s.className.includes("text-muted"))).toEqual([true, false]);
    await act(async () => void field()!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })));
    expect(calls).toEqual(["file Loose Books", "changed"]);
    calls.length = 0;
    await type("RUINS oma");
    expect(rows()).toEqual(["0 Roman ruins"]);
    await act(async () => void field()!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })));
    expect(calls).toEqual(["file Loose Roman ruins", "changed"]);
    // Nothing by those words: said, and a new index starts with them as its name.
    await type("Reading");
    expect(rows()).toEqual([]);
    expect(host.textContent).toContain("No index by that name");
    await click([...host.querySelectorAll("button")].find((b) => b.textContent === "New index")!);
    expect(host.querySelector<HTMLInputElement>('input[aria-label="The new index\'s name"]')!.value).toBe("Reading");
    // Esc closes the list, and it opens again whole.
    await act(async () => void field()!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
    expect(host.querySelector('[role="group"]')).toBeNull();
    await click(host.querySelector("[data-filed] button")!);
    expect(rows()).toHaveLength(10);
  });
});

describe("the note a click on the Notes tab opens", () => {
  it("is the first the pane lists in the index it shows, not the first of the journal's files", () => {
    // The top index: its first row is an index, so the first note after it.
    expect(firstNoteShown(notes, pane, [])).toBe("Budget");
    // Drilled in: that index's first note.
    expect(firstNoteShown(notes, pane, ["Travel"])).toBe("Kotor trip");
    expect(firstNoteShown(notes, pane, ["Travel", "Trips"])).toBe("Kotor trip");
    // An index that is gone from the trail: the top one again.
    expect(firstNoteShown(notes, pane, ["Deleted"])).toBe("Budget");
  });

  it("is the first under Unsorted when the top index lists no note, and none where the pane lists none", () => {
    expect(firstNoteShown(notes, { indexes: [index("index", ["Shelf", "Old trip"]), index("Shelf", [])], unsorted: ["Loose"] }, [])).toBe("Loose");
    expect(firstNoteShown(notes, pane, ["Shelf"])).toBeNull();
    expect(firstNoteShown(notes, { indexes: [], unsorted: [] }, [])).toBeNull();
  });

  it("is Recent's first at the top index while Recent is unfolded, an archived one passed over", () => {
    expect(firstNoteShown(notes, pane, [], ["Old trip", "Kotor trip", "Budget"])).toBe("Kotor trip");
    // Folded, Recent passes none: the index's first again.
    expect(firstNoteShown(notes, pane, [], [])).toBe("Budget");
    // Drilled into an index, Recent isn't shown: that index's first.
    expect(firstNoteShown(notes, pane, ["Travel"], ["Budget"])).toBe("Kotor trip");
  });
});
