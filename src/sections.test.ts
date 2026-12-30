// @vitest-environment jsdom
//
// The editor side of template sections (docs/areas/templates.md, "Sections in
// the editor"): edit stamps, refresh, runs applied from `section-run` events.
// The runner side (writing today's file, `pending`, rerunning) is tested in
// src-tauri/src/runner.rs.

import { history, undo, undoDepth } from "@codemirror/commands";
import { Compartment, EditorState, StateEffect, Text } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import type { SectionRun, SectionView } from "./api";
import { dayLog, entries, fileDate, journalDate, showThreadAt, threadOpen } from "./entries";
import { SECTION_LINES, dayEmoji, followDayEmoji, planStart, heldOpen, applyRun, beginRefresh, foldOf, inputWord, parseSectionMarker, refreshQuestion, sectionDay, sectionMarkerLine, sectionSpans, sections, sectionsOf, toggleHidden } from "./sections";

/** Today's date, so that stamps are plain `HH:MM`. */
const TODAY = journalDate(new Date(), 0);
const views: EditorView[] = [];

function open(doc: string, today = true, noRefresh: string[] = [], sectionView?: SectionView, viewChanged?: (view: SectionView) => void): EditorView {
  const state = EditorState.create({
    doc,
    extensions: [history(), sections, sectionDay.of({ today, noRefresh, refresh: () => {}, view: sectionView, viewChanged }), fileDate.of(TODAY)],
  });
  const view = new EditorView({ state, parent: document.body });
  views.push(view);
  return view;
}

afterEach(() => views.splice(0).forEach((v) => v.destroy()));

/** Types `text` at `pos`, as the user would. */
function type(view: EditorView, pos: number, text: string) {
  view.dispatch({ changes: { from: pos, insert: text }, userEvent: "input.type" });
}

function run(section_id: string, run_id: number, kind: "progress" | "done", body: string): SectionRun {
  return { date: TODAY, section_id, run_id, kind, body };
}

const firstLine = (view: EditorView) => view.state.doc.line(1).text;

describe("refresh after an edit", () => {
  const doc =
    "<!-- section stream plugin=demo-stream filled 07:00 -->\n## Stream\nold text\n\n" +
    "<!-- section notes -->\n## Notes\n- [ ] \n";

  it("stamps a plugin section edited in Todayd, and refresh asks first", () => {
    const view = open(doc);
    expect(refreshQuestion(view.state, "stream")).toBeNull();
    type(view, doc.indexOf("old text") + "old text".length, " mine");
    expect(firstLine(view)).toMatch(/^<!-- section stream plugin=demo-stream filled 07:00 edited \d\d:\d\d -->$/);
    expect(refreshQuestion(view.state, "stream")).toMatch(/^You edited Stream at \d\d:\d\d\. Replace it with a new one\?$/);
  });

  it("takes the stamp back when the edit is undone by hand", () => {
    const stamped = doc.replace("filled 07:00", "filled 07:00 edited 06:00");
    const view = open(stamped);
    const end = stamped.indexOf("old text") + "old text".length;
    type(view, end, " mine");
    expect(firstLine(view)).toMatch(/ edited \d\d:\d\d -->$/);
    expect(firstLine(view)).not.toContain("06:00");
    view.dispatch({ changes: { from: end, to: end + " mine".length }, userEvent: "delete.backward" });
    expect(view.state.doc.toString()).toBe(stamped);
  });

  it("keeps the stamp after a run writes the section anew", () => {
    const view = open(doc);
    type(view, doc.indexOf("old text"), "x");
    beginRefresh(view, "stream");
    applyRun(view, run("stream", 1, "done", "xold text\n"));
    type(view, view.state.doc.toString().indexOf("xold"), "y");
    view.dispatch({ changes: { from: view.state.doc.toString().indexOf("yx"), to: view.state.doc.toString().indexOf("yx") + 2 }, userEvent: "delete.backward" });
    // Back to the text before the first edit, but a run wrote it since: still an edit.
    expect(firstLine(view)).toMatch(/ edited \d\d:\d\d -->$/);
  });

  it("doesn't stamp plain sections", () => {
    const view = open(doc);
    type(view, view.state.doc.length, "plan");
    expect(view.state.doc.toString()).toContain("<!-- section notes -->\n");
    expect(refreshQuestion(view.state, "notes")).toBeNull();
  });

  it("replaces the text only when the run ends, outside the undo history", () => {
    const view = open(doc);
    type(view, doc.indexOf("old text") + "old text".length, " mine");
    const depth = undoDepth(view.state);
    beginRefresh(view, "stream");
    applyRun(view, run("stream", 7, "progress", "new"));
    expect(view.state.doc.toString()).toContain("old text mine\n");
    applyRun(view, run("stream", 7, "done", "new text\n"));
    expect(view.state.doc.toString()).toMatch(
      /^<!-- section stream plugin=demo-stream filled \d\d:\d\d -->\n## Stream\nnew text\n\n<!-- section notes -->/,
    );
    expect(undoDepth(view.state)).toBe(depth);
    // Events of an older run are ignored.
    applyRun(view, run("stream", 6, "done", "stale\n"));
    expect(view.state.doc.toString()).not.toContain("stale");
  });
});

