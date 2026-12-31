// The Reminders view (docs/epics/reminders.md, REM-6): a list of reminders
// as a reminder app shows one, in place of its markdown. A box at the top
// adds a reminder: its words, and its time from a chip (quick choices, or a
// date and time picked); without a pick, tomorrow at 9:00. Below, the
// reminders in groups (Overdue, Today, Tomorrow, Later, No time), each a
// row with its tick, words (click to change them), time chip (click to
// change or snooze), the entry it came from (click to see it under the
// row) and a trash; the completed ones folded at the end.
//
// A reminder can repeat (agent jobs epic, JOB-2): the chip's menu has a
// Repeat choice, and the chip shows a repeating reminder's icon and words.
// Ticking one moves it to its next time (Rust, `reminders::complete`).
// The agent's jobs list (JOB-1) opens in this same view, worded as jobs.
//
// The file stays the truth: every change is one Rust command that reads
// the list as it is on disk, changes the one reminder (found by its line)
// and writes it back (`change_list`), and the view shows the rows it
// returns. "Edit as markdown" in the header opens the text itself.
//
// React idiom: the rows live in state and are replaced wholesale by each
// command's answer; `version` (from App) asks for a fresh read, after a
// sync or when the window comes back.

import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { BellDot, CalendarClock, Check, ChevronDown, ChevronRight, Link2, NotebookPen, Repeat, Trash2 } from "lucide-react";
import { api, isApiError, JOBS, REPEATS, type LinkPreview, type QuickTime, type ReminderEdit, type ReminderRow } from "./api";
import { isPhone } from "./device";
import { Calendar, dayWords } from "./Calendar";
import { Clock, timeWords } from "./ClockFace";
import { ask } from "./dialog";
import { t, tr } from "./i18n";

type Props = {
  /** The list's name (its file in `reminders/`), or `JOBS`. */
  name: string;
  /** The agent's name, for the jobs list's words. */
  agentName?: string;
  /** Changes when the list should be read again (a sync, the window back). */
  version: number;
  /** After a change: the tab's counts are read again. */
  onChanged: () => void;
  onError: (message: string) => void;
  /** Opens the day a reminder came from, at its entry (`2026-11-06.md#09:12`). */
  onOpenContext: (target: string) => void;
  /** A reminder opened from search (TOP-7), by its line: scrolled to and flashed, then `onFlashed`. */
  flash?: { line: string; n: number } | null;
  onFlashed?: () => void;
};

const GROUPS: { id: ReminderRow["group"]; title: string }[] = [
  { id: "overdue", title: t("Overdue") },
  { id: "today", title: t("Today") },
  { id: "tomorrow", title: t("Tomorrow") },
  { id: "later", title: t("Later") },
  { id: "no_time", title: t("No time") },
];

/** A repeat as the list writes it (`REPEATS`), in the app's words; one the app doesn't offer, as written. */
const REPEAT_WORDS: Record<string, string> = { "every day": t("every day"), "every weekday": t("every weekday"), "every week": t("every week"), "every month": t("every month") };
const repeatWords = (repeat: string) => REPEAT_WORDS[repeat] ?? repeat;

