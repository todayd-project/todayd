import type { EditorState, Range } from "@codemirror/state";
import { syntaxTree } from "@codemirror/language";
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate } from "@codemirror/view";
import { api } from "./api";
import { authorOf, isAgent, parseMarker } from "./entries";

// Spell check (English only): misspelled words in the visible text get a
// wavy underline. Rust answers for words (spelling.rs); this file decides
// which words to ask about and draws the result.
//
// Not checked: what the agent wrote (its posts and replies: the words are
// not mine to correct, and the names in them were underlined in red all down
// a day, 2026-12-25), entry header lines, code (inline and blocks), link targets,
// bare URLs, image links, HTML comments, and words that are all capitals
// (IMG), have capitals inside (CodeMirror), contain digits, or touch
// non-English letters (Hangul, so `AI에게` is skipped whole). The word being
// typed isn't underlined until the cursor leaves it.

/** Nodes whose text is never checked. */
const SKIPPED = new Set([
  "InlineCode",
  "FencedCode",
  "CodeBlock",
  "URL",
  "Autolink",
  "Image",
  "LinkMark",
  "HTMLBlock",
  "HTMLTag",
  "Comment",
  "CommentBlock",
  "ProcessingInstruction",
]);

/** A run of letters, digits, apostrophes and underscores: one candidate word. */
const RUN = /[\p{L}\p{N}_'’]+/gu;

type Word = { from: number; to: number; text: string };

/** Answers from Rust, kept for the whole session: a word's spelling doesn't change. */
const known = new Map<string, boolean>();
/** Words asked about and not yet answered. */
const pending = new Set<string>();
/**
 * Corrections for misspelled words, asked for as soon as a word is found
 * misspelled. The right-click menu must open without waiting (menu.rs), so
 * they have to be ready before the click.
 */
const corrections = new Map<string, string[]>();

/** The corrections for a misspelled word, or `undefined` if not worked out yet. */
export function correctionsFor(word: string): string[] | undefined {
  return corrections.get(word);
}

function askCorrections(words: string[]) {
  const ask = words.filter((w) => !corrections.has(w));
  if (ask.length === 0) return;
  // An empty list until the answer comes, so a word is asked about once.
  ask.forEach((w) => corrections.set(w, []));
  api
    .suggestSpelling(ask)
    .then((lists) => ask.forEach((w, i) => corrections.set(w, lists[i])))
    .catch(() => ask.forEach((w) => corrections.delete(w)));
}

/** The word as checked, or `null` if it is skipped (see the list above). */
function checkable(run: string): string | null {
  const word = run.replace(/^['’_]+|['’_]+$/g, "").replace(/’/g, "'");
  if (word.length < 2 || !/^[A-Za-z']+$/.test(word)) return null;
  if (/[A-Z]/.test(word.slice(1))) return null;
  return word;
}

/** The checkable words in `from`..`to`, outside skipped nodes and marker lines; exported for checks. */
export function wordsIn(state: EditorState, from: number, to: number): Word[] {
  const doc = state.doc;
  // Skipped ranges in this stretch, in document order.
  const skipped: { from: number; to: number }[] = [];
  syntaxTree(state).iterate({
    from,
    to,
    enter: (n) => {
      if (n.name === "Link") {
        // The link's text is checked, its target isn't.
        const close = n.node.getChildren("LinkMark")[1];
        if (close) skipped.push({ from: close.from, to: n.to });
      }
      if (SKIPPED.has(n.name)) {
        skipped.push({ from: n.from, to: n.to });
        return false;
      }
    },
  });
  const words: Word[] = [];
  // Whose post the stretch starts in: the marker line above it says.
  let agent = false;
  for (let n = doc.lineAt(from).number - 1; n >= 1; n--) {
    const marker = parseMarker(doc.line(n).text);
    if (marker) {
      agent = isAgent(authorOf(marker.rest) ?? "");
      break;
    }
  }
  for (let pos = from; pos <= to; ) {
    const line = doc.lineAt(pos);
    const marker = parseMarker(line.text);
    if (marker) agent = isAgent(authorOf(marker.rest) ?? "");
    else if (!agent) {
      for (const m of line.text.matchAll(RUN)) {
        const start = line.from + m.index!;
        const end = start + m[0].length;
        if (end < from || start > to) continue;
        if (skipped.some((s) => s.from < end && s.to > start)) continue;
        const text = checkable(m[0]);
        if (!text) continue;
        // Where the word sits in the run, after leading apostrophes.
        const offset = m[0].search(/[A-Za-z]/);
        words.push({ from: start + offset, to: start + offset + text.length, text });
      }
    }
    pos = line.to + 1;
  }
  return words;
}

const misspelled = Decoration.mark({ class: "cm-misspelled" });

const plugin = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet = Decoration.none;
    /** The word being typed: not underlined until the cursor leaves it. */
    typing: { from: number; to: number } | null = null;
    timer = 0;
    /** The underlines last drawn, by their ranges: the same ones aren't drawn again. */
    drawn = "";

    constructor(readonly view: EditorView) {
      // Not now: drawing dispatches, which isn't allowed while the editor is
      // being set up. Every refresh runs from a timer or a reply.
      this.timer = window.setTimeout(() => this.refresh(), 0);
    }

    update(update: ViewUpdate) {
      const head = update.state.selection.main.head;
      if (update.transactions.some((tr) => tr.isUserEvent("input.type") || tr.isUserEvent("delete"))) {
        this.typing = update.state.wordAt(head) ?? { from: head, to: head };
      } else if (update.selectionSet) {
        this.typing = null;
      } else if (this.typing && update.docChanged) {
        this.typing = { from: update.changes.mapPos(this.typing.from, -1), to: update.changes.mapPos(this.typing.to, 1) };
      }
      if (update.docChanged || update.viewportChanged || update.selectionSet) {
        // Wait for a pause in typing before asking Rust about new words.
        window.clearTimeout(this.timer);
        this.timer = window.setTimeout(() => this.refresh(), update.docChanged ? 300 : 0);
        if (update.docChanged) {
          this.decorations = this.decorations.map(update.changes);
          this.drawn = "";
        }
      }
    }

    refresh() {
      const { state } = this.view;
      const words = this.view.visibleRanges.flatMap((r) => wordsIn(state, r.from, r.to));
      const ask = [...new Set(words.map((w) => w.text))].filter((w) => !known.has(w) && !pending.has(w));
      this.draw(words);
      if (ask.length === 0) return;
      ask.forEach((w) => pending.add(w));
      api
        .checkSpelling(ask)
        .then((answers) => {
          ask.forEach((w, i) => known.set(w, answers[i]));
          askCorrections(ask.filter((_, i) => !answers[i]));
        })
        .catch(() => {})
        .finally(() => {
          ask.forEach((w) => pending.delete(w));
          // The view may be gone by now (another day opened).
          if (this.view.dom.isConnected) this.refresh();
        });
    }

    draw(words: Word[]) {
      const typing = this.typing;
      const marks: Range<Decoration>[] = [];
      for (const w of words) {
        if (known.get(w.text) !== false) continue;
        if (typing && w.from <= typing.to && w.to >= typing.from) continue;
        marks.push(misspelled.range(w.from, w.to));
      }
      const key = marks.map((m) => `${m.from}-${m.to}`).join(",");
      this.decorations = Decoration.set(marks, true);
      // The editor reads decorations after an update; an empty one redraws. Only when the
      // underlines changed: every refresh follows a change of the viewport, and an update for
      // nothing could change it again. On a phone (no spelling there: the keyboard's) a shown
      // photo at a day's end flipped the viewport every frame, the page jumping between two
      // places (the developer's video, 2026-11-21).
      if (key === this.drawn) return;
      this.drawn = key;
      if (this.view.dom.isConnected) this.view.dispatch({});
    }

    destroy() {
      window.clearTimeout(this.timer);
    }
  },
  { decorations: (p) => p.decorations },
);

export const spelling = plugin;

/**
 * The underlined word at `pos`, for the right-click menu's corrections, or
 * `null` if there is none.
 */
export function misspelledAt(view: EditorView, pos: number): Word | null {
  const decorations = view.plugin(plugin)?.decorations;
  let found: { from: number; to: number } | null = null;
  decorations?.between(pos, pos, (from, to) => {
    found = { from, to };
    return false;
  });
  if (!found) return null;
  const { from, to } = found;
  return { from, to, text: view.state.sliceDoc(from, to) };
}

/**
 * Puts `correction` in place of `word` (from `misspelledAt`), if the text
 * there hasn't changed since. A user edit: one undo step, stamped as an edit.
 */
export function correct(view: EditorView, word: Word, correction: string) {
  if (view.state.readOnly || view.state.sliceDoc(word.from, word.to) !== word.text) return;
  view.dispatch({
    changes: { from: word.from, to: word.to, insert: correction },
    selection: { anchor: word.from + correction.length },
    userEvent: "input.spell",
  });
}
