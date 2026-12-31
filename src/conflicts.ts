import { type EditorState, Facet, type Range, StateEffect, StateField, type Text } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate, WidgetType } from "@codemirror/view";
import type { PendingConflict } from "./api";
import { isPhone } from "./device";
import { onScrolled, scrollerOf } from "./flow";
import { clockTime } from "./clock";
import { agentName, postMarker, threadEnd } from "./entries";
import { heldOpen } from "./sections";
import { t } from "./i18n";

// Changes from another device that met changes here to the same lines
// (SYNC-5, docs/epics/pod-sync.md), drawn where they are as a git-style
// diff: the day's lines (`kept`) marked red, the other side's lines below
// them in green: "Keep this" under the red lines, "Use this" over the green. The conflicts live in
// `.todayd/conflicts/` (core/src/merge.rs) and are loaded by the editor's
// owner; the day's text changes only on "Use this", as an ordinary editor
// change (so Ctrl+Z takes it back). The agent's suggested edits (AGT-7)
// are kept and drawn the same way, `by` its id: my text red, its own green,
// with Reject and Approve.
//
// A conflict is found by its `kept` text, searched from its entry's or
// section's marker. If the day no longer has that text (edited since), the
// other side's lines are shown at the top of the day with "Dismiss" only.

/** Replaces the conflicts shown (all of them, as loaded). */
export const setConflicts = StateEffect.define<PendingConflict[]>();

/**
 * Called when a conflict is accepted or rejected, after any change to the
 * day: the owner takes it out of its file and loads the rest again.
 */
type OnResolved = (view: EditorView, conflict: PendingConflict) => void | Promise<void>;

export const conflictResolved = Facet.define<OnResolved, OnResolved>({
  combine: (values) => values[0] ?? (() => {}),
});

type Placed = { pending: PendingConflict; from: number; to: number } | { pending: PendingConflict; from: null; to: null };

const lf = (text: string) => text.replace(/\r\n/g, "\n");

/** The start of the marker line that names `block`'s entry or section, by its created time or id (stamps change with edits). */
function blockStart(text: string, block: string | undefined): number {
  // Left out of the file when empty (`skip_serializing_if`): undefined here.
  if (!block) return 0;
  // In a note: the heading line it is under (a move's removal), so of two
  // copies the one in its own section is found. As `merge::locate`.
  if (block.startsWith("#")) {
    if (text.startsWith(`${block}\n`)) return 0;
    const at = text.indexOf(`\n${block}\n`);
    return at < 0 ? 0 : at + 1;
  }
  const key = /^<!-- (entry (\d{4}-\d{2}-\d{2} )?\d{2}:\d{2}|section [a-z0-9-]+)[ -]/.exec(block)?.[1];
  if (!key) return 0;
  const line = `<!-- ${key} `;
  if (text.startsWith(line)) return 0;
  const at = text.indexOf(`\n${line}`);
  return at < 0 ? 0 : at + 1;
}

/** Where each conflict's `kept` text is in `doc`, if it still is. */
export function place(doc: Text, pending: readonly PendingConflict[]): Placed[] {
  const text = doc.toString();
  return pending.map((p) => {
    const kept = lf(p.conflict.kept);
    let at = kept ? text.indexOf(kept, blockStart(text, p.conflict.block)) : -1;
    if (at < 0 && kept) at = text.indexOf(kept);
    // A file that isn't there yet (a skill the agent drafted, new): its
    // whole text is the suggestion, in place of nothing.
    if (!kept && !!p.by && text.trim() === "") return { pending: p, from: 0, to: text.length };
    return at < 0 ? { pending: p, from: null, to: null } : { pending: p, from: at, to: at + kept.length };
  });
}

/**
 * The agent's suggestion to delete a reply or a whole thread (delete-posts
 * skill): no lines of its own, and the day's from a marker on.
 */
export function isDeletion(pending: PendingConflict): boolean {
  return !!pending.by && pending.conflict.other === "" && (pending.conflict.kept.startsWith("<!-- ") || isForgetting(pending));
}

/** The agent asking whether to forget a fact past its day (pod `agent/expiry.rs`): its line taken out of a memory file. */
function isForgetting(pending: PendingConflict): boolean {
  return !!pending.file?.startsWith("memory/");
}

