import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { LOCAL_AGENT_CHANGED, LocalAgentNudge, LocalAgentOffer } from "./LocalAgent";
import { setAssistantOffered } from "./emptyday";
import { shortTitle } from "./daytitle";
import { Starting } from "./Starting";
import { createPortal } from "react-dom";
import { Text, Transaction } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { listen } from "@tauri-apps/api/event";
import { onBackButtonPress } from "@tauri-apps/api/app";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { roomWord, usePodRoom } from "./PodRoom";
import { ArrowLeft, ArrowRight, ArrowUp, Check, ChevronDown, CloudAlert, CloudOff, ChevronUp, KeyRound, LoaderCircle, Menu, StickyNote, X } from "lucide-react";
import {
  api,
  isApiError,
  onPodLink,
  onPodSynced,
  onDayMade,
  onWrittenHere,
  type Away,
  type PodLink,
  type JournalInfo,
  type Joined,
  type KnownJournal,
  type PodJournal,
  type PodStatus,
  type FileText,
  type PlanWeek,
  type SearchResult,
  type NoteFound,
  type FactFound,
  type PlanFound,
  type ReminderFound,
  type DayLink,
  type OpenedDay,
  type Settings as JournalSettings,
  type TemplateProblem,
  type AgentInfo,
  type LocalAgentOffer as LocalAgentOfferInfo,
  type ReminderList,
  type Logged,
  type MergeHow,
  type Note, type RecentNote, type NoteLinks as NoteLinksData,
  type NoteMeta,
  type NotePlans,
  type NotesPane,
  listPath,
  listTitle,
  JOBS,
  type JustDue,
  type MemoryRoom,
  type Prefs,
} from "./api";
import { isIOS, isNarrow, isPhone, swipedBack, swipedLeft, type Point } from "./device";
import { DayList, type PaneTab } from "./DayList";
import { PaneButtons, type Corner } from "./PaneButtons";
import { NoteHistory } from "./NoteHistory";
import { NoteGraph, trailTo } from "./NoteGraph";
import { localToday, noteTimes } from "./notetimes";
import { NoteFiled, NoteMore, NoteMerged, NoteNew, NoteTitle, firstNoteShown, noteColor, type NoteStart } from "./NoteList";
import { DELETE_ENDS_LINK, NoteShare, beforeArchive, isSharedNote, refreshSharedNotes } from "./NoteShare";
import { NoteFootLine, NoteLinkList, deleteMessage, footParts, type FootList } from "./NoteLinks";
import { NoteMenu, type NoteMenuAt } from "./NoteMenu";
import { NoteDoc } from "./NoteDoc";
import { FLOW, scrollerOf, topLine } from "./flow";
import type { EntryRouting, NoteDot } from "./entries";
import { ReaderLayer, refreshKept, type Reading } from "./Reader";
import { ARTICLES_CHANGED, READ_HERE_EVENT, readableAt, readHere } from "./articles";
import { planFile, planOfFile } from "./plan";
import { PlanHeader, PlanJump } from "./PlanHeader";
import { FACTS_FILE, fileKey, journalFileOf, roomLine, skillFile, skillOfFile, takesSuggestions, type JournalFile, type MemoryFile } from "./memory";
import { Welcome, type WelcomeStep } from "./Welcome";
import { firstWaits, putUpWaiting, waitForPod } from "./firstjournal";
import { Editor, loadConflicts } from "./Editor";
import { pickImages, pickPhotos } from "./images";
import { EditBar } from "./EditBar";
import { addAddendum, closeThread, dropEmptyPost, entryHere, minutesLeft, openThreadEntry, showNoteThreadAt, showThreadAt, showThreadOf, startEntry, startNewEntry } from "./entries";
import { addReminder } from "./reminders";
import { addSharedEntry, addSharedFiles, type Share, shareBody, todaysEditor } from "./share";
import { ReminderView } from "./ReminderView";
import { ReminderPopups, takeNew, withNew } from "./ReminderPopup";
import { barColor, usePrefs } from "./prefs";
import { useWeather } from "./weather";
import { copyText, noteLink } from "./copylink";
import { commentQuote, commentWith, quoteOnDay, selectionPoint } from "./comment";
import { type Passage, splitPassage, withPassage } from "./passage";
import { dayWords } from "./Calendar";
import { installImageMenu } from "./viewer";
import { sectionSpans } from "./sections";
import { ask, Dialogs } from "./dialog";
import { Help } from "./Help";
import { Settings, type SettingsSection } from "./Settings";
import { UpdateLine, updateShows, useUpdate, type UpdateActions } from "./Update";
import { indicator, useUnfinished, Workflows } from "./Workflows";
import { openTarget } from "./links";
import { AgentNameBanner } from "./Agent";
import { Arrived } from "./Arrived";
import { askText, Search, SearchField } from "./Search";
import { clearSearchMarks, reveal, revealLine } from "./searchmarks";
import { showProblems } from "./templates";
import { awayWords, isOffline, setOnline, useOnline, whenOnline } from "./online";
import { mergeSeen, offersUndo } from "./mergeseen";
import { setWayToPod } from "./send";
import { msg, t, tc } from "./i18n";

const AUTOSAVE_DELAY_MS = 800;
/** How long the chip of a quote posted on today stays: time to see it and to press it, gone before it is in the way. */
const POSTED_STAYS_MS = 6000;
/** How often Rust is asked what day it is, to notice midnight passing. */
const TODAY_POLL_MS = 30_000;
/** How long a press to today waits for a day still being made before the page is up without it: a pod that answers at once shows no empty page. */
const PAGE_WAIT_MS = 400;
/** The same at the app's start, whose drawing is up meanwhile, and for something shared, which goes in once. */
const START_WAIT_MS = 10_000;
/** How long the day list stays open once the user starts using the note. */
const LIST_LINGER_MS = 3000;

/** What the editor shows: a day, or a daily template (`template` set, `date` empty). */
type OpenDay = {
  /** Changes every time a day is (re)loaded; used as the Editor's `key`. */
  id: number;
  date: string;
  title: string;
  file: FileText;
  noRefresh: string[];
  /** Today is still being made (api.ts, `OpenedDay.coming`): the page is up, its sections and other devices' logs to come. */
  coming?: boolean;
  /** What an emptied section starts again with, by section id (a day only). */
  starts?: Record<string, string>;
  /** The template's name, when a template is open. */
  template?: string;
  /** For a template: the problems found by the latest check. */
  problems?: TemplateProblem[];
  /** The reminder list's name, when a list is open (REM-2). */
  list?: string;
  /** The agent's memory file's name, when one is open (MEM-4). */
  memory?: string;
  /** The week, when the memory file open is its plan (plan.ts). */
  plan?: PlanWeek;
  /** The note's name, when its document is open (topics epic), with its front matter's fields. */
  note?: string;
  noteMeta?: NoteMeta;
  /** The logs waiting in the note's New. */
  noteNew?: Logged[];
  /** The note's chat is open, not its document (TOP-5). */
  chat?: boolean;
};

/** A note's threads' key (docs/epics/note-threads.md): their file without `.md`, standing for a day's date in the editor and the answers. */
const threadsKey = (note: string) => `notes/${note}/threads`;

/** What each memory file is, under its title (MEM-4), after the agent's name. */
const MEMORY_ABOUT: Record<string, string> = {
  "About me": msg("{name} keeps here who you are and how you like things. Change or delete any line: what you delete, it forgets."),
  Memories: msg("{name} keeps here what has happened and is coming. Change or delete any line: what you delete, it forgets."),
};

/** `held`: a template with problems, not saved until they are fixed. */
type SaveStatus = "saved" | "dirty" | "saving" | "conflict" | "error" | "held";

/**
 * The ways back from the page open (`backTo` with `backKind` and `dayBack`,
 * and `threadBack`), kept when a link is followed and put back when I come
 * back, so each page I pass through keeps its own (the developer,
 * 2026-11-22: back to a day lost that day's way back).
 */
type Ways = { backTo: string | null; kind: "list" | "note" | "day"; day: DayBack | null; thread: ThreadBack | null };
/** Where a day opened from a link in a day was followed from. */
type DayBack = { link: DayLink; thread: boolean; at: number | null; prior: Ways };
/** Where a note opened by a link was followed from: a note's chat, or a day (its thread, my place). */
type ThreadBack = { note: string; to: ({ chat: string } | { link: DayLink; thread: boolean; at?: number }) & { prior?: Ways } };

