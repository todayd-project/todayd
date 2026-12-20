// What changed in a note's document since I last read it (TOP-10): a bar
// beside each line of a new or changed paragraph. On opening, from this
// device's copy of the document as I last saw it (`note_changes` in Rust);
// while open, from what a sync or the agent brought in (NoteDoc's take-in),
// so my own typing is never marked. The marks move with edits and go when
// the note is left (the copy is then brought up to date, `note_seen`).
import { StateEffect, StateField, type Text } from "@codemirror/state";
import { Decoration, EditorView, type DecorationSet } from "@codemirror/view";

/** Marks the lines these document ranges touch. */
export const addChangeMarks = StateEffect.define<{ from: number; to: number }[]>();

const changed = Decoration.line({ class: "cm-changed" });

export const changeMarks = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(marks, tr) {
    marks = marks.map(tr.changes);
    for (const effect of tr.effects) {
      if (!effect.is(addChangeMarks)) continue;
      const doc = tr.state.doc;
      const starts = new Set<number>();
      for (const r of effect.value) {
        const from = Math.max(0, Math.min(r.from, doc.length));
        const to = Math.max(from, Math.min(r.to, doc.length));
        const first = doc.lineAt(from).number;
        const last = doc.lineAt(to > from ? to - 1 : to).number;
        for (let n = first; n <= last; n++) {
          const line = doc.line(n);
          if (line.text.trim()) starts.add(line.from);
        }
      }
      marks = marks.update({
        filter: (from) => !starts.has(from),
        add: [...starts].sort((a, b) => a - b).map((at) => changed.range(at)),
      });
    }
    return marks;
  },
  provide: (field) => EditorView.decorations.from(field),
});

/** 1-based inclusive line ranges, as Rust gives them, as document ranges; lines past the end left out. */
export function lineRanges(doc: Text, lines: [number, number][]): { from: number; to: number }[] {
  return lines
    .filter(([a]) => a >= 1 && a <= doc.lines)
    .map(([a, b]) => ({ from: doc.line(a).from, to: doc.line(Math.min(b, doc.lines)).to }));
}
