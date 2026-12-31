// The left pane's Notes tab (topics epic, TOP-9 and TOP-1): the active
// notes, each with its colour's dot and its count of logs waiting in New,
// "New note" above them, and the archived ones folded at the end.
//
// A new note starts with its name (topics-by-content, TC-4): no
// description or format to think up front; it takes its shape and summary
// from what comes in. Started from a log, the agent names it (on the pod,
// `note_check`), the name mine to change before it is made.

import { viewImage } from "./viewer";
import { NoteDot } from "./NoteShare";
import { useEffect, useRef, useState } from "react";
import { ArrowLeft, ArrowUpDown, ChevronDown, ChevronRight, Folder, FolderPlus, Folders, GripVertical, Ellipsis, House, LoaderCircle, Plus, Search, SquarePen, Trash2, X } from "lucide-react";
import { api, isApiError, type ThreadPost, type Logged, type MergeHow, type Note, type NoteIndex, type NotesPane, type Proposal, type RecentNote } from "./api";
import { journalSrc } from "./images";
import { isPhone } from "./device";
import { awayWords, isOffline, useOnline } from "./online";
import { Modal } from "./dialog";
import { LAYER } from "./layers";
import { locale, t, tr } from "./i18n";

type Props = {
  notes: Note[];
  /** The indexes and Unsorted (note indexes); none while they are read, or in a view that has no pane. */
  pane?: NotesPane;
  /** The indexes drilled into, the one shown last; empty at the top index. Kept by the app, so it outlives the tab. */
  trail?: string[];
  onTrail?: (trail: string[]) => void;
  /** The note open in the main view, if one is. */
  active: string | null;
  onOpen: (name: string) => void;
  /** A note was made, from `from` if it was started from a log: the list is read again and it opens. */
  onCreated: (name: string, from: NoteStart | null) => void;
  onError: (e: unknown) => void;
  /** "Start a note from this" on a log (TOP-1): the box opens with its words; a new `n` each time. */
  start?: NoteStart | null;
  /** The box closed, made or cancelled: `start` is spent, so the tab opened again doesn't bring it back. */
  onStartDone?: () => void;
  /** Moves a row of index `index` to place `to` (from 0) among its rows shown: where it was dropped; the list is read again after. */
  onMove?: (index: string, name: string, to: number) => void;
  /** An index was made or filed in: the notes and the pane are read again. */
  onChanged?: () => void;
  /** Opens the graph of notes (TI-7); no button without it. */
  onGraph?: () => void;
  /** Deletes an archived note, after asking (the app's): a bin on its row in the archived list. */
  onDelete?: (name: string, title: string) => void;
  /** The notes by what last changed what they know (epic proposals), over the top index; none in a view without it. */
  recent?: RecentNote[];
  /** Recent folded to its heading, and its heading pressed: the app keeps the fold. */
  recentFolded?: boolean;
  onFoldRecent?: () => void;
};

/** A row dragged by its handle: which, from where, where it would drop, how far it has moved, and a row's height. */
type Drag = { name: string; from: number; over: number; dy: number; height: number };

/** A note started from a log: its first words, its day link, and a count that opens the box again. */
export type NoteStart = { label: string; target: string; n: number };

/** The top index's name (`indexes::TOP` in core): `notes/index.md`. */
export const TOP_INDEX = "index";

const NO_PANE: NotesPane = { indexes: [], unsorted: [] };

/** A row of the pane: a note, or an index to drill into. */
type PaneRow = { name: string; title: string; note?: Note; index?: NoteIndex };

/** Whether `title` holds every word of `query`, in any case and order. */
export function titleMatches(title: string, query: string): boolean {
  const lower = title.toLowerCase();
  return query.toLowerCase().split(/\s+/).filter(Boolean).every((word) => lower.includes(word));
}

/** The titles of the indexes `name` is filed in, the top one left out: where a found row is. */
function filedIn(pane: NotesPane, name: string): string[] {
  return pane.indexes.filter((i) => i.name !== TOP_INDEX && i.rows.includes(name)).map((i) => i.title);
}

/**
 * The indexes to drill through to show `name` in the pane, itself last: the
 * shortest way down from the top index. One the top doesn't lead to is under
 * Unsorted, a single step.
 */
export function trailTo(pane: NotesPane, name: string): string[] {
  const rows = new Map(pane.indexes.map((i) => [i.name, i.rows]));
  const ways: string[][] = [[]];
  const seen = new Set([TOP_INDEX]);
  for (let at = 0; at < ways.length; at++) {
    const way = ways[at];
    for (const row of rows.get(way[way.length - 1] ?? TOP_INDEX) ?? []) {
      if (seen.has(row) || !rows.has(row)) continue;
      if (row === name) return [...way, row];
      seen.add(row);
      ways.push([...way, row]);
    }
  }
  return [name];
}

/** Another index a row is filed in: its name, and the titles of the way down to it from the top. */
export type OtherWay = { index: string; way: string[] };

/**
 * Where else `name` is filed: every index holding it but `current`, the one
 * the pane shows, each with the shortest way down to it ("Tech › LLMs"; the
 * top index is "Top"). Since a file may be in several indexes, a row alone
 * doesn't say so; this is what its small icon opens.
 */
export function otherWays(pane: NotesPane, name: string, current: string): OtherWay[] {
  const title = (index: string) => pane.indexes.find((i) => i.name === index)?.title ?? index;
  return pane.indexes
    .filter((i) => i.name !== current && i.name !== name && i.rows.includes(name))
    .map((i) => ({ index: i.name, way: i.name === TOP_INDEX ? [t("Top")] : trailTo(pane, i.name).map(title) }));
}

/** The indexes drilled into that are still there, the one shown last; empty at the top index. */
function pathOf(pane: NotesPane, trail: string[]): string[] {
  const depth = trail.findIndex((name) => name === TOP_INDEX || !pane.indexes.some((i) => i.name === name));
  return depth < 0 ? trail : trail.slice(0, depth);
}

/**
 * The first note the pane lists, in the index it shows (`trail`):
 * what a click on the Notes tab opens. Its rows first, then Unsorted at the
 * top index; indexes are passed over, and nothing when it lists none. Until
 * note indexes this was the first note of the journal's own order, which
 * the pane no longer follows (the developer, 2026-11-14).
 *
 * At the top index with Recent unfolded (`recent`, its notes in order; empty
 * when folded), Recent's first: it is the list on top, and the index's first
 * note opened under it read as a jump elsewhere (the developer, 2026-12-03).
 */
export function firstNoteShown(notes: Note[], pane: NotesPane, trail: string[], recent: string[] = []): string | null {
  const path = pathOf(pane, trail);
  const current = path[path.length - 1] ?? TOP_INDEX;
  const atTop = current === TOP_INDEX;
  const names = [...(atTop ? recent : []), ...(pane.indexes.find((i) => i.name === current)?.rows ?? []), ...(atTop ? pane.unsorted : [])];
  return names.find((name) => notes.some((t) => t.name === name && t.status === "active")) ?? null;
}

