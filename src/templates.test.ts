// @vitest-environment jsdom
//
// The template editor (docs/areas/templates.md, "Template files"): marker
// lines stay plain text, with a label naming the tool that fills each
// section, and the problems Rust finds are marked on their lines. Finding
// them, and reading and writing template files, is tested in
// src-tauri/src/template.rs.

import { EditorState, Text } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import type { PendingConflict } from "./api";
import { accept, conflicts, reject, setConflicts } from "./conflicts";
import { showProblems, templateLabels, templateMarkers } from "./templates";

const NAMES = new Map([
  ["stocks", "Markets"],
  ["weekly-todo", "weekly-todo"],
]);

const TEMPLATE = [
  "Notes about this template.",
  "",
  "<!-- section weekly plugin=weekly-todo -->",
  "## Weekly todo",
  "<!-- section markets plugin=stocks color=teal -->",
  "## Markets",
  "<!-- section ghost plugin=no-such-plugin -->",
  "## Ghost",
  "<!-- section Reading -->",
  "## Reading",
  "<!-- section intentions -->",
  "## Intentions for today",
  "- [ ] ",
].join("\n");

const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((v) => v.destroy()));

describe("template labels", () => {
  it("names each marker's tool, flags unknown tools and lines that aren't markers", () => {
    const { labels, notesEnd } = templateLabels(Text.of(TEMPLATE.split("\n")), NAMES);
    expect(labels).toEqual([
      { line: 3, text: "filled by weekly-todo", warning: false },
      { line: 5, text: "filled by Markets (stocks)", warning: false },
      { line: 7, text: "no tool or skill named no-such-plugin", warning: true },
      { line: 9, text: expect.stringContaining("not read as a section"), warning: true },
      { line: 11, text: "written by you", warning: false },
    ]);
    expect(notesEnd).toBe(2);
  });

  it("has no notes without a section", () => {
    expect(templateLabels(Text.of(["just text", "<!-- section Bad -->"]), NAMES).notesEnd).toBe(0);
  });

  it("draws markers as editable text with their labels, following edits", () => {
    const view = new EditorView({
      state: EditorState.create({ doc: TEMPLATE, extensions: [templateMarkers(NAMES)] }),
      parent: document.body,
    });
    views.push(view);
    const labels = () => [...view.dom.querySelectorAll(".cm-template-label")].map((e) => e.textContent);
    expect(view.dom.querySelectorAll(".cm-template-marker")).toHaveLength(5);
    expect(labels()).toContain("filled by Markets (stocks)");
    // The marker itself is plain text: changing its tool changes the label.
    const line = view.state.doc.line(5);
    view.dispatch({ changes: { from: line.from, to: line.to, insert: "<!-- section markets plugin=calendar -->" } });
    expect(view.state.doc.line(5).text).toBe("<!-- section markets plugin=calendar -->");
    expect(labels()).toContain("no tool or skill named calendar");
  });

  it("marks each problem on its line with its reason, and keeps it there while I type", () => {
    const problem = { line: 7, message: "Text here isn't used", breaks_days: false };
    const view = new EditorView({
      state: EditorState.create({ doc: TEMPLATE, extensions: [templateMarkers(NAMES, [problem])] }),
      parent: document.body,
    });
    views.push(view);
    const marked = () => [...view.dom.querySelectorAll(".cm-template-problem")].map((e) => e.textContent);
    const messages = () => [...view.dom.querySelectorAll(".cm-template-problem-message")].map((e) => e.textContent);
    expect(marked()).toEqual(["<!-- section ghost plugin=no-such-plugin -->no tool or skill named no-such-plugin"]);
    expect(messages()).toEqual(["Text here isn't used"]);
    // Lines added above: the mark moves with its line.
    view.dispatch({ changes: { from: 0, insert: "more notes\n\n" } });
    expect(view.state.doc.lineAt(view.dom.querySelector(".cm-template-problem") ? view.posAtDOM(view.dom.querySelector(".cm-template-problem")!) : 0).number).toBe(9);
    // The next check replaces them all.
    showProblems(view, []);
    expect(marked()).toEqual([]);
    expect(messages()).toEqual([]);
  });
});

describe("a change the agent drafted to a template", () => {
  const BEFORE = "<!-- section calendar plugin=calendar color=green -->\n## Calendar\n<!-- section notes -->\n## Notes\n";
  const AFTER = "<!-- section calendar plugin=calendar color=green -->\n## Calendar\n<!-- section week plugin=calendar days=7 lines=12 -->\n## The week ahead\n<!-- section notes -->\n## Notes\n";
  const draft: PendingConflict = { path: ".todayd/conflicts/20261112T001503-iris.json", device: "Iris", at: "2026-11-12T00:15:03Z", by: "a1", conflict: { block: "", base: BEFORE, kept: BEFORE, other: AFTER } };

  function open(resolved: PendingConflict[]) {
    const view = new EditorView({
      state: EditorState.create({ doc: BEFORE, extensions: [templateMarkers(NAMES), conflicts((_, p) => void resolved.push(p))] }),
      parent: document.body,
    });
    view.dispatch({ effects: setConflicts.of([draft]) });
    return view;
  }

  it("waits in the template's editor, and approving it changes the template's text", () => {
    const resolved: PendingConflict[] = [];
    const view = open(resolved);
    expect(view.state.doc.toString()).toBe(BEFORE);
    expect(view.dom.querySelector(".cm-conflict")!.textContent).toContain("The week ahead");
    expect(accept(view, draft)).toBe(true);
    expect(view.state.doc.toString()).toBe(AFTER);
    expect(resolved).toEqual([draft]);
    view.destroy();
  });

  it("leaves the template as it is on reject", () => {
    const resolved: PendingConflict[] = [];
    const view = open(resolved);
    reject(view, draft);
    expect(view.state.doc.toString()).toBe(BEFORE);
    expect(resolved).toEqual([draft]);
    view.destroy();
  });
});
