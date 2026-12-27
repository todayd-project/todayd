import { EditorSelection, type EditorState, Prec, type Range, StateField, type Text } from "@codemirror/state";
import { ensureSyntaxTree, syntaxTree } from "@codemirror/language";
import { type Command, Decoration, type DecorationSet, EditorView, keymap, WidgetType } from "@codemirror/view";
import { authorOf, isAgent, parseMarker, startEntryForInsert } from "./entries";
import { FORMAT } from "./format";
import { isReading, setReading } from "./markup";

// Markdown tables (`| a | b |`, GFM): shown as a grid while no selection
// touches their lines, and as their markdown while I write with the cursor in
// them, as other rendered markdown is (markup.ts: a text just opened, or left,
// is read, wherever its cursor is). Clicking a cell puts the cursor in
// that cell's text. Tab and Shift+Tab move between cells, Tab in the last
// cell and Enter at the end of a row add a row, and the right-click menu
// inserts a table and adds or deletes rows and columns.
//
// The file stays as typed: commands write minimal pipes (`| a | b |`) and
// never line up a table's columns. Which lines are a table comes from the
// syntax tree; an entry marker or a blank line ends one. Cells are split on
// unescaped pipes here, since the tree has no node for an empty cell.

type Tree = ReturnType<typeof syntaxTree>;
type SyntaxNode = ReturnType<Tree["resolveInner"]>;

/** The tree for the whole document. Day files are small, so parsing to the end is quick. */
function treeOf(state: EditorState): Tree {
  return ensureSyntaxTree(state, state.doc.length, 200) ?? syntaxTree(state);
}

/** One cell of a row: the text between its pipes, spaces included. */
type Cell = { from: number; to: number };

type Row = {
  from: number;
  to: number;
  /** The `| --- |` line under the header. */
  delimiter: boolean;
  cells: Cell[];
  /** Whether a pipe follows the last cell. */
  closed: boolean;
};

type Table = { from: number; to: number; rows: Row[] };

/** Splits a row's line on its unescaped pipes; a leading and a trailing pipe are optional. */
export function splitRow(text: string, offset = 0): { cells: Cell[]; closed: boolean } {
  const pipes: number[] = [];
  for (let i = 0; i < text.length; i++) {
    if (text[i] === "\\") i++;
    else if (text[i] === "|") pipes.push(i);
  }
  const first = text.length - text.trimStart().length;
  const last = text.trimEnd().length - 1;
  const open = pipes[0] === first;
  const closed = pipes.length > (open ? 1 : 0) && pipes[pipes.length - 1] === last;
  // Cells lie between bounds: the pipes, and the line's ends where it has none.
  const bounds = [...(open ? [] : [-1]), ...pipes, ...(closed ? [] : [text.length])];
  const cells: Cell[] = [];
  for (let i = 0; i + 1 < bounds.length; i++) cells.push({ from: offset + bounds[i] + 1, to: offset + bounds[i + 1] });
  return { cells, closed };
}

function tablesIn(state: EditorState): Table[] {
  const doc = state.doc;
  const tables: Table[] = [];
  treeOf(state).iterate({
    enter: (n) => {
      if (n.name !== "Table") return;
      const rows: Row[] = [];
      for (let ln = doc.lineAt(n.from).number; ln <= doc.lineAt(n.to).number; ln++) {
        const line = doc.line(ln);
        rows.push({ from: line.from, to: line.to, delimiter: rows.length === 1, ...splitRow(line.text, line.from) });
      }
      tables.push({ from: rows[0].from, to: rows[rows.length - 1].to, rows });
      return false;
    },
  });
  return tables;
}

/** The table, row and cell the cursor at `pos` is in, or null. */
function locate(state: EditorState, pos: number): { table: Table; row: number; cell: number } | null {
  const table = tablesIn(state).find((t) => pos >= t.from && pos <= t.to);
  if (!table) return null;
  const row = table.rows.findIndex((r) => pos >= r.from && pos <= r.to);
  const { cells } = table.rows[row];
  let cell = cells.findIndex((c) => pos <= c.to);
  if (cell < 0) cell = cells.length - 1;
  return { table, row, cell: Math.max(0, cell) };
}

/** Whether the cursor is in a table: the right-click menu then offers its row and column items. */
export function inTable(state: EditorState): boolean {
  return locate(state, state.selection.main.head) !== null;
}

/** A cell's text without its spaces; an empty cell gives a cursor between its spaces. */
function cellText(doc: Text, cell: Cell): { from: number; to: number } {
  const text = doc.sliceString(cell.from, cell.to);
  const start = cell.from + (text.length - text.trimStart().length);
  const end = cell.to - (text.length - text.trimEnd().length);
  if (start < end) return { from: start, to: end };
  const mid = cell.from + Math.min(1, cell.to - cell.from);
  return { from: mid, to: mid };
}