export function ReminderView({ name, agentName, version, onChanged, onError, onOpenContext, flash, onFlashed }: Props) {
  const jobs = name === JOBS;
  const agent = agentName ?? t("The agent");
  const [rows, setRows] = useState<ReminderRow[] | null>(null);
  const [completedOpen, setCompletedOpen] = useState(false);
  /** The row whose source entry shows under it, by its line. */
  const [context, setContext] = useState<string | null>(null);
  const fail = (e: unknown) => onError(isApiError(e) ? e.message : String(e));

  const load = () =>
    api.reminderRows(name).then(setRows, fail);

  // Read at the start, when asked (`version`), and each half minute: a
  // reminder's time coming moves it to Overdue.
  useEffect(() => {
    void load();
    const timer = window.setInterval(() => void load(), 30_000);
    return () => window.clearInterval(timer);
  }, [name, version]);

  /** Runs a change and shows the rows it gives; one that met a changed list reads it again. */
  function change(run: Promise<ReminderRow[]>) {
    return run.then(
      (next) => {
        setRows(next);
        onChanged();
      },
      (e) => {
        if (isApiError(e) && e.kind === "gone") void load();
        else fail(e);
      },
    );
  }

  async function edit(row: ReminderRow, e: ReminderEdit) {
    // A row's trash asks first (the developer's finding, 2026-11-11: one of
    // the agent's jobs went at a tap, with no way back).
    if (e.kind === "delete") {
      const words = row.text.length > 80 ? `${row.text.slice(0, 80).trimEnd()}…` : row.text;
      const ok = await ask({
        title: jobs ? t("Delete this job?") : t("Delete this reminder?"),
        message: jobs ? t("“{words}” is deleted from {agent}'s jobs: it won't run again.", { words, agent }) : t("“{words}” is deleted from the list.", { words }),
        ok: t("Delete"),
        cancel: t("Keep it"),
      });
      if (!ok) return;
    }
    await change(api.reminderEdit(name, row.line, e));
  }

  async function clearCompleted() {
    const ok = jobs
      ? await ask({ title: t("Clear completed jobs?"), message: t("The ticked jobs are deleted from the list."), ok: t("Clear completed"), cancel: t("Keep them") })
      : await ask({ title: t("Clear completed reminders?"), message: t("The ticked reminders are deleted from the list."), ok: t("Clear completed"), cancel: t("Keep them") });
    if (ok) await change(api.reminderClearCompleted(name));
  }

  // Opened from search: once the rows are in, the reminder is scrolled to
  // and flashed (Completed unfolded first, for a done one).
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!rows || !flash) return;
    onFlashed?.();
    const row = rows.find((r) => r.line === flash.line);
    if (!row) return;
    if (row.done) setCompletedOpen(true);
    requestAnimationFrame(() => {
      const el = [...(list.current?.querySelectorAll<HTMLElement>("[data-line]") ?? [])].find((e) => e.dataset.line === flash.line);
      if (!el) return;
      el.scrollIntoView?.({ block: "center" });
      el.classList.remove("cm-link-flash");
      void el.offsetWidth; // restarts the animation on a second open
      el.classList.add("cm-link-flash");
    });
  }, [rows, flash?.n]);

  if (rows === null) return <div className="flex-1" />;
  const done = rows.filter((r) => r.group === "done");

  const rowOf = (row: ReminderRow) => (
    <Row
      key={row.line}
      row={row}
      onEdit={(e) => void edit(row, e)}
      showContext={context === row.line}
      onContext={() => setContext((c) => (c === row.line ? null : row.line))}
      onOpenContext={onOpenContext}
    />
  );

  return (
    <div ref={list} className="h-full overflow-y-auto">
      <div className={`mx-auto max-w-(--page-width) pb-[30vh] ${isPhone ? "px-[13px]" : "px-(--page-gutter)"}`}>
        <AddBox
          placeholder={jobs ? t("Add a job for {agent}", { agent }) : t("Add a reminder")}
          onAdd={(text, when, repeat) => change(api.reminderAdd(name, text, when, repeat))}
          onError={fail}
        />
        {rows.length === 0 && (
          <div className="flex flex-col items-center gap-2 py-12 text-center text-muted">
            {/* A job's icon is the calendar clock, as on its answers and their popups. */}
            {jobs ? <CalendarClock size={28} className="opacity-60" /> : <BellDot size={28} className="opacity-60" />}
            <p>{jobs ? t("No jobs yet.") : t("No reminders yet.")}</p>
            <p className="text-sm">
              {jobs ? (
                tr("At a job's time {agent} does it and posts what it found on today. Ask from an entry: {example}.", { agent, example: <span className="text-fg">{t("// after the US market opens, check the S&P and tell me")}</span> })
              ) : (
                tr("Add one above, or ask the agent from an entry on today: {example}.", { example: <span className="text-fg">{t("// remind me about this on Friday")}</span> })
              )}
            </p>
          </div>
        )}
        {GROUPS.map(({ id, title }) => {
          const inGroup = rows.filter((r) => r.group === id);
          if (inGroup.length === 0) return null;
          return (
            <section key={id} className="mt-5">
              <h2 className={`mb-1 px-1 text-xs font-semibold tracking-wide uppercase ${id === "overdue" ? "text-danger" : "text-accent"}`}>{title}</h2>
              {inGroup.map(rowOf)}
            </section>
          );
        })}
        {done.length > 0 && (
          <section className="mt-6">
            <div className="flex items-center gap-2 px-1">
              <button className="flex items-center gap-1 text-xs font-semibold tracking-wide text-muted uppercase hover:text-fg" onClick={() => setCompletedOpen((o) => !o)}>
                {completedOpen ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
                {t("Completed · {n}", { n: done.length })}
              </button>
              <button className="ml-auto rounded px-2 text-xs text-muted hover:bg-hover hover:text-fg" onClick={() => void clearCompleted()}>
                {t("Clear completed")}
              </button>
            </div>
            {completedOpen && done.map(rowOf)}
          </section>
        )}
      </div>
    </div>
  );
}