/**
 * What a deletion `name` suggests does, in words: "Iris suggests deleting this reply", "… deleting this entry and its 2 replies",
 * "… forgetting this fact"; with `away`, "a reply", "an entry and its 2 replies", "a fact". Each a whole sentence, so another language orders it.
 */
function deletionWords(name: string, pending: PendingConflict, away = false): string {
  if (isForgetting(pending)) return away ? t("{name} suggests forgetting a fact", { name }) : t("{name} suggests forgetting this fact", { name });
  const kept = pending.conflict.kept;
  if (kept.startsWith("<!-- reply ")) return away ? t("{name} suggests deleting a reply", { name }) : t("{name} suggests deleting this reply", { name });
  const n = (lf(kept).match(/^<!-- reply /gm) ?? []).length;
  if (n === 0) return away ? t("{name} suggests deleting an entry", { name }) : t("{name} suggests deleting this entry", { name });
  if (n === 1) return away ? t("{name} suggests deleting an entry and its reply", { name }) : t("{name} suggests deleting this entry and its reply", { name });
  return away ? t("{name} suggests deleting an entry and its {n} replies", { name, n }) : t("{name} suggests deleting this entry and its {n} replies", { name, n });
}

/** The change "Use this" makes for a conflict placed in the day. */
function changeFor(state: EditorState, pending: PendingConflict, from: number, to: number): { from: number; to: number; insert: string } {
  // A deletion takes its text, markers and all.
  if (isDeletion(pending)) return { from, to, insert: "" };
  let insert = lf(pending.conflict.other);
  // Only the lines that differ change: a suggestion that takes in a
  // section's heading line keeps it as it is, as the editor guards a bar's
  // lines (the developer, 2026-11-11: an approved weekly todo, matched with
  // its heading, was dropped).
  const kept = state.sliceDoc(from, to).split(/(?<=\n)/);
  const other = insert.split(/(?<=\n)/);
  let head = 0;
  while (head < kept.length && head < other.length && kept[head] === other[head]) head++;
  let tail = 0;
  while (tail < kept.length - head && tail < other.length - head && kept[kept.length - 1 - tail] === other[other.length - 1 - tail]) tail++;
  if (head > 0 || tail > 0) {
    from += kept.slice(0, head).join("").length;
    to -= kept.slice(kept.length - tail).join("").length;
    insert = other.slice(head, other.length - tail).join("");
  }
  // The lines' last break stays: the next entry's header may follow it, and
  // the editor drops a change that touches a header's line breaks (entries.ts).
  if (to > 0 && state.doc.lineAt(to).from === to) {
    if (to > from && insert !== "") {
      to -= 1;
      if (insert.endsWith("\n")) insert = insert.slice(0, -1);
    } else if (from > 0 && (insert === "" || insert.endsWith("\n"))) {
      // Lines only added or only taken away: the change moves before the
      // break above, so the break before the next header stays untouched.
      from -= 1;
      to -= 1;
      insert = insert === "" ? "" : "\n" + insert.slice(0, -1);
    }
  }
  return { from, to, insert };
}

/**
 * Applies conflicts placed in the day, those that don't overlap, as one
 * change for the edits and one for the deletions: an edit is a typed change
 * (`input.conflict`), a deletion not, as Delete on a header does
 * (entries.ts, `deletePost`), so the editor's guard for headers leaves it
 * be. The conflicts applied, in order.
 */
function apply(view: EditorView, pending: readonly PendingConflict[]): PendingConflict[] {
  const placed = place(view.state.doc, pending)
    .filter((p): p is Placed & { from: number; to: number } => p.from !== null)
    .sort((a, b) => a.from - b.from);
  const taken: (typeof placed)[number][] = [];
  for (const p of placed) if (!taken.some((t) => p.from < t.to && t.from < p.to)) taken.push(p);
  const edited = taken.filter((p) => !isDeletion(p.pending));
  const edits = edited.map((p) => changeFor(view.state, p.pending, p.from, p.to));
  const deletions = taken.filter((p) => isDeletion(p.pending));
  const done: PendingConflict[] = [];
  // A change the editor's guards drop leaves the day as it was: those
  // suggestions stay, rather than being resolved as approved with their
  // text lost (the developer, 2026-11-11).
  const changed = (dispatch: () => void) => {
    const before = view.state.doc;
    dispatch();
    return view.state.doc !== before;
  };
  if (edits.length && changed(() => view.dispatch({ changes: edits, userEvent: "input.conflict" }))) done.push(...edited.map((p) => p.pending));
  if (deletions.length) {
    // Placed again in the day as the edits left it.
    const now = place(view.state.doc, deletions.map((p) => p.pending)).filter((p) => p.from !== null) as (Placed & { from: number; to: number })[];
    if (now.length && changed(() => view.dispatch({ changes: now.map((p) => ({ from: p.from, to: p.to })) }))) done.push(...now.map((p) => p.pending));
  }
  return done;
}

