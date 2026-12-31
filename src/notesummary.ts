// A note's summary on its page (topics-by-content, TC-8): the `>`
// paragraph at the top of its document, which routes logs to it. Shown as
// the document's first paragraph, muted, a small Bot icon in its margin
// (the developer's pick from four, 2026-11-11: a ✦ said nothing and a
// tooltip is hard to hover, and a phone has none). A click or a tap on the
// icon opens a note under the paragraph saying what it is and how the
// agent treats my edits; again, it closes. A document with nothing in it
// shows a placeholder to write there, and asks for no scope. While I write in the summary (the
// editor focused, the cursor or selection on its lines), the icon and the
// note go, as the markdown's `>` comes back there (the developer,
// 2026-11-11). Rust reads the same paragraph
// (`notes::split_lead`): lines starting with `>` at the top, after any
// blank lines, up to the first that doesn't.
//
// CodeMirror idiom: decorations are computed from the document in a
// StateField, so they follow every edit. `Decoration.line` adds a class to
// a whole line's element (styled in Editor's theme, `.cm-note-summary`);
// `Decoration.widget` draws an element of ours in the text that isn't in
// the document: the icon (inline, placed in the margin by CSS) and the
// note (a block under the paragraph). A widget's clicks are its own
// (`ignoreEvent`), so a tap on the icon doesn't move the cursor.
// `placeholder` is CodeMirror's own: drawn only while the document is
// empty, never written to it.
//
// Since TC-9 (2026-11-12) the line is the note's scope, what kind of log
// belongs there, and mine once I edit it: the agent then leaves it alone.
// The pod knows whose it is (`owner`); the icon says it, a Bot for the
// agent's and a pin for mine, and the note of mine has "Let <agent> keep
// it". My typing in the line makes it mine here at once.
import { type EditorState, type Extension, Prec, StateEffect, StateField, Transaction } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate, WidgetType, keymap, placeholder } from "@codemirror/view";
import { t } from "./i18n";

/** The line numbers (from 1) of the summary at the top of `doc`'s text; empty when it has none. */
export function summaryLines(state: EditorState): number[] {
  const doc = state.doc;
  const out: number[] = [];
  for (let n = 1; n <= doc.lines; n++) {
    const text = doc.line(n).text;
    if (text.trimStart().startsWith(">")) out.push(n);
    else if (text.trim() === "" && out.length === 0) continue;
    else break;
  }
  return out;
}

/** Whose the line is: the agent's to keep, or mine, left as I wrote it. `null`: not known (no pod). */
export type Owner = "agent" | "mine" | null;

/** The words of the note under the summary, the agent named; `mine`: a line I wrote or edited. */
export function summaryNote(agent: string, mine = false): string {
  return mine
    ? t("The note's scope: what kind of log belongs here. Logs are matched to the note by it. It's yours: {agent} leaves it as you wrote it.", { agent })
    : t("The note's scope: what kind of log belongs here. Logs are matched to the note by it. {agent} keeps it; edit it and it's yours, left as you wrote it. Delete it for a fresh one.", { agent });
}

/** Asks the pod whose the line is (`agent`, `mine`, `none`); with `handBack`, a line of mine becomes the agent's to keep. */
export type SummaryOwner = (handBack?: boolean) => Promise<string>;

/** Whose the line is, as the pod or my typing says. */
const setOwner = StateEffect.define<Owner>();

/** Opens or closes the note under the summary. */
const toggleNote = StateEffect.define<null>();

/** The editor gained (`true`) or lost focus: a field can't ask the view. */
const setFocus = StateEffect.define<boolean>();

/** Lucide's "bot", as `markup.ts` draws its sparkle. */
const BOT =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 8V4H8"/><rect width="16" height="12" x="4" y="8" rx="2"/><path d="M2 14h2"/><path d="M20 14h2"/><path d="M15 13v2"/><path d="M9 13v2"/></svg>';

/** Lucide's "pin": a line of mine, held as I wrote it. */
const PIN =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 17v5"/><path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z"/></svg>';

/** Lucide's "refresh-cw". */
const REFRESH =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/></svg>';