export function NoteList({ notes, pane = NO_PANE, trail = [], onTrail, active, onOpen, onCreated, onError, start = null, onStartDone, onMove, onChanged, onGraph, onDelete, recent = [], recentFolded = false, onFoldRecent }: Props) {
  // The box for a new note, or (`index`) a new index.
  const [adding, setAdding] = useState<"note" | "index" | null>(null);
  const [from, setFrom] = useState<NoteStart | null>(null);
  useEffect(() => {
    if (!start) return;
    setFrom(start);
    setAdding("note");
  }, [start]);
  const [archivedShown, setArchivedShown] = useState(false);
  // A phone has no hover: "Reorder" shows the handles until Done.
  const [ordering, setOrdering] = useState(false);
  // The filter (TI-6): the titles holding these words, whatever index they are in.
  const [query, setQuery] = useState("");
  const scroller = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<Drag | null>(null);
  // The order just dropped, shown until the list is read again.
  const [dropped, setDropped] = useState<string[] | null>(null);
  useEffect(() => setDropped(null), [notes, pane]);
  // The row whose other indexes are spelled out under it ("Also in"), if one is.
  const [also, setAlso] = useState<string | null>(null);

  const indexOf = (name: string) => pane.indexes.find((i) => i.name === name);
  const noteOf = (name: string) => notes.find((t) => t.name === name);
  /** `name` as a row: a note not archived, or an index; nothing for a file that isn't there. */
  const row = (name: string): PaneRow | null => {
    const index = indexOf(name);
    if (index) return { name, title: index.title, index };
    const note = noteOf(name);
    return note && note.status === "active" ? { name, title: note.title, note } : null;
  };
  const rowsOf = (names: string[]) => names.map(row).filter((r): r is PaneRow => !!r);

  // The index shown: the last drilled into that is still there, else the top one.
  const path = pathOf(pane, trail);
  const current = path[path.length - 1] ?? TOP_INDEX;
  const shown = indexOf(current);
  const atTop = current === TOP_INDEX;
  const filed = rowsOf(shown?.rows ?? []);
  const live = dropped && dropped.length === filed.length ? rowsOf(dropped) : filed;
  const unsorted = atTop ? rowsOf(pane.unsorted) : [];
  const archived = notes.filter((t) => t.status === "archived");
  const canOrder = onMove !== undefined && live.length > 1;
  useEffect(() => setAlso(null), [current]);

  const words = query.trim();
  const found: (PaneRow & { where: string[] })[] = !words
    ? []
    : [
        ...pane.indexes.filter((i) => i.name !== TOP_INDEX && titleMatches(i.title, words)).map((index) => ({ name: index.name, title: index.title, index })),
        ...notes.filter((t) => t.status === "active" && titleMatches(t.title, words)).map((note) => ({ name: note.name, title: note.title, note })),
        // The archived last, muted as in their fold.
        ...notes.filter((t) => t.status === "archived" && titleMatches(t.title, words)).map((note) => ({ name: note.name, title: note.title, note })),
      ].map((r) => ({ ...r, where: filedIn(pane, r.name) }));

  /** Opens a row: a note's page, or an index's rows in the pane's place. */
  function pick(r: PaneRow, fromFilter = false) {
    if (!r.index) return onOpen(r.name);
    onTrail?.(fromFilter || path.includes(r.name) ? [r.name] : [...path, r.name]);
    setOrdering(false);
    if (fromFilter) closeFilter();
  }

  function closeFilter() {
    setQuery("");
  }

  /** Drops row `name` from place `from` at place `to`: shown at once, then saved. */
  function drop(name: string, from: number, to: number) {
    if (to === from || !onMove) return;
    const names = live.map((r) => r.name);
    names.splice(from, 1);
    names.splice(to, 0, name);
    setDropped(names);
    onMove(current, name, to);
  }

  /**
   * Drags a row by its handle (the developer, 2026-11-10: a handle, as a
   * watchlist's, in place of up and down arrows). Pointer events, not the
   * browser's drag and drop, which Android's touch doesn't give: the row
   * follows the pointer, the rows it passes make room, and the list scrolls
   * when the pointer nears its top or bottom.
   */
  function startDrag(e: React.PointerEvent<HTMLButtonElement>, from: number, name: string) {
    if (e.pointerType === "mouse" && e.button !== 0) return;
    e.preventDefault();
    const handle = e.currentTarget;
    const box = scroller.current;
    const row = handle.closest<HTMLElement>("[data-note-row]");
    // A row's height is its button's: an "Also in" line open under it isn't part of the step, and closes.
    const height = (row?.querySelector<HTMLElement>("[data-row]") ?? row)?.offsetHeight ?? 0;
    if (!box || !row || height === 0) return;
    handle.setPointerCapture(e.pointerId);
    setAlso(null);
    const [y0, s0] = [e.clientY, box.scrollTop];
    let y = y0;
    let over = from;
    const update = () => {
      const dy = y - y0 + box.scrollTop - s0;
      over = Math.max(0, Math.min(live.length - 1, from + Math.round(dy / height)));
      setDrag({ name, from, over, dy, height });
    };
    let frame = requestAnimationFrame(function edge() {
      const r = box.getBoundingClientRect();
      const step = y < r.top + 40 ? -8 : y > r.bottom - 40 ? 8 : 0;
      if (step) {
        box.scrollTop += step;
        update();
      }
      frame = requestAnimationFrame(edge);
    });
    const move = (ev: PointerEvent) => {
      y = ev.clientY;
      update();
    };
    const end = (ev: PointerEvent) => {
      cancelAnimationFrame(frame);
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", end);
      handle.removeEventListener("pointercancel", end);
      setDrag(null);
      if (ev.type === "pointerup") drop(name, from, over);
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", end);
    handle.addEventListener("pointercancel", end);
    update();
  }

  /** How far row `i` moves while another is dragged: aside, to make room where it would drop. */
  const shift = (i: number): number => {
    if (!drag) return 0;
    if (i === drag.from) return drag.dy;
    if (drag.from < drag.over && i > drag.from && i <= drag.over) return -drag.height;
    if (drag.from > drag.over && i >= drag.over && i < drag.from) return drag.height;
    return 0;
  };

  /** Files everything in Unsorted at the top index's end: a journal whose notes were never put in order, or a top index deleted. */
  async function fileAll() {
    try {
      for (const r of unsorted) await api.fileInIndex(TOP_INDEX, r.name, true);
      onChanged?.();
    } catch (e) {
      onError(e);
    }
  }

  const draw = (r: PaneRow, where?: string[], more?: Also) =>
    r.index ? (
      <IndexRow index={r.index} where={where} also={more} onOpen={() => pick(r, where !== undefined)} onOpenNote={() => onOpen(r.name)} />
    ) : (
      <NoteRow note={r.note!} active={active === r.name} where={where} also={more} onOpen={onOpen} />
    );

  // One size for the pane's small buttons, so they stand in a column at the right: New index, an index as a note, a row's handle.
  const tool = `grid shrink-0 place-items-center rounded-full text-muted hover:bg-accent/12 hover:text-fg ${isPhone ? "size-10" : "size-7"}`;
  // A button inside a row is as tall as the row (`--row`, index.css) and a finger wide.
  const rowTool = `grid shrink-0 place-items-center rounded-full text-muted hover:bg-accent/12 hover:text-fg h-(--row) ${isPhone ? "w-10" : "w-7"}`;
  const icon = isPhone ? 18 : 14;

  return (
    <div ref={scroller} className="relative min-h-0 flex-1 overflow-y-auto p-1.5">
      {adding && (
        <NewNote
          key={`${adding}-${from?.n ?? 0}`}
          initial={from?.label ?? ""}
          within={adding === "index" ? current : undefined}
          onDone={(name) => {
            const index = adding === "index";
            setAdding(null);
            setFrom(null);
            onStartDone?.();
            if (!name) return;
            if (index) return onChanged?.();
            // Made here, it goes in the index shown; started from a log, in none (Unsorted): the pane may be anywhere.
            void (from ? Promise.resolve(false) : api.fileInIndex(current, name, true)).catch(onError).then(() => onCreated(name, from));
          }}
        />
      )}
      {/* One line for the whole pane, the same at every level: the filter, then what it makes (the developer, 2026-11-14: the filter,
          "New note" and the back row were three lines alike, each an icon and words). Where I am is the line under it.
          A note alone is made here, by a button that says so, in the accent (the developer, 2026-11-29: a bare + beside the
          search didn't say what it made; 2026-12-25: nor did a page with a plus, muted as the rest); a new index is on the list's last line. */}
      <div className="flex items-center">
        <label className={`flex min-w-0 flex-1 items-center gap-2 rounded-full px-2 text-muted focus-within:text-fg ${isPhone ? "h-10" : "h-7"}`}>
          <Search size={14} className="shrink-0" />
          <input
            value={query}
            placeholder={t("Find a note")}
            aria-label={t("Find a note by its title")}
            className="min-w-0 flex-1 bg-transparent text-fg outline-none placeholder:text-muted/70"
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.preventDefault();
                closeFilter();
              } else if (e.key === "Enter" && found.length > 0) {
                e.preventDefault();
                pick(found[0], true);
              }
            }}
          />
          {words && (
            <button title={t("Clear")} aria-label={t("Clear the filter")} className="shrink-0 rounded-full p-0.5 hover:text-fg" onClick={closeFilter}>
              <X size={14} />
            </button>
          )}
        </label>
        <button title={atTop ? t("New note") : t("New note in {index}", { index: shown?.title ?? t("this index") })} aria-label={t("Make a note")} className={`flex shrink-0 items-center gap-1 rounded-full bg-accent/12 font-medium text-accent hover:bg-accent/20 ${isPhone ? "h-9 px-3 text-sm" : "h-6 px-2 text-xs"}`} onClick={() => setAdding("note")}>
          <Plus size={isPhone ? 16 : 13} className="shrink-0" />
          {t("Note")}
        </button>
        {/* On a phone, at the top, where it is seen without scrolling (the developer, 2026-11-10: at the list's end,
            Reorder and Done were hard to find); Done in the accent, the way out plain. */}
        {isPhone && canOrder && !words && (
          <button
            title={t("Reorder")}
            aria-label={ordering ? t("Done reordering") : t("Reorder")}
            className={ordering ? "flex h-10 shrink-0 items-center rounded-full px-3 text-sm font-semibold text-accent" : tool}
            aria-pressed={ordering}
            onClick={() => setOrdering(!ordering)}
          >
            {ordering ? t("Done") : <ArrowUpDown size={icon} />}
          </button>
        )}
      </div>
      {words ? (
        <div data-found>
          {found.map((r) => (
            <div key={r.name}>{draw(r, r.where)}</div>
          ))}
          {found.length === 0 && <p className="px-2 pt-2 text-sm text-muted">{t("No note by that name.")}</p>}
        </div>
      ) : (
        <>
          {/* Inside an index: the way back, the way I came. */}
          {!atTop && shown && (
            <div className="flex items-center" data-index-shown={current}>
              <button
                className={`flex min-w-0 flex-1 items-center gap-2 rounded-full px-2 text-left font-semibold hover:bg-accent/12 row-h`}
                title={t("Back")}
                aria-label={t("Back from {index}", { index: shown.title })}
                onClick={() => onTrail?.(path.slice(0, -1))}
              >
                <ArrowLeft size={14} className="shrink-0 text-muted" />
                {/* In the accent: where I am, told apart from the notes' titles under it (the developer, 2026-11-14). */}
                <span className="truncate text-accent">{shown.title}</span>
              </button>
              {/* Straight to the top index from any depth (the developer, 2026-11-16): Back goes one step, the way I came. */}
              <button title={t("Top: the first list")} aria-label={t("Go to the top index")} className={rowTool} onClick={() => onTrail?.([])}>
                <House size={icon} />
              </button>
            </div>
          )}
          {atTop && <Recent recent={recent} active={active} onOpen={onOpen} folded={recentFolded} onFold={onFoldRecent} />}
          {live.map((r, i) => {
            const dragged = drag?.name === r.name;
            // Where else it is filed: an icon by its title when it is anywhere else, the ways there on a click.
            const ways = otherWays(pane, r.name, current);
            const open = also === r.name && ways.length > 0;
            return (
              <div
                key={r.name}
                data-note-row
                className={`group relative ${dragged ? "z-10 rounded-full bg-panel shadow-lg shadow-black/40" : drag ? "transition-transform duration-150" : ""}`}
                style={drag ? { transform: `translateY(${shift(i)}px)` } : undefined}
              >
                <div className="flex items-center">
                  <div className="min-w-0 flex-1">{draw(r, undefined, ways.length > 0 ? { count: ways.length, open, onToggle: () => setAlso(open ? null : r.name) } : undefined)}</div>
                  {/* The handle: on the desktop on hover, on a phone while "Reorder" is on. The arrow keys move it a place. */}
                  {canOrder && (!isPhone || ordering) && (
                    <button
                      title={t("Drag to move")}
                      aria-label={t("Move {title}: drag, or the up and down arrow keys", { title: r.title })}
                      className={`${rowTool} cursor-grab touch-none active:cursor-grabbing ${isPhone || dragged ? "" : "invisible group-focus-within:visible group-hover:visible"}`}
                      onPointerDown={(e) => startDrag(e, i, r.name)}
                      onKeyDown={(e) => {
                        const to = e.key === "ArrowUp" ? i - 1 : e.key === "ArrowDown" ? i + 1 : null;
                        if (to === null || to < 0 || to >= live.length) return;
                        e.preventDefault();
                        drop(r.name, i, to);
                      }}
                    >
                      <GripVertical size={isPhone ? 20 : 14} />
                    </button>
                  )}
                </div>
                {/* Under the row, from the titles' column: each other index by the way down to it, a click showing it in the pane. */}
                {open && (
                  <div data-also className="pr-2 pb-1 pl-[30px] text-xs text-muted">
                    {tr("Also in {ways}", {
                      ways: ways.map((w, k) => (
                        <span key={w.index}>
                          {k > 0 && ", "}
                          <button
                            className={`rounded text-left hover:text-fg hover:underline ${isPhone ? "py-1.5" : ""}`}
                            title={t("Show this index")}
                            onClick={() => onTrail?.(w.index === TOP_INDEX ? [] : trailTo(pane, w.index))}
                          >
                            {w.way.join(" › ")}
                          </button>
                        </span>
                      )),
                    })}
                  </div>
                )}
              </div>
            );
          })}
          {!atTop && live.length === 0 && <p className="px-2 pt-2 text-sm text-muted">{t("Nothing in it yet. New note here files one; a note's header files it from its page.")}</p>}
          {notes.length === 0 && pane.indexes.every((i) => i.name === TOP_INDEX) && !adding && (
            <p className="px-2 pt-3 text-sm text-muted">{t("A note is a document on one subject: write in it, add logs to it from your days, or ask in its chat. Start one for something on your mind.")}</p>
          )}
          {/* What the top index doesn't lead to: nothing is out of reach. */}
          {unsorted.length > 0 && (
            <div data-unsorted>
              <div className="mt-3 flex items-center px-2 pb-1 text-xs font-semibold tracking-wide text-muted uppercase">
                <span title={t("In no index")}>{t("Unsorted · {n}", { n: unsorted.length })}</span>
                <button className="ml-auto font-normal tracking-normal normal-case hover:text-fg hover:underline" title={t("Put them all at this list's end")} onClick={() => void fileAll()}>
                  {t("Add all")}
                </button>
              </div>
              {unsorted.map((r) => (
                <div key={r.name}>{draw(r)}</div>
              ))}
            </div>
          )}
          {atTop && archived.length > 0 && (
            <>
              <button
                className="mt-3 flex w-full items-center gap-1 px-2 pb-1 text-left text-xs font-semibold tracking-wide text-muted uppercase hover:text-fg"
                aria-expanded={archivedShown}
                onClick={() => setArchivedShown(!archivedShown)}
              >
                {archivedShown ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
                {t("Archived · {n}", { n: archived.length })}
              </button>
              {archivedShown &&
                archived.map((old) => (
                  // A bin at the row's end deletes it from here (the developer, 2026-12-01: deleting took opening the
                  // note for its menu). Shown with the pointer on the row; on a phone, which has none, always.
                  <div key={old.name} className="group relative">
                    <NoteRow note={old} active={active === old.name} onOpen={onOpen} />
                    {onDelete && (
                      <button
                        aria-label={t("Delete {title}", { title: old.title })}
                        title={t("Delete…")}
                        className={`absolute top-0 right-1 grid w-7 place-items-center rounded-full text-muted hover:text-danger focus-visible:opacity-100 h-(--row) ${isPhone ? "" : "opacity-0 group-hover:opacity-100"}`}
                        onClick={() => onDelete(old.name, old.title)}
                      >
                        <Trash2 size={14} />
                      </button>
                    )}
                  </div>
                ))}
            </>
          )}
          {/* The index shown as a note, for a heading or a line of mine in it: rare, so small and last, in one place at
              every level (the developer, 2026-11-14: on the back row inside an index, at the list's end at the top). */}
          <div className="mt-2 flex items-center">
            {/* The whole of the notes as one graph (TI-7): on the pen's line and as quiet (less faint since 2026-12-25: at a third they were hard to find). At the top index only, since it
                is the whole journal's and not the index's shown (the developer, 2026-11-15; first at every level). */}
            {onGraph && atTop && (
              <button
                title={t("Show every note as a graph")}
                aria-label={t("Show the graph of notes")}
                className={`grid shrink-0 place-items-center rounded-full text-muted opacity-70 hover:bg-accent/12 hover:text-fg hover:opacity-100 focus-visible:opacity-100 h-(--row) ${isPhone ? "w-10" : "w-7"}`}
                onClick={onGraph}
              >
                <GraphIcon size={isPhone ? 18 : 15} />
              </button>
            )}
            {/* A new index, with the index's other controls and as quiet: made far less often than a note (the developer,
                2026-11-29; first beside New note at the top). Its icon is an index row's folder with a plus. */}
            <button
              title={atTop ? t("New index: a list of notes and other indexes") : t("New index in {index}", { index: shown?.title ?? t("this index") })}
              aria-label={t("New index")}
              className={`ml-auto ${rowTool} opacity-70 hover:opacity-100 focus-visible:opacity-100`}
              onClick={() => setAdding("index")}
            >
              <FolderPlus size={icon} />
            </button>
            {shown && <AsNote index={shown} onOpen={() => onOpen(current)} />}
          </div>
        </>
      )}
    </div>
  );
}

