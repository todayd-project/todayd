// A reminder list open in the editor (docs/epics/reminders.md, REM-2): the
// list file in `reminders/`, one reminder a bullet,
// `- [ ] 2026-11-07 09:00 Call mom ([context](../2026-11-06.md#09:12))`.
//
// The checkbox and links come from markup.ts, as in a day. This file adds:
// - the time drawn quietly before the words, a due reminder standing out,
//   and a time the app can't read marked as such;
// - the completed reminders folded under a "Completed" row, with Clear
//   completed;
// - the list kept in order (open by time, then the completed): ticking a
//   reminder moves it at once; a reminder typed or changed by hand moves
//   once the cursor leaves its line or the list. Rust works out the order
//   (`tidy_list`, reminders.rs), so the app and the agent keep one order;
// - a line of words and Enter makes it a reminder for tomorrow 09:00, its
//   time there to change; Enter at the end of a reminder starts the next
//   one the same way, and the "+" button adds one;
// - an empty list says how to add one (the developer, 2026-11-06: an empty
//   list read as an empty file, and typing in it did nothing);
// - a click on a reminder's context link shows the entry it came from,
//   read-only, right below the reminder, with Open in the day (REM-3); a
//   click on the link again, or anywhere else, puts it away.

import { Prec, RangeSetBuilder, StateEffect, StateField, Transaction, type EditorState, type Extension } from "@codemirror/state";
import { Decoration, EditorView, ViewPlugin, WidgetType, type DecorationSet, type ViewUpdate } from "@codemirror/view";
import type { LinkPreview, TextChange } from "./api";
import { NOTEBOOK_PEN } from "./markup";
import { t } from "./i18n";

/** A reminder's bullet: `- [ ]`, `- [x]` (or `*`), then a space or the line's end. */
const BULLET = /^[-*] \[([ xX])\](?= |$)/;
const TIME = /^(\d{4})-(\d{2})-(\d{2}) (\d{2}):(\d{2})(?= |$)/;

export type ReminderLine = {
  done: boolean;
  /** Its time, `null` if there is none the app can read. */
  when: Date | null;
  /** Where the time is in the line, when it has one. */
  timeFrom: number;
  timeTo: number;
};

/** The reminder on a line of text, or `null` if the line isn't one. */
export function readReminder(text: string): ReminderLine | null {
  const bullet = BULLET.exec(text);
  if (!bullet) return null;
  const done = bullet[1] !== " ";
  const rest = text.slice(bullet[0].length);
  const at = bullet[0].length + (rest.length - rest.trimStart().length);
  const m = TIME.exec(text.slice(at));
  let when: Date | null = null;
  if (m) {
    const [y, mo, d, h, mi] = m.slice(1).map(Number);
    const date = new Date(y, mo - 1, d, h, mi);
    // A real date and time: 2026-02-30 or 25:00 isn't one.
    if (date.getFullYear() === y && date.getMonth() === mo - 1 && date.getDate() === d && date.getHours() === h && date.getMinutes() === mi) when = date;
  }
  return { done, when, timeFrom: at, timeTo: when ? at + 16 : at };
}

/** `YYYY-MM-DD HH:MM` for a local time. */
export function formatTime(d: Date): string {
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}

/** A reminder's context link at its end: ` ([context](../2026-11-06.md#09:12))`. */
const CONTEXT = /\(\[context\]\((\.\.\/[^)\s]+)\)\)\s*$/;

/** Where a line's context link is (the `[context](…)` part) and its target as the journal's root sees it, or `null`. */
export function contextLink(text: string): { from: number; to: number; target: string } | null {
  const m = CONTEXT.exec(text);
  if (!m) return null;
  const from = m.index + 1;
  return { from, to: from + "[context](".length + m[1].length + 1, target: m[1].slice(3) };
}

/** The time a new reminder starts with: tomorrow at 09:00, as the agent's default. */
export function defaultTime(now = new Date()): string {
  return formatTime(new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, 9, 0));
}

/** The completed reminders' group: from the first completed reminder's line to the end of the last one's lines. */
function completedRange(state: EditorState): { from: number; to: number; count: number } | null {
  const doc = state.doc;
  let from = -1;
  let to = -1;
  let count = 0;
  let inDone = false;
  for (let n = 1; n <= doc.lines; n++) {
    const line = doc.line(n);
    const r = readReminder(line.text);
    if (r) {
      inDone = r.done;
      if (r.done) {
        if (from < 0) from = line.from;
        to = line.to;
        count++;
      }
    } else if (inDone && from >= 0) {
      // The lines under a completed reminder go with it (a blank last line too).
      to = line.to;
    }
  }
  return from < 0 ? null : { from, to, count };
}