describe("sections without blank lines between them", () => {
  it("fill an empty section without running into the next marker", () => {
    const doc = "<!-- section stream plugin=demo-stream pending -->\n## Stream\n<!-- section notes -->\n## Notes\n";
    const view = open(doc);
    applyRun(view, run("stream", 1, "done", "no line break at the end"));
    expect(view.state.doc.toString()).toMatch(
      /^<!-- section stream plugin=demo-stream filled \d\d:\d\d -->\n## Stream\nno line break at the end\n<!-- section notes -->\n## Notes\n$/,
    );
  });
});

describe("a pending section (the app may quit mid-stream)", () => {
  const doc = "<!-- section stream plugin=demo-stream pending -->\n## Stream\nA good\n\n<!-- section notes -->\n## Notes\n";

  it("stays pending in the document while its run streams, so a quit leaves it to rerun", () => {
    const view = open(doc);
    applyRun(view, run("stream", 1, "progress", "A good day"));
    // What autosave would write: still pending, still the partial text.
    expect(view.state.doc.toString()).toBe(doc);
    // The body can't be typed into meanwhile.
    type(view, doc.indexOf("A good"), "x");
    expect(view.state.doc.toString()).toBe(doc);
    applyRun(view, run("stream", 1, "done", "A good day starts with a plan.\n"));
    expect(view.state.doc.toString()).toMatch(
      /^<!-- section stream plugin=demo-stream filled \d\d:\d\d -->\n## Stream\nA good day starts with a plan\.\n\n/,
    );
  });

  it("is left alone on another day", () => {
    const view = open(doc, false);
    applyRun(view, run("stream", 1, "done", "today's data\n"));
    expect(view.state.doc.toString()).toBe(doc);
    expect(view.dom.textContent).toContain("Didn't finish");
  });
});

describe("a plugin that couldn't start", () => {
  const doc = "<!-- section ghost plugin=no-such-plugin color=red -->\n## Unknown plugin\n\n";
  const error: SectionRun = { date: TODAY, section_id: "ghost", run_id: 3, kind: "error", message: "Unknown plugin 'no-such-plugin'" };

  it("shows its error and Retry on the bar, leaving the text alone", () => {
    const view = open(doc);
    applyRun(view, error);
    expect(view.state.doc.toString()).toBe(doc);
    expect(view.dom.querySelector(".cm-section-error")?.textContent).toBe("Unknown plugin 'no-such-plugin'");
    expect(view.dom.querySelector(".cm-section-retry")?.textContent).toBe("Retry");
  });

  it("shows nothing on another day", () => {
    const view = open(doc, false);
    applyRun(view, error);
    expect(view.dom.querySelector(".cm-section-error")).toBeNull();
  });
});

describe("a section's bar", () => {
  const doc = "Rainy.\n<!-- section notes color=green -->\n## Notes\nfirst\n";
  const barEnd = doc.indexOf("first") - 1;

  it("moves typing at its end into the line below", () => {
    const view = open(doc);
    type(view, barEnd, "x");
    expect(view.state.doc.toString()).toBe("Rainy.\n<!-- section notes color=green -->\n## Notes\nxfirst\n");
  });

  it("drops typing inside it, and Backspace or a deletion that takes only part of it", () => {
    const view = open(doc);
    type(view, doc.indexOf("notes"), "x");
    view.dispatch({ changes: { from: barEnd, to: barEnd + 1 }, userEvent: "delete.backward" });
    view.dispatch({ changes: { from: doc.indexOf("## Notes"), to: doc.indexOf("first") + 2 }, userEvent: "delete.selection" });
    expect(view.state.doc.toString()).toBe(doc);
  });

  // 2026-12-28: a day opened with a line as tall as the first section's bar at the card's left edge.
  it("has no cursor drawn on it, on a day: only in the text around it", () => {
    const first = "<!-- section notes color=green -->\n## Notes\nfirst\n\nLater.\n";
    const view = open(first);
    const drawn = () => !view.dom.classList.contains("cm-cursor-on-bar");
    // As a day opens: the text's start, the first section's bar.
    expect([view.state.selection.main.head, drawn()]).toEqual([0, false]);
    const [span] = sectionsOf(view.state);
    view.dispatch({ selection: { anchor: span.barTo } });
    expect(drawn()).toBe(false);
    view.dispatch({ selection: { anchor: span.barTo + 1 } });
    expect(drawn()).toBe(true);
    view.dispatch({ selection: { anchor: first.indexOf("Later.") } });
    expect(drawn()).toBe(true);
    // A selection's moving end on the bar is no line either.
    view.dispatch({ selection: { anchor: span.barTo + 3, head: 0 } });
    expect(drawn()).toBe(false);
    // A hidden section's place: none there, and one in the text above it.
    const hidden = open(doc, true, [], { hidden_by_default: true, except: [] });
    expect(hidden.dom.classList.contains("cm-cursor-on-bar")).toBe(false);
    hidden.dispatch({ selection: { anchor: doc.indexOf("<!--") } });
    expect(hidden.dom.classList.contains("cm-cursor-on-bar")).toBe(true);
    // Typing there still starts a line above the section, where the cursor shows.
    view.dispatch({ selection: { anchor: 0 } });
    type(view, 0, "x");
    expect([view.state.doc.toString().startsWith("x\n<!-- section notes"), drawn()]).toEqual([true, true]);
  });
});