/**
 * The graph button's icon: a middle dot with four smaller ones on spokes, the
 * graph it opens in small. Drawn here in the icon set's style (a 24 by 24
 * box, lines of 2, round ends): none of the set's own looked like it (the
 * developer's pick from nine, 2026-11-15).
 */
function GraphIcon({ size }: { size: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={2} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      {/* Turned a little clockwise: upright, its four spokes read as an X (the developer's screenshot, 2026-11-15). */}
      <g transform="rotate(20 12 12)">
        <circle cx="12" cy="12" r="3" />
        <circle cx="5" cy="5.5" r="1.6" />
        <circle cx="19.5" cy="7" r="1.6" />
        <circle cx="17.5" cy="19" r="1.6" />
        <circle cx="4.5" cy="17" r="1.6" />
        <path d="M9.8 9.9 6.2 6.6M14.8 10.8l3.3-2.9M14 14.3l2.6 3.4M9.3 13.6 6 16.2" />
      </g>
    </svg>
  );
}

/** A row's mark for being in other indexes too: how many, whether they are spelled out under it, and the click that does so. */
type Also = { count: number; open: boolean; onToggle: () => void };

/**
 * The small icon by a row's title when its file is in other indexes too (the
 * developer, 2026-11-16: with several parents, a row alone doesn't say what
 * else holds it). It sits inside the row's own button, so it is a span that
 * acts as a button (a button can't hold a button) and keeps its click from
 * opening the row.
 */
function AlsoIn({ title, also }: { title: string; also: Also }) {
  const toggle = (e: React.SyntheticEvent) => {
    e.preventDefault();
    e.stopPropagation();
    also.onToggle();
  };
  return (
    <span
      role="button"
      tabIndex={0}
      data-also-in
      title={also.count === 1 ? t("Also in 1 other index") : t("Also in {n} other indexes", { n: also.count })}
      aria-label={also.count === 1 ? t("{title} is in 1 other index: show where", { title }) : t("{title} is in {n} other indexes: show where", { title, n: also.count })}
      aria-expanded={also.open}
      className={`grid shrink-0 place-items-center self-stretch rounded-full hover:text-fg ${isPhone ? "px-2" : "px-0.5"} ${also.open ? "text-accent" : "text-muted opacity-35 hover:opacity-100 focus-visible:opacity-100"}`}
      onClick={toggle}
      onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && toggle(e)}
    >
      {/* Indexes, as an index's row has its folder: a chain read as a link to copy or follow. */}
      <Folders size={12} />
    </span>
  );
}

/** The way to an index as a note in the editor; in the warning colour when a sync left changes to review there. */
function AsNote({ index, onOpen }: { index: NoteIndex; onOpen: () => void }) {
  return (
    <button
      title={index.review ? t("Changes from another device to review: open it as text") : index.name === TOP_INDEX ? t("Open as text, to edit its lines by hand") : t("Open as text, to edit its lines by hand or delete it")}
      aria-label={index.review ? t("{title} has changes to review: open it as text", { title: index.title }) : t("Open {title} as text", { title: index.title })}
      // Faint until pointed at (the developer, 2026-11-14: most of the time it isn't needed); plain to see when there is something to review.
      className={`grid shrink-0 place-items-center rounded-full hover:bg-accent/12 ${index.review ? "text-warning" : "text-muted opacity-70 hover:text-fg hover:opacity-100 focus-visible:opacity-100"} h-(--row) ${isPhone ? "w-10" : "w-7"}`}
      onClick={onOpen}
    >
      <SquarePen size={isPhone ? 18 : 14} />
    </button>
  );
}

