import { onScrolled } from "./flow";
import { Facet, StateEffect, StateField, Transaction, type EditorState, type Range } from "@codemirror/state";
import { syntaxTree } from "@codemirror/language";
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate, WidgetType } from "@codemirror/view";
import { linkKind, type LinkKind } from "./memory";
import { keptChanged } from "./articles";
import { asideAt } from "./entries";
import { t } from "./i18n";

// Hides markdown markers outside the lines being edited, like Obsidian's
// live preview: `**`, `*`, `~~` and backticks around text, `#` before
// headings, `>` before quotes (drawn as a bar), list bullets (drawn as a
// dot; numbers stay), a checklist's `- [ ]` (drawn as a checkbox that ticks
// with a click), and a link's brackets and URL. Lines that a selection range
// touches show their markdown as written, while I'm writing: once the note
// loses the focus (a phone's keyboard closes), or a few seconds after I
// scroll away with it still open, those lines are drawn too, until my next
// edit, click or key (the developer's wish, 2026-11-04: a checklist on the
// phone stayed as `- [ ]` after the keyboard closed). Ticked items look
// done on every line.
//
// Display only: the document is untouched, so saving and copying give the
// markdown. Hidden markers are atomic ranges, so the cursor steps over them.
// Which text is styled comes from the syntax tree, the same one that colours
// it (Editor.tsx); code blocks and their fences are left as they are.

/** Lucide's "sparkles", for a request's `//`. */
const SPARKLES =
  '<svg viewBox="0 0 24 24" width="1em" height="1em" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/><path d="M20 3v4"/><path d="M22 5h-4"/></svg>';

/**
 * A request to the agent (core/src/requests.rs, `Triggers`: a line of a post
 * starting with a trigger and words after it, or a sentence with a word), drawn as a sparkle in the agent's
 * blue: the post is asking the agent (the developer, 2026-11-05). A `//`
 * becomes the sparkle; a word (its name, `Hey`) keeps its letters, the
 * sparkle before it.
 */
class AskWidget extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const span = document.createElement("span");
    span.className = "cm-md-ask";
    span.title = t("Asking the agent");
    span.innerHTML = SPARKLES;
    return span;
  }
}

const ask = Decoration.replace({ widget: new AskWidget() });
const askBefore = Decoration.widget({ widget: new AskWidget(), side: -1 });
/** An answered request's `//`: not drawn (`answered`). */
const gone = Decoration.replace({});

/**
 * The journal's triggers (`triggers` in its settings), its name one the
 * agent's name as it is now; `//`, the name and Hey until the app says.
 */
export const setTriggers = StateEffect.define<string[]>();

/** What starts a post that asks the agent, as last given; none before it is. */
export const askTriggers = (state: EditorState): string[] => state.field(triggersField, false) ?? [];

const triggersField = StateField.define<string[]>({
  create: () => ["//", "Hey"],
  update: (value, tr) => tr.effects.reduce((v, e) => (e.is(setTriggers) ? e.value : v), value),
});

/**
 * The trigger `text` starts with (spaces before it don't count), as
 * `Triggers::asked` in the core: from where in `text`, to where its words
 * start; `null` unless one starts it and words follow. Any case; a trigger
 * ending in a letter must end a word.
 */
export function askedBy(text: string, triggers: readonly string[]): { from: number; to: number; word: boolean } | null {
  const from = text.length - text.trimStart().length;
  for (const t of triggers) {
    const head = text.slice(from, from + t.length);
    if (!t || head.toLowerCase() !== t.toLowerCase()) continue;
    const after = text.slice(from + t.length);
    const word = /[\p{L}\p{N}]$/u.test(t);
    if (word && /^[\p{L}\p{N}]/u.test(after)) continue;
    const gap = /^[\s,:]*/.exec(after)![0].length;
    if (!after.slice(gap).trim()) continue;
    return { from, to: from + t.length + gap, word };
  }
  return null;
}

