// @vitest-environment jsdom
//
// Conflicts from a sync (SYNC-5), drawn where they are: found by their
// kept lines from their entry's marker, accepted as an editor change, and
// shown at the top when the day no longer has those lines.

import { history, undo } from "@codemirror/commands";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import type { PendingConflict } from "./api";
import { accept, conflicts, offScreen, place, reject, setConflicts } from "./conflicts";
import { dayLog, entries, fileDate, journalDate } from "./entries";
import { sectionDay, sections } from "./sections";

const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((v) => v.destroy()));

function open(doc: string, pending: PendingConflict[], resolved: PendingConflict[] = []): EditorView {
  const state = EditorState.create({ doc, extensions: [history(), conflicts((_, p) => void resolved.push(p))] });
  const view = new EditorView({ state, parent: document.body });
  views.push(view);
  view.dispatch({ effects: setConflicts.of(pending) });
  return view;
}

const conflict = (block: string, kept: string, other: string): PendingConflict => ({
  path: ".todayd/conflicts/20261025T101503-laptop.json",
  device: "laptop",
  at: "2026-10-25T10:15:03Z",
  conflict: { block, base: "start\n", kept, other },
});

const DAY = "<!-- entry 09:00 -->\nstart, desk\n<!-- entry 10:00 edited 10:20 -->\nstart, desk\nmore\n";