/** A refresh asked for is running (`true`), or done. */
const setRefreshing = StateEffect.define<boolean>();
/** What a refresh came to, said under the summary; `null` says nothing. */
const setSaid = StateEffect.define<string | null>();

/**
 * What the pod's answer to a refresh (`refresh` in `pod/src/agent/summaries.rs`)
 * says under the summary; `null` when the summary itself shows it (rewritten,
 * or the rewrite drawn as a suggestion on it).
 */
export function refreshWords(outcome: string, agent: string): string | null {
  switch (outcome) {
    case "unchanged":
      return t("No change: {agent} finds the line still fits the note.", { agent });
    case "waiting":
      return t("{agent}'s last suggestion on this note waits for you: approve or reject it first.", { agent });
    case "busy":
      return t("A workflow is changing this note: try again once it's done.");
    case "empty":
      return t("Nothing to write one from yet.");
    default:
      return null;
  }
}

/** Asks the pod for a new summary: what came of it (`refreshWords`). */
export type RefreshSummary = () => Promise<string>;

class Mark extends WidgetType {
  constructor(
    readonly open: boolean,
    /** A line of mine: a pin in the Bot's place. */
    readonly mine: boolean,
  ) {
    super();
  }
  eq(other: Mark) {
    return other.open === this.open && other.mine === this.mine;
  }
  toDOM(view: EditorView) {
    const button = document.createElement("button");
    button.className = this.mine ? "cm-note-summary-mark cm-note-summary-mine" : "cm-note-summary-mark";
    button.type = "button";
    button.innerHTML = this.mine ? PIN : BOT;
    button.setAttribute("aria-label", t("What this line is"));
    button.setAttribute("aria-expanded", String(this.open));
    // Not a focus move into the editor: the cursor stays where it was.
    button.addEventListener("mousedown", (e) => e.preventDefault());
    button.addEventListener("click", (e) => {
      e.preventDefault();
      view.dispatch({ effects: toggleNote.of(null) });
    });
    return button;
  }
  ignoreEvent() {
    return true;
  }
}

/**
 * The note under the summary: what the line is, or what a refresh came to.
 * With a pod, the refresh icon at its bottom right (the developer,
 * 2026-11-12: there with the explanation, not under the agent's icon all
 * the time).
 */
class Note extends WidgetType {
  constructor(
    readonly words: string,
    /** Writes the summary again now, if the pod can (the developer, 2026-11-11). */
    readonly refresh: ((view: EditorView) => void) | null,
    readonly refreshing: boolean,
    /** Hands a line of mine back to the agent, its label ("Let Iris keep it"); `null` on the agent's own. */
    readonly handBack: { label: string; run: (view: EditorView) => void } | null,
  ) {
    super();
  }
  eq(other: Note) {
    return other.words === this.words && !!other.refresh === !!this.refresh && other.refreshing === this.refreshing && other.handBack?.label === this.handBack?.label;
  }
  toDOM(view: EditorView) {
    const div = document.createElement("div");
    div.className = "cm-note-summary-note";
    div.setAttribute("role", "note");
    div.appendChild(document.createElement("span")).textContent = this.words;
    if (this.handBack) {
      const handBack = this.handBack;
      const give = div.appendChild(document.createElement("button"));
      give.className = "cm-note-summary-give";
      give.type = "button";
      give.textContent = handBack.label;
      give.addEventListener("mousedown", (e) => e.preventDefault());
      give.addEventListener("click", (e) => {
        e.preventDefault();
        handBack.run(view);
      });
    }
    if (this.refresh) {
      const refresh = this.refresh;
      const again = div.appendChild(document.createElement("button"));
      again.className = this.refreshing ? "cm-note-summary-refresh cm-note-summary-refreshing" : "cm-note-summary-refresh";
      again.type = "button";
      again.innerHTML = REFRESH;
      // On a line of mine it only suggests: the line stays until I approve.
      again.title = this.refreshing ? t("Checking the line…") : this.handBack ? t("Ask for a suggestion") : t("Check the line again now");
      again.setAttribute("aria-label", again.title);
      again.disabled = this.refreshing;
      again.addEventListener("mousedown", (e) => e.preventDefault());
      again.addEventListener("click", (e) => {
        e.preventDefault();
        refresh(view);
      });
    }
    return div;
  }
  ignoreEvent() {
    return true;
  }
}

