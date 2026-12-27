// @vitest-environment jsdom
//
// The menu by a log for its notes (NoteMenu.tsx, TOP-1 to TOP-3): add the
// log to a note or start one from it; on a "T", open the note or take the
// log out.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Note } from "./api";
import type { NoteMenuAt } from "./NoteMenu";

vi.mock("./api", () => ({ api: {}, isApiError: () => false }));
const { NoteMenu } = await import("./NoteMenu");
const { setOnline } = await import("./online");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const notes: Note[] = [
  { name: "Kotor trip", title: "Kotor trip", summary: "Our family trip", status: "active", color: "teal", new: 0 },
  { name: "Origami 4.5", title: "Origami 4.5", summary: "Origami", status: "active", color: null, new: 2 },
  { name: "Garden", title: "Garden", summary: "Old", status: "archived", color: null, new: 0 },
  { name: "Reading list", title: "Reading list", summary: "", status: "active", color: null, new: 0 },
];

let root: Root;
let done: string[];
beforeEach(() => {
  root = createRoot(document.body.appendChild(document.createElement("div")));
  done = [];
});
afterEach(() => act(() => root.unmount()));

async function show(menu: NoteMenuAt, list: Note[] = notes) {
  await act(async () =>
    root.render(
      <NoteMenu
        menu={menu}
        notes={list}
        onClose={() => done.push("closed")}
        onOpen={(t) => done.push(`open ${t}`)}
        onAdd={(t, label, target) => done.push(`add ${t} ${label} ${target}`)}
        onStart={(label, target) => done.push(`start ${label} ${target}`)}
        onTakeOut={(t, target) => done.push(`out ${t} ${target}`)}
      />,
    ),
  );
}

const items = () => [...document.querySelectorAll<HTMLButtonElement>("[role=menuitem]")];
const item = (text: string) => items().find((b) => b.textContent?.includes(text))!;
/** The rows of the notes the log is in, under the box: how it is in each, and the row's words. */
const inIt = () => [...document.querySelectorAll<HTMLElement>("[data-in-note]")].map((r) => `${r.dataset.inNote}: ${r.textContent}`);

