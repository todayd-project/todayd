// @vitest-environment jsdom
//
// A reminder list in the editor (reminders.ts, REM-2): reading a reminder's
// line, a due one standing out, the completed ones folded, the list put in
// order when a reminder is ticked or left after an edit, and Enter and "+"
// starting a reminder.

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { TextChange } from "./api";
import { addReminder, contextClick, contextLink, defaultTime, readReminder, reminderEnter, reminderList } from "./reminders";
import { toggleTask } from "./markup";

const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((v) => v.destroy()));
const settled = () => new Promise((resolve) => setTimeout(resolve));

function open(doc: string, tidy: (text: string) => Promise<TextChange[]> = async () => [], anchor = 0) {
  const view = new EditorView({
    state: EditorState.create({ doc, selection: { anchor }, extensions: [markdown({ base: markdownLanguage }), reminderList({ tidy, clearCompleted: () => {} })] }),
    parent: document.body,
  });
  views.push(view);
  return view;
}

describe("a reminder's line", () => {
  it("reads its tick and time", () => {
    const r = readReminder("- [ ] 2026-11-07 09:00 Call mom")!;
    expect(r.done).toBe(false);
    expect(r.when).toEqual(new Date(2026, 10, 7, 9, 0));
    expect([r.timeFrom, r.timeTo]).toEqual([6, 22]);
    expect(readReminder("- [x] 2026-11-07 09:00 x")!.done).toBe(true);
    expect(readReminder("- [ ] tomorrow call mom")!.when).toBeNull();
    expect(readReminder("- [ ] 2026-02-30 09:00 x")!.when).toBeNull();
    expect(readReminder("- [ ] 2026-11-07 25:00 x")!.when).toBeNull();
    expect(readReminder("- a bullet")).toBeNull();
    expect(readReminder("# Reminders")).toBeNull();
  });

  it("starts with tomorrow at 09:00", () => {
    expect(defaultTime(new Date(2026, 10, 30, 22, 15))).toBe("2026-12-01 09:00");
  });
});

describe("the list's look", () => {
  it("marks due reminders and times it can't read", () => {
    const view = open("# R\n\n- [ ] 2000-01-01 09:00 overdue\n- [ ] 2999-01-01 09:00 later\n- [ ] someday\n");
    const lines = [...view.contentDOM.querySelectorAll(".cm-line")];
    expect(lines[2].classList.contains("cm-rem-due")).toBe(true);
    expect(lines[3].classList.contains("cm-rem-due")).toBe(false);
    expect(lines[4].classList.contains("cm-rem-notime")).toBe(true);
    expect(view.contentDOM.querySelectorAll(".cm-rem-time").length).toBe(2);
  });

  it("folds the completed under a row that unfolds them", () => {
    const view = open("- [ ] 2999-01-01 09:00 open\n- [x] 2000-01-01 09:00 done one\n  its note\n- [x] 2000-01-02 09:00 done two\n");
    const row = view.contentDOM.querySelector(".cm-rem-completed")!;
    expect(row.textContent).toContain("Completed · 2");
    expect(view.contentDOM.textContent).not.toContain("done one");
    row.querySelector<HTMLButtonElement>(".cm-rem-completed-toggle")!.click();
    expect(view.contentDOM.textContent).toContain("done one");
    expect(view.contentDOM.textContent).toContain("its note");
  });

  it("has no completed row with nothing completed", () => {
    const view = open("- [ ] 2999-01-01 09:00 open\n");
    expect(view.contentDOM.querySelector(".cm-rem-completed")).toBeNull();
  });
});

describe("keeping the order", () => {
  it("puts a ticked reminder in its place at once", async () => {
    const tidy = vi.fn(async (_: string): Promise<TextChange[]> => [{ from: 0, to: 0, insert: "" }]);
    const view = open("- [ ] 2999-01-01 09:00 a\n- [ ] 2999-01-02 09:00 b\n", tidy);
    toggleTask(view, 0);
    await settled();
    expect(tidy).toHaveBeenCalledWith("- [x] 2999-01-01 09:00 a\n- [ ] 2999-01-02 09:00 b\n");
  });

  it("waits until the cursor leaves an edited reminder", async () => {
    const tidy = vi.fn(async (_: string): Promise<TextChange[]> => []);
    const view = open("- [ ] 2999-01-05 09:00 a\n- [ ] 2999-01-02 09:00 b\n", tidy, 10);
    view.dispatch({ changes: { from: 15, to: 16, insert: "1" }, selection: { anchor: 16 }, userEvent: "input.type" });
    await settled();
    expect(tidy).not.toHaveBeenCalled();
    view.dispatch({ selection: { anchor: 30 }, userEvent: "select" });
    await settled();
    expect(tidy).toHaveBeenCalledTimes(1);
  });

  it("applies the order, not as an undo step", async () => {
    const doc = "- [ ] 2999-01-05 09:00 a\n- [ ] 2999-01-02 09:00 b\n";
    const sorted = "- [ ] 2999-01-02 09:00 b\n- [ ] 2999-01-05 09:00 a\n";
    const view = open(doc, async () => [{ from: 0, to: doc.length, insert: sorted }]);
    toggleTask(view, 0);
    await settled();
    await settled();
    expect(view.state.sliceDoc()).toBe(sorted);
  });
});