/** Resolves conflicts one after another: each takes it out of the same file. */
async function resolveAll(view: EditorView, pending: readonly PendingConflict[]) {
  for (const p of pending) await view.state.facet(conflictResolved)(view, p);
}

/** "Use this": the other side's lines in place of the day's, then resolved. */
export function accept(view: EditorView, pending: PendingConflict): boolean {
  if (apply(view, [pending]).length === 0) return false;
  void view.state.facet(conflictResolved)(view, pending);
  return true;
}

/**
 * "Approve all": every suggestion the agent made in one answer (one file),
 * as one change, then each resolved. Those since changed stay to dismiss.
 */
export function acceptAll(view: EditorView, batch: readonly PendingConflict[]): number {
  const done = apply(view, batch);
  void resolveAll(view, done);
  return done.length;
}

/** "Keep this" (or "Dismiss"): the day stays as it is. */
export function reject(view: EditorView, pending: PendingConflict) {
  view.state.facet(conflictResolved)(view, pending);
}

function from(pending: PendingConflict): string {
  const time = new Date(pending.at);
  const at = Number.isNaN(time.getTime()) ? null : clockTime(`${time.getHours()}:${String(time.getMinutes()).padStart(2, "0")}`);
  if (pending.device === "disk") return at === null ? t("Changed on disk") : t("Changed on disk at {time}", { time: at });
  if (pending.fromHere) {
    if (isPhone) return at === null ? t("From this phone") : t("From this phone at {time}", { time: at });
    return at === null ? t("From this computer") : t("From this computer at {time}", { time: at });
  }
  return at === null ? t("From {device}", { device: pending.device }) : t("From {device} at {time}", { device: pending.device, time: at });
}

/** Each conflict's drawn diff, for "Show" to find and flash. */
const drawn = new WeakMap<HTMLElement, PendingConflict>();

/**
 * A line at the end of the thread I asked in pointing to the agent's
 * suggestions elsewhere on the day (the developer, 2026-11-06: a diff off
 * screen goes unseen, and the chance to approve it with it): "Iris
 * suggests deleting this entry ↑ · Show". Show scrolls to one and flashes
 * it, then to the next on another press. It goes when they are resolved.
 */
class PointerWidget extends WidgetType {
  constructor(
    /** Off in the day: each suggestion and where it starts. */
    readonly targets: { pending: PendingConflict; from: number }[],
    /** Where the line is: the thread's end. */
    readonly at: number,
  ) {
    super();
  }

  eq(other: PointerWidget) {
    return this.at === other.at && JSON.stringify(this.targets) === JSON.stringify(other.targets);
  }

  toDOM(view: EditorView) {
    const name = agentName(view.state) ?? this.targets[0].pending.device;
    const row = document.createElement("div");
    row.className = "cm-suggest-pointer";
    const words = row.appendChild(document.createElement("span"));
    words.className = "cm-conflict-by";
    const arrow = row.appendChild(document.createElement("span"));
    const only = this.targets.length === 1 ? this.targets[0].pending : null;
    words.textContent = only
      ? isDeletion(only)
        ? deletionWords(name, only, true)
        : t("{name} suggests an edit", { name })
      : t("{name} suggests {n} changes", { name, n: this.targets.length });
    let next = 0;
    const point = () => (arrow.textContent = this.targets[next % this.targets.length].from < this.at ? "↑" : "↓");
    point();
    const b = row.appendChild(document.createElement("button"));
    b.className = "cm-conflict-button";
    b.textContent = t("Show");
    b.title = this.targets.length > 1 ? t("Show each in turn") : t("Show it");
    b.addEventListener("mousedown", (e) => e.preventDefault());
    b.addEventListener("click", () => {
      const target = this.targets[next % this.targets.length];
      next++;
      if (this.targets.length > 1) point();
      showConflict(view, target.pending, target.from);
    });
    return row;
  }