/** An index's row: its title, a dot when a note below it has logs waiting, and a chevron; a click drills in. */
function IndexRow({ index, where, also, onOpen, onOpenNote }: { index: NoteIndex; where?: string[]; also?: Also; onOpen: () => void; onOpenNote: () => void }) {
  return (
    <div className="flex items-center">
      <button
        data-row
        data-index={index.name}
        className={`flex min-w-0 flex-1 items-center gap-2 rounded-full px-2 text-left outline-none hover:bg-accent/12 focus-visible:ring-1 focus-visible:ring-accent row-h`}
        onClick={onOpen}
      >
        <Folder size={14} className="shrink-0 text-muted" />
        <span className="truncate text-fg">{index.title}</span>
        {where && where.length > 0 && <span className="shrink truncate text-xs text-muted">{where.join(", ")}</span>}
        {also && <AlsoIn title={index.title} also={also} />}
        {/* Nothing for logs in New below (epic proposals): a log in a note's New is no debt. Until then a dot said some waited. */}
        <ChevronRight size={14} className="ml-auto shrink-0 text-muted" />
      </button>
      {/* Changes to review are said on the row; the note is otherwise reached from inside the index. */}
      {index.review && <AsNote index={index} onOpen={onOpenNote} />}
    </div>
  );
}

/** A section colour as CSS: its dot on the note's logs, and here. */
export function noteColor(color: string | null): string {
  return `var(--color-section-${color ?? "neutral"})`;
}

/** A note's row in the tab: its dot, title, and count of logs in New. */
function NoteRow({ note, active, where, also, onOpen }: { note: Note; active: boolean; where?: string[]; also?: Also; onOpen: (name: string) => void }) {
  return (
    <button
      data-row
      data-active={active || undefined}
      title={note.summary || undefined}
      // As the day list's rows: the open one on an accent pill, a lighter one on hover.
      className={`flex w-full items-center gap-2 rounded-full px-2 text-left outline-none focus-visible:ring-1 focus-visible:ring-accent row-h ${
        active ? "bg-accent/20" : "hover:bg-accent/12"
      } ${note.status === "archived" ? "opacity-60" : ""}`}
      onClick={() => onOpen(note.name)}
    >
      {/* In a slot as wide as the pane's icons, so every title starts in one column. */}
      <span className="grid w-3.5 shrink-0 place-items-center">
        {/* A globe in its colour when it is shared on the web (share-note.md). */}
        <NoteDot name={note.name} color={noteColor(note.color)} />
      </span>
      <span className="truncate text-fg">{note.title}</span>
      {/* Found by the filter: the indexes it is in. */}
      {where && where.length > 0 && <span className="shrink truncate text-xs text-muted">{where.join(", ")}</span>}
      {also && <AlsoIn title={note.title} also={also} />}
      {/* The logs proposed in its New, not merged: muted, a count and no call (epic proposals). Until then in the accent, in the
          warning colour once one had waited two days, and "full" at five. */}
      {note.new > 0 && (
        <span className="ml-auto shrink-0 text-xs text-muted tabular-nums" aria-label={note.new === 1 ? t("1 log proposed, not merged") : t("{n} logs proposed, not merged", { n: note.new })} title={note.new === 1 ? t("1 log proposed in New, not merged into the document") : t("{n} logs proposed in New, not merged into the document", { n: note.new })}>
          {note.new}
        </span>
      )}
    </button>
  );
}

/** How many notes Recent shows before "more"; one with logs in its New always shows. */
const RECENT_SHOWN = 6;

/**
 * How many logs are in a note's New, as its page lists them: those I kept
 * and those the agent proposed. The one number behind a row's "2 new",
 * which rows always show, and the Notes tab's count: each read its own
 * part of it at first, and the tab said 3 over a list with five such rows
 * (the developer, 2026-12-02).
 */
export function newIn(r: RecentNote): number {
  return r.new + r.proposals.length;
}

/** `YYYY-MM-DD…` as "today", "yesterday" or "Nov 30". */
function dayWords(at: string, today: string = todayDate()): string {
  const days = daysOld(at, today);
  if (days === 0) return t("today");
  if (days === 1) return t("yesterday");
  const [y, m, d] = at.slice(0, 10).split("-").map(Number);
  return new Date(y, m - 1, d).toLocaleDateString(locale(), { month: "short", day: "numeric" });
}

/** Why a note is in Recent, in a word or two. */
function recentWords(r: RecentNote): string {
  const day = dayWords(r.at);
  return r.why === "changed" ? t("edited {day}", { day }) : r.why === "comment" ? t("comment {day}", { day }) : r.why === "log" ? t("log put in New {day}", { day }) : day;
}

/**
 * Recent (epic proposals): the notes by what last changed what they know,
 * over the top index: a log proposed, the document changed, a comment,
 * a log put in its New. A row opens its note. One with logs in its New says how
 * many, in the accent, the number its page says ("New · 2"): those I put
 * there with →N and those the agent matched to it alike, each merged or
 * taken out on the note's own page. Only the agent's counted at first, so
 * a note whose page said "New · 2" said nothing here (the developer,
 * 2026-12-02).
 *
 * At first the count unfolded them in the row, with a keep and a drop:
 * kept there, a log still had to be found in its note and merged or taken
 * out (the developer, 2026-12-02: "what is this 2 step achieving?").
 *
 * Its heading folds it to that line and unfolds it, the fold kept by the
 * app across restarts (the developer, 2026-12-02), as "Archived" folds.
 */
export function Recent({ recent, active, onOpen, folded = false, onFold }: { recent: RecentNote[]; active: string | null; onOpen: (name: string) => void; folded?: boolean; onFold?: () => void }) {
  const [all, setAll] = useState(false);
  if (recent.length === 0) return null;
  const shown = all ? recent : recent.filter((r, i) => i < RECENT_SHOWN || newIn(r) > 0);
  return (
    // Room over its heading: it sat right under "Find a note" (the developer's screenshot, 2026-12-02).
    <div data-recent className="mt-3 mb-2 border-b border-line pb-1.5">
      <button
        className="flex w-full items-center gap-1 px-2 pb-1 text-left text-xs font-semibold tracking-wide text-muted uppercase hover:text-fg"
        aria-expanded={!folded}
        title={folded ? t("Show the recent notes") : t("Fold the recent notes")}
        onClick={onFold}
      >
        {folded ? <ChevronRight size={12} /> : <ChevronDown size={12} />}
        {t("Recent")}
      </button>
      {!folded && shown.map((r) => (
        <button
          key={r.name}
          data-row
          data-recent-row={r.name}
          data-active={active === r.name || undefined}
          // Why it is here is its tooltip, not words on the row: "edited today", "log put in New yesterday", "comment Nov 30"
          // down the list's right side were a column to read that told little (the developer, 2026-12-02: "too much
          // info that's not useful"). The order says what is recent.
          title={newIn(r) > 0 ? t("Logs wait in this note's New: merge each or take it out") : recentWords(r)}
          className={`flex w-full items-center gap-2 rounded-full px-2 text-left outline-none focus-visible:ring-1 focus-visible:ring-accent row-h ${active === r.name ? "bg-accent/20" : "hover:bg-accent/12"}`}
          onClick={() => onOpen(r.name)}
        >
          <span className="grid w-3.5 shrink-0 place-items-center">
            <NoteDot name={r.name} color={noteColor(r.color)} />
          </span>
          <span className="truncate text-fg">{r.title}</span>
          {/* The day alone, without what happened on it (the developer, 2026-12-02: with nothing there, "now I don't have an info about the dates"). */}
          {newIn(r) > 0 ? <span className="ml-auto shrink-0 text-xs font-semibold text-accent">{t("{n} new", { n: newIn(r) })}</span> : <span className="ml-auto shrink-0 text-xs text-muted">{dayWords(r.at)}</span>}
        </button>
      ))}
      {!folded && (all || shown.length < recent.length) && (
        <button className={`w-full rounded-full px-2 pl-[30px] text-left text-xs text-muted hover:text-fg ${isPhone ? "row-h" : "h-6"}`} aria-expanded={all} onClick={() => setAll(!all)}>
          {all ? t("less") : t("more")}
        </button>
      )}
    </div>
  );
}

/**
 * The box for a new note, over the window (`Modal`): made or cancelled,
 * never left half done behind another view. Its name, and nothing else
 * (TC-4: what a note will hold is hard to say when it starts). Started
 * from a log (`initial`, its words), the log is shown and the agent's name
 * for it filled in, mine to change. `onDone` gets the new note's name, or
 * `null` when cancelled.
 */
