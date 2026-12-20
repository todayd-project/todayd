// The pages an answer read on the web, listed under it (the developer,
// 2026-11-25: "sources list is useful … like ChatGPT does"). The pod writes
// them at the end of the answer's last reply, as plain markdown in the day
// file (`requests::sources_list` in the core):
//
//   The answer's text…
//
//   <!-- sources -->
//   - [A page's title](https://a.example/page)
//   - [Another](https://b.example/)
//
// The list is folded away: the answer's count ("9 sources · 27 s",
// entries.ts) is the control, and a click on it unfolds the rows in place
// under the answer, each on one line with its site before its title; again, and they fold.
// Which lists are open is the view's own, not written anywhere.
//
// Kept in the file and not beside it: the links are mine, read in any
// editor, searched, and moved with the journal. No site icons: fetching
// one tells its site, or an icon service, what I read.

import { type EditorState, type Range, StateEffect, StateField, type Text } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, WidgetType } from "@codemirror/view";

/** The line over an answer's list of sources (`SOURCES` in core/src/requests.rs). */
const SOURCES_LINE = "<!-- sources -->";

/** A source's row: `- [its title](its address)`. */
const ROW = /^- \[(.*)\]\((\S+)\)\s*$/;

/**
 * The list of sources ending at line `last`, looked for no higher than line
 * `first` (line numbers): its `<!-- sources -->` line, and the last line of
 * text before it, where the answer ends; `null` if no list ends there.
 */
export function sourcesEnding(doc: Text, first: number, last: number): { marker: number; textEnd: number } | null {
  let n = last;
  while (n > first && ROW.test(doc.line(n).text)) n--;
  if (n === last || n < first || doc.line(n).text.trim() !== SOURCES_LINE) return null;
  let textEnd = n - 1;
  while (textEnd >= first && !doc.line(textEnd).text.trim()) textEnd--;
  return textEnd >= first ? { marker: n, textEnd } : null;
}

/** Every list of sources in `doc`: its line, its last row and the answer's last line of text (line numbers). */
function lists(doc: Text): { marker: number; last: number; textEnd: number }[] {
  const found: { marker: number; last: number; textEnd: number }[] = [];
  for (let n = 2; n < doc.lines; n++) {
    if (doc.line(n).text.trim() !== SOURCES_LINE) continue;
    let last = n;
    while (last < doc.lines && ROW.test(doc.line(last + 1).text)) last++;
    const ending = last > n ? sourcesEnding(doc, 1, last) : null;
    if (ending) found.push({ marker: n, last, textEnd: ending.textEnd });
    n = last;
  }
  return found;
}

/** Unfolds or folds the list whose `<!-- sources -->` line starts at this position. */
export const toggleSources = StateEffect.define<number>({ map: (pos, mapping) => mapping.mapPos(pos) });

/** A site's name from a page's address, without `www.`; the address itself if it isn't one. */
export function siteOf(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return url;
  }
}

/** A row's site, before its title: what stays in sight when a long title is cut at the row's end. */
class SiteWidget extends WidgetType {
  constructor(readonly site: string) {
    super();
  }

  eq(other: SiteWidget) {
    return other.site === this.site;
  }

  toDOM() {
    const el = document.createElement("span");
    el.className = "cm-answer-source-site";
    el.textContent = this.site;
    return el;
  }
}

/** A row: one line, its whole title shown with the pointer on it; the first and last carry the list's space above and below. */
const row = (title: string, first: boolean, last: boolean) =>
  Decoration.line({ class: `cm-answer-source${first ? " cm-answer-source-first" : ""}${last ? " cm-answer-source-last" : ""}`, attributes: { title } });
const hidden = Decoration.replace({});

interface Sources {
  /** The open lists, by the start of their `<!-- sources -->` line. */
  open: readonly number[];
  /** What is out of sight: a folded list whole, an open one's line. */
  hidden: DecorationSet;
  /** An open list's rows. */
  rows: DecorationSet;
}

function draw(state: EditorState, open: readonly number[]): Sources {
  const doc = state.doc;
  const [gone, rows]: [Range<Decoration>[], Range<Decoration>[]] = [[], []];
  for (const list of lists(doc)) {
    const from = doc.line(list.textEnd).to;
    if (!open.includes(doc.line(list.marker).from)) {
      gone.push(hidden.range(from, doc.line(list.last).to));
      continue;
    }
    // The blank lines over it and its own line: the rows come right under the answer.
    gone.push(hidden.range(from, doc.line(list.marker).to));
    for (let n = list.marker + 1; n <= list.last; n++) {
      const line = doc.line(n);
      const [, title = "", url = ""] = ROW.exec(line.text) ?? [];
      rows.push(row(title, n === list.marker + 1, n === list.last).range(line.from));
      // After the bullet ("- "), before the link.
      rows.push(Decoration.widget({ widget: new SiteWidget(siteOf(url)), side: -1 }).range(line.from + 2));
    }
  }
  return { open, hidden: Decoration.set(gone), rows: Decoration.set(rows) };
}

// A field, not a view plugin: what it hides spans line breaks, which
// CodeMirror takes only from the state.
const field = StateField.define<Sources>({
  create: (state) => draw(state, []),
  update(value, tr) {
    let open = tr.docChanged ? value.open.map((pos) => tr.changes.mapPos(pos, 1)) : value.open;
    for (const e of tr.effects) if (e.is(toggleSources)) open = open.includes(e.value) ? open.filter((pos) => pos !== e.value) : [...open, e.value];
    return tr.docChanged || open !== value.open ? draw(tr.state, open) : value;
  },
  provide: (f) => [
    EditorView.decorations.from(f, (value) => value.hidden),
    EditorView.decorations.from(f, (value) => value.rows),
    // The cursor steps over what is hidden.
    EditorView.atomicRanges.from(f, (value) => () => value.hidden),
  ],
});

/** Whether the list whose `<!-- sources -->` line starts at `pos` is unfolded. */
export const sourcesOpen = (state: EditorState, pos: number) => state.field(field, false)?.open.includes(pos) ?? false;

/** An answer's list of sources, folded under its count (entries.ts). */
export const answerSources = [
  field,
  EditorView.baseTheme({
    // Smaller than the answer: what it rests on, not the answer. `.cm-line`
    // in the selector so it wins over a reply line's own size (Editor.tsx).
    // A row is one line, a long title cut at its end: ten sources wrapped
    // are twenty rows on the phone (the developer, 2026-11-26). `contain`
    // keeps the row's own width out of the day's: without it the longest
    // title set the width of the whole day, which on the phone ran off the
    // screen and scrolled sideways (the developer's screenshots, 2026-11-26).
    ".cm-line.cm-answer-source": { fontSize: "0.85em", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis", contain: "inline-size" },
    ".cm-line.cm-answer-source-first": { paddingTop: "0.15em" },
    ".cm-line.cm-answer-source-last": { paddingBottom: "0.4em" },
    ".cm-answer-source-site": { marginRight: "0.6em", color: "var(--color-muted)", userSelect: "none" },
  }),
];