// The grid.

/** Inline markdown in a cell, as plain data so widgets can be compared. */
type Piece = string | { tag: string; className?: string; children: Piece[] };

const TAGS: Record<string, string> = {
  StrongEmphasis: "strong",
  Emphasis: "em",
  Strikethrough: "s",
  InlineCode: "code",
};
const MARKS = new Set(["EmphasisMark", "CodeMark", "StrikethroughMark", "LinkMark", "URL", "LinkTitle", "LinkLabel"]);

/** The pieces of `from`..`to` inside `node`: its text, styled by the inline nodes in it, markers left out. */
function pieces(doc: Text, node: SyntaxNode, from: number, to: number): Piece[] {
  const out: Piece[] = [];
  let at = from;
  for (let child = node.firstChild; child; child = child.nextSibling) {
    if (child.to <= from || child.from >= to) continue;
    if (child.from > at) out.push(doc.sliceString(at, child.from));
    at = child.to;
    if (MARKS.has(child.name)) continue;
    if (child.name === "Escape") out.push(doc.sliceString(child.from + 1, child.to));
    else if (child.name === "Link") {
      // `[text](url)`: the text, between the first two marks.
      const marks = child.getChildren("LinkMark");
      if (marks.length >= 2) out.push({ tag: "span", className: "cm-table-link", children: pieces(doc, child, marks[0].to, marks[1].from) });
      else out.push(doc.sliceString(child.from, child.to));
    } else if (child.name in TAGS) out.push({ tag: TAGS[child.name], children: pieces(doc, child, child.from, child.to) });
    else out.push(...pieces(doc, child, child.from, child.to));
  }
  if (at < to) out.push(doc.sliceString(at, to));
  return out;
}

type GridCell = { pieces: Piece[]; /** Where a click puts the cursor, from the table's start. */ target: number };
type GridRow = { header: boolean; cells: GridCell[] };

function gridOf(state: EditorState, tree: Tree, table: Table): GridRow[] {
  const doc = state.doc;
  const rows: GridRow[] = [];
  table.rows.forEach((row, i) => {
    if (row.delimiter) return;
    const cells = row.cells.map((cell) => {
      const text = cellText(doc, cell);
      let node: SyntaxNode | null = null;
      if (text.from < text.to) {
        for (let n: SyntaxNode | null = tree.resolveInner(text.from, 1); n; n = n.parent) {
          if (n.name === "TableCell") {
            node = n;
            break;
          }
        }
      }
      return {
        pieces: node ? pieces(doc, node, node.from, node.to) : text.from < text.to ? [doc.sliceString(text.from, text.to)] : [],
        target: text.from - table.from,
      };
    });
    rows.push({ header: i === 0, cells });
  });
  return rows;
}

function render(parent: HTMLElement, list: Piece[]) {
  for (const piece of list) {
    if (typeof piece === "string") parent.append(piece);
    else {
      const el = parent.appendChild(document.createElement(piece.tag));
      if (piece.className) el.className = piece.className;
      render(el, piece.children);
    }
  }
}

class GridWidget extends WidgetType {
  readonly key: string;

  constructor(
    readonly rows: GridRow[],
    /** The classes of the post it is in (`postClass`). */
    readonly post = "",
  ) {
    super();
    this.key = JSON.stringify(rows);
  }

  eq(other: GridWidget) {
    return this.key === other.key && this.post === other.post;
  }

  toDOM(view: EditorView) {
    const wrap = document.createElement("div");
    // In a reply the grid keeps the reply's indent, bar and tint, as its
    // lines have them (the developer's screenshot, 2026-11-14: a table in
    // the agent's answer stood at the left edge, breaking the thread's bar).
    wrap.className = `cm-table ${this.post}`.trimEnd();
    const table = wrap.appendChild(document.createElement("table"));
    const columns = Math.max(...this.rows.map((r) => r.cells.length));
    for (const row of this.rows) {
      const tr = table.appendChild(document.createElement("tr"));
      // GFM gives every row the header's cells; a short row gets empty ones.
      for (let i = 0; i < columns; i++) {
        const cell = row.cells[i];
        const td = tr.appendChild(document.createElement(row.header ? "th" : "td"));
        if (!cell) continue;
        render(td, cell.pieces);
        // A click puts the cursor in this cell's text, which shows the
        // table's markdown. preventDefault keeps the editor from placing the
        // cursor by the click position, which is the widget's edge.
        td.addEventListener("mousedown", (e) => {
          if (e.button !== 0) return;
          e.preventDefault();
          view.dispatch({ selection: { anchor: view.posAtDOM(wrap) + cell.target }, effects: setReading.of(false) });
          view.focus();
        });
      }
    }
    return wrap;
  }

