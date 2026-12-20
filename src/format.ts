import { ChangeSet, EditorSelection, type ChangeSpec, type EditorState, type SelectionRange } from "@codemirror/state";
import { ensureSyntaxTree, syntaxTree } from "@codemirror/language";
import type { Command, KeyBinding } from "@codemirror/view";
import { parseMarker, startEntryForInsert } from "./entries";

// The syntax tree types, without depending on @lezer/common directly.
type Tree = ReturnType<typeof syntaxTree>;
type SyntaxNode = ReturnType<Tree["resolveInner"]>;

// Text styles as markdown: each command inserts or removes the markdown for a
// style around the selection. Whether text already has a style is read from
// the markdown syntax tree (the same one that colours the text), not by
// looking for asterisks, so `***x***` or `_x_` are recognised too.
//
// Every command is one transaction with a user event, so it is one undo step
// and an edited entry is stamped like typing (`dayLog` in entries.ts). Entry
// marker lines are never changed. The menus (TXT-5, TXT-6) call the same
// commands.

/** A user event that history doesn't join with typing, so each style is its own undo step. */
export const FORMAT = "input.format";

type InlineStyle = {
  /** The markdown written around the text. */
  mark: string;
  /** The syntax tree node for text in this style. */
  node: string;
};

const BOLD: InlineStyle = { mark: "**", node: "StrongEmphasis" };
const ITALIC: InlineStyle = { mark: "*", node: "Emphasis" };
const STRIKE: InlineStyle = { mark: "~~", node: "Strikethrough" };
const CODE: InlineStyle = { mark: "`", node: "InlineCode" };

/** The tree for the whole document. Day files are small, so parsing to the end is quick. */
function treeOf(state: EditorState): Tree {
  return ensureSyntaxTree(state, state.doc.length, 200) ?? syntaxTree(state);
}

/** The innermost `name` node around `from`..`to`. A cursor right after a node also counts as in it. */
function around(tree: Tree, from: number, to: number, name: string): SyntaxNode | null {
  for (const side of from === to ? ([1, -1] as const) : ([1] as const)) {
    for (let n: SyntaxNode | null = tree.resolveInner(from, side); n; n = n.parent) {
      if (n.name === name && n.from <= from && n.to >= to) return n;
    }
  }
  return null;
}

/**
 * Where a line's text starts, after the markup that makes it a block: list
 * markers, checkboxes, quote markers and heading markers. A style wraps the
 * text after them (`- **item**`, not `**- item**`).
 */