describe("the notes menu by a log", () => {
  it("keeps a thread out of routing, or lets it be routed again (TOP-11)", async () => {
    let off = false;
    const routing = { off, toggle: () => (off = !off) };
    await show({ kind: "entry", target: "2026-11-07.md#15:02", label: "latest issues", at: { x: 10, y: 10 }, inNotes: [], routing });
    await act(async () => item("Don't route this thread").click());
    expect(off).toBe(true);
    expect(done).toEqual(["closed"]);
    await show({ kind: "entry", target: "2026-11-07.md#15:02", label: "latest issues", at: { x: 10, y: 10 }, inNotes: [], routing: { off: true, toggle: () => (off = false) } });
    await act(async () => item("Route this thread again").click());
    expect(off).toBe(false);
  });

  it("adds the log to an active note, one it is in already not offered, or starts one", async () => {
    await show({ kind: "entry", target: "2026-11-07.md#11:02", label: "plugins", at: { x: 10, y: 10 }, inNotes: ["Origami 4.5"] });
    // A note that links it is a row of its own, ticked; the others by name, a tap adding the log (2026-12-06).
    expect(inIt()).toEqual(["linked: Origami 4.5"]);
    expect(items().map((b) => b.textContent)).toEqual(["Kotor trip", "Reading list", "Start a note from this…"]);
    expect(item("Kotor").getAttribute("aria-label")).toBe("Add to Kotor trip");
    // The menu stays open and the note's row says it is done (2026-12-06: it closed, and read as nothing done).
    await act(async () => item("Kotor").click());
    expect(done).toEqual(["add Kotor trip plugins 2026-11-07.md#11:02"]);
    expect(item("Kotor").textContent).toBe("Kotor tripAdded");
    await act(async () => item("Start a note").click());
    expect(done.at(-1)).toBe("start plugins 2026-11-07.md#11:02");
  });

  it("on a T, names the note, opens it or takes the log out", async () => {
    await show({ kind: "dot", note: "Kotor trip", color: "teal", target: "2026-11-07.md#13:45", at: { x: 10, y: 10 } });
    expect(document.body.textContent).toContain("Kotor trip");
    await act(async () => item("take it out").click());
    expect(done).toEqual(["closed", "out Kotor trip 2026-11-07.md#13:45"]);
    await act(async () => item("Open").click());
    expect(done.at(-1)).toBe("open Kotor trip");
  });

  it("routes the log as it opens, then offers the notes it didn't go to (2026-11-09)", async () => {
    let answer!: (r: { added: string[]; already: string[]; updated: string[] }) => void;
    let routed = 0;
    const render = (menu: NoteMenuAt) =>
      act(async () =>
        root.render(
          <NoteMenu
            menu={menu}
            notes={notes}
            onClose={() => done.push("closed")}
            onOpen={() => {}}
            onAdd={(t) => done.push(`add ${t}`)}
            onStart={() => {}}
            onTakeOut={() => {}}
            onRoute={(target) => {
              routed++;
              done.push(`route ${target}`);
              return new Promise((resolve) => (answer = resolve));
            }}
          />,
        ),
      );
    const menu: NoteMenuAt = { kind: "entry", target: "2026-11-07.md#16:58", label: "tweet", at: { x: 10, y: 10 }, inNotes: [] };
    await render(menu);
    // Asked at once; my own picks are there while it looks (2026-12-06: they waited for it until then).
    expect(done).toEqual(["route 2026-11-07.md#16:58"]);
    expect(document.querySelector("[role=status]")?.textContent).toBe("Finding its notes…");
    // Seen as at work: a row with the turning circle, not a muted label (the developer, 2026-12-06).
    expect(!!document.querySelector("[role=status][data-looking] .animate-spin")).toBe(true);
    expect(items().map((b) => b.textContent)).toEqual(["Kotor trip", "Origami 4.5", "Reading list", "Start a note from this…"]);
    // Drawn again (the app re-renders): not asked twice.
    await render({ ...menu });
    expect(routed).toBe(1);
    await act(async () => answer({ added: ["Origami 4.5"], already: [], updated: [] }));
    // Where it went is a row above the list, and the line that said it was looking is gone.
    expect(document.querySelector("[role=status]")).toBeNull();
    expect(inIt()).toEqual(["added: Origami 4.5"]);
    expect(items().map((b) => b.textContent)).toEqual(["Kotor trip", "Reading list", "Start a note from this…"]);
    await act(async () => item("Kotor").click());
    expect(done.slice(1)).toEqual(["add Kotor trip"]);
  });

  it("opens a note named in what routing found, to merge at once (2026-11-10)", async () => {
    await act(async () =>
      root.render(
        <NoteMenu
          menu={{ kind: "entry", target: "2026-11-07.md#16:58", label: "tweet", at: { x: 10, y: 10 }, inNotes: [] }}
          notes={notes}
          onClose={() => done.push("closed")}
          onOpen={(t) => done.push(`open ${t}`)}
          onAdd={() => {}}
          onStart={() => {}}
          onTakeOut={() => {}}
          onRoute={() => Promise.resolve({ added: ["Origami 4.5"], already: ["Kotor trip"], updated: [] })}
        />,
      ),
    );
    expect(inIt()).toEqual(["added: Origami 4.5", "linked: Kotor trip"]);
    const named = [...document.querySelectorAll<HTMLButtonElement>("[data-in-note] button[title='Open the note']")];
    expect(named.map((b) => b.textContent)).toEqual(["Origami 4.5", "Kotor trip"]);
    await act(async () => named[0].click());
    expect(done).toEqual(["closed", "open Origami 4.5"]);
  });

  it("says when no note fits, and doesn't route a thread kept out of routing", async () => {
    let routed = 0;
    const render = (menu: NoteMenuAt) =>
      act(async () =>
        root.render(
          <NoteMenu
            menu={menu}
            notes={notes}
            onClose={() => {}}
            onOpen={() => {}}
            onAdd={() => {}}
            onStart={() => {}}
            onTakeOut={() => {}}
            onRoute={() => {
              routed++;
              return Promise.resolve({ added: [], already: [], updated: [] });
            }}
          />,
        ),
      );
    await render({ kind: "entry", target: "2026-11-07.md#16:58", label: "tweet", at: { x: 10, y: 10 }, inNotes: [] });
    expect(document.querySelector("[role=status]")?.textContent).toBe("No note fits.");
    expect(items().map((b) => b.textContent)).toContain("Kotor trip");
    await act(async () => root.render(<></>));
    await render({ kind: "entry", target: "2026-11-07.md#15:02", label: "issues", at: { x: 10, y: 10 }, inNotes: [], routing: { off: true, toggle: () => {} } });
    expect(routed).toBe(1);
    expect(document.body.textContent).toContain("Routing is off for this thread.");
    expect(items().map((b) => b.textContent)).toContain("Route this thread again");
  });

  it("offline, routes once back online and says so, the picks there meanwhile (2026-11-10)", async () => {
    setOnline(false);
    let routed = 0;
    await act(async () =>
      root.render(
        <NoteMenu
          menu={{ kind: "entry", target: "2026-11-10.md#17:57", label: "popup", at: { x: 10, y: 10 }, inNotes: [] }}
          notes={notes}
          onClose={() => {}}
          onOpen={() => {}}
          onAdd={() => {}}
          onStart={() => {}}
          onTakeOut={() => {}}
          onRoute={() => {
            routed++;
            return Promise.resolve({ added: ["Kotor trip"], already: [], updated: [] });
          }}
        />,
      ),
    );
    expect(routed).toBe(0);
    expect(document.querySelector("[role=status]")?.textContent).toBe("Offline: its notes are found once back online.");
    expect(items().map((b) => b.textContent)).toContain("Origami 4.5");
    await act(async () => setOnline(true));
    expect(routed).toBe(1);
    expect(inIt()).toEqual(["added: Kotor trip"]);
  });

  it("takes the agent's pick back from the menu, and offers the note again", async () => {
    const undone: string[] = [];
    await act(async () =>
      root.render(
        <NoteMenu
          menu={{ kind: "entry", target: "2026-11-07.md#11:02", label: "resort", at: { x: 10, y: 10 }, inNotes: [] }}
          notes={notes}
          onClose={() => done.push("closed")}
          onOpen={() => {}}
          onAdd={() => {}}
          onStart={() => {}}
          onTakeOut={() => {}}
          onUndoAdd={async (t, target) => void undone.push(`${t} ${target}`)}
          onRoute={async () => ({ added: ["Kotor trip"], already: [], updated: [] })}
        />,
      ),
    );
    expect(inIt()).toEqual(["added: Kotor tripUndo"]);
    await act(async () => document.querySelector<HTMLButtonElement>("[data-undo-add]")!.click());
    expect(undone).toEqual(["Kotor trip 2026-11-07.md#11:02"]);
    // The menu stays, the note mine to pick again.
    expect(done).toEqual([]);
    expect(document.querySelector("[data-undo-add]")).toBeNull();
    expect(item("Kotor").textContent).toBe("Kotor trip");
    expect(item("Kotor").disabled).toBe(false);
  });

  it("says a note is being added to until it is, and offers it again when that fails", async () => {
    let settle: { ok: () => void; fail: () => void };
    const menu: NoteMenuAt = { kind: "entry", target: "2026-11-07.md#11:02", label: "plugins", at: { x: 10, y: 10 }, inNotes: [] };
    const render = () =>
      act(async () =>
        root.render(
          <NoteMenu menu={menu} notes={notes} onClose={() => done.push("closed")} onOpen={() => {}} onAdd={() => new Promise<void>((ok, fail) => (settle = { ok, fail }))} onStart={() => {}} onTakeOut={() => {}} />,
        ),
      );
    await render();
    await act(async () => item("Kotor").click());
    expect(item("Kotor").textContent).toBe("Kotor tripAdding…");
    expect(item("Kotor").disabled).toBe(true);
    await act(async () => settle.fail());
    expect(item("Kotor").textContent).toBe("Kotor trip");
    await act(async () => item("Kotor").click());
    await act(async () => settle.ok());
    expect(item("Kotor").textContent).toBe("Kotor tripAdded");
    expect(done).toEqual([]);
  });

  it("opens a note the log is in: one I just added it to, and one found by its name (2026-12-27)", async () => {
    const many: Note[] = Array.from({ length: 12 }, (_, n) => ({ name: `Note ${n}`, title: `Note ${n}`, summary: "", status: "active", color: null, new: 0, updated: "2026-01-01" }));
    await act(async () =>
      root.render(
        <NoteMenu menu={{ kind: "entry", target: "2026-11-07.md#11:02", label: "plugins", at: { x: 10, y: 10 }, inNotes: ["Note 11"] }} notes={many} onClose={() => done.push("closed")} onOpen={(t) => done.push(`open ${t}`)} onAdd={(t) => done.push(`add ${t}`)} onStart={() => {}} onTakeOut={() => {}} />,
      ),
    );
    await act(async () => item("Note 0").click());
    expect(done).toEqual(["add Note 0"]);
    await act(async () => item("Note 0").click());
    expect(done).toEqual(["add Note 0", "closed", "open Note 0"]);
    const box = document.querySelector<HTMLInputElement>('input[aria-label="Find a note by its title"]')!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(box, "note 11");
      box.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await act(async () => item("Note 11").click());
    expect(done.slice(3)).toEqual(["closed", "open Note 11"]);
  });

  it("offers a note however many logs wait in its New", async () => {
    // Epic proposals: until it, a note with five waiting was greyed, "full".
    const many = notes.map((t) => (t.name === "Origami 4.5" ? { ...t, new: 9 } : t));
    await act(async () =>
      root.render(
        <NoteMenu menu={{ kind: "entry", target: "2026-11-07.md#11:02", label: "plugins", at: { x: 10, y: 10 }, inNotes: [] }} notes={many} onClose={() => {}} onOpen={() => {}} onAdd={(t) => done.push(`add ${t}`)} onStart={() => {}} onTakeOut={() => {}} />,
      ),
    );
    expect(item("Origami").textContent).toBe("Origami 4.5");
    expect(item("Origami").disabled).toBe(false);
  });

  it("closes on Escape", async () => {
    await show({ kind: "dot", note: "Kotor trip", color: "teal", target: "2026-11-07.md#13:45", at: { x: 10, y: 10 } });
    await act(async () => document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" })));
    expect(done).toEqual(["closed"]);
  });

  it("with many notes, lists those changed last and finds another by its title (one kind of note)", async () => {
    const many: Note[] = Array.from({ length: 40 }, (_, n) => ({ name: `Note ${n}`, title: `Note ${n}`, summary: "", status: "active", color: null, new: 0, updated: n === 33 ? "2026-11-27" : "2026-01-01" }));
    await show({ kind: "entry", target: "2026-11-07.md#11:02", label: "plugins", at: { x: 10, y: 10 }, inNotes: [] }, many);
    const adds = () => items().map((b) => b.textContent).filter((t) => t!.startsWith("Note "));
    // The first few, the one changed last on top; the rest are a line and a box.
    expect(adds().length).toBe(8);
    expect(adds()[0]).toBe("Note 33");
    const box = document.querySelector<HTMLInputElement>('input[aria-label="Find a note by its title"]')!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(box, "note 17");
      box.dispatchEvent(new Event("input", { bubbles: true }));
    });
    expect(box.placeholder).toBe("Find among 40 notes");
    expect(adds()).toEqual(["Note 17"]);
    // Enter in the box adds to the first one found.
    await act(async () => box.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })));
    expect(done).toEqual(["add Note 17 plugins 2026-11-07.md#11:02"]);
    expect(adds()).toEqual(["Note 17Added"]);
  });
});
