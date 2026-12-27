// Every row of the week's plan is a box to tick (docs/areas/plan.md, "The
// page"; the developer, 2026-12-27: "enforce the type of each row to only
// begin with `- [ ]`. When the day has no rows, it should always fill with
// one `- [ ]` as a placeholder"). After any edit of the plan a line that is
// not a box becomes one, a blank line goes, and a card left with no row gets
// an empty box. A delete that would take a row's box away takes the row
// instead when it has no words, and does nothing when it has. The same rule
// holds where the plan is written without the editor (`plans::rows` in the
// core).

import { ChangeSet, EditorState, type ChangeSpec, type Extension, type Text } from "@codemirror/state";
import { boxesAlways } from "./markup";
import { sectionDay, sectionSpans, type SectionSpan } from "./sections";

/** An empty row: what a card with nothing planned shows. */
export const BOX = "- [ ] ";
/** A row as it should be: an indent, then a box, ticked or not. */
const ROW = /^(\s*)- \[[ xX]\] /;

/** The numbers of the lines of a card's list: those under its bar, to the next card or the text's end. */
function listLines(doc: Text, span: SectionSpan): { first: number; last: number } {
  const first = doc.lineAt(span.barTo).number + 1;
  let last = span.end >= doc.length ? doc.lines : doc.lineAt(span.end).number - 1;
  // The text's last line, empty after the last line break, is no line of a list.
  if (last === doc.lines && doc.line(last).length === 0) last -= 1;
  return { first, last };
}

/**
 * The changes that make every list of the plan `doc` a list of boxes; none
 * when they all are. A blank line goes, but the one the cursor is on
 * (`head`) is a row being started: it gets its box.
 */
export function fixRows(doc: Text, head = -1): ChangeSpec[] {
  const changes: ChangeSpec[] = [];
  for (const span of sectionSpans(doc)) {
    const { first, last } = listLines(doc, span);
    const lines = [];
    for (let n = first; n <= last; n++) lines.push(doc.line(n));
    if (lines.every((line) => !line.text.trim())) {
      // Nothing planned: one empty box, in the blank lines' place or under the bar.
      if (lines.length) changes.push({ from: lines[0].from, to: lines[lines.length - 1].to, insert: BOX });
      else changes.push({ from: span.barTo, insert: `\n${BOX}` });
      continue;
    }
    for (const line of lines) {
      if (ROW.test(line.text)) continue;
      if (!line.text.trim() && head >= line.from && head <= line.to) {
        changes.push({ from: line.to, insert: BOX });
        continue;
      }
      if (!line.text.trim()) {
        // With the line break after it; the text's last line, with the one before.
        changes.push(line.to < doc.length ? { from: line.from, to: line.to + 1 } : { from: line.from - 1, to: line.to });
        continue;
      }
      // A box that lost the space after it.
      const bare = /^(\s*- \[[ xX]\])$/.exec(line.text);
      if (bare) {
        changes.push({ from: line.to, insert: " " });
        continue;
      }
      // A plain line or a bullet: the same words after a box.
      const lead = /^(\s*)(?:[-*+]\s+)?/.exec(line.text)!;
      changes.push({ from: line.from + lead[1].length, to: line.from + lead[0].length, insert: BOX });
    }
  }
  return changes;
}

const rows = EditorState.transactionFilter.of((tr) => {
  if (!tr.docChanged || !tr.startState.facet(sectionDay).plan || tr.isUserEvent("undo") || tr.isUserEvent("redo")) return tr;
  const before = tr.startState.doc;
  // A delete into a row's box (Backspace at the start of its words, say).
  if (tr.isUserEvent("delete")) {
    const deleted: { from: number; to: number }[] = [];
    let typed = false;
    tr.changes.iterChanges((from, to, _fromB, _toB, inserted) => {
      deleted.push({ from, to });
      typed ||= inserted.length > 0;
    });
    const line = deleted.length === 1 && !typed ? before.lineAt(deleted[0].from) : null;
    const box = line && ROW.exec(line.text);
    const span = line && sectionSpans(before).find((s) => line.from > s.barTo && line.from <= s.end);
    if (line && box && span && deleted[0].to <= line.to && deleted[0].from < line.from + box[0].length && deleted[0].to > line.from + box[1].length) {
      const words = line.from + box[0].length;
      if (line.text.slice(box[0].length).trim()) {
        // A row with words keeps its box: only words selected with it go.
        return deleted[0].to > words ? { changes: { from: words, to: deleted[0].to }, selection: { anchor: words }, userEvent: "delete" } : [];
      }
      const { first, last } = listLines(before, span);
      if (first === last) return [];
      // An empty row goes whole: the cursor to the end of the row before, or onto the next.
      return line.number > first
        ? { changes: { from: line.from - 1, to: line.to }, selection: { anchor: line.from - 1 }, userEvent: "delete" }
        : { changes: { from: line.from, to: line.to + 1 }, selection: { anchor: line.from + (ROW.exec(before.line(line.number + 1).text)?.[0].length ?? 0) }, userEvent: "delete" };
    }
  }
  const fix = fixRows(tr.newDoc, tr.newSelection.main.head);
  if (!fix.length) return tr;
  const changes = ChangeSet.of(fix, tr.newDoc.length);
  // The cursor stays after a box put before it.
  return [tr, { changes, selection: tr.newSelection.map(changes, 1), sequential: true }];
});

/** The plan's page keeps its rows boxes. */
export const planRows: Extension = [rows, boxesAlways.of(true)];
