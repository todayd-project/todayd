import { Fragment, useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { BellDot, BookOpen, CalendarDays, ChevronDown, FileText, NotebookPen, Pin, Settings, Signpost, X } from "lucide-react";
import { DatePicker, weekOffset, type PickerView, type WeekStart } from "./DatePicker";
import { listTitle, type Day, type JournalInfo, type ReminderList, type Note, type RecentNote, type NotesPane, type Weather } from "./api";
import { NoteList, type NoteStart, newIn } from "./NoteList";
import { isPhone } from "./device";
import { JournalMenu } from "./JournalMenu";
import { LAYER } from "./layers";
import { TodayIcon } from "./weather";
import { locale, t } from "./i18n";

/** The left pane's tabs (REM-1, TOP-9). */
export type PaneTab = "days" | "notes" | "reminders";

/** How many months before today's the unfolded day list shows in full (`RECENT_MONTHS` in `core/src/journal.rs`, which reads those days' files). */
const RECENT_MONTHS = 3;

/** The earliest month (`YYYY-MM`) the unfolded day list shows in full: `RECENT_MONTHS` before `today`'s. */
export function recentMonth(today: string): string {
  const months = Number(today.slice(0, 4)) * 12 + Number(today.slice(5, 7)) - 1 - RECENT_MONTHS;
  return `${String(Math.floor(months / 12)).padStart(4, "0")}-${String((months % 12) + 1).padStart(2, "0")}`;
}

/** The first day of the week of a `YYYY-MM-DD` date, for weeks that start on `weekStart`. */
export function weekOf(date: string, weekStart: WeekStart = "sunday"): string {
  const day = new Date(`${date}T00:00:00Z`);
  day.setUTCDate(day.getUTCDate() - ((day.getUTCDay() - weekOffset(weekStart) + 7) % 7));
  return day.toISOString().slice(0, 10);
}

type Props = {
  journal: JournalInfo;
  today: string;
  /** The first day of the week, from the journal's settings: where the list's week lines fall and the date picker's first column. */
  weekStart: WeekStart;
  activeDate: string | null;
  onOpen: (date: string) => void;
  onOpenSettings: () => void;
  /** Opens search all days, in the list's place. */
  /** Opens another journal this computer knows, by its folder. */
  onSwitch: (path: string) => void;
  /** Forgets a journal this computer knows, after asking (a folder not found). */
  onForget: (path: string) => Promise<void>;
  /** Put the keyboard focus on the open day's row when the list appears. */
  focusOnOpen: boolean;
  /** The list is open; closing it closes the date picker too. */
  shown: boolean;
  /**
   * The read-it-later list, from the pane's top row (the developer, 2026-12-12: not a thing as Days, Notes and
   * Reminders are, "but still useful enough to make it visible and reachable"): opens the Articles page.
   * `toRead` is how many articles wait unread, said beside the icon; nothing at none.
   */
  onArticles?: () => void;
  toRead?: number;
  /** Opens this week's plan (plan.ts), from beside Today; `planOpen` while a plan is the page shown. */
  onPlan?: () => void;
  planOpen?: boolean;
  /** The pane is pinned open; with `onPin`, a pin button by Settings toggles it. None where the pane lies over the page (a phone, a narrow window). */
  pinned?: boolean;
  onPin?: () => void;
  /** The day list folded: its latest `daysShown` days, the rest under a row "Earlier" (the developer, 2026-11-22). Unfolded, or with no `onFold`, every day. */
  daysFolded?: boolean;
  daysShown?: number;
  /** The sky over the city set in settings: Today's icon. None: the sun. */
  weather?: Weather | null;
  /** Folds or unfolds the day list; the choice is kept (a preference). */
  onFold?: () => void;
  /**
   * The months (`YYYY-MM`) whose fold was changed by hand. Unfolded, the list
   * shows this month and the `RECENT_MONTHS` before it in full, each earlier
   * month as a folded heading with its count, so a journal of years stays
   * short; a click on any month's name folds or unfolds it. With no
   * `onToggleMonth`, every month is open.
   */
  monthsToggled?: Set<string>;
  onToggleMonth?: (month: string) => void;
  /** The tab shown (REM-1, TOP-9): the days, the notes or the reminder lists. */
  tab: PaneTab;
  onTab: (tab: PaneTab) => void;
  /** The notes (topics epic), with the one open in the main view. */
  notes: Note[];
  /** The indexes and Unsorted, and the indexes drilled into (note indexes). */
  notesPane: NotesPane;
  noteTrail: string[];
  onNoteTrail: (trail: string[]) => void;
  onNotesChanged: () => void;
  /** Opens the graph of notes. */
  onNoteGraph?: () => void;
  /** The Notes pane's Recent list (epic proposals), and its fold, kept by the app. */
  recentNotes?: RecentNote[];
  recentFolded?: boolean;
  onFoldRecent?: () => void;
  activeNote: string | null;
  onOpenNote: (name: string) => void;
  /** An archived note deleted from its row in the pane, after asking. */
  onDeleteNote?: (name: string, title: string) => void;
  onNoteCreated: (name: string, from: NoteStart | null) => void;
  /** Moves an active note up or down in the Notes tab. */
  onMoveNote?: (index: string, name: string, to: number) => void;
  /** "Start a note from this" on a log: the Notes tab's box opens with it. */
  noteStart?: NoteStart | null;
  /** The new-note box closed: `noteStart` is spent. */
  onNoteStartDone?: () => void;
  onError: (e: unknown) => void;
  /** The reminder lists, with their counts. */
  lists: ReminderList[];
  /** The agent's name, for its jobs list ("Iris's jobs"). */
  agentName?: string;
  /** The list open in the main view, if one is. */
  activeList: string | null;
  onOpenList: (name: string) => void;
};

/** The browse sidebar: today pinned on top, then earlier days by month. */
export function DayList({ journal, today, weekStart, activeDate, onOpen, onOpenSettings, onSwitch, onForget, focusOnOpen, shown, pinned, onPin, onArticles, toRead = 0, onPlan, planOpen, daysFolded, daysShown = 21, weather, onFold, monthsToggled, onToggleMonth, tab, onTab, lists, agentName, activeList, onOpenList, notes, notesPane, noteTrail, onNoteTrail, onNotesChanged, onNoteGraph, recentNotes = [], recentFolded, onFoldRecent, activeNote, onOpenNote, onDeleteNote, onNoteCreated, onMoveNote, noteStart, onNoteStartDone, onError }: Props) {
  // The tab counts today's reminders due within the hour or past, not earlier days' (the developer, 2026-11-06).
  const soon = lists.reduce((n, l) => n + l.soon, 0);
  const late = lists.reduce((n, l) => n + l.late, 0);
  // Today has its own pinned row, whether or not its file exists yet.
  const others = journal.days.filter((day) => day.date !== today);
  // Folded, the list ends after its latest days: most of what I open is
  // there, and the rest was clutter (the developer, 2026-11-22). The open
  // day, when it is an earlier one (the date picker, a search, a step back),
  // keeps a row of its own above the fold's, so the pane says where I am.
  const foldable = !!onFold && others.length > daysShown;
  const latestOnly = foldable && !!daysFolded;
  const listed = latestOnly ? others.slice(0, daysShown) : others;
  const beyond = latestOnly ? others.slice(daysShown).find((day) => day.date === activeDate) : undefined;
  // Unfolded, by month: the recent ones open, the earlier ones folded,
  // unless changed by hand.
  const recent = recentMonth(today);
  const monthOpen = (month: string) => !onToggleMonth || month >= recent !== (monthsToggled?.has(month) ?? false);
  const groups: { month: string; days: Day[] }[] = [];
  for (const day of listed) {
    const month = day.date.slice(0, 7);
    if (groups[groups.length - 1]?.month === month) groups[groups.length - 1].days.push(day);
    else groups.push({ month, days: [day] });
  }
  // An earlier day opened (the date picker, a search, a step back): its
  // month unfolds, so the pane says where I am. Only as the day opens: the
  // month can be folded again.
  useEffect(() => {
    const month = activeDate && activeDate !== today && others.some((day) => day.date === activeDate) ? activeDate.slice(0, 7) : null;
    if (month && !latestOnly && !monthOpen(month)) onToggleMonth?.(month);
  }, [activeDate, latestOnly]);
  // The date picker, at the open day's year: a way to a past day, seldom wanted, so it sits by "Earlier" at the list's
  // end and the plan has its place by Today (the developer, 2026-12-27). On a computer its box is ready for a typed
  // date (no keyboard coming up, as on a phone).
  const goToDate = (
    <button
      data-go-to-date
      title={t("Go to a date")}
      className={`shrink-0 rounded-full text-muted hover:bg-accent/12 hover:text-fg ${isPhone ? "p-2" : "p-1.5"}`}
      onClick={() => setPicker({ view: { year: Number((activeDate || today).slice(0, 4)), month: null }, typing: !isPhone })}
    >
      <CalendarDays size={isPhone ? 20 : 15} />
    </button>
  );
  const foldRow = foldable && (
    <div className="mt-1.5 flex items-center gap-1">
    <button
      data-fold
      title={daysFolded ? t("Show earlier days") : t("Show the latest {n} days only", { n: daysShown })}
      // A faint pill and the text's own colour, dimmed: as muted small text it
      // read as a note, not a button (the developer's screenshot, 2026-11-23).
      className="flex h-7 min-w-0 flex-1 items-center gap-1.5 rounded-full bg-fg/6 px-2.5 text-left text-[0.8125rem] font-medium text-fg/75 hover:bg-accent/12 hover:text-fg"
      onClick={onFold}
    >
      <ChevronDown size={14} className={`shrink-0 ${daysFolded ? "" : "rotate-180"}`} />
      {daysFolded ? (others.length - daysShown === 1 ? t("Earlier · 1 day") : t("Earlier · {n} days", { n: others.length - daysShown })) : t("Fewer days")}
    </button>
    {goToDate}
    </div>
  );
  // A month's name in the accent colour. With the list unfolded it folds
  // and unfolds its month (its chevron), a folded one saying how many days
  // it holds; an open one is kept at the top while its days scroll by. In
  // the latest days it is a heading only. (Until 2026-11-22 a tap on it
  // opened the date picker, which the calendar by Today now does.)
  const monthHeading = (name: string, month: string, count: number) => {
    const open = latestOnly || monthOpen(month);
    const look = `flex w-full items-center gap-1 bg-panel px-2 pb-1 text-left text-xs font-semibold tracking-wide text-accent uppercase ${open ? "sticky top-0 z-10 pt-4" : "pt-2 opacity-80"}`;
    // A thin accent line out to the edge: the month reads as a heading.
    const line = <span className="ml-1 h-px flex-1 bg-accent/30" />;
    if (latestOnly || !onToggleMonth) {
      return (
        <div data-month className={look}>
          {name}
          {line}
        </div>
      );
    }
    return (
      <button data-month aria-expanded={open} title={open ? t("Fold this month") : t("Unfold this month")} className={`${look} hover:opacity-100`} onClick={() => onToggleMonth(month)}>
        <ChevronDown size={12} className={`shrink-0 ${open ? "" : "-rotate-90"}`} />
        {name}
        {!open && <span className="font-normal tracking-normal text-muted normal-case tabular-nums">· {count}</span>}
        {line}
      </button>
    );
  };
  const dayRow = (day: Day) => (
    <Row
      active={activeDate === day.date}
      onHover={!isPhone && day.has_log && day.summary ? (row) => hover(row ? day : null, row ?? undefined) : undefined}
      onClick={() => {
        setHeld(null);
        hover(null);
        onOpen(day.date);
      }}
      onHold={day.has_log && day.summary ? () => setHeld(day.date) : undefined}
    >
      {/* A day of only the template's sections is muted: still there, but quiet. */}
      <span className={`w-16 shrink-0 whitespace-nowrap tabular-nums ${day.has_log ? "font-medium text-fg" : ""}`}>{day.label}</span>
      {/* The day's words are muted, so the dates lead down the list (the developer, 2026-12-28: too much to read in the pane). A day not read yet (its month just unfolded): its words come with the next refresh. */}
      <span className={`truncate ${day.has_log ? "text-muted" : "italic opacity-70"}`}>{dayWords(day)}</span>
    </Row>
  );
  const rows = useRef<HTMLDivElement>(null);
  // The date picker, in the rows' place (a month's name opens it).
  const [picker, setPicker] = useState<{ view: PickerView; typing: boolean } | null>(null);
  // The day whose summary shows under its row: held on a phone, which has no hover.
  const [held, setHeld] = useState<string | null>(null);
  // The day whose summary card floats beside its row, hovered on the desktop.
  const [hovered, setHovered] = useState<{ day: Day; top: number; left: number } | null>(null);
  const hoverTimer = useRef(0);
  useEffect(() => () => window.clearTimeout(hoverTimer.current), []);
  const hover = (day: Day | null, row?: HTMLElement) => {
    window.clearTimeout(hoverTimer.current);
    if (!day || !row) return setHovered(null);
    hoverTimer.current = window.setTimeout(() => {
      const box = row.getBoundingClientRect();
      // Beside the row, kept inside the window.
      setHovered({ day, left: box.right + 10, top: Math.max(8, Math.min(box.top - 6, window.innerHeight - 170)) });
    }, HOVER_MS);
  };

  // Closing the list puts away the date picker and any summary card: the
  // list stays mounted while hidden, and the floating card, fixed to the
  // window, is not clipped by the list's zero width.
  useEffect(() => {
    if (shown) return;
    setPicker(null);
    setHeld(null);
    hover(null);
  }, [shown]);

  // The open day's row is kept in view: after a pick in the date picker, and
  // as a day opens from elsewhere. Scrolled by hand, since
  // `scrollIntoView` would also scroll the sliding panel around the list.
  useEffect(() => {
    const el = rows.current;
    const row = el?.querySelector<HTMLElement>("[data-active]");
    if (!el || !row) return;
    const top = row.offsetTop;
    if (top < el.scrollTop + 40 || top + row.offsetHeight > el.scrollTop + el.clientHeight) {
      el.scrollTop = top - el.clientHeight / 3;
    }
  }, [activeDate, picker]);

  // The list stays mounted while hidden, so this runs each time it is opened
  // from the keyboard. A row the user just clicked keeps the focus.
  useEffect(() => {
    const el = rows.current;
    // A phone has no arrow keys to move it with.
    if (isPhone || !focusOnOpen || !el || el.contains(document.activeElement)) return;
    // No scrolling: the list is still sliding open from zero width here.
    const row = el.querySelector<HTMLElement>("[data-active]") ?? el.querySelector<HTMLElement>("[data-row]");
    row?.focus({ preventScroll: true });
  }, [focusOnOpen]);

  // Up and Down move the focus between days; Enter (a button's own
  // behaviour) opens the focused day.
  function onKeyDown(e: KeyboardEvent) {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const all = [...rows.current!.querySelectorAll<HTMLElement>("[data-row]")];
    const i = all.indexOf(document.activeElement as HTMLElement);
    const next = i < 0 ? 0 : i + (e.key === "ArrowDown" ? 1 : -1);
    all[Math.min(all.length - 1, Math.max(0, next))]?.focus();
  }

  // On the desktop the tabs are at the pane's top, by what they list (the
  // developer, 2026-11-22: from the tabs at the bottom to Today or a note
  // at the top was the window's height, each switch); a phone keeps them at
  // the bottom, under the thumb.
  const tabs = <PaneTabs tab={tab} onTab={onTab} today={soon} overdue={late > 0} toCheck={recentNotes.filter((r) => newIn(r) > 0).length} />;
  return (
    // Over the note on a narrow screen it is a sheet with a shadow (App.tsx), so no line at its edge.
    <aside className={`flex w-64 text-[0.8125rem] shrink-0 flex-col border-r border-line bg-panel max-sm:border-r-0 max-sm:w-[min(19rem,calc(100vw-3.5rem))]`}>
      {/* Taller on a phone, with larger buttons for a finger. */}
      <div className={`relative flex shrink-0 items-center gap-1 border-b border-line px-2 text-muted ${isPhone ? "h-14" : "h-10"}`}>
        <JournalName journal={journal} onSwitch={onSwitch} onForget={onForget} />
        {onArticles && (
          // The icon an article's link has. Its number is plain and muted: the red badge is a reminder come due, and nothing unread is that.
          <button
            data-pane-articles
            title={toRead > 0 ? t("Articles: {n} to read", { n: toRead }) : t("Articles")}
            aria-label={toRead > 0 ? t("Articles, {n} to read", { n: toRead }) : t("Articles")}
            className={`flex items-center gap-1 rounded-full hover:bg-accent/12 hover:text-fg ${isPhone ? "p-2" : "p-1"}`}
            onClick={onArticles}
          >
            <BookOpen size={isPhone ? 22 : 16} />
            {toRead > 0 && <span className="text-xs tabular-nums">{toRead}</span>}
          </button>
        )}
        {onPin && (
          // Pinned, the pin is lit and the pane stays; a click unpins it, and it hides by itself again.
          <button
            title={pinned ? t("Unpin: let the pane hide by itself") : t("Pin: keep the pane open")}
            aria-pressed={pinned}
            className="rounded-full p-1 hover:bg-accent/12 hover:text-fg"
            onClick={onPin}
          >
            <Pin size={16} className={pinned ? "fill-current" : ""} />
          </button>
        )}
        <button
          title={t("Settings")}
          className={`rounded-full hover:bg-accent/12 hover:text-fg ${isPhone ? "p-2" : "p-1"}`}
          onClick={onOpenSettings}
        >
          <Settings size={isPhone ? 22 : 16} />
        </button>
      </div>
      {!isPhone && tabs}
      {tab === "notes" ? (
        <NoteList recent={recentNotes} recentFolded={recentFolded} onFoldRecent={onFoldRecent} notes={notes} pane={notesPane} trail={noteTrail} onTrail={onNoteTrail} onChanged={onNotesChanged} onGraph={onNoteGraph} active={activeNote} onOpen={onOpenNote} onDelete={onDeleteNote} onCreated={onNoteCreated} onError={onError} start={noteStart} onStartDone={onNoteStartDone} onMove={onMoveNote} />
      ) : tab === "reminders" ? (
        <div className="relative min-h-0 flex-1 overflow-y-auto p-1.5" onKeyDown={onKeyDown} ref={rows}>
          {lists.map((list) => (
            <Row key={list.name} active={activeList === list.name} onClick={() => onOpenList(list.name)}>
              <span className="truncate text-fg">{listTitle(list.name, agentName)}</span>
              {/* Those due today in the accent (red with some past their time); else the open ones, muted. */}
              <span className={`ml-auto shrink-0 tabular-nums ${list.today ? `font-semibold ${list.due ? "text-danger" : "text-accent"}` : ""}`}>
                {list.today ? t("{n} today", { n: list.today }) : list.open || ""}
              </span>
            </Row>
          ))}
        </div>
      ) : picker ? (
        <DatePicker
          days={journal.days}
          today={today}
          weekStart={weekStart}
          activeDate={activeDate}
          start={picker.view}
          typing={picker.typing}
          onPick={(date) => {
            setPicker(null);
            onOpen(date);
          }}
          onClose={() => setPicker(null)}
        />
      ) : (
        <>
        {/* On the desktop the tabs are right above: more room over Today, which sat tight under their line (the developer, 2026-11-22). */}
        <div ref={rows} className={`relative min-h-0 flex-1 overflow-y-auto p-1.5 ${isPhone ? "" : "pt-3"}`} onKeyDown={onKeyDown}
          onScroll={() => hover(null)}
        >
          <div className="flex items-center gap-1">
            <Row tall active={activeDate === today} onClick={() => onOpen(today)}>
              <TodayIcon weather={weather} size={TODAY_ICON} />
              <span className="font-semibold text-fg">{t("Today")}</span>
            </Row>
{/* The week's plan, by Today: what is ahead beside what is now. */}
            {onPlan && (
              <button
                data-plan
                title={t("Plan the week")}
                aria-pressed={!!planOpen}
                aria-label={t("Plan the week")}
                // As tall as Today beside it (`field-h`; the developer, 2026-12-28). Wide, the icon alone in it: a small round one at the pane's edge was hard to hit beside the long Today, and a word is not wanted (the developer, 2026-12-27).
                className={`grid shrink-0 place-items-center rounded-lg hover:bg-accent/12 hover:text-fg ${planOpen ? "bg-accent/12 text-accent" : "text-muted"} field-h ${isPhone ? "px-7" : "px-6"}`}
                onClick={onPlan}
              >
                <Signpost size={TODAY_ICON} />
              </button>
            )}
          </div>
          {groups.map((group) => (
            // A Fragment groups elements without adding a DOM node; it is spelled
            // out (instead of `<>`) because list items need a `key`.
            <Fragment key={group.month}>
              {monthHeading(group.days[0].month, group.month, group.days.length)}
              {(latestOnly || monthOpen(group.month)) &&
                group.days.map((day, i) => (
                  <Fragment key={day.date}>
                    {/* Within a month a thin line divides the weeks (from the journal's week start). */}
                    {i > 0 && weekOf(day.date, weekStart) !== weekOf(group.days[i - 1].date, weekStart) && <div data-week className="mx-2 my-2.5 h-px bg-(--color-week-line)" />}
                    {/* The day's summary (the developer's wish, 2026-11-06): its tooltip
                        on hover, and under its row when held on a phone. */}
                    {dayRow(day)}
                    {held === day.date && day.summary && (
                      <div className="px-1 pt-1 pb-2">
                        <SummaryCard day={day} onClose={() => setHeld(null)} />
                      </div>
                    )}
                  </Fragment>
                ))}
            </Fragment>
          ))}
          {beyond && (
            <>
              {/* Under its month's name when that isn't the one above, so "Thu 5" says of which month. */}
              {beyond.month !== listed[listed.length - 1]?.month ? monthHeading(beyond.month, beyond.date.slice(0, 7), 1) : <div data-week className="mx-2 my-2.5 h-px bg-(--color-week-line)" />}
              {dayRow(beyond)}
            </>
          )}
          {/* Folded, the fold's row ends the list. */}
          {latestOnly && foldRow}
          {/* A short list has no fold: the date picker ends it alone. */}
          {!foldable && others.length > 0 && <div className="mt-1.5 flex justify-end">{goToDate}</div>}
          {others.length === 0 && <p className="px-2 pt-4 text-muted">{t("No earlier days yet.")}</p>}
          {hovered && (
            <div className={`pointer-events-none fixed ${LAYER.top} w-[300px]`} style={{ left: hovered.left, top: hovered.top }}>
              <SummaryCard day={hovered.day} floating />
            </div>
          )}
        </div>
        {/* Unfolded, the way back stays at the pane's bottom, the list
            scrolling above it: in the list, after four months of rows, it
            wasn't to be found (the developer, 2026-11-22). */}
        {foldable && !latestOnly && <div className="shrink-0 border-t border-line px-1.5 pb-1.5">{foldRow}</div>}
        </>
      )}
      {isPhone && tabs}
    </aside>
  );
}

/**
 * The left pane's three tabs, at its bottom (REM-1, TOP-9): Days, Notes
 * and Reminders, each an icon over a small word, as Android's bottom
 * navigation has them: three words beside their icons don't fit the 256px
 * pane (the developer, 2026-11-07). The reminders' tab has a count of
 * today's open reminders due within the next hour or already past (red
 * when some are past) at its icon's corner, hidden at none.
 */
/**
 * The pane's tabs. Reminders counts those due now or soon; Notes counts the
 * notes of Recent with logs in their New, the rows that say "2 new" there
 * (`newIn`): one number for the tab and the list under it.
 */
function PaneTabs({ tab, onTab, today, overdue, toCheck }: { tab: PaneTab; onTab: (tab: PaneTab) => void; today: number; overdue: boolean; toCheck: number }) {
  const item = (id: PaneTab, label: string, icon: ReactNode, count = 0, counted = "", urgent = false) => (
    <button
      role="tab"
      aria-selected={tab === id}
      // A phone: the icon over its word, a bar for the thumb. The desktop: one short line, the icon beside its word, the whole tab the pill.
      className={`group flex items-center justify-center ${
        isPhone ? "h-16 flex-1 flex-col gap-0.5 text-[0.8125rem]" : `h-7 min-w-0 flex-auto gap-1 rounded-full px-1.5 text-[0.8125rem] ${tab === id ? "bg-accent/20" : "hover:bg-accent/12"}`
      } ${tab === id ? "font-semibold text-fg" : "text-muted hover:text-fg"}`}
      onClick={() => onTab(id)}
    >
      {/* A phone: the chosen tab's icon on an accent pill, as Android's bottom bar has it. */}
      <span
        className={`relative flex justify-center ${
          isPhone ? `rounded-full px-4 py-0.5 ${tab === id ? "bg-accent/20 text-accent" : "group-hover:bg-accent/12"}` : tab === id ? "text-accent" : ""
        }`}
      >
        {icon}
        {isPhone && count > 0 && (
          <span
            aria-label={counted}
            className={`absolute rounded-full px-1 font-semibold text-bg tabular-nums ${
              isPhone ? "-top-1 left-7 min-w-[1.1rem] text-[0.625rem] leading-4" : "-top-1.5 left-2 min-w-[0.9rem] text-[0.5625rem] leading-[0.9rem]"
            } ${urgent ? "bg-danger" : "bg-accent"}`}
          >
            {count}
          </span>
        )}
      </span>
      {label}
      {/* A computer: the count after the word, a plain number in the accent (red when some are past). At the
          icon's corner it lay over the word's first letters and read as a glitch (2026-12-25); a phone, whose
          icon stands over its word, keeps it there. */}
      {!isPhone && count > 0 && (
        <span aria-label={counted} className={`-ml-0.5 text-xs font-semibold tabular-nums ${urgent ? "text-danger" : "text-accent"}`}>
          {count}
        </span>
      )}
    </button>
  );
  return (
    // In the page's colour, not the list's, so the tabs read apart from the days.
    <div role="tablist" className={`flex shrink-0 border-line bg-bg ${isPhone ? "gap-1" : "gap-0.5"} ${isPhone ? "border-t p-1.5" : "border-b px-1 py-1"}`}>
      {item("days", t("Days"), <NotebookPen size={isPhone ? 24 : 15} />)}
      {item("notes", t("Notes"), <FileText size={isPhone ? 24 : 15} />, toCheck, toCheck === 1 ? t("1 note with new logs") : t("{n} notes with new logs", { n: toCheck }))}
      {item("reminders", t("Reminders"), <BellDot size={isPhone ? 24 : 15} />, today, t("{n} due now or soon", { n: today }), overdue)}
    </div>
  );
}

/**
 * A day's words in its row: its two words, else its first line; "no log"
 * for a day of only the template's sections; "…" for a day not read yet. With
 * the journal's day summaries off, Rust's `stats` in their place: the day's
 * counts, or a few words of its own for a day with no log. Exported for checks.
 */
export function dayWords(day: Day): string {
  if (day.detailed === false) return "…";
  return day.stats || (day.has_log ? day.subtitle || day.preview : t("no log"));
}

/** How long a touch rests on a row before it counts as held: 500 ms felt long (the developer, 2026-11-06). */
const HOLD_MS = 350;
/** How long the pointer rests on a row before its summary shows: moving down the list shows none. */
const HOVER_MS = 350;

/**
 * A day's summary as a small card (the developer, 2026-11-06: livelier
 * than a tooltip): its date in the accent, its two words in the serif
 * italic of the day's title, and the summary at reading size, with an
 * accent bar at its left. Beside the row on hover, under it when held.
 */
function SummaryCard({ day, floating = false, onClose }: { day: Day; floating?: boolean; onClose?: () => void }) {
  const [y, m, d] = day.date.split("-").map(Number);
  const date = new Date(y, m - 1, d).toLocaleDateString(locale(), { weekday: "long", month: "long", day: "numeric" });
  // In at its start state (invisible), then to its end state a frame later,
  // which the transition fades (index.css, `.summary-card`).
  const [shown, setShown] = useState(false);
  useEffect(() => {
    let frame = requestAnimationFrame(() => (frame = requestAnimationFrame(() => setShown(true))));
    return () => cancelAnimationFrame(frame);
  }, []);
  return (
    // Held on a phone: its × alone puts it away (the developer, 2026-11-06:
    // a tap on it, or a scroll, was too easy to do by chance).
    <div
      data-summary
      className={`summary-card ${shown ? "shown" : ""} relative rounded-xl border border-line border-l-[3px] border-l-accent bg-panel px-3.5 py-3 ${floating ? "shadow-xl shadow-black/30" : ""}`}
    >
      {onClose && (
        <button
          aria-label={t("Close the summary")}
          className="absolute top-1.5 right-1.5 rounded-full p-1.5 text-muted hover:bg-hover hover:text-fg"
          onClick={(e) => {
            e.stopPropagation();
            onClose();
          }}
        >
          <X size={16} />
        </button>
      )}
      <div className="pr-6 text-[0.6875rem] font-semibold tracking-wide text-accent uppercase">{date}</div>
      {day.subtitle && (
        <div className="mt-0.5 font-serif text-[1.0625rem] leading-snug text-fg italic" data-summary-title>
          {day.subtitle}
        </div>
      )}
      <p className="mt-1.5 text-[0.84375rem] leading-relaxed text-fg/85" data-summary-text>
        {day.summary}
      </p>
    </div>
  );
}

/** The size of Today's weather icon and of the plan's signpost beside it: one number, so the two are as large (the developer, 2026-12-28: they were 19 and 15). */
const TODAY_ICON = isPhone ? 21 : 19;

function Row(props: { active: boolean; /** Today's: as tall as the search field (`field-h`, index.css). */ tall?: boolean; onClick: () => void; onHold?: () => void; onHover?: (row: HTMLElement | null) => void; children: ReactNode }) {
  // A touch held on the row: `onHold`, and the tap that ends it opens nothing.
  const hold = useRef<{ timer: number; x: number; y: number; done: boolean } | null>(null);
  const cancel = () => {
    if (hold.current && !hold.current.done) window.clearTimeout(hold.current.timer);
    if (hold.current && !hold.current.done) hold.current = null;
  };
  return (
    <button
      data-row
      data-active={props.active || undefined}
      onMouseEnter={props.onHover ? (e) => props.onHover?.(e.currentTarget) : undefined}
      onMouseLeave={props.onHover ? () => props.onHover?.(null) : undefined}
      // The open one on an accent pill, plain to see (the developer, 2026-11-08,
      // after Keep's menu). A little taller on a phone, for a finger.
      className={`flex w-full items-center gap-2 rounded-full px-2 text-left text-muted outline-none focus-visible:ring-1 focus-visible:ring-accent row-h ${props.tall ? "field-h" : ""} ${
        // Hover a lighter tint of the same: the pane's grey hover hardly showed (the developer, 2026-11-08).
        props.active ? "bg-accent/20" : "hover:bg-accent/12"
      }`}
      onPointerDown={(e) => {
        // Each press starts afresh: a hold whose tap never came swallows no other.
        cancel();
        hold.current = null;
        if (e.pointerType !== "touch" || !props.onHold) return;
        const onHold = props.onHold;
        const state = { timer: 0, x: e.clientX, y: e.clientY, done: false };
        state.timer = window.setTimeout(() => {
          state.done = true;
          onHold();
        }, HOLD_MS);
        hold.current = state;
      }}
      onPointerMove={(e) => {
        // A scroll, not a hold.
        if (hold.current && Math.hypot(e.clientX - hold.current.x, e.clientY - hold.current.y) > 10) cancel();
      }}
      onPointerUp={cancel}
      onPointerCancel={cancel}
      // Android's own long-press menu would cover the summary.
      onContextMenu={(e) => props.onHold && e.preventDefault()}
      onClick={() => {
        if (hold.current?.done) {
          hold.current = null;
          return;
        }
        props.onClick();
      }}
    >
      {props.children}
    </button>
  );
}

/**
 * The open journal's name. With several journals it opens the menu of them
 * (`JournalMenu`, shared with settings), each marked local only or with its
 * pod; with one, it is only the name (the UI stays out of the way).
 */
function JournalName({ journal, onSwitch, onForget }: Pick<Props, "journal" | "onSwitch" | "onForget">) {
  const name = (
    <span className={`truncate font-semibold text-fg ${isPhone ? "text-lg" : ""}`}>
      {journal.name}
    </span>
  );
  return (
    <div className="flex min-w-0 flex-1 px-1">
      <JournalMenu
        root={journal.root}
        label={name}
        onSwitch={onSwitch}
        onRemove={onForget}
        // Known before writing in it (the developer, 2026-12-25: two journals of one name, and no telling which was the pod's).
        kind={isPhone}
        buttonClassName="-mx-1"
        menuClassName={`absolute right-2 left-2 ${isPhone ? "top-13" : "top-9"}`}
      />
    </div>
  );
}