export default function App() {
  const [journal, setJournal] = useState<JournalInfo | null>(null);
  const [starting, setStarting] = useState(true);
  const [today, setToday] = useState("");
  const [open, setOpen] = useState<OpenDay | null>(null);
  const [status, setStatus] = useState<SaveStatus>("saved");
  // The journal's link to its pod; `connected` false: no pod. With a pod,
  // "Saved" in the footer reads "Synced" when the open day is as last
  // synced; while the pod can't be reached the footer reads "Offline".
  const [podLink, setPodLink] = useState<PodLink>({ connected: false, online: false });
  // The pod reachable, as what needs it sees it (online.ts).
  const online = useOnline();
  const [daySynced, setDaySynced] = useState(false);
  // How full the pod is (PodRoom.tsx): the footer's word from 90%.
  const podRoom = usePodRoom(podLink.connected && podLink.online);
  /**
   * The pod was reached again after being offline: the footer says so for
   * 30 s, so a glance confirms it, then goes quiet (the developer's wish,
   * 2026-11-04: "Offline" just vanishing left it unclear).
   */
  const [backOnline, setBackOnline] = useState(false);
  const wasOffline = useRef(false);
  useEffect(() => {
    if (!podLink.connected) {
      wasOffline.current = false;
      setBackOnline(false);
      return;
    }
    if (!podLink.online) {
      wasOffline.current = true;
      setBackOnline(false);
      return;
    }
    if (!wasOffline.current) return;
    wasOffline.current = false;
    setBackOnline(true);
    const timer = window.setTimeout(() => setBackOnline(false), 30_000);
    return () => window.clearTimeout(timer);
  }, [podLink.connected, podLink.online]);
  /**
   * The names of who writes replies by id (`by a1`): the pod's agent's, asked
   * when its pod is reached and again each time the app comes back into
   * view (another device may have renamed it), and taken from the banner
   * and settings as they rename it, so its replies show its name (AGT-2).
   * Kept when the pod goes offline.
   */
  const [authors, setAuthors] = useState<Record<string, string>>({});
  /** The open journal is a local one with an agent program picked: Send asks it, so no way to a pod is offered. */
  const localAgent = useRef(false);
  /**
   * The offer of an agent in a local journal with none (LocalAgent.tsx, `LocalAgentOffer`): what could be offered,
   * for a post that asks with no one to answer (`podWay`), and the one shown, on today's page. Shown by itself once
   * for a journal while the app runs, and never after it was answered (`asked`, kept in Rust).
   */
  const agentOffer = useRef<LocalAgentOfferInfo | null>(null);
  const offeredFor = useRef<string | null>(null);
  const [offerShown, setOfferShown] = useState<LocalAgentOfferInfo | null>(null);
  /** The offer was turned down: the row over today that says the agent can be set up, while it is due (`LocalAgentNudge`). */
  const [agentNudge, setAgentNudge] = useState<LocalAgentOfferInfo | null>(null);
  const tookAgent = useCallback(
    // Not in a local journal with an agent of its own: the pod's agent, which settings' Agent pane tells of, isn't
    // who answers there (found 2026-12-24: after settings was opened, Ask and "writing…" named the pod's agent).
    (info: AgentInfo) => localAgent.current || setAuthors((was) => (was[info.id] === info.name ? was : { ...was, [info.id]: info.name })),
    [],
  );
  useEffect(() => {
    if (!podLink.connected) {
      // A local journal's agent is a program on this computer, if one is picked (docs/epics/local-agent.md).
      let current = true;
      const ask = () =>
        api.localAgent().then(
          (agent) => {
            if (!current) return;
            localAgent.current = agent !== null;
            setAuthors(agent ? { [agent.id]: agent.name } : {});
            agentOffer.current = null;
            // With none picked, a `//` post is shown the way to a pod again.
            podWay(false);
            if (agent) {
              setAgentNudge(null);
              setAssistantOffered(false);
              return;
            }
            // Or the way to a program found on this computer, which is offered once on today's page.
            void api.localAgentOffer().then(
              (offer) => {
                if (!current || localAgent.current) return;
                agentOffer.current = offer;
                podWay(false);
                // An empty day's line says how one is asked, and the row over today says one can be set up.
                setAssistantOffered(offer !== null);
                setAgentNudge(offer?.nudge ? offer : null);
                const root = journal?.root ?? null;
                if (offer && !offer.asked && root && offeredFor.current !== root) {
                  offeredFor.current = root;
                  setOfferShown(offer);
                }
              },
              () => {},
            );
          },
          () => {},
        );
      void ask();
      window.addEventListener("focus", ask);
      window.addEventListener(LOCAL_AGENT_CHANGED, ask);
      return () => {
        current = false;
        localAgent.current = false;
        setAgentNudge(null);
        setAssistantOffered(false);
        window.removeEventListener("focus", ask);
        window.removeEventListener(LOCAL_AGENT_CHANGED, ask);
      };
    }
    if (!podLink.online) return;
    let current = true;
    const ask = () =>
      api.agentStatus().then(
        (info) => current && tookAgent(info),
        () => {},
      );
    const onVisible = () => document.visibilityState === "visible" && ask();
    void ask();
    window.addEventListener("focus", ask);
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      current = false;
      window.removeEventListener("focus", ask);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [journal?.root, podLink.connected, podLink.online, tookAgent]);
  /** Photos from the phone's gallery or camera are being made smaller and kept. */
  const [addingPhotos, setAddingPhotos] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /**
   * The welcome screen's step (`Welcome.tsx`): the journals this computer
   * knows, to open one; the ways in; an invitation's steps; or a pod in use
   * on another device.
   */
  const [welcome, setWelcome] = useState<WelcomeStep>("choose");
  /** The journals this computer knows whose folders are there, for the welcome screen. */
  const [known, setKnown] = useState<KnownJournal[]>([]);
  /**
   * The day list: `peek` was opened by the pointer at the window's left edge
   * and closes when the pointer leaves it; `pinned` was opened by its button and
   * stays until that or Esc. The pane pinned by its pin button
   * (`prefs.pane_pinned`) is never closed on a wide window.
   */
  const [dayList, setDayList] = useState<"closed" | "peek" | "pinned">("closed");
  /** The left pane's tab (REM-1): Days whenever the pane opens, and at a start. */
  const [paneTab, setPaneTab] = useState<PaneTab>("days");
  // Where the open note's New is drawn: an element of ours the document's editor places under its scope line.
  const [newSlot] = useState(() => Object.assign(document.createElement("div"), { className: "cm-note-slot" }));
  const [notes, setNotes] = useState<Note[]>([]);
  // The Notes pane's Recent list, with the logs the agent proposed (epic proposals).
  const [recentNotes, setRecentNotes] = useState<RecentNote[]>([]);
  // The indexes and Unsorted (note indexes), read with the notes; and the indexes the pane is drilled into, kept here so the tab can be left and come back to.
  const [notesPane, setNotesPane] = useState<NotesPane>({ indexes: [], unsorted: [] });
  const [noteTrail, setNoteTrail] = useState<string[]>([]);
  /** The open note's merge (TOP-4): running, or done with how many logs (for Undo). */
  const [merge, setMerge] = useState<{ note: string; merged: number | null; log?: { label: string; target: string }; leftOut?: number; tookOut?: boolean; logs?: string[]; /** One this device didn't press: when the pod wrote it, and whether how many logs is known. */ at?: number; unknown?: boolean } | null>(null);
  // How the pod's agent would fold each log waiting in the open note's New into it (the hint on its card).
  const [notePlans, setNotePlans] = useState<{ note: string; plans: NotePlans } | null>(null);
  // Read from the pod when the note opens and when what waits in its New changes; without a pod, no hint.
  const waitingKey = (open?.noteNew ?? []).map((l) => l.target).join(" ");
  useEffect(() => {
    const note = open?.note;
    if (!note || !podLink.connected || !waitingKey) return;
    let live = true;
    api.notePlans(note).then(
      (plans) => live && setNotePlans({ note, plans }),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [open?.note, waitingKey, podLink.connected]);
  // Leaving the note ends its merge's Undo (`doneWithMerge`).
  useEffect(() => {
    if (merge && merge.note !== open?.note) doneWithMerge();
  }, [open?.note]);
  /** Bumped when the open note's document may have changed on disk: its pane takes it in (NoteDoc). */
  const [docVersion, setDocVersion] = useState(0);
  // A merge this device didn't press (the agent's `merge_note`, another device's) gets its line and Undo
  // too: asked of the pod as the note opens and as its document changes on disk (the developer, 2026-12-14:
  // the agent merged a thread and "there was no undo button"). Once per merge on this device (`mergeseen.ts`).
  useEffect(() => {
    const note = open?.note;
    if (!note || !podLink.connected) return;
    let live = true;
    api.noteLastMerge(note).then(
      (last) => {
        if (!live || !last || !offersUndo(note, last.at)) return;
        setMerge((m) => (m?.note === note ? m : { note, merged: last.merged ?? 0, tookOut: last.took_out, unknown: last.merged === null && !last.took_out, at: last.at }));
      },
      () => {},
    );
    return () => {
      live = false;
    };
  }, [open?.note, docVersion, podLink.connected]);
  // A finished merge's line that goes isn't offered again.
  useEffect(() => {
    if (!merge || merge.merged === null) return;
    const { note, at } = merge;
    // One pressed here: the pod's time for it isn't known, so this device's, and two minutes for clocks that differ.
    return () => mergeSeen(note, at ?? Date.now() / 1000 + 120);
  }, [merge]);
  /** The open note's Sources and Linked from (epic links, LINK-6), read again when a note's file may have changed (`linksTick`). */
  const [noteLinks, setNoteLinks] = useState<NoteLinksData | null>(null);
  const [linksTick, setLinksTick] = useState(0);
  useEffect(() => {
    const name = open?.note;
    if (!name) return setNoteLinks(null);
    let live = true;
    api
      .noteLinks(name)
      .then((found) => live && setNoteLinks((old) => (JSON.stringify(old) === JSON.stringify(found) ? old : found)))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [open?.note, linksTick, docVersion]);
  /**
   * The note's foot line (NoteLinks.tsx): which of its links' lists is
   * unfolded under it, folded each time a note opens; and whether the
   * thread's editor draws the line (it has comments) or the page does.
   */
  const [footOpen, setFootOpen] = useState<FootList | null>(null);
  const [footDrawn, setFootDrawn] = useState(false);
  /** A note with no comments: its "no comments" part pressed, the thread's editor shown to write the first one. */
  const [firstComment, setFirstComment] = useState(false);
  useEffect(() => {
    setFootOpen(null);
    setFirstComment(false);
  }, [open?.note]);
  /** On a phone, the row saying where the open note is filed, asked for from its menu; hidden each time a note opens. */
  const [phoneFiled, setPhoneFiled] = useState(false);
  useEffect(() => {
    setPhoneFiled(false);
  }, [open?.note]);
  /** A note's section opened from search (TOP-7): its document scrolls there, the words highlighted. */
  const [noteReveal, setNoteReveal] = useState<{ line: number; words: string; n: number; heading?: string; passage?: Passage | null } | null>(null);
  /** A reminder opened from search: its list scrolls to it and flashes it. */
  const [reminderFlash, setReminderFlash] = useState<{ line: string; n: number } | null>(null);
  /** Each new search from the day's Search field: its box starts empty. */
  const [searchRun, setSearchRun] = useState(0);
  /** The open day's entries in a note (TOP-2), by creation time: their dots. */
  const [dots, setDots] = useState<Record<string, NoteDot[]>>({});
  // The menu by a log for its notes (NoteMenu), and a note being started from a log.
  const [noteMenu, setNoteMenu] = useState<NoteMenuAt | null>(null);
  /** The note whose history is open (`NoteHistory`). */
  /** A note's History, open: the note, and when opened from a thread's "The note before", the file's rev from before that change. */
  const [noteHistory, setNoteHistory] = useState<{ name: string; before?: number } | null>(null);
  const [noteStart, setNoteStart] = useState<NoteStart | null>(null);
  /** The reminder lists, with what is open and due in each. */
  const [lists, setLists] = useState<ReminderList[]>([]);
  const listsRef = useRef(lists);
  listsRef.current = lists;
  const notesRef = useRef(notes);
  notesRef.current = notes;
  // What the Notes pane shows, for the tab's click (`pickPaneTab`).
  const paneShown = useRef({ pane: notesPane, trail: noteTrail, recent: [] as string[] });
  /**
   * A list open shows as rows, a reminder app's view (REM-6), or as its
   * markdown in the editor ("Edit as markdown"). `listVersion` asks the
   * rows to be read again (a sync, the window back).
   */
  const [listMarkdown, setListMarkdown] = useState(false);
  const [listVersion, setListVersion] = useState(0);
  const listMarkdownRef = useRef(listMarkdown);
  listMarkdownRef.current = listMarkdown;
  /** The list a day was opened from, by a reminder's Open in the day (REM-3): the way back to it. */
  const [backTo, setBackTo] = useState<string | null>(null);
  const backToRef = useRef(backTo);
  backToRef.current = backTo;
  /**
   * The thread or note chat a note was opened from by a link in it (a
   * workflow's plan sending me to approve a change, WF-5), or from the
   * Workflows view, where the plan was asked for: the note's header has
   * the way back there in place of Today (the developer, 2026-11-09: from
   * another note's chat, the way back was Today).
   */
  const [threadBack, setThreadBack] = useState<ThreadBack | null>(null);
  const threadBackRef = useRef(threadBack);
  threadBackRef.current = threadBack;
  /** What `backTo` names: a reminder list, or a note a log was opened from (TOP-3). */
  const backKind = useRef<"list" | "note" | "day">("list");
  /** A day opened from a link in a day: where I was, the post and its thread and my place, to go back to. */
  const dayBack = useRef<DayBack | null>(null);
  /** The list is closing on its own: nothing asked for it just now, so it goes slowly. */
  const [slowClose, setSlowClose] = useState(false);
  /** The note has the focus: it is being edited, so the edit bar shows (on a phone the keyboard is up too). */
  const [noteFocused, setNoteFocused] = useState(false);
  /** A note's page scrolled far enough down that going back up by hand is tedious (as the editor's own `farDown`). */
  const [noteFarDown, setNoteFarDown] = useState(false);
  // Whether the open note's document has text: an empty note shows no place to comment (below, `noThreads`).
  const [noteFilled, setNoteFilled] = useState(true);
  /** On a note's page, the editor with the focus is its thread's, not its document's: the edit bar acts on it. */
  const [inNoteThread, setInNoteThread] = useState(false);
  /** A note's document (NoteDoc): the edit bar acts on it while it has the focus. */
  const noteDocRef = useRef<EditorView | null>(null);
  /** A note just made from the pane's +: its document opens with the cursor in it, to write. */
  const [newNote, setNewNote] = useState<string | null>(null);
  // The note I made and haven't left since: its page is for writing only, with no comments and no times under
  // it (the developer, 2026-12-01: "Only plain note writing"; they come when I go back to it). `newNote` above
  // is over as soon as the cursor is in; this lasts the visit.
  const [freshNote, setFreshNote] = useState<string | null>(null);
  const freshOpened = useRef(false);
  /** The note's Copy link just pressed: it says so for a moment. */
  const [noteLinkCopied, setNoteLinkCopied] = useState(false);
  // A note shared on the web (NoteShare.tsx): whether the open note can be shared (a hosted pod, not shared yet),
  // and a count that goes up at each "Share on the web…" of its menu.
  const [canShare, setCanShare] = useState(false);
  const [shareAsked, setShareAsked] = useState(0);
  // Goes up when the open note's share may have changed outside its box (stopped as the note was archived).
  const [shareTick, setShareTick] = useState(0);
  /**
   * Search all days is open (SRCH-1): its results lie over the page, in
   * its column (ASK-1; once in the day list's place, beside the day).
   * `searchFocus` counts requests to put the focus
   * back in its box (Search pressed while it is open).
   */
  const [searching, setSearching] = useState(false);
  const searchingRef = useRef(searching);
  searchingRef.current = searching;
  /** A narrow window showing a result's day in place of the results, which stay as they were, to go back to. */
  const [resultsHidden, setResultsHidden] = useState(false);
  const resultsHiddenRef = useRef(resultsHidden);
  resultsHiddenRef.current = resultsHidden;
  const [searchFocus, setSearchFocus] = useState(0);
  /**
   * Today changed while the old today was open: the day ended (`later`), or a
   * later day start made today the previous day again (`earlier`).
   */
  const [newDay, setNewDay] = useState<false | "later" | "earlier">(false);
  /** The day ended while I was writing a post, still writable until I leave it (past-days epic, PD-1). */
  const [writingOn, setWritingOn] = useState(false);
  /** The open day has an addendum (past-days epic, PD-3): the header's icon in the accent. */
  const [hasAddendum, setHasAddendum] = useState(false);
  /** A past day's addendum thread is open: new replies start there, as on today (PD-3). */
  const [inAddendum, setInAddendum] = useState(false);
  /** The open journal's settings; `null` until loaded or if they can't be read. */
  const [settings, setSettings] = useState<JournalSettings | null>(null);
  // What starts a log that asks the agent (journal settings), its name as it is now: for the editor's sparkle.
  const agentNow = Object.entries(authors).find(([id]) => /^a\d+$/.test(id))?.[1] ?? "";
  const triggerList = (settings?.triggers ?? ["//", "{name}", "Hey"]).map((t) => (t === "{name}" ? agentNow : t)).filter(Boolean);
  const triggerKey = JSON.stringify(triggerList);
  // The same words keep the same array, so the editor isn't told again.
  const triggers = useMemo(() => triggerList, [triggerKey]);
  /** The settings panel, opened at a section, or `null` when closed. */
  const [settingsOpen, setSettingsOpen] = useState<SettingsSection | null>(null);
  /** The graph of notes (TI-7) lies over the page, opened from the Notes pane. */
  const [graphOpen, setGraphOpen] = useState(false);
  const graphOpenRef = useRef(graphOpen);
  graphOpenRef.current = graphOpen;
  // A page opened from anywhere (the pane, a link, a notification) takes the graph's place.
  const pageShown = `${open?.date ?? ""}\n${open?.note ?? ""}\n${open?.list ?? ""}\n${open?.memory ?? ""}`;
  // The new note's first visit ends when another page is shown after its own was.
  useEffect(() => {
    if (!freshNote) return;
    if (open?.note === freshNote) freshOpened.current = true;
    else if (freshOpened.current) setFreshNote(null);
  }, [pageShown, freshNote]);
  useEffect(() => setGraphOpen(false), [pageShown]);
  // The note under the graph must not take what I type.
  useEffect(() => {
    if (graphOpen) (document.activeElement as HTMLElement | null)?.blur?.();
  }, [graphOpen]);
  /**
   * The reader (docs/epics/reader.md): an article, the list of them, or a page being fetched, lying over the page as
   * the graph does; the last opened on top, so Back goes to the one under it and then out, to the page as I left it.
   */
  const [reading, setReading] = useState<Reading[]>([]);
  /** A quote just posted on today: where the chip that says so is, and the entry it leads to. */
  const [posted, setPosted] = useState<{ x: number; y: number; target: string } | null>(null);
  const postedTimer = useRef(0);
  const readingRef = useRef(reading);
  readingRef.current = reading;
  // A page opened from anywhere takes the reader's place too; and the page under it must not take what I type.
  useEffect(() => setReading([]), [pageShown]);
  useEffect(() => {
    if (reading.length) (document.activeElement as HTMLElement | null)?.blur?.();
  }, [reading.length]);
  // Which addresses have a kept article, for the links' marks: asked at a journal's open, and after each sync that brought one.
  useEffect(() => void refreshKept(), [journal?.root]);
  /**
   * How many articles wait unread, for the pane's top row: counted at a journal's open and when the articles change
   * (one kept, read, deleted, synced). And each time the pane is shown or the app comes back to the front: a phone
   * kept a "1" with every article read (the developer, 2026-12-12), where a sync can end while the page is asleep
   * and its word of what it changed is never heard. The number is then never older than the look at it.
   */
  const [toRead, setToRead] = useState(0);
  useEffect(() => {
    let left = false;
    const count = () => void api.articles().then((all) => !left && setToRead(all.filter((a) => !a.read).length), () => !left && setToRead(0));
    const back = () => document.visibilityState === "visible" && count();
    count();
    window.addEventListener(ARTICLES_CHANGED, count);
    window.addEventListener("focus", count);
    document.addEventListener("visibilitychange", back);
    return () => {
      left = true;
      window.removeEventListener(ARTICLES_CHANGED, count);
      window.removeEventListener("focus", count);
      document.removeEventListener("visibilitychange", back);
    };
  }, [journal?.root, dayList !== "closed"]);
  // "Read here" in a link's menu (ContextMenu.tsx): the page is kept by the pod, and opens when it is.
  useEffect(() => {
    const readHere = (e: Event) => setReading((r) => [...r, { fetching: (e as CustomEvent<string>).detail }]);
    window.addEventListener(READ_HERE_EVENT, readHere);
    return () => window.removeEventListener(READ_HERE_EVENT, readHere);
  }, []);
  /** The workflows' view (WF-8), opened only by the agent's link to it. */
  const [workflowsOpen, setWorkflowsOpen] = useState(false);
  /** Workflows started and not finished, for the indicator beside Notes and Reminders. */
  // A journal with no pod keeps its workflows beside it, and the app runs them (docs/epics/local-agent.md, LOCAL-20): always there to ask.
  const unfinished = useUnfinished(!podLink.connected || podLink.online);
  const unfinishedSign = indicator(unfinished.all);
  const settingsOpenRef = useRef(settingsOpen);
  settingsOpenRef.current = settingsOpen;
  /** A day start picked in the panel; saved and applied when the panel closes. */
  const [pendingDayStart, setPendingDayStart] = useState<number | null>(null);
  const pendingDayStartRef = useRef(pendingDayStart);
  pendingDayStartRef.current = pendingDayStart;

  /** Why the agent can't use the skill open in the editor as it is written, if it can't. */
  const [skillProblem, setSkillProblem] = useState<string | null>(null);
  /**
   * The open skill against the one shipped with the app: `null` for a skill of mine alone; else whether the
   * journal has a copy of it (`mine`, which is used in its place) and whether that copy is the built-in text.
   */
  const [skillCopy, setSkillCopy] = useState<{ builtIn: string; mine: boolean; same: boolean } | null>(null);
  /** How full the open memory file is, as last loaded or saved: its page says so when nearly full or over. */
  const [memoryRoom, setMemoryRoom] = useState<MemoryRoom | null>(null);
  /** The built-in tools' titles by name, for the template editor. */
  const [tools, setRunnable] = useState(new Map<string, string>());

  const viewRef = useRef<EditorView | null>(null);
  // Whether some of today's card in this week's plan is out of sight (PlanHeader's way down to it).
  const [todayAway, setTodayAway] = useState<"up" | "down" | null>(null);
  /** A thread's view is open in the editor (entries.ts): Esc and a phone's back go back to the day first. */
  const [inThread, setInThread] = useState(false);
  /** Pending open or close of the day list from the pointer. */
  const hoverTimer = useRef(0);
  /** Pending close of the day list after the user starts using the note. */
  const closeTimer = useRef(0);
  /** Where the finger came down on the day list, for a swipe that closes it. */
  const swipeStart = useRef<Point | null>(null);
  // Copies of render values for the key handler, which is set up once.
  const dayListRef = useRef(dayList);
  dayListRef.current = dayList;

  // Everything the save path needs lives in this ref rather than in React
  // state. State is a snapshot per render, so a callback captured once (by
  // CodeMirror, a timer, or a window listener) would keep seeing old values;
  // a ref is one mutable object that is always current. The functions below
  // only read refs, which is what makes it safe to capture them once.
  const session = useRef({
    /** The open day, or "" if none (or a template is open). */
    date: "",
    /** The template open in the editor, if one is. */
    editing: null as string | null,
    /** The reminder list open in the editor, if one is (REM-2). */
    list: null as string | null,
    /** The agent's memory file open in the editor, if one is (MEM-4). */
    memory: null as string | null,
    /** The note whose chat is open in the editor, if one is (TOP-5). */
    chat: null as string | null,
    /** A thread of the note being opened, to show once its page has it: its entry's creation time (a link to a note's thread). */
    noteThread: null as string | null,
    /** The open template's edits are held back by its problems (see `flush`). */
    held: false,
    /** The open template was saved since it was opened: leaving it asks about today. */
    templateSaved: false,
    /** The open template's text as it was opened, for "Discard changes". */
    templateOpened: "",
    /** `null` while the open day has no file on disk yet. */
    mtime: null as number | null,
    /**
     * The open day's text as on disk when it was last loaded or saved, with
     * `\n` line breaks: the base that changes written by others (a sync,
     * another editor) are taken in against (`takeIn`).
     */
    saved: "",
    /** A change from disk is being applied to the editor: not the user's edit. */
    takingIn: false,
    dirty: false,
    /** The file changed on disk; autosave is paused until the user decides. */
    conflict: false,
    timer: 0,
    /** Tail of the queue that serializes saves. */
    queue: Promise.resolve(),
    loads: 0,
    nextId: 1,
    closeWarned: false,
    today: "",
    /** The journal's day start (an hour), for the editor's date checks. */
    dayStart: 0,
    /** The journal's active template, if any. */
    template: null as string | null,
    /**
     * Where I was when search was opened (a day, a note, a reminder list,
     * a memory file), to go back to if it closes with no result opened.
     */
    returnTo: null as { date?: string; note?: string; list?: string; memory?: string } | null,
    /** A result was opened since search opened: closing it stays there. */
    resultOpened: false,
    /** The search result being shown: revealed in its day once the day is open (`revealIn`). */
    reveal: null as (Pick<SearchResult, "date" | "kind" | "ordinal"> & { query: string; go: boolean }) | null,
    /** A fact found by search, being shown: its bullet, to find in the Facts file once its editor is up. */
    fact: null as string | null,
    /** The day link being opened: its entry or section revealed once its day is open (`revealIn`). */
    linkTo: null as DayLink | null,
    /** The day link opens its entry's thread, as I left it (`threadBack`). */
    linkThread: false,
    /** With it, where I was reading when I left: the position at the top of the page, shown there again. */
    linkAt: null as number | null,
    /**
     * The open today was switched to without its template (the day ended
     * while Todayd was open): the template runs at the next click, key or
     * window focus, not unattended at midnight.
     */
    templateDue: false,
    /** The open page is today still being made (`dayMade`). */
    coming: false,
    /** Something is about to be put in today's editor (a share): it isn't made anew meanwhile. */
    holdPage: false,
  });

  // The pod out of reach is said plainly, not with the address and the network's words (online.ts).
  const fail = (e: unknown) => setError(isOffline(e) ? awayWords() : isApiError(e) ? e.message : String(e));
  /** Text size and theme: this computer's preferences, applied to the page. */
  const { prefs, dark, setPref, setCity } = usePrefs(fail);
  // The sky over the city set, for the icon by Today in the day list.
  const weather = useWeather(prefs.city);
  // The room around the page on an iPhone (by its home bar, and beside the page on a Duo) is the page's colour, and
  // settings is the panel's: the room follows while settings fills the page. On a wide one it is a box over the
  // page, and a Duo opens and closes with it up. After the theme is on the page (`usePrefs`).
  useEffect(() => {
    if (!isIOS || !settingsOpen) return;
    const fills = window.matchMedia("(width < 40rem)");
    const paint = () => void api.setFoot(fills.matches ? barColor(getComputedStyle(document.documentElement).getPropertyValue("--color-panel")) : null).catch(() => {});
    paint();
    fills.addEventListener("change", paint);
    return () => {
      fills.removeEventListener("change", paint);
      void api.setFoot(null).catch(() => {});
    };
  }, [settingsOpen !== null, dark, prefs.palette]);
  paneShown.current = { pane: notesPane, trail: noteTrail, recent: prefs.recent_folded ? [] : recentNotes.map((r) => r.name) };
  // The left pane pinned (the developer, 2026-11-22): open at all times on a
  // wide window, where it sits beside the page; over the page (a phone, a
  // narrow window) it hides as before.
  const panePinnedRef = useRef(prefs.pane_pinned);
  panePinnedRef.current = prefs.pane_pinned;
  const pinnedNow = () => panePinnedRef.current && !isPhone && !isNarrow();
  // The day list's months folded or unfolded by hand (`YYYY-MM`; DayList.tsx):
  // those whose fold differs from where it starts, a recent month open and
  // an earlier one folded. Kept while the app runs, not saved.
  const [monthsToggled, setMonthsToggled] = useState<Set<string>>(new Set());
  const monthsToggledRef = useRef(monthsToggled);
  monthsToggledRef.current = monthsToggled;
  const daysShownRef = useRef(prefs.days_shown);
  daysShownRef.current = prefs.days_shown;
  // A month opened, or more days listed: their files are read.
  useEffect(() => {
    if (journal) void refreshDays();
  }, [monthsToggled, prefs.days_shown]);
  // The reminders' times are worded in Rust: read again on the other clock (clock.ts).
  const firstClock = useRef(true);
  useEffect(() => {
    if (firstClock.current) return void (firstClock.current = false);
    setListVersion((v) => v + 1);
  }, [prefs.clock_12]);

  /** Runs `task` after every previously queued disk operation has finished. */
  function exclusive<T>(task: () => Promise<T>): Promise<T> {
    const s = session.current;
    const result = s.queue.then(task);
    s.queue = result.then(
      () => {},
      () => {},
    );
    return result;
  }

  /** Changes a preference. A change of language saves the text, then loads the page again in it: nothing drawn follows the language by itself (i18n.tsx). */
  async function setPrefHere<K extends keyof Prefs>(key: K, value: Prefs[K]) {
    if (key !== "language") return setPref(key, value);
    await flush();
    await setPref(key, value);
    window.location.reload();
  }

  /**
   * Saves the open day (or template) now if it has unsaved edits. Never
   * rejects. A template is checked first, and text with problems is held
   * back, the problems marked on their lines.
   */
  function flush(force = false): Promise<void> {
    const s = session.current;
    window.clearTimeout(s.timer);
    return exclusive(async () => {
      const view = viewRef.current;
      if (!view || !s.dirty || (s.conflict && !force)) return;
      // CodeMirror documents are immutable values, so comparing identity
      // afterwards tells us whether the user typed while the save was running.
      const doc = view.state.doc;
      const text = view.state.sliceDoc();
      const editing = s.editing;
      const list = s.list;
      const memory = s.memory;
      const chat = s.chat;
      try {
        if (editing) {
          const problems = await api.checkTemplate(text);
          if (viewRef.current !== view) return;
          showProblems(view, problems);
          setOpen((o) => (o?.template === editing ? { ...o, problems } : o));
          s.held = problems.length > 0;
          if (s.held) {
            setStatus("held");
            return;
          }
        }
        // A note with no thread yet, and nothing written: no file is made for the line a click there adds.
        if (chat && s.mtime === null && text.trim() === "") {
          s.dirty = false;
          setStatus("saved");
          return;
        }
        setStatus("saving");
        s.mtime = editing
          ? await api.writeTemplate(editing, text, s.mtime, force)
          : list
            ? await api.writeList(list, text, s.mtime, force)
            : memory
              ? await api.writeMemory(memory, text, s.mtime, force).then((written) => {
                  // A skill saved: say if the agent can't use it as written.
                  const skill = skillOfFile(memory);
                  // A plan's change may have gone into today's sections: the day list's line for today follows.
                  if (planOfFile(memory)) void refreshDays();
                  else if (skill) {
                    void api.skillProblem(skill, text).then(setSkillProblem, () => {});
                    // The first change of a built-in skill makes my copy: the way back shows.
                    setSkillCopy((c) => c && { ...c, mine: written !== null, same: text === c.builtIn });
                  } else void api.memoryRoom(memory, text).then(setMemoryRoom, () => {});
                  return written;
                })
              : chat
                ? await api.writeThreads(chat, text, s.mtime, force)
                : await api.writeDay(s.date, text, s.mtime, force);
        s.conflict = false;
        if (!editing) {
          s.saved = doc.toString();
          setDaySynced(false);
        }
        if (list) void refreshLists();
        if (editing) s.templateSaved = true;
        s.dirty = view.state.doc !== doc;
        setStatus(s.dirty ? "dirty" : "saved");
        // The save may have created the file or changed its preview line.
        if (chat) void refreshNotes();
        if (!editing && !list && !memory && !chat) void refreshDays();
      } catch (e) {
        if (isApiError(e) && e.kind === "conflict") {
          // Changed on disk since it was opened (a sync, another editor):
          // its changes are taken in beside the edits here, which are then
          // saved. The banner is for what can't be (a file gone).
          if (!editing && !force && (await takeIn(view))) {
            s.timer = window.setTimeout(flush, AUTOSAVE_DELAY_MS);
            return;
          }
          s.conflict = true;
          setStatus("conflict");
        } else {
          setStatus("error");
          fail(e);
        }
      }
    });
  }


  /**
   * Takes the open day's file as now on disk into the editor, if it changed
   * there (SYNC-4): its changes are applied as an editor change, merged with
   * any edits not saved yet (`take_in` in Rust), so typing and the cursor
   * carry on. Not an undo step and not stamped as an edit. A file gone from
   * disk replaces an untouched day with an empty one. `false` if nothing
   * could be taken in (no file, or a template open). Call inside `exclusive`.
   */
  async function takeIn(view: EditorView): Promise<boolean> {
    const s = session.current;
    const date = s.date;
    const list = s.list;
    const memory = s.memory;
    const chat = s.chat;
    if ((!date && !list && !memory && !chat) || s.editing) return false;
    const opened = list || memory || chat ? null : await api.readDay(date);
    const note = opened ? opened.file : list ? await api.readList(list) : chat ? await api.readThreads(chat) : await api.readMemory(memory!);
    const moved = () => viewRef.current !== view || s.date !== date || s.list !== list || s.memory !== memory || s.chat !== chat;
    if (moved()) return false;
    if (note.mtime === s.mtime) return true;
    if (note.mtime === null) {
      if (!s.dirty && opened) showDay(date, opened);
      // A chat cleared once its write-up was confirmed (TOP-5): empty again.
      else if (!s.dirty && chat && s.mtime !== null) void loadChat(chat);
      return false;
    }
    const theirs = note.content.replace(/\r\n/g, "\n");
    for (;;) {
      const doc = view.state.doc;
      const ours = doc.toString();
      const changes = theirs === s.saved ? [] : await api.takeIn(chat ? threadsKey(chat) : date, s.saved, ours, theirs, list, memory);
      if (moved()) return false;
      // Typed while Rust worked it out: again, from the new text.
      if (view.state.doc !== doc) continue;
      s.takingIn = true;
      try {
        view.dispatch({ changes, annotations: Transaction.addToHistory.of(false) });
      } finally {
        s.takingIn = false;
      }
      Object.assign(s, { saved: theirs, mtime: note.mtime, conflict: false });
      // Lines both changed were set aside as conflicts (take_in in Rust);
      // a list's reminders and memories never conflict.
      if (!list && !memory) loadConflicts(view, date).catch(fail);
      // A skill's are a change the agent drafted to it; Facts', a fact past its day to forget.
      else if (takesSuggestions(memory)) loadConflicts(view, fileKey(memory!)).catch(fail);
      s.dirty = view.state.doc.toString() !== theirs;
      setStatus(s.dirty ? "dirty" : "saved");
      if (s.dirty) {
        window.clearTimeout(s.timer);
        s.timer = window.setTimeout(flush, AUTOSAVE_DELAY_MS);
      }
      return true;
    }
  }

  /** `takeIn`, in turn with saves; never rejects. */
  function takeInFromDisk(): Promise<void> {
    return exclusive(async () => {
      const view = viewRef.current;
      if (view) await takeIn(view).catch(fail);
    });
  }

  /**
   * An edit in the editor of page `id`. One from an editor on its way out
   * (another page already opened, the editor not yet gone) is not this
   * page's. Taken as one, it marked the new page unsaved with no editor
   * to save it, so nothing could be left until a restart (the developer,
   * 2026-11-10, a note page on the phone: "Merged…" and "unsaved changes"
   * stuck). Likely the editor's blur as it is removed, taking out an empty
   * new reply (`phoneEntry` in entries.ts).
   */
  function onEditorChange(id: number, sent = false) {
    const s = session.current;
    if (s.takingIn || id !== s.nextId - 1) return;
    s.dirty = true;
    if (!s.conflict) setStatus("dirty");
    window.clearTimeout(s.timer);
    // A post sent to the agent is saved and synced now: the autosave's wait and the sync's for a quiet
    // folder were about 1.3 s before the pod saw any request (2026-12-19). With no pod the sync says so, unheard.
    if (sent) {
      void flush()
        .then(() => {
          // A local journal's request starts its program here (docs/epics/local-agent.md), under a note by its threads' key; a pod's journal does nothing of it.
          void api.localAsk(s.chat ? threadsKey(s.chat) : s.date).catch(() => {});
          return api.podSync();
        })
        .catch(() => {});
      return;
    }
    s.timer = window.setTimeout(flush, AUTOSAVE_DELAY_MS);
  }

  /**
   * Opens a day. Today is opened through `start_day`, which creates its file
   * from the template if it has none (`withTemplate`, unless the switch is
   * automatic), and its sections left running by an earlier session run
   * again. A pod makes it, waited for `wait` ms at most: then the page is
   * up as it is, to write in, and the rest comes in as it is made
   * (`dayMade`; 2026-12-27: "Go to today" did nothing for most of a minute).
   */
  async function loadDay(date: string, withTemplate = true, wait = PAGE_WAIT_MS) {
    const s = session.current;
    const load = ++s.loads;
    const today = date === s.today;
    try {
      // Before the read, so a tool result for this day can't be written
      // into the file between the read and the editor showing it.
      await api.setOpenDay(date);
      const opened = today && withTemplate ? await api.startDay(date, wait) : await api.readDay(date);
      if (load !== s.loads) return; // a later click won
      showDay(date, opened);
      s.templateDue = today && !withTemplate;
      if (today && opened.file.mtime !== null) api.runPending(date).catch(fail);
    } catch (e) {
      fail(e);
    }
  }

  /**
   * Today, open while it was being made, is there: opened anew if I haven't touched it, so it stands as any day does
   * when opened; else taken in round what I wrote. Said by Rust (`day-made`), or by a sync that brought it first.
   */
  async function dayMade(date: string) {
    const s = session.current;
    void refreshDays();
    if (s.date !== date) return;
    const load = s.loads;
    const untouched = () => s.mtime === null && !s.dirty && !s.holdPage && !viewRef.current?.hasFocus;
    const first = s.coming;
    s.coming = false;
    try {
      if (first && untouched()) {
        const opened = await api.readDay(date);
        if (load !== s.loads || s.date !== date) return;
        if (opened.file.mtime !== null && untouched()) {
          showDay(date, opened);
          await api.runPending(date);
          return;
        }
      }
      await takeInFromDisk();
      if (s.date !== date) return;
      setOpen((o) => (o?.date === date && o.coming ? { ...o, coming: false } : o));
      // A section whose tool ended before its marker was in the page is run again.
      if (first && s.mtime !== null) await api.runPending(date);
    } catch (e) {
      fail(e);
    }
  }

  function showDay(date: string, { title, file: note, no_refresh, starts, coming }: OpenedDay) {
    const s = session.current;
    window.clearTimeout(s.timer);
    Object.assign(s, { date, editing: null, list: null, memory: null, chat: null, held: false, mtime: note.mtime, saved: note.content.replace(/\r\n/g, "\n"), dirty: false, conflict: false, coming });
    setOpen({ id: s.nextId++, date, title, file: note, noRefresh: no_refresh, starts, coming });
    setBackTo(null);
    setStatus("saved");
    setNewDay(false);
    setDaySynced(false);
    checkSynced();
    if (note.mtime !== null) void refreshDays();
  }

  /**
   * Opens a daily template in the editor, where the day was ("Edit
   * template"). No day is open meanwhile, so tool results for today go
   * into today's file (runner.rs).
   */
  async function editTemplate(name: string) {
    const s = session.current;
    if (s.editing === name) {
      focusNote();
      return;
    }
    if (await leaveCurrentDay()) await loadTemplate(name);
  }

  async function loadTemplate(name: string) {
    const s = session.current;
    const load = ++s.loads;
    try {
      await api.setOpenDay(null);
      const note = await api.readTemplate(name);
      const problems = await api.checkTemplate(note.content);
      // With this journal's own skills, which a section can name.
      api.runnableNames().then((names) => setRunnable(new Map(names.map((p) => [p.name, p.title]))), () => {});
      if (load !== s.loads) return;
      window.clearTimeout(s.timer);
      Object.assign(s, { date: "", editing: name, list: null, memory: null, chat: null, held: false, templateSaved: false, templateOpened: note.content, mtime: note.mtime, dirty: false, conflict: false, templateDue: false });
      setOpen({ id: s.nextId++, date: "", title: name, file: note, noRefresh: [], template: name, problems });
      setBackTo(null);
      setStatus("saved");
      setNewDay(false);
    } catch (e) {
      fail(e);
    }
  }

  /**
   * Opens a reminder list in the editor, where the day was (REM-2). No day
   * is open meanwhile, so tool results for today go into today's file.
   */
  async function openList(name: string) {
    const s = session.current;
    if (s.list === name) {
      focusNote();
      return;
    }
    if (await leaveCurrentDay()) await loadList(name);
  }

  async function loadList(name: string, markdown = false) {
    const s = session.current;
    const load = ++s.loads;
    try {
      await api.setOpenDay(null);
      const note = await api.readList(name);
      if (load !== s.loads) return;
      window.clearTimeout(s.timer);
      Object.assign(s, { date: "", editing: null, list: name, memory: null, chat: null, held: false, mtime: note.mtime, saved: note.content.replace(/\r\n/g, "\n"), dirty: false, conflict: false, templateDue: false });
      setOpen({ id: s.nextId++, date: "", title: name, file: note, noRefresh: [], list: name });
      setListMarkdown(markdown);
      setListVersion((v) => v + 1);
      setBackTo(null);
      setStatus("saved");
      setNewDay(false);
    } catch (e) {
      fail(e);
    }
  }

  /**
   * Opens one of the agent's memory files in the editor, where the day was
   * (MEM-4): from settings, or a link in the agent's reply.
   */
  async function openMemory(name: string) {
    const s = session.current;
    if (s.memory === name) {
      focusNote();
      return;
    }
    if (await leaveCurrentDay()) await loadMemory(name);
  }

  /** Opens the plan of the week `date` is in (plan.ts), of this week with none, where the day was. */
  async function openPlan(date?: string) {
    try {
      const plan = await api.planWeek(date);
      await openMemory(planFile(plan.week));
    } catch (e) {
      fail(e);
    }
  }

  /** The plan from the pane's top, as a page picked there: over whatever is shown. */
  function openPlanFromPane() {
    listUsed();
    endSearch();
    setDayList(isNarrow() ? "closed" : "pinned");
    void openPlan();
  }

  async function loadMemory(name: string) {
    const s = session.current;
    const load = ++s.loads;
    try {
      await api.setOpenDay(null);
      const note = await api.readMemory(name);
      if (load !== s.loads) return;
      window.clearTimeout(s.timer);
      Object.assign(s, { date: "", editing: null, list: null, memory: name, chat: null, held: false, mtime: note.mtime, saved: note.content.replace(/\r\n/g, "\n"), dirty: false, conflict: false, templateDue: false });
      const skill = skillOfFile(name);
      const week = planOfFile(name);
      const plan = week ? await api.planWeek(week) : undefined;
      if (load !== s.loads) return;
      setOpen({ id: s.nextId++, date: "", title: plan ? t("Plan") : (skill ?? name), file: note, noRefresh: [], memory: name, plan });
      setSkillProblem(skill ? await api.skillProblem(skill, note.content).catch(() => null) : null);
      const builtIn = skill ? await api.builtInSkill(skill).catch(() => null) : null;
      setSkillCopy(builtIn === null ? null : { builtIn, mine: note.mtime !== null, same: note.content.replace(/\r\n/g, "\n") === builtIn });
      setMemoryRoom(skill || plan ? null : await api.memoryRoom(name, note.content).catch(() => null));
      setBackTo(null);
      setStatus("saved");
      setNewDay(false);
    } catch (e) {
      fail(e);
    }
  }

  /**
   * Opens a note's page (topics epic): its chat as the page's editor, its
   * document beside it (`NoteDoc`; the developer, 2026-11-07: both in one
   * view), its description and New in the header.
   */
  function openNote(name: string) {
    return openChat(name);
  }

  /**
   * Opens a note's chat (TOP-5), the other side of its page: a log as
   * today is, where every post of mine speaks to the agent.
   */
  async function openChat(name: string) {
    if (session.current.chat === name) return;
    if (await leaveCurrentDay()) await loadChat(name);
  }

  async function loadChat(name: string) {
    const s = session.current;
    const load = ++s.loads;
    try {
      await api.setOpenDay(null);
      const [note, { meta, new: waiting }] = await Promise.all([api.readThreads(name), api.readNote(name)]);
      if (load !== s.loads) return;
      window.clearTimeout(s.timer);
      Object.assign(s, { date: "", editing: null, list: null, memory: null, chat: name, held: false, mtime: note.mtime, saved: note.content.replace(/\r\n/g, "\n"), dirty: false, conflict: false, templateDue: false });
      setOpen({ id: s.nextId++, date: "", title: meta.title || name, file: note, noRefresh: [], note: name, noteMeta: meta, noteNew: waiting, chat: true });
      setBackTo(null);
      setStatus("saved");
      setNewDay(false);
    } catch (e) {
      fail(e);
    }
  }

  /** The open note's front matter read again, for its header (a sync, a change here). */
  async function refreshNoteMeta() {
    const name = session.current.chat;
    if (!name) return;
    try {
      const { meta, new: waiting } = await api.readNote(name);
      setOpen((o) => (o?.note === name ? { ...o, title: meta.title || name, noteMeta: meta, noteNew: waiting } : o));
    } catch {
      // Kept as it was: the header is a guide.
    }
  }

  /**
   * Puts the built-in skill back in place of my copy of the open one (the developer, 2026-11-21: a simple
   * way back to the one shipped with the app). Asked first when my copy differs from it; the copy goes to the
   * journal's trash, `.todayd/trash/skills/`.
   */
  async function useBuiltInSkill() {
    const name = skillOfFile(session.current.memory);
    if (!name || !skillCopy?.mine) return;
    const yes =
      skillCopy.same ||
      (await ask({
        title: t("Use the built-in {name} skill?", { name }),
        message: t("Your changes to it go to the journal's trash folder (.todayd/trash/skills), and {agent} follows the skill shipped with the app again.", { agent: authors.a1 ?? t("the agent") }),
        ok: t("Use the built-in"),
        cancel: t("Cancel"),
      }));
    if (!yes) return;
    try {
      await flush();
      await api.useBuiltInSkill(name);
      await loadMemory(skillFile(name));
      if (podLink.connected) await api.podSync().catch(() => {});
    } catch (e) {
      fail(e);
    }
  }

  /**
   * Deletes the open note, archived, after asking (WF-2): its file and its
   * chat go to the journal's trash, `.todayd/trash/notes/`, which syncs.
   */
  async function deleteNote(given?: { name: string; title: string }) {
    // From the pane's archived list (the developer, 2026-12-01: a shortcut there, without opening the note
    // for its menu), any archived note; from the header's menu, the open one.
    const name = given?.name ?? session.current.chat;
    if (!name) return;
    const isOpen = name === session.current.chat;
    // What a deletion would break (epic links, LINK-9): the notes and days whose links to it would lead nowhere.
    const said = (await api.noteLinks(name).catch(() => null))?.said;
    const yes = await ask({
      title: t(`Delete "{title}"?`, { title: given?.title ?? open?.title ?? name }),
      // Shared on the web: its link ends with it (the pod stops the share once the file is gone).
      message: [deleteMessage(said), isSharedNote(name) ? t(DELETE_ENDS_LINK) : ""].filter(Boolean).join("\n\n") || undefined,
      ok: t("Delete"),
      cancel: t("Cancel"),
    });
    if (!yes) return;
    try {
      // The open one is saved first and left after; another is deleted where it lies.
      if (isOpen) await flush();
      await api.deleteNote(name);
      await refreshNotes();
      if (isOpen) openToday();
      if (podLink.connected) await api.podSync().catch(() => {});
    } catch (e) {
      fail(e);
    }
  }

  /**
   * Deletes index `name` (the one open as a page, when none is given) after asking (note indexes): into the
   * trash, its notes left as they are. From the pane's back row, or the index's own page.
   */
  async function deleteIndex(given?: string) {
    const name = given ?? session.current.chat;
    if (!name) return;
    const yes = await ask({
      title: t(`Delete the index "{title}"?`, { title: notesPane.indexes.find((i) => i.name === name)?.title ?? name }),
      message: t("Its notes stay: those in no other index show under Unsorted. The file goes to the journal's trash folder (.todayd/trash/notes)."),
      ok: t("Delete"),
      cancel: t("Cancel"),
    });
    if (!yes) return;
    try {
      await flush();
      await api.deleteIndex(name);
      setNoteTrail((trail) => trail.filter((n) => n !== name));
      await refreshNotes();
      // Its page, if that is what was open, is gone with it.
      if (session.current.chat === name) openToday();
      if (podLink.connected) await api.podSync().catch(() => {});
    } catch (e) {
      fail(e);
    }
  }

  /** Archives the open note, or puts it back (TOP-6). */
  function setNoteStatus(status: "active" | "archived") {
    const name = session.current.chat;
    if (!name) return;
    // A shared note asks first: stop sharing it, or keep it on the web archived (NoteShare.tsx).
    const first = status === "archived" ? beforeArchive(name, open?.title ?? name) : Promise.resolve(true);
    void first
      .then(async (go) => {
        if (!go) return;
        await api.setNoteField(name, "status", status);
        await refreshNoteMeta();
        await refreshNotes();
        // The mark by the title reads the pod again, should the share have been stopped.
        setShareTick((n) => n + 1);
      })
      .catch(fail);
  }

  /** Switches the open list between its rows and its markdown; the markdown saved first. */
  async function toggleListMarkdown() {
    const s = session.current;
    if (!s.list) return;
    await flush();
    if (s.dirty) return;
    await loadList(s.list, !listMarkdownRef.current);
  }

  /** Reads the reminder lists again, for the tab's count and the list of lists. */
  async function refreshNotes() {
    try {
      // The pane first: a journal from before indexes is converted as it is read, which changes the notes' files.
      const pane = await api.notesPane();
      setNotes(await api.notes());
      setNotesPane(pane);
      setRecentNotes(await api.recentNotes());
    } catch {
      // Kept as they were, as the lists are.
    }
    // Which of them are shared on the web, for their rows' marks.
    void refreshSharedNotes();
    setLinksTick((n) => n + 1);
    void refreshDots();
  }

  /**
   * A merge asked from the open note's New. A log the agent only proposed
   * is kept first (on the pod: it goes into the note's New), then merged
   * with the rest: one press for a suggestion I agree with.
   */
  async function mergeFromNew(name: string, how: MergeHow) {
    const proposed = (recentNotes.find((r) => r.name === name)?.proposals ?? []).map((p) => p.thread);
    const keep = (how.only ?? []).filter((t) => proposed.includes(t));
    // Said at the press: keeping a matching log syncs with the pod first, and "Merging…" came
    // a second or two after the press (the developer, 2026-12-14).
    setMerge({ note: name, merged: null });
    try {
      for (const thread of keep) await api.noteKeep(name, thread);
      if (keep.length > 0) {
        await api.podSync().catch(() => undefined);
        await refreshNotes();
        await refreshNoteMeta();
      }
    } catch (e) {
      setMerge(null);
      fail(e);
      return;
    }
    await mergeNote(name, how);
  }

  /**
   * A log the agent proposed, kept without merging or dropped, from
   * its row in the note's New (epic proposals). The row changes at once;
   * the pod writes the note and the proposals, which are here after a
   * sync. Failed (offline), it is back.
   */
  async function answerProposal(note: string, thread: string, keep: boolean) {
    const before = recentNotes;
    setRecentNotes((all) => all.map((r) => (r.name === note ? { ...r, proposals: r.proposals.filter((p) => p.thread !== thread) } : r)));
    try {
      await (keep ? api.noteKeep(note, thread) : api.noteDrop(note, thread));
      await api.podSync().catch(() => undefined);
      await refreshNotes();
      if (keep && session.current.chat === note) await refreshNoteMeta();
    } catch (e) {
      setRecentNotes(before);
      fail(e);
    }
  }

  /**
   * The menu for a log (TOP-1, TOP-3): Route now, add it to a note, or
   * start one from it. From the notes button in its header.
   */
  function openEntryNotes(created: string, label: string, at: DOMRect, routing: EntryRouting) {
    const date = session.current.date;
    if (!date) return;
    setNoteMenu({
      kind: "entry",
      target: `${date}.md#${created.replace(" ", "T")}`,
      label,
      at: { x: at.left, y: at.bottom },
      inNotes: (dots[created] ?? []).map((d) => d.note),
      routing,
    });
  }

  /** A note's "T" held or right-clicked: its menu, with its name and Take out. */
  function openDotMenu(note: string, created: string, at: DOMRect) {
    const date = session.current.date;
    if (!date) return;
    const color = (dots[created] ?? []).find((d) => d.note === note)?.color ?? null;
    setNoteMenu({ kind: "dot", note, color, target: `${date}.md#${created.replace(" ", "T")}`, at: { x: at.left, y: at.bottom } });
  }

  /** A log put in a note's New by hand, or taken out of a note: the dots and counts read again, the change synced. */
  /** Done once what the last →N routing wrote on the pod is in my copy and the notes are read again. */
  const routeLanded = useRef<Promise<unknown>>(Promise.resolve());

  function noteChanged(change: Promise<boolean>) {
    void change
      .then(() => refreshNotes())
      .then(() => api.podSync())
      .catch(fail);
    // For a caller that says when the change itself is made (the notes menu's tick); its failure is said above.
    return change;
  }

  /** "Start a note from this": the Notes tab, its box with the log's words; the log goes in once it is made. */
  function startNoteFrom(label: string, target: string) {
    listUsed();
    setPaneTab("notes");
    paneOpensOn.current = "notes";
    setDayList("pinned");
    setNoteStart((s) => ({ label, target, n: (s?.n ?? 0) + 1 }));
  }

  /** Has the pod's agent fold the open note's New into its document, then syncs it here. */
  async function mergeNote(name: string, how: MergeHow = {}, undoFirst = false): Promise<boolean> {
    // Before the save: "Merging…" answers the press.
    setMerge({ note: name, merged: null });
    // The logs it may merge, to name the one it did (`NoteMerged`).
    const waiting = open?.note === name ? (open.noteNew ?? []).filter((l) => !l.left_out) : [];
    try {
      await flush();
      // "Say how": the last merge undone, its logs back in New, then merged again.
      if (undoFirst) await whenOnline(() => api.noteUndo(name));
      const done = await whenOnline(() => api.noteMerge(name, how));
      const { merged, left_out } = done;
      await api.podSync().catch(() => {});
      const went = done.logs ?? [];
      const one = merged === 1 ? (waiting.find((l) => l.target === went[0]) ?? (waiting.length === 1 ? waiting[0] : merge?.log)) : undefined;
      const log = one && { label: one.label, target: one.target };
      setMerge(merged > 0 || left_out > 0 ? { note: name, merged, log, leftOut: left_out, logs: went } : null);
      return true;
    } catch (e) {
      setMerge(null);
      fail(e);
      return false;
    }
  }

  /**
   * Takes a log out of a note (TOP-3): with a pod, what was merged from it
   * goes from the document too (the agent rewrites it, with Undo as a
   * merge); without one, its links and its rows only.
   */
  async function takeOutOfNote(name: string, target: string) {
    try {
      await flush();
      if (!podLink.connected) {
        await api.dismissFromNote(name, target);
      } else {
        if (session.current.chat === name) setMerge({ note: name, merged: null, tookOut: true });
        await whenOnline(() => api.noteTakeOut(name, target));
        await api.podSync().catch(() => {});
        if (session.current.chat === name) setMerge({ note: name, merged: 0, tookOut: true });
      }
      await refreshNoteMeta();
      await refreshNotes();
    } catch (e) {
      setMerge(null);
      fail(e);
    }
  }

  /**
   * A finished merge's line goes once the document changes after it (I
   * typed, a write-up came) or I leave the note (the developer, 2026-11-07:
   * it stayed for good): its Undo puts back the document from before the
   * merge only while it is as the merge wrote it, so it would only fail.
   */
  function doneWithMerge() {
    setMerge((m) => (m && m.merged !== null ? null : m));
  }

  async function undoMerge(name: string) {
    setMerge(null);
    try {
      await flush();
      await whenOnline(() => api.noteUndo(name));
      await api.podSync().catch(() => {});
    } catch (e) {
      fail(e);
    }
  }

  /** Has the pod's agent write note `name`'s summary again now (TC-8), then takes in what it wrote. */
  async function refreshSummary(name: string): Promise<string> {
    await flush();
    const outcome = await whenOnline(() => api.noteSummary(name));
    await api.podSync().catch(() => {});
    return outcome;
  }

  /** Whose note `name`'s line is on the pod, the agent's or mine (TC-9); with `handBack`, mine becomes the agent's to keep. My last edit of it is saved and synced first, so the pod judges the line as it is. */
  async function summaryOwner(name: string, handBack = false): Promise<string> {
    if (handBack) {
      await flush();
      await api.podSync().catch(() => {});
    }
    return api.noteLine(name, handBack);
  }

  /** The open day's dots read again from the notes. */
  async function refreshDots() {
    const date = session.current.date;
    if (!date) return;
    try {
      const found = await api.noteDots(date);
      if (session.current.date !== date) return;
      const byEntry: Record<string, NoteDot[]> = {};
      for (const d of found) (byEntry[d.created] ??= []).push({ note: d.note, color: d.color });
      // The same dots keep the same object, so the editor isn't told again.
      setDots((old) => (JSON.stringify(old) === JSON.stringify(byEntry) ? old : byEntry));
    } catch {
      // Kept as they were: the dots are a guide.
    }
  }

  async function refreshLists() {
    try {
      setLists(await api.reminderLists());
    } catch {
      // Kept as they were: the count is a guide, and the folder may be unreadable for a moment.
    }
  }

  /**
   * Runs the template for today after an automatic switch, once the user is
   * back (see `templateDue`). Returns whether it did.
   */
  function startTodayIfDue(): boolean {
    return startToday() !== null;
  }

  /** `startTodayIfDue`, with the reload to wait for; null if none was due. */
  function startToday(wait?: number): Promise<void> | null {
    const s = session.current;
    if (!s.templateDue || s.date !== s.today || s.mtime !== null || s.dirty) return null;
    s.templateDue = false;
    if (!s.template) return null;
    return loadDay(s.today, true, wait);
  }

  /** "Add today's sections": the template's sections, put into today's file, which has none. */
  async function addSections() {
    if (!(await leaveCurrentDay())) return;
    const s = session.current;
    const load = ++s.loads;
    try {
      const opened = await api.addSections(s.date);
      if (load === s.loads) showDay(s.date, opened);
    } catch (e) {
      fail(e);
    }
  }

  /**
   * Saves the current day first; refuses to leave it if that fails. A
   * template held back by its problems is never saved as it is: I keep
   * editing, or discard my changes.
   */
  async function leaveCurrentDay() {
    const s = session.current;
    // A reply or entry started and left empty goes with the page (entries.ts).
    if (viewRef.current) dropEmptyPost(viewRef.current);
    await flush();
    // A save that found the file changed on disk (the agent's answer just
    // synced, beside a mark or a word of mine not saved yet) takes the change
    // in and leaves the saving to a later turn, and one I typed during is
    // unsaved again: that turn is now. Leaving then said "unsaved changes"
    // with nothing to resolve (the developer, 2026-11-28, several times,
    // each as an answer landed).
    for (let again = 0; again < 3 && s.dirty && !s.conflict && !s.held; again++) await flush();
    if (s.dirty && s.held && !(await discardHeldTemplate())) {
      focusNote();
      return false;
    }
    if (s.dirty) {
      setError(t("This day has unsaved changes. Resolve them before switching."));
      return false;
    }
    if (s.editing && s.templateSaved && s.editing === s.template) await offerTemplateForToday();
    return true;
  }

  /**
   * Asks, for a template held back by its problems, whether to discard my
   * changes; if so, puts the file back as it was when I opened it (undoing
   * the saves made meanwhile). Returns whether it did; false means keep
   * editing.
   */
  async function discardHeldTemplate(): Promise<boolean> {
    const s = session.current;
    const discard = await ask({
      title: t("{name}.md has problems", { name: String(s.editing) }),
      message: t("It isn't saved until the lines marked in the template are fixed. Discarding puts the template back as it was when you opened it."),
      ok: t("Discard changes"),
      cancel: t("Keep editing"),
    });
    if (!discard) return false;
    const editing = s.editing!;
    return exclusive(async () => {
      try {
        if (s.templateSaved) s.mtime = await api.writeTemplate(editing, s.templateOpened, s.mtime, false);
        window.clearTimeout(s.timer);
        Object.assign(s, { dirty: false, held: false, templateSaved: false });
        setStatus("saved");
        return true;
      } catch (e) {
        fail(e);
        return false;
      }
    });
  }

  /**
   * After editing the active template: asks whether today follows it now
   * or from tomorrow, if that would change today. Today isn't open while
   * the template is, so Rust can write it.
   */
  async function offerTemplateForToday() {
    const s = session.current;
    s.templateSaved = false;
    try {
      if (!(await api.templateDiffers(s.today))) return;
      const apply = await ask({
        title: t("Apply your template changes to today too?"),
        message: t("Today's sections will follow the template. Sections you removed from it are removed from today, with anything written in them, and sections whose tool you changed are filled again. Your log entries stay as they are.\n\nOtherwise the changes apply from tomorrow."),
        ok: t("Apply to today"),
        cancel: t("From tomorrow"),
      });
      if (apply) await api.applyTemplate(s.today);
    } catch (e) {
      fail(e);
    }
  }

  async function openDay(date: string, wait?: number) {
    if (date === session.current.date) {
      focusNote();
      return;
    }
    if (await leaveCurrentDay()) await loadDay(date, true, wait);
  }

  /** To today, out of a search: "← Today" on a result gone into ends the search, and "← Search results" with it (the developer, 2026-12-12). */
  const openToday = () => toToday();
  const toToday = (wait?: number) => {
    leaveSearch();
    session.current.returnTo = null;
    return openDay(session.current.today, wait);
  };

  function closeDay() {
    setSearching(false);
    const s = session.current;
    window.clearTimeout(s.timer);
    Object.assign(s, { date: "", editing: null, list: null, memory: null, chat: null, held: false, mtime: null, dirty: false, conflict: false });
    void api.setOpenDay(null);
    setOpen(null);
    setStatus("saved");
    setNewDay(false);
  }

  async function refreshDays() {
    try {
      // Read are the days the list shows, the folded months opened, and the open day's month (its subtitle and its row).
      const open = session.current.date?.slice(0, 7);
      const days = await api.listDays(daysShownRef.current, [...monthsToggledRef.current, ...(open ? [open] : [])]);
      setJournal((v) => v && { ...v, days });
    } catch (e) {
      if (!(isApiError(e) && e.kind === "no_journal")) fail(e);
    }
  }

  /** Asks Rust for the journal's date and reacts if the day has changed. */
  async function checkToday() {
    const s = session.current;
    const now = await api.today();
    if (now === s.today) return;
    const previous = s.today;
    s.today = now;
    setToday(now);
    if (!previous || s.date !== previous) return;
    // The open day is no longer today. If nothing was written in it, move on
    // quietly; otherwise leave it open and offer the new today.
    if (s.mtime === null && !s.dirty) await loadDay(now, false);
    else {
      setNewDay(now > previous ? "later" : "earlier");
      // A phone's app on the screen is in use, and today is its next page: made while I read the banner. Not on a
      // computer, whose window may be up all night (`templateDue`: no tools unattended).
      if (isPhone && now > previous && document.visibilityState === "visible") void api.startDay(now, 0).catch(() => {});
    }
  }

  /** Reads the open journal's settings; picks up hand edits too. */
  async function loadSettings() {
    try {
      const loaded = await api.getSettings();
      session.current.dayStart = loaded.day_start;
      session.current.template = loaded.template;
      setSettings(loaded);
    } catch (e) {
      setSettings(null);
      if (!(isApiError(e) && e.kind === "no_journal")) fail(e);
    }
  }

  async function changeDayStart(hour: number) {
    try {
      const saved = await api.setSetting("day_start", hour);
      session.current.dayStart = saved.day_start;
      setSettings(saved);
      await checkToday();
    } catch (e) {
      fail(e);
      void loadSettings();
    }
  }

  /**
   * Saves a setting that applies at once: unlike the day start, these don't
   * change which day is open. The template applies from the next new day.
   */
  async function changeSetting<K extends "template" | "week_start" | "name" | "triggers" | "keep_prompts" | "day_summaries">(key: K, value: JournalSettings[K]) {
    try {
      const saved = await api.setSetting(key, value);
      session.current.template = saved.template;
      setSettings(saved);
      // The day list's rows, and the open day's words under its date, are Rust's by this setting.
      if (key === "day_summaries") await refreshDays();
    } catch (e) {
      fail(e);
      void loadSettings();
    }
  }

  // The app's own update (Update.tsx): Rust looks and installs; a restart saves the open note first.
  const update = useUpdate();
  const restartUpdated = async () => {
    await flush();
    if (session.current.dirty) return setError(t("Unsaved changes could not be saved, so Todayd did not restart."));
    await api.updateRestart();
  };
  const updateActions: UpdateActions = {
    check: () => void api.updateCheck().catch(fail),
    // One question, then the update and the restart with no more asked (the developer, 2026-12-23).
    install: () =>
      void (async () => {
        if (!(await ask({ title: t("Update and restart?"), ok: t("Update"), cancel: t("Not now") }))) return;
        if ((await api.updateInstall()).step === "ready") await restartUpdated();
      })().catch(fail),
    notes: () => void api.updateNotes().catch(fail),
    restart: () => void restartUpdated().catch(fail),
  };

  // Over the search field of a day and of a note, only with something to say.
  const updateLine = updateShows(update) ? <UpdateLine status={update} actions={updateActions} /> : undefined;

  function openSettings(section: SettingsSection) {
    setPendingDayStart(null);
    setSettingsOpen(section);
    void loadSettings();
  }
  const openSettingsRef = useRef(openSettings);
  openSettingsRef.current = openSettings;

  /**
   * Closes settings, applies a changed day start, and puts the keyboard focus
   * back in the note. The day start waits for this so that trying hours in the
   * list doesn't switch the open day back and forth.
   */
  async function closeSettings() {
    const pending = pendingDayStartRef.current;
    setPendingDayStart(null);
    setSettingsOpen(null);
    focusNote();
    if (pending !== null && pending !== session.current.dayStart) await changeDayStart(pending);
  }

  /**
   * Runs a pod command that syncs (settings' Connect and Sync now). The open
   * day is saved first, so its edits count as this computer's. What the
   * sync wrote is taken in on its `pod-synced` event (`tookSync`).
   */
  // `<T,>` makes this generic: it returns whatever the command returns.
  async function syncPod<T,>(run: () => Promise<T>): Promise<T> {
    await flush();
    return run();
  }

  /**
   * After any sync (live, or from settings): takes in what it wrote or
   * deleted: the day list, the settings, and the open day, merged with
   * what is being typed in it.
   */
  function tookSync({ last }: PodStatus) {
    checkSynced();
    took([...(last?.received ?? []), ...(last?.removed ?? []), ...(last?.merged ?? [])]);
  }

  /** Takes in the files of the open journal that a sync, or Rust by itself, wrote (`touched`, by path). */
  function took(touched: string[]) {
    const s = session.current;
    if (touched.length === 0) return;
    void refreshDays();
    if (touched.includes(".todayd.json")) void loadSettings();
    if (s.date && touched.includes(`${s.date}.md`)) void (s.coming ? dayMade(s.date) : takeInFromDisk());
    if (touched.some((path) => path.startsWith("reminders/") || path.startsWith("jobs/"))) void refreshLists();
    if (touched.some((path) => path.startsWith("articles/") || path === ".todayd/readable.json")) {
      // One read on another device changes no address kept: the count in the pane is told all the same.
      void refreshKept().then(() => window.dispatchEvent(new CustomEvent(ARTICLES_CHANGED)));
    }
    if (s.memory && touched.includes(`${fileKey(s.memory)}.md`)) void takeInFromDisk();
    // The pod's proposals too: its file is what Recent's "to check" reads.
    if (touched.some((path) => path.startsWith("notes/") || path === ".todayd/proposals.json")) void refreshNotes();
    if (s.chat && touched.includes(`${threadsKey(s.chat)}.md`)) void takeInFromDisk();
    if (s.chat && touched.includes(`notes/${s.chat}.md`)) {
      void refreshNoteMeta();
      setDocVersion((v) => v + 1);
    }
    if (s.list && touched.includes(listPath(s.list))) {
      if (listMarkdownRef.current) void takeInFromDisk();
      else setListVersion((v) => v + 1);
    }
    const view = viewRef.current;
    if (view && s.date && !s.editing && touched.some((path) => path.startsWith(".todayd/conflicts/"))) {
      loadConflicts(view, s.date).catch(fail);
    }
    // A change the agent drafted to the template or the skill that is open.
    if (view && touched.some((path) => path.startsWith(".todayd/conflicts/"))) {
      if (s.editing) loadConflicts(view, `.todayd/templates/${s.editing}`).catch(fail);
      else if (takesSuggestions(s.memory)) loadConflicts(view, fileKey(s.memory!)).catch(fail);
    }
    // A note's write-up (TOP-5): its suggestions in the document, and a merge's Undo past.
    if (s.chat && touched.some((path) => path.startsWith(".todayd/conflicts/"))) {
      setDocVersion((v) => v + 1);
      doneWithMerge();
    }
  }

  /** Asks whether the open day has reached the pod, for the footer's "Synced". */
  function checkSynced() {
    const date = session.current.date;
    if (!date) return;
    api
      .daySynced(date)
      .then((synced) => {
        if (session.current.date === date) setDaySynced(synced === true);
      })
      .catch(() => setDaySynced(false));
  }

  /** Starts live sync for a journal just opened, if it has a pod. The outcome shows in settings. */
  function syncOnOpen() {
    api
      .podStart()
      .then(({ connected, online, full, why }) => {
        setPodLink({ connected, online, full, why });
        podWay(connected);
      })
      .catch(fail);
  }

  /** With no pod, a `//` post is shown the way to one (send.ts): settings' Pod, the join's form on a device with none. */
  function podWay(connected: boolean) {
    const offer = agentOffer.current;
    if (connected || localAgent.current) setWayToPod(null);
    else if (offer) setWayToPod(() => setOfferShown(offer), t("Pick an AI assistant…"));
    else setWayToPod(() => openSettingsRef.current("join"));
  }

  /**
   * Switches to the journal `choose` returns (`null`: the user cancelled).
   * Whether it did.
   */
  async function switchJournal(choose: () => Promise<JournalInfo | null>): Promise<boolean> {
    if (!(await leaveCurrentDay())) return false;
    try {
      const chosen = await choose();
      if (chosen) {
        closeDay();
        // Not known for this journal until its pod is asked (`syncOnOpen`).
        setWayToPod(null);
        setJournal(chosen);
        // Another journal can have another day start, and so another today.
        await loadSettings();
        await checkToday();
        await loadDay(session.current.today);
        syncOnOpen();
        return true;
      }
    } catch (e) {
      fail(e);
    }
    return false;
  }

  /**
   * A tapped reminder notification (the phone; notifications.rs): its
   * journal and its list, where the reminder is (the developer, 2026-11-06:
   * a tap lands on the reminders page; the entry is a click away there).
   */
  async function openNotificationTap() {
    const tap = await api.takeNotificationTap();
    if (!tap) return;
    // Asked of Rust: the page's state may not have caught up yet at a start.
    const isOpen = (await api.knownJournals()).some((k) => k.open && k.path === tap.journal);
    if (!isOpen && !(await switchJournal(() => api.openKnownJournal(tap.journal)))) return;
    if (settingsOpen !== null) await closeSettings();
    leaveSearch();
    // A job's notification (JOB-5) opens today, at the thread when it is on
    // today: the answer is posted there, or on today.
    if (tap.list === JOBS) {
      const today = session.current.today;
      const link = tap.context?.startsWith(`${today}.md`) ? await api.dayLink(tap.context).catch(() => null) : null;
      if (link) await openDayLink(link);
      else await openToday();
      return;
    }
    await openList(tap.list);
  }
  const openTapRef = useRef(openNotificationTap);
  openTapRef.current = openNotificationTap;

  /**
   * Something shared from another app on the phone (share.rs): a new entry
   * on today with its images, files and words, and a reply started under it, so a
   * note or a `//` question can follow (the developer, 2026-11-06). Into the
   * journal open, on the day it is now: the day is asked first, since a
   * share is often the first thing the app hears after a night (share.ts,
   * `todaysEditor`).
   */
  async function openShare() {
    const share = await api.takeShare();
    if (!share) return;
    if (settingsOpen !== null) await closeSettings();
    leaveSearch();
    // Its editor isn't made anew under it, should the day come in meanwhile.
    session.current.holdPage = true;
    try {
      await putShare(share);
    } finally {
      session.current.holdPage = false;
    }
  }

  /** `openShare`'s work: today's editor, the files added, the entry. */
  async function putShare(share: Share) {
    const view = await todaysEditor({
      checkToday,
      startToday: () => startToday(START_WAIT_MS),
      openToday: () => toToday(START_WAIT_MS),
      today: () => session.current.today,
      date: () => session.current.date,
      opened: () => session.current.nextId,
      view: () => viewRef.current,
    });
    if (!view) {
      setError(t("Couldn't open today to add what was shared."));
      return;
    }
    const today = session.current.today;
    // A file that is no image travels to the pod, which can take a while (the footer's "Adding…").
    if (share.files.length) setAddingPhotos(true);
    const added = await addSharedFiles(today, share).finally(() => setAddingPhotos(false));
    const body = shareBody(share, added.added.map((a) => a.markdown));
    if (added.refused.length) setError(t("Not added: {files}", { files: added.refused.join(", ") }));
    if (addSharedEntry(view, today, session.current.dayStart, body)) view.focus();
  }
  /**
   * A passage quoted from an article (Reader.tsx) or a note's document ("Post selection to today", a phone's chip):
   * posted on today while I read on (the developer, 2026-12-12: going to today at once "disrupts my reading"; until
   * then the reader closed and the cursor waited under the quote). `text` is the quote and its link (`commentQuote`).
   * Rust writes it in today's file (`post_quote`): joined to the day's last entry when that quotes the same page,
   * else an entry of its own. Today's editor, if it is the page under the reader, takes it in as after a sync, its
   * own edits saved first. Then a chip says so for a few seconds, where the selection is (or `at`), and is the way
   * to today, at the entry.
   */
  async function quoteOnToday(text: string, at?: { x: number; y: number }) {
    const where = at ?? selectionPoint() ?? { x: window.innerWidth / 2, y: window.innerHeight - 96 };
    try {
      await flush();
      const { date, time } = await api.postQuote(text);
      took([`${date}.md`]);
      if (podLink.connected) void api.podSync().catch(() => {});
      window.clearTimeout(postedTimer.current);
      setPosted({ ...where, target: `${date}.md#${time}` });
      postedTimer.current = window.setTimeout(() => setPosted(null), POSTED_STAYS_MS);
    } catch (e) {
      fail(e);
    }
  }
  /** The chip's press: the reader closed, today open at the entry the quote is in. */
  function goToPosted() {
    const target = posted?.target;
    window.clearTimeout(postedTimer.current);
    setPosted(null);
    if (!target) return;
    setReading([]);
    void openTarget(target, (link) => void openDayLink(link), false, (f) => void openFileLink(f)).catch(fail);
  }
  /**
   * A search goes on, on today (docs/epics/search-answers.md, ASK-5): a new
   * entry there (`askText`): the question as a request to the agent, or,
   * when search answered, the search and its answer quoted and the trigger
   * under them; the cursor at its end, in the editor. Not sent: Ask is mine to press, and the entry is mine to change
   * or delete first.
   */
  async function askOnToday(question: string, answer: string | null) {
    setReading([]);
    if (settingsOpen !== null) await closeSettings();
    leaveSearch();
    session.current.returnTo = null;
    const view = await todaysEditor({
      checkToday,
      startToday,
      openToday,
      today: () => session.current.today,
      date: () => session.current.date,
      opened: () => session.current.nextId,
      view: () => viewRef.current,
    });
    if (!view) return setError(t("Couldn't open today to ask there."));
    view.focus();
    if (!quoteOnDay(view, session.current.today, session.current.dayStart, askText(triggers[0] ?? "//", question, answer))) setError(t("Today can't be written in: the question wasn't put there."));
  }

  /** Opens a link of a search's answer: a day at its entry or a note in the results' place, as a result gone into; a web page in the browser. */
  function openAnswerLink(target: string) {
    const inPlace = () => {
      session.current.resultOpened = true;
      setResultsHidden(true);
    };
    void openTarget(
      target,
      (link) => {
        inPlace();
        void openDayLink(link);
      },
      false,
      (f) => {
        inPlace();
        void openFileLink(f);
      },
    ).catch(fail);
  }
  const openShareRef = useRef(openShare);
  openShareRef.current = openShare;

  /**
   * Remove from this device (PJ-4), after asking: off the list, and
   * disconnected if it is on a pod. Its folder stays; removing the open
   * one leads back to the first-start screen.
   */
  async function forgetJournal(path: string) {
    try {
      const known = (await api.knownJournals()).find((k) => k.path === path);
      if (!known) return;
      const copies = !known.found
        ? t("Its folder wasn't found at {path}.", { path })
        : known.pod
          ? t("The pod keeps it, and your other devices go on syncing with it. The folder here stays as it is: {path}.", { path })
          : isPhone
            ? // The app's storage, which no file manager reaches: its folder is deleted from settings.
              t(`It is on this phone only, so its folder is its only copy: it stays. To delete it, use "folders no journal uses" in settings, under Journal.`)
            : t("It is on this computer only, so its folder is its only copy: it stays as it is, at {path}. To delete it, use your file manager.", { path });
      const leaves = isPhone
        ? known.pod
          ? t("It leaves this phone's list of journals and stops syncing here.")
          : t("It leaves this phone's list of journals.")
        : known.pod
          ? t("It leaves this computer's list of journals and stops syncing here.")
          : t("It leaves this computer's list of journals.");
      const yes = await ask({
        title: isPhone ? t(`Remove "{name}" from this phone?`, { name: known.name }) : t(`Remove "{name}" from this computer?`, { name: known.name }),
        message: `${leaves} ${copies}`,
        ok: t("Remove"),
        cancel: t("Cancel"),
      });
      if (!yes) return;
      if (known.open) {
        await closeSettings();
        if (!(await leaveCurrentDay())) return;
      }
      if (await api.forgetJournal(path)) {
        closeDay();
        setJournal(null);
        setPodLink({ connected: false, online: false });
        await showWelcome();
      }
    } catch (e) {
      fail(e);
    }
  }

  /**
   * The open journal was closed in Rust (unticked under Pod, PJ-9: its
   * folder deleted): another journal of this device opens, with settings
   * open again on it, as the design has it (the developer, 2026-11-20: the
   * welcome screen was taken for the app starting over). With none left,
   * the welcome screen.
   */
  async function journalClosed() {
    try {
      // Its day is gone with its folder: nothing to save on the way out.
      closeDay();
      setPodLink({ connected: false, online: false });
      const other = (await api.knownJournals()).find((k) => k.found && !k.open);
      if (other) {
        const wasOpen = settingsOpenRef.current;
        // Closed without applying a day start picked for the journal gone.
        setPendingDayStart(null);
        setSettingsOpen(null);
        if ((await switchJournal(() => api.openKnownJournal(other.path))) && wasOpen) openSettings("general");
        return;
      }
      setJournal(null);
      await showWelcome();
    } catch (e) {
      fail(e);
    }
  }

  /**
   * Shows the welcome screen with no journal open: the journals this
   * computer knows to pick from, or with none the two choices.
   */
  async function showWelcome() {
    const found = (await api.knownJournals()).filter((k) => k.found);
    setKnown(found);
    setWelcome(found.length > 0 ? "known" : "choose");
  }

  const pickJournal = async () => void (await switchJournal(api.pickJournal));
  const openDefaultJournal = async () => void (await switchJournal(api.createDefaultJournal));
  const openPodJournal = async (journal: PodJournal) => void (await switchJournal(() => api.podOpenJournal(journal)));
  /**
   * An invitation's first journal (beta-first-start.md, START-1): made here
   * and put on the pod the invitation made, with no step of its own. A pod
   * that can't take it yet (the service full, no network) leaves the
   * journal open on this device and says why; it is remembered as waiting
   * (firstjournal.ts) and goes up by itself once the pod can be reached.
   */
  const openFirstOnPod = async (joined: Joined) => {
    let root = "";
    let failed: unknown = null;
    // Made and put on the pod before the page opens a day of it: connecting moves its folder into the pod's,
    // and a day open meanwhile was left on the old folder (a try on a foldable phone, 2026-12-01: "This
    // day has unsaved changes", then "No folder is open").
    await switchJournal(async () => {
      const journal = await api.createDefaultJournal();
      root = journal.root;
      try {
        const status = await api.podConnect();
        // Its folder moved into the pod's: it is opened there.
        return status.moved_to ? await api.openKnownJournal(status.moved_to) : journal;
      } catch (e) {
        failed = e;
        return journal;
      }
    });
    if (failed) {
      waitForPod(root);
      setFirstWaiting((n) => n + 1);
      const why = { reason: isApiError(failed) ? failed.message : String(failed), pod: joined.pod };
      setError(isPhone ? t("Your journal is on this phone only for now: {reason}. It goes on {pod} by itself once the pod can be reached.", why) : t("Your journal is on this computer only for now: {reason}. It goes on {pod} by itself once the pod can be reached.", why));
    }
  };
  /**
   * The first journal still waiting for its pod (firstjournal.ts): tried
   * again when the app comes back into view and every minute, quietly.
   */
  /** Counted up when a journal starts waiting, so the tries below begin. */
  const [firstWaiting, setFirstWaiting] = useState(0);
  const putUpFirst = () =>
    putUpWaiting(
      journal?.root,
      () => syncPod(() => api.podConnect()),
      async (movedTo) => {
        setError(null);
        // Its folder moved into the pod's: it is opened there.
        if (movedTo) await switchJournal(() => api.openKnownJournal(movedTo));
        else syncOnOpen();
      },
    );
  const putUpFirstRef = useRef(putUpFirst);
  putUpFirstRef.current = putUpFirst;
  useEffect(() => {
    if (!firstWaits(journal?.root)) return;
    const tryIt = () => void putUpFirstRef.current();
    const timer = window.setInterval(tryIt, 60_000);
    window.addEventListener("focus", tryIt);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("focus", tryIt);
    };
  }, [journal?.root, firstWaiting]);

  /**
   * Back to the note after something else had the focus. On a phone the
   * focus would bring up the keyboard, so there only a touch in the note
   * starts editing.
   */
  function focusNote() {
    if (!isPhone) viewRef.current?.focus();
  }

  // Opening a day from the list is often a preview, so the list stays open
  // until the user actually works in the note (types, scrolls, clicks), and
  // then closes a few seconds later. Using the list again cancels that.
  function noteUsed() {
    if (dayListRef.current === "closed" || closeTimer.current || pinnedNow()) return;
    closeTimer.current = window.setTimeout(() => {
      closeTimer.current = 0;
      setSlowClose(true);
      setDayList("closed");
    }, LIST_LINGER_MS);
  }

  function listUsed() {
    window.clearTimeout(closeTimer.current);
    closeTimer.current = 0;
  }

  /**
   * Opens a day picked in the list. The list stays open (a list opened by the
   * pointer stops closing on its own) and keeps the keyboard focus, so the
   * next day can be picked with the arrow keys.
   */
  function openFromList(date: string) {
    listUsed();
    // Before the pane's state: `leaveSearch` closes it over a narrow window.
    endSearch();
    setDayList(isNarrow() ? "closed" : "pinned");
    if (date !== session.current.date) void openDay(date);
  }

  /**
   * A page picked in the left pane ends a search and closes the reader: its results lie over the
   * page, so the day or the note picked opened under them and the press
   * seemed to do nothing (the developer, 2026-12-12). The day open under
   * the search too, which nothing else would show.
   */
  function endSearch() {
    // The reader lies over the page as a search does: with the day picked already the page under an article,
    // nothing closed it and the press did nothing (the developer, the same day: Today, from an article).
    if (readingRef.current.length) setReading([]);
    // The graph too: a page picked that was already the one under it changed nothing, and the graph stayed.
    if (graphOpenRef.current) setGraphOpen(false);
    if (!searchingRef.current) return;
    leaveSearch();
    session.current.returnTo = null;
  }

  /**
   * Switches the left pane's tab, and the main view with it when it shows
   * something of another tab, so what the tab lists is at once behind it:
   * Reminders opens the first list (the default one comes first) if no list
   * is open (the developer, 2026-11-06: the main view stayed on the day);
   * Notes the first active note, as listed (Recent's first while it is
   * unfolded), if no note is open; Days
   * today, from a list, a note or the memory (the developer, 2026-11-08: all
   * three tabs alike). A day already open stays, as an open list or note
   * does. The pane stays open: on a phone it lies over the view, and another
   * item is a tap away.
   */
  function pickPaneTab(tab: PaneTab) {
    listUsed();
    setPaneTab(tab);
    const s = session.current;
    const first = listsRef.current[0];
    // The first the pane lists, not the first file: the pane follows its index.
    const note = firstNoteShown(notesRef.current, paneShown.current.pane, paneShown.current.trail, paneShown.current.recent);
    // With results showing the page is under them: nothing is opened there unseen, and the tab only lists.
    if (searchingRef.current && !resultsHiddenRef.current) return;
    if (tab === "reminders" && first && !s.list) void openList(first.name);
    if (tab === "notes" && note && !s.chat) void openNote(note);
    if (tab === "days" && s.today && (s.list || s.chat || s.memory)) void openDay(s.today);
  }

  /**
   * Opens the left pane on a tab: the Notes and Reminders buttons in a
   * day's corner. A closed pane opens on it (`paneOpensOn`) and the tab
   * shows, the day staying in the main view: the notes or lists with their
   * counts are what I look at first, and I pick one if I need it (the
   * developer, 2026-11-08; at first the tab was picked as a click on it is,
   * which opened the first note or list over the day).
   */
  function openPaneOn(tab: PaneTab) {
    // On a narrow window the results fill it.
    if (searchingRef.current && isNarrow()) return;
    listUsed();
    if (dayListRef.current === "closed") {
      paneOpensOn.current = tab;
      setDayList("pinned");
      void refreshDays();
    }
    setPaneTab(tab);
  }

  /** Opens a reminder list picked in the left pane, as `openFromList` a day. */
  function openListFromPane(name: string) {
    listUsed();
    endSearch();
    setDayList(isNarrow() ? "closed" : "pinned");
    if (name !== session.current.list) void openList(name);
  }

  /** Opens the Articles page from the pane's top row, as a page picked there: over whatever is shown. */
  function openArticlesFromPane() {
    listUsed();
    endSearch();
    setDayList(isNarrow() ? "closed" : "pinned");
    setReading([{ list: true }]);
  }

  /** Opens a note picked in the left pane, as `openListFromPane` a list. */
  function openNoteFromPane(name: string) {
    listUsed();
    endSearch();
    setDayList(isNarrow() ? "closed" : "pinned");
    void openNote(name);
  }

  /** Closes the day list (not a pinned one) and puts the keyboard focus back in the note. */
  function closeDays() {
    listUsed();
    if (!pinnedNow()) setDayList("closed");
    focusNote();
  }

  // A swipe to the left closes the list, as soon as the finger has moved far
  // enough: touch events are used since the list's own scrolling can take
  // over a gesture before it ends.
  const listSwipe = {
    onTouchMove: (e: React.TouchEvent) => {
      if (swipeStart.current && swipedLeft(swipeStart.current, e.touches[0])) {
        swipeStart.current = null;
        closeDays();
      }
    },
  };

  // The pointer has to rest a moment on the edge (so crossing it on the way
  // somewhere else doesn't open the list), and the list closes a moment after
  // the pointer leaves (so a small overshoot doesn't close it).
  function hoverEdge(entered: boolean) {
    // A tap also sends these, ahead of its click.
    if (isPhone) return;
    window.clearTimeout(hoverTimer.current);
    if (!entered) return;
    hoverTimer.current = window.setTimeout(() => {
      listUsed();
      setDayList((mode) => (mode === "closed" ? "peek" : mode));
      void refreshDays();
    }, 150);
  }

  function hoverList(entered: boolean) {
    if (isPhone) return;
    window.clearTimeout(hoverTimer.current);
    if (entered) return;
    hoverTimer.current = window.setTimeout(
      () => setDayList((mode) => (mode === "peek" ? "closed" : mode)),
      300,
    );
  }

  /**
   * Opens search all days over the page (the left pane stays as it is on a
   * window wide enough for both), or puts the focus back in its box if it
   * is open.
   */
  function openSearch(fresh = false) {
    if (searchingRef.current && !fresh) {
      setResultsHidden(false);
      setSearchFocus((n) => n + 1);
      return;
    }
    // A new search: one still open (its results hidden behind a result I
    // opened) is let go, its words with it (the developer, 2026-11-08: the
    // day's Search field brought back the last search's words).
    if (searchingRef.current) {
      leaveSearch();
      setSearchRun((n) => n + 1);
    }
    const s = session.current;
    s.returnTo = s.chat ? { note: s.chat } : s.list ? { list: s.list } : s.memory ? { memory: s.memory } : { date: s.date || s.today };
    s.resultOpened = false;
    listUsed();
    if (isNarrow()) setDayList("closed");
    setSearching(true);
  }

  /**
   * Closes search (its ×, Esc, a phone's ←). With a result opened, it stays
   * on it: that is where I was going (the developer, 2026-11-08: a result
   * picked, then × to close the list, went back to today; the same for a
   * note's or a reminder's). With none, it goes back to where I was when
   * it opened: the day, or the note, list or memory file.
   */
  async function closeSearch() {
    const s = session.current;
    leaveSearch();
    const back = s.resultOpened ? null : s.returnTo;
    s.returnTo = null;
    if (back?.note && back.note !== s.chat) await openNote(back.note);
    else if (back?.list && back.list !== s.list) await openList(back.list);
    else if (back?.memory && back.memory !== s.memory) await openMemory(back.memory);
    else if (back?.date && back.date !== s.date) await openDay(back.date);
    else focusNote();
  }

  /**
   * Closes the search view where it is, without going back to the day it
   * was opened from, and the left pane over a narrow window: for what
   * opens a place of its own (a share, a
   * notification; the developer, 2026-11-07: a tweet shared while searching
   * was posted under the results, out of sight).
   */
  function leaveSearch() {
    // The left pane over the page on a narrow window would hide it too.
    if (isNarrow() && dayListRef.current !== "closed") setDayList("closed");
    if (!searchingRef.current) return;
    setSearching(false);
    setResultsHidden(false);
    session.current.reveal = null;
    const view = viewRef.current;
    if (view) clearSearchMarks(view);
  }

  /** Back from a result gone into to the results as they were, the keyboard in their box. */
  function backToResults() {
    setResultsHidden(false);
    setSearchFocus((n) => n + 1);
  }

  /** Shows a search result: its day, scrolled to it, its matches highlighted. */
  async function showResult(result: SearchResult, query: string, go: boolean) {
    const s = session.current;
    s.resultOpened = true;
    // Results fill a narrow window: the day takes their place.
    if (go) setResultsHidden(true);
    s.reveal = { date: result.date, kind: result.kind, ordinal: result.ordinal, query, go };
    if (result.date === s.date && viewRef.current) revealIn(viewRef.current);
    // The editor of the day calls `revealIn` once it is mounted.
    else if (await leaveCurrentDay()) await loadDay(result.date);
  }

  /** Shows a note found by search (TOP-7): its page, its document at the section, the words highlighted. */
  async function showNoteResult(found: NoteFound, words: string, go: boolean) {
    session.current.resultOpened = true;
    if (go) setResultsHidden(true);
    session.current.reveal = null;
    setNoteReveal((r) => ({ line: found.line, words, n: (r?.n ?? 0) + 1 }));
    await openNote(found.note);
  }

  /** Shows an article found by search in the reader, or the list of articles (`null`); on a narrow window the results give it the room. */
  function showArticleResult(name: string | null, go: boolean) {
    session.current.resultOpened = true;
    if (go) setResultsHidden(true);
    setReading([name === null ? { list: true } : { article: name }]);
  }

  /** Shows a reminder found by search: its list, the reminder flashed. */
  async function showReminderResult(found: ReminderFound, go: boolean) {
    session.current.resultOpened = true;
    if (go) setResultsHidden(true);
    session.current.reveal = null;
    setReminderFlash((f) => ({ line: found.line, n: (f?.n ?? 0) + 1 }));
    await openList(found.list);
  }

  /** Shows a row of a week's plan found by search: the plan, on its week. */
  // Today's card against the page, while this week's plan is open: on any scroll or resize, and on a
  // slow tick for what moves it without one (rows typed, the page's editor made a moment later).
  const planOpen = open?.plan && open.plan.week === open.plan.this_week ? open.plan.today : null;
  useEffect(() => {
    if (!planOpen) return setTodayAway(null);
    const check = () => {
      const view = viewRef.current;
      const card = view && sectionSpans(view.state.doc).find((c) => c.fields.id === planOpen);
      if (!view || !card) return;
      const page = view.scrollDOM.getBoundingClientRect();
      // The card's bar has the air over a day in it (`.cm-section-planned`), which may be out of sight.
      const top = view.documentTop + view.lineBlockAt(card.from).top + 30;
      const bottom = view.documentTop + view.lineBlockAt(card.textEnd).bottom;
      setTodayAway(top < page.top - 1 ? "up" : bottom > page.bottom + 1 ? "down" : null);
    };
    check();
    document.addEventListener("scroll", check, true);
    window.addEventListener("resize", check);
    const tick = window.setInterval(check, 500);
    return () => {
      document.removeEventListener("scroll", check, true);
      window.removeEventListener("resize", check);
      window.clearInterval(tick);
    };
  }, [planOpen]);

  async function showPlanResult(found: PlanFound, go: boolean) {
    const s = session.current;
    s.resultOpened = true;
    if (go) setResultsHidden(true);
    s.reveal = null;
    s.fact = null;
    // Open already: opening it again would take the keyboard from the search box, which only Enter should.
    if (s.memory !== planFile(found.week) || go) await openPlan(found.week);
  }

  /**
   * Opens a link to a day of the journal (`2026-10-12.md#09:12`), clicked in
   * the note or chosen from its menu: the day, scrolled to the entry or
   * section the link names.
   */
  async function openDayLink(link: DayLink) {
    const s = session.current;
    // ISO dates compare chronologically as strings.
    if (link.date > s.today) {
      setError(t("That day hasn't come yet."));
      return;
    }
    s.reveal = null;
    s.linkTo = link;
    if (link.date === s.date && viewRef.current) revealIn(viewRef.current);
    // The editor of the day calls `revealIn` once it is mounted.
    else if (await leaveCurrentDay()) await loadDay(link.date);
    else s.linkTo = null;
  }

  /**
   * Opens the day a reminder came from, at its entry, from the list open
   * (REM-3): the day's header then has the way back to the list.
   */
  async function openReminderSource(link: DayLink) {
    const from = session.current.list;
    await openDayLink(link);
    if (from && session.current.date === link.date) {
      backKind.current = "list";
      setBackTo(from);
    }
  }

  /**
   * Opens a link in a day to a day (Copy link's, the agent's): the day's
   * header then has the way back to the post I followed it from, its thread
   * open again as I left it and the page where I was reading (the developer,
   * 2026-11-21: "the linked one should have a back button").
   */
  async function openDayFromDay(link: DayLink) {
    const s = session.current;
    const view = viewRef.current;
    if (!view || !s.date) return openDayLink(link);
    const created = openThreadEntry(view.state) ?? entryHere(view.state)?.created ?? null;
    const origin: DayBack = {
      link: { date: s.date, anchor: created ? created.replace(" ", "T") : null },
      thread: !!openThreadEntry(view.state),
      at: topLine(view),
      prior: ways(),
    };
    // The same day, its thread left: back is to it.
    if (link.date === s.date) closeThread(view);
    await openDayLink(link);
    if (session.current.date !== link.date) return;
    dayBack.current = origin;
    backKind.current = "day";
    setBackTo(origin.thread ? t("Thread") : origin.link.date === link.date ? t("Back") : dayWords(origin.link.date));
  }

  /** Opens a log waiting in the open note's New, in its day; the way back is to the note. */
  async function openNoteSource(target: string) {
    const link = await api.dayLink(target);
    if (link) await openDayFromNote(link);
  }

  /**
   * Opens a day from a link on the open note's page (its New, its document,
   * a merge's note, its chat): the day's header then has the way back to
   * the note (the developer, 2026-11-09: a link in a document opened the
   * day with no way back but the Notes tab).
   */
  /**
   * Opens a row of a note's Sources or Linked from (epic links, LINK-6) by
   * its target from the journal's root: a log or a day in its day, a note
   * at its heading, each with the way back to this note; a page in the browser.
   */
  async function openNoteLink(kind: "log" | "day" | "note" | "web", target: string) {
    if (kind === "web") {
      // A page with a kept article opens it, here; one that reads better on the web, there.
      const kept = readHere(target);
      if (kept) return setReading((r) => [...r, { article: kept }]);
      return readableAt(target) ? setReading((r) => [...r, { fetching: target }]) : api.openLink(target);
    }
    if (kind === "note") {
      const [path, anchor] = target.split("#");
      const name = path.replace(/^notes\//, "").replace(/\.md$/, "");
      return openFileLink({ kind: "note", name, anchor: anchor ? `#${anchor}` : undefined });
    }
    const link = await api.dayLink(target);
    if (link) await openDayFromNote(link);
  }

  async function openDayFromNote(link: DayLink) {
    const from = session.current.chat;
    await openDayLink(link);
    if (from && session.current.date === link.date) {
      backKind.current = "note";
      setBackTo(from);
    }
  }

  /**
   * Opens a journal file a link names: a memory file, or a note,
   * remembering the thread or note chat the link was in, or `from`, the
   * link to where a workflow was asked for (the Workflows view's links).
   */
  async function openFileLink(f: JournalFile, from?: string) {
    // A kept article, or their list: in the reader, over the page.
    if (f.kind === "article") return setReading((r) => [...r, { article: f.name, ...(f.anchor ? { section: f.anchor } : {}), ...(f.passage ? { passage: f.passage } : {}) }]);
    if (f.kind === "articles") return setReading((r) => [...r, { list: true }]);
    // A page judged readable, not kept yet: the pod keeps it now, and it opens when it has.
    if (f.kind === "page") return setReading((r) => [...r, { fetching: f.name }]);
    if (f.kind === "workflows") return setWorkflowsOpen(true);
    // The active template's editor, where a change the agent drafted waits.
    if (f.kind === "template") return settings?.template ? void editTemplate(settings.template) : fail(t("No template is active: pick one in settings, under Day."));
    if (f.kind === "memory") return void openMemory(f.name);
    // A skill opens as a memory file does (`skillFile`).
    if (f.kind === "skill") return void openMemory(skillFile(f.name));
    if (f.kind === "reminders") return void openList(f.name);
    // A thread's "The note before": the note's History, at the version from before that change.
    if (f.kind === "history") return setNoteHistory({ name: f.name, before: f.rev });
    // A link to a thread under a note: on its page already, that thread opens; else once the page has.
    if (f.thread) {
      if (session.current.chat === f.name && viewRef.current) return void showNoteThreadAt(viewRef.current, f.thread);
      session.current.noteThread = f.thread;
    }
    // A link to an index (note indexes): the pane opens on it, as a click on its row does, and the page stays.
    // Read afresh: the agent may have made it a moment ago.
    if (!notes.some((t) => t.name === f.name)) {
      const pane = await api.notesPane().catch(() => null);
      if (pane?.indexes.some((i) => i.name === f.name && i.name !== "index")) {
        setNotesPane(pane);
        setNoteTrail([f.name]);
        return openPaneOn("notes");
      }
    }
    const s = session.current;
    const view = viewRef.current;
    let to: ThreadBack["to"] | null = null;
    const prior = ways();
    const origin = from ? journalFileOf(from) : null;
    if (from && origin?.kind === "note") to = { chat: origin.name };
    else if (from) {
      const link = await api.dayLink(from).catch(() => null);
      if (link) to = { link, thread: true };
    } else if (s.chat) to = { chat: s.chat };
    else if (view && s.date) {
      // The post I was in, if any: with none (reading a past day, the cursor not in a post), back is still to that day
      // (the developer, 2026-11-22: back from a note opened from yesterday's log went to today).
      const created = openThreadEntry(view.state) ?? entryHere(view.state)?.created ?? null;
      // Where I was reading, as a note keeps it (`readingAt` in NoteDoc): the way back shows the link I followed, not its thread's top.
      to = { link: { date: s.date, anchor: created ? created.replace(" ", "T") : null }, thread: !!openThreadEntry(view.state), at: topLine(view) };
    }
    // A note's link in its own chat leaves the way back as it was.
    if (!(to && "chat" in to && to.chat === f.name)) setThreadBack(to ? { note: f.name, to: { ...to, prior } } : null);
    // A link to a section (Copy link): the document opens at its heading.
    // And at the passage a quote's link names after it (passage.ts), where its words still stand. A row of
    // Linked from hands the anchor as the link wrote it, the passage in it.
    const named = splitPassage(f.anchor ?? "");
    const passage = f.passage ?? named.passage;
    if (named.rest || passage) setNoteReveal((r) => ({ line: 0, words: "", n: (r?.n ?? 0) + 1, heading: named.rest, passage }));
    void openNote(f.name);
  }

  /** The way back from a note, named (`threadBack`): its chat, the thread, or the day I was reading. */
  function backWord(to: ThreadBack["to"], long: boolean): string {
    if ("chat" in to) return long ? t("Back to the note") : t("Note");
    if (to.thread) return long ? t("Back to the thread") : t("Thread");
    if (to.link.date === session.current.today) return long ? t("Back to today") : t("Today");
    const day = dayWords(to.link.date);
    return long ? t("Back to {day}", { day }) : day;
  }

  /** Back from a note to the thread or note chat whose link opened it (`threadBack`). */
  async function backToThread() {
    const back = threadBackRef.current;
    if (!back) return;
    setThreadBack(null);
    const { prior } = back.to;
    if ("chat" in back.to) {
      const chat = back.to.chat;
      resumeNote.current = chat;
      await openNote(chat);
      if (prior && session.current.chat === chat) restoreWays(prior);
      return;
    }
    session.current.linkThread = back.to.thread;
    session.current.linkAt = back.to.at ?? null;
    const date = back.to.link.date;
    await openDayLink(back.to.link);
    if (prior && session.current.date === date) restoreWays(prior);
  }

  /** The ways back as they are now, to keep with a link followed (`Ways`). */
  function ways(): Ways {
    return { backTo: backToRef.current, kind: backKind.current, day: dayBack.current, thread: threadBackRef.current };
  }

  /** Puts back the ways back a page had when I left it by a link. */
  function restoreWays(w: Ways) {
    backKind.current = w.kind;
    dayBack.current = w.day;
    setBackTo(w.backTo);
    setThreadBack(w.thread);
  }

  /** Back to the list or note a day was opened from (`backTo`); a note where I was reading it. */
  function backToList() {
    const name = backToRef.current;
    if (!name) return;
    if (backKind.current === "list") return void openList(name);
    if (backKind.current === "day") {
      const back = dayBack.current;
      setBackTo(null);
      dayBack.current = null;
      if (!back) return;
      const s = session.current;
      s.linkThread = back.thread;
      s.linkAt = back.at;
      if (back.link.anchor === null && viewRef.current && back.link.date === s.date) {
        s.linkThread = false;
        s.linkAt = null;
        viewRef.current.dispatch({ effects: EditorView.scrollIntoView(back.at ?? 0, { y: "start" }) });
        return restoreWays(back.prior);
      }
      void openDayLink(back.link).then(() => {
        if (session.current.date === back.link.date) restoreWays(back.prior);
      });
      return;
    }
    resumeNote.current = name;
    void openNote(name);
  }

  /** Shows a fact found by search: the Facts file (`memory/Facts.md`), at its line. */
  async function showFactResult(found: FactFound, go: boolean) {
    const s = session.current;
    s.resultOpened = true;
    if (go) setResultsHidden(true);
    s.reveal = null;
    s.fact = found.bullet;
    // Open already: `openMemory` would only focus it. Else its editor calls `revealIn` once mounted.
    if (s.memory === FACTS_FILE && viewRef.current) revealIn(viewRef.current);
    else await openMemory(FACTS_FILE);
  }

  /** Shows a memory file found by its name in search ("about me", "memory"). */
  async function showMemoryResult(name: MemoryFile, go: boolean) {
    const s = session.current;
    s.resultOpened = true;
    if (go) setResultsHidden(true);
    s.reveal = null;
    s.fact = null;
    // Open already: `openMemory` would take the keyboard from the search box, which only Enter should.
    if (s.memory !== name || go) await openMemory(name);
  }

  /** A note opened by a way back: its document opens where I was reading (`NoteDoc`'s `resume`). */
  const resumeNote = useRef<string | null>(null);

  /**
   * Reveals the result being shown, or the day link's entry or section, if
   * it is in the day open in `view`. Rust finds it in the editor's text as
   * it is now, so the positions hold even if the day changed since.
   */
  function revealIn(view: EditorView) {
    const s = session.current;
    if (s.fact !== null && s.memory === FACTS_FILE) {
      // By its text, not its number: the file may have changed since the search.
      const bullet = s.fact;
      s.fact = null;
      const { doc } = view.state;
      for (let n = 1; n <= doc.lines; n++) {
        if (doc.line(n).text.trimEnd() === bullet) {
          revealLine(view, n);
          break;
        }
      }
      return;
    }
    const linked = s.linkTo;
    if (linked && linked.date === s.date) {
      s.linkTo = null;
      // Back to a day with no post to aim at: the page where I was reading.
      if (!linked.anchor && s.linkAt !== null) {
        const at = s.linkAt;
        s.linkThread = false;
        s.linkAt = null;
        view.dispatch({ effects: EditorView.scrollIntoView(Math.min(at, view.state.doc.length), { y: "start" }) });
      }
      if (linked.anchor)
        api
          .locateAnchor(view.state.doc.toString(), linked.anchor)
          .then((line) => {
            const [thread, at] = [s.linkThread, s.linkAt];
            s.linkThread = false;
            s.linkAt = null;
            if (line === null || viewRef.current !== view) return;
            revealLine(view, line);
            // Back to the thread I left for a note: its view, open again, and the page where I was reading
            // (the developer, 2026-11-15: it landed at the thread's top, in the day's view).
            // A link to a reply (Copy link) opens its thread too, the reply in view.
            const reply = view.state.doc.line(line).text.startsWith("<!-- reply ");
            const from = view.state.doc.line(line).from;
            const effects = reply ? showThreadAt(view.state, from) : thread ? showThreadOf(view.state, from) : [];
            if (at !== null) effects.push(EditorView.scrollIntoView(Math.min(at, view.state.doc.length), { y: "start" }));
            if (effects.length) view.dispatch({ effects });
          })
          .catch(fail);
      return;
    }
    const shown = s.reveal;
    if (!shown || shown.date !== s.date) return;
    api
      .searchLocate(view.state.doc.toString(), shown.kind, shown.ordinal, shown.query)
      .then((located) => {
        if (!located || viewRef.current !== view || s.reveal !== shown) return;
        reveal(view, located.line, located.matches);
        if (shown.go) focusNote();
      })
      .catch(fail);
  }

  // The reminder lists of the open journal, read again every half minute:
  // a reminder's time coming changes the count on the tab (REM-1).
  // The open day's dots (TOP-2), read again for each day opened.
  useEffect(() => {
    setDots({});
    if (open?.date) void refreshDots();
  }, [open?.date, journal?.root]);

  useEffect(() => {
    if (!journal?.root) {
      setLists([]);
      return;
    }
    void refreshLists();
    void refreshNotes();
    const timer = window.setInterval(() => void refreshLists(), 30_000);
    return () => window.clearInterval(timer);
  }, [journal?.root]);

  // The desktop's pop-up for a reminder just due (NOT-4), only while the
  // app is in use: looked for every 10 s while the window has the focus,
  // and at once when it gets it back, so one due meanwhile shows then.
  const [popups, setPopups] = useState<JustDue[]>([]);
  const shownDue = useRef(new Set<string>());
  useEffect(() => {
    const root = journal?.root;
    if (isPhone || !root) return;
    let current = true;
    const look = async () => {
      if (document.visibilityState !== "visible" || !document.hasFocus()) return;
      const found = await api.remindersJustDue().catch(() => []);
      const fresh = current ? takeNew(root, found, shownDue.current) : [];
      if (fresh.length > 0) setPopups((showing) => withNew(showing, fresh));
    };
    void look();
    const timer = window.setInterval(() => void look(), 10_000);
    window.addEventListener("focus", look);
    return () => {
      current = false;
      window.clearInterval(timer);
      window.removeEventListener("focus", look);
      setPopups([]);
    };
  }, [journal?.root]);
  const dropPopup = (r: JustDue) => setPopups((showing) => showing.filter((p) => p !== r));

  // The left pane opens on the tab of the page I'm on (the developer,
  // 2026-11-10: on a note the menu showed the days; first it always opened
  // on Days, REM-1), unless what opened it asked for a tab (`paneOpensOn`:
  // "Start a note from this" opens on Notes; the developer, 2026-11-08: on
  // the phone it opened on Days, the box out of sight).
  const paneWasOpen = useRef(false);
  const paneOpensOn = useRef<PaneTab | null>(null);
  useEffect(() => {
    const isOpen = dayList !== "closed";
    if (isOpen && !paneWasOpen.current) setPaneTab(paneOpensOn.current ?? pageTab());
    paneOpensOn.current = null;
    paneWasOpen.current = isOpen;
  }, [dayList]);

  // A pinned pane comes back by itself whenever it was put away: at a start.
  useEffect(() => {
    if (!journal || dayList !== "closed" || !pinnedNow()) return;
    setDayList("pinned");
    void refreshDays();
  }, [journal?.root, prefs.pane_pinned, dayList]);

  // An effect with an empty dependency list runs once, after the first render.
  useEffect(() => {
    (async () => {
      try {
        // The journal comes first: its day start decides what today is.
        api.runnableNames()
          .then((names) => setRunnable(new Map(names.map((p) => [p.name, p.title]))))
          .catch(fail);
        const restored = await api.restoreJournal();
        if (restored) await loadSettings();
        await checkToday();
        if (restored) {
          setJournal(restored);
          // The start's own drawing is up meanwhile (Starting.tsx).
          await loadDay(session.current.today, true, START_WAIT_MS);
          syncOnOpen();
          // Drawn first: a share waits for today's editor, which isn't
          // drawn while starting (seen on the phone, 2026-11-07: every share
          // that started the app failed, and was lost).
          setStarting(false);
          // A reminder's notification tapped to start the app.
          await openTapRef.current();
          // Shared from another app, which started it.
          await openShareRef.current();
        } else {
          await showWelcome();
        }
        // The phone's notifications for every journal's reminders, the
        // tool being up now that the page is.
        if (isPhone) void api.reconcileNotifications().catch(() => {});
      } catch (e) {
        fail(e);
      } finally {
        setStarting(false);
      }
    })();

    const onKeyDown = (e: KeyboardEvent) => {
      // Escape closes the day list, or else leads back to today. CodeMirror
      // gets the key first and marks it handled when it used it (closing
      // search, dropping a selection).
      if (e.key === "Escape" && !e.defaultPrevented) {
        const s = session.current;
        // The note handles Esc itself when it has the focus (entries.ts).
        if (viewRef.current && closeThread(viewRef.current)) return;
        if (settingsOpenRef.current) void closeSettings();
        else if (resultsHiddenRef.current) backToResults();
        else if (searchingRef.current) void closeSearch();
        // On a phone the pane may lie over the graph (an index tapped in it): the pane goes first.
        // The reader goes a step back: to the list under an article, then out.
        else if (readingRef.current.length && !(isNarrow() && dayListRef.current !== "closed")) setReading((r) => r.slice(0, -1));
        else if (graphOpenRef.current && !(isNarrow() && dayListRef.current !== "closed")) setGraphOpen(false);
        else if (dayListRef.current !== "closed" && !pinnedNow()) closeDays();
        else if (backToRef.current) backToList();
        // A note opened by a link: back to where the link was, as its header's button (the phone's back too).
        else if (s.chat && threadBackRef.current?.note === s.chat) void backToThread();
        else if (s.date !== s.today) void openToday();
        return;
      }
      // No other keys of the app's own: the panes, the days, search and settings are their buttons
      // (the developer, 2026-11-28: "too many keyboard shortcuts").
    };
    // Only a journal with a pod is watched (live sync), so pick up outside
    // changes to the day list, the settings and the open day whenever the
    // window regains focus.
    const onFocus = () => {
      startTodayIfDue();
      // The open day may have been changed by another editor meanwhile.
      void takeInFromDisk();
      if (session.current.list) setListVersion((v) => v + 1);
      void refreshDays();
      // A note or an index's row written meanwhile by another program (the MCP server).
      void refreshNotes();
      loadSettings()
        .then(checkToday)
        .catch(fail);
    };
    // A hidden app may be stopped at any moment (Android does): save now and
    // try one sync. Back in view, catch up at once, since the live connection
    // may have died meanwhile. Not reaching the pod, or having none, is fine:
    // the next sync takes what's here.
    const onVisibilityChange = () => {
      const hidden = document.visibilityState === "hidden";
      void (hidden ? flush() : Promise.resolve()).then(() => api.podSync()).catch(() => {});
      // Leaving: the alarms as the lists are now, whatever the sync did.
      if (hidden && isPhone) void api.reconcileNotifications().catch(() => {});
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVisibilityChange);
    const poll = window.setInterval(() => checkToday().catch(fail), TODAY_POLL_MS);

    // Save before the window closes. A template with problems asks, as on
    // leaving it: keep editing, or discard the changes and close. If a save
    // fails, block the first close so the edits aren't lost silently; a
    // second close goes through.
    const unlisten = getCurrentWindow().onCloseRequested(async (event) => {
      const s = session.current;
      if (viewRef.current) dropEmptyPost(viewRef.current);
      await flush();
      if (s.dirty && s.held) {
        if (!(await discardHeldTemplate())) {
          event.preventDefault();
          focusNote();
        }
        return;
      }
      if (s.dirty && !s.closeWarned) {
        s.closeWarned = true;
        event.preventDefault();
        setError("Unsaved changes could not be saved. Close again to discard them.");
      }
    });

    // A reminder's notification tapped while the app runs (notifications.rs).
    const unlistenTap = listen("notification-tap", () => void openTapRef.current().catch(fail));
    // Shared from another app while it runs (share.rs).
    const unlistenShare = listen("share", () => void openShareRef.current().catch(fail));
    // An image's right-click menu (viewer.ts).
    const stopImageMenu = installImageMenu(setError);
    const unlistenPod = onPodSynced(tookSync);
    const unlistenWritten = onWrittenHere((paths) => took(paths));
    const unlistenMade = onDayMade((date) => void dayMade(date));
    const unlistenLink = onPodLink((link) => {
      setPodLink(link);
      podWay(link.connected);
      // What needs the pod waits for it, and says so (online.ts).
      setOnline(!link.connected || link.online, !!link.full);
      checkSynced();
    });

    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVisibilityChange);
      window.clearInterval(poll);
      unlisten.then((stop) => stop());
      stopImageMenu();
      unlistenTap.then((stop) => stop());
      unlistenShare.then((stop) => stop());
      unlistenPod.then((stop) => stop());
      unlistenWritten.then((stop) => stop());
      unlistenMade.then((stop) => stop());
      unlistenLink.then((stop) => stop());
    };
  }, []);

  // Whether the open day has sections, for "Add today's sections". Taken
  // from the day as it was opened: sections added or removed by hand count
  // from the next time it is opened.
  const hasSections = useMemo(
    () => !!open && !open.template && sectionSpans(Text.of(open.file.content.split(/\r?\n/))).length > 0,
    [open],
  );

  // A phone's back button does what Esc does, while there is something to go
  // back from. With no listener Android handles it, and leaves the app.
  /**
   * The round buttons in a page's corner (`PaneButtons`): which page it is,
   * so its own button is left out (the developer, 2026-11-09: a note's
   * page showed the Notes button and no way to today). None while the
   * pane is open (they open it) or search is.
   */
  function cornerFor(here: Corner["here"]): Corner | undefined {
    if (dayList !== "closed" || searching) return undefined;
    // The Reminders button with one list of mine (the agent's jobs aside) opens that list: the pane showed
    // its one name, to tap again (seen on the phone, 2026-11-21). The pane, from the menu, still lists both.
    const openPane = (tab: "notes" | "reminders") => {
      const mine = listsRef.current.filter((l) => l.name !== JOBS);
      if (tab === "reminders" && mine.length === 1 && !searchingRef.current) {
        listUsed();
        return void openList(mine[0].name);
      }
      openPaneOn(tab);
    };
    return { here, openPane, openToday: () => void openToday(), workflows: unfinishedSign && { ...unfinishedSign, open: () => setWorkflowsOpen(true) } };
  }

  /** A field of the reminder list has the focus: on a phone the keyboard is up, and the corner's buttons hide. */
  const [listTyping, setListTyping] = useState(false);
  // A list left with a field focused sends no blur: the next one starts unfocused.
  useEffect(() => setListTyping(false), [open?.list]);

  /** The pane's tab for the page open: Notes on a note, Reminders on a list, Days on the rest. */
  function pageTab(): PaneTab {
    const s = session.current;
    return s.chat ? "notes" : s.list ? "reminders" : "days";
  }

  /** The way back's words: a list's name, or a note's title (not its file's name). */
  const backLabel = backTo && backKind.current === "note" ? (notes.find((t) => t.name === backTo)?.title ?? backTo) : backTo;
  const canGoBack = inThread || settingsOpen !== null || searching || graphOpen || reading.length > 0 || dayList !== "closed" || backTo !== null || (open !== null && open.date !== today);
  useEffect(() => {
    if (!isPhone || !canGoBack) return;
    const back = () => (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    // An iPhone has no back button: a swipe from the left edge is its way back.
    if (isIOS) {
      let from: Point | null = null;
      const start = (e: TouchEvent) => {
        from = e.touches.length === 1 ? { clientX: e.touches[0].clientX, clientY: e.touches[0].clientY } : null;
      };
      const end = (e: TouchEvent) => {
        if (from && swipedBack(from, e.changedTouches[0])) back();
        from = null;
      };
      window.addEventListener("touchstart", start, { capture: true, passive: true });
      window.addEventListener("touchend", end, true);
      return () => {
        window.removeEventListener("touchstart", start, true);
        window.removeEventListener("touchend", end, true);
      };
    }
    const listener = onBackButtonPress(back);
    return () => void listener.then((l) => l.unregister());
  }, [canGoBack]);

  // A server spinning up, not a blank page (the developer, 2026-12-17: the first start
  // of a new day was seconds of black, the pod being asked to make today
  // before anything is drawn). Out of sight for the first 0.4 s
  // (`.starting`, index.css): a start that opens a day from disk shows none.
  if (starting) return <Starting />;

  if (!journal) {
    return (
      <Welcome
        step={welcome}
        onStep={setWelcome}
        known={known}
        error={error}
        onStart={openDefaultJournal}
        onKnown={(k) => void switchJournal(() => api.openKnownJournal(k.path))}
        onPodJournal={openPodJournal}
        onJoined={openFirstOnPod}
      />
    );
  }

  const isToday = open?.date === today;
  // When the open note was made and last changed (2026-11-19), in words; empty for an index or a file with neither.
  // At the bottom right of its document (NoteDoc, notetimes.ts).
  const noteTimesText = open?.noteMeta && !open.noteMeta.index ? noteTimes(open.noteMeta.created, open.noteMeta.updated, localToday()) : "";
  const archivedNote = open?.noteMeta?.status === "archived";
  // An empty note has nothing to comment on, and its comments' line read as the place to write the note (the
  // developer on a foldable phone, 2026-12-01: "i thought i had to just fill the comment"): none until the note has
  // text. A note with comments keeps showing them, emptied or not.
  const writingNew = !!open?.note && open.note === freshNote;
  const noThreads = !!open?.noteMeta?.index || writingNew || ((archivedNote || !noteFilled) && !open?.file.content.trim());
  // The note's foot line (NoteLinks.tsx): its links' parts, on the comments' line while the thread has
  // comments, else drawn by the page. None on an index, whose rows are its links, nor on a new note being written.
  const noteFoot = noteLinks && open?.note && !open.noteMeta?.index && !writingNew ? footParts(noteLinks, footOpen) : [];
  const footOnThread = !noThreads && footDrawn;
  // Drawn by the page, the line ends in the comments' part as the thread's does (the developer, 2026-12-04:
  // "Comment…" on a line of its own under it was "inconsistent"): pressed, the editor to write the first one.
  const pageFoot = noThreads || !open?.note ? noteFoot : [...noteFoot, { key: "comments", label: t("no comments"), open: firstComment }];
  /**
   * "Comment on selection" in the document's menu (comment.ts): a new comment in the note's thread starts with the
   * selection quoted and under the quote the link to the passage, the comments shown and the cursor under them.
   */
  /** "Post selection to today" in the document's menu: the same quote and link, on today, the note staying open. */
  const postSelection = (quote: string, heading: string | null) => {
    const note = open?.note;
    if (note) void quoteOnToday(commentQuote(quote, withPassage(noteLink(note, open.title, heading ?? undefined), quote)));
  };
  const commentOnSelection = (quote: string, heading: string | null) => {
    const note = open?.note;
    if (!note) return;
    const text = commentQuote(quote, withPassage(noteLink(note, open.title, heading ?? undefined), quote));
    setFootOpen(null);
    if (!footDrawn) setFirstComment(true);
    // Shown first, then written in.
    requestAnimationFrame(() => {
      const view = viewRef.current;
      if (!view) return;
      view.focus();
      commentWith(view, threadsKey(note), session.current.dayStart, text);
    });
  };
  const pressFoot = (key: string) => {
    if (key === "comments") {
      setFootOpen(null);
      if (!footDrawn) {
        setFirstComment(!firstComment);
        // Shown first, then given the cursor.
        if (!firstComment) requestAnimationFrame(() => viewRef.current?.focus());
      }
      return;
    }
    if (key !== "sources" && key !== "linked_from") return;
    if (footOpen !== key && viewRef.current) closeThread(viewRef.current);
    if (footOpen !== key) setFirstComment(false);
    setFootOpen(footOpen === key ? null : key);
  };
  const footList = noteLinks && footOpen && noteFoot.length > 0 && open?.note && (
    <NoteLinkList
      which={footOpen}
      links={noteLinks}
      onOpenLink={(l) => void openNoteLink(l.kind, l.target).catch(fail)}
      onOpenFrom={(f) => void openNoteLink(f.path.startsWith("notes/") ? "note" : "day", f.path).catch(fail)}
      onTakeOut={archivedNote ? undefined : (target) => void takeOutOfNote(open.note!, target).then(() => setDocVersion((v) => v + 1))}
    />
  );
  const keyboardUp = isPhone && noteFocused;
  const subtitle = open && !open.template ? journal?.days.find((d) => d.date === open.date)?.subtitle : undefined;
  // A past day's summary, in place of its subtitle under the date (the developer's wish, 2026-11-06).
  const summary = open && !open.template && !isToday ? journal?.days.find((d) => d.date === open.date)?.summary : undefined;
  const problem = open && statusProblem(status, podLink.connected && !open.template && !podLink.online, daySynced, podLink.why ?? (podLink.full ? "full" : null));
  // Not a problem, but worth a word for a while: back online, and whether the day has reached the pod yet.
  // The pod out of reach (offline, an outage, the service full) is the one word here that isn't muted
  // (the developer, 2026-11-26: "we need bit more highlight than the current muted line"): what I
  // write isn't reaching the pod, and nothing else on the page says so.
  const away = !!problem && !["conflict", "error", "held"].includes(status);
  // The pod nearly full or full: said when nothing else is wrong, and a click from its row in settings.
  const storageWord = problem ? null : roomWord(podRoom);
  const statusWord = problem || storageWord || (backOnline && open && !open.template ? (daySynced ? t("Synced") : t("Back online")) : null);

  return (
    <div className="relative flex h-full">
      {/* The day list sits beside the note and pushes it aside, so it never
          covers the text. It stays mounted and slides open and shut by
          animating its width; `inert` keeps the hidden list out of Tab order. A
          thin strip along the left edge opens it when the pointer rests there;
          the menu icon at its top shows that the strip is there. */}
      {resultsHidden && (
        <button
          title={t("Back to the results")}
          aria-label={t("Back to the results")}
          className="absolute top-0 left-0 z-10 flex size-12 justify-center pt-3.5 text-muted sm:hidden"
          onClick={backToResults}
        >
          <ArrowLeft size={20} />
        </button>
      )}
      {dayList === "closed" && !isPhone && (
        // Below the menu icon, the edge is a thin strip: a full-width one ran
        // up to a note's text, which starts 34px in, and opened the list
        // while I read (the developer, 2026-11-08).
        <div
          aria-hidden
          className={`absolute top-12 bottom-0 left-0 w-2 hover:bg-hover ${searching ? "z-40" : "z-10"}`}
          onMouseEnter={() => hoverEdge(true)}
          onMouseLeave={() => hoverEdge(false)}
          onClick={() => {
            window.clearTimeout(hoverTimer.current);
            listUsed();
            setDayList("pinned");
            void refreshDays();
          }}
        />
      )}
      {dayList === "closed" && !(searching && isNarrow()) && (
        <div
          title={`${{ days: t("Past days"), notes: t("Notes"), reminders: t("Reminders") }[pageTab()]}`}
          // On a phone a button in the corner: a strip along the edge would catch scrolling and tapping the text.
          // Over the search page, which lies over the page under it.
          className={`absolute top-0 left-0 flex justify-center text-muted ${searching ? "z-40" : "z-10"} ${
            isPhone ? "size-12 pt-3.5" : "h-12 w-8 pt-3 hover:bg-hover hover:text-fg"
          }`}
          onMouseEnter={() => hoverEdge(true)}
          onMouseLeave={() => hoverEdge(false)}
          // A touch has no hover: a tap opens the list and keeps it open.
          onClick={() => {
            window.clearTimeout(hoverTimer.current);
            listUsed();
            setDayList("pinned");
            void refreshDays();
          }}
        >
          {/* 20px on the desktop too: 16px was small (the developer, 2026-11-08). */}
          <Menu size={20} />
        </div>
      )}
      {/* On a narrow screen the list slides over the note, which dims behind
          it (as in Keep, the developer, 2026-11-08), and a tap beside it
          closes it. Always there so the dimming fades; it takes no taps while
          the list is shut. */}
      <div
        className={`absolute inset-0 z-10 bg-(--color-scrim) transition-opacity duration-300 sm:hidden ${
          dayList === "closed" ? "pointer-events-none opacity-0" : "opacity-100"
        }`}
        onTouchStart={(e) => (swipeStart.current = e.touches[0])}
        {...listSwipe}
        onClick={() => {
          listUsed();
          setDayList("closed");
        }}
      />
      {/* Beside the note it opens by its width, pushing the note aside. Over
          the note (narrow screens) it keeps its width and slides in: a width
          animation lays the list out again on every frame, which looked
          jerky on the phone next to Keep's drawer (the developer, 2026-11-08). */}
      <div
        inert={dayList === "closed"}
        className={`flex shrink-0 overflow-hidden transition-[width,translate,box-shadow] ${
          slowClose && dayList === "closed"
            ? "duration-[450ms] ease-in-out"
            : "duration-200 ease-out max-sm:duration-300 max-sm:ease-[cubic-bezier(0.2,0,0,1)]"
        } max-sm:absolute max-sm:inset-y-0 max-sm:left-0 max-sm:z-20 max-sm:w-[min(19rem,calc(100vw-3.5rem))] max-sm:rounded-r-2xl ${
          // Over the note, a sheet lying on it: rounded on the right and
          // casting a shadow, as Keep's drawer (the developer, 2026-11-08).
          // The shadow only while open, else it shows at the screen's edge.
          // As wide as Keep's, 304px, leaving at least 56px of the note to tap
          // it shut (the developer, 2026-11-08).
          dayList === "closed" ? "w-0 max-sm:-translate-x-full" : "w-64 max-sm:shadow-2xl max-sm:shadow-black/60"
        }`}
        onTransitionEnd={(e) => {
          if (e.target === e.currentTarget) setSlowClose(false);
        }}
        onMouseDownCapture={listUsed}
        onTouchStartCapture={(e) => {
          listUsed();
          swipeStart.current = e.touches[0];
        }}
        {...listSwipe}
        onFocusCapture={listUsed}
        onMouseEnter={() => hoverList(true)}
        onMouseLeave={() => hoverList(false)}
      >
        <DayList
          // A pinned pane opens by itself: the note keeps the focus.
          focusOnOpen={dayList === "pinned" && !prefs.pane_pinned}
          shown={dayList !== "closed"}
          pinned={prefs.pane_pinned}
          daysFolded={prefs.days_folded}
          daysShown={prefs.days_shown}
          weather={weather}
          onFold={() => {
            // Folding back starts the months over: one unfolded by hand
            // was still open at the next unfold (the developer, 2026-11-22).
            if (!prefs.days_folded) setMonthsToggled(new Set());
            void setPref("days_folded", !prefs.days_folded);
          }}
          monthsToggled={monthsToggled}
          onToggleMonth={(month) =>
            setMonthsToggled((was) => {
              const now = new Set(was);
              if (!now.delete(month)) now.add(month);
              return now;
            })
          }
          onPin={
            isPhone || isNarrow()
              ? undefined
              : () => {
                  const pin = !prefs.pane_pinned;
                  void setPref("pane_pinned", pin);
                  listUsed();
                  if (pin) setDayList("pinned");
                }
          }
          onArticles={openArticlesFromPane}
          onPlan={openPlanFromPane}
          planOpen={!!open?.plan}
          toRead={toRead}
          // The name from the settings, so a rename (here or synced) shows at once.
          journal={settings?.name ? { ...journal, name: settings.name } : journal}
          today={today}
          weekStart={settings?.week_start ?? "sunday"}
          activeDate={open?.date ?? null}
          onOpen={openFromList}
          onOpenSettings={() => openSettings("general")}
          onSwitch={(path) => void switchJournal(() => api.openKnownJournal(path))}
          onForget={forgetJournal}
          tab={paneTab}
          onTab={pickPaneTab}
          lists={lists}
          agentName={authors.a1}
          activeList={open?.list ?? null}
          onOpenList={openListFromPane}
          notes={notes}
          notesPane={notesPane}
          noteTrail={noteTrail}
          onNoteTrail={setNoteTrail}
          onNotesChanged={() => void refreshNotes()}
          recentNotes={recentNotes}
          recentFolded={prefs.recent_folded}
          onFoldRecent={() => void setPref("recent_folded", !prefs.recent_folded)}
          onNoteGraph={() => {
            // As a page picked in the pane: over whatever shows. Under the results it opened unseen (the developer, 2026-12-21).
            endSearch();
            setGraphOpen(true);
            // On a phone the pane lies over the page: it gives way to the graph.
            if (isNarrow()) setDayList("closed");
          }}
          activeNote={open?.note ?? null}
          onOpenNote={openNoteFromPane}
          onDeleteNote={(name, title) => void deleteNote({ name, title })}
          onNoteCreated={(name, from) =>
            void (setNewNote(from ? null : name), setFreshNote(from ? null : name), (freshOpened.current = false), from ? api.addToNote(name, from.label, from.target).then(() => undefined) : Promise.resolve())
              .then(() => refreshNotes())
              .then(() => openNoteFromPane(name))
              .catch(fail)
          }
          onMoveNote={(index, name, to) =>
            void api
              .moveInIndex(index, name, to)
              .then(() => refreshNotes())
              .catch(fail)
          }
          noteStart={noteStart}
          onNoteStartDone={() => setNoteStart(null)}
          onError={fail}
        />
      </div>

      {/* Working in the note (typing, scrolling, clicking) closes the list a
          few seconds later. Capture handlers run before CodeMirror's own. */}
      <main
        // On a narrow window search takes the whole width and leaves the note
        // none; clipped, the note's floating buttons don't sit on the results.
        className={`relative flex min-w-0 flex-1 flex-col ${searching ? "max-sm:overflow-hidden" : ""}`}
        onFocusCapture={() => {
          setNoteFocused((viewRef.current?.hasFocus || noteDocRef.current?.hasFocus) ?? false);
          setInNoteThread(!!session.current.chat && !!viewRef.current?.hasFocus);
        }}
        onBlurCapture={() => setNoteFocused(false)}
        onKeyDownCapture={(e) => {
          noteUsed();
          // The day is reloaded with its template; a key typed into the day
          // being replaced would be lost, so it is held back.
          if (startTodayIfDue()) {
            e.preventDefault();
            e.stopPropagation();
          }
        }}
        onWheelCapture={noteUsed}
        // A swipe sends no wheel or mouse events, and a tap sends its mouse events only at its end.
        onTouchStartCapture={noteUsed}
        onMouseDownCapture={() => {
          noteUsed();
          startTodayIfDue();
        }}
      >

        {open ? (
          <>
            {/* Same column as the editor text below: `.cm-content`'s 28px and the 6px CodeMirror gives each line. */}
            {open.list !== undefined ? (
              // A reminder list (REM-2): its name, and the way back to today.
              <header
                className={`mx-auto w-full max-w-(--page-width) shrink-0 ${isPhone ? "pt-2 pr-4 pb-2 pl-12" : "pt-12 pr-(--page-gutter-text) pb-1 pl-(--page-gutter)"}`}
              >
                <div className="flex items-center gap-3">
                  <h1 className="min-w-0 truncate text-3xl font-bold max-sm:text-xl">{listTitle(open.list, authors.a1)}</h1>
                  {isPhone && (
                    <button className="ml-auto flex shrink-0 items-center gap-1 font-semibold whitespace-nowrap text-accent" onClick={openToday}>
                      <ArrowLeft size={14} /> {t("Today")}
                    </button>
                  )}
                </div>
                <div className="mt-1 flex h-8 items-center gap-3">
                  {!isPhone && listMarkdown && <span className="text-muted select-text">{listPath(open.list)}</span>}
                  {!isPhone && (
                    <Button onClick={openToday}>
                      <ArrowLeft size={14} /> {t("Today")}
                    </Button>
                  )}
                  {/* The file itself, for editing by hand; small, as most never need it. */}
                  <button className="ml-auto text-sm text-muted hover:text-fg" onClick={() => void toggleListMarkdown()}>
                    {listMarkdown ? t("Done editing markdown") : t("Edit as markdown")}
                  </button>
                </div>
              </header>
            ) : open.note !== undefined ? (
              // A note's document (topics epic): its title, its description (what routes logs to it), and the way back to today.
              // The description and Archive fold under the title, folded at first (the developer, 2026-11-07: on the
              // phone they took the room of the document, and Archive was easy to tap by mistake).
              <header
                className={`mx-auto w-full max-w-(--page-width) shrink-0 ${isPhone ? "pt-2 pr-4 pb-2 pl-12" : "pt-12 pr-(--page-gutter-text) pb-1 pl-(--page-gutter)"}`}
              >
                <div className="flex items-center gap-3">
                  <NoteTitle
                    key={`${open.note}-title`}
                    name={open.note}
                    title={open.noteMeta?.title ?? ""}
                    onSaved={() => void refreshNoteMeta().then(refreshNotes).catch(fail)}
                    onError={fail}
                  />
                  {open.noteMeta?.index && (
                    <span className="shrink-0 text-sm text-muted" title={t("An index: each line with a link to a note is a row in the Notes pane")}>
                      {t("index")}
                    </span>
                  )}
                  {/* An archived note says so by its title, as an index does (the developer, 2026-11-14: opened from a link or
                      the chat, nothing on the page said it was archived; the way back is Unarchive, in the menu by the title). */}
                  {open.noteMeta?.status === "archived" && (
                    <span className="shrink-0 text-sm text-muted" title={t("Archived: no logs come in, and it is out of its indexes' lists. Unarchive is in the ⋯ menu.")} data-archived>
                      {t("archived")}
                    </span>
                  )}
                  {!open.noteMeta?.index && <span className="size-2 shrink-0 rounded-full" style={{ backgroundColor: noteColor(open.noteMeta?.color ?? null) }} />}
                  {/* Shared on the web by a link (share-note.md): a mark plain to see once it is, with its link, its
                      description and Stop under it; nothing before, but for the menu's line. Not an index. */}
                  {!open.noteMeta?.index && <NoteShare key={`${open.note}-share-${shareTick}`} name={open.note} ask={shareAsked} save={() => flush()} onCanShare={setCanShare} />}
                  {/* The rare things in one menu (the developer, 2026-11-23: unfolded under the title, the file's path,
                      Copy link, History and Archive were a row of words). */}
                  <NoteMore
                    key={`${open.note}-more`}
                    path={isPhone ? undefined : `notes/${open.note}.md`}
                    items={[
                      // Its link, to paste in a day or another note (copylink.ts; the developer, 2026-11-21).
                      {
                        label: noteLinkCopied ? t("Link copied") : t("Copy link"),
                        keep: true,
                        run: () =>
                          void copyText(noteLink(open.note!, open.title))
                            .then(() => {
                              setNoteLinkCopied(true);
                              window.setTimeout(() => setNoteLinkCopied(false), 1500);
                            })
                            .catch(fail),
                      },
                      // On the web by a link, from a hosted pod: the box opens by the title (NoteShare.tsx).
                      ...(canShare && !open.noteMeta?.index ? [{ label: t("Share on the web…"), run: () => setShareAsked((n) => n + 1) }] : []),
                      // Where it is filed: on a phone its row shows only when asked for (the row took the document's room).
                      ...(isPhone ? [{ label: phoneFiled ? t("Hide its indexes") : t("Its indexes…"), run: () => setPhoneFiled(!phoneFiled) }] : []),
                      // Archived (TOP-6): nothing more is routed to it, it folds in the tab, it stays searchable.
                      ...(open.noteMeta?.index
                        ? []
                        : [{ label: open.noteMeta?.status === "archived" ? t("Unarchive") : t("Archive"), run: () => setNoteStatus(open.noteMeta?.status === "archived" ? "active" : "archived") }]),
                      // WF-2: deleting is mine alone, and only once it is archived; the agent archives.
                      ...(open.noteMeta?.status === "archived" ? [{ label: t("Delete…"), run: () => void deleteNote() }] : []),
                      // The document as it was, from the pod's history.
                      ...(podLink.connected ? [{ label: t("History"), run: () => setNoteHistory({ name: open.note! }) }] : []),
                    ]}
                  />
                  {/* Search, in the corner a day has it (ASK-2); a phone's row has the way back too, so its icon alone. */}
                  <SearchField small={isPhone} onOpen={() => openSearch(true)} above={updateLine} />
                  {isPhone && (
                    <button className={`flex shrink-0 items-center gap-1 font-semibold whitespace-nowrap text-accent ml-auto`} onClick={threadBack?.note === open.note ? () => void backToThread() : openToday}>
                      <ArrowLeft size={14} /> {threadBack?.note === open.note ? backWord(threadBack.to, false) : t("Today")}
                    </button>
                  )}
                </div>
                {(!isPhone || phoneFiled) && (
                <div className="mt-1 flex h-8 items-center gap-3">
                  {/* Opened from a link in a day: back to that thread or day, where I was (the developer, 2026-11-09: Today lost my place); from a note's chat, to that chat. */}
                  {!isPhone && threadBack?.note === open.note && (
                    <Button onClick={() => void backToThread()}>
                      <ArrowLeft size={14} /> {backWord(threadBack.to, true)}
                    </Button>
                  )}
                  {!isPhone && threadBack?.note !== open.note && (
                    <Button onClick={openToday}>
                      <ArrowLeft size={14} /> {t("Today")}
                    </Button>
                  )}
                  {/* Where it is filed (note indexes): the indexes it is in, and the checklist to change them. */}
                  <NoteFiled key={`${open.note}-filed`} name={open.note} pane={notesPane} onChanged={() => void refreshNotes()} onError={fail} />
                  {/* An index is deleted from its page, in plain sight on its header's row (the developer, 2026-11-14:
                      the pen in the pane, then this). It asks first; its notes stay. Not the top index. */}
                  {open.noteMeta?.index && open.note !== "index" && (
                    <button className="ml-auto text-sm text-muted hover:text-fg" title={t("Delete this index: its notes stay")} onClick={() => void deleteIndex()}>
                      {t("Delete…")}
                    </button>
                  )}
                </div>
                )}
                {/* Only when it is so: lines of an index that hold a link and show no row. */}
                {open.noteMeta?.index && (notesPane.indexes.find((i) => i.name === open.note)?.unread ?? 0) > 0 && (
                  <p className="mt-1 text-xs text-muted" role="status" data-index-unread>
                    {((n) => (n === 1 ? t("1 line holds a link and shows no row in the pane: a link to something that isn't a file in notes/, or to one linked above already.") : t("{n} lines hold a link and show no row in the pane: a link to something that isn't a file in notes/, or to one linked above already.", { n })))(
                      notesPane.indexes.find((i) => i.name === open.note)?.unread ?? 0,
                    )}
                  </p>
                )}
                {merge?.note === open.note && merge.merged !== null && <NoteMerged
                    merged={merge.merged}
                    log={merge.log}
                    onOpenLog={(target) =>
                      void api
                        .dayLink(target)
                        .then((link) => link && openDayFromNote(link))
                        .catch(fail)
                    }
                    leftOut={merge.leftOut ?? 0} tookOut={merge.tookOut} unknown={merge.unknown} onUndo={() => void undoMerge(open.note!)}
                    // Not while its changes wait for approval: Undo can't put those back.
                    onRedo={podLink.connected && (merge.logs?.length ?? 0) > 0 ? (note) => void mergeNote(open.note!, { only: merge.logs, note }, true) : undefined}
                    onDismiss={() => setMerge(null)} />}
                {merge?.note === open.note && merge.merged === null && merge.tookOut && (
                  <p className="mt-3 text-sm text-muted" role="status">
                    {online ? t("Taking the log out of the document…") : t("Takes the log out of the document once back online.")}
                  </p>
                )}
                {/* The logs proposed in its New: drawn in the document, under its scope line (`noteslot.ts`; the developer,
                    2026-12-02: the line that says what the note is for comes before the logs matched by it). */}
                {!open.noteMeta?.index && createPortal(<NoteNew
                  items={open.noteNew ?? []}
                  // The logs the agent matched to it overnight, in the same list: merged or dropped here.
                  proposed={recentNotes.find((r) => r.name === open.note)?.proposals}
                  onDrop={podLink.connected ? (target) => void answerProposal(open.note!, target, false) : undefined}
                  plans={notePlans?.note === open.note ? notePlans.plans : undefined}
                  readLog={api.noteLog}
                  agentName={authors.a1 || undefined}
                  today={today || undefined}
                  onMerge={podLink.connected ? (how) => void mergeFromNew(open.note!, how) : undefined}
                  merging={merge?.note === open.note && merge.merged === null && !merge.tookOut}
                  onOpen={(target) => void openNoteSource(target).catch(fail)}
                  onDismiss={(target) =>
                    void api
                      .dismissFromNote(open.note!, target)
                      .then(() => refreshNoteMeta())
                      .then(refreshNotes)
                      .catch(fail)
                  }
                  onForce={(target) =>
                    void api
                      .forceNoteLog(open.note!, target)
                      .then(() => refreshNoteMeta())
                      .then(refreshNotes)
                      .catch(fail)
                  }
                  onSkip={(target) =>
                    void api
                      .skipNoteUpdate(open.note!, target)
                      .then(() => refreshNoteMeta())
                      .then(refreshNotes)
                      .catch(fail)
                  }
                />, newSlot)}
              </header>
            ) : open.plan ? (
              // A week's plan (plan.ts): its week, the weeks beside it, and the way back to today.
              <PlanHeader plan={open.plan} onWeek={(date) => void openPlan(date)} onToday={openToday} />
            ) : open.memory !== undefined ? (
              // One of the agent's memory files (MEM-4): what it is, and the way back to today.
              <header
                className={`mx-auto w-full max-w-(--page-width) shrink-0 ${isPhone ? "pt-2 pr-4 pb-2 pl-12" : "pt-12 pr-(--page-gutter-text) pb-1 pl-(--page-gutter)"}`}
              >
                <div className="flex items-center gap-3">
                  <h1 className="min-w-0 truncate text-3xl font-bold max-sm:text-xl">{open.title}</h1>
                  {isPhone && (
                    <button className="ml-auto flex shrink-0 items-center gap-1 font-semibold whitespace-nowrap text-accent" onClick={openToday}>
                      <ArrowLeft size={14} /> {t("Today")}
                    </button>
                  )}
                </div>
                <div className="mt-1 flex h-8 items-center gap-3">
                  {!isPhone && <span className="text-muted select-text">{fileKey(open.memory)}.md</span>}
                  {!isPhone && (
                    <Button onClick={openToday}>
                      <ArrowLeft size={14} /> {t("Today")}
                    </Button>
                  )}
                </div>
                {skillOfFile(open.memory) ? (
                  // A skill: built in until it is changed here, then a file of mine in the journal.
                  <p className="mt-1 text-xs text-muted" data-skill-about>
                    {t("A skill: instructions {name} follows for one job. Change it here, or ask {name} to.", { name: authors.a1 ?? t("the agent") })}
                    {skillCopy && !skillCopy.mine && " " + t("Built in: a change makes it your copy, used in its place.")}
                    {skillCopy?.mine && (
                      // Your copy of a built-in skill, and the way back to the one shipped with the app.
                      <span className="block" data-skill-copy>
                        {skillCopy.same ? t("Your copy of the built-in skill, the same as it.") : t("Your copy of the built-in skill, used in its place.")}{" "}
                        <button className="font-semibold text-accent hover:underline" onClick={() => void useBuiltInSkill()}>
                          {t("Use the built-in")}
                        </button>
                      </span>
                    )}
                    {skillProblem && <span className="block text-danger">{t("Not used as it is: {problem}", { problem: skillProblem })}</span>}
                  </p>
                ) : (
                  <p className="mt-1 text-xs text-muted">
                    {t(MEMORY_ABOUT[open.memory] ?? msg("{name} keeps this. Change or delete any line: what you delete, it forgets."), { name: authors.a1 ?? t("The agent") })}
                    {/* Only when nearly full or over (the developer, 2026-11-15: an edit of mine past the limit was cut from the prompt in silence). */}
                    {roomLine(memoryRoom, authors.a1 ?? t("The agent")) && (
                      <span className={`block ${roomLine(memoryRoom, authors.a1 ?? t("The agent"))!.over ? "text-danger" : ""}`} data-memory-room>
                        {roomLine(memoryRoom, authors.a1 ?? t("The agent"))!.text}
                      </span>
                    )}
                  </p>
                )}
              </header>
            ) : open.template ? (
              <header className={`mx-auto w-full max-w-(--page-width) shrink-0 pb-1 ${isPhone ? "pt-2 pr-4 pl-12" : "pt-12 pr-(--page-gutter-text) pl-(--page-gutter)"}`}>
                <h1 className={isPhone ? "text-xl font-bold" : "text-3xl font-bold"}>{t("Template: {name}", { name: open.title })}</h1>
                <div className="mt-1 flex h-8 items-center gap-3">
                  {!isPhone && <span className="text-muted select-text">.todayd/templates/{open.template}.md</span>}
                  <Button onClick={openToday}>
                    <ArrowLeft size={14} /> {t("Today")}
                  </Button>
                </div>
                <p className="mt-1 text-xs text-muted">
                  {isPhone
                    ? `${settings?.template === open.template ? t("New days start with this template.") : t("This isn't the active template.")} ${t("To edit it, use the desktop app.")}`
                    : settings?.template === open.template
                      ? t("New days start with this template. When you leave, you choose whether your changes apply to today too or from tomorrow; earlier days keep their sections.")
                      : t("This isn't the active template: pick it in settings for new days to start with it.")}
                </p>
              </header>
            ) : (
              // A phone's title shares a row with the menu button; with the keyboard up it is small too.
              <header
                className={`mx-auto w-full max-w-(--page-width) shrink-0 transition-all duration-200 ${
                  keyboardUp ? "pt-3.5 pr-4 pb-2 pl-12" : isPhone ? "pt-2 pr-4 pb-3 pl-12" : `pt-12 pr-(--page-gutter-text) ${isToday ? "pb-3" : "pb-6"} pl-(--page-gutter)`
                }`}
              >
                {/* Opened from a reminder (REM-3): the way back to its list, at the top, in the title's padding on the desktop. */}
                {backTo && !isPhone && (
                  <button className="-mt-9 mb-3 flex items-center gap-1 text-sm text-muted hover:text-fg" onClick={backToList}>
                    <ArrowLeft size={14} /> {backLabel}
                  </button>
                )}
                {/* The date and the search field centred on each other (the developer,
                    2026-11-08: both on the phone and the desktop; set on the date's baseline
                    first, the field sat high on the phone). */}
                <div className="@container flex items-center gap-3">
                  <h1
                    // A computer's short title is cut without dots: at its own width to a fraction of a pixel, which
                    // is where the search field's giving way leaves it, WebKit drew "Friday, Dec …" for a title
                    // that fits (measured 2026-12-25: the text 221.29px in a box of 221.30).
                    className={`min-w-0 truncate font-bold transition-all duration-200 ${keyboardUp ? "text-sm" : "text-3xl max-sm:text-xl"} ${
                      isToday ? "" : "text-muted"
                    } ${isPhone ? "" : "text-clip"}`}
                  >
                    {/* Little room: "Tuesday, Nov 3". By the page's own width as well as the window's: with the
                        pane pinned, a window of 800px left the page 520 and the month was cut, "Friday, Dece…" (2026-12-25). */}
                    <span className="max-sm:hidden @max-2xl:hidden">{open.title}</span>
                    <span className="sm:@2xl:hidden">{shortTitle(open.title)}</span>
                  </h1>
                  {isToday && <DayEndsSoon date={open.date} dayStart={() => session.current.dayStart} />}
                  {/* A past day's addendum (PD-3): one more thread at its end, open at any
                      time. Muted to start one; in the accent when there is one, to go to it. */}
                  {!isToday && !keyboardUp && (
                    <button
                      title={hasAddendum ? tc("Later", "added to a day afterwards") : t("Add to this day")}
                      aria-label={hasAddendum ? t("Go to what was added later") : t("Add to this day")}
                      className={`shrink-0 rounded-full p-1.5 hover:bg-accent/12 ${hasAddendum ? "text-accent" : "text-muted hover:text-fg"}`}
                      onClick={() => viewRef.current && addAddendum(viewRef.current, open.date)}
                    >
                      <StickyNote size={isPhone ? 18 : 20} />
                    </button>
                  )}
                  {/* The way back beside the date (the developer, 2026-12-29): on a row of its own under the
                      summary until then, with the date a second time. In a narrow page its arrow alone. */}
                  {!isToday && !isPhone && (
                    <Button onClick={openToday} label={t("Back to today")}>
                      <ArrowLeft size={14} /> <span className="@max-2xl:hidden">{t("Today")}</span>
                    </Button>
                  )}
                  {/* Search, at the top right of a day (the developer, 2026-11-08, after
                      Keep): a field to tap, opening the search view with its types. On a
                      phone beside the way back, only its icon. A note and the Articles
                      page have it in the same corner (ASK-2). */}
                  {!keyboardUp && <SearchField small={isPhone && (!!backTo || !isToday)} onOpen={() => openSearch(true)} above={updateLine} />}
                  {/* A phone has no row to spare: the way back shares the title's. */}
                  {backTo && isPhone && (
                    <button
                      className={`flex shrink-0 items-center gap-1 font-semibold whitespace-nowrap text-accent ${keyboardUp ? "ml-auto text-sm" : ""}`}
                      onClick={backToList}
                    >
                      <ArrowLeft size={14} /> {backLabel}
                    </button>
                  )}
                  {!isToday && isPhone && !backTo && (
                    <button
                      className={`flex shrink-0 items-center gap-1 font-semibold whitespace-nowrap text-accent ${keyboardUp ? "ml-auto text-sm" : ""}`}
                      onClick={openToday}
                    >
                      <ArrowLeft size={14} /> {t("Today")}
                    </button>
                  )}
                </div>
                {/* Under its date, a past day's summary in place of its two words
                    (the developer, 2026-11-06), or the two words where it has none
                    yet: small, muted with a hint of the accent, so the date leads. */}
                {(summary || subtitle) && !keyboardUp && (
                  // Keyed by the day, so a day opens with its summary folded.
                  <DaySummary key={open.date} text={(summary || subtitle)!} long={!!summary} />
                )}
              </header>
            )}
            {/* A journal brought from the pod: on its way, then ready to open. Not while typing on a phone's few lines. */}
            {isPhone && !keyboardUp && journal && <Arrived root={journal.root} onOpen={(path) => void switchJournal(() => api.openKnownJournal(path))} onError={fail} />}
            {open.problems && open.problems.length > 0 && (
              <Banner>
                <span className="flex-1">
                  {open.problems.length === 1 ? t("This template has a problem, marked below with what to do.") : t("This template has {n} problems, marked below with what to do.", { n: open.problems.length })}{" "}
                  {status === "held"
                    ? t("Your changes are saved once they're fixed.")
                    : open.problems.some((p) => p.breaks_days)
                      ? t("New days get no sections from it until they're fixed.")
                      : ""}
                </span>
              </Banner>
            )}
            {/* Asked once the pod is reached; mounted again for another journal, which may have another pod. */}
            {isToday && podLink.connected && podLink.online && <AgentNameBanner key={journal?.root} onInfo={tookAgent} />}
            {/* A journal with no pod, on a computer with an agent program and none picked: offered on today's page, then the welcome's dialog. */}
            {isToday && !podLink.connected && offerShown && (
              <LocalAgentOffer
                key={journal?.root}
                offer={offerShown}
                onClose={() => {
                  setOfferShown(null);
                  // Turned down or picked: the row over today follows from what is kept now.
                  window.dispatchEvent(new Event(LOCAL_AGENT_CHANGED));
                }}
              />
            )}
            {/* The offer turned down: one line over today says the agent is there to set up, until its × (back after a while: Rust's `nudge`). */}
            {isToday && !podLink.connected && agentNudge && !offerShown && (
              <LocalAgentNudge
                offer={agentNudge}
                onSetUp={() => setOfferShown(agentNudge)}
                onClose={() => {
                  setAgentNudge(null);
                  void api.localAgentNudgeClosed().catch(() => {});
                }}
              />
            )}
            {newDay && (
              <Banner>
                <span className="flex-1">
                  {newDay === "later"
                    ? t("A new day has started. This is now yesterday's log.")
                    : t("With the new day start, today is the previous day.")}
                  {writingOn && " " + t("Finish what you're writing; it becomes read-only when you leave it.")}
                </span>
                <Button onClick={openToday}>{t("Go to today")}</Button>
              </Banner>
            )}
            {isToday && open.coming && (
              <p role="status" className="mx-auto w-full max-w-(--page-width) shrink-0 px-(--page-gutter) pb-2 text-sm text-muted">
                {t("Getting today…")}
              </p>
            )}
            {status === "conflict" && (
              <Banner>
                <span className="flex-1">
                  {t("This file changed on disk while you were editing it. Autosave is paused.")}
                </span>
                <Button onClick={() => (open.template ? loadTemplate(open.template) : open.list !== undefined ? loadList(open.list) : open.memory !== undefined ? loadMemory(open.memory) : open.chat ? loadChat(open.note!) : loadDay(open.date))}>
                  {t("Reload from disk")}
                </Button>
                <Button onClick={() => flush(true)}>{t("Keep my version")}</Button>
              </Banner>
            )}
            {isToday && settings?.template && open.file.mtime !== null && !hasSections && (
              <Banner>
                <span className="flex-1">{t("Today has no sections from your daily template.")}</span>
                <Button onClick={() => void addSections()}>{t("Add today's sections")}</Button>
              </Banner>
            )}
            {open.file.line_ending === "mixed" && (
              <Banner>
                {t("This file mixes line-ending styles. It is read-only so that saving can't change them.")}
              </Banner>
            )}
            <div className={open.chat ? "relative min-h-0 flex-1" : "min-h-0 flex-1"}>
              {open.chat ? (
                // A note's page (docs/epics/note-threads.md): its document, then its thread under it, read as
                // one log with its replies. Two editors, each as tall as its text; this box scrolls them (flow.ts).
                <>
                <div
                  {...{ [FLOW]: "" }}
                  className={`h-full overflow-y-auto ${isPhone ? "" : "[scrollbar-gutter:stable_both-edges]"}`}
                  onScroll={(e) => setNoteFarDown(e.currentTarget.scrollTop > e.currentTarget.clientHeight * 1.5)}
                  // The empty page under a note with no comments shown is the note's: a press there writes in it,
                  // at its end (the editors are only as tall as their text).
                  onClick={(e) => {
                    const view = noteDocRef.current;
                    if (e.target !== e.currentTarget || !noThreads || !view) return;
                    view.focus();
                    view.dispatch({ selection: { anchor: view.state.doc.length } });
                  }}
                >
                <NoteDoc
                  key={open.note}
                  name={open.note!}
                  slot={newSlot}
                  times={writingNew ? "" : noteTimesText}
                  version={docVersion}
                  resume={() => {
                    const back = resumeNote.current === open.note;
                    resumeNote.current = null;
                    return back;
                  }}
                  reveal={noteReveal}
                  onRevealed={() => setNoteReveal(null)}
                  agentName={authors.a1}
                  onRefreshSummary={podLink.connected ? () => refreshSummary(open.note!) : undefined}
                  onSummaryOwner={podLink.connected ? (handBack) => summaryOwner(open.note!, handBack) : undefined}
                  dark={dark}
                  sectionView={prefs.section_view}
                  onSectionView={(view) => void setPref("section_view", view)}
                  onDayLink={(link) => void openDayFromNote(link).catch(fail)}
                  onFileLink={openFileLink}
                  onEdited={doneWithMerge}
                  // An index edited by hand: the pane follows its file. A note edited: Recent has it first,
                  // read again only until it does (every save after that would read every note for nothing).
                  onSaved={open.noteMeta?.index || recentNotes[0]?.name !== open.note ? () => void refreshNotes() : () => setLinksTick((n) => n + 1)}
                  onError={setError}
                  viewRef={noteDocRef}
                  today={today}
                  title={open.title}
                  startWriting={newNote === open.note}
                  onStarted={() => setNewNote(null)}
                  onFilled={setNoteFilled}
                  onCommentOn={noThreads || archivedNote ? undefined : commentOnSelection}
                  onPostOn={postSelection}
                />
                {/* The foot line drawn by the page while the thread has no comments to draw it with, and its list under it. */}
                {!footOnThread && <NoteFootLine parts={pageFoot} onPress={pressFoot} />}
                {!footOnThread && footList}
                {/* An index has no thread; an archived note's is read, and not shown while empty (the developer, 2026-11-09). */}
                {/* With no comments, the editor waits behind the line's "no comments" until it is pressed. */}
                {!noThreads && (
                  <div className={footOnThread || firstComment ? "" : "hidden"}>
                  <Editor
                    key={open.id}
                    flow
                    threadsOf={open.note}
                    footParts={noteFoot}
                    onFootPress={pressFoot}
                    onFootDrawn={setFootDrawn}
                    // The comments unfolded by any way (Ctrl+Enter, a link to a post): a list unfolded folds.
                    onThread={(opened) => opened && setFootOpen(null)}
                    frozen={archivedNote}
                    dark={dark}
                    twelveHour={prefs.clock_12}
                    sectionView={prefs.section_view}
                    onSectionView={(view) => void setPref("section_view", view)}
                    authors={authors}
                    triggers={triggers}
                    date={threadsKey(open.note!)}
                    entryDate={archivedNote ? undefined : threadsKey(open.note!)}
                    imagesTo={today}
                    file={open.file}
                    noRefresh={[]}
                    cursorAtEnd={false}
                    autoFocus={false}
                    dayStart={() => session.current.dayStart}
                    onOpenNote={(name) => void openNote(name)}
                    onFileLink={openFileLink}
                    onReady={(view) => {
                      const s = session.current;
                      if (s.noteThread) showNoteThreadAt(view, s.noteThread);
                      s.noteThread = null;
                    }}
                    viewRef={viewRef}
                    onChange={(sent) => onEditorChange(open.id, sent)}
                    onError={setError}
                    onDayLink={(link) => void openDayFromNote(link).catch(fail)}
                  />
                  </div>
                )}
                {/* The list a part of the thread's foot line unfolded: under the line, the thread folded. */}
                {footOnThread && footList}
                {/* Room under the last line, as a day has: the end of the text isn't held at the window's foot. */}
                <div className="h-[40vh]" />
                </div>
                {/* Over the page, as the editor draws them on a day: the corner's buttons, and the way back to the top. */}
                {cornerFor("note") && !keyboardUp && <PaneButtons corner={cornerFor("note")!} />}
                {noteFarDown && !noteFocused && (
                  <button
                    title={t("Back to the top")}
                    aria-label={t("Back to the top")}
                    className={`absolute z-10 flex items-center justify-center rounded-full border border-accent/30 bg-float/70 text-fg shadow-lg shadow-black/40 backdrop-blur-md hover:brightness-110 ${isPhone ? "right-4 bottom-4 size-12" : "right-[max(1.5rem,calc(50%_-_var(--page-width)/2_-_4.5rem))] bottom-6 size-10"}`}
                    onClick={() => noteDocRef.current && scrollerOf(noteDocRef.current).scrollTo({ top: 0, behavior: "smooth" })}
                  >
                    <ArrowUp size={isPhone ? 22 : 18} />
                  </button>
                )}
                </>
              ) : open.list !== undefined && !listMarkdown ? (
                <div className="relative h-full min-h-0" onFocus={() => setListTyping(true)} onBlur={() => setListTyping(false)}>
                <ReminderView
                  key={open.list}
                  name={open.list}
                  agentName={authors.a1}
                  version={listVersion}
                  flash={reminderFlash}
                  onFlashed={() => setReminderFlash(null)}
                  onChanged={() => void refreshLists()}
                  onError={setError}
                  onOpenContext={(target) =>
                    void api
                      .dayLink(target)
                      .then((link) => link && openReminderSource(link))
                      .catch(fail)
                  }
                />
                {/* The day's corner buttons on a list too (the developer, 2026-11-09); hidden while I type in it on a phone, as on a day. */}
                {cornerFor("reminders") && !(isPhone && listTyping) && (
                  <PaneButtons corner={cornerFor("reminders")!} />
                )}
                </div>
              ) : (
              <div className="h-full min-h-0 min-w-0 flex-1">
              <Editor
                key={open.id}
                dark={dark}
                twelveHour={prefs.clock_12}
                sectionView={prefs.section_view}
                onSectionView={(view) => void setPref("section_view", view)}
                onThread={setInThread}
                authors={authors}
                triggers={triggers}
                noteDots={open.date ? dots : undefined}
                onOpenNote={(name) => void openNote(name)}
                onNoteDotMenu={openDotMenu}
                onEntryNotes={!open.template ? openEntryNotes : undefined}
                onGrace={setWritingOn}
                onAddendum={setHasAddendum}
                onAddendumThread={setInAddendum}
                onNewEntry={
                  open.list !== undefined
                    ? () => viewRef.current && addReminder(viewRef.current)
                    : (isToday || inAddendum) && !open.template
                      ? () => viewRef.current && startNewEntry(viewRef.current, open.date, session.current.dayStart)
                      : undefined
                }
                corner={open.memory === undefined && !open.template ? cornerFor(open.list !== undefined ? "reminders" : "day") : undefined}
                date={open.date}
                file={open.file}
                noRefresh={open.noRefresh}
                starts={open.starts}
                cursorAtEnd={isToday}
                autoFocus={!isPhone && (dayList !== "pinned" || prefs.pane_pinned) && !settingsOpen && !searching}
                entryDate={isToday ? open.date : undefined}
                dayStart={() => session.current.dayStart}
                template={open.template ? { name: open.template, tools, problems: open.problems ?? [] } : undefined}
                // A phone reads a template and doesn't edit it (Settings, Day: "View template"); a change the agent
                // drafted is still approved here, which is the editor's own change, not typing.
                frozen={isPhone && !!open.template}
                list={open.list}
                memory={open.memory}
                planToday={open.plan?.today}
                dayEmoji={prefs.day_emoji}
                onDayEmoji={(picks) => void setPref("day_emoji", picks)}
                onFileLink={openFileLink}
                viewRef={viewRef}
                onChange={(sent) => onEditorChange(open.id, sent)}
                onError={setError}
                onReady={revealIn}
                onDayLink={(link) => void (open.list !== undefined ? openReminderSource(link) : openDayFromDay(link))}
              />
              </div>
              )}
            </div>
          </>
        ) : (
          <div className="flex-1" />
        )}

        {error && (
          <div className="flex shrink-0 items-center gap-2 border-t border-line px-3 py-1.5 text-danger">
            <span className="flex-1 select-text">{error}</span>
            <button title={t("Dismiss")} className="rounded p-1 hover:bg-hover" onClick={() => setError(null)}>
              <X size={14} />
            </button>
          </div>
        )}
        {/* A phone has nothing else in its footer, so with nothing to say it takes no room. */}
        {(!isPhone || statusWord || addingPhotos) && (
        <footer className="flex h-6 shrink-0 items-center justify-end gap-2 px-3 text-xs text-muted">
          {addingPhotos && (
            <span className="flex items-center gap-1">
              <LoaderCircle size={12} className="animate-spin" />
              {t("Adding…")}
            </span>
          )}
          {away && podLink.why && podLink.why !== "full" ? (
            // What waits on me, not on the network: its way is in settings (the pod's row), a click away.
            <button role="status" className="flex items-center gap-1 font-medium text-accent hover:underline" title={t("Open settings")} onClick={() => openSettings("general")}>
              {podLink.why === "password" ? <KeyRound size={13} /> : <CloudAlert size={13} />}
              {statusWord}
            </button>
          ) : away ? (
            <span role="status" className="flex items-center gap-1 font-medium text-accent">
              {podLink.full ? <CloudAlert size={13} /> : <CloudOff size={13} />}
              {statusWord}
            </span>
          ) : storageWord ? (
            <button role="status" className="flex items-center gap-1 font-medium text-accent hover:underline" title={t("Open settings")} onClick={() => openSettings("general")}>
              <CloudAlert size={13} />
              {storageWord}
            </button>
          ) : (
            statusWord
          )}
        </footer>
        )}
        {noteFocused && open && open.file.line_ending !== "mixed" && (
          <EditBar
            // On a note's page, the one of its two editors I am writing in: its thread's or its document's.
            key={open.chat && !inNoteThread ? "doc" : "main"}
            viewRef={open.chat && !inNoteThread ? noteDocRef : viewRef}
            // On a day: the phone's gallery or camera, the desktop's image picker,
            // in place of the footer's + (the developer, 2026-11-07).
            // In a note's document (the developer, 2026-11-21): photos only, kept
            // in today's attachments; a file for the agent belongs to a day.
            onAddPhoto={
              open.chat
                ? (from) =>
                    isPhone
                      ? pickPhotos(inNoteThread ? viewRef : noteDocRef, today, setError, from, setAddingPhotos, api.addImageData)
                      : pickImages(inNoteThread ? viewRef : noteDocRef, today, setError, setAddingPhotos, true)
                : !open.template && open.list === undefined && open.note === undefined && open.memory === undefined
                  ? (from) => (isPhone ? pickPhotos(viewRef, open.date, setError, from, setAddingPhotos) : pickImages(viewRef, open.date, setError, setAddingPhotos))
                  : undefined
            }
            files={!open.chat}
            // Not in a thread's view: its "Reply…" line is where a reply starts (entries.ts).
            // On a phone only, where it stands in for Ctrl+Enter and the round "+" is
            // hidden while the keyboard is up; the desktop has that "+" all the time,
            // and the two were one too many (the developer, 2026-11-15).
            onNewEntry={
              isPhone && isToday && !inThread && !open.template
                ? () => viewRef.current && startEntry(viewRef.current, open.date, session.current.dayStart)
                : undefined
            }
          />
        )}
        {/* The graph of notes lies over the page, the pane staying beside it. */}
        {graphOpen && (
          <NoteGraph
            notes={notes}
            pane={notesPane}
            active={open?.note ?? null}
            onOpen={(name) => {
              setGraphOpen(false);
              void openNote(name);
            }}
            onIndex={(name) => {
              setNoteTrail(name === "index" ? [] : trailTo(notesPane, name));
              openPaneOn("notes");
            }}
            onClose={() => setGraphOpen(false)}
          />
        )}
        {/* The reader lies over the page too: an article, the list of them, a page being fetched. */}
        {reading.length > 0 && (
          <ReaderLayer
            stack={reading}
            onBack={() => setReading((r) => r.slice(0, -1))}
            onOpen={(next) => setReading((r) => [...r, next])}
            onReplace={(next) => setReading((r) => [...r.slice(0, -1), next])}
            dark={dark}
            sectionView={prefs.section_view}
            onSectionView={(view) => void setPref("section_view", view)}
            onDayLink={(link) => {
              setReading([]);
              void openDayLink(link);
            }}
            onFileLink={(f) => {
              if (f.kind !== "article" && f.kind !== "articles" && f.kind !== "page") setReading([]);
              void openFileLink(f);
            }}
            onOpenFrom={(path) => {
              setReading([]);
              void openTarget(path, (link) => void openDayLink(link), false, (f) => void openFileLink(f)).catch(fail);
            }}
            onQuote={(text, at) => void quoteOnToday(text, at)}
            onSearch={() => openSearch(true)}
            onError={fail}
          />
        )}
        {/* A quote just posted on today, said where it was selected: the way there, for a few seconds. Reading goes on under it. */}
        {posted && (
          <button
            data-posted-chip
            className="fixed z-30 flex h-8 -translate-x-1/2 items-center gap-1.5 rounded-full border border-line bg-bg px-3 text-sm whitespace-nowrap text-muted shadow-md"
            style={{ left: Math.min(Math.max(posted.x, 110), Math.max(110, window.innerWidth - 110)), top: Math.min(posted.y, window.innerHeight - 48) }}
            onMouseDown={(e) => e.preventDefault()}
            onClick={goToPosted}
          >
            <Check size={14} /> {t("Posted")} <span className="text-fg">· {t("Go to today")}</span> <ArrowRight size={14} className="text-fg" />
          </button>
        )}
        {/* Search lies over the page, in its column (ASK-1). It stays mounted, hidden, behind a result gone into: back from it the results are as I left them. */}
        {searching && (
          <div className={resultsHidden ? "hidden" : "contents"}>
            <Search key={`${journal.root} ${searchRun}`} focus={searchFocus} onShow={(result, query, go) => void showResult(result, query, go)} onShowNote={(found, words, go) => void showNoteResult(found, words, go)} onShowReminder={(found, go) => void showReminderResult(found, go)} onShowPlan={(found, go) => void showPlanResult(found, go)} onShowFact={(found, go) => void showFactResult(found, go)} onShowArticle={(found, go) => showArticleResult(found.article, go)} onArticles={() => showArticleResult(null, true)} onShowMemory={(file, go) => void showMemoryResult(file, go)} agent={authors.a1} onOpenLink={openAnswerLink} onAskToday={(question, answer) => void askOnToday(question, answer)} onMeaningSettings={() => openSettings("tools")} onClose={() => void closeSearch()} onError={setError} />
          </div>
        )}
        {/* The way back from a result to the results, where a page's own way back is: over its title. A phone has it in its corner. */}
        {open?.plan && <PlanJump plan={open.plan} away={todayAway} onJump={() => {
                  const view = viewRef.current;
                  const card = view && sectionSpans(view.state.doc).find((s) => s.fields.id === open.plan?.today);
                  if (view && card) view.dispatch({ effects: EditorView.scrollIntoView(card.from, { y: "start", yMargin: 12 }) });
                }} />}
        {searching && resultsHidden && (
          <div className="pointer-events-none absolute inset-x-0 top-3 z-10 max-sm:hidden">
            <div className="mx-auto w-full max-w-(--page-width) pl-(--page-gutter)">
              <button data-back-to-results className="pointer-events-auto flex items-center gap-1 text-sm text-muted hover:text-fg" onClick={backToResults}>
                <ArrowLeft size={14} /> {t("Search results")}
              </button>
            </div>
          </div>
        )}
      </main>

      {noteHistory && (
        <NoteHistory
          name={noteHistory.name}
          before={noteHistory.before}
          title={open?.note === noteHistory.name ? (open.noteMeta?.title || noteHistory.name) : noteHistory.name}
          agentName={authors.a1 || undefined}
          onOpen={(target) => void openTarget(target, (link) => void openDayFromNote(link).catch(fail), false, openFileLink).catch(fail)}
          onClose={() => setNoteHistory(null)}
        />
      )}
      {noteMenu && (
        <NoteMenu
          menu={noteMenu}
          notes={notes}
          onClose={() => setNoteMenu(null)}
          // My copy at once; the log just put in it comes as the sync lands, taken in like any (2026-12-26: opening
          // waited for the sync, seconds on a slow connection with nothing to see).
          onOpen={(name) =>
            void openNote(name)
              .then(() => routeLanded.current)
              .then(() => {
                // A sync that landed while the note was being read was before it was the open one (`took`).
                if (session.current.chat !== name) return;
                setDocVersion((v) => v + 1);
                return refreshNoteMeta();
              })
          }
          onAdd={(name, label, target) => noteChanged(api.addToNote(name, label, target))}
          onStart={startNoteFrom}
          onTakeOut={(name, target) => void takeOutOfNote(name, target)}
          onUndoAdd={(name, target) =>
            // Undo changes my copy of the note: once it has what the pod wrote.
            routeLanded.current
              .then(() => api.dismissFromNote(name, target))
              .then(() => refreshNotes())
              .then(() => api.podSync())
              .catch(fail)
          }
          onRoute={
            podLink.connected
              ? (target) =>
                  api.noteRoute(target).then((r) => {
                    // The menu says what was found at once; the pod wrote the notes, here once synced, and the
                    // dots and counts are read again then (2026-12-06: the menu waited for both).
                    routeLanded.current = api
                      .podSync()
                      .catch(() => undefined)
                      .then(() => refreshNotes())
                      .catch(() => undefined);
                    return r;
                  })
              : undefined
          }
        />
      )}
      <Dialogs />
      <Help />
      <ReminderPopups
        popups={popups}
        onDismiss={dropPopup}
        onOpen={(r) => {
          dropPopup(r);
          void (async () => {
            if (settingsOpen !== null) await closeSettings();
            // A job's answer opens where it was posted; a reminder, its list.
            const link = r.target ? await api.dayLink(r.target).catch(() => null) : null;
            if (link) await openDayLink(link);
            else await openList(r.list);
          })();
        }}
      />
      {workflowsOpen && <Workflows onClose={() => (setWorkflowsOpen(false), unfinished.refresh())} onLink={(target, from) => void openTarget(target, (link) => void openDayLink(link), false, (f) => void openFileLink(f, from)).catch(fail)} />}
      {settingsOpen && (
        <Settings
          // Another journal's settings start afresh: its pod, its rows.
          key={journal.root}
          journal={journal}
          settings={settings}
          dayStart={pendingDayStart ?? settings?.day_start ?? 0}
          section={settingsOpen}
          update={update}
          updateActions={updateActions}
          onDayStart={setPendingDayStart}
          onTemplate={(name) => void changeSetting("template", name)}
          onEditTemplate={(name) => void closeSettings().then(() => editTemplate(name))}
          onOpenMemory={(name) => void closeSettings().then(() => openMemory(name))}
          onWeekStart={(day) => void changeSetting("week_start", day)}
          onDaySummaries={(on) => void changeSetting("day_summaries", on)}
          onTriggers={(list) => void changeSetting("triggers", list)}
          onKeepPrompts={(on) => void changeSetting("keep_prompts", on)}
          onName={(name) => void changeSetting("name", name)}
          prefs={prefs}
          onPref={setPrefHere}
          onCity={setCity}
          onImportFolder={() => void closeSettings().then(pickJournal)}
          onSwitchJournal={(open, stay) =>
            void closeSettings()
              .then(() => switchJournal(open))
              .then((switched) => {
                // From the Journal heading's menu: settings, now of the journal switched to.
                if (switched && stay) openSettings("general");
              })
          }
          onRemoveJournal={forgetJournal}
          onJournalClosed={() => void journalClosed()}
          onSync={syncPod}
          onAgent={tookAgent}
          onClose={() => void closeSettings()}
        />
      )}
    </div>
  );
}

/**
 * The footer's word on saving and syncing: only when something needs attention.
 * Saving and syncing nearly always work, so working shows nothing. `offline`:
 * the journal has a pod that can't be reached; `synced`: the open day is as
 * last synced, so nothing of it waits for the pod. `full`: it can't be reached
 * because the service has no room to start it just now, which isn't this
 * device being offline: the app keeps asking, and the journal is here meanwhile.
 * `why`: the pod is out of reach for a reason of its own (`PodLink.why`), said
 * as that: "Offline" for an account suspended or a password to type sent me
 * looking at my network (2026-11-26).
 */
const AWAY: Record<Away, string> = {
  full: msg("The service is full"),
  password: msg("Password needed"),
  suspended: msg("Account suspended"),
  // The usual cause: the service runs a newer pod than this build knows (beta-first-start.md, START-6).
  untrusted: msg("Update Todayd to open your pod"),
  removed: msg("Access removed"),
};

function statusProblem(status: SaveStatus, offline: boolean, synced: boolean, why: Away | null = null): string | null {
  const away = why ? t(AWAY[why]) : t("Offline");
  switch (status) {
    case "conflict":
      return t("Changed on disk");
    case "error":
      return t("Save failed");
    case "held":
      return t("Not saved: fix the marked lines");
    case "saved":
      return offline ? (synced ? away : t("{away}: saved locally", { away })) : null;
    default:
      return offline ? away : null;
  }
}

/**
 * A day's summary (or its two words) under its date: small, muted with a hint
 * of the accent, so the date leads. A summary is two lines at most until a
 * chevron at its end unfolds it (the developer, 2026-11-06: cut off, with no
 * way to read the rest); the chevron shows only when the text is cut.
 */
/**
 * "10 min left" by today's date from 10 minutes before the day ends (the
 * journal's day start), counting down each minute, in the warning colour
 * (past-days epic, PD-2): time to finish what I'm writing before the day
 * freezes. Nothing at other times.
 */
function DayEndsSoon({ date, dayStart }: { date: string; dayStart: () => number }) {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(new Date()), 5_000);
    return () => window.clearInterval(timer);
  }, []);
  const left = minutesLeft(date, now, dayStart());
  if (left === null || left > 10) return null;
  const at = `${String(dayStart()).padStart(2, "0")}:00`;
  return (
    <span className="shrink-0 text-sm font-medium whitespace-nowrap text-warning" title={t("Today's log closes at {at}", { at })}>
      {t("{left} min left", { left })}
    </span>
  );
}

