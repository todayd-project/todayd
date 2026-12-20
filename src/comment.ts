// A comment on text selected in a note's document (the developer,
// 2026-12-09): the right-click menu's "Comment on selection" starts a new
// comment in the note's one thread with the selection quoted, and under the
// quote a link to the passage: its section, when it has a heading over it,
// and its first and last words (passage.ts). Then I write.
//
// Nothing is written in the note: a mark for the passage would be the app
// writing in my file. The link finds the passage by its words while they
// stand, and falls back to the section once the passage is rewritten. The
// quote is the passage as it read then; the agent, asked in the thread,
// has the whole document beside it. Not a
// thread per selection (taken out 2026-11-30, note-threads.md, NT-6): the
// note has one thread.
//
// An article's passage is quoted the same way (the developer, 2026-12-11),
// but posted on today: an article takes no comments, it is a stranger's
// writing. The menu's item there is "Post selection to today": it posts, it
// doesn't comment. Under the quote, on a line of its own, is the link to
// the article's section (Reader.tsx, `articleSectionLink`), and a phone has
// a "Post to today" chip by the selection (`selectionIn`), having no
// right-click menu. A note's menu has both items (2026-12-12).
//
// The post doesn't take me from what I read (2026-12-12): Rust writes it in
// today's file, joined to the entry before it when that quotes the same
// page (`with_quote` in core/src/daylog.rs), and a chip where the selection
// was says so and leads to today (`quoteOnToday` in App.tsx).

import { ensureSyntaxTree } from "@codemirror/language";
import type { EditorState } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { headingAt } from "./copylink";
import { closeThread, startEntry } from "./entries";

/** The most of a selection quoted, in characters: the rest is in the note. */
export const MAX_QUOTE = 1000;

/** The text selected, its ends trimmed; empty with only a cursor. */
export function selectedText(state: EditorState): string {
  const { from, to } = state.selection.main;
  return quoted(state, from, to);
}

/** The marks that are drawn as their words: one cut through leaves its other half in the quote. */
const WHOLE = new Set(["Link", "Image", "Emphasis", "StrongEmphasis", "Strikethrough", "InlineCode"]);

/**
 * The file's text from `from` to `to`, as a quote: its ends trimmed, and
 * widened to take whole a link, an emphasis or a code span that an end
 * falls inside. The selection is made on the words as drawn, where a link
 * is its words alone: one ending mid-link would quote `words](https://…`.
 */
export function quoted(state: EditorState, from: number, to: number): string {
  if (from >= to) return "";
  let [start, end] = [from, to];
  ensureSyntaxTree(state, to, 200)?.iterate({
    from,
    to,
    enter: (node) => {
      if (!WHOLE.has(node.name)) return;
      // Cut by an end: it begins before the selection and reaches into it, or begins in it and runs past.
      if (node.from < from && node.to > from) start = Math.min(start, node.from);
      if (node.from < to && node.to > to) end = Math.max(end, node.to);
    },
  });
  return state.sliceDoc(start, end).trim();
}

/**
 * What the page's own selection holds of `view`'s text, for a phone's chip:
 * the quote, the heading over it, and where its last line ends on the
 * screen. Read from the page, not the editor's state: a text only read may
 * never get the focus, and the editor follows a selection only while it
 * has it. `null` with nothing selected, or a selection reaching outside.
 */
export function selectionIn(view: EditorView): { quote: string; heading: string | null; bottom: number; middle: number } | null {
  const sel = view.dom.ownerDocument.getSelection();
  if (!sel || sel.isCollapsed || sel.rangeCount === 0 || !sel.anchorNode || !sel.focusNode) return null;
  if (!view.contentDOM.contains(sel.anchorNode) || !view.contentDOM.contains(sel.focusNode)) return null;
  let a: number;
  let b: number;
  try {
    a = view.posAtDOM(sel.anchorNode, sel.anchorOffset);
    b = view.posAtDOM(sel.focusNode, sel.focusOffset);
  } catch {
    return null;
  }
  const from = Math.min(a, b);
  const quote = quoted(view.state, from, Math.max(a, b));
  if (!quote) return null;
  const rect = sel.getRangeAt(0).getBoundingClientRect();
  return { quote, heading: headingAt(view.state, from), bottom: rect.bottom, middle: (rect.left + rect.right) / 2 };
}

/**
 * Where on the screen the page's selection ends: under the middle of its
 * last line, for the chip that says a quote of it was posted. `null` with
 * nothing selected, or nothing laid out.
 */
export function selectionPoint(): { x: number; y: number } | null {
  const sel = document.getSelection();
  if (!sel || sel.isCollapsed || sel.rangeCount === 0) return null;
  const range = sel.getRangeAt(0);
  // A page with no layout (the tests') has no such thing.
  if (typeof range.getClientRects !== "function") return null;
  const rects = range.getClientRects();
  const last = rects.length ? rects[rects.length - 1] : null;
  if (!last || (last.width === 0 && last.height === 0)) return null;
  return { x: (last.left + last.right) / 2, y: last.bottom + 8 };
}

/**
 * What a post on `quote` starts with: the quote as a markdown blockquote,
 * cut at `MAX_QUOTE` with "…", then on a line of its own the `link` to
 * where it is from (its section, and the passage itself: passage.ts), then
 * a blank line to write under. The link is under the quote, not in it (the
 * developer, 2026-12-11: "The title and the link should not be quoted":
 * they aren't the quoted text's words), for a note as for an article.
 * A passage that is a quote where it stands (an essay quoting someone)
 * loses its own `>`: a selection from the line's start took the mark and
 * one from its first word didn't, so the same words posted as `> > words`
 * or `> words` (the developer's post of 2026-12-12).
 */
export function commentQuote(quote: string, link: string | null): string {
  const text = quote.trim();
  const cut = text.length > MAX_QUOTE ? `${text.slice(0, MAX_QUOTE).trimEnd()}…` : text;
  const lines = cut.split(/\r?\n/).map((line) => line.replace(/^ {0,3}(?:> ?)+/, "")).map((line) => (line.trim() ? `> ${line}` : ">"));
  return `${lines.join("\n")}\n\n${link ? `${link}\n\n` : ""}`;
}

/**
 * Starts a new comment in a note's thread (`view`, the file `date`) with
 * `text` in it and the cursor after it. `false` where no comment can start
 * (a thread that can't be written).
 */
export function commentWith(view: EditorView, date: string, dayStart: number, text: string, now = new Date()): boolean {
  if (view.state.readOnly || !startEntry(view, date, dayStart, now)) return false;
  view.dispatch({ ...view.state.replaceSelection(text), scrollIntoView: true });
  return true;
}

/**
 * Posts a passage quoted from an article on today (`view`, the day `date`):
 * a new entry that starts with `text`, the cursor under it. Always a new
 * entry: a thread left open is closed first, or the quote would land in it
 * as a reply. `false` where today can't be written.
 */
export function quoteOnDay(view: EditorView, date: string, dayStart: number, text: string, now = new Date()): boolean {
  closeThread(view);
  return commentWith(view, date, dayStart, text, now);
}