  ignoreEvent() {
    return true;
  }
}

/** Scrolls to a suggestion placed at `from` and flashes its diff. */
function showConflict(view: EditorView, pending: PendingConflict, from: number) {
  // A hidden or folded section shows itself while it waits (`heldOpen`), so it is drawn.
  view.dispatch({ effects: EditorView.scrollIntoView(from, { y: "center" }) });
  // Drawn once the scroll has brought it into the editor's viewport.
  const flash = (tries: number) => {
    const el = [...view.dom.querySelectorAll<HTMLElement>("[data-conflict]")].find((e) => drawn.get(e) === pending);
    if (!el) {
      if (tries > 0) requestAnimationFrame(() => flash(tries - 1));
      return;
    }
    el.classList.remove("cm-conflict-flash");
    void el.offsetWidth; // restarts the animation on a second press
    el.classList.add("cm-conflict-flash");
  };
  requestAnimationFrame(() => flash(10));
}

/**
 * Where to point to the agent's suggestions placed in the day, by the
 * thread each was asked in: at that thread's end, for those outside it
 * (one inside is right there already).
 */
function pointers(state: EditorState, placed: readonly Placed[]): Range<Decoration>[] {
  const threads = new Map<string, { pending: PendingConflict; from: number }[]>();
  for (const p of placed) {
    const asked = p.pending.by && p.pending.asked_in;
    if (!asked || p.from === null) continue;
    threads.set(asked, [...(threads.get(asked) ?? []), { pending: p.pending, from: p.from }]);
  }
  const marks: Range<Decoration>[] = [];
  if (threads.size === 0) return marks;
  for (const [created, all] of threads) {
    const head = postMarker(state, -1, created, 0);
    const end = threadEnd(state, -1, created)?.end;
    if (!head || end === undefined) continue;
    const away = all.filter((t) => t.from < head.from || t.from > end).sort((a, b) => a.from - b.from);
    if (away.length) marks.push(Decoration.widget({ widget: new PointerWidget(away, end), block: true, side: 2 }).range(end));
  }
  return marks;
}

class ConflictWidget extends WidgetType {
  constructor(
    readonly pending: PendingConflict,
    /** Its lines are no longer in the day: shown at the top, to dismiss. */
    readonly unplaced: boolean,
    /** The agent's suggestions in the day from the same answer as this one (its file), itself included. */
    readonly batch = 1,
  ) {
    super();
  }

  eq(other: ConflictWidget) {
    return this.unplaced === other.unplaced && this.batch === other.batch && JSON.stringify(this.pending) === JSON.stringify(other.pending);
  }

  /** "Approve all N" beside an answer's suggestion when it made several (the developer, 2026-11-05). */
  approveAll(view: EditorView, row: HTMLElement) {
    if (this.batch < 2) return;
    const b = row.appendChild(document.createElement("button"));
    b.className = "cm-conflict-button cm-conflict-all";
    b.textContent = t("Approve all {n}", { n: this.batch });
    b.title = t("Approve every suggestion from this answer");
    b.addEventListener("mousedown", (e) => e.preventDefault());
    b.addEventListener("click", () => acceptAll(view, shownConflicts(view.state).filter((p) => p.path === this.pending.path && p.by)));
  }