/** The box at the top: what to remember, a time chip (with its repeat), Add. */
function AddBox({
  placeholder,
  onAdd,
  onError,
}: {
  placeholder: string;
  onAdd: (text: string, when: string | null, repeat: string | null) => Promise<void>;
  onError: (e: unknown) => void;
}) {
  const [text, setText] = useState("");
  const [when, setWhen] = useState<QuickTime | null>(null);
  const [repeat, setRepeat] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!isPhone) input.current?.focus();
  }, []);

  async function add() {
    if (!text.trim()) return;
    await onAdd(text, when?.when ?? null, repeat);
    setText("");
    setWhen(null);
    setRepeat(null);
    input.current?.focus();
  }

  return (
    <div className="mt-2 flex items-center gap-2 rounded-xl border border-line bg-panel px-3 py-2 focus-within:border-accent">
      <input
        ref={input}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            void add();
          }
        }}
        placeholder={placeholder}
        aria-label={placeholder}
        className="min-w-0 flex-1 bg-transparent text-fg outline-none placeholder:text-muted"
      />
      <TimeChip label={when?.label.split(" · ")[1] ?? t("Tomorrow 9:00")} when={when?.when ?? null} repeat={repeat} onPick={setWhen} onRepeat={setRepeat} onError={onError} />
      <button
        className={`rounded-lg px-3 py-1 text-sm font-semibold ${text.trim() ? "bg-accent text-bg hover:brightness-110" : "bg-hover text-muted"}`}
        disabled={!text.trim()}
        onClick={() => void add()}
      >
        {t("Add")}
      </button>
    </div>
  );
}

/** One reminder: tick, words, time chip, where it came from, trash. */
function Row({
  row,
  onEdit,
  showContext,
  onContext,
  onOpenContext,
}: {
  row: ReminderRow;
  onEdit: (e: ReminderEdit) => void;
  showContext: boolean;
  onContext: () => void;
  onOpenContext: (target: string) => void;
}) {
  const [editing, setEditing] = useState(false);
  const due = row.group === "overdue";
  const words = editing ? (
    <WordsInput initial={row.text} onDone={(text) => (setEditing(false), text !== null && text !== row.text && onEdit({ kind: "text", text }))} />
  ) : (
    <button
      className={`block w-full min-w-0 flex-1 py-2 text-left break-words whitespace-normal ${row.done ? "text-muted line-through decoration-muted/50" : "text-fg"}`}
      title={t("Change the words")}
      onClick={() => setEditing(true)}
    >
      {row.text || <span className="text-muted italic">{t("no words")}</span>}
    </button>
  );
  const link = row.context && (
    <button
      title={t("Where it came from")}
      aria-label={t("Where it came from")}
      className={`block shrink-0 rounded p-1 ${showContext ? "text-link" : "text-muted hover:text-fg"}`}
      onClick={onContext}
    >
      <Link2 size={16} />
    </button>
  );
  const chip = (
    <TimeChip
      label={row.label || t("Set a time")}
      when={row.when}
      repeat={row.repeat}
      tone={row.done ? "muted" : due ? "danger" : row.group === "no_time" ? "warning" : "normal"}
      menuLeft={isPhone}
      onPick={(t) => onEdit({ kind: "when", when: t.when })}
      onRepeat={(repeat) => onEdit({ kind: "repeat", repeat })}
    />
  );
  const trash = (
    <button
      title={t("Delete")}
      aria-label={t("Delete")}
      className={`block shrink-0 rounded p-1 text-muted hover:text-danger ${isPhone ? "opacity-40" : "opacity-0 group-hover:opacity-70 focus-visible:opacity-100"}`}
      onClick={() => onEdit({ kind: "delete" })}
    >
      <Trash2 size={16} />
    </button>
  );
  return (
    <div className="group" data-line={row.line}>
      {/* Long words wrap (a job's instruction is often long: the developer, 2026-11-06); on a desktop the controls stay on the first line. */}
      <div className={`flex items-start gap-3 rounded-lg px-1 ${isPhone ? "min-h-12" : "min-h-10"} hover:bg-hover`}>
        <button
          role="checkbox"
          aria-checked={row.done}
          aria-label={row.done ? t("Mark not done") : t("Mark done")}
          className={`mt-2.5 flex size-5 shrink-0 items-center justify-center rounded-full border-2 ${
            row.done ? "border-accent bg-accent text-bg" : due ? "border-danger hover:bg-hover" : "border-muted hover:border-accent"
          }`}
          onClick={() => onEdit({ kind: "done", done: !row.done })}
        >
          {row.done && <Check size={12} strokeWidth={3} />}
        </button>
        {/* On a phone the words take the whole width and the controls go on a line under them:
            beside them the words were squeezed to a word a line (the developer, 2026-11-07). */}
        {isPhone ? (
          <div className="min-w-0 flex-1 pb-1">
            {words}
            <div className="-mt-0.5 flex items-center gap-1">
              {chip}
              {link}
              <span className="ml-auto">{trash}</span>
            </div>
          </div>
        ) : (
          <>
            {words}
            {link && <span className="mt-1.5 shrink-0">{link}</span>}
            <span className="mt-1.5 shrink-0">{chip}</span>
            <span className="mt-1.5 shrink-0">{trash}</span>
          </>
        )}
      </div>
      {showContext && row.context && <ContextPreview target={row.context} onOpen={() => onOpenContext(row.context!)} />}
    </div>
  );
}