/** The completed group is unfolded. */
const setCompletedOpen = StateEffect.define<boolean>();
const completedOpen = StateField.define<boolean>({
  create: () => false,
  update: (open, tr) => tr.effects.reduce((o, e) => (e.is(setCompletedOpen) ? e.value : o), open),
});

/** Asks the clock again: a reminder's time may have come. */
const clockTicked = StateEffect.define<number>();
const now = StateField.define<number>({
  create: () => Date.now(),
  update: (t, tr) => tr.effects.reduce((v, e) => (e.is(clockTicked) ? e.value : v), t),
});

class CompletedRow extends WidgetType {
  constructor(
    readonly count: number,
    readonly open: boolean,
    readonly onClear: () => void,
  ) {
    super();
  }
  eq(other: CompletedRow) {
    return other.count === this.count && other.open === this.open;
  }
  toDOM(view: EditorView) {
    const row = document.createElement("div");
    row.className = "cm-rem-completed";
    const toggle = document.createElement("button");
    toggle.className = "cm-rem-completed-toggle";
    toggle.textContent = t("{mark} Completed · {n}", { mark: this.open ? "▾" : "▸", n: this.count });
    toggle.addEventListener("mousedown", (e) => e.preventDefault());
    toggle.addEventListener("click", () => view.dispatch({ effects: setCompletedOpen.of(!this.open) }));
    row.append(toggle);
    if (!view.state.readOnly) {
      const clear = document.createElement("button");
      clear.className = "cm-rem-clear";
      clear.textContent = t("Clear completed");
      clear.addEventListener("mousedown", (e) => e.preventDefault());
      clear.addEventListener("click", () => this.onClear());
      row.append(clear);
    }
    return row;
  }
  ignoreEvent() {
    return true;
  }
}

/** The reminder whose context shows: the start of its line, and its link's target. */
type Shown = { at: number; target: string } | null;
const showContext = StateEffect.define<Shown>();
const shownContext = StateField.define<Shown>({
  create: () => null,
  update(shown, tr) {
    for (const e of tr.effects) if (e.is(showContext)) return e.value;
    // Any edit puts it away: the line it was under may be gone.
    return shown && tr.docChanged ? null : shown;
  },
});

/** A day's icon (`NOTEBOOK_PEN`): it opens the log in its day, in the app (an icon, not words; the developer,
 * 2026-11-06; not the "open outside" square, which read as opening a URL in the log: the developer, 2026-12-05). */
const OPEN_ICON = '<svg viewBox="0 0 24 24" width="1.2em" height="1.2em" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' + NOTEBOOK_PEN + '</svg>';

class ContextPreview extends WidgetType {
  constructor(
    readonly target: string,
    readonly load: (target: string) => Promise<LinkPreview | null>,
    readonly open: (target: string) => void,
  ) {
    super();
  }
  eq(other: ContextPreview) {
    return other.target === this.target;
  }
  toDOM() {
    const box = document.createElement("div");
    box.className = "cm-rem-context";
    const head = document.createElement("div");
    head.className = "cm-rem-context-head";
    const title = document.createElement("span");
    title.textContent = "…";
    const go = document.createElement("button");
    go.className = "cm-rem-context-open";
    go.title = t("Open in the day");
    go.setAttribute("aria-label", go.title);
    go.innerHTML = OPEN_ICON;
    go.addEventListener("mousedown", (e) => e.preventDefault());
    go.addEventListener("click", () => this.open(this.target));
    head.append(title, go);
    const body = document.createElement("div");
    body.className = "cm-rem-context-text";
    box.append(head, body);
    this.load(this.target).then(
      (preview) => {
        const time = this.target.split("#")[1]?.replace(/^.*T/, "");
        title.textContent = preview ? `${preview.title}${time ? ` · ${time}` : ""}` : t("Not a day of this journal");
        body.textContent = preview?.text ?? t("This entry isn't in its day any more.");
        if (preview?.text == null) body.classList.add("cm-rem-context-gone");
      },
      () => {
        title.textContent = t("Couldn't read that day");
      },
    );
    return box;
  }
  ignoreEvent() {
    return true;
  }
}