  toDOM(view: EditorView) {
    // A heading with its own button: one under the red lines (unless they
    // are gone), one over the green. Each button acts on the lines it is
    // with, so there is nothing to work out.
    const head = (parent: HTMLElement, className: string, text: string, button: string, run: () => void, by = false) => {
      const el = parent.appendChild(document.createElement("div"));
      el.className = `cm-conflict-head ${className}`;
      const span = el.appendChild(document.createElement("span"));
      span.textContent = text;
      if (by) span.className = "cm-conflict-by";
      const b = el.appendChild(document.createElement("button"));
      b.className = "cm-conflict-button";
      b.textContent = button;
      b.addEventListener("mousedown", (e) => e.preventDefault());
      b.addEventListener("click", run);
      return el;
    };
    const wrap = document.createElement("div");
    wrap.dataset.conflict = "";
    drawn.set(wrap, this.pending);
    const el = document.createElement("div");
    el.className = "cm-conflict";
    if (this.pending.by) {
      // The agent's suggestion: its name as the editor shows it elsewhere.
      const name = agentName(view.state) ?? this.pending.device;
      if (isDeletion(this.pending) && !this.unplaced) {
        // Not a diff: one question under what it would take, which is marked.
        wrap.appendChild(el);
        el.classList.add("cm-conflict-delete");
        const ask = el.appendChild(document.createElement("div"));
        ask.className = "cm-conflict-head";
        const words = ask.appendChild(document.createElement("span"));
        words.className = "cm-conflict-by";
        words.textContent = deletionWords(name, this.pending);
        for (const [label, className, run] of [
          [isForgetting(this.pending) ? t("Forget") : t("Delete"), "cm-conflict-button cm-conflict-confirm", () => accept(view, this.pending)],
          [t("Keep"), "cm-conflict-button", () => reject(view, this.pending)],
        ] as const) {
          const b = ask.appendChild(document.createElement("button"));
          b.className = className;
          b.textContent = label;
          b.addEventListener("mousedown", (e) => e.preventDefault());
          b.addEventListener("click", run);
        }
        this.approveAll(view, ask);
        return wrap;
      }
      if (this.unplaced) {
        wrap.appendChild(el);
        head(el, "", t("{name}'s suggestion, for lines since changed", { name }), t("Dismiss"), () => reject(view, this.pending), true);
      } else {
        head(wrap, "cm-conflict-kept-head", t("Your text"), t("Reject"), () => reject(view, this.pending));
        wrap.appendChild(el);
        this.approveAll(view, head(el, "", t("{name} suggests", { name }), t("Approve"), () => accept(view, this.pending), true));
      }
    } else if (this.unplaced) {
      wrap.appendChild(el);
      head(el, "", t("{from}, for lines since changed here", { from: from(this.pending) }), t("Dismiss"), () => reject(view, this.pending));
    } else {
      head(wrap, "cm-conflict-kept-head", t("In the day now"), t("Keep this"), () => reject(view, this.pending));
      wrap.appendChild(el);
      head(el, "", from(this.pending), t("Use this"), () => accept(view, this.pending));
    }
    const other = el.appendChild(document.createElement("div"));
    other.className = "cm-conflict-other";
    other.textContent = lf(this.pending.conflict.other).replace(/\n$/, "") || t("(no lines)");
    return wrap;
  }

  ignoreEvent() {
    return true;
  }
}

function decorate(state: EditorState, placed: readonly Placed[]): DecorationSet {
  const marks: Range<Decoration>[] = [];
  // The agent's suggestions placed in the day, by answer (file).
  const batches = new Map<string, number>();
  for (const p of placed) if (p.pending.by && p.from !== null) batches.set(p.pending.path, (batches.get(p.pending.path) ?? 0) + 1);
  for (const p of placed) {
    if (p.from === null) {
      marks.push(Decoration.widget({ widget: new ConflictWidget(p.pending, true), block: true, side: -1 }).range(0));
      continue;
    }
    const first = state.doc.lineAt(p.from);
    // `kept` ends with its line break: its last line is the one before.
    const last = state.doc.lineAt(Math.max(p.from, p.to - (p.to > p.from && state.doc.sliceString(p.to - 1, p.to) === "\n" ? 1 : 0)));
    for (let n = first.number; n <= last.number; n++) {
      marks.push(Decoration.line({ class: "cm-conflict-kept" }).range(state.doc.line(n).from));
    }
    marks.push(Decoration.widget({ widget: new ConflictWidget(p.pending, false, p.pending.by ? (batches.get(p.pending.path) ?? 1) : 1), block: true, side: 1 }).range(last.to));
  }
  marks.push(...pointers(state, placed));
  return Decoration.set(marks, true);
}

const NOWHERE: readonly number[] = [];

/**
 * The changes waiting, their drawing, and where each starts in the day
 * (`held`): a section that holds one shows itself until it is resolved
 * (`heldOpen` in sections.ts).
 */