function NewNote({ initial = "", within, onDone }: { initial?: string; within?: string; onDone: (name: string | null) => void }) {
  // An index (note indexes), linked at the end of index `within`.
  const index = within !== undefined;
  const fromLog = initial !== "";
  const [name, setName] = useState("");
  // The agent naming a note started from a log; mine once I type (a ref:
  // its answer, arriving later, reads it as it is then).
  const [naming, setNaming] = useState(fromLog);
  const typed = useRef(false);
  const [busy, setBusy] = useState(false);
  // Why it wasn't made, under the name: the app's error line is at the window's foot, under this box's backdrop
  // (the developer, 2026-12-07: a name with ":" and "Create does nothing").
  const [problem, setProblem] = useState<string | null>(null);
  // Started from a log, a click outside asks: the log is what it was started for.
  const unsaved = name.trim() !== "" || fromLog;

  useEffect(() => {
    if (!fromLog) return;
    let live = true;
    api
      .noteCheck(initial)
      .then((read) => live && !typed.current && setName(read.title))
      // No agent to ask: I name it.
      .catch(() => undefined)
      .finally(() => live && setNaming(false));
    return () => {
      live = false;
    };
    // Asked once, for the log it opened with.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  async function submit() {
    const title = name.trim().replace(/\s+/g, " ");
    if (!title || busy) return;
    setBusy(true);
    try {
      onDone(await (index ? api.createIndex(title, within) : api.createNote(title)));
    } catch (e) {
      setProblem(isOffline(e) ? awayWords() : isApiError(e) ? e.message : String(e));
      setBusy(false);
    }
  }

  return (
    <Modal discard={index ? t("Discard this new index?") : t("Discard this new note?")} unsaved={unsaved} busy={busy} onCancel={() => onDone(null)}>
    <div role="dialog" aria-label={index ? t("New index") : t("New note")} className="w-full max-w-md rounded-lg border border-line bg-panel p-3">
      <h2 className="mb-1 text-sm font-semibold">{index ? t("New index") : t("New note")}</h2>
      {fromLog && <p className="mb-1.5 line-clamp-2 border-l-2 border-line pl-2 text-xs text-muted">{initial}</p>}
      <input
        autoFocus
        value={name}
        maxLength={60}
        disabled={busy}
        placeholder={naming ? t("Naming it…") : t("Its name")}
        aria-label={index ? t("The index's name") : t("The note's name")}
        className="w-full bg-transparent text-fg outline-none placeholder:text-muted/70"
        onChange={(e) => {
          setName(e.target.value);
          setProblem(null);
          typed.current = true;
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            void submit();
          } else if (e.key === "Escape") {
            e.preventDefault();
            onDone(null);
          }
        }}
      />
      {problem && (
        <p role="alert" className="mt-1.5 text-xs text-danger">
          {problem}
        </p>
      )}
      {/* No words on what a note or an index is (the developer, 2026-11-21: "a lot of wordings"). */}
      <div className="mt-2 flex items-center gap-3 text-sm">
        <button className="ml-auto text-muted hover:text-fg" onClick={() => onDone(null)}>
          {t("Cancel")}
        </button>
        <button
          className={`rounded px-2 py-0.5 font-semibold ${name.trim() && !busy ? "bg-accent text-bg hover:brightness-110" : "bg-hover text-muted"}`}
          disabled={!name.trim() || busy}
          onClick={() => void submit()}
        >
          {t("Create")}
        </button>
      </div>
    </div>
    </Modal>
  );
}

/**
 * A note's title on its page (WF-2): a click renames it in place, as the
 * description is changed; Enter saves, Escape leaves it. It is the note's
 * `title:`; its file keeps its name. Emptied, it shows the file's name again.
 */
export function NoteTitle({ name, title, onSaved, onError }: { name: string; title: string; onSaved: () => void; onError: (e: unknown) => void }) {
  const [editing, setEditing] = useState<string | null>(null);
  const shown = title || name;
  const save = async (text: string) => {
    setEditing(null);
    const next = text.trim().replace(/\s+/g, " ");
    if (next === shown || (!next && !title)) return;
    try {
      await api.setNoteField(name, "title", next === name ? "" : next);
      onSaved();
    } catch (e) {
      onError(e);
    }
  };
  const heading = "min-w-0 truncate text-3xl font-bold max-sm:text-xl";
  return editing !== null ? (
    <input
      autoFocus
      value={editing}
      maxLength={60}
      aria-label={t("The note's title")}
      className={`${heading} min-w-0 flex-1 rounded border border-accent bg-bg px-1 outline-none`}
      onChange={(e) => setEditing(e.target.value)}
      onBlur={() => void save(editing)}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          void save(editing);
        } else if (e.key === "Escape") {
          e.preventDefault();
          setEditing(null);
        }
      }}
    />
  ) : (
    <h1 className={heading}>
      <button className="max-w-full truncate text-left" title={t("Rename")} onClick={() => setEditing(shown)}>
        {shown}
      </button>
    </h1>
  );
}

/** A line of a note's menu (`NoteMore`). */
export type NoteMoreItem = {
  label: string;
  /** What it does, on hover. */
  title?: string;
  /** The menu stays open after it (Copy link, which says "Link copied" in its place). */
  keep?: boolean;
  run: () => void;
};

/**
 * A note's rare things in one menu by its title (the developer,
 * 2026-11-23: unfolded under the title they were a row of words): Copy
 * link, History, Archive, and its file's
 * path at the end, to read or select.
 */
export function NoteMore({ items, path }: { items: NoteMoreItem[]; path?: string }) {
  // Where the menu opens: under its button, kept inside the window (the button sits anywhere along the title's line).
  const [at, setAt] = useState<{ left: number; top: number } | null>(null);
  if (items.length === 0 && !path) return null;
  return (
    <>
      <button
        className="grid shrink-0 place-items-center rounded p-1 text-muted hover:text-fg"
        title={t("More: its link, its file, Archive")}
        aria-label={t("More")}
        aria-expanded={at !== null}
        data-note-more
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setAt(at ? null : { left: Math.max(8, Math.min(r.left, window.innerWidth - 248)), top: r.bottom + 4 });
        }}
      >
        <Ellipsis size={16} />
      </button>
      {at && (
        <>
          {/* A click anywhere else closes it. */}
          <button className={`fixed inset-0 ${LAYER.box} cursor-default`} aria-label={t("Close")} tabIndex={-1} onClick={() => setAt(null)} />
          <div role="menu" className={`fixed ${LAYER.top} w-60 rounded-lg border border-line bg-panel p-1 text-sm font-normal shadow-lg shadow-black/30`} style={at}>
            {items.map((item) => (
              <button
                key={item.label}
                role="menuitem"
                title={item.title}
                className={`flex w-full items-center rounded px-2 text-left hover:bg-accent/12 row-h`}
                onClick={() => {
                  if (!item.keep) setAt(null);
                  item.run();
                }}
              >
                {item.label}
              </button>
            ))}
            {path && <div className="mt-1 border-t border-line px-2 pt-1.5 pb-1 text-xs break-all text-muted select-text">{path}</div>}
          </div>
        </>
      )}
    </>
  );
}

/** The checklist of indexes has a field to search it when it lists more than this: what its box shows without scrolling. */
const FILED_SEARCH_OVER = 8;

/**
 * Where a note or an index is filed (topic indexes, TI-3): the
 * indexes it is in, said on its header, and a checklist of every index to
 * add it to or take it out of, the top one among them. In none, it shows
 * in the pane's Unsorted.
 */