/** What an empty list says: how to add a reminder. */
class EmptyListHint extends WidgetType {
  eq() {
    return true;
  }
  toDOM(view: EditorView) {
    const box = document.createElement("div");
    box.className = "cm-rem-empty";
    const lines = [
      t("No reminders yet."),
      t("Type what to remember and press Enter: it's set for tomorrow at 09:00, and you can change the date and time in its line."),
      t("Or ask the agent from an entry on today: // remind me about this on Friday."),
    ];
    for (const text of lines) {
      const p = document.createElement("p");
      p.textContent = text;
      box.append(p);
    }
    if (!view.state.readOnly) {
      const add = document.createElement("button");
      add.className = "cm-rem-empty-add";
      add.textContent = t("Add a reminder");
      add.addEventListener("mousedown", (e) => e.preventDefault());
      add.addEventListener("click", () => addReminder(view));
      box.append(add);
    }
    return box;
  }
  ignoreEvent() {
    return true;
  }
}

/** Whether the list has no reminders, open or completed. */
function noReminders(state: EditorState): boolean {
  for (let n = 1; n <= state.doc.lines; n++) if (readReminder(state.doc.line(n).text)) return false;
  return true;
}

function decorate(state: EditorState, onClear: () => void): DecorationSet {
  const builder = new RangeSetBuilder<Decoration>();
  const doc = state.doc;
  if (noReminders(state)) {
    builder.add(0, 0, Decoration.widget({ widget: new EmptyListHint(), block: true, side: -1 }));
    return builder.finish();
  }
  const time = state.field(now);
  const group = completedRange(state);
  const open = state.field(completedOpen);
  for (let n = 1; n <= doc.lines; n++) {
    const line = doc.line(n);
    if (group && line.from === group.from) {
      builder.add(line.from, line.from, Decoration.widget({ widget: new CompletedRow(group.count, open, onClear), block: true, side: -1 }));
      if (!open) {
        builder.add(group.from, group.to, Decoration.replace({ block: true }));
        const last = doc.lineAt(group.to).number;
        n = last;
        continue;
      }
    }
    const r = readReminder(line.text);
    if (!r) continue;
    const due = !r.done && r.when !== null && r.when.getTime() <= time;
    const cls = ["cm-rem-line", r.done ? "cm-rem-done" : "", due ? "cm-rem-due" : "", r.when ? "" : "cm-rem-notime"].filter(Boolean).join(" ");
    builder.add(line.from, line.from, Decoration.line({ class: cls, attributes: r.when ? {} : { title: t("No time the app can read: write it as YYYY-MM-DD HH:MM") } }));
    if (r.when) builder.add(line.from + r.timeFrom, line.from + r.timeTo, Decoration.mark({ class: "cm-rem-time" }));
  }
  return builder.finish();
}

type Options = {
  /** Where a reminder came from, read from its day (`link_preview` in Rust). */
  preview?: (target: string) => Promise<LinkPreview | null>;
  /** Opens the day a reminder came from, at its entry (Open in the day). */
  openContext?: (target: string) => void;
  /** The changes that put the list in order (`tidy_list` in Rust). */
  tidy: (text: string) => Promise<TextChange[]>;
  /** Asks, then takes the completed reminders out (Clear completed). */
  clearCompleted: (view: EditorView) => void;
};