/**
 * Where `text` asks, as `Triggers::asks` in the core: a trigger starting
 * the line, or one that is a word starting a sentence in it (after `.`,
 * `?`, `!` or `…` and a space), or one ending it after a space.
 */
export function asksAt(text: string, triggers: readonly string[]): { from: number; to: number; word: boolean } | null {
  const start = askedBy(text, triggers);
  if (start) return start;
  const words = triggers.filter((t) => /[\p{L}\p{N}]$/u.test(t));
  for (const m of text.matchAll(/[.?!…。？！]\s+(?=\S)/gu)) {
    const at = m.index + m[0].length;
    const found = askedBy(text.slice(at), words);
    if (found) return { from: at + found.from, to: at + found.to, word: true };
  }
  // A word ending the line after a space, or the line itself ("Hello world ada").
  const rest = text.replace(MARKS, "");
  for (const t of words) {
    const at = rest.length - t.length;
    if (at >= 0 && rest.slice(at).toLowerCase() === t.toLowerCase() && (at === 0 || /\s/u.test(rest[at - 1]))) return { from: at, to: rest.length, word: true };
  }
  return null;
}

/** Spaces and stops at the end of a line, as `trim_marks` in the core. */
const MARKS = /[\s,:.?!…。？！]*$/u;

/** Whether `text` is a trigger alone, with spaces and stops around it (`Triggers::bare`). */
export function bare(text: string, triggers: readonly string[]): boolean {
  const rest = text.trimStart().replace(MARKS, "").toLowerCase();
  return triggers.some((t) => t && rest === t.toLowerCase());
}

/** Whether the post `line` is in has a line with text besides it that isn't a trigger alone. */
function postHasMore(doc: EditorState["doc"], line: { number: number }, triggers: readonly string[]): boolean {
  const more = (text: string) => !!text.trim() && !bare(text, triggers);
  for (let n = line.number - 1; n >= 1; n--) {
    const text = doc.line(n).text;
    if (/^<!-- /.test(text)) break;
    if (more(text)) return true;
  }
  for (let n = line.number + 1; n <= doc.lines; n++) {
    const text = doc.line(n).text;
    if (/^<!-- /.test(text)) break;
    if (more(text)) return true;
  }
  return false;
}

/** Whether `line` is a post's first line with text: only blank lines and photos between it and its marker. */
function startsPost(doc: EditorState["doc"], line: { number: number }): boolean {
  for (let n = line.number - 1; n >= 1; n--) {
    const text = doc.line(n).text;
    if (/^<!-- (entry|reply)\b/.test(text)) return true;
    // Blank, or a photo above it (as `request_lines` in the core).
    if (text.trim() && !/^\s*!\[.*\]\(.*\)\s*$/.test(text)) return false;
  }
  return false;
}

/** Whether `line` is in an entry or a reply: not a section's, nor above the first entry. */
function inPost(doc: EditorState["doc"], line: { number: number }): boolean {
  for (let n = line.number - 1; n >= 1; n--) {
    const text = doc.line(n).text;
    if (/^<!-- (entry|reply)\b/.test(text)) return true;
    if (/^<!-- section\b/.test(text)) return false;
  }
  return false;
}

/**
 * Whether `line` is in a past day's addendum (past-days epic): its thread's
 * entry marker has the word `addendum`. The agent isn't asked there.
 */
function inAddendum(doc: EditorState["doc"], line: { number: number }): boolean {
  for (let n = line.number; n >= 1; n--) {
    const text = doc.line(n).text;
    if (/^<!-- entry\b/.test(text)) return /^<!-- entry\b.* addendum( |-->| -->)/.test(text);
  }
  return false;
}

/** The marker starts of the requests I switched off (their sparkle pressed again: send.ts), as one word to compare. */
const asides = (state: EditorState) => state.facet(asideAt).flatMap((a) => a.at).join(",");

