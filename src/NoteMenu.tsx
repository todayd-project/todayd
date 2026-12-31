// A small menu by a log for its notes (topics epic, TOP-1 to TOP-3).
//
// On an entry (its →N), from the top (the developer, 2026-12-06: the result
// read as complex, the box to find a note by hand hard to notice): the box to
// find a note; the notes the log is in, one a row, those the agent just put it
// in with Undo (it routes the log as the menu opens, with a pod); the notes
// changed last, by name, a tap adding the log; "Start a note from this…". On a
// note's "T" (held on a phone, right-clicked on the desktop): the note's name,
// Open, and "Take out of this note".
//
// It is a plain positioned box in the page, not a native menu: the phone has
// none, and the list of notes changes. A click outside or Escape closes it.

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Ban, Check, LoaderCircle, Plus, Search, X } from "lucide-react";
import type { EntryRouting } from "./entries";
import { isApiError, type Note, type NoteRouted } from "./api";
import { isPhone } from "./device";
import { noteColor } from "./NoteList";
import { away, awayWords, isOffline, useOnline, whenOnline } from "./online";
import { LAYER } from "./layers";
import { t } from "./i18n";

export type NoteMenuAt =
  /** An entry: `target` is its day link (`2026-11-08.md#12:40`), `label` its first words. */
  | { kind: "entry"; target: string; label: string; at: { x: number; y: number }; inNotes: string[]; routing?: EntryRouting }
  /** A note's "T" on an entry. */
  | { kind: "dot"; note: string; color: string | null; target: string; at: { x: number; y: number } };

type Props = {
  menu: NoteMenuAt;
  notes: Note[];
  onClose: () => void;
  onOpen: (note: string) => void;
  /** Adds the log to a note; the menu stays open and ticks the note once this is done (a promise), or at once. */
  onAdd: (note: string, label: string, target: string) => unknown;
  onStart: (label: string, target: string) => void;
  onTakeOut: (note: string, target: string) => void;
  /** Takes the log back out of a note the agent just put it in: the "Undo" by its name. */
  onUndoAdd?: (note: string, target: string) => Promise<unknown>;
  /** The agent puts the log in the notes it fits, run as the menu opens on an entry; none without a pod. */
  onRoute?: (target: string) => Promise<NoteRouted>;
};

/** The gap kept from the window's edges, in px. */
const EDGE = 8;
/** With more active notes than this, the list is the first few and a box to find the rest. */
const MOST = 8;