export function NoteFiled({ name, pane, onChanged, onError }: { name: string; pane: NotesPane; onChanged: () => void; onError: (e: unknown) => void }) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  // A new index named at the list's end (the developer, 2026-11-14): `null` until its field is opened.
  const [naming, setNaming] = useState<string | null>(null);
  // The words typed over a long list, to find an index in it (the developer, 2026-12-17).
  const [query, setQuery] = useState("");
  // The top index first, there or not yet (its first row writes it), then the others by title.
  const top: NoteIndex = pane.indexes.find((i) => i.name === TOP_INDEX) ?? { name: TOP_INDEX, title: TOP_INDEX, rows: [], waiting: 0, unread: 0, review: false };
  // The indexes as the pane has them, each under the index that holds it (the developer, 2026-11-14: an index that is
  // in another stood beside it in a list by name): the top's indexes in its order, an index's own under it, indented;
  // each once, where it is first met, and those nothing leads to last. Indenting costs less width than a path in the name.
  const tree: { index: NoteIndex; depth: number }[] = [];
  if (name !== TOP_INDEX) {
    const seen = new Set<string>([TOP_INDEX]);
    const walk = (rows: string[], depth: number) => {
      for (const row of rows) {
        const index = pane.indexes.find((i) => i.name === row);
        if (!index || seen.has(row)) continue;
        seen.add(row);
        // Itself isn't offered; what it holds still is, a level up.
        if (row !== name) tree.push({ index, depth });
        walk(index.rows, row === name ? depth : depth + 1);
      }
    };
    tree.push({ index: top, depth: 0 });
    walk(top.rows, 0);
    walk(pane.indexes.map((i) => i.name).sort((a, b) => a.localeCompare(b)), 0);
  }
  const all = tree.map((t) => t.index);
  const titleOf = (i: NoteIndex) => (i.name === TOP_INDEX ? t("Top") : i.title);
  const holding = all.filter((i) => i.rows.includes(name));
  if (all.length === 0) return null;
  // Searched only when the list is longer than its box shows at once: over a few rows a field is noise.
  const searched = tree.length > FILED_SEARCH_OVER;
  const asked = searched ? query.trim() : "";
  // What matches is listed where it is in the tree, under the indexes that lead to it, which are muted (the developer,
  // 2026-12-17, on the matches listed flat: "Todayd epics" didn't say it is in Todayd, Project docs).
  const found = new Set<number>();
  const shown = new Set<number>();
  if (asked) {
    tree.forEach((t, at) => {
      if (!titleMatches(titleOf(t.index), asked)) return;
      found.add(at);
      shown.add(at);
      // The rows over it, each the nearest one a step less in.
      for (let up = at - 1, depth = t.depth; up >= 0 && depth > 0; up--) {
        if (tree[up].depth < depth) {
          shown.add(up);
          depth = tree[up].depth;
        }
      }
    });
  }
  const listed = tree.map((t, at) => ({ ...t, found: !asked || found.has(at), at })).filter((t) => !asked || shown.has(t.at));
  const close = () => (setOpen(false), setNaming(null), setQuery(""));
  /** Makes the index named, at the top of the pane, and files this in it. */
  const make = async () => {
    const title = (naming ?? "").trim().replace(/\s+/g, " ");
    if (!title || busy) return;
    setBusy(true);
    try {
      const made = await api.createIndex(title, TOP_INDEX);
      await api.fileInIndex(made, name, true);
      setNaming(null);
      onChanged();
    } catch (e) {
      onError(e);
    } finally {
      setBusy(false);
    }
  };
  const toggle = async (index: NoteIndex, filed: boolean) => {
    setBusy(true);
    try {
      await api.fileInIndex(index.name, name, filed);
      onChanged();
    } catch (e) {
      onError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <span className="relative min-w-0" data-filed>
      <button
        className="flex max-w-full items-center gap-1 text-sm text-muted hover:text-fg"
        title={t("The indexes it is filed in: add it to one, or take it out")}
        aria-expanded={open}
        onClick={() => (open ? close() : setOpen(true))}
      >
        {/* A dot between them: a title may hold a comma ("Open source, Linux"). */}
        <span className="truncate">{holding.length > 0 ? t("In {indexes}", { indexes: holding.map(titleOf).join(" · ") }) : t("Unsorted")}</span>
        <ChevronDown size={12} className="shrink-0" />
      </button>
      {open && (
        <>
          {/* A click anywhere else closes it. */}
          <button className={`fixed inset-0 ${LAYER.box} cursor-default`} aria-label={t("Close")} tabIndex={-1} onClick={close} />
          <div role="group" aria-label={t("Indexes")} className={`absolute top-full left-0 ${LAYER.top} mt-1 max-h-64 w-56 overflow-y-auto rounded-lg border border-line bg-panel p-1 shadow-lg shadow-black/30`}>
            {searched && (
              // Stays at the top while the list scrolls under it. Not focused on a phone, where it would raise the keyboard over the list.
              <div className="sticky top-0 z-10 -mx-1 -mt-1 mb-1 flex items-center gap-2 border-b border-line bg-panel px-3 py-1.5">
                <Search size={13} className="shrink-0 text-muted" />
                <input
                  autoFocus={!isPhone}
                  value={query}
                  placeholder={t("Find an index")}
                  aria-label={t("Find an index")}
                  className="min-w-0 flex-1 bg-transparent text-fg outline-none placeholder:text-muted/70"
                  onChange={(e) => setQuery(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") {
                      // Enter files it in the first one found, or takes it out.
                      e.preventDefault();
                      const first = asked ? listed.find((t) => t.found)?.index : undefined;
                      if (first && !busy) void toggle(first, !first.rows.includes(name));
                    } else if (e.key === "Escape") {
                      e.preventDefault();
                      close();
                    }
                  }}
                />
              </div>
            )}
            {asked && listed.length === 0 && <div className={`flex items-center px-2 text-muted row-h`}>{t("No index by that name")}</div>}
            {listed.map(({ index: i, depth, found }) => (
              <label
                key={i.name}
                data-depth={depth}
                className={`flex items-center gap-2 rounded pr-2 hover:bg-accent/12 row-h`}
                // A step in for each level, up to four: deeper ones stay readable in the list's width.
                style={{ paddingLeft: 8 + Math.min(depth, 4) * 16 }}
              >
                <input type="checkbox" className="accent-accent" checked={i.rows.includes(name)} disabled={busy} onChange={(e) => void toggle(i, e.target.checked)} />
                <span className={`truncate ${found ? "" : "text-muted"}`}>{titleOf(i)}</span>
              </label>
            ))}
            {/* An index that isn't there yet: made at the top of the pane, with this in it. */}
            {naming === null ? (
              <button className={`flex w-full items-center gap-2 rounded px-2 text-left text-muted hover:bg-accent/12 hover:text-fg row-h`} onClick={() => setNaming(listed.length === 0 ? asked : "")}>
                <Plus size={13} className="shrink-0" />
                {t("New index")}
              </button>
            ) : (
              <div className={`flex items-center gap-2 px-2 row-h`}>
                <Plus size={13} className="shrink-0 text-muted" />
                <input
                  autoFocus
                  value={naming}
                  maxLength={60}
                  disabled={busy}
                  placeholder={t("Its name, then Enter")}
                  aria-label={t("The new index's name")}
                  className="min-w-0 flex-1 bg-transparent text-fg outline-none placeholder:text-muted/70"
                  onChange={(e) => setNaming(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") {
                      e.preventDefault();
                      void make();
                    } else if (e.key === "Escape") {
                      e.preventDefault();
                      setNaming(null);
                    }
                  }}
                />
              </div>
            )}
          </div>
        </>
      )}
    </span>
  );
}

/**
 * After a merge (TOP-4) or a take-out: what changed, and Undo, said in full
 * (the developer, 2026-11-07: a bare "Undo" didn't say what it undoes; a
 * phone has no tooltip). Shown until the document changes or the page is left.
 */
export function NoteMerged({ merged, log, leftOut = 0, tookOut = false, unknown = false, onOpenLog, onUndo, onRedo, onDismiss }: {
  merged: number;
  /** A merge this device didn't press, of before the pod kept how many logs went in: said without a number. */
  unknown?: boolean;
  /** The one log merged: its words, and its day link (`2026-11-07.md#20:11`), opened from the line. */
  log?: { label: string; target: string };
  leftOut?: number;
  tookOut?: boolean;
  onOpenLog?: (target: string) => void;
  onUndo: () => void;
  /**
   * Undoes the merge and merges the same logs again as `note` says (the
   * developer, 2026-11-12: how a log should go in is often clear only once
   * the result is seen).
   */
  onRedo?: (note: string) => void;
  /** Puts the notice away, the merge kept (the developer, 2026-11-11: nothing made it go away). */
  onDismiss?: () => void;
}) {
  // "Say how": a field for how the merge should have gone.
  const [saying, setSaying] = useState(false);
  const [how, setHow] = useState("");
  const redo = () => {
    const note = how.trim();
    if (!note || !onRedo) return;
    setSaying(false);
    setHow("");
    onRedo(note);
  };
  // A merge that used some logs says only what it merged: the left-out card
  // under it says the rest (the developer, 2026-11-08: both at once read as
  // if Ignore would undo the whole merge).
  const left = leftOut > 0 && merged === 0 ? ` ${leftOut === 1 ? t("The log didn't fit this note.") : t("The {n} logs didn't fit this note.", { n: leftOut })}` : "";
  const out = left;
  const one = merged === 1 && log;
  return (
    <div className="mt-3 flex items-start gap-2 text-sm text-muted" role="status">
      <div className="flex min-w-0 flex-1 flex-wrap items-baseline gap-x-2">
      <span>
        {tookOut ? (
          t("Took the log out of the document.")
        ) : one ? (
          tr("Merged {log} into the document.", {
            /* A link, not a button: a button is a box of its own, so a long
               label wrapped as a centred block apart from the sentence. */
            log: (
              <a
                role="button"
                tabIndex={0}
                className="cursor-pointer text-fg underline decoration-line underline-offset-2 hover:decoration-fg"
                title={t("Open the log in its day")}
                onClick={() => onOpenLog?.(log.target)}
                onKeyDown={(e) => e.key === "Enter" && onOpenLog?.(log.target)}
              >
                {`\u201c${log.label}\u201d`}
              </a>
            ),
          })
        ) : merged > 0 ? (
          merged === 1 ? t("Merged 1 log into the document.") : t("Merged {n} logs into the document.", { n: merged })
        ) : unknown ? (
          t("Logs were merged into the document.")
        ) : (
          t("Nothing merged.")
        )}
        {out}
      </span>
      {(merged > 0 || tookOut || unknown) && (
        <button
          data-undo
          className="text-accent hover:underline"
          title={tookOut ? t("Puts back the document as it was before the take-out") : t("Puts back the document as it was before the merge")}
          onClick={onUndo}
        >
          {tookOut ? t("Undo the take-out") : t("Undo the merge")}
        </button>
      )}
      {merged > 0 && !tookOut && onRedo && !saying && (
        <button data-redo className="text-accent hover:underline" title={t("Undo this merge and merge the same again, as you say")} onClick={() => setSaying(true)}>
          {t("Not right? Say how")}
        </button>
      )}
      {saying && (
        <div className="mt-1 flex w-full items-start gap-2">
          <textarea
            autoFocus
            rows={2}
            value={how}
            aria-label={t("How should the merge have gone?")}
            placeholder={t("How should it have gone?\ne.g. shorter, one line; it replaces the note under Hotels")}
            className="min-w-0 flex-1 resize-none rounded border border-line bg-bg px-1.5 py-1 text-sm text-fg outline-none placeholder:text-muted/70 focus:border-accent"
            onChange={(e) => setHow(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey && !isPhone) {
                e.preventDefault();
                redo();
              } else if (e.key === "Escape") {
                e.preventDefault();
                setSaying(false);
              }
            }}
          />
          <button className="shrink-0 rounded bg-accent px-2 py-0.5 text-sm font-semibold text-bg hover:brightness-110 disabled:opacity-50" disabled={!how.trim()} title={t("Undo this merge and merge the same again, as you say")} onClick={redo}>
            {t("Merge again")}
          </button>
        </div>
      )}
      </div>
      {/* At the notice's top right, a full-size target: a small × after Undo
          wasn't seen as a button on the phone (the developer, 2026-11-12). */}
      {onDismiss && (
        <button title={t("Dismiss")} aria-label={t("Dismiss")} className="-mr-1 -mt-1 shrink-0 rounded p-1.5 text-fg hover:bg-hover" onClick={onDismiss}>
          <X size={18} />
        </button>
      )}
    </div>
  );
}