/**
 * Whether the post `line` is in is a request I switched off: its trigger is then drawn as written,
 * the `//` or the word with no sparkle, as in any log (the developer, 2026-12-25: a `// hello`
 * made a log still had the sparkle in place of its `//`, "this is inconsistent").
 */
function setAside(state: EditorState, line: { number: number }): boolean {
  const off = state.facet(asideAt).flatMap((a) => a.at);
  if (!off.length) return false;
  for (let n = line.number; n >= 1; n--) {
    const at = state.doc.line(n);
    if (/^<!-- (entry|reply)\b/.test(at.text)) return off.includes(at.from);
  }
  return false;
}

/**
 * Whether the post `line` is in was answered by the agent: its marker has
 * `done`, or a reply of the agent's comes after it in its thread. Its
 * trigger then draws no sparkle, and a `//` isn't shown: the thread's one
 * sparkle is the lit one in its first log's header (entries.ts; the
 * developer, 2026-12-13: "keep the sparkle in the header only. remove '//'
 * from the text once the agent answer comes in"). The file keeps what I wrote.
 */
function answered(doc: EditorState["doc"], line: { number: number }): boolean {
  let n = line.number;
  for (; n >= 1; n--) {
    const text = doc.line(n).text;
    if (/^<!-- (entry|reply)\b/.test(text)) {
      if (/ done( |-->)/.test(text)) return true;
      break;
    }
  }
  if (n < 1) return false;
  for (let m = line.number + 1; m <= doc.lines; m++) {
    const text = doc.line(m).text;
    if (/^<!-- entry\b/.test(text)) return false;
    if (/^<!-- reply\b.* by a\d+( |-->)/.test(text)) return true;
  }
  return false;
}

/** Lucide's "notebook-pen", the app's mark for a day or a log (the pane's Days tab, a link to a day). */
export const NOTEBOOK_PEN = '<path d="M13.4 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-7.4"/><path d="M2 6h4"/><path d="M2 10h4"/><path d="M2 14h4"/><path d="M2 18h4"/><path d="M21.378 5.626a1 1 0 1 0-3.004-3.004l-5.01 5.012a2 2 0 0 0-.506.854l-.837 2.87a.5.5 0 0 0 .62.62l2.87-.837a2 2 0 0 0 .854-.506z"/>';

/** A reminder's link to its log, drawn as a day's (it opens in the app, not outside it). */
const OPEN =
  '<svg viewBox="0 0 24 24" width="0.95em" height="0.95em" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' + NOTEBOOK_PEN + '</svg>';

/** The event a context icon sends up for the editor to open its link (Editor.tsx). */
export const OPEN_LINK_EVENT = "todayd-open-link";

/**
 * A reminder's link to where it came from, ` ([context](…))`, drawn as an
 * icon (the developer, 2026-11-06: an icon, not the word): a day's, as its
 * link's mark is, since it opens a log in the app (the developer, 2026-12-05:
 * the "open outside" square read as opening the post's URL). A click
 * opens it, as a link's Ctrl+click does.
 */
class ContextWidget extends WidgetType {
  constructor(readonly target: string) {
    super();
  }
  eq(other: ContextWidget) {
    return other.target === this.target;
  }
  toDOM(view: EditorView) {
    const button = document.createElement("button");
    button.className = "cm-md-context";
    button.title = t("Open where it came from");
    button.setAttribute("aria-label", button.title);
    button.innerHTML = OPEN;
    button.addEventListener("mousedown", (e) => e.preventDefault());
    button.addEventListener("click", (e) => {
      e.preventDefault();
      view.dom.dispatchEvent(new CustomEvent(OPEN_LINK_EVENT, { detail: this.target }));
    });
    return button;
  }
  ignoreEvent() {
    return true;
  }
}