// The first words typed into an empty note are the note's, not its scope (the developer, 2026-12-01: "I should
// just be able to write"; until then `> ` was put in front of them, and a new note asked what it was about before
// it took a word). The scope comes from the agent with the note's first log (`summaries::next`), or from me, typing
// a `>` line at the top.

/**
 * Enter at the end of the scope's last line, with words on it, leaves the
 * scope: a blank line and the cursor on a plain line under it (the
 * developer, 2026-11-21: a note made by hand had every line typed turned
 * into the scope, as markdown's Enter carries a quote on). The scope stays
 * one line I write first; the blank line keeps other markdown apps from
 * reading the next line into the quote. A longer scope is still mine to
 * write by typing `>` on the next line.
 */
// Highest: markdown's own keymap is `Prec.high` too, and its Enter carries the quote on.
const leaveScope = Prec.highest(
  keymap.of([
    {
      key: "Enter",
      run: (view) => {
        const { main } = view.state.selection;
        if (!main.empty || view.state.selection.ranges.length > 1) return false;
        const line = view.state.doc.lineAt(main.head);
        const lines = summaryLines(view.state);
        if (main.head !== line.to || lines[lines.length - 1] !== line.number || line.text.replace(/^\s*>\s*/, "") === "") return false;
        view.dispatch({ changes: { from: main.head, insert: "\n\n" }, selection: { anchor: main.head + 2 }, scrollIntoView: true, userEvent: "input" });
        return true;
      },
    },
  ]),
);

/** Backspace right after the summary's opening `> ` takes both away, as it came. */
const backspaceMarker = Prec.high(
  keymap.of([
    {
      key: "Backspace",
      run: (view) => {
        const { main } = view.state.selection;
        if (!main.empty || view.state.selection.ranges.length > 1) return false;
        const line = view.state.doc.lineAt(main.head);
        if (main.head !== line.from + 2 || line.text.slice(0, 2) !== "> " || !summaryLines(view.state).includes(line.number)) return false;
        view.dispatch({ changes: { from: line.from, to: line.from + 2 }, userEvent: "delete.backward" });
        return true;
      },
    },
  ]),
);

/**
 * The summary's look, its icon and note, and the placeholder of an empty
 * document; `agent`: the pod's agent's name. `refresh`, read at each
 * drawing: the pod's check of the line now, offered by an icon at the
 * note's bottom right (none without a pod). `owner`, read likewise: the
 * pod's word on whose the line is, asked when the document opens and when
 * the line changes by another hand than mine.
 */