function DaySummary({ text, long }: { text: string; long: boolean }) {
  const ref = useRef<HTMLDivElement>(null);
  const [cut, setCut] = useState(false);
  const [unfolded, setUnfolded] = useState(false);
  // Measured on each resize: a narrower window cuts more.
  useEffect(() => {
    const el = ref.current;
    if (!el || !long) return;
    const measure = () => setCut(el.scrollHeight > el.clientHeight + 1);
    measure();
    const seen = new ResizeObserver(measure);
    seen.observe(el);
    return () => seen.disconnect();
  }, [text, long, unfolded]);
  const foldable = long && (cut || unfolded);
  return (
    <div className="flex items-end gap-1" style={{ color: "color-mix(in srgb, var(--color-accent) 30%, var(--color-muted))" }}>
      <div
        ref={ref}
        data-day-summary={long ? "" : undefined}
        className={`min-w-0 font-serif text-[0.9375rem] italic max-sm:text-sm ${long ? (unfolded ? "" : "line-clamp-2") : "truncate"}`}
      >
        {text}
      </div>
      {foldable && (
        <button
          aria-label={unfolded ? t("Fold the summary") : t("Show the whole summary")}
          title={unfolded ? t("Fold") : t("Show all")}
          className="mb-0.5 shrink-0 rounded p-0.5 hover:bg-hover hover:text-fg"
          onClick={() => setUnfolded(!unfolded)}
        >
          {unfolded ? <ChevronUp size={isPhone ? 18 : 14} /> : <ChevronDown size={isPhone ? 18 : 14} />}
        </button>
      )}
    </div>
  );
}

function Banner(props: { children: React.ReactNode }) {
  return (
    <div className="flex shrink-0 items-center gap-2 border-y border-line bg-panel px-4 py-2">
      {props.children}
    </div>
  );
}

function Button(props: { onClick: () => void; primary?: boolean; label?: string; children: React.ReactNode }) {
  const color = props.primary
    ? "bg-accent text-bg hover:brightness-110"
    : "bg-hover text-fg hover:bg-line";
  return (
    <button
      onClick={props.onClick}
      title={props.label}
      aria-label={props.label}
      className={`flex shrink-0 items-center gap-2 rounded px-3 py-1 ${color}`}
    >
      {props.children}
    </button>
  );
}