  ignoreEvent() {
    return true;
  }
}

/**
 * The classes of the post the text at `pos` is in, as its lines have them
 * (entries.ts): a reply's, the agent's reply's, or none in an entry's own text.
 */
function postClass(state: EditorState, pos: number): string {
  const doc = state.doc;
  for (let n = doc.lineAt(pos).number - 1; n >= 1; n--) {
    const text = doc.line(n).text;
    if (!text.startsWith("<!-- ")) continue;
    const marker = parseMarker(text);
    if (!marker) continue;
    if (marker.kind !== "reply") return "";
    const id = authorOf(marker.rest);
    return id !== null && isAgent(id) ? "cm-reply-line cm-agent-line" : "cm-reply-line";
  }
  return "";
}

/** Whether I'm writing with a selection in the table: it shows its markdown. */
function touched(state: EditorState, table: Table): boolean {
  // Never in a text that is only read (an article): a tap in its table isn't writing.
  // Nor in one I'm reading: a search result opened with the cursor on a word of a table showed its pipes (2026-12-26).
  return !state.readOnly && !isReading(state) && state.selection.ranges.some((r) => r.from <= table.to && r.to >= table.from);
}

/** The grids for the tables no selection touches; exported for checks outside the editor. */
export function build(state: EditorState): DecorationSet {
  const tree = treeOf(state);
  const ranges: Range<Decoration>[] = [];
  for (const table of tablesIn(state)) {
    if (touched(state, table)) continue;
    ranges.push(Decoration.replace({ widget: new GridWidget(gridOf(state, tree, table), postClass(state, table.from)), block: true }).range(table.from, table.to));
  }
  return Decoration.set(ranges);
}

// Block decorations (whole replaced lines) must come from a StateField. The
// tree can finish parsing after the transaction that changed the text, so a
// changed tree counts too.
const grids = StateField.define<DecorationSet>({
  create: build,
  update: (value, tr) =>
    tr.docChanged || tr.selection || isReading(tr.state) !== isReading(tr.startState) || syntaxTree(tr.state) !== syntaxTree(tr.startState) ? build(tr.state) : value,
  provide: (field) => EditorView.decorations.from(field),
});

// Commands.

/** An empty row with `columns` cells. */
const emptyRow = (columns: number) => "|" + "  |".repeat(columns);

function selectCell(view: EditorView, cell: Cell) {
  const { from, to } = cellText(view.state.doc, cell);
  view.dispatch({ selection: EditorSelection.range(from, to), effects: setReading.of(false), scrollIntoView: true });
}

/** Adds an empty row after `row` and puts the cursor in its first cell. */
function addRowAfter(view: EditorView, table: Table, row: Row) {
  const columns = table.rows[0].cells.length;
  const at = row.to;
  view.dispatch({
    changes: { from: at, insert: "\n" + emptyRow(columns) },
    selection: { anchor: at + 3 },
    scrollIntoView: true,
    userEvent: FORMAT,
  });
}

/** Tab: the next cell's text, selected; in the last cell, a new row. */
const nextCell: Command = (view) => {
  const { main, ranges } = view.state.selection;
  if (ranges.length > 1) return false;
  const at = locate(view.state, main.head);
  if (!at) return false;
  const { table, row, cell } = at;
  const cells = table.rows[row].cells;
  if (cell + 1 < cells.length) selectCell(view, cells[cell + 1]);
  else {
    const next = table.rows.findIndex((r, i) => i > row && !r.delimiter);
    if (next >= 0) selectCell(view, table.rows[next].cells[0]);
    else if (!view.state.readOnly) addRowAfter(view, table, table.rows[row]);
  }
  return true;
};

/** Shift+Tab: the previous cell's text, selected. */
const previousCell: Command = (view) => {
  const { main, ranges } = view.state.selection;
  if (ranges.length > 1) return false;
  const at = locate(view.state, main.head);
  if (!at) return false;
  const { table, row, cell } = at;
  if (cell > 0) selectCell(view, table.rows[row].cells[cell - 1]);
  else {
    // The row above, past the line under the header.
    const above = table.rows[row - 1]?.delimiter ? table.rows[0] : table.rows[row - 1];
    if (above && row > 0) selectCell(view, above.cells[above.cells.length - 1]);
  }
  return true;
};

/**
 * Enter in a row adds a row under it, wherever the cursor is in the row (a
 * line break would split the row). On an empty last row it ends the table
 * instead: the row is cleared, leaving the cursor on an empty line under the
 * table. So after the last row is filled, Enter twice ends the table. On the
 * line under the header, Enter is as usual.
 */