const pendingField = StateField.define<{ pending: PendingConflict[]; decorations: DecorationSet; held: readonly number[] }>({
  create: () => ({ pending: [], decorations: Decoration.none, held: NOWHERE }),
  update(value, tr) {
    let pending = value.pending;
    for (const e of tr.effects) if (e.is(setConflicts)) pending = e.value;
    if (pending === value.pending && !tr.docChanged) return value;
    const placed = place(tr.state.doc, pending);
    const starts = placed.flatMap((p) => (p.from === null ? [] : [p.from]));
    // The same list while nothing moved, so the sections aren't drawn again at each key.
    const held = starts.length === value.held.length && starts.every((pos, i) => pos === value.held[i]) ? value.held : starts.length ? starts : NOWHERE;
    return { pending, decorations: decorate(tr.state, placed), held };
  },
  provide: (field) => [EditorView.decorations.from(field, (value) => value.decorations), heldOpen.from(field, (value) => value.held)],
});

/** The conflicts shown in the editor; `onResolved` as in `conflictResolved`. */
export function conflicts(onResolved: OnResolved) {
  return [pendingField, conflictResolved.of(onResolved)];
}

/** Changes off screen, by side: each with where it starts, nearest first. */
type OffScreen = { up: { pending: PendingConflict; from: number }[]; down: { pending: PendingConflict; from: number }[] };

/**
 * The changes to review above and below what the editor shows: a change
 * is above when its last line is, below when its first line is. One whose
 * lines are gone is drawn at the top.
 */
export function offScreen(view: Pick<EditorView, "state" | "lineBlockAt">, top: number, bottom: number): OffScreen {
  const out: OffScreen = { up: [], down: [] };
  for (const p of place(view.state.doc, shownConflicts(view.state))) {
    const from = p.from ?? 0;
    const to = p.to ?? 0;
    if (view.lineBlockAt(Math.max(from, to - 1)).bottom <= top) out.up.push({ pending: p.pending, from });
    else if (view.lineBlockAt(from).top >= bottom) out.down.push({ pending: p.pending, from });
  }
  out.up.sort((a, b) => b.from - a.from);
  out.down.sort((a, b) => a.from - b.from);
  return out;
}

/**
 * A pill at the document's top or bottom edge while changes to review are
 * off screen that way, "↑ 2 changes to review"; a click scrolls to the
 * nearest and flashes it (the developer, 2026-11-09: the chat folded away
 * for a draft, the document showed a part with none of its changes, and
 * nothing said where they were). For a note's document, whose changes
 * come from its chat, with no thread to point from (`pointers`).
 */
export const offScreenChanges = ViewPlugin.fromClass(
  class {
    readonly up: HTMLButtonElement;
    readonly down: HTMLButtonElement;
    found: OffScreen = { up: [], down: [] };
    readonly stop: () => void;

    constructor(readonly view: EditorView) {
      this.up = this.pill("up");
      this.down = this.pill("down");
      this.stop = onScrolled(view, this.measure);
      this.measure();
    }

    pill(side: "up" | "down") {
      const b = this.view.dom.appendChild(document.createElement("button"));
      b.className = `cm-offscreen-changes cm-offscreen-${side}`;
      b.style.display = "none";
      b.addEventListener("mousedown", (e) => e.preventDefault());
      b.addEventListener("click", () => {
        const next = this.found[side][0];
        if (next) showConflict(this.view, next.pending, next.from);
      });
      return b;
    }

    // Layout is read in CodeMirror's measure phase, and the pills drawn after it.
    readonly measure = () =>
      this.view.requestMeasure({
        key: this,
        read: (view) => {
          const rect = scrollerOf(view).getBoundingClientRect();
          return offScreen(view, rect.top - view.documentTop, rect.bottom - view.documentTop);
        },
        write: (found) => {
          this.found = found;
          for (const side of ["up", "down"] as const) {
            const n = found[side].length;
            const b = this[side];
            b.style.display = n ? "" : "none";
            b.textContent = `${side === "up" ? "↑" : "↓"} ${n === 1 ? t("1 change to review") : t("{n} changes to review", { n })}`;
            b.title = n === 1 ? t("Show it") : t("Show the nearest");
          }
        },
      });

    update(update: ViewUpdate) {
      if (update.docChanged || update.geometryChanged || update.viewportChanged || update.heightChanged || shownConflicts(update.state) !== shownConflicts(update.startState)) this.measure();
    }

    destroy() {
      this.stop();
      this.up.remove();
      this.down.remove();
    }
  },
);

/** The conflicts the editor shows now. */
export function shownConflicts(state: EditorState): readonly PendingConflict[] {
  return state.field(pendingField, false)?.pending ?? [];
}