/** Today as `YYYY-MM-DD`, on this device's clock. */
function todayDate(): string {
  const d = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** How many days before `today` the day `date` (`YYYY-MM-DD`, or a target starting with one) is; 0 when it can't be read. */
export function daysOld(date: string, today: string = todayDate()): number {
  const at = (s: string) => {
    const [y, m, d] = s.slice(0, 10).split("-").map(Number);
    return y && m && d ? Date.UTC(y, m - 1, d) : NaN;
  };
  const days = Math.round((at(today) - at(date)) / 86_400_000);
  return Number.isFinite(days) && days > 0 ? days : 0;
}

/** How many of New's rows show before "earlier", the latest ones. */
const ROWS_SHOWN = 4;

/** What the pod's agent says of the logs waiting, by target (`NotePlans` in api.ts). */
type Plans = { plans: Record<string, string>; merged?: Record<string, number> };

/**
 * The thread of a log waiting in New, read back on its card: my posts and
 * the agent's, as the day has them, folded to a few lines until "More".
 * For an update, only the posts since it was merged (`skip` of them before).
 */
function LogThread({ target, skip, agentName, readLog, onOpenDay }: { target: string; skip: number; agentName: string; readLog: (target: string) => Promise<ThreadPost[]>; onOpenDay?: () => void }) {
  const [posts, setPosts] = useState<ThreadPost[] | null>(null);
  const [all, setAll] = useState(false);
  const [tall, setTall] = useState(false);
  const body = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let live = true;
    setPosts(null);
    setAll(false);
    readLog(target).then(
      (p) => live && setPosts(p),
      () => live && setPosts([]),
    );
    return () => {
      live = false;
    };
  }, [target]);
  const shown = posts && skip > 0 && skip < posts.length ? posts.slice(skip) : posts;
  // An image link is the journal's path: loaded through its protocol, as the chat's are.
  useEffect(() => {
    const el = body.current;
    if (!el) return;
    for (const img of el.querySelectorAll("img")) {
      const src = img.getAttribute("src") ?? "";
      if (src.startsWith("attachments/")) {
        img.src = journalSrc(src);
        img.className = "mt-1 max-h-40 rounded cursor-zoom-in";
        // A click shows it whole (viewer.ts).
        img.onclick = () => viewImage(img.src);
      }
    }
    // Taller than the fold: "More" is offered.
    setTall(el.scrollHeight > el.clientHeight + 4);
  }, [shown, all]);
  if (!shown) return <p className="py-1 text-sm text-muted">{t("Reading the log…")}</p>;
  if (shown.length === 0) return <p className="py-1 text-sm text-muted">{t("This log is gone from its day.")}</p>;
  return (
    <div>
      {skip > 0 && shown !== posts && <p className="pb-1 text-xs text-muted">{t("New since it was merged:")}</p>}
      <div
        ref={body}
        data-log-thread
        // Unfolded, it scrolls in half the window's height: the card is in the header, which doesn't scroll, so a long
        // log took the whole screen with "Less" below its end, out of reach (the developer, 2026-11-24, on the phone).
        // A link clicked never takes the app's own page away (the words may be a hostile page's, through the
        // agent): a web or mail link opens in the browser, which the Rust side checks (`open_link`); any other does nothing.
        onClick={(e) => {
          const link = (e.target as HTMLElement).closest("a");
          if (!link) return;
          e.preventDefault();
          const href = link.getAttribute("href");
          if (href) void api.openLink(href).catch(() => {});
        }}
        // At the row's own size and a shade quieter: the row's line is the heading, this its detail (the developer's
        // screenshot, 2026-12-03: the thread stood larger than the row that opened it).
        // Folded and taller than the fold, it fades out at its foot: cut there with a hard edge, the last line showed
        // as the top halves of its letters (the developer's screenshot, 2026-12-03).
        style={!all && tall ? { maskImage: "linear-gradient(to bottom, black 55%, transparent)", WebkitMaskImage: "linear-gradient(to bottom, black 55%, transparent)" } : undefined}
        className={`text-fg/80 select-text ${all ? "max-h-[50vh] overflow-y-auto" : "max-h-24 overflow-hidden"}`}>
        {shown.map((m, i) => (
          // Who wrote it beside what they wrote, only once the agent has a say in the thread: a name on a line of its
          // own over each post, and a rule between them, were four lines of structure for two posts.
          <div key={i} className={`flex gap-2 ${i > 0 ? "mt-1" : ""}`}>
            {shown.some((o) => !o.mine) && <span className="w-9 shrink-0 truncate text-muted">{m.mine ? t("Me") : agentName}</span>}
            {/* Rendered from markdown in Rust (chat.rs), its raw HTML escaped. Each post is a `chat-message` of its own, so
                its first paragraph starts on its name's line and the posts sit a line apart: as one `chat-message` around
                them all, every post kept its paragraphs' margins and stood half a line under its name. */}
            <div className="chat-message min-w-0 flex-1" dangerouslySetInnerHTML={{ __html: m.html }} />
          </div>
        ))}
      </div>
      {/* One quiet line under it: the rest of the thread, and the way to its day. */}
      <div className="flex items-center gap-1.5 pt-0.5 text-xs text-muted">
        {(tall || all) && (
          <button className="hover:text-fg hover:underline" onClick={() => setAll(!all)}>
            {all ? t("Less") : t("More")}
          </button>
        )}
        {(tall || all) && onOpenDay && <span aria-hidden>·</span>}
        {onOpenDay && (
          <button className="hover:text-fg hover:underline" title={t("Open it in its day")} onClick={onOpenDay}>
            {t("Open in its day")}
          </button>
        )}
      </div>
    </div>
  );
}

/**
 * The logs proposed in a note's New, at the top of its page: one row a log
 * (the developer, 2026-12-02, on the card it replaced: "it's just complex
 * UI"). A row is the agent's line on how the log bears on the note (its
 * first words without one), Merge, and an X that takes it out; a click on
 * the row unfolds it: its thread for context, the way to its day, then
 * what the agent would do, a line for how I want it instead, and Merge
 * (the developer, 2026-12-02: "when I press merge, unfold the thread to
 * give me more context, then give me an option to write how merging
 * should be done, then I should press something"). That Merge, or Enter
 * in the line, folds the log in, as the agent would when the line is
 * empty. One way to open a row: a Merge on the row itself, beside the
 * chevron, unfolded the same thing (the developer: "why do we need 2
 * buttons"). A merge I don't like is also said again after, on the
 * merge's own line ("Not right? Say how", `NoteMerged`).
 *
 * Until then (2026-11-12) the log put in last was a card: its thread, the
 * agent's plan, a field for how it should go in, Drop and Merge. Asked
 * before every merge, it was four things to weigh for one log, and a log
 * may now stay here unmerged for good (epic proposals).
 *
 * An update to a merged log has Refresh, and its X skips it; a log a merge
 * left out has "Merge anyway", and its X ignores it.
 *
 * The logs the agent matched to the note overnight (`proposed`, epic
 * proposals) are rows of the same list, and look and behave as the ones I
 * put there do (the developer, 2026-12-03, on a "suggested" mark and a
 * "Keep, don't merge" for the agent's: "it's another complexity. keep
 * them consistent", "their behavior should be the same … also UI the
 * same"): Merge, "Merge all", the X, and any row left a week goes, mine
 * too (the pod's `sweep_new`). One place and one decision a log: kept in
 * the pane first, it then had to be found here and decided again (the
 * developer, 2026-12-02).
 */