/** Lucide's "book-open", the mark of an article read in the app. */
export const BOOK_OPEN = '<path d="M12 7v14"/><path d="M3 18a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h5a4 4 0 0 1 4 4 4 4 0 0 1 4-4h5a1 1 0 0 1 1 1v13a1 1 0 0 1-1 1h-6a3 3 0 0 0-3 3 3 3 0 0 0-3-3z"/>';

/** Lucide's icons for where a link goes: the left pane's tabs' (notebook-pen, file-text, bell-dot), and a globe for the web. */
const KIND_ICONS: Record<LinkKind, { icon: string; title: string }> = {
  day: {
    title: t("A day's log"),
    icon: NOTEBOOK_PEN,
  },
  note: { title: t("A note"), icon: '<path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/><path d="M10 9H8"/><path d="M16 13H8"/><path d="M16 17H8"/>' },
  reminders: {
    title: t("A reminder list"),
    icon: '<path d="M10.268 21a2 2 0 0 0 3.464 0"/><path d="M11.68 2.009A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673c-.824-.85-1.678-1.731-2.21-3.348"/><circle cx="18" cy="5" r="3"/>',
  },
  web: { title: t("A web page"), icon: '<circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/>' },  // An article kept in the journal, read in the app (docs/epics/reader.md).
  article: { title: t("An article, read here"), icon: BOOK_OPEN },
};

/**
 * Marks each link, drawn as its words, with where it goes: a small muted
 * icon after them (a day, a note, a reminder list, the web). A click on it
 * opens the link, as the link's own does. `"all"` in a note's document
 * (the developer, 2026-11-09: a link read as a web page opened my day);
 * `"journal"` in a day, its links into the journal only (the developer,
 * 2026-11-21: a copied link had nothing to click to go there; a globe after
 * each of an answer's web links would be noise).
 */
export type LinkMarks = "all" | "journal";
export const markLinkKinds = Facet.define<LinkMarks, LinkMarks | null>({ combine: (values) => (values.includes("all") ? "all" : (values[0] ?? null)) });

class LinkKindWidget extends WidgetType {
  constructor(
    readonly kind: LinkKind,
    readonly target: string,
  ) {
    super();
  }
  eq(other: LinkKindWidget) {
    return other.kind === this.kind && other.target === this.target;
  }
  toDOM(view: EditorView) {
    const { icon, title } = KIND_ICONS[this.kind];
    const span = document.createElement("span");
    span.className = `cm-link-kind cm-link-kind-${this.kind}`;
    span.title = title;
    span.setAttribute("aria-label", title);
    span.innerHTML = `<svg viewBox="0 0 24 24" width="0.8em" height="0.8em" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${icon}</svg>`;
    span.addEventListener("mousedown", (e) => e.preventDefault());
    span.addEventListener("click", (e) => {
      e.preventDefault();
      view.dom.dispatchEvent(new CustomEvent(OPEN_LINK_EVENT, { detail: this.target }));
    });
    return span;
  }
  ignoreEvent() {
    return true;
  }
}

/** Inline nodes whose first and last child are the markers around the text. */
const WRAPPED = new Set(["Emphasis", "StrongEmphasis", "Strikethrough", "InlineCode"]);

class BulletWidget extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const span = document.createElement("span");
    span.className = "cm-md-bullet";
    span.textContent = "•";
    return span;
  }
}

/** A checklist item's box. A click ticks or unticks it in the text (`toggleTask`). */
class CheckboxWidget extends WidgetType {
  constructor(
    readonly checked: boolean,
    readonly readOnly: boolean,
  ) {
    super();
  }
  eq(other: CheckboxWidget) {
    return this.checked === other.checked && this.readOnly === other.readOnly;
  }
  toDOM(view: EditorView) {
    const box = document.createElement("input");
    box.type = "checkbox";
    box.className = "cm-md-checkbox";
    box.checked = this.checked;
    box.disabled = this.readOnly;
    // The text decides the state: the box is redrawn once the text changes.
    // preventDefault keeps the browser from flipping it on its own and the
    // editor from moving the cursor (which would show the line's markdown).
    box.addEventListener("mousedown", (e) => {
      e.preventDefault();
      if (e.button === 0) toggleTask(view, view.posAtDOM(box));
    });
    box.addEventListener("click", (e) => e.preventDefault());
    return box;
  }
  ignoreEvent() {
    return true;
  }
}