describe("conflicts", () => {
  it("are found from their entry's marker, whatever its edit stamp", () => {
    const c = conflict("<!-- entry 10:00 edited 10:05 -->", "start, desk\n", "start, laptop\n");
    const [placed] = place(EditorState.create({ doc: DAY }).doc, [c]);
    // The second entry's line, not the first's.
    expect(placed.from).toBe(DAY.indexOf("start, desk", DAY.indexOf("10:00")));
  });

  it("in a note are found from their heading, a line each section has", () => {
    const note = "## Priya\n\n**Things to do next week**\n\n## Diego\n\n**Things to do next week**\n";
    const c = conflict("## Diego", "\n**Things to do next week**", "");
    const [placed] = place(EditorState.create({ doc: note }).doc, [c]);
    expect(placed.from).toBe(note.lastIndexOf("\n**Things to do"));
  });

  it("with no block, left out of the file when empty, are found anywhere", () => {
    // The agent's drafted change to a note, 2026-12-03: `block.startsWith` threw on it.
    const c = { ...conflict("", "start, desk\n", "start, laptop\n"), conflict: { base: "start\n", kept: "start, desk\n", other: "start, laptop\n" } } as unknown as PendingConflict;
    const [placed] = place(EditorState.create({ doc: DAY }).doc, [c]);
    expect(placed.from).toBe(DAY.indexOf("start, desk"));
  });

  it("are drawn as a diff with the other side's lines", () => {
    const view = open(DAY, [conflict("<!-- entry 09:00 -->", "start, desk\n", "start, laptop\n")]);
    expect(view.dom.querySelectorAll(".cm-conflict-kept")).toHaveLength(1);
    // Under the red lines: what they are, and their button.
    expect(view.dom.querySelector(".cm-conflict-kept-head")!.textContent).toBe("In the day now" + "Keep this");
    // The green lines, with theirs.
    const widget = view.dom.querySelector(".cm-conflict")!;
    expect(widget.querySelector(".cm-conflict-other")!.textContent).toBe("start, laptop");
    expect([...widget.querySelectorAll("button")].map((b) => b.textContent)).toEqual(["Use this"]);
    expect(widget.querySelector(".cm-conflict-head")!.textContent).toMatch(/^From laptop at .*Use this$/);
  });

  it("from this computer say so", () => {
    const view = open(DAY, [{ ...conflict("<!-- entry 09:00 -->", "start, desk\n", "start, laptop\n"), fromHere: true }]);
    expect(view.dom.querySelector(".cm-conflict .cm-conflict-head")!.textContent).toMatch(/^From this computer at /);
  });

  it("put the other side's lines in on accept, as an undoable change", () => {
    const resolved: PendingConflict[] = [];
    const c = conflict("<!-- entry 09:00 -->", "start, desk\n", "start, laptop\r\n");
    const view = open(DAY, [c], resolved);
    expect(accept(view, c)).toBe(true);
    expect(view.state.doc.toString()).toBe(DAY.replace("start, desk", "start, laptop"));
    expect(resolved).toEqual([c]);
    undo(view);
    expect(view.state.doc.toString()).toBe(DAY);
  });

  it("are accepted for the lines just above an entry's header, which the editor guards", () => {
    const c = conflict("<!-- entry 09:00 -->", "start, desk\n", "start, laptop\n");
    const day = { date: journalDate(new Date(), 0), today: true, dayStart: () => 0 };
    const state = EditorState.create({ doc: DAY, extensions: [history(), entries, dayLog(day), conflicts(() => {})] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    view.dispatch({ effects: setConflicts.of([c]) });
    expect(accept(view, c)).toBe(true);
    // Stamped as an edit, as any change to an entry is.
    expect(view.state.doc.toString()).toMatch(/^<!-- entry 09:00 edited [\d:]+ -->\nstart, laptop\n<!-- entry 10:00 edited 10:20 -->\n/);
  });

  it("leave the day alone on reject", () => {
    const resolved: PendingConflict[] = [];
    const c = conflict("", "more\n", "less\n");
    const view = open(DAY, [c], resolved);
    reject(view, c);
    expect(view.state.doc.toString()).toBe(DAY);
    expect(resolved).toEqual([c]);
  });

  it("whose lines changed since are shown at the top, to dismiss", () => {
    const c = conflict("<!-- entry 09:00 -->", "start, typed over\n", "start, laptop\n");
    const view = open(DAY, [c]);
    expect(view.dom.querySelectorAll(".cm-conflict-kept")).toHaveLength(0);
    const buttons = [...view.dom.querySelectorAll(".cm-conflict button")].map((b) => b.textContent);
    expect(buttons).toEqual(["Dismiss"]);
    expect(view.dom.querySelector(".cm-conflict-kept-head")).toBeNull();
    expect(accept(view, c)).toBe(false);
  });

  describe("the agent's suggested edits (AGT-7)", () => {
    const suggestion = (kept: string, other: string): PendingConflict => ({
      ...conflict("<!-- entry 09:00 -->", kept, other),
      device: "Juno",
      by: "a1",
    });

    it("show my text and its own, to approve or reject", () => {
      const view = open(DAY, [suggestion("start, desk\n", "start, tidied\n")]);
      expect(view.dom.querySelector(".cm-conflict-kept-head")!.textContent).toBe("Your text" + "Reject");
      const widget = view.dom.querySelector(".cm-conflict")!;
      expect(widget.querySelector(".cm-conflict-head")!.textContent).toBe("Juno suggests" + "Approve");
      expect(widget.querySelector(".cm-conflict-by")!.textContent).toBe("Juno suggests");
      expect(widget.querySelector(".cm-conflict-other")!.textContent).toBe("start, tidied");
    });

    it("change my text in place on approve, as an undoable change", () => {
      const resolved: PendingConflict[] = [];
      const c = suggestion("start, desk\n", "start, tidied\n");
      const view = open(DAY, [c], resolved);
      (view.dom.querySelector(".cm-conflict button") as HTMLButtonElement).click();
      expect(view.state.doc.toString()).toBe(DAY.replace("start, desk", "start, tidied"));
      expect(resolved).toEqual([c]);
      undo(view);
      expect(view.state.doc.toString()).toBe(DAY);
    });

    it("leave my text as it is on reject", () => {
      const resolved: PendingConflict[] = [];
      const c = suggestion("start, desk\n", "start, tidied\n");
      const view = open(DAY, [c], resolved);
      (view.dom.querySelector(".cm-conflict-kept-head button") as HTMLButtonElement).click();
      expect(view.state.doc.toString()).toBe(DAY);
      expect(resolved).toEqual([c]);
    });

    it("for lines since changed, can only be dismissed", () => {
      const view = open(DAY, [suggestion("start, typed over\n", "start, tidied\n")]);
      expect(view.dom.querySelector(".cm-conflict-head")!.textContent).toBe("Juno's suggestion, for lines since changed" + "Dismiss");
    });
  });
});

describe("the agent's suggestion to delete", () => {
  const thread = "<!-- entry 08:00 -->\nstreaming test\n<!-- reply 08:01 by a1 -->\nGo ahead.\n\n";
  const day = `${thread}<!-- entry 09:00 -->\n// delete it\n`;
  const deletion = (kept: string): PendingConflict => ({ ...conflict(kept.split("\n")[0], kept, ""), device: "Iris", by: "a1" });

  it("asks one question under what it takes, and Delete takes it, markers and all", () => {
    const resolved: PendingConflict[] = [];
    const view = open(day, [deletion(thread)], resolved);
    const box = view.dom.querySelector(".cm-conflict-delete");
    expect(box?.textContent).toBe("Iris suggests deleting this entry and its replyDeleteKeep");
    expect(view.dom.querySelectorAll(".cm-conflict-kept").length).toBeGreaterThan(0);
    (box!.querySelector(".cm-conflict-confirm") as HTMLButtonElement).click();
    expect(view.state.doc.toString()).toBe("<!-- entry 09:00 -->\n// delete it\n");
    expect(resolved).toHaveLength(1);
    undo(view);
    expect(view.state.doc.toString()).toBe(day);
  });

  it("Keep leaves the day as it is", () => {
    const resolved: PendingConflict[] = [];
    const reply = "<!-- reply 08:01 by a1 -->\nGo ahead.\n\n";
    const view = open(day, [deletion(reply)], resolved);
    const box = view.dom.querySelector(".cm-conflict-delete");
    expect(box?.textContent).toContain("deleting this reply");
    (box!.querySelectorAll("button")[1] as HTMLButtonElement).click();
    expect(view.state.doc.toString()).toBe(day);
    expect(resolved).toHaveLength(1);
  });
});

describe("the agent asking to forget a fact past its day", () => {
  const hotel = "- Hotel 4411 (until 2026-12-20) ([from](../2026-11-13.md#12:04))\n";
  const facts = `- Wifi hunter2\n${hotel}- Gate code 77\n`;
  const forget = (kept: string, file = "memory/Facts"): PendingConflict => ({ ...conflict("", kept, ""), device: "Ada", by: "a1", file });

  it("asks Forget or Keep under the fact, and Forget takes its line out", () => {
    const resolved: PendingConflict[] = [];
    const view = open(facts, [forget(hotel), forget("- Gate code 77\n")], resolved);
    const boxes = view.dom.querySelectorAll(".cm-conflict-delete");
    expect(boxes).toHaveLength(2);
    expect(boxes[0].textContent).toBe("Ada suggests forgetting this factForgetKeepApprove all 2");
    (boxes[0].querySelector(".cm-conflict-confirm") as HTMLButtonElement).click();
    expect(view.state.doc.toString()).toBe("- Wifi hunter2\n- Gate code 77\n");
    expect(resolved).toHaveLength(1);
  });

  it("Keep leaves it, and the last line goes whole", () => {
    const resolved: PendingConflict[] = [];
    const view = open(facts, [forget(hotel)], resolved);
    (view.dom.querySelectorAll(".cm-conflict-delete button")[1] as HTMLButtonElement).click();
    expect(view.state.doc.toString()).toBe(facts);
    const last = open(facts, [forget("- Gate code 77\n")]);
    (last.dom.querySelector(".cm-conflict-confirm") as HTMLButtonElement).click();
    expect(last.state.doc.toString()).toBe(`- Wifi hunter2\n${hotel}`);
  });

  it("is a removal only in a memory file: a day's bullet taken out stays a diff", () => {
    const view = open("<!-- entry 09:00 -->\n- milk\n- eggs\n", [forget("- milk\n", "2026-12-06")]);
    expect(view.dom.querySelector(".cm-conflict-delete")).toBeNull();
  });
});

describe("the agent's suggestions from one answer", () => {
  const day = "<!-- entry 09:00 -->\none\n<!-- reply 09:01 -->\ntwo\n<!-- reply 09:02 -->\nthree\n<!-- reply 09:03 by a1 -->\nold answer\n";
  const path = ".todayd/conflicts/20261105T225600-Iris.json";
  const suggest = (kept: string, other: string, at = path): PendingConflict => ({ path: at, device: "Iris", at: "2026-11-05T22:56:00Z", by: "a1", conflict: { block: "<!-- entry 09:00 -->", base: kept, kept, other } });

  it("are approved all at once, and Ctrl+Z takes them back", async () => {
    const resolved: PendingConflict[] = [];
    const batch = [suggest("one\n", "one --> DONE\n"), suggest("two\n", "two --> DONE\n"), suggest("<!-- reply 09:03 by a1 -->\nold answer\n", "")];
    const other = suggest("three\n", "three!\n", ".todayd/conflicts/other.json");
    const view = open(day, [...batch, other], resolved);
    const all = [...view.dom.querySelectorAll<HTMLButtonElement>(".cm-conflict-all")];
    // On each of the answer's three, not on the other answer's one.
    expect(all.map((b) => b.textContent)).toEqual(["Approve all 3", "Approve all 3", "Approve all 3"]);
    all[0].click();
    await new Promise((r) => setTimeout(r));
    expect(view.state.doc.toString()).toBe("<!-- entry 09:00 -->\none --> DONE\n<!-- reply 09:01 -->\ntwo --> DONE\n<!-- reply 09:02 -->\nthree\n");
    expect(resolved).toEqual(batch);
    undo(view);
    undo(view);
    expect(view.state.doc.toString()).toBe(day);
  });

  it("shows no Approve all for a single suggestion", () => {
    const view = open(day, [suggest("one\n", "uno\n")]);
    expect(view.dom.querySelector(".cm-conflict-all")).toBeNull();
  });
});

describe("a line in the thread asked in, pointing to the agent's suggestions", () => {
  const meme = "<!-- entry 08:00 -->\nbuy the dip meme\n<!-- reply 08:01 -->\nfunny\n\n";
  const asked = "<!-- entry 09:00 done checked -->\n// delete the meme entry\n<!-- reply 09:01 -->\nand fix the typo below\n\n";
  const later = "<!-- entry 10:00 -->\nteh end\n";
  const day = `${meme}${asked}${later}`;
  const by = (kept: string, other: string, block: string): PendingConflict => ({
    path: ".todayd/conflicts/20261106T084600-Iris.json",
    device: "Iris",
    at: "2026-11-06T08:46:00Z",
    by: "a1",
    asked_in: "09:00",
    conflict: { block, base: kept, kept, other },
  });
  const deletion = by(meme, "", "<!-- entry 08:00 -->");
  const typo = by("teh end\n", "the end\n", "<!-- entry 10:00 -->");

  function open2(pending: PendingConflict[], resolved: PendingConflict[] = []) {
    const day0 = { date: journalDate(new Date(), 0), today: true, dayStart: () => 0 };
    const state = EditorState.create({ doc: day, extensions: [history(), entries, dayLog(day0), conflicts((_, p) => void resolved.push(p))] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    view.dispatch({ effects: setConflicts.of(pending) });
    return view;
  }
  const pointer = (view: EditorView) => view.dom.querySelector<HTMLElement>(".cm-suggest-pointer");
  // jsdom has no layout; CodeMirror's scrolling asks for some.
  const proto = Range.prototype as unknown as Record<string, unknown>;
  proto.getClientRects ??= () => ({ length: 0, item: () => null, [Symbol.iterator]: [][Symbol.iterator] });
  proto.getBoundingClientRect ??= () => ({ top: 0, left: 0, right: 0, bottom: 0, width: 0, height: 0, x: 0, y: 0 });

  it("says what, which way, at the end of that thread", () => {
    const view = open2([deletion]);
    expect(pointer(view)?.textContent).toBe("Iris suggests deleting an entry and its reply↑Show");
    // After the request's last post, before the next entry.
    const after = view.dom.querySelector(".cm-suggest-pointer")!;
    expect(after.previousElementSibling?.textContent).toContain("and fix the typo below");
    const several = open2([deletion, typo]);
    expect(pointer(several)?.textContent).toBe("Iris suggests 2 changes↑Show");
  });

  it("Show flashes each in turn, the arrow pointing to the next", async () => {
    const view = open2([deletion, typo]);
    const show = pointer(view)!.querySelector("button")!;
    show.click();
    await new Promise((r) => requestAnimationFrame(() => r(null)));
    const flashed = () => [...view.dom.querySelectorAll(".cm-conflict-flash")];
    expect(flashed()).toHaveLength(1);
    expect(flashed()[0].textContent).toContain("deleting this entry");
    expect(pointer(view)!.textContent).toContain("↓");
    show.click();
    await new Promise((r) => requestAnimationFrame(() => r(null)));
    expect(flashed().map((e) => e.textContent).join()).toContain("the end");
  });

  it("is not there for a suggestion in the thread itself, nor once resolved", () => {
    const inThread = by("and fix the typo below\n", "and fix the typo below!\n", "<!-- entry 09:00 done checked -->");
    expect(pointer(open2([inThread]))).toBeNull();
    const resolved: PendingConflict[] = [];
    const view = open2([deletion], resolved);
    (view.dom.querySelector(".cm-conflict-confirm") as HTMLButtonElement).click();
    view.dispatch({ effects: setConflicts.of([]) });
    expect(pointer(view)).toBeNull();
    // Nor for a sync's conflict, which no one asked for.
    expect(pointer(open2([{ ...typo, by: undefined, asked_in: undefined }]))).toBeNull();
  });
});

describe("changes to review off screen (a note's document)", () => {
  it("are counted above and below what is shown, nearest first", () => {
    const doc = Array.from({ length: 30 }, (_, i) => `line ${i + 1}\n`).join("");
    const pending = [conflict("", "line 2\n", "two\n"), conflict("", "line 5\n", "five\n"), conflict("", "line 15\n", "fifteen\n"), conflict("", "line 25\n", "x\n"), conflict("", "line 28\n", "y\n")];
    const view = open(doc, pending);
    // 20px a line; lines 10 to 20 shown.
    const lineBlockAt = (pos: number) => {
      const n = view.state.doc.lineAt(pos).number;
      return { top: (n - 1) * 20, bottom: n * 20 } as ReturnType<EditorView["lineBlockAt"]>;
    };
    const found = offScreen({ state: view.state, lineBlockAt }, 9 * 20, 20 * 20);
    expect(found.up.map((c) => view.state.doc.lineAt(c.from).number)).toEqual([5, 2]);
    expect(found.down.map((c) => view.state.doc.lineAt(c.from).number)).toEqual([25, 28]);
    // All in view: none.
    expect(offScreen({ state: view.state, lineBlockAt }, 0, 30 * 20)).toEqual({ up: [], down: [] });
  });
});

describe("an approved suggestion in a section (the developer, 2026-11-11: an approved weekly todo vanished)", () => {
  const WEEKLY = "<!-- section weekly plugin=weekly-todo color=amber filled 05:50 -->";
  const day = `${WEEKLY}\n## Weekly todo\n- [ ] \n<!-- section notes -->\n## Notes\nfree\n<!-- entry 09:00 -->\nhello\n`;
  const todo = "- [ ] water the big plants\n- [ ] buy new pens\n";
  const open = (hidden: string[], kept: string, other: string, resolved: PendingConflict[] = []) => {
    const state = EditorState.create({
      doc: day,
      extensions: [
        history(),
        entries,
        sections,
        sectionDay.of({ today: true, noRefresh: [], refresh: () => {}, view: { hidden_by_default: false, except: hidden }, viewChanged: () => {} }),
        fileDate.of(journalDate(new Date(), 0)),
        conflicts((_, p) => void resolved.push(p)),
      ],
    });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    const c: PendingConflict = { ...conflict(WEEKLY, kept, other), device: "Salai", by: "a1" };
    view.dispatch({ effects: setConflicts.of([c]) });
    return { view, c };
  };
  const body = (view: EditorView) => view.state.doc.toString().split("\n<!-- section notes")[0].split("\n").slice(1).join("\n");

  it("shows its hidden section while it waits, and the section hides again once it is resolved", () => {
    const { view, c } = open(["weekly"], "- [ ] \n", todo);
    const titles = () => [...view.dom.querySelectorAll(".cm-section-bar")].map((bar) => bar.textContent?.includes("Weekly todo") ?? false);
    // The weekly todo's bar is drawn, with the suggestion under its line.
    expect(titles()).toContain(true);
    expect(view.dom.querySelector("[data-conflict]")).not.toBeNull();
    reject(view, c);
    view.dispatch({ effects: setConflicts.of([]) });
    expect(titles()).not.toContain(true);
    expect(view.state.doc.toString()).toBe(day);
  });

  it("lands while the section is hidden", () => {
    const { view, c } = open(["weekly"], "- [ ] \n", todo);
    expect(accept(view, c)).toBe(true);
    expect(body(view)).toBe(`## Weekly todo\n${todo.trimEnd()}`);
  });

  it("taking in the section's heading changes only the lines after it", () => {
    const { view, c } = open([], "## Weekly todo\n- [ ] \n", `## Weekly todo\n${todo}`);
    expect(accept(view, c)).toBe(true);
    expect(body(view)).toBe(`## Weekly todo\n${todo.trimEnd()}`);
    undo(view);
    expect(view.state.doc.toString()).toBe(day);
  });

  it("that only adds or only removes lines before the next section lands", () => {
    const added = open([], "- [ ] \n", `- [ ] \n${todo}`);
    expect(accept(added.view, added.c)).toBe(true);
    expect(body(added.view)).toBe(`## Weekly todo\n- [ ] \n${todo.trimEnd()}`);
    const two = "- [ ] a\n- [ ] b\n";
    const taken = open([], "- [ ] \n", two);
    expect(accept(taken.view, taken.c)).toBe(true);
    const less: PendingConflict = { ...conflict(WEEKLY, two, "- [ ] a\n"), device: "Salai", by: "a1" };
    taken.view.dispatch({ effects: setConflicts.of([less]) });
    expect(accept(taken.view, less)).toBe(true);
    expect(body(taken.view)).toBe("## Weekly todo\n- [ ] a");
  });

  it("stays to approve when the editor drops the change, rather than being resolved", () => {
    const resolved: PendingConflict[] = [];
    // Changing the bar's own heading is refused by the bar's guard.
    const { view, c } = open([], "## Weekly todo\n", "## Week's todo\n", resolved);
    expect(accept(view, c)).toBe(false);
    expect(view.state.doc.toString()).toBe(day);
    expect(resolved).toEqual([]);
  });
});

describe("a draft of a file that isn't there yet", () => {
  const SKILL = "---\nname: trip-prep\ntitle: Prepare a trip\ndescription: Get me ready for a trip.\ntools: [read_calendar]\n---\n\nCheck the dates.\n";
  const draft: PendingConflict = { path: ".todayd/conflicts/20261112T011503-iris.json", device: "Iris", at: "2026-11-12T01:15:03Z", by: "a1", conflict: { block: "", base: "", kept: "", other: SKILL } };

  it("is the whole text in place of nothing, and approving it writes it", () => {
    const resolved: PendingConflict[] = [];
    const view = open("", [draft], resolved);
    expect(place(view.state.doc, [draft])[0]).toMatchObject({ from: 0, to: 0 });
    expect(view.dom.querySelector(".cm-conflict")!.textContent).toContain("Check the dates.");
    expect(accept(view, draft)).toBe(true);
    expect(view.state.doc.toString()).toBe(SKILL);
    expect(resolved).toEqual([draft]);
  });

  it("is rejected with nothing written", () => {
    const resolved: PendingConflict[] = [];
    const view = open("", [draft], resolved);
    reject(view, draft);
    expect(view.state.doc.toString()).toBe("");
    expect(resolved).toEqual([draft]);
  });

  it("isn't placed over text that is there, nor is another device's empty side", () => {
    expect(place(open("already here\n", [draft]).state.doc, [draft])[0].from).toBeNull();
    const synced = { ...draft, by: undefined };
    expect(place(open("", [synced]).state.doc, [synced])[0].from).toBeNull();
  });
});