/**
 * The words of a reminder being changed: Enter or leaving keeps them, Esc
 * doesn't. A textarea that grows with them, as a job's words run long; the
 * words stay one line in the file (Rust joins them).
 */
function WordsInput({ initial, onDone }: { initial: string; onDone: (text: string | null) => void }) {
  const [text, setText] = useState(initial);
  const area = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    const el = area.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
  }, [text]);
  const finished = useRef(false);
  const finish = (value: string | null) => {
    if (finished.current) return;
    finished.current = true;
    onDone(value);
  };
  return (
    <textarea
      ref={area}
      autoFocus
      rows={1}
      value={text}
      onChange={(e) => setText(e.target.value)}
      onBlur={() => finish(text)}
      onKeyDown={(e: KeyboardEvent) => {
        if (e.key === "Enter") {
          e.preventDefault();
          finish(text);
        }
        if (e.key === "Escape") {
          e.stopPropagation();
          finish(null);
        }
      }}
      className="mt-1 w-full min-w-0 flex-1 resize-none overflow-hidden rounded border border-accent bg-bg px-1 py-1 text-fg outline-none"
    />
  );
}

/**
 * A reminder's time as a chip; a click opens the quick choices (from Rust),
 * a date and time to pick, and how it repeats. Picking a time calls
 * `onPick`, a repeat `onRepeat` (`null`: never).
 *
 * The date and time to pick start at the reminder's own (`when`), so one is
 * changed and the other stays: they started at today 9:00 whatever it held,
 * and a new time alone moved a reminder of next week to today, overdue (seen
 * on the phone, 2026-11-21). With no time yet they start at tomorrow 9:00,
 * what the chip of a new reminder reads.
 *
 * On a phone a date or a time picked is set at once: the system's dialog has
 * its own Set, and a second Set under the fields was one tap more, and one
 * to forget, the pick then lost without a word when the menu closed. The
 * desktop keeps Set: a field typed in changes part by part.
 */
