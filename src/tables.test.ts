// @vitest-environment jsdom
//
// Tables (tables.ts): when the grid shows, and the commands that add and
// delete rows and columns without lining up pipes.

import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { EditorSelection, EditorState } from "@codemirror/state";
import { EditorView, runScopeHandlers } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import { hideMarkup } from "./markup";
import { addColumn, build, deleteColumn, deleteRow, inTable, insertTable, splitRow, tables } from "./tables";

const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((v) => v.destroy()));

function open(doc: string, cursor = doc.length, readOnly = false): EditorView {
  const state = EditorState.create({
    doc,
    selection: { anchor: cursor },
    extensions: [markdown({ base: markdownLanguage }), tables, EditorState.readOnly.of(readOnly)],
  });
  const view = new EditorView({ state, parent: document.body });
  views.push(view);
  return view;
}

const text = (view: EditorView) => view.state.doc.toString();
const key = (view: EditorView, name: string, shiftKey = false) =>
  runScopeHandlers(view, new KeyboardEvent("keydown", { key: name, shiftKey }), "editor");
const selected = (view: EditorView) => view.state.sliceDoc(view.state.selection.main.from, view.state.selection.main.to);

const TABLE = "| a | b |\n| --- | --- |\n| 1 | 2 |";

/** The ranges the grid replaces. */
function grids(state: EditorState): { from: number; to: number }[] {
  const out: { from: number; to: number }[] = [];
  build(state).between(0, state.doc.length, (from, to) => void out.push({ from, to }));
  return out;
}

describe("splitting a row", () => {
  it("takes the leading and trailing pipes as optional", () => {
    expect(splitRow("| a | b |")).toEqual({ cells: [{ from: 1, to: 4 }, { from: 5, to: 8 }], closed: true });
    expect(splitRow("a | b")).toEqual({ cells: [{ from: 0, to: 2 }, { from: 3, to: 5 }], closed: false });
  });

  it("keeps escaped pipes in their cell", () => {
    expect(splitRow("| a \\| b | c |").cells).toHaveLength(2);
  });
});

describe("the grid", () => {
  it("shows when no selection touches the table", () => {
    const doc = `intro\n\n${TABLE}\n\nafter`;
    const from = doc.indexOf("|");
    const state = open(doc, 0).state;
    expect(grids(state)).toEqual([{ from, to: from + TABLE.length }]);
  });

  it("keeps a reply's indent, bar and tint, and an entry's own table has none", () => {
    const doc = `<!-- entry 09:00 -->\nmine\n\n${TABLE}\n<!-- reply 09:01 -->\nmy reply\n\n${TABLE}\n<!-- reply 09:02 by a1 "Iris" -->\nMonthly totals\n\n${TABLE}\n`;
    const view = open(doc, 0);
    const classes = [...view.dom.querySelectorAll(".cm-table")].map((t) => t.className);
    expect(classes).toEqual(["cm-table", "cm-table cm-reply-line", "cm-table cm-reply-line cm-agent-line"]);
  });

  it("gives way to the markdown when the cursor is in the table", () => {
    const doc = `intro\n\n${TABLE}\n\nafter`;
    expect(grids(open(doc, doc.indexOf("2")).state)).toEqual([]);
    // On the line just above, it stays a grid.
    expect(grids(open(doc, 6).state)).toHaveLength(1);
  });

  it("ends at an entry marker", () => {
    const doc = `<!-- entry 07:00 -->\n${TABLE}\n<!-- entry 08:00 -->\nhi`;
    const from = doc.indexOf("|");
    expect(grids(open(doc, doc.length).state)).toEqual([{ from, to: from + TABLE.length }]);
  });

  it("shows on a read-only day", () => {
    expect(grids(open(`${TABLE}\n\nx`, TABLE.length + 2, true).state)).toHaveLength(1);
  });

  it("draws cells with their inline styles and no markers", () => {
    const doc = "| **b** | `c` |\n| --- | --- |\n| [x](https://e.com) | \\| |\n\nend";
    const view = open(doc, doc.length);
    const cells = [...view.dom.querySelectorAll(".cm-table th, .cm-table td")].map((c) => c.innerHTML);
    expect(cells).toEqual(["<strong>b</strong>", "<code>c</code>", '<span class="cm-table-link">x</span>', "|"]);
  });

  it("puts the cursor in the clicked cell's text", () => {
    const doc = `${TABLE}\n\nend`;
    const view = open(doc, doc.length);
    const cell = view.dom.querySelectorAll(".cm-table td")[1];
    cell.dispatchEvent(new MouseEvent("mousedown", { button: 0, bubbles: true }));
    expect(view.state.selection.main.head).toBe(doc.indexOf("2"));
    expect(grids(view.state)).toEqual([]);
  });
});