/** The editor extension for a reminder list. */
export function reminderList({ tidy, clearCompleted, preview = async () => null, openContext = () => {} }: Options): Extension {
  let viewOf: EditorView | null = null;
  const decorations = StateField.define<DecorationSet>({
    create: (state) => decorate(state, () => viewOf && clearCompleted(viewOf)),
    update: (deco, tr) =>
      tr.docChanged || tr.effects.some((e) => e.is(setCompletedOpen) || e.is(clockTicked)) ? decorate(tr.state, () => viewOf && clearCompleted(viewOf)) : deco,
    provide: (f) => EditorView.decorations.from(f),
  });

  // Keeps the order, and the clock.
  const keeper = ViewPlugin.fromClass(
    class {
      /** Where a reminder edited by hand, not yet put in its place, is. */
      pending: number | null = null;
      timer: number;
      running = false;
      constructor(readonly view: EditorView) {
        viewOf = view;
        this.timer = window.setInterval(() => view.dispatch({ effects: clockTicked.of(Date.now()) }), 30_000);
      }
      update(update: ViewUpdate) {
        const { state } = update;
        const ticked = update.transactions.some((tr) => tr.isUserEvent("input.check"));
        if (this.pending !== null && update.docChanged) this.pending = update.changes.mapPos(this.pending);
        if (!ticked && editedByHand(update)) this.pending = state.selection.main.head;
        const line = (pos: number) => state.doc.lineAt(Math.min(pos, state.doc.length)).number;
        const left = this.pending !== null && (line(state.selection.main.head) !== line(this.pending) || (update.focusChanged && !update.view.hasFocus));
        if (ticked || left) {
          this.pending = null;
          // Not inside an update, where a dispatch isn't allowed.
          queueMicrotask(() => void this.tidyNow());
        }
      }
      async tidyNow() {
        if (this.running) return;
        this.running = true;
        try {
          for (;;) {
            const doc = this.view.state.doc;
            const changes = await tidy(this.view.state.sliceDoc());
            if (!this.view.dom.isConnected) return;
            // Typed while Rust worked it out: again, from the new text.
            if (this.view.state.doc !== doc) continue;
            if (changes.length) this.view.dispatch({ changes, annotations: [Transaction.addToHistory.of(false), Transaction.userEvent.of("tidy")] });
            return;
          }
        } catch {
          // Left as it is: the order is a nicety, the text is what counts.
        } finally {
          this.running = false;
        }
      }
      destroy() {
        window.clearInterval(this.timer);
        viewOf = null;
      }
    },
  );

  // The preview of where a reminder came from, under its line.
  const previews = EditorView.decorations.compute([shownContext], (state) => {
    const shown = state.field(shownContext);
    if (!shown || shown.at > state.doc.length) return Decoration.none;
    const line = state.doc.lineAt(shown.at);
    return Decoration.set([Decoration.widget({ widget: new ContextPreview(shown.target, preview, openContext), block: true, side: 1 }).range(line.to)]);
  });

  // A click on a context link shows or puts away its preview; a click
  // anywhere else in the list puts it away. Before links.ts's Ctrl+click.
  const contextClicks = Prec.high(
    EditorView.domEventHandlers({
      mousedown(event, view) {
        if (event.button !== 0) return false;
        if (!contextClick(view, view.posAtCoords({ x: event.clientX, y: event.clientY }))) return false;
        event.preventDefault();
        return true;
      },
    }),
  );

  return [completedOpen, now, shownContext, decorations, previews, contextClicks, keeper, reminderTheme];
}

/** Whether the update has an edit typed, deleted, undone or redone by hand. */
function editedByHand(update: ViewUpdate): boolean {
  return update.transactions.some(
    (tr) => tr.docChanged && (tr.isUserEvent("input") || tr.isUserEvent("delete") || tr.isUserEvent("undo") || tr.isUserEvent("redo")),
  );
}

/**
 * Enter in a reminder list: at the end of a reminder it starts the next
 * one, with a time to change; on a reminder with no words it ends the list
 * there, as in other editors' lists. `false` lets the default Enter run.
 */
export function reminderEnter(view: EditorView): boolean {
  const { state } = view;
  const sel = state.selection.main;
  if (!sel.empty || state.readOnly) return false;
  const line = state.doc.lineAt(sel.head);
  if (sel.head !== line.to) return false;
  const r = readReminder(line.text);
  if (!r) {
    // A line of words: it becomes a reminder, and the next line waits for another.
    if (!isPlainWords(line.text)) return false;
    const bullet = `- [ ] ${defaultTime()} ${line.text.trim()}`;
    view.dispatch({
      changes: { from: line.from, to: line.to, insert: `${bullet}\n` },
      selection: { anchor: line.from + bullet.length + 1 },
      scrollIntoView: true,
      userEvent: "input",
    });
    return true;
  }
  const words = line.text.slice(r.timeTo).trim();
  if (!words) {
    // An empty reminder: its bullet goes, leaving an empty line.
    view.dispatch({ changes: { from: line.from, to: line.to, insert: "" }, userEvent: "input" });
    return true;
  }
  // The next reminder starts as a line of words, as above.
  view.dispatch({ changes: { from: line.to, insert: "\n" }, selection: { anchor: line.to + 1 }, scrollIntoView: true, userEvent: "input" });
  return true;
}