export function noteSummary(agent: string, refresh: () => RefreshSummary | undefined = () => undefined, owner: () => SummaryOwner | undefined = () => undefined): Extension {
  const line = (classes: string) => Decoration.line({ class: `cm-note-summary ${classes}` });
  const first = line("cm-note-summary-first");
  const rest = line("");
  /** Whether I'm writing in the summary: focused, a selection touching its lines. */
  const writing = (state: EditorState, focused: boolean, lines: number[]) =>
    focused && lines.length > 0 && state.selection.ranges.some((r) => state.doc.lineAt(r.from).number <= lines[lines.length - 1] && state.doc.lineAt(r.to).number >= lines[0]);
  const run = (view: EditorView) => {
    const ask = refresh();
    if (!ask || view.state.field(field).refreshing) return;
    view.dispatch({ effects: [setRefreshing.of(true), setSaid.of(null)] });
    const done = (said: string | null) => {
      // The editor may be gone meanwhile (another note opened).
      if (view.dom.isConnected) view.dispatch({ effects: [setRefreshing.of(false), setSaid.of(said)] });
    };
    ask().then(
      (outcome) => done(refreshWords(outcome, agent)),
      (e: unknown) => done(e instanceof Error ? e.message : typeof e === "object" && e && "message" in e ? String((e as { message: unknown }).message) : String(e)),
    );
  };
  /** Asks the pod whose the line is, handing mine back first with `handBack`. */
  const askOwner = (view: EditorView, handBack = false) => {
    const ask = owner();
    if (!ask) return;
    ask(handBack).then(
      (whose) => {
        if (view.dom.isConnected) view.dispatch({ effects: setOwner.of(whose === "mine" ? "mine" : whose === "agent" ? "agent" : null) });
      },
      () => {}, // offline: the icon stays as it is
    );
  };
  /** The summary's own words, to see whether a change touched it. */
  const lead = (state: EditorState) => summaryLines(state).map((n) => state.doc.line(n).text).join("\n");
  type Value = { open: boolean; focused: boolean; refreshing: boolean; said: string | null; owner: Owner; marks: DecorationSet };
  const build = (state: EditorState, v: Omit<Value, "marks">): DecorationSet => {
    const lines = summaryLines(state);
    if (lines.length === 0) return Decoration.none;
    const start = state.doc.line(lines[0]).from;
    const end = state.doc.line(lines[lines.length - 1]).to;
    const can = refresh() ? run : null;
    const marks = lines.map((n, i) => (i > 0 ? rest : first).range(state.doc.line(n).from));
    if (!writing(state, v.focused, lines)) {
      const mine = v.owner === "mine";
      marks.push(Decoration.widget({ widget: new Mark(v.open, mine), side: -1 }).range(start));
      const note = v.said ?? (v.open ? summaryNote(agent, mine) : null);
      const handBack = mine && owner() ? { label: t("Let {agent} keep it", { agent }), run: (view: EditorView) => askOwner(view, true) } : null;
      if (note) marks.push(Decoration.widget({ widget: new Note(note, can, v.refreshing, handBack), block: true, side: 1 }).range(end));
    }
    return Decoration.set(marks, true);
  };
  const field: StateField<Value> = StateField.define<Value>({
    create: (state) => {
      const v = { open: false, focused: false, refreshing: false, said: null, owner: null };
      return { ...v, marks: build(state, v) };
    },
    update(value, tr) {
      let { open, focused, refreshing, said, owner: whose } = value;
      for (const e of tr.effects) {
        if (e.is(toggleNote)) {
          open = !open;
          said = null;
        }
        if (e.is(setFocus)) focused = e.value;
        if (e.is(setRefreshing)) refreshing = e.value;
        if (e.is(setSaid)) said = e.value;
        if (e.is(setOwner)) whose = e.value;
      }
      // My typing in the line makes it mine, before the pod has seen it.
      if (whose !== "mine" && owner() && tr.docChanged && tr.annotation(Transaction.userEvent) && lead(tr.state) !== "" && lead(tr.startState) !== lead(tr.state)) whose = "mine";
      // Writing in it closes the note: it doesn't come back by itself.
      if ((open || said) && writing(tr.state, focused, summaryLines(tr.state))) {
        open = false;
        said = null;
      }
      const changed = open !== value.open || focused !== value.focused || refreshing !== value.refreshing || said !== value.said || whose !== value.owner || tr.docChanged || tr.selection !== undefined;
      const v = { open, focused, refreshing, said, owner: whose };
      return changed ? { ...v, marks: build(tr.state, v) } : value;
    },
    provide: (f) => EditorView.decorations.from(f, (v) => v.marks),
  });
  // Whose it is, asked of the pod: at the start, and when the line changes
  // by another hand than mine (a sync, the agent's write).
  const whose = ViewPlugin.fromClass(
    class {
      constructor(view: EditorView) {
        askOwner(view);
      }
      update(u: ViewUpdate) {
        if (u.docChanged && u.transactions.some((tr) => tr.docChanged && !tr.annotation(Transaction.userEvent)) && lead(u.startState) !== lead(u.state)) askOwner(u.view);
      }
    },
  );
  return [field, whose, leaveScope, backspaceMarker, EditorView.focusChangeEffect.of((_state, focusing) => setFocus.of(focusing)), placeholder(t("Write here…"))];
}