describe("moving between cells", () => {
  it("selects the next and previous cell's text with Tab and Shift+Tab", () => {
    const view = open(TABLE, 2);
    expect(key(view, "Tab")).toBe(true);
    expect(selected(view)).toBe("b");
    key(view, "Tab");
    expect(selected(view)).toBe("1");
    key(view, "Tab", true);
    expect(selected(view)).toBe("b");
  });

  it("adds a row with Tab in the last cell", () => {
    const view = open(TABLE, TABLE.length);
    key(view, "Tab");
    expect(text(view)).toBe(`${TABLE}\n|  |  |`);
    expect(view.state.selection.main.head).toBe(TABLE.length + 3);
  });

  it("adds a row with Enter at the end of a row, and ends the table on an empty last row", () => {
    const view = open(`${TABLE}\n\nafter`, TABLE.length);
    key(view, "Enter");
    expect(text(view)).toBe(`${TABLE}\n|  |  |\n\nafter`);
    view.dispatch({ selection: { anchor: TABLE.length + 8 } });
    key(view, "Enter");
    expect(text(view)).toBe(`${TABLE}\n\n\nafter`);
    expect(view.state.selection.main.head).toBe(TABLE.length + 1);
  });

  it("ends the table with Enter twice after the last row, wherever the cursor is in it", () => {
    const view = open(`${TABLE}\n\nafter`, TABLE.length - 4);
    key(view, "Enter");
    expect(text(view)).toBe(`${TABLE}\n|  |  |\n\nafter`);
    // The cursor is in the new row's first cell, not at its end.
    key(view, "Enter");
    expect(text(view)).toBe(`${TABLE}\n\n\nafter`);
    expect(view.state.selection.main.head).toBe(TABLE.length + 1);
  });

  it("leaves Tab alone outside a table", () => {
    const view = open(`x\n\n${TABLE}`, 0);
    expect(key(view, "Tab")).toBe(false);
  });
});

describe("table commands", () => {
  it("insert a table on a blank line, with a blank line before text that follows", () => {
    const view = open("first\n\nnext", 6);
    insertTable(view);
    expect(text(view)).toBe("first\n|  |  |\n| --- | --- |\n|  |  |\n\nnext");
    expect(view.state.selection.main.head).toBe(8);
    expect(inTable(view.state)).toBe(true);
  });

  it("insert a table under a line of text", () => {
    const view = open("first", 2);
    insertTable(view);
    expect(text(view)).toBe("first\n|  |  |\n| --- | --- |\n|  |  |");
  });

  it("add a column after the cursor's cell", () => {
    const view = open(TABLE, 2);
    addColumn(view);
    expect(text(view)).toBe("| a |  | b |\n| --- | --- | --- |\n| 1 |  | 2 |");
    expect(view.state.selection.main.head).toBe(6);
  });

  it("add a column to rows without a closing pipe", () => {
    const view = open("a | b\n--- | ---\n1 | 2", 4);
    addColumn(view);
    expect(text(view)).toBe("a | b |  \n--- | --- | --- \n1 | 2 |  ");
  });

  it("delete a column, leaving the rest as typed", () => {
    const view = open("|a|  b  |\n|---|:-:|\n|1|2|", 1);
    deleteColumn(view);
    expect(text(view)).toBe("|  b  |\n|:-:|\n|2|");
    deleteColumn(view);
    expect(text(view)).toBe("|  b  |\n|:-:|\n|2|");
  });

  it("delete a row but never the header", () => {
    const doc = `${TABLE}\n| 3 | 4 |`;
    const view = open(doc, doc.indexOf("1"));
    deleteRow(view);
    expect(text(view)).toBe("| a | b |\n| --- | --- |\n| 3 | 4 |");
    expect(view.state.selection.main.head).toBe(text(view).indexOf("3"));
    view.dispatch({ selection: EditorSelection.cursor(2) });
    deleteRow(view);
    expect(text(view)).toBe("| a | b |\n| --- | --- |\n| 3 | 4 |");
  });

  it("change nothing on a read-only day", () => {
    const view = open(TABLE, 2, true);
    addColumn(view);
    insertTable(view);
    expect(text(view)).toBe(TABLE);
  });
});

describe("a table in a text being read (2026-12-26)", () => {
  const read = (doc: string, cursor: number) => {
    const state = EditorState.create({ doc, selection: { anchor: cursor }, extensions: [markdown({ base: markdownLanguage }), hideMarkup, tables] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    return view;
  };
  const drawn = (view: EditorView) => view.dom.querySelectorAll(".cm-table").length;

  it("is a grid with the cursor in it: opened from a search, or on the first line", () => {
    const doc = `intro\n\n${TABLE}\n\nafter`;
    const view = read(doc, 0);
    view.dispatch({ selection: { anchor: doc.indexOf("2") } });
    expect(drawn(view)).toBe(1);
    expect(drawn(read(`${TABLE}\n\nafter`, 0))).toBe(1);
  });

  it("shows its markdown at a press in a cell, and stays so though the page was scrolled just before", () => {
    vi.useFakeTimers();
    const view = read(`${TABLE}\n\nafter`, 0);
    view.scrollDOM.dispatchEvent(new Event("scroll"));
    vi.advanceTimersByTime(1000);
    view.dom.querySelectorAll(".cm-table td")[1].dispatchEvent(new MouseEvent("mousedown", { button: 0, bubbles: true }));
    expect(drawn(view)).toBe(0);
    vi.advanceTimersByTime(5000);
    expect(drawn(view)).toBe(0);
    vi.useRealTimers();
  });

  it("is a grid again once the text is left", () => {
    vi.useFakeTimers();
    const view = read(`${TABLE}\n\nafter`, 0);
    view.dom.querySelectorAll(".cm-table td")[1].dispatchEvent(new MouseEvent("mousedown", { button: 0, bubbles: true }));
    vi.advanceTimersByTime(50);
    expect(drawn(view)).toBe(0);
    view.contentDOM.dispatchEvent(new FocusEvent("blur"));
    vi.advanceTimersByTime(50);
    expect(drawn(view)).toBe(1);
    vi.useRealTimers();
  });
});
