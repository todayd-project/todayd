// Moving a line of the week's plan to another day by dragging it
// (docs/areas/plan.md, "The page"): a grip shows beside the row the pointer
// is over; held and dragged, it carries the row (the line and the lines
// indented under it) to where a line shows between two rows of any card, the
// week's own list included, or of its own card to reorder it. The change is
// one edit of the plan's text, so it saves, syncs and undoes as typing does.

import { EditorState, type ChangeSpec, type Extension } from "@codemirror/state";
import { EditorView, ViewPlugin } from "@codemirror/view";
import { sectionDay, sectionsOf, type SectionSpan } from "./sections";
import { t } from "./i18n";

/** A row of a card's list: a line that starts at the margin, with the lines under it that don't. */
export type PlanRow = { from: number; to: number; text: string };

/** A line with nothing written: empty, or a bare bullet or box. */
const isBlank = (line: string) => /^\s*([-*+]\s*(\[[ xX]\])?)?\s*$/.test(line);

/** What an emptied list keeps: one box to write by, as a new plan has. */
const START = "- [ ] ";

/** Where a card's list is in the document: from the line under its bar through its last line with text; `null` when it has none. */
function body(state: EditorState, span: SectionSpan): { from: number; to: number } | null {
  if (span.textEnd <= span.barTo) return null;
  return { from: state.doc.lineAt(span.barTo).to + 1, to: span.textEnd };
}

/** The rows of the card `span`, top to bottom. */
export function rowsOf(state: EditorState, span: SectionSpan): PlanRow[] {
  const range = body(state, span);
  if (!range) return [];
  const rows: PlanRow[] = [];
  const first = state.doc.lineAt(range.from).number;
  const last = state.doc.lineAt(range.to).number;
  for (let n = first; n <= last; n++) {
    const line = state.doc.line(n);
    const under = /^\s/.test(line.text) || line.text === "";
    if (rows.length && under) {
      const row = rows[rows.length - 1];
      row.to = line.to;
      row.text += `\n${line.text}`;
    } else rows.push({ from: line.from, to: line.to, text: line.text });
  }
  return rows;
}

/** A row by its card and place in it. */
export type RowAt = { section: number; row: number };

/** The row at document position `pos`, if it is one to move: not a card's bar, nor a line with nothing written. */
export function rowAt(state: EditorState, pos: number): RowAt | null {
  const spans = sectionsOf(state);
  const section = spans.findIndex((span) => pos > span.barTo && pos <= span.textEnd);
  if (section < 0) return null;
  const rows = rowsOf(state, spans[section]);
  const row = rows.findIndex((r) => pos >= r.from && pos <= r.to);
  return row >= 0 && !isBlank(rows[row].text) ? { section, row } : null;
}

/**
 * The edit that moves the row `from` to stand before row `to.row` of card
 * `to.section` (after its last row when `to.row` is the number of rows);
 * `null` when that is where it is. A list the row leaves empty keeps a box
 * to write by; a list it comes to loses the empty box it had.
 */
export function moveRow(state: EditorState, from: RowAt, to: RowAt): ChangeSpec[] | null {
  const spans = sectionsOf(state);
  const source = spans[from.section];
  const target = spans[to.section];
  if (!source || !target) return null;
  const sourceRows = rowsOf(state, source);
  const moved = sourceRows[from.row];
  if (!moved) return null;
  const write = (span: SectionSpan, rows: string[]): ChangeSpec => {
    const range = body(state, span);
    const text = (rows.length ? rows : [START]).join("\n");
    return range ? { from: range.from, to: range.to, insert: text } : { from: span.barTo, insert: `\n${text}` };
  };
  const texts = (rows: PlanRow[]) => rows.map((r) => r.text);
  if (from.section === to.section) {
    if (to.row === from.row || to.row === from.row + 1) return null;
    const rows = texts(sourceRows);
    rows.splice(from.row, 1);
    rows.splice(to.row > from.row ? to.row - 1 : to.row, 0, moved.text);
    return [write(source, rows)];
  }
  const left = texts(sourceRows);
  left.splice(from.row, 1);
  const targetRows = rowsOf(state, target);
  // The empty boxes above where it lands go with those elsewhere: its place among the written rows stays.
  const before = targetRows.slice(0, to.row).filter((r) => !isBlank(r.text));
  const after = targetRows.slice(to.row).filter((r) => !isBlank(r.text));
  return [write(source, left), write(target, [...texts(before), moved.text, ...texts(after)])];
}