const enterInTable: Command = (view) => {
  const { state } = view;
  const { main, ranges } = state.selection;
  if (state.readOnly || ranges.length > 1 || !main.empty) return false;
  const at = locate(state, main.head);
  if (!at) return false;
  const { table, row } = at;
  const current = table.rows[row];
  if (current.delimiter) return false;
  const empty = row > 1 && current.cells.every((c) => state.sliceDoc(c.from, c.to).trim() === "");
  if (empty && row === table.rows.length - 1) {
    view.dispatch({ changes: { from: current.from, to: current.to }, selection: { anchor: current.from }, userEvent: FORMAT });
  } else addRowAfter(view, table, current);
  return true;
};

/**
 * Inserts a table with two columns, a header and one row, and puts the
 * cursor in its first header cell. It goes on the cursor's line if blank,
 * else under it; a blank line follows when text comes right after, which
 * would otherwise become a row of the table.
 */
export const insertTable: Command = (view) => {
  if (view.state.readOnly) return true;
  startEntryForInsert(view);
  const { doc, selection } = view.state;
  const line = doc.lineAt(selection.main.head);
  const blank = line.text.trim() === "";
  const textAfter = line.number < doc.lines && doc.line(line.number + 1).text.trim() !== "";
  const table = ["|  |  |", "| --- | --- |", "|  |  |"].join("\n");
  const insert = (blank ? "" : "\n") + table + (textAfter ? "\n" : "");
  const from = blank ? line.from : line.to;
  view.dispatch({
    changes: { from, to: line.to, insert },
    selection: { anchor: from + (blank ? 0 : 1) + 2 },
    scrollIntoView: true,
    userEvent: FORMAT,
  });
  return true;
};

/** Adds an empty column after the cursor's cell, in every row. */
export const addColumn: Command = (view) => {
  const { state } = view;
  const at = locate(state, state.selection.main.head);
  if (!at || state.readOnly) return true;
  const { table, cell, row } = at;
  const changes = table.rows.flatMap((r) => {
    const c = r.cells[cell];
    if (!c) return [];
    const text = r.delimiter ? " --- " : "  ";
    // After the cell's closing pipe, or a new pipe when it has none.
    return [{ from: c.to, insert: c.to === r.to ? ` |${text}` : `|${text}` }];
  });
  const set = state.changes(changes);
  // The cursor goes between the new header or row cell's spaces.
  const c = table.rows[row].cells[cell];
  const skip = c.to === table.rows[row].to ? 3 : 2;
  view.dispatch({ changes: set, selection: { anchor: set.mapPos(c.to, -1) + skip }, scrollIntoView: true, userEvent: FORMAT });
  return true;
};

/**
 * Deletes the cursor's row, which puts the cursor in the row that takes its
 * place (or the one above). The header and the line under it stay.
 */
export const deleteRow: Command = (view) => {
  const { state } = view;
  const at = locate(state, state.selection.main.head);
  if (!at || state.readOnly || at.row < 2) return true;
  const r = at.table.rows[at.row];
  view.dispatch({ changes: { from: r.from - 1, to: r.to }, selection: { anchor: r.from - 1 }, userEvent: FORMAT });
  const now = locate(view.state, r.from - 1);
  if (now) {
    const row = now.table.rows[Math.min(at.row, now.table.rows.length - 1)];
    const target = row.delimiter ? now.table.rows[0] : row;
    view.dispatch({ selection: { anchor: cellText(view.state.doc, target.cells[0]).from } });
  }
  return true;
};

/** Deletes the cursor's column, in every row; a table keeps at least one. */
export const deleteColumn: Command = (view) => {
  const { state } = view;
  const at = locate(state, state.selection.main.head);
  if (!at || state.readOnly || at.table.rows[0].cells.length < 2) return true;
  const { table, cell } = at;
  const changes = table.rows.flatMap((r) => {
    const c = r.cells[cell];
    if (!c) return [];
    // The cell with the pipe after it, or before it for a last cell without one.
    const pipeAfter = cell < r.cells.length - 1 || r.closed;
    return [pipeAfter ? { from: c.from, to: c.to + 1 } : { from: c.from - 1, to: c.to }];
  });
  const set = state.changes(changes);
  view.dispatch({ changes: set, selection: { anchor: set.mapPos(state.selection.main.head) }, userEvent: FORMAT });
  return true;
};

// Before the markdown keymap (which continues lists on Enter) and Tab's indent.
const tableKeys = Prec.highest(
  keymap.of([
    { key: "Tab", run: nextCell },
    { key: "Shift-Tab", run: previousCell },
    { key: "Enter", run: enterInTable },
  ]),
);

export const tables = [grids, tableKeys];