export function NoteMenu({ menu, notes, onClose, onOpen, onAdd, onStart, onTakeOut, onUndoAdd, onRoute }: Props) {
  // The notes whose add I took back, in this opening of the menu.
  const [undone, setUndone] = useState<string[]>([]);
  /** The words in the filter's box, shown when there are many notes. */
  const [find, setFind] = useState("");
  // The notes I added the log to in this opening of the menu, and those being added. The menu stays open
  // and the note's row says so (the developer, 2026-12-06: it closed at the press, "I thought it did nothing").
  const [added, setAdded] = useState<string[]>([]);
  const [adding, setAdding] = useState<string[]>([]);
  const box = useRef<HTMLDivElement>(null);
  // The agent's routing, run as the menu opens: asking, then what it found
  // (or why it couldn't), and the notes it put the log in.
  const [routing, setRouting] = useState<{ busy: boolean; found?: NoteRouted; failed?: string } | null>(null);
  const findBox = useRef<HTMLInputElement>(null);
  const [place, setPlace] = useState<{ left: number; top: number } | null>(null);
  // Not on a thread kept out of routing: I said so (`notopics`).
  const routes = menu.kind === "entry" && onRoute !== undefined && !menu.routing?.off;
  const routed = useRef<string | null>(null);
  const online = useOnline();

  useEffect(() => {
    if (!routes || menu.kind !== "entry" || routed.current === menu.target) return;
    // Once per log the menu is opened on (and once under React's double effects).
    const target = menu.target;
    routed.current = target;
    setRouting({ busy: true });
    // An answer for a log the menu has left since is dropped.
    const shown = (next: { busy: boolean; found?: NoteRouted; failed?: string }) => routed.current === target && setRouting(next);
    // Offline, it waits for the pod and goes once it is back (online.ts), the menu open or not.
    whenOnline(() => onRoute!(target)).then(
      (found) => shown({ busy: false, found }),
      (e) => shown({ busy: false, failed: isOffline(e) ? awayWords() : isApiError(e) ? e.message : String(e) }),
    );
    // Keyed by the log, not the menu object or `onRoute`, which change with each render of the app.
  }, [routes, menu.kind === "entry" ? menu.target : null]);

  // Under the point it was opened at, kept inside the window: above it when
  // there is no room below.
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const { width, height } = el.getBoundingClientRect();
    const left = Math.max(EDGE, Math.min(menu.at.x, window.innerWidth - width - EDGE));
    const below = menu.at.y + 4;
    const top = below + height + EDGE <= window.innerHeight ? below : Math.max(EDGE, menu.at.y - height - 4);
    setPlace({ left, top });
    // Placed again once the agent's answer brings the list in, and the menu grows.
  }, [menu, routing?.busy]);

  useEffect(() => {
    const away = (e: PointerEvent) => {
      if (box.current && !box.current.contains(e.target as Node)) onClose();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    // Next tick: the press that opened it isn't a press outside.
    const timer = window.setTimeout(() => document.addEventListener("pointerdown", away), 0);
    document.addEventListener("keydown", key);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener("pointerdown", away);
      document.removeEventListener("keydown", key);
    };
  }, [onClose]);

  // On the desktop the cursor starts in the box, to type a note's name at once, and goes back where it
  // was as the menu closes. Not on a phone: its keyboard would cover the menu before I asked for it.
  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    const el = findBox.current;
    if (isPhone || !el) return;
    el.focus({ preventScroll: true });
    return () => {
      if (document.activeElement === el || document.activeElement === document.body) before?.focus?.({ preventScroll: true });
    };
  }, [menu.kind === "entry" ? menu.target : null]);

  // The notes a log can go to: those changed last first, then by title; with many, the first few and
  // those the filter's words find.
  const active = notes.filter((t) => t.status === "active");
  const words = find.trim().toLowerCase();
  // The notes the log is in, for the rows under the box: those the agent just put it in (Undo by each),
  // those where its update waits, and those that link it (its N marks, and Route now's "already").
  const found = routing?.found;
  const titleOf = (name: string) => notes.find((t) => t.name === name)?.title || name;
  const inIt: { name: string; how: "added" | "updated" | "linked" }[] =
    menu.kind !== "entry"
      ? []
      : [
          ...(found?.added ?? []).map((name) => ({ name, how: "added" as const })),
          ...(found?.updated ?? []).map((name) => ({ name, how: "updated" as const })),
          ...[...new Set([...menu.inNotes, ...(found?.already ?? [])])].filter((n) => !found?.updated.includes(n) && !found?.added.includes(n)).map((name) => ({ name, how: "linked" as const })),
        ];
  const held = (name: string) => inIt.some((r) => r.name === name) && !undone.includes(name);
  // With no words, the rows above aren't listed again; found by its name, such a note is shown as in it.
  const matching = [...active]
    .sort((a, b) => (b.updated ?? "").localeCompare(a.updated ?? "") || a.title.localeCompare(b.title))
    .filter((t) => (words ? t.title.toLowerCase().includes(words) : !held(t.name)));
  const many = active.length > MOST;
  const offered = many ? matching.slice(0, MOST) : matching;
  // What the agent's look came to, in a line: while it runs, when it failed, and when it put the log nowhere.
  const said = !routing
    ? null
    : routing.busy
      ? !online
        ? away() === "full" ? t("The service is full: its notes are found once your pod starts.") : t("Offline: its notes are found once back online.")
        : t("Finding its notes…")
      : routing.failed ?? (found && !found.added.length && !found.updated.length ? (inIt.length ? t("No other note fits.") : t("No note fits.")) : null);

  // It is looking now: not while offline, where the look waits.
  const looking = !!routing?.busy && online;

  const item = `flex w-full items-center gap-2 rounded px-2 text-left row-h`;
  const act = (run: () => void) => () => {
    onClose();
    run();
  };

  const add = (note: string) => {
    if (menu.kind !== "entry") return;
    setAdding((a) => [...a, note]);
    const settled = () => setAdding((a) => a.filter((n) => n !== note));
    // A failure is said by the app; the row is offered again.
    Promise.resolve(onAdd(note, menu.label, menu.target)).then(() => (settled(), setAdded((a) => [...a, note])), settled);
  };

  return (
    <div
      ref={box}
      role="menu"
      className={`fixed ${LAYER.top} max-h-[60vh] w-72 overflow-y-auto rounded-lg border border-line bg-panel p-1 text-sm shadow-lg`}
      style={place ? { left: place.left, top: place.top } : { left: -9999, top: -9999 }}
      // The note keeps its focus (and a phone its keyboard), but for a press in the filter's box.
      onMouseDown={(e) => {
        if (!(e.target instanceof HTMLInputElement)) e.preventDefault();
      }}
    >
      {menu.kind === "dot" ? (
        <>
          <div className="flex items-center gap-2 px-2 pt-1 pb-1.5 text-xs text-muted">
            <span className="font-bold" style={{ color: noteColor(menu.color) }}>
              T
            </span>
            <span className="truncate text-fg">{menu.note}</span>
          </div>
          <button role="menuitem" className={`${item} text-fg hover:bg-hover`} onClick={act(() => onOpen(menu.note))}>
            {t("Open the note")}
          </button>
          <button role="menuitem" className={`${item} text-muted hover:bg-hover hover:text-danger`} onClick={act(() => onTakeOut(menu.note, menu.target))}>
            {/* The X that takes a log out of a note on its page too (a New row, a Sources row); the door of LogOut read as signing out. */}
            <X size={14} className="shrink-0" />
            {t("Not about this note: take it out")}
          </button>
        </>
      ) : (
        <>
          {/* First, and where it stays: the box to find a note by its name. Enter adds to the first one found. */}
          {many && (
            <label className={`mx-1 mt-1 mb-1 flex items-center gap-2 rounded-md border border-line bg-hover px-2 text-fg focus-within:border-accent ${isPhone ? "h-11" : "h-9"}`}>
              <Search size={15} className="shrink-0 text-muted" />
              <input
                ref={findBox}
                value={find}
                placeholder={t("Find among {n} notes", { n: active.length })}
                aria-label={t("Find a note by its title")}
                className="min-w-0 flex-1 bg-transparent text-sm outline-none placeholder:text-muted"
                onChange={(e) => setFind(e.target.value)}
                onKeyDown={(e) => {
                  const first = offered.find((t) => !held(t.name) && !added.includes(t.name) && !adding.includes(t.name));
                  if (e.key === "Enter" && words && first) {
                    e.preventDefault();
                    add(first.name);
                  }
                }}
              />
            </label>
          )}
          {/* The notes it is in, one a row: the name opens the note, to merge the log at once (the developer, 2026-11-10). */}
          {inIt.map((r) => {
            const out = undone.includes(r.name);
            return (
              <div key={r.name} data-in-note={r.how} className={`flex w-full items-center gap-2 rounded px-2 row-h`}>
                <Check size={14} className={`shrink-0 ${out ? "invisible" : r.how === "linked" ? "text-muted" : "text-accent"}`} />
                <button className={`min-w-0 flex-1 truncate text-left text-fg hover:underline ${out ? "line-through opacity-60" : ""}`} title={t("Open the note")} onClick={act(() => onOpen(r.name))}>
                  {titleOf(r.name)}
                </button>
                {r.how === "updated" && <span className="shrink-0 text-xs text-muted">{t("update waits")}</span>}
                {/* The agent's pick is mine to take back, by its name (the developer, 2026-11-12). */}
                {r.how === "added" && onUndoAdd && !out && (
                  <button
                    data-undo-add
                    className={`shrink-0 text-xs text-muted hover:text-fg ${isPhone ? "-mr-2 h-10 px-2" : ""}`}
                    title={t("Take it back out of {note}", { note: titleOf(r.name) })}
                    onClick={() => {
                      const { name } = r;
                      void onUndoAdd(name, menu.target).then(() => setUndone((u) => [...u, name]));
                    }}
                  >
                    {t("Undo")}
                  </button>
                )}
              </div>
            );
          })}
          {said && looking ? (
            // The agent at work, as a row of the menu with the app's turning circle: the muted line read as a label (the developer, 2026-12-06).
            <p role="status" data-looking className={`flex items-center gap-2 px-2 text-fg row-h`}>
              <LoaderCircle size={14} className="shrink-0 animate-spin text-accent" aria-hidden />
              {said}
            </p>
          ) : said ? (
            <p role="status" className={`px-2 py-1 text-xs ${routing?.failed ? "text-fg" : "text-muted"}`}>
              {said}
            </p>
          ) : null}
          {menu.routing?.off && onRoute && <p className="px-2 py-1 text-xs text-muted">{t("Routing is off for this thread.")}</p>}
          {(inIt.length > 0 || said || (menu.routing?.off && onRoute)) && offered.length > 0 && <div className="mx-1 my-1 border-t border-line" />}
          {/* My picks, there at once beside the agent's look (2026-12-06): the notes changed last, by name. */}
          {offered.map((note) => {
            // Shown as in it: found by name, a note of the rows above.
            const there = held(note.name);
            // Added by this press: said in the row.
            const now = added.includes(note.name);
            const busy = adding.includes(note.name);
            return (
              <button
                key={note.name}
                role="menuitem"
                disabled={busy}
                aria-label={there ? t("In {title}: open it", { title: note.title }) : now ? t("Added to {title}: open it", { title: note.title }) : t("Add to {title}", { title: note.title })}
                className={`${item} ${busy ? "text-muted" : there ? "text-muted hover:bg-hover hover:text-fg" : "text-fg hover:bg-hover"}`}
                title={there || now ? t("Open the note") : note.summary || t("Add to {title}", { title: note.title })}
                // The log is in it: a press opens the note, as on the agent's own picks above (2026-12-27: a row
                // that said Added couldn't be opened).
                onClick={there || now ? act(() => onOpen(note.name)) : () => add(note.name)}
              >
                <span className="size-2 shrink-0 rounded-full" style={{ backgroundColor: noteColor(note.color) }} />
                <span className="truncate">{note.title}</span>
                {busy && <span className="ml-auto shrink-0 text-xs">{t("Adding…")}</span>}
                {now && <span className="ml-auto shrink-0 text-xs text-accent">{t("Added")}</span>}
                {(there || now) && <Check size={14} className={`shrink-0 ${now ? "text-accent" : "ml-auto"}`} />}
              </button>
            );
          })}
          {words !== "" && matching.length === 0 && <p className="px-2 py-1 text-xs text-muted">{t("No note by that name.")}</p>}
          <div className="mx-1 my-1 border-t border-line" />
          <button role="menuitem" className={`${item} text-muted hover:bg-hover hover:text-fg`} onClick={act(() => onStart(menu.label, menu.target))}>
            <Plus size={14} className="shrink-0" />
            {t("Start a note from this…")}
          </button>
          {menu.routing && (
            <button
              role="menuitem"
              className={`${item} text-muted hover:bg-hover hover:text-fg`}
              title={menu.routing.off ? t("Let the router look at this thread again") : t("The router never looks at this thread: for a catch-all thread of many things")}
              onClick={act(menu.routing.toggle)}
            >
              <Ban size={14} className="shrink-0" />
              {menu.routing.off ? t("Route this thread again") : t("Don't route this thread")}
            </button>
          )}
        </>
      )}
    </div>
  );
}