/** Where a row would land for a pointer at height `y` (a client coordinate): the card and the row it would stand before, with the height to draw the line at. */
function dropAt(view: EditorView, y: number): (RowAt & { top: number }) | null {
  const content = view.contentDOM.getBoundingClientRect();
  const pos = view.posAtCoords({ x: content.left + 48, y }, false);
  const { state } = view;
  const spans = sectionsOf(state);
  const section = spans.findIndex((span) => pos >= span.from && pos < span.end);
  if (section < 0) return null;
  const span = spans[section];
  const rows = rowsOf(state, span);
  const edge = (at: number, side: "top" | "bottom") => view.coordsAtPos(at, side === "top" ? 1 : -1)?.[side] ?? y;
  // On the card's bar: the top of its list.
  if (pos <= span.barTo || rows.length === 0) return { section, row: 0, top: rows.length ? edge(rows[0].from, "top") : edge(span.barTo, "bottom") };
  const row = rows.findIndex((r) => pos <= r.to);
  if (row < 0) return { section, row: rows.length, top: edge(rows[rows.length - 1].to, "bottom") };
  const top = edge(rows[row].from, "top");
  const bottom = edge(rows[row].to, "bottom");
  return y < (top + bottom) / 2 ? { section, row, top } : { section, row: row + 1, top: bottom };
}

/** The grip's side: a square. */
const SIZE = 24;
/**
 * How far in from a card's left edge the grip starts: where a day's emoji
 * does (the bar's 12px padding less the emoji's 4px; the developer,
 * 2026-12-27: "the drag button should left align with emojis").
 */
const INSET = 8;
/** Where a row's text starts in a card of the plan: past the grip. */
const INDENT = INSET + SIZE + 4;

const GRIP =
  '<svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true"><circle cx="9" cy="6" r="1.6"/><circle cx="15" cy="6" r="1.6"/><circle cx="9" cy="12" r="1.6"/><circle cx="15" cy="12" r="1.6"/><circle cx="9" cy="18" r="1.6"/><circle cx="15" cy="18" r="1.6"/></svg>';

const drag = ViewPlugin.fromClass(
  class {
    grip: HTMLElement;
    line: HTMLElement;
    ghost: HTMLElement;
    /** The row the grip is beside. */
    over: RowAt | null = null;
    /** The row being carried, and where it would land. */
    carried: RowAt | null = null;
    drop: RowAt | null = null;

    constructor(readonly view: EditorView) {
      this.grip = document.createElement("div");
      this.grip.className = "cm-plan-grip";
      this.grip.title = t("Drag to another day");
      this.grip.innerHTML = GRIP;
      this.line = document.createElement("div");
      this.line.className = "cm-plan-drop";
      this.ghost = document.createElement("div");
      this.ghost.className = "cm-plan-ghost";
      for (const el of [this.grip, this.line, this.ghost]) {
        el.style.display = "none";
        view.dom.appendChild(el);
      }
      // The grip shows where to take hold; the hold itself is anywhere in the row's margin, so a finger,
      // which never hovers, can take it too.
      view.dom.addEventListener("pointerdown", this.start, true);
      view.dom.addEventListener("mousemove", this.hover);
      view.dom.addEventListener("mouseleave", this.leave);
      view.scrollDOM.addEventListener("scroll", this.leave);
    }

    update() {
      // The text changed under the grip: it comes back with the next move of the pointer.
      if (!this.carried) this.hide();
    }

    hide() {
      this.over = null;
      this.grip.style.display = "none";
    }

    leave = () => {
      if (!this.carried) this.hide();
    };

    /** A length along the page, from the window's coordinates to the editor's own. */
    place(el: HTMLElement, left: number, top: number) {
      const box = this.view.dom.getBoundingClientRect();
      el.style.left = `${left - box.left}px`;
      el.style.top = `${top - box.top}px`;
    }

    /** The row at the pointer's height, with where its first line starts on screen. */
    rowUnder(e: MouseEvent): { at: RowAt; row: PlanRow; start: { left: number; top: number; bottom: number } } | null {
      if (this.view.state.readOnly || !this.view.state.facet(sectionDay).plan) return null;
      const content = this.view.contentDOM.getBoundingClientRect();
      if (e.clientX < content.left || e.clientX > content.right) return null;
      const pos = this.view.posAtCoords({ x: content.left + 48, y: e.clientY }, false);
      const at = rowAt(this.view.state, pos);
      const row = at && rowsOf(this.view.state, sectionsOf(this.view.state)[at.section])[at.row];
      const start = row && this.view.coordsAtPos(row.from, 1);
      return at && row && start ? { at, row, start } : null;
    }

    /** Where the grip of a row starts on screen: `INSET` in from its card's edge, which is its line's. */
    gripLeft(row: PlanRow): number {
      const node = this.view.domAtPos(row.from).node;
      const line = (node instanceof Element ? node : node.parentElement)?.closest(".cm-line");
      return (line ?? this.view.contentDOM).getBoundingClientRect().left + INSET;
    }

    hover = (e: MouseEvent) => {
      if (this.carried) return;
      const under = this.rowUnder(e);
      if (!under) return this.hide();
      this.over = under.at;
      this.grip.style.display = "";
      // In the row's indentation, under the card's emoji.
      this.place(this.grip, this.gripLeft(under.row), under.start.top + (under.start.bottom - under.start.top - SIZE) / 2);
    };

    start = (e: PointerEvent) => {
      if (e.button !== 0 || this.carried) return;
      const under = this.rowUnder(e);
      // Only a press where the grip is: the row's own text is for the cursor.
      if (!under) return;
      const left = this.gripLeft(under.row);
      if (e.clientX < left - 2 || e.clientX >= left + SIZE + 2) return;
      e.preventDefault();
      e.stopPropagation();
      this.carried = under.at;
      this.ghost.textContent = under.row.text.split("\n")[0].replace(/^[-*+]\s*(\[[ xX]\]\s*)?/, "");
      window.addEventListener("pointermove", this.move, true);
      window.addEventListener("pointerup", this.end, true);
      window.addEventListener("pointercancel", this.cancel, true);
      window.addEventListener("keydown", this.key, true);
      this.view.dom.classList.add("cm-plan-dragging");
      this.move(e);
    };

    move = (e: PointerEvent) => {
      if (!this.carried) return;
      this.ghost.style.display = "";
      this.place(this.ghost, e.clientX + 12, e.clientY + 8);
      const at = dropAt(this.view, e.clientY);
      // Where it is already is no move: no line there.
      this.drop = at && moveRow(this.view.state, this.carried, at) ? at : null;
      if (!at || !this.drop) {
        this.line.style.display = "none";
        return;
      }
      const content = this.view.contentDOM.getBoundingClientRect();
      this.line.style.display = "";
      this.line.style.width = `${content.width - 24}px`;
      this.place(this.line, content.left + 12, at.top - 1);
      // Near the page's top or bottom edge the page scrolls, to reach a day out of view.
      const scroller = this.view.scrollDOM.getBoundingClientRect();
      if (e.clientY < scroller.top + 40) this.view.scrollDOM.scrollTop -= 12;
      else if (e.clientY > scroller.bottom - 40) this.view.scrollDOM.scrollTop += 12;
    };

    end = () => {
      const changes = this.carried && this.drop ? moveRow(this.view.state, this.carried, this.drop) : null;
      this.cancel();
      if (changes) this.view.dispatch({ changes, userEvent: "move.plan" });
    };

    key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      this.cancel();
    };

    cancel = () => {
      this.carried = null;
      this.drop = null;
      this.line.style.display = "none";
      this.ghost.style.display = "none";
      window.removeEventListener("pointermove", this.move, true);
      window.removeEventListener("pointerup", this.end, true);
      window.removeEventListener("pointercancel", this.cancel, true);
      window.removeEventListener("keydown", this.key, true);
      this.view.dom.classList.remove("cm-plan-dragging");
      this.hide();
    };

    destroy() {
      this.cancel();
      this.view.dom.removeEventListener("pointerdown", this.start, true);
      this.view.dom.removeEventListener("mousemove", this.hover);
      this.view.dom.removeEventListener("mouseleave", this.leave);
      this.view.scrollDOM.removeEventListener("scroll", this.leave);
      for (const el of [this.grip, this.line, this.ghost]) el.remove();
    }
  },
);