const BLOCK_PREFIX = /^(?:\s*(?:>\s?|#{1,6}\s+|(?:[-*+]|\d+[.)])\s+(?:\[[ xX]\]\s+)?))*/;

/**
 * The parts of `from`..`to` that a style applies to: one per line, without
 * block markup, surrounding spaces, blank lines or entry marker lines.
 */
function segments(state: EditorState, from: number, to: number): { from: number; to: number }[] {
  const doc = state.doc;
  const result: { from: number; to: number }[] = [];
  for (let n = doc.lineAt(from).number; n <= doc.lineAt(to).number; n++) {
    const line = doc.line(n);
    if (parseMarker(line.text)) continue;
    const text = line.from + BLOCK_PREFIX.exec(line.text)![0].length;
    let start = Math.max(from, text);
    let end = Math.min(to, line.to);
    while (start < end && /\s/.test(doc.sliceString(start, start + 1))) start++;
    while (end > start && /\s/.test(doc.sliceString(end - 1, end))) end--;
    if (start < end) result.push({ from: start, to: end });
  }
  return result;
}

/** Changes that remove a styled node's markers: its first and last child. */
function unwrap(node: SyntaxNode): ChangeSpec[] {
  const open = node.firstChild!;
  const close = node.lastChild!;
  return [
    { from: open.from, to: open.to },
    { from: close.from, to: close.to },
  ];
}

/** The marker for inline code around `text`: one more backtick than the longest run in it. */
function codeMark(text: string): string {
  const longest = Math.max(0, ...(text.match(/`+/g) ?? []).map((run) => run.length));
  return "`".repeat(longest + 1);
}

/**
 * Turns `style` on or off for one selection range.
 *
 * - A selection already in the style (every line of it) loses it: the
 *   markers of the styled text around it are removed, also when only part of
 *   that text is selected.
 * - Otherwise each line of the selection is wrapped. Styled text of the same
 *   kind inside it, or overlapping its ends, is merged into the new one, so
 *   bolding `a **b** c` gives `**a b c**`.
 * - A cursor inside styled text removes the style from it; a cursor in a word
 *   styles the word; elsewhere an empty pair of markers goes in with the
 *   cursor between them, for what is typed next, and a second press takes the
 *   pair out again.
 */
function toggleRange(state: EditorState, tree: Tree, range: SelectionRange, style: InlineStyle) {
  const doc = state.doc;
  const none = { changes: [] as ChangeSpec[], range };

  if (range.empty) {
    const pos = range.head;
    const line = doc.lineAt(pos);
    if (parseMarker(line.text)) return none;
    const { mark } = style;
    const len = mark.length;
    // An empty pair from an earlier press, with nothing typed in it yet.
    if (
      doc.sliceString(pos - len, pos + len) === mark + mark &&
      doc.sliceString(pos - len - 1, pos - len) !== mark[0] &&
      doc.sliceString(pos + len, pos + len + 1) !== mark[0]
    ) {
      return { changes: [{ from: pos - len, to: pos + len }], range: EditorSelection.cursor(pos - len) };
    }
    const styled = around(tree, pos, pos, style.node);
    if (styled) {
      const changes = unwrap(styled);
      const set = state.changes(changes);
      return { changes, range: EditorSelection.cursor(set.mapPos(pos, -1)) };
    }
    const word = state.wordAt(pos);
    if (word) {
      const m = style === CODE ? codeMark(doc.sliceString(word.from, word.to)) : mark;
      return {
        changes: [
          { from: word.from, insert: m },
          { from: word.to, insert: m },
        ],
        range: EditorSelection.cursor(pos + m.length),
      };
    }
    return { changes: [{ from: pos, insert: mark + mark }], range: EditorSelection.cursor(pos + len) };
  }

  const parts = segments(state, range.from, range.to);
  if (parts.length === 0) return none;

  const styledParts = parts.map((p) => around(tree, p.from, p.to, style.node));
  const changes: ChangeSpec[] = [];
  if (styledParts.every((n) => n)) {
    // Each styled node once, even when several parts sit in the same one.
    const seen = new Set<number>();
    for (const node of styledParts as SyntaxNode[]) {
      if (seen.has(node.from)) continue;
      seen.add(node.from);
      changes.push(...unwrap(node));
    }
  } else {
    for (const part of parts) {
      let { from, to } = part;
      // Styled nodes of this kind in or overlapping the part: their markers
      // go, and the part grows to take in the ones that stick out.
      const inner: SyntaxNode[] = [];
      tree.iterate({
        from,
        to,
        enter: (n) => {
          if (n.name !== style.node || n.to <= from || n.from >= to) return;
          inner.push(n.node);
          return false;
        },
      });
      for (const n of inner) {
        from = Math.min(from, n.from);
        to = Math.max(to, n.to);
        changes.push(...unwrap(n));
      }
      const m = style === CODE ? codeMark(doc.sliceString(from, to)) : style.mark;
      changes.push({ from, insert: m }, { from: to, insert: m });
    }
  }

  // The selection stays on the same text, inside the new markers.
  const set = state.changes(changes);
  const forward = range.head >= range.anchor;
  const from = set.mapPos(range.from, 1);
  const to = Math.max(from, set.mapPos(range.to, -1));
  return { changes, range: forward ? EditorSelection.range(from, to) : EditorSelection.range(to, from) };
}

function inlineCommand(style: InlineStyle): Command {
  return (view) => {
    if (view.state.readOnly) return true;
    // Starting a style at the end of today's log after the pause starts a
    // new entry first, as typing there would.
    const { ranges, main } = view.state.selection;
    if (ranges.length === 1 && main.empty) startEntryForInsert(view);
    const state = view.state;
    const tree = treeOf(state);
    const spec = state.changeByRange((range) => toggleRange(state, tree, range, style));
    if (spec.changes.empty) return true;
    view.dispatch(state.update(spec, { scrollIntoView: true, userEvent: FORMAT }));
    return true;
  };
}

export const toggleBold = inlineCommand(BOLD);
export const toggleItalic = inlineCommand(ITALIC);
export const toggleStrikethrough = inlineCommand(STRIKE);
export const toggleCode = inlineCommand(CODE);

const URL_TEXT = /^(?:[a-z][a-z0-9+.-]*:\/\/|www\.)\S+$/i;

/**
 * Makes a link, or takes one apart. Inside a link (cursor or selection), the
 * link is replaced by its text. A selected URL becomes `[](url)` with the
 * cursor in the brackets, for the text; other selected text, or the word at
 * the cursor, becomes `[text]()` with the cursor in the parentheses, for the
 * URL. Elsewhere `[]()` goes in. Works on one line: a range across lines is
 * left alone. Image links are not touched.
 */
export const toggleLink: Command = (view) => {
  if (view.state.readOnly) return true;
  const { ranges, main } = view.state.selection;
  if (ranges.length === 1 && main.empty) startEntryForInsert(view);
  const state = view.state;
  const doc = state.doc;
  const tree = treeOf(state);
  const spec = state.changeByRange((range) => {
    const none = { changes: [] as ChangeSpec[], range };
    const line = doc.lineAt(range.from);
    if (range.to > line.to || parseMarker(line.text)) return none;

    const link = around(tree, range.from, range.to, "Link");
    if (link) {
      const close = link.getChildren("LinkMark")[1];
      if (!close) return none;
      const changes = [
        { from: link.from, to: link.from + 1 },
        { from: close.from, to: link.to },
      ];
      const set = state.changes(changes);
      return { changes, range: EditorSelection.range(set.mapPos(range.anchor, -1), set.mapPos(range.head, -1)) };
    }

    let { from, to } = range;
    if (range.empty) {
      const word = state.wordAt(range.head);
      if (word) ({ from, to } = word);
    } else {
      [{ from, to }] = segments(state, from, to).concat({ from, to });
    }
    const text = doc.sliceString(from, to);
    if (text && URL_TEXT.test(text)) {
      return { changes: [{ from, to, insert: `[](${text})` }], range: EditorSelection.cursor(from + 1) };
    }
    const insert = `[${text}]()`;
    const cursor = text ? from + insert.length - 1 : from + 1;
    return { changes: [{ from, to, insert }], range: EditorSelection.cursor(cursor) };
  });
  if (spec.changes.empty) return true;
  view.dispatch(state.update(spec, { scrollIntoView: true, userEvent: FORMAT }));
  return true;
};

/**
 * The style shortcuts. Placed before CodeMirror's default keymap, so Ctrl+I
 * styles text instead of selecting the syntax node around the cursor.
 */
export const formatKeymap: KeyBinding[] = [
  { key: "Mod-b", run: toggleBold, preventDefault: true },
  { key: "Mod-i", run: toggleItalic, preventDefault: true },
  { key: "Mod-k", run: toggleLink, preventDefault: true },
];

// Line styles: headings, lists, checklists, quotes and code blocks. Each is
// the markdown at the start of a line (`# `, `- `, `1. `, `- [ ] `, `> `), or
// fences around the lines for a code block. A line has at most one of them:
// applying one replaces the line's old one, and applying the one every line
// already has turns the lines back into normal text.

export type LineStyle = "normal" | "h1" | "h2" | "h3" | "bullet" | "numbered" | "task" | "quote";

/**
 * The block markup at the start of a line: indentation, then a heading,
 * quote, checklist, bullet or numbered list marker. Only the outermost one
 * counts (`> - item` is a quote).
 */
const LINE_MARKUP =
  /^(?<indent>[ \t]*)(?:(?<heading>#{1,6})(?:[ \t]+|$)|>[ \t]?|(?<task>[-*+][ \t]+\[[ xX]\])(?:[ \t]+|$)|(?<bullet>[-*+])(?:[ \t]+|$)|(?<number>\d{1,9}[.)])(?:[ \t]+|$))?/;

type LineMarkup = { kind: LineStyle | "h4" | "h5" | "h6"; indent: number; length: number };

function lineMarkup(text: string): LineMarkup {
  const m = LINE_MARKUP.exec(text)!;
  const g = m.groups!;
  const length = m[0].length;
  const indent = g.indent.length;
  if (g.heading) return { kind: `h${g.heading.length}` as LineMarkup["kind"], indent, length };
  if (g.task) return { kind: "task", indent, length };
  if (g.bullet) return { kind: "bullet", indent, length };
  if (g.number) return { kind: "numbered", indent, length };
  if (length > indent) return { kind: "quote", indent, length };
  // Plain text keeps its indentation as it is.
  return { kind: "normal", indent: 0, length: 0 };
}

const LIST_STYLES: LineMarkup["kind"][] = ["bullet", "numbered", "task"];

function linePrefix(style: LineStyle, number: number): string {
  switch (style) {
    case "normal":
      return "";
    case "h1":
    case "h2":
    case "h3":
      return "#".repeat(Number(style[1])) + " ";
    case "bullet":
      return "- ";
    case "numbered":
      return `${number}. `;
    case "task":
      return "- [ ] ";
    case "quote":
      return "> ";
  }
}

/**
 * The line numbers a command works on: every line any selection range
 * touches, except the line a range ends at the start of (selecting whole
 * lines with Shift+Down leaves the cursor there).
 */
function selectedLines(state: EditorState): number[] {
  const doc = state.doc;
  const lines = new Set<number>();
  for (const range of state.selection.ranges) {
    const first = doc.lineAt(range.from).number;
    let last = doc.lineAt(range.to).number;
    if (!range.empty && last > first && doc.line(last).from === range.to) last--;
    for (let n = first; n <= last; n++) lines.add(n);
  }
  return [...lines].sort((a, b) => a - b);
}

type Fence = { open: number; close: number | null };

/** The fenced code blocks that the lines `first`..`last` touch, by line number. */
function fencesIn(state: EditorState, tree: Tree, first: number, last: number): Fence[] {
  const doc = state.doc;
  const fences: Fence[] = [];
  tree.iterate({
    from: doc.line(first).from,
    to: doc.line(last).to,
    enter: (n) => {
      if (n.name !== "FencedCode") return;
      const open = doc.lineAt(n.from).number;
      const end = n.node.lastChild;
      const closeLine = end?.name === "CodeMark" ? doc.lineAt(end.from).number : open;
      fences.push({ open, close: closeLine > open ? closeLine : null });
      return false;
    },
  });
  return fences;
}

/** The change that removes line `n` with one of its line breaks. */
function deleteLine(state: EditorState, n: number): ChangeSpec {
  const doc = state.doc;
  const line = doc.line(n);
  if (n < doc.lines) return { from: line.from, to: doc.line(n + 1).from };
  return { from: n > 1 ? doc.line(n - 1).to : line.from, to: line.to };
}

/** Whether line `n` is inside one of `fences`, fence lines included. */
function inFence(fences: Fence[], n: number): Fence | undefined {
  return fences.find((f) => n >= f.open && (f.close === null || n <= f.close));
}

function lineStyleChanges(state: EditorState, style: LineStyle): ChangeSpec[] {
  const doc = state.doc;
  const tree = treeOf(state);
  const all = selectedLines(state).filter((n) => !parseMarker(doc.line(n).text));
  if (all.length === 0) return [];
  const fences = fencesIn(state, tree, all[0], all[all.length - 1]);
  const isFenceLine = (n: number) => fences.some((f) => f.open === n || f.close === n);

  // A code block's fences go: its lines get the new style instead.
  const changes: ChangeSpec[] = [];
  const touched = new Set<Fence>();
  for (const n of all) {
    const fence = inFence(fences, n);
    if (fence) touched.add(fence);
  }
  for (const fence of touched) {
    changes.push(deleteLine(state, fence.open));
    if (fence.close !== null) changes.push(deleteLine(state, fence.close));
  }

  // Code turned into normal text stays as it was written.
  let lines = all.filter((n) => !isFenceLine(n) && !(style === "normal" && inFence(fences, n)));
  const withText = lines.filter((n) => doc.line(n).text.trim() !== "");
  // Blank lines get no markup, unless there is nothing else (a style for
  // what is typed next on an empty line).
  if (withText.length > 0) lines = withText;
  else if (touched.size > 0) lines = [];

  const markup = new Map(lines.map((n) => [n, lineMarkup(doc.line(n).text)]));
  const target =
    touched.size === 0 && lines.length > 0 && lines.every((n) => markup.get(n)!.kind === style) ? "normal" : style;

  // Numbered lists count from 1 at each indentation.
  const counters = new Map<number, number>();
  for (const n of lines) {
    const line = doc.line(n);
    const old = markup.get(n)!;
    if (old.kind === target) continue;
    const keepIndent = LIST_STYLES.includes(old.kind) && LIST_STYLES.includes(target);
    const indent = keepIndent ? old.indent : 0;
    const number = (counters.get(indent) ?? 0) + 1;
    counters.set(indent, number);
    const from = line.from + (keepIndent || old.kind === "normal" ? indent : 0);
    changes.push({ from, to: line.from + old.length, insert: linePrefix(target, number) });
  }
  return changes;
}

/** The fence for a code block around `text`: longer than any backtick run at a line start in it. */
function blockFence(lines: string[]): string {
  const longest = Math.max(0, ...lines.map((l) => /^\s*(`*)/.exec(l)![1].length));
  return "`".repeat(Math.max(3, longest + 1));
}

/** The changes for the code block command, and where its opening fence goes in (or -1). */
function codeBlockChanges(state: EditorState): { changes: ChangeSpec[]; open: number; shift: number } | null {
  const doc = state.doc;
  const tree = treeOf(state);
  const lines = selectedLines(state);
  const first = lines[0];
  const last = lines[lines.length - 1];
  const fences = fencesIn(state, tree, first, last);
  const changes: ChangeSpec[] = [];
  for (const fence of fences) {
    changes.push(deleteLine(state, fence.open));
    if (fence.close !== null) changes.push(deleteLine(state, fence.close));
  }

  // All in code blocks already: only their fences go.
  const withText = lines.filter((n) => doc.line(n).text.trim() !== "");
  if (fences.length > 0 && withText.every((n) => inFence(fences, n))) return { changes, open: -1, shift: 0 };

  // Otherwise one block around the lines, taking in the code blocks they
  // overlap. It can't cross entries.
  let from = first;
  let to = last;
  for (const fence of fences) {
    from = Math.min(from, fence.open);
    to = Math.max(to, fence.close ?? fence.open);
  }
  const body: string[] = [];
  for (let n = from; n <= to; n++) {
    const text = doc.line(n).text;
    if (parseMarker(text)) return null;
    body.push(text);
  }
  const fence = blockFence(body);
  const br = state.lineBreak;
  const open = doc.line(from).from;
  changes.push({ from: open, insert: fence + br }, { from: doc.line(to).to, insert: br + fence });
  return { changes, open, shift: (fence + br).length };
}

/**
 * The selection after line markup changed: a cursor at the start of a line
 * stays in front of its text, after the new markup; a selection from a line
 * start takes the markup in.
 */
function keepSelection(selection: EditorSelection, set: ChangeSet): EditorSelection {
  return EditorSelection.create(
    selection.ranges.map((r) => {
      if (r.empty) return EditorSelection.cursor(set.mapPos(r.head, 1));
      const from = set.mapPos(r.from, -1);
      const to = set.mapPos(r.to, 1);
      return r.head >= r.anchor ? EditorSelection.range(from, to) : EditorSelection.range(to, from);
    }),
    selection.mainIndex,
  );
}

function lineCommand(style: LineStyle | "code"): Command {
  return (view) => {
    if (view.state.readOnly) return true;
    const { ranges, main } = view.state.selection;
    if (ranges.length === 1 && main.empty) startEntryForInsert(view);
    const state = view.state;
    let set: ChangeSet;
    let selection: EditorSelection;
    if (style === "code") {
      const result = codeBlockChanges(state);
      if (!result) return true;
      const code = state.changes(result.changes);
      set = code;
      // The selection stays on the same text, now between the fences. Both
      // fences go in at the same place on an empty line, so a cursor at the
      // opening one is placed after it by hand.
      const map = (pos: number) => code.mapPos(pos, -1) + (pos === result.open ? result.shift : 0);
      selection = EditorSelection.create(
        state.selection.ranges.map((r) => EditorSelection.range(map(r.anchor), map(r.head))),
        state.selection.mainIndex,
      );
    } else {
      set = state.changes(lineStyleChanges(state, style));
      selection = keepSelection(state.selection, set);
    }
    if (set.empty) return true;
    view.dispatch(state.update({ changes: set, selection, scrollIntoView: true, userEvent: FORMAT }));
    return true;
  };
}

export const toggleHeading1 = lineCommand("h1");
export const toggleHeading2 = lineCommand("h2");
export const toggleHeading3 = lineCommand("h3");
export const toggleBulletList = lineCommand("bullet");
export const toggleNumberedList = lineCommand("numbered");
export const toggleChecklist = lineCommand("task");
export const toggleQuote = lineCommand("quote");
export const toggleCodeBlock = lineCommand("code");

// Clearing: every style goes from the selected text, inline and line
// styles alike, leaving the plain words.

/** Inline styles that clearing removes. Image links stay: they are content. */
const CLEARED = new Set(["StrongEmphasis", "Emphasis", "Strikethrough", "InlineCode", "Link"]);

/**
 * One pass of clearing: the markers of every inline style that overlaps a
 * selection range (a cursor clears its whole line), and the line markup and
 * code fences of the selected lines.
 */
function clearChanges(state: EditorState): ChangeSpec[] {
  const doc = state.doc;
  const tree = treeOf(state);
  const removals: { from: number; to: number }[] = [];
  for (const range of state.selection.ranges) {
    const line = doc.lineAt(range.head);
    const from = range.empty ? line.from : range.from;
    const to = range.empty ? line.to : range.to;
    tree.iterate({
      from,
      to,
      enter: (n) => {
        if (!CLEARED.has(n.name) || n.to <= from || n.from >= to) return;
        if (n.name === "Link") {
          // `[text](url)` becomes `text`.
          const close = n.node.getChildren("LinkMark")[1];
          if (close) removals.push({ from: n.from, to: n.from + 1 }, { from: close.from, to: n.to });
        } else {
          const open = n.node.firstChild;
          const end = n.node.lastChild;
          if (open && end && open.to <= end.from) removals.push(open, end);
        }
      },
    });
  }
  // Drop repeats and anything inside a removal already made (a style inside a link's URL).
  removals.sort((a, b) => a.from - b.from || b.to - a.to);
  const changes: ChangeSpec[] = [];
  let end = -1;
  for (const r of removals) {
    if (r.from < end) continue;
    changes.push({ from: r.from, to: r.to });
    end = r.to;
  }
  return [...changes, ...lineStyleChanges(state, "normal")];
}

/**
 * Removes all styles from the selection, or from the cursor's line. Text
 * that only becomes styled once its markers are gone (`**x**` inside inline
 * code or a code block) is cleared too, by repeating a few passes. One undo
 * step, stamped as an edit like the other styles.
 */
export const clearFormatting: Command = (view) => {
  if (view.state.readOnly) return true;
  const start = view.state;
  let state = start;
  let changes = ChangeSet.empty(start.doc.length);
  for (let pass = 0; pass < 5; pass++) {
    const step = state.changes(clearChanges(state));
    if (step.empty) break;
    // Intermediate states only: no filters, so no edit stamps until the end.
    state = state.update({ changes: step, selection: keepSelection(state.selection, step), filter: false }).state;
    changes = changes.compose(step);
  }
  if (changes.empty) return true;
  view.dispatch(start.update({ changes, selection: state.selection, scrollIntoView: true, userEvent: FORMAT }));
  return true;
};
