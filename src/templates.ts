import { type Extension, type Range, StateEffect, StateField, type Text } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, WidgetType } from "@codemirror/view";
import type { TemplateProblem } from "./api";
import { parseSectionMarker } from "./sections";
import { t } from "./i18n";

// A daily template open in the editor (docs/areas/templates.md, "Template
// files"). Unlike a day, its section markers stay plain text: they are what
// I edit (the id, `plugin=`, `color=`, the order). Each marker line is drawn
// in quiet small text with a label after it saying which tool fills the
// section, or that no tool has that name; a line that starts like a
// marker but isn't read as one says so too. The text above the first
// section (notes about the template, never copied into a day) is muted.
//
// Problems (a repeated id, text a tool ignores) are found by Rust
// (`template::check`) before each save; App.tsx hands them over with
// `showProblems`, and each is drawn on its line with its reason under it
// until the next check.

/** What the label after a marker line says. */
export type MarkerLabel = { line: number; text: string; warning: boolean };

/**
 * The labels for a template's marker lines (1-based line numbers), and the
 * last line of its notes (0: none). `tools` maps a tool's name to its
 * title, for the built-in tools in this build.
 */
export function templateLabels(doc: Text, tools: Map<string, string>): { labels: MarkerLabel[]; notesEnd: number } {
  const labels: MarkerLabel[] = [];
  let firstMarker = 0;
  for (let n = 1; n <= doc.lines; n++) {
    const text = doc.line(n).text;
    const fields = parseSectionMarker(text);
    if (!fields) {
      if (text.trimStart().startsWith("<!-- section")) {
        labels.push({ line: n, text: t("not read as a section: <!-- section <id> --> with an id of a-z, 0-9 and -"), warning: true });
      }
      continue;
    }
    firstMarker ||= n;
    if (!fields.plugin) labels.push({ line: n, text: t("written by you"), warning: false });
    else {
      const title = tools.get(fields.plugin);
      if (title === undefined) labels.push({ line: n, text: t("no tool or skill named {name}", { name: fields.plugin }), warning: true });
      else labels.push({ line: n, text: title === fields.plugin ? t("filled by {title}", { title }) : t("filled by {title} ({plugin})", { title, plugin: fields.plugin }), warning: false });
    }
  }
  // Notes are the text before the first section; with none, there are none.
  const notesEnd = Math.max(0, firstMarker - 1);
  return { labels, notesEnd };
}

class LabelWidget extends WidgetType {
  constructor(
    readonly text: string,
    readonly warning: boolean,
  ) {
    super();
  }
  eq(other: LabelWidget) {
    return other.text === this.text && other.warning === this.warning;
  }
  toDOM() {
    const span = document.createElement("span");
    span.className = this.warning ? "cm-template-label cm-template-warning" : "cm-template-label";
    span.textContent = this.text;
    return span;
  }
  ignoreEvent() {
    return false;
  }
}

class ProblemWidget extends WidgetType {
  constructor(readonly message: string) {
    super();
  }
  eq(other: ProblemWidget) {
    return other.message === this.message;
  }
  toDOM() {
    const div = document.createElement("div");
    div.className = "cm-template-problem-message";
    div.textContent = this.message;
    return div;
  }
}

const markerLine = Decoration.line({ class: "cm-template-marker" });
const notesLine = Decoration.line({ class: "cm-template-notes" });
const problemLine = Decoration.line({ class: "cm-template-problem" });

/** Sets the problems Rust found, replacing the ones shown. */
const setProblems = StateEffect.define<TemplateProblem[]>();

/** Shows the problems of the latest check, each on its line. */
export function showProblems(view: EditorView, problems: TemplateProblem[]) {
  view.dispatch({ effects: setProblems.of(problems) });
}

/**
 * The problems shown, as the start of their line. Positions follow edits
 * until the next check, so a mark stays on its line while I type.
 */
type Shown = { pos: number; message: string }[];

function decorate(doc: Text, tools: Map<string, string>, problems: Shown): DecorationSet {
  const { labels, notesEnd } = templateLabels(doc, tools);
  const ranges: Range<Decoration>[] = [];
  for (let n = 1; n <= notesEnd; n++) ranges.push(notesLine.range(doc.line(n).from));
  for (const label of labels) {
    const line = doc.line(label.line);
    ranges.push(markerLine.range(line.from));
    ranges.push(Decoration.widget({ widget: new LabelWidget(label.text, label.warning), side: 1 }).range(line.to));
  }
  for (const problem of problems) {
    const line = doc.lineAt(problem.pos);
    ranges.push(problemLine.range(line.from));
    ranges.push(Decoration.widget({ widget: new ProblemWidget(problem.message), block: true, side: 2 }).range(line.to));
  }
  return Decoration.set(ranges, true);
}

/** The template editor's marker lines, labels, muted notes and problems. */
export function templateMarkers(tools: Map<string, string>, initial: TemplateProblem[] = []): Extension {
  const atLines = (doc: Text, problems: TemplateProblem[]): Shown =>
    problems.filter((p) => p.line <= doc.lines).map((p) => ({ pos: doc.line(p.line).from, message: p.message }));
  const problemsField = StateField.define<Shown>({
    create: (state) => atLines(state.doc, initial),
    update(value, tr) {
      for (const effect of tr.effects) if (effect.is(setProblems)) return atLines(tr.state.doc, effect.value);
      return tr.docChanged ? value.map((p) => ({ ...p, pos: tr.changes.mapPos(p.pos, -1) })) : value;
    },
  });
  // Block widgets (the problem messages) must come from a StateField.
  const field = StateField.define<DecorationSet>({
    create: (state) => decorate(state.doc, tools, state.field(problemsField)),
    update: (value, tr) =>
      tr.docChanged || tr.startState.field(problemsField) !== tr.state.field(problemsField)
        ? decorate(tr.state.doc, tools, tr.state.field(problemsField))
        : value,
    provide: (f) => EditorView.decorations.from(f),
  });
  return [
    problemsField,
    field,
    EditorView.theme({
      ".cm-template-marker": { fontFamily: "var(--font-mono)", fontSize: "0.8em", color: "var(--color-muted)" },
      ".cm-template-label": { marginLeft: "12px", fontFamily: "var(--font-sans)", fontStyle: "italic", userSelect: "none" },
      ".cm-template-warning": { color: "var(--color-warning)" },
      ".cm-template-notes": { color: "var(--color-muted)" },
      ".cm-template-problem": { textDecoration: "underline wavy var(--color-danger)", textUnderlineOffset: "3px" },
      ".cm-template-problem-message": { padding: "0 6px 4px", fontSize: "0.8em", color: "var(--color-danger)" },
    }),
  ];
}