const theme = EditorView.baseTheme({
  "&": { position: "relative" },
  // A row starts past the grip, which has its place in the card ("wider left indentation for each row of the plan").
  ".cm-content .cm-line.cm-section-body": { paddingLeft: `${INDENT}px` },
  ".cm-plan-grip": {
    position: "absolute",
    zIndex: "5",
    width: `${SIZE}px`,
    height: `${SIZE}px`,
    display: "grid",
    placeItems: "center",
    borderRadius: "6px",
    // At rest, dots beside the row the pointer is on; under the pointer, a button to drag by (the
    // developer, 2026-12-27: "hover on the drag area should make it a drag button"). The press is
    // the editor's, which takes the hold by where it is (`start`).
    color: "color-mix(in srgb, currentColor 40%, transparent)",
    border: "1px solid transparent",
    boxSizing: "border-box",
    cursor: "grab",
    transition: "background-color 80ms, border-color 80ms, color 80ms",
  },
  ".cm-plan-grip:hover": {
    color: "inherit",
    backgroundColor: "var(--color-panel, #fff)",
    borderColor: "var(--color-line, rgba(0,0,0,0.15))",
    boxShadow: "0 1px 3px rgba(0, 0, 0, 0.12)",
  },
  "&.cm-plan-dragging, &.cm-plan-dragging .cm-plan-grip, &.cm-plan-dragging .cm-content": { cursor: "grabbing" },
  ".cm-plan-drop": { position: "absolute", zIndex: "5", height: "2px", borderRadius: "1px", background: "var(--color-accent, #3b6fd4)", pointerEvents: "none" },
  ".cm-plan-ghost": {
    position: "absolute",
    zIndex: "6",
    maxWidth: "280px",
    padding: "2px 8px",
    borderRadius: "6px",
    overflow: "hidden",
    whiteSpace: "nowrap",
    textOverflow: "ellipsis",
    background: "var(--color-panel, #fff)",
    border: "1px solid var(--color-line, #ddd)",
    boxShadow: "0 2px 8px rgb(0 0 0 / 0.15)",
    fontSize: "0.875rem",
    pointerEvents: "none",
  },
});

/** Rows of a week's plan move between its cards by dragging. */
export const planDrag: Extension = [drag, theme];