export function NoteNew({
  items: kept,
  proposed = [],
  plans,
  readLog,
  agentName = t("The agent"),
  today,
  onOpen,
  onDismiss,
  onSkip,
  onForce,
  onMerge,
  onDrop,
  merging = false,
}: {
  items: Logged[];
  /** The logs the agent matched to the note, waiting for me (`Proposal`). */
  proposed?: Proposal[];
  /** Drops a proposed log as a wrong match: on the pod, so none without it. */
  onDrop?: (target: string) => void;
  /** What the pod keeps of the logs waiting: how the agent would fold each in, and how many posts of an update were merged before. */
  plans?: Plans;
  /** A log's thread as messages (`api.noteLog`). */
  readLog?: (target: string) => Promise<ThreadPost[]>;
  agentName?: string;
  /** Today (`YYYY-MM-DD`), for the logs' ages; this device's clock without. */
  today?: string;
  onOpen: (target: string) => void;
  onDismiss: (target: string) => void;
  /** Skips an update to a merged log: out of New, still a source. */
  onSkip?: (target: string) => void;
  /** Marks a log the last merge left out to merge anyway. */
  onForce?: (target: string) => void;
  /** Folds logs into the document (TOP-4): `only` those, or all; none off a pod. */
  onMerge?: (how: MergeHow) => void;
  merging?: boolean;
}) {
  // The row unfolded to its thread, if one is.
  const [shown, setShown] = useState<string | null>(null);
  // What the running merge was asked for: a log's target, or "all".
  const [asked, setAsked] = useState<string | null>(null);
  // The rows past `ROWS_SHOWN`, unfolded.
  const [every, setEvery] = useState(false);
  // How I want each log folded in, by target, kept while its row is folded.
  const [hows, setHows] = useState<Record<string, string>>({});
  const online = useOnline();
  useEffect(() => {
    if (!merging) setAsked(null);
  }, [merging]);
  // One list: the logs in New, then those the agent proposed overnight (one put in New meanwhile is shown once, as in New).
  const items: (Logged & { proposed?: boolean })[] = [
    ...kept,
    ...proposed.filter((p) => !kept.some((i) => i.target === p.thread)).map((p) => ({ label: p.words, target: p.thread, line: p.line, updated: false, left_out: false, forced: false, proposed: true })),
  ];
  if (items.length === 0) return null;
  const updates = items.filter((i) => i.updated).length;
  const leftOut = items.filter((i) => i.left_out).length;
  const fresh = items.length - updates - leftOut;
  // Only left-out logs: nothing for Merge until one is merged anyway.
  const toMerge = items.filter((i) => !i.left_out);
  const counts = [fresh > 0 && t("{n} new", { n: fresh }), updates > 0 && (updates === 1 ? t("1 update") : t("{n} updates", { n: updates })), leftOut > 0 && t("{n} left out", { n: leftOut })].filter(Boolean);
  const heading = updates === 0 && leftOut === 0 ? `New · ${fresh}` : counts.join(" · ");
  const hidden = every ? [] : items.slice(0, Math.max(0, items.length - ROWS_SHOWN)).map((i) => i.target);
  const merge = (targets: string[], what: string, how = "") => {
    if (!onMerge || merging) return;
    setAsked(what);
    setHows((all) => Object.fromEntries(Object.entries(all).filter(([t]) => !targets.includes(t))));
    onMerge({ only: targets, notes: how.trim() ? { [what]: how.trim() } : {} });
  };
  const busy = (what: string) => merging && (asked === what || asked === null);
  const act = `shrink-0 rounded px-1.5 text-xs disabled:opacity-60 ${isPhone ? "py-2" : "py-0.5"}`;
  return (
    <section className="mt-3 rounded-lg border border-line bg-panel/60 px-2 py-1.5" aria-label={t("New logs")}>
      <div className="flex items-center gap-2 px-1 pb-1">
        <span className="text-xs font-semibold tracking-wide text-accent uppercase">{heading}</span>
        {onMerge && toMerge.length > 1 && (
          <button
            // While it runs, said in the accent: muted, "Merging…" read as a button greyed out (the developer, 2026-12-03).
            className={`ml-auto flex items-center gap-1.5 rounded px-1.5 py-0.5 text-xs ${merging && asked === "all" ? "bg-accent/12 font-medium text-accent" : "text-muted hover:bg-hover hover:text-fg disabled:opacity-60"}`}
            disabled={merging}
            aria-busy={busy("all") && online}
            title={t("Fold all of these into the document")}
            onClick={() => merge(toMerge.map((i) => i.target), "all")}
          >
            {busy("all") && asked === "all" && online && <LoaderCircle size={12} className="animate-spin" aria-hidden />}
            {merging && asked === "all" ? (online ? t("Merging…") : t("Merges once back online")) : t("Merge all")}
          </button>
        )}
      </div>
      {leftOut > 0 && (
        <p className="px-1 pb-1 text-xs text-muted">
          {leftOut === 1
            ? t("A log was left out of a merge, as its note asked. Merge anyway folds a log in at the next merge; its X takes only that log out of the note.")
            : t("Logs were left out of a merge, as its note asked. Merge anyway folds a log in at the next merge; its X takes only that log out of the note.")}
        </p>
      )}
      {hidden.length > 0 && (
        <button className="px-1 py-0.5 text-xs text-muted hover:text-fg" aria-expanded={false} onClick={() => setEvery(true)}>
          {t("{n} earlier", { n: hidden.length })}
        </button>
      )}
      {items.map((item) => {
        if (hidden.includes(item.target)) return null;
        const open = shown === item.target;
        // Unfolded, with a pod: how it should go in, and Merge. Not for one a merge left out, which has "Merge anyway".
        // While its own merge runs it stays, its Merge spinning: "Merging…" on the row above, the eye on the button just
        // pressed, went unseen (the developer's screenshot, 2026-12-05).
        const mergingThis = merging && asked === item.target;
        const deciding = open && !!onMerge && !item.left_out && (!merging || mergingThis);
        const how = hows[item.target] ?? "";
        const drop = () => (item.proposed ? onDrop?.(item.target) : item.updated && onSkip ? onSkip(item.target) : onDismiss(item.target));
        return (
          <div key={item.target} data-log={item.target}>
            <div className="group flex items-center gap-1 rounded px-1 hover:bg-hover">
              <button
                data-log-row
                className={`flex min-w-0 flex-1 items-baseline gap-2 text-left ${isPhone ? "py-2" : "py-1"}`}
                title={open ? t("Fold its thread") : t("Show its thread")}
                aria-expanded={open}
                onClick={() => setShown(open ? null : item.target)}
              >
                {open ? <ChevronDown size={12} className="shrink-0 self-center text-muted" aria-hidden /> : <ChevronRight size={12} className="shrink-0 self-center text-muted" aria-hidden />}
                {/* Its day in one word: "Wed, Dec 2 · yesterday" said it twice on every row. */}
                <span className="shrink-0 text-xs text-muted tabular-nums">{dayWords(item.target, today)}</span>
                {/* The agent's line on how it bears on the note, when it has one; its first words otherwise. */}
                <span className="truncate text-fg" title={item.line ? item.label : undefined}>
                  {item.line || item.label}
                </span>
                {item.updated && (
                  <span className="shrink-0 text-xs text-accent italic" title={t("Merged before: its thread has grown since")}>
                    {t("update")}
                  </span>
                )}
                {item.left_out && (
                  <span className="shrink-0 text-xs text-muted italic" title={t("Left out of the last merge")}>
                    {t("left out")}
                  </span>
                )}
                {item.forced && (
                  <span className="shrink-0 text-xs text-accent italic" title={t("The next merge folds it in, as you asked")}>
                    {t("yours")}
                  </span>
                )}
              </button>
              {item.left_out
                ? onForce && (
                    <button className={`${act} text-accent hover:bg-accent/12`} title={t("Fold it in at the next merge")} onClick={() => onForce(item.target)}>
                      {t("Merge anyway")}
                    </button>
                  )
                : // While its merge runs, folded: said on its row (unfolded, its Merge button says it).
                  mergingThis &&
                  !open && (
                    <span className="flex shrink-0 items-center gap-1 rounded bg-accent/12 px-1.5 py-0.5 text-xs font-medium text-accent" role="status">
                      {online && <LoaderCircle size={12} className="animate-spin" aria-hidden />}
                      {online ? t("Merging…") : t("Merges once back online")}
                    </span>
                  )}
              {(!item.proposed || onDrop) && <button
                className="shrink-0 rounded p-1 text-muted opacity-60 hover:text-danger hover:opacity-100 focus-visible:opacity-100"
                disabled={merging}
                title={item.updated ? t("Skip this update: the log stays as merged") : t("Take it out of the note: it stays in its day")}
                aria-label={item.updated ? t("Skip the update to {label}", { label: item.label }) : t("Take {label} out of the note", { label: item.label })}
                onClick={drop}
              >
                <X size={14} />
              </button>}
            </div>
            {open && (
              <div data-log-open className="mb-1 ml-5 border-l border-line pl-2.5">
                {readLog ? (
                  <LogThread target={item.target} skip={item.updated ? (plans?.merged?.[item.target] ?? 0) : 0} agentName={agentName} readLog={readLog} onOpenDay={() => onOpen(item.target)} />
                ) : (
                  <>
                    <p className="text-fg/80">{item.label}</p>
                    <button className="pt-0.5 text-xs text-muted hover:text-fg hover:underline" title={t("Open it in its day")} onClick={() => onOpen(item.target)}>
                      {t("Open in its day")}
                    </button>
                  </>
                )}
                {deciding && (
                  // Set apart from the thread by a rule: under it with no break, the plan read as one more post of the
                  // conversation, "Ada would …" under Ada's own posts (the developer's screenshot, 2026-12-03).
                  <div data-log-decide className="mt-2 border-t border-line pt-2 pb-1">
                    {/* What merging will do: something to correct, not a blank field (the developer, 2026-11-12). Said
                        as the merge's, not as the agent speaking. */}
                    {plans?.plans[item.target] && (
                      <p data-log-plan className="pb-1.5 text-fg">
                        <span className="mr-1.5 text-xs font-semibold tracking-wide text-accent uppercase">{t("Merge plan")}</span>
                        {plans.plans[item.target][0].toUpperCase() + plans.plans[item.target].slice(1)}.
                      </p>
                    )}
                    {/* The line and its Merge on one line: Merge alone under the field was a line more, far from it. */}
                    <div className="flex items-center gap-2">
                      <input
                        data-log-how
                        value={how}
                        aria-label={t("How should {label} go in?", { label: item.label })}
                        placeholder={plans?.plans[item.target] ? t("Or say how it should go in instead (optional)") : t("How should it go in? (optional)")}
                        disabled={mergingThis}
                        className={`min-w-0 flex-1 rounded border border-line bg-bg px-2 text-fg outline-none placeholder:text-muted/70 focus:border-accent disabled:opacity-60 ${isPhone ? "py-2" : "py-1"}`}
                        onChange={(e) => setHows((all) => ({ ...all, [item.target]: e.target.value }))}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            e.preventDefault();
                            merge([item.target], item.target, how);
                          }
                        }}
                      />
                      <button
                        className={`flex shrink-0 items-center gap-1.5 rounded bg-accent px-2.5 font-semibold text-bg enabled:hover:brightness-110 ${isPhone ? "py-2" : "py-1"}`}
                        disabled={mergingThis}
                        aria-busy={mergingThis && online}
                        title={item.updated ? t("Fold what is new into the document") : t("Fold this log into the document")}
                        onClick={() => merge([item.target], item.target, how)}
                      >
                        {mergingThis && online && <LoaderCircle size={14} className="animate-spin" aria-hidden />}
                        {mergingThis ? (online ? t("Merging…") : t("Merges once back online")) : item.updated ? t("Refresh") : t("Merge")}
                      </button>
                    </div>
                  </div>
                )}
              </div>
            )}
          </div>
        );
      })}
    </section>
  );
}