describe("starting a reminder", () => {
  it("a line of words and Enter is a reminder for tomorrow at 09:00", () => {
    const view = open("Call mom", undefined, 8);
    expect(reminderEnter(view)).toBe(true);
    expect(view.state.sliceDoc()).toBe(`- [ ] ${defaultTime()} Call mom\n`);
    expect(view.state.selection.main.head).toBe(view.state.doc.length);
    // Another, on the line it left.
    view.dispatch({ changes: { from: view.state.doc.length, insert: "Water the plants" }, selection: { anchor: view.state.doc.length + 16 } });
    expect(reminderEnter(view)).toBe(true);
    expect(view.state.sliceDoc()).toBe(`- [ ] ${defaultTime()} Call mom\n- [ ] ${defaultTime()} Water the plants\n`);
  });

  it("Enter at the end of one starts a line for the next", () => {
    const doc = "- [ ] 2999-01-05 09:00 a";
    const view = open(doc, undefined, doc.length);
    expect(reminderEnter(view)).toBe(true);
    expect(view.state.sliceDoc()).toBe(`${doc}\n`);
    expect(view.state.selection.main.head).toBe(view.state.doc.length);
  });

  it("other markdown and blank lines take an ordinary Enter", () => {
    for (const doc of ["# Work", "- a bullet", "> a quote", "", "1. first"]) {
      expect(reminderEnter(open(doc, undefined, doc.length)), doc).toBe(false);
    }
  });

  it("an empty list says how to add one", () => {
    const view = open("");
    const hint = view.dom.querySelector(".cm-rem-empty")!;
    expect(hint.textContent).toContain("Type what to remember and press Enter");
    hint.querySelector<HTMLButtonElement>(".cm-rem-empty-add")!.click();
    expect(view.state.sliceDoc()).toBe(`- [ ] ${defaultTime()} `);
    expect(view.dom.querySelector(".cm-rem-empty")).toBeNull();
    expect(open("# Work\n").dom.querySelector(".cm-rem-empty")).not.toBeNull();
  });

  it("Enter on an empty one ends the list there", () => {
    const doc = `- [ ] 2999-01-05 09:00 a\n- [ ] ${defaultTime()} `;
    const view = open(doc, undefined, doc.length);
    expect(reminderEnter(view)).toBe(true);
    expect(view.state.sliceDoc()).toBe("- [ ] 2999-01-05 09:00 a\n");
  });

  it("Enter elsewhere is an ordinary Enter", () => {
    const view = open("# R\n", undefined, 3);
    expect(reminderEnter(view)).toBe(false);
  });

  it("+ adds one after the open ones, before the completed", () => {
    const view = open("# R\n\n- [ ] 2999-01-05 09:00 a\n- [x] 2000-01-01 09:00 done\n");
    addReminder(view);
    expect(view.state.sliceDoc()).toBe(`# R\n\n- [ ] 2999-01-05 09:00 a\n- [ ] ${defaultTime()} \n- [x] 2000-01-01 09:00 done\n`);
    const empty = open("# R\n\n");
    addReminder(empty);
    expect(empty.state.sliceDoc()).toBe(`# R\n\n- [ ] ${defaultTime()} `);
    expect(empty.state.selection.main.head).toBe(empty.state.doc.length);
  });
});

describe("where a reminder came from (REM-3)", () => {
  const line = "- [ ] 2999-01-05 09:00 Call mom ([context](../2026-11-06.md#09:12))";

  it("finds the context link at a reminder's end", () => {
    const link = contextLink(line)!;
    expect(line.slice(link.from, link.to)).toBe("[context](../2026-11-06.md#09:12)");
    expect(link.target).toBe("2026-11-06.md#09:12");
    expect(contextLink("- [ ] 2999-01-05 09:00 no link")).toBeNull();
    expect(contextLink("- [ ] x ([context](https://example.com))")).toBeNull();
  });

  it("shows the entry under the reminder, read-only, and puts it away", async () => {
    const preview = vi.fn(async () => ({ title: "Friday, November 6", text: "// remind me to call mom" }));
    const opened: string[] = [];
    const view = new EditorView({
      state: EditorState.create({
        doc: `${line}\n- [ ] 2999-01-06 09:00 other`,
        extensions: [markdown({ base: markdownLanguage }), reminderList({ tidy: async () => [], clearCompleted: () => {}, preview, openContext: (t) => opened.push(t) })],
      }),
      parent: document.body,
    });
    views.push(view);
    const at = line.indexOf("context") + 2;
    expect(contextClick(view, at)).toBe(true);
    await settled();
    const box = view.dom.querySelector(".cm-rem-context")!;
    expect(box.textContent).toContain("Friday, November 6 · 09:12");
    expect(box.textContent).toContain("// remind me to call mom");
    expect(preview).toHaveBeenCalledWith("2026-11-06.md#09:12");
    box.querySelector<HTMLButtonElement>(".cm-rem-context-open")!.click();
    expect(opened).toEqual(["2026-11-06.md#09:12"]);
    // Clicking the link again puts it away; so does a click elsewhere.
    contextClick(view, at);
    expect(view.dom.querySelector(".cm-rem-context")).toBeNull();
    contextClick(view, at);
    expect(contextClick(view, line.length + 3)).toBe(false);
    expect(view.dom.querySelector(".cm-rem-context")).toBeNull();
  });

  it("says when the entry is gone", async () => {
    const view = new EditorView({
      state: EditorState.create({ doc: line, extensions: [reminderList({ tidy: async () => [], clearCompleted: () => {}, preview: async () => ({ title: "Friday, November 6", text: null }) })] }),
      parent: document.body,
    });
    views.push(view);
    contextClick(view, line.indexOf("context"));
    await settled();
    expect(view.dom.querySelector(".cm-rem-context")!.textContent).toContain("isn't in its day any more");
  });
});