/**
 * Ticks or unticks the checklist item on the line of `pos`: `[ ]` becomes
 * `[x]` and back. A user edit (`input.check`), so it is one undo step and
 * stamps the entry as edited, like typing.
 */
export function toggleTask(view: Pick<EditorView, "state" | "dispatch">, pos: number): boolean {
  const { state } = view;
  if (state.readOnly) return false;
  const line = state.doc.lineAt(pos);
  let marker: { from: number; to: number } | null = null;
  syntaxTree(state).iterate({
    from: line.from,
    to: line.to,
    enter: (n) => {
      if (!marker && n.name === "TaskMarker" && n.from >= pos) marker = { from: n.from, to: n.to };
    },
  });
  if (!marker) return false;
  const { from } = marker;
  const checked = /[xX]/.test(state.sliceDoc(from + 1, from + 2));
  view.dispatch({
    changes: { from: from + 1, to: from + 2, insert: checked ? " " : "x" },
    annotations: Transaction.userEvent.of("input.check"),
  });
  return true;
}

const hide = Decoration.replace({});
const done = Decoration.mark({ class: "cm-md-done" });
const bullet = Decoration.replace({ widget: new BulletWidget() });
const quoteLine = Decoration.line({ class: "cm-md-quote" });
// A list's item after its first: a little room above it, so that items of
// several lines read apart (Editor.tsx). On the cursor's line too, or the
// items would shift as the cursor passes.
const itemLine = Decoration.line({ class: "cm-md-item" });

/** Draws every line, the cursor's too: I'm reading, not writing (see the top). */
export const setReading = StateEffect.define<boolean>();

const readingField = StateField.define<boolean>({
  // Reading until the note gets the focus or I type or click: a note just
  // opened shows its cursor's line drawn too (the developer, 2026-11-08: a
  // note, its cursor on the first line, opened with that line's checklist
  // item as raw `- [x]`).
  create: () => true,
  update(value, tr) {
    // My next edit, click or key is writing again; other changes (a sync,
    // a stamp) leave it as it is.
    if (value && tr.annotation(Transaction.userEvent)) value = false;
    for (const e of tr.effects) if (e.is(setReading)) value = e.value;
    return value;
  },
});

/** Whether the text is being read, so every line of it is drawn; a table asks too (tables.ts). */
export const isReading = (state: EditorState): boolean => state.field(readingField, false) ?? false;

/** How long after scrolling, with nothing typed or clicked, the cursor's lines are drawn too. */
const READING_AFTER_SCROLL_MS = 3000;

/**
 * A checklist item's `- [ ]` is drawn as its box on the cursor's line too. For a text whose every row is
 * a box that can't be taken off (a week's plan, planrows.ts), where the written form has nothing to edit
 * (the developer saw a row just typed as `- [ ] text` until the cursor left it).
 */
export const boxesAlways = Facet.define<boolean, boolean>({ combine: (values) => values.some(Boolean) });

/** Line numbers that a selection range touches: these show their markdown. */
function activeLines(state: EditorState): Set<number> {
  const lines = new Set<number>();
  // A text that is only read (an article) is drawn on every line: a tap or a selection in it isn't writing.
  if (state.readOnly || isReading(state)) return lines;
  for (const range of state.selection.ranges) {
    const last = state.doc.lineAt(range.to).number;
    for (let n = state.doc.lineAt(range.from).number; n <= last; n++) lines.add(n);
  }
  return lines;
}