function TimeChip({
  label,
  when = null,
  repeat = null,
  tone = "normal",
  menuLeft = false,
  onPick,
  onRepeat,
  onError,
}: {
  label: string;
  /** The time it holds, as written (`YYYY-MM-DD HH:MM`); `null` with none. */
  when?: string | null;
  repeat?: string | null;
  tone?: "normal" | "danger" | "warning" | "muted";
  /** The menu opens from the chip's left edge: a chip at the left of a phone's screen. */
  menuLeft?: boolean;
  onPick: (time: QuickTime) => void;
  onRepeat: (repeat: string | null) => void;
  onError?: (e: unknown) => void;
}) {
  const [open, setOpen] = useState(false);
  const [times, setTimes] = useState<QuickTime[]>([]);
  const [date, setDate] = useState("");
  const [time, setTime] = useState("09:00");
  // Repeat is the rare choice: folded to one row naming it, opened by a tap (the developer, 2026-11-21).
  const [repeats, setRepeats] = useState(false);
  /** The desktop's calendar or clock, open under the date and time (one at a time). */
  const [calendar, setCalendar] = useState(false);
  const [clock, setClock] = useState(false);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    setRepeats(false);
    setCalendar(false);
    setClock(false);
    api.reminderTimes().then(setTimes, (e) => onError?.(e));
    const held = /^(\d{4}-\d{2}-\d{2}) (\d{1,2}):(\d{2})$/.exec(when ?? "");
    const p = (n: number | string) => String(n).padStart(2, "0");
    if (held) {
      setDate(held[1]);
      setTime(`${p(held[2])}:${held[3]}`);
    } else {
      const tomorrow = new Date();
      tomorrow.setDate(tomorrow.getDate() + 1);
      setDate(`${tomorrow.getFullYear()}-${p(tomorrow.getMonth() + 1)}-${p(tomorrow.getDate())}`);
      setTime("09:00");
    }
    // A click elsewhere or Esc closes it.
    const close = (e: MouseEvent) => !box.current?.contains(e.target as Node) && setOpen(false);
    const esc = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setOpen(false);
      }
    };
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", esc, true);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", esc, true);
    };
  }, [open]);

  const pick = (t: QuickTime) => {
    setOpen(false);
    onPick(t);
  };
  /** The date and time of the fields, picked: in words on the chip, as a quick choice is. */
  const set = (d: string, t: string, close: boolean) => {
    if (!d || !t) return;
    const picked = `${d} ${t}`;
    if (close) setOpen(false);
    api.reminderLabel(picked).then(
      (words) => onPick({ label: `Picked · ${words}`, when: picked }),
      (e) => onError?.(e),
    );
  };
  const colors = { normal: "text-fg", danger: "text-danger", warning: "text-warning", muted: "text-muted" }[tone];

  return (
    <div ref={box} className="relative shrink-0">
      <button
        className={`flex items-center gap-1 rounded-full border border-line px-2.5 py-0.5 text-sm whitespace-nowrap tabular-nums hover:bg-hover ${colors}`}
        title={repeat ? t("Change the time (repeats {repeat})", { repeat: repeatWords(repeat) }) : t("Change the time")}
        onClick={() => setOpen((o) => !o)}
      >
        {label}
        {/* The repeat: its icon, and its words where there is room (the phone has the icon only). */}
        {repeat && (
          <span className="flex items-center gap-1 text-muted" aria-label={t("repeats {repeat}", { repeat: repeatWords(repeat) })}>
            <Repeat size={12} />
            {!isPhone && <span>{repeatWords(repeat).replace(/^every /, "")}</span>}
          </span>
        )}
      </button>
      {open && (
        <div className={`absolute top-full ${menuLeft ? "left-0" : "right-0"} z-30 mt-1 ${isPhone ? "w-72" : "w-64"} rounded-lg border border-line bg-panel p-1 shadow-lg`}>
          {times.map((t) => {
            const [words, at] = t.label.split(" · ");
            return (
              <MenuItem key={t.when} onClick={() => pick(t)}>
                <span>{words}</span>
                <span className="ml-auto text-muted tabular-nums">{at}</span>
              </MenuItem>
            );
          })}
          <div className="mt-1 border-t border-line px-2 pt-2 pb-1">
            <div className="mb-1 text-xs text-muted">{t("Pick a date and time")}</div>
            <div className="flex items-center gap-1">
              {isPhone ? (
              <input
                type="date"
                aria-label={t("Date")}
                value={date}
                onChange={(e) => {
                  setDate(e.target.value);
                  if (isPhone) set(e.target.value, time, false);
                }}
                // Of a set height, the phone's as tall as its other controls (the developer, 2026-11-21: too short, on both).
                className="h-10 min-w-0 flex-1 rounded border border-line bg-bg px-2 text-sm text-fg"
              />
              ) : (
                // The desktop: the day in the app's words, opening a calendar of the app's (Calendar.tsx).
                <button
                  aria-label={t("Date")}
                  aria-expanded={calendar}
                  className={`h-9 min-w-0 flex-1 rounded border bg-bg px-2 text-left text-sm text-fg hover:bg-hover ${calendar ? "border-accent" : "border-line"}`}
                  onClick={() => {
                    setCalendar((c) => !c);
                    setClock(false);
                  }}
                >
                  {dayWords(date)}
                </button>
              )}
{isPhone ? (
                            <input
                type="time"
                aria-label={t("Time")}
                value={time}
                onChange={(e) => {
                  setTime(e.target.value);
                  if (isPhone) set(date, e.target.value, false);
                }}
                className="h-10 w-28 rounded border border-line bg-bg px-2 text-sm text-fg"
              />
              ) : (
                // The desktop: the time in the app's words, opening a clock as the phone's (ClockFace.tsx).
                <button
                  aria-label={t("Time")}
                  aria-expanded={clock}
                  className={`h-9 w-24 rounded border bg-bg px-2 text-left text-sm text-fg tabular-nums hover:bg-hover ${clock ? "border-accent" : "border-line"}`}
                  onClick={() => {
                    setClock((c) => !c);
                    setCalendar(false);
                  }}
                >
                  {timeWords(time)}
                </button>
              )}
            </div>
            {clock && !isPhone && (
              <div className="mt-2">
                <Clock value={time} onPick={setTime} onDone={() => setClock(false)} />
              </div>
            )}
            {calendar && !isPhone && (
              <div className="mt-2">
                <Calendar
                  value={date}
                  onPick={(day) => {
                    setDate(day);
                    setCalendar(false);
                  }}
                />
              </div>
            )}
            {!isPhone && (
              <button
                className="mt-2 w-full rounded bg-accent py-1 text-sm font-semibold text-bg hover:brightness-110 disabled:opacity-50"
                disabled={!date || !time}
                onClick={() => set(date, time, true)}
              >
                {t("Set")}
              </button>
            )}
          </div>
          <div className="mt-1 border-t border-line px-2 pt-1.5 pb-1">
            <button
              className={`flex w-full items-center gap-1 text-xs text-muted hover:text-fg ${isPhone ? "py-1.5" : ""}`}
              aria-expanded={repeats}
              onClick={() => setRepeats((o) => !o)}
            >
              {repeats ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
              {t("Repeat")}
              <span className={repeat ? "text-fg" : ""}>· {repeat ? repeatWords(repeat).replace(/^every /, "") : t("never")}</span>
            </button>
            {repeats && (
            <div className="mt-1 flex flex-wrap gap-1">
              {[null, ...REPEATS].map((r) => (
                <button
                  key={r ?? "never"}
                  className={`rounded-full border px-2 py-0.5 text-xs ${r === repeat ? "border-accent bg-accent/15 text-fg" : "border-line text-muted hover:bg-hover hover:text-fg"}`}
                  aria-pressed={r === repeat}
                  // The menu stays, as for a date or time picked on a phone (the developer, 2026-11-21: only
                  // the repeat closed it); the row folds back, naming the choice.
                  onClick={() => {
                    setRepeats(false);
                    onRepeat(r);
                  }}
                >
                  {r ? repeatWords(r).replace(/^every /, "") : t("never")}
                </button>
              ))}
            </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

function MenuItem({ onClick, children }: { onClick: () => void; children: ReactNode }) {
  return (
    <button className={`flex w-full items-center gap-2 rounded px-2 text-left text-sm text-fg hover:bg-hover ${isPhone ? "py-2.5" : "py-1.5"}`} onClick={onClick}>
      {children}
    </button>
  );
}

/** Where a reminder came from, under its row: the entry, read-only, and Open in the day. */
function ContextPreview({ target, onOpen }: { target: string; onOpen: () => void }) {
  const [preview, setPreview] = useState<LinkPreview | null | undefined>(undefined);
  useEffect(() => {
    api.linkPreview(target).then(setPreview, () => setPreview(null));
  }, [target]);
  const time = target.split("#")[1]?.replace(/^.*T/, "");
  return (
    <div className="mb-2 ml-9 rounded-r-md border-l-2 border-link/50 bg-link/5 px-3 py-2">
      <div className="flex items-baseline gap-2 text-xs text-muted">
        <span>{preview === undefined ? "…" : preview ? `${preview.title}${time ? ` · ${time}` : ""}` : t("Couldn't read that day")}</span>
        {/* An icon, not words (the developer, 2026-11-06): a day's, as the Days tab's and a link to a day's, since it
            opens the log in the app; the "open outside" square read as opening the URL in the log (the developer, 2026-12-05). */}
        <button className="ml-auto rounded p-1 text-link hover:bg-hover" title={t("Open in the day")} aria-label={t("Open in the day")} onClick={onOpen}>
          <NotebookPen size={isPhone ? 18 : 15} />
        </button>
      </div>
      {preview !== undefined && (
        <div className={`mt-1 max-h-64 overflow-y-auto text-sm whitespace-pre-wrap ${preview?.text == null ? "text-muted italic" : ""}`}>
          {preview?.text ?? t("This entry isn't in its day any more.")}
        </div>
      )}
    </div>
  );
}