/** Whether a line is words a reminder can be made of: not empty, and not other markdown (a heading, list, quote, table or comment). */
export function isPlainWords(text: string): boolean {
  const t = text.trim();
  return t !== "" && !/^(#|[-*+] |\d+[.)] |>|\||<!--|```)/.test(t);
}

/**
 * Adds a reminder (the "+" button): a new bullet after the last open
 * reminder (before the completed ones), or at the end, with the cursor
 * after its time.
 */
export function addReminder(view: EditorView) {
  const { doc } = view.state;
  let after = -1;
  let firstDone = -1;
  for (let n = 1; n <= doc.lines; n++) {
    const r = readReminder(doc.line(n).text);
    if (!r) continue;
    if (r.done) {
      if (firstDone < 0) firstDone = n;
    } else {
      after = n;
    }
  }
  const bullet = `- [ ] ${defaultTime()} `;
  let from: number;
  let insert: string;
  if (after > 0) {
    from = doc.line(after).to;
    insert = `\n${bullet}`;
  } else if (firstDone > 0) {
    from = doc.line(firstDone).from;
    insert = `${bullet}\n`;
  } else {
    from = doc.length;
    insert = (doc.length && !doc.sliceString(doc.length - 1).endsWith("\n") ? "\n" : "") + bullet;
  }
  const anchor = from + (insert.startsWith("\n") ? insert.length : bullet.length);
  view.dispatch({ changes: { from, insert }, selection: { anchor }, scrollIntoView: true, userEvent: "input" });
  view.focus();
}

/**
 * A click at `pos` in a list: on a reminder's context link it shows the
 * entry it came from, or puts it away if shown (`true`); anywhere else it
 * puts away a preview shown (`false`: the click goes on as usual).
 */
export function contextClick(view: EditorView, pos: number | null): boolean {
  const shown = view.state.field(shownContext, false);
  const line = pos === null ? null : view.state.doc.lineAt(pos);
  const link = line && readReminder(line.text) ? contextLink(line.text) : null;
  if (line && link && pos! >= line.from + link.from && pos! <= line.from + link.to) {
    view.dispatch({ effects: showContext.of(shown?.at === line.from ? null : { at: line.from, target: link.target }) });
    return true;
  }
  if (shown) view.dispatch({ effects: showContext.of(null) });
  return false;
}

/** The editor's look for a list: its times, a due reminder, the completed row. */
const reminderTheme = EditorView.theme({
  ".cm-rem-time": { color: "var(--color-muted)", fontVariantNumeric: "tabular-nums", fontSize: "0.9em" },
  ".cm-rem-due .cm-rem-time": { color: "var(--color-accent)", fontWeight: "600" },
  ".cm-line.cm-rem-due": { backgroundColor: "color-mix(in srgb, var(--color-accent) 8%, transparent)", borderRadius: "4px" },
  ".cm-line.cm-rem-notime::after": { content: '"no time"', marginLeft: "8px", fontSize: "0.75em", color: "var(--color-warning)" },
  ".cm-rem-completed": { display: "flex", alignItems: "baseline", gap: "8px", padding: "14px 6px 4px" },
  ".cm-rem-completed button": {
    padding: "1px 8px",
    border: "none",
    borderRadius: "4px",
    background: "none",
    color: "var(--color-muted)",
    fontFamily: "var(--font-sans)",
    fontSize: "0.8em",
    cursor: "pointer",
  },
  ".cm-rem-completed button:hover": { color: "var(--color-fg)", backgroundColor: "var(--color-hover)" },
  ".cm-rem-clear": { marginLeft: "auto" },
  // An empty list's hint: muted, above where I type.
  ".cm-rem-empty": { padding: "4px 6px 14px", color: "var(--color-muted)", fontSize: "0.9em" },
  ".cm-rem-empty p": { margin: "0 0 4px" },
  ".cm-rem-empty-add": {
    marginTop: "6px",
    padding: "2px 12px",
    border: "1px solid var(--color-line)",
    borderRadius: "6px",
    background: "none",
    color: "var(--color-fg)",
    fontFamily: "var(--font-sans)",
    cursor: "pointer",
  },
  ".cm-rem-empty-add:hover": { backgroundColor: "var(--color-hover)" },
  // Where a reminder came from, under it: a quiet card, read-only.
  ".cm-rem-context": {
    margin: "0 0 0 28px",
    padding: "6px 10px 8px",
    borderLeft: "2px solid color-mix(in srgb, var(--color-link) 45%, var(--color-line))",
    backgroundColor: "color-mix(in srgb, var(--color-link) 5%, transparent)",
    borderRadius: "0 6px 6px 0",
  },
  ".cm-rem-context-head": { display: "flex", alignItems: "baseline", gap: "8px", fontSize: "0.75em", color: "var(--color-muted)" },
  ".cm-rem-context-open": {
    display: "inline-flex",
    marginLeft: "auto",
    padding: "2px 4px",
    border: "none",
    borderRadius: "4px",
    background: "none",
    color: "var(--color-link)",
    fontFamily: "var(--font-sans)",
    cursor: "pointer",
  },
  ".cm-rem-context-open:hover": { backgroundColor: "var(--color-hover)" },
  ".cm-rem-context-text": { whiteSpace: "pre-wrap", fontSize: "0.94em", maxHeight: "16em", overflowY: "auto" },
  ".cm-rem-context-gone": { fontStyle: "italic", color: "var(--color-muted)" },
});