/** The decorations for the visible text; exported for checks outside the editor. */
export function build(view: Pick<EditorView, "state" | "visibleRanges">): { decorations: DecorationSet; atomic: DecorationSet } {
  const { state } = view;
  const doc = state.doc;
  const active = activeLines(state);
  const kinds = state.facet(markLinkKinds);
  const isActive = (pos: number) => active.has(doc.lineAt(pos).number);
  const shown: Range<Decoration>[] = [];
  const hidden: Range<Decoration>[] = [];
  const conceal = (from: number, to: number) => {
    if (from < to) hidden.push(hide.range(from, to));
  };
  /** A marker plus the spaces after it (`# `, `> `). */
  const concealWithSpace = (from: number, to: number) => {
    const line = doc.lineAt(from);
    let end = to;
    while (end < line.to && (doc.sliceString(end, end + 1) === " " || doc.sliceString(end, end + 1) === "\t")) end++;
    conceal(from, end);
  };

  for (const { from, to } of view.visibleRanges) {
    syntaxTree(state).iterate({
      from,
      to,
      enter: (n) => {
        // Code blocks keep everything, fences included.
        if (n.name === "FencedCode" || n.name === "CodeBlock") return false;
        if (n.name === "ListItem") {
          if (n.node.prevSibling?.name === "ListItem") shown.push(itemLine.range(doc.lineAt(n.from).from));
          return;
        }
        if (n.name === "QuoteMark") {
          if (!isActive(n.from)) {
            const line = doc.lineAt(n.from);
            if (line.from === n.from || !/[^\s>]/.test(doc.sliceString(line.from, n.from))) {
              shown.push(quoteLine.range(line.from));
            }
            concealWithSpace(n.from, n.to);
          }
          return;
        }
        if (n.name === "Task") {
          const marker = n.node.firstChild;
          if (marker?.name !== "TaskMarker") return;
          const checked = /[xX]/.test(doc.sliceString(marker.from + 1, marker.from + 2));
          // The done look starts at the item's text, not the space before it.
          const text = marker.to + /^\s*/.exec(doc.sliceString(marker.to, n.to))![0].length;
          if (checked && text < n.to) shown.push(done.range(text, n.to));
          if (isActive(n.from) && !state.facet(boxesAlways)) return;
          // A bullet item's `- [ ]` becomes the box; a numbered one keeps its number.
          const listMark = n.node.parent?.getChild("ListMark");
          const bulleted = listMark && /^[-*+]$/.test(doc.sliceString(listMark.from, listMark.to));
          const widget = new CheckboxWidget(checked, state.readOnly);
          hidden.push(Decoration.replace({ widget }).range(bulleted ? listMark.from : marker.from, marker.to));
          return;
        }
        if (isActive(n.from)) return;
        if (n.name === "HeaderMark" && n.node.parent?.name.startsWith("ATXHeading")) {
          // The opening `#`s with their space; closing `#`s with the space before them.
          const line = doc.lineAt(n.from);
          // A heading with no text keeps its `#`, or the line would look empty.
          if (!/[^\s#]/.test(line.text)) return;
          if (n.from === line.from + /^\s*/.exec(line.text)![0].length) concealWithSpace(n.from, n.to);
          else conceal(n.from - (/\s$/.test(doc.sliceString(n.from - 1, n.from)) ? 1 : 0), n.to);
          return;
        }
        if (n.name === "ListMark") {
          // Bullets become a dot; numbers stay as written. A checklist
          // item's bullet goes into its box (the Task node, above).
          if (n.node.nextSibling?.name === "Task") return;
          if (/^[-*+]$/.test(doc.sliceString(n.from, n.to))) hidden.push(bullet.range(n.from, n.to));
          return;
        }
        if (WRAPPED.has(n.name)) {
          const open = n.node.firstChild;
          const close = n.node.lastChild;
          // Something must stay visible: `****` or an empty code span keeps its markers.
          if (open && close && open.to < close.from) {
            conceal(open.from, open.to);
            conceal(close.from, close.to);
          }
          return;
        }
        if (n.name === "Image") {
          // An image in the journal is drawn whole as its name (images.ts).
          const url = n.node.getChild("URL");
          if (!url || !/^[a-z][a-z0-9+.-]*:/i.test(doc.sliceString(url.from, url.to))) return false;
        }
        if (n.name === "Link") {
          // A reminder's `([context](…))`: an icon, its brackets with it.
          const url = n.node.getChild("URL");
          // A file for the agent is drawn whole as a chip (uploads.ts).
          if (url && doc.sliceString(url.from, url.from + 7) === "upload:") return false;
          const marks = n.node.getChildren("LinkMark");
          if (url && marks.length >= 2 && doc.sliceString(marks[0].to, marks[1].from) === "context") {
            const from = doc.sliceString(n.from - 1, n.from) === "(" && doc.sliceString(n.to, n.to + 1) === ")" ? n.from - 1 : n.from;
            const to = from < n.from ? n.to + 1 : n.to;
            const target = doc.sliceString(url.from, url.to);
            hidden.push(Decoration.replace({ widget: new ContextWidget(target) }).range(from, to));
            return false;
          }
        }
        if (n.name === "Link" || n.name === "Image") {
          // `[text](url "title")` and `![alt](path)` show only their text.
          const marks = n.node.getChildren("LinkMark");
          if (marks.length >= 2 && marks[0].to < marks[1].from) {
            conceal(marks[0].from, marks[0].to);
            conceal(marks[1].from, n.to);
            const url = n.node.getChild("URL");
            const target = url && n.name === "Link" && kinds ? doc.sliceString(url.from, url.to) : null;
            // The marks are drawn in a note's document alone, a file of `notes/`.
            // A note's bare `X.md` is the file beside it; a day's links are from the journal's root.
            const kind = target ? linkKind(target, kinds === "all") : null;
            if (kind && (kinds === "all" || kind !== "web")) shown.push(Decoration.widget({ widget: new LinkKindWidget(kind, target!), side: 1 }).range(n.to));
          }
          return;
        }
        if (n.name === "Autolink") {
          const marks = n.node.getChildren("LinkMark");
          if (marks.length === 2) {
            conceal(marks[0].from, marks[0].to);
            conceal(marks[1].from, marks[1].to);
          }
          const url = n.node.getChild("URL");
          const target = url && kinds ? doc.sliceString(url.from, url.to) : null;
          if (target && linkKind(target) === "article") shown.push(Decoration.widget({ widget: new LinkKindWidget("article", target), side: 1 }).range(n.to));
          return false;
        }
        // An address written bare (a share is): marked only when it has a kept
        // article, which a click opens here and not in the browser.
        if (n.name === "URL" && kinds && n.node.parent?.name !== "Link" && n.node.parent?.name !== "Image" && n.node.parent?.name !== "Autolink") {
          const target = doc.sliceString(n.from, n.to);
          if (linkKind(target) === "article") shown.push(Decoration.widget({ widget: new LinkKindWidget("article", target), side: 1 }).range(n.to));
          return false;
        }
      },
    });
  }
  // Requests to the agent: a line of a post that asks (as `request_lines`
  // in the core): a trigger starting it, or a word starting a sentence in it.
  const triggers = state.field(triggersField, false) ?? [];
  for (const { from, to } of view.visibleRanges) {
    for (let pos = from; pos <= to; ) {
      const line = doc.lineAt(pos);
      pos = line.to + 1;
      const m = asksAt(line.text, triggers);
      if (!m || isActive(line.from) || /^<!-- /.test(line.text) || !inPost(doc, line) || inAddendum(doc, line)) continue;
      // A later line set in is code, as in the core.
      if (/^( {4}|\t)/.test(line.text) && !startsPost(doc, line)) continue;
      // A trigger alone asks only with something else in its post.
      if (bare(line.text, triggers) && !postHasMore(doc, line, triggers)) continue;
      // Not in code: the syntax tree says what the line's start is in.
      let code = false;
      for (let n: ReturnType<ReturnType<typeof syntaxTree>["resolveInner"]> | null = syntaxTree(state).resolveInner(line.from, 1); n; n = n.parent) {
        if (n.name === "FencedCode" || n.name === "CodeBlock") code = true;
      }
      if (code) continue;
      if (setAside(state, line)) continue;
      if (answered(doc, line)) {
        // The `//` and the space after it out of sight; a word (the name, Hey) stays, with no sparkle.
        if (!m.word) hidden.push(gone.range(line.from + m.from, line.from + m.to + (/^[ \t]*/.exec(line.text.slice(m.to))?.[0].length ?? 0)));
        continue;
      }
      if (m.word) shown.push(askBefore.range(line.from + m.from));
      else hidden.push(ask.range(line.from + m.from, line.from + m.to));
    }
  }
  const atomic = Decoration.set(hidden, true);
  return { decorations: Decoration.set([...shown, ...hidden], true), atomic };
}

const plugin = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    atomic: DecorationSet;
    constructor(view: EditorView) {
      ({ decorations: this.decorations, atomic: this.atomic } = build(view));
    }
    update(update: ViewUpdate) {
      if (
        update.docChanged ||
        update.selectionSet ||
        update.viewportChanged ||
        // The kept articles changed: a link's mark may be another now.
        update.transactions.some((tr) => tr.effects.some((e) => e.is(keptChanged))) ||
        update.state.field(readingField) !== update.startState.field(readingField) ||
        update.state.field(triggersField, false) !== update.startState.field(triggersField, false) ||
        asides(update.state) !== asides(update.startState) ||
        syntaxTree(update.state) !== syntaxTree(update.startState)
      ) {
        ({ decorations: this.decorations, atomic: this.atomic } = build(update.view));
      }
    }
  },
  { decorations: (p) => p.decorations },
);