describe("whether a day has sections (the \"Add today's sections\" banner)", () => {
  const count = (text: string) => sectionSpans(Text.of(text.split("\n"))).length;

  it("counts section markers before the first entry only", () => {
    expect(count("Rainy.\n<!-- entry 09:00 -->\nhi\n")).toBe(0);
    expect(count("<!-- entry 09:00 -->\n<!-- section pasted -->\n## Pasted\n")).toBe(0);
    expect(count("Rainy.\n<!-- section notes -->\n## Notes\n<!-- entry 09:00 -->\nhi\n")).toBe(1);
  });
});

describe("a section with nothing to refresh from", () => {
  it("has no refresh button, while the other plugin sections keep theirs", () => {
    const doc =
      "<!-- section weekly plugin=plan filled 07:00 -->\n## Weekly todo\n- [ ] one\n" +
      "<!-- section stream plugin=demo-stream filled 07:00 -->\n## Stream\ntext\n";
    const view = open(doc, true, ["weekly"]);
    const refreshes = [...view.dom.querySelectorAll(".cm-section-button")].filter((b) => b.textContent === "Refresh");
    expect(refreshes).toHaveLength(1);
    expect(refreshes[0].closest(".cm-section-bar")?.textContent).toContain("Stream");
  });
});

describe("sections as cards", () => {
  it("tint each shown section's body, and colour gains and losses", () => {
    const view = open("<!-- section markets -->\n## Markets\n- S&P 500 7,568.92 +0.36% (+27.52)\n- Dow 51,786.72 -0.38% (-197.26)\n\n<!-- section empty -->\n## Empty\n");
    expect(view.dom.querySelectorAll(".cm-section-body")).toHaveLength(2);
    expect(view.dom.querySelectorAll(".cm-section-body-last")).toHaveLength(1);
    expect([...view.dom.querySelectorAll(".cm-gain")].map((m) => m.textContent)).toEqual(["+0.36%", "+27.52"]);
    expect([...view.dom.querySelectorAll(".cm-loss")].map((m) => m.textContent)).toEqual(["-0.38%", "-197.26"]);
    // A section with no body ends with its bar.
    expect([...view.dom.querySelectorAll(".cm-section-bar")].map((b) => b.classList.contains("cm-section-alone"))).toEqual([false, true]);
  });

  it("keep a row to write in when a section is empty, and the divider under it", () => {
    const doc = "<!-- section weekly plugin=plan -->\n## This week\n\n<!-- section today -->\n## Today\n\n<!-- entry 09:00 -->\nhi\n";
    const view = open(doc);
    expect(view.dom.querySelectorAll(".cm-section-body-last")).toHaveLength(2);
    expect(view.dom.querySelectorAll(".cm-section-alone")).toHaveLength(0);
    // The divider comes after the last card's row, not between its bar and the row.
    const rows = [...view.dom.querySelectorAll(".cm-section-body-last")];
    const divider = view.dom.querySelector(".cm-log-divider")!;
    expect(rows[1].compareDocumentPosition(divider) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    // No line of its own (a marker right under the bar), or only the file's last line, which is the log's: no row.
    const bare = open("<!-- section a -->\n## A\n<!-- section b -->\n## B\n");
    expect(bare.dom.querySelectorAll(".cm-section-body")).toHaveLength(0);
    expect(bare.dom.querySelectorAll(".cm-section-alone")).toHaveLength(2);
  });

  it("start an emptied section again with its template's text, and one the template gives none with an empty row", () => {
    const doc = "<!-- section weekly plugin=plan -->\n## This week\n- [ ] one\n- [x] two\n<!-- section today -->\n## Today\nplain\n\n<!-- entry 09:00 -->\nhi\n";
    const state = EditorState.create({
      doc,
      extensions: [history(), sections, sectionDay.of({ today: true, noRefresh: [], refresh: () => {}, starts: { weekly: "- [ ] " } }), fileDate.of(TODAY)],
    });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    const from = doc.indexOf("- [ ] one");
    view.dispatch({ changes: { from, to: doc.indexOf("two") + 3 }, userEvent: "delete.selection" });
    expect(view.state.doc.toString()).toContain("## This week\n- [ ] \n<!-- section today -->");
    // The cursor is after the box (the edit stamp made the marker longer).
    const box = view.state.doc.toString().indexOf("- [ ] \n");
    expect(view.state.selection.main.head).toBe(box + 6);
    expect(firstLine(view)).toMatch(/ edited \d\d:\d\d -->$/);
    // The box itself deleted: it is the section's start, and stays.
    view.dispatch({ changes: { from: box, to: box + 6 }, userEvent: "delete.backward" });
    expect(view.state.doc.toString()).toContain("## This week\n- [ ] \n<!-- section today -->");
    expect(view.state.selection.main.head).toBe(box + 6);
    // One undo step with the deletion.
    undo(view);
    undo(view);
    expect(view.state.doc.toString()).toBe(doc);
    // A section the template gives no text: an empty row in its card.
    const at = doc.indexOf("plain");
    view.dispatch({ changes: { from: at, to: at + 5 }, userEvent: "delete.selection" });
    expect(view.state.doc.toString()).toContain("## Today\n\n\n<!-- entry");
    expect(view.dom.querySelectorAll(".cm-section-body-last")).toHaveLength(2);
  });

  it("give a hidden checklist's pill its ticked count", () => {
    const view = open("<!-- section todo -->\n## Todo\n- [x] a\n- [ ] b\n- [X] c\n\n<!-- section notes -->\n## Notes\nplan\n", true, [], {
      hidden_by_default: true,
      except: [],
    });
    expect([...view.dom.querySelectorAll<HTMLElement>(".cm-section-chip")].map((c) => [c.textContent, c.dataset.summary])).toEqual([
      ["Todo", "2/3"],
      ["Notes", undefined],
    ]);
  });
});

describe("hidden sections", () => {
  const doc =
    "<!-- section weekly -->\n## Weekly todo\n- [ ] one\n\n" +
    "<!-- section markets plugin=stocks filled 07:00 -->\n## Markets\nS&P 500\n\n" +
    "<!-- section notes -->\n## Notes\nplan\n\n" +
    "<!-- section calendar -->\n## Calendar\n09:00 standup\n";
  const hidden: SectionView = { hidden_by_default: false, except: ["weekly", "markets", "calendar"] };
  const topRow = (view: EditorView) =>
    [...view.dom.querySelectorAll(".cm-section-top button")].map((b) => b.getAttribute("aria-label") ?? b.textContent);
  const click = (view: EditorView, text: string) =>
    ([...view.dom.querySelectorAll(".cm-section-top button")].find((b) => (b.getAttribute("aria-label") ?? b.textContent) === text) as HTMLElement).click();

  it("are chips in one row above all the sections, and only shown sections get a bar", () => {
    const view = open(doc, true, [], hidden);
    expect(view.dom.querySelectorAll(".cm-section-top")).toHaveLength(1);
    expect(topRow(view)).toEqual(["Weekly todo", "Markets", "Calendar", "Show all", "Hide all"]);
    expect([...view.dom.querySelectorAll(".cm-section-bar .cm-section-title")].map((t) => t.textContent)).toEqual(["Notes"]);
    expect(view.dom.textContent).not.toContain("S&P 500");
    expect(view.dom.textContent).not.toContain("standup");
  });

  it("show their own section when a chip is clicked", () => {
    const view = open(doc, true, [], hidden);
    click(view, "Markets");
    expect(topRow(view)).toEqual(["Weekly todo", "Calendar", "Show all", "Hide all"]);
  });

  it("are all shown or hidden at once", () => {
    const view = open(doc, true, [], hidden);
    click(view, "Show all");
    expect(topRow(view)).toEqual(["Hide all"]);
    click(view, "Hide all");
    expect(topRow(view)).toEqual(["Weekly todo", "Markets", "Notes", "Calendar", "Show all"]);
  });

  it("show while what is in one must be seen (an agent's suggestion), and hide again after, what is hidden unchanged", () => {
    const changes: SectionView[] = [];
    const view = open(doc, true, [], { hidden_by_default: true, except: [] }, (v) => changes.push(v));
    const bars = () => [...view.dom.querySelectorAll(".cm-section-bar")].length;
    expect([bars(), topRow(view)]).toEqual([0, ["Weekly todo", "Markets", "Notes", "Calendar", "Show all"]]);
    const held = new Compartment();
    view.dispatch({ effects: StateEffect.appendConfig.of(held.of(heldOpen.of([doc.indexOf("- [ ] one")]))) });
    expect([bars(), topRow(view)]).toEqual([1, ["Markets", "Notes", "Calendar", "Show all", "Hide all"]]);
    expect(view.dom.textContent).toContain("one");
    // Its Hide button does nothing: it is hidden already, and goes by itself.
    expect(toggleHidden(view, doc.indexOf("## Weekly todo"))).toBe(false);
    view.dispatch({ effects: held.reconfigure([]) });
    expect([bars(), topRow(view)]).toEqual([0, ["Weekly todo", "Markets", "Notes", "Calendar", "Show all"]]);
    expect(changes).toEqual([]);
    expect(view.state.doc.toString()).toBe(doc);
  });

  it("stay hidden on another day, and hiding leaves the day's text alone", () => {
    const changes: SectionView[] = [];
    const view = open(doc, true, [], { hidden_by_default: false, except: ["markets"] }, (v) => changes.push(v));
    (view.dom.querySelector(".cm-section-button[title^='Hide']") as HTMLElement).click();
    expect(changes).toEqual([{ hidden_by_default: false, except: ["markets", "weekly"] }]);
    expect(view.state.doc.toString()).toBe(doc);
    expect(undoDepth(view.state)).toBe(0);

    const otherDay = "<!-- section markets plugin=stocks filled 08:00 -->\n## Markets\nNasdaq\n";
    expect(open(otherDay, false, [], changes[0]).dom.textContent).not.toContain("Nasdaq");
  });

  it("stay all hidden or all shown on a day with sections of its own", () => {
    const changes: SectionView[] = [];
    const view = open(doc, true, [], undefined, (v) => changes.push(v));
    const otherDay = "<!-- section notes -->\n## Notes\nplan\n\n<!-- section ghost -->\n## Ghost\nboo\n";
    click(view, "Hide all");
    expect(topRow(open(otherDay, false, [], changes[0]))).toEqual(["Notes", "Ghost", "Show all"]);
    click(view, "Show all");
    expect(topRow(open(otherDay, false, [], changes[1]))).toEqual(["Hide all"]);
  });

  it("can be shown one by one after hide all", () => {
    const view = open(doc, true, [], { hidden_by_default: true, except: [] });
    click(view, "Markets");
    expect(topRow(view)).toEqual(["Weekly todo", "Notes", "Calendar", "Show all", "Hide all"]);
  });

  it("ignore a hidden word left in a marker by an earlier version, and keep it", () => {
    const old = "<!-- section notes hidden -->\n## Notes\nplan\n";
    const view = open(old);
    expect(view.dom.textContent).toContain("plan");
    click(view, "Hide all");
    expect(view.state.doc.toString()).toBe(old);
  });

  it("keep typing where they were out of their hidden text", () => {
    const view = open(doc, true, [], hidden);
    type(view, doc.length - 1, "x");
    expect(view.state.doc.toString()).toBe(doc + "x");
    // The end of Markets' text, just before the Notes bar.
    const before = doc.indexOf("<!-- section notes") - 1;
    type(view, before, "y");
    expect(view.state.doc.toString()).toBe(doc + "x");
  });
});

describe("a section's colour", () => {
  it("is picked from the stripe, changing the day's marker and telling the template", () => {
    const picked: [string, string][] = [];
    const doc = "<!-- section notes color=blue -->\n## Notes\nplan\n";
    const state = EditorState.create({
      doc,
      extensions: [
        history(),
        sections,
        sectionDay.of({ today: true, noRefresh: [], refresh: () => {}, colorPicked: (id, c) => picked.push([id, c]) }),
        fileDate.of(TODAY),
      ],
    });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    (view.dom.querySelector(".cm-section-swatch") as HTMLElement).click();
    const colors = [...view.dom.querySelectorAll(".cm-section-color")];
    expect(colors).toHaveLength(10);
    (colors.find((c) => c.getAttribute("title") === "olive") as HTMLElement).click();
    expect(firstLine(view)).toBe("<!-- section notes color=olive -->");
    expect(picked).toEqual([["notes", "olive"]]);
    expect(view.dom.querySelector(".cm-section-palette")).toBeNull();
  });
});

describe("a selection across sections (UI-3)", () => {
  const doc =
    "<!-- section a color=blue -->\n## A\nalpha\n\n" +
    "<!-- section b color=green -->\n## B\nbeta\n\n" +
    "<!-- entry 07:00 -->\nlog\n";
  const selectedBars = (view: EditorView) =>
    [...view.dom.querySelectorAll(".cm-section-bar.cm-selected .cm-section-title")].map((t) => t.textContent);
  const selectedChips = (view: EditorView) =>
    [...view.dom.querySelectorAll(".cm-section-chip.cm-selected")].map((c) => c.textContent);

  it("draws the bars and hidden sections it takes in as selected", () => {
    const view = open(doc, true, [], { hidden_by_default: false, except: ["a"] });
    view.dispatch({ selection: { anchor: doc.indexOf("beta"), head: doc.indexOf("log") } });
    expect(selectedBars(view)).toEqual([]);
    expect(selectedChips(view)).toEqual([]);
    view.dispatch({ selection: { anchor: 0, head: doc.length } });
    expect(selectedBars(view)).toEqual(["B"]);
    expect(selectedChips(view)).toEqual(["A"]);
  });

  it("copies without section markers, keeping the headings", () => {
    const view = open(doc);
    const copied = view.state
      .facet(EditorView.clipboardOutputFilter)
      .reduce((text, filter) => filter(text, view.state), doc);
    // Entry markers are entries.ts's to change, which this editor leaves out.
    expect(copied).toBe("## A\nalpha\n\n## B\nbeta\n\n<!-- entry 07:00 -->\nlog\n");
  });
});

describe("the pills in a thread's view", () => {
  // The day's sections are out of sight there, with the rest of the day.
  const doc = "<!-- section todo -->\n## Todo\n- [ ] a\n\n<!-- entry 07:00 -->\nlog\n<!-- reply 07:05 -->\nyes\n";

  function inThread(viewChanged: (view: SectionView) => void) {
    const state = EditorState.create({
      doc,
      extensions: [
        history(),
        entries,
        dayLog({ date: TODAY, today: true, dayStart: () => 0 }),
        sections,
        sectionDay.of({ today: true, noRefresh: [], refresh: () => {}, view: { hidden_by_default: true, except: [] }, viewChanged }),
        fileDate.of(TODAY),
      ],
    });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    view.dispatch({ effects: showThreadAt(view.state, doc.indexOf("yes")) });
    expect(threadOpen(view.state)).toBe(true);
    return view;
  }

  it("go back to the day, with the section shown", () => {
    const changed: SectionView[] = [];
    const view = inThread((v) => changed.push(v));
    view.dom.querySelector<HTMLElement>(".cm-section-chip")!.click();
    expect(threadOpen(view.state)).toBe(false);
    expect(changed.at(-1)).toEqual({ hidden_by_default: true, except: ["todo"] });
  });

  it("show all from the day too", () => {
    const changed: SectionView[] = [];
    const view = inThread((v) => changed.push(v));
    view.dom.querySelector<HTMLElement>(".cm-section-all")!.click();
    expect(threadOpen(view.state)).toBe(false);
    expect(changed.at(-1)).toEqual({ hidden_by_default: false, except: [] });
  });
});

describe("a section longer than it shows", () => {
  const items = (n: number) => Array.from({ length: n }, (_, i) => `- [ ] item ${i + 1}\n`).join("");
  const doc = `<!-- section weekly plugin=plan -->\n## Weekly todo\n${items(SECTION_LINES + 3)}<!-- section notes -->\n## Notes\nshort\n<!-- entry 09:00 -->\nlog\n`;
  const more = (view: EditorView) => view.dom.querySelector<HTMLButtonElement>(".cm-section-unfold");
  const folded = (view: EditorView) => sectionsOf(view.state).map((span) => foldOf(view.state, span)?.lines ?? 0);

  it("is folded after its lines, with a row saying how many are under it", () => {
    const view = open(doc);
    view.dispatch({ selection: { anchor: view.state.doc.length } });
    expect(folded(view)).toEqual([3, 0]);
    expect(more(view)?.textContent).toBe("3 more lines");
    // The card's lines stop at the fold, whose row ends it; the short section is whole.
    expect(view.dom.querySelectorAll(".cm-section-body")).toHaveLength(SECTION_LINES + 1);
    expect(view.dom.textContent).toContain(`item ${SECTION_LINES}`);
    expect(view.dom.textContent).not.toContain(`item ${SECTION_LINES + 1}`);
    // Nothing in the file changes for it.
    expect(view.state.doc.toString()).toBe(doc);
  });

  it("opens on a click and stays open, and one more line is said as one", () => {
    const view = open(doc.replace(`- [ ] item ${SECTION_LINES + 3}\n`, "").replace(`- [ ] item ${SECTION_LINES + 2}\n`, ""));
    view.dispatch({ selection: { anchor: view.state.doc.length } });
    expect(more(view)?.textContent).toBe("1 more line");
    more(view)!.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    expect(more(view)).toBeNull();
    expect(view.dom.textContent).toContain(`item ${SECTION_LINES + 1}`);
    view.dispatch({ selection: { anchor: 0 } });
    expect(folded(view)).toEqual([0, 0]);
  });

  it("shows whole while the cursor is in it, and when something in it must be seen", () => {
    const view = open(doc);
    view.dispatch({ selection: { anchor: view.state.doc.length } });
    expect(folded(view)).toEqual([3, 0]);
    // Writing in it: the cursor on one of its lines.
    view.dispatch({ selection: { anchor: doc.indexOf("item 2") } });
    expect(folded(view)).toEqual([0, 0]);
    expect(more(view)).toBeNull();
    view.dispatch({ selection: { anchor: view.state.doc.length } });
    expect(folded(view)).toEqual([3, 0]);
    // A suggestion under the fold (conflicts.ts) opens it while it waits.
    const held = new Compartment();
    view.dispatch({ effects: StateEffect.appendConfig.of(held.of(heldOpen.of([doc.indexOf(`item ${SECTION_LINES + 2}`)]))) });
    expect(folded(view)).toEqual([0, 0]);
    expect(more(view)).toBeNull();
    view.dispatch({ effects: held.reconfigure([]) });
    expect(folded(view)).toEqual([3, 0]);
  });

  it("isn't folded at its limit", () => {
    const view = open(`<!-- section weekly -->\n## Weekly todo\n${items(SECTION_LINES)}<!-- entry 09:00 -->\nlog\n`);
    view.dispatch({ selection: { anchor: view.state.doc.length } });
    expect(folded(view)).toEqual([0]);
    expect(more(view)).toBeNull();
  });
});

describe("a marker's inputs", () => {
  it("are read after the name and written back where they were, as daylog.rs does", () => {
    const line = "<!-- section week plugin=calendar days=7 lines=12 color=green filled 07:02 -->";
    const fields = parseSectionMarker(line)!;
    expect([fields.plugin, fields.inputs, fields.color, fields.filled, fields.rest]).toEqual(["calendar", [["days", "7"], ["lines", "12"]], "green", "07:02", ""]);
    expect(sectionMarkerLine(fields)).toBe(line);
    const asia = "<!-- section asia plugin=stocks symbols=^N225,^KS11 -->";
    expect(parseSectionMarker(asia)!.inputs).toEqual([["symbols", "^N225,^KS11"]]);
    expect(sectionMarkerLine(parseSectionMarker(asia)!)).toBe(asia);
    // Only right after the name; a section that names nothing has none.
    const late = parseSectionMarker("<!-- section a plugin=stocks color=red days=7 -->")!;
    expect([late.inputs, late.color, late.rest]).toEqual([[], "red", "days=7"]);
    const plain = parseSectionMarker("<!-- section a days=7 color=red -->")!;
    expect([plain.inputs, plain.color, plain.rest]).toEqual([[], null, "days=7 color=red"]);
    expect(inputWord("days=7")).toEqual(["days", "7"]);
    for (const not of ["color=red", "plugin=x", "Days=7", "days=", "=7", "7days=1", "pending", "a-b=1"]) expect(inputWord(not)).toBeNull();
  });

  it("survive an edit stamp, and lines= moves the fold", () => {
    const items = (n: number) => Array.from({ length: n }, (_, i) => `- item ${i + 1}\n`).join("");
    const view = open(`<!-- section week plugin=calendar days=7 lines=4 filled 07:00 -->\n## Week\n${items(6)}<!-- entry 09:00 -->\nlog\n`);
    view.dispatch({ selection: { anchor: view.state.doc.length } });
    expect(foldOf(view.state, sectionsOf(view.state)[0])?.lines).toBe(2);
    type(view, view.state.doc.toString().indexOf("item 1") + 6, "!");
    expect(view.state.doc.line(1).text).toMatch(/^<!-- section week plugin=calendar days=7 lines=4 filled 07:00 edited \d\d:\d\d -->$/);
  });
});

describe("a week's plan", () => {
  // The plan of a week is written as a day's sections are (plan.ts): the week's list, then a section a day, named by its date.
  const plan =
    "<!-- section week color=blue -->\n## This week\n- [ ] Book the dentist\n" +
    "<!-- section 2026-10-18 color=green hidden -->\n## Sunday, Oct 18\n- [x] Tidy the shed\n" +
    "<!-- section 2026-10-19 color=green -->\n## Monday, Oct 19\n- [ ] Call the plumber\n" +
    "<!-- section 2026-10-20 color=green -->\n## Tuesday, Oct 20\n- [ ] \n";

  function openPlan(today: string): EditorView {
    const state = EditorState.create({ doc: plan, extensions: [sections, sectionDay.of({ today: false, noRefresh: [], refresh: () => {}, plan: { today } })] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    return view;
  }
  const bars = (view: EditorView) => [...view.dom.querySelectorAll<HTMLElement>(".cm-section-bar")];

  it("marks today's card, dims the days before it, and leaves the week's list and the days ahead plain", () => {
    const view = openPlan("2026-10-19");
    expect(bars(view).map((bar) => [bar.querySelector(".cm-section-today")?.textContent ?? "", bar.classList.contains("cm-section-past")])).toEqual([
      ["", false],
      ["", true],
      ["Today", false],
      ["", false],
    ]);
  });

  it("draws a day's card quiet and today's in the accent, whatever the file says; the week's list keeps its colour", () => {
    const view = openPlan("2026-10-19");
    const swatch = (el: Element) => (el as HTMLElement).style.getPropertyValue("--swatch");
    expect(bars(view).map(swatch)).toEqual(["var(--color-section-blue)", "var(--color-muted)", "var(--color-accent)", "var(--color-muted)"]);
    // A card's rows are its bar's colour.
    const rows = [...view.dom.querySelectorAll(".cm-section-body")].map(swatch);
    expect([...new Set(rows)]).toEqual(["var(--color-section-blue)", "var(--color-muted)", "var(--color-accent)"]);
    expect(view.state.doc.toString()).toBe(plan);
  });

  it("draws the day's list of the plan on a day's page as its card on the plan: today's in the accent, a past day's quiet", () => {
    const day = "<!-- section calendar plugin=calendar color=green -->\n## Calendar\n<!-- section today plugin=plan color=green -->\n## Today\n- [ ] Buy stamps\n<!-- entry 09:00 -->\nHello\n";
    const swatch = (el: Element) => (el as HTMLElement).style.getPropertyValue("--swatch");
    const view = open(day);
    expect(bars(view).map(swatch)).toEqual(["var(--color-section-green)", "var(--color-accent)"]);
    expect([...view.dom.querySelectorAll(".cm-section-body")].map(swatch)).toContain("var(--color-accent)");
    expect(bars(open(day, false)).map(swatch)).toEqual(["var(--color-section-green)", "var(--color-muted)"]);
    expect(view.state.doc.toString()).toBe(day);
  });

  it("gives each day its weekday's emoji in the dot's place, and leaves the week's list its dot", () => {
    const view = openPlan("2026-10-19");
    // 2026-10-18 is a Sunday.
    expect(bars(view).map((bar) => [bar.querySelector(".cm-section-emoji")?.textContent ?? "", !!bar.querySelector(".cm-section-swatch")])).toEqual([
      ["", true],
      ["🛋️", false],
      ["🫠", false],
      ["🌮", false],
    ]);
    expect([dayEmoji("2026-10-24"), dayEmoji("week"), dayEmoji("2026-13-40")]).toEqual(["🦥", null, null]);
  });

  it("keeps the cursor off a card's bar: on to its first row, or back to the card before", () => {
    const view = openPlan("2026-10-19");
    const [, sunday] = sectionsOf(view.state);
    const firstRow = (i: number) => view.state.doc.lineAt(sectionsOf(view.state)[i].barTo + 1).to;
    expect(planStart(plan)).toBe(firstRow(0));
    // A click in the gap above the card, or an arrow onto its bar.
    view.dispatch({ selection: { anchor: sunday.from } });
    expect(view.state.selection.main.head).toBe(firstRow(1));
    view.dispatch({ selection: { anchor: 0 } });
    expect(view.state.selection.main.head).toBe(firstRow(0));
    // Back up from the first row: the end of the card before.
    view.dispatch({ selection: { anchor: sunday.barTo + 1 } });
    view.dispatch({ selection: { anchor: sunday.barTo } });
    expect(view.state.selection.main.head).toBe(sunday.from - 1);
    // A selection's moving end goes over a bar the way it was going: on into the card, or back out of it.
    view.dispatch({ selection: { anchor: sunday.from - 3, head: sunday.from } });
    expect([view.state.selection.main.anchor, view.state.selection.main.head]).toEqual([sunday.from - 3, firstRow(1)]);
    view.dispatch({ selection: { anchor: firstRow(1), head: sunday.barTo } });
    expect([view.state.selection.main.anchor, view.state.selection.main.head]).toEqual([firstRow(1), sunday.from - 1]);
  });

  it("offers a day's three emojis at a tap on its emoji, and keeps the one picked for that weekday", () => {
    const picked: number[][] = [];
    const state = EditorState.create({ doc: plan, extensions: [sections, sectionDay.of({ today: false, noRefresh: [], refresh: () => {}, plan: { today: "2026-10-19", emoji: [0, 2, 0, 0, 0, 0, 0], emojiPicked: (picks) => picked.push(picks) } })] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    const emoji = (day: number) => bars(view)[day].querySelector<HTMLElement>(".cm-section-emoji")!;
    // Monday shows the one picked before.
    expect([emoji(1).textContent, emoji(2).textContent]).toEqual(["🛋️", "🐌"]);
    emoji(1).click();
    const picks = [...bars(view)[1].querySelectorAll<HTMLElement>(".cm-section-emoji-pick")];
    expect(picks.map((pick) => pick.textContent)).toEqual(["🛋️", "🥞", "😴"]);
    picks[1].click();
    expect(emoji(1).textContent).toBe("🥞");
    expect(picked).toEqual([[1, 2, 0, 0, 0, 0, 0]]);
    expect(view.state.doc.toString()).toBe(plan);
    // The preferences, read later, are followed.
    followDayEmoji(view, [2, 0, 0, 0, 0, 0, 0]);
    expect([emoji(1).textContent, emoji(2).textContent]).toEqual(["😴", "🫠"]);
  });

  it("shows every card whole: none folds or hides, and none has a refresh", () => {
    const view = openPlan("2026-10-19");
    for (const span of sectionsOf(view.state)) expect(foldOf(view.state, span)).toBeNull();
    // A day marked hidden in the file still shows its lines on the plan.
    expect(view.dom.textContent).toContain("Tidy the shed");
    expect(view.dom.querySelector(".cm-section-top")).toBeNull();
    expect(view.dom.querySelector("[title^='Refresh'], [title^='Hide']")).toBeNull();
  });
});