/** Turns reading on when the note loses the focus, and a while after a scroll; off when it gets the focus. */
const reading = ViewPlugin.fromClass(
  class {
    timer = 0;
    /** When I last typed or moved the cursor: the editor scrolls to follow it, which isn't scrolling away. */
    writtenAt = 0;
    readonly onScroll = () => {
      if (Date.now() - this.writtenAt < 500) return;
      window.clearTimeout(this.timer);
      this.timer = window.setTimeout(() => this.set(true), READING_AFTER_SCROLL_MS);
    };

    readonly stop: () => void;

    constructor(readonly view: EditorView) {
      this.stop = onScrolled(view, this.onScroll);
    }

    update(update: ViewUpdate) {
      // A cell of a table pressed says so by the effect alone (tables.ts).
      if (update.transactions.some((tr) => tr.annotation(Transaction.userEvent) || tr.effects.some((e) => e.is(setReading) && !e.value))) {
        this.writtenAt = Date.now();
        window.clearTimeout(this.timer);
      }
    }

    set(on: boolean) {
      window.clearTimeout(this.timer);
      if (this.view.state.field(readingField) !== on) this.view.dispatch({ effects: setReading.of(on) });
    }

    destroy() {
      window.clearTimeout(this.timer);
      this.stop();
    }
  },
  {
    eventHandlers: {
      blur() {
        // After the blur has settled: a dispatch during focus handling is refused.
        window.setTimeout(() => this.set(true));
      },
      focus() {
        window.setTimeout(() => this.set(false));
      },
    },
  },
);

export const hideMarkup = [
  readingField,
  triggersField,
  reading,
  plugin,
  EditorView.atomicRanges.of((view) => view.plugin(plugin)?.atomic ?? Decoration.none),
];
