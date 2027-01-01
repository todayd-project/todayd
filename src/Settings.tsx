import { useEffect, useRef, useState, type ReactNode } from "react";
import { buttonClass, codeHint, errorText, journalWhere, onJournalsWorked, PairForm, shortTime } from "./Pairing";
import { SharedNotes } from "./NoteShare";
import { ArrowLeftRight, Check, ChevronLeft, ChevronRight, LoaderCircle, X } from "lucide-react";
import { ask, Modal, useUnsaved } from "./dialog";
import { isPhone } from "./device";
import { StorageSettings } from "./Storage";
import { DeviceCode, EnterForm, JoinedNote, JoinForm, PrivatePassword, ScanButton, type PutUp } from "./PrivatePassword";
import { actionLine, Row, rowAction } from "./SettingsRow";
import { StorageRow, usePodRoom } from "./PodRoom";
import { StartingPreview } from "./Starting";
import { AgentSettings } from "./Agent";
import { LocalAgentSettings } from "./LocalAgent";
import { LocalTools } from "./LocalTools";
import { MeaningSwitch } from "./MeaningSwitch";
import { Fold, ToolsSettings } from "./Tools";
import {
  api,
  isApiError,
  onPodSynced,
  onPodWork,
  type DevicePod,
  type Joined,
  type JournalInfo,
  type KnownJournal,
  type PodJournal,
  type PodStatus,
  type Prefs,
  type Settings as JournalSettings,
  type AgentInfo,
  type UpdateStatus,
} from "./api";
import { UpdateRow, type UpdateActions } from "./Update";
import { locale, msg, t, tc } from "./i18n";

const HOURS = Array.from({ length: 24 }, (_, h) => h);

/** Text sizes offered for the note, in pixels (prefs.rs accepts 14 to 20). */
const TEXT_SIZES = [14, 15, 16, 17, 18, 19, 20];
/** The languages the app's words are in, each named in itself. */
const LANGUAGES: [Prefs["language"], string][] = [
  ["en", "English"],
  ["ko", "한국어"],
  ["system", isPhone ? msg("Same as the phone") : msg("Same as the desktop")],
];
const THEMES: [Prefs["theme"], string][] = [
  ["light", msg("Light")],
  ["dark", msg("Dark")],
  ["system", isPhone ? msg("Same as the phone") : msg("Same as the desktop")],
];
/** The colour sets (colors.css; `PALETTES` in prefs.rs), each with a dark and a light look. */
const PALETTES: [value: Prefs["palette"], name: string, said: string][] = [
  ["paper", "Paper", msg("Plain, blue ink")],
  ["sunrise", "Sunrise", msg("Warm, apricot")],
  ["dusk", "Dusk", msg("Purple, orchid")],
  ["slate", "Slate", msg("Cool, teal")],
  ["sky", "Sky", msg("Blue")],
];

const hourText = (h: number) => (h === 0 ? t("{time} (midnight)", { time: "00:00" }) : `${String(h).padStart(2, "0")}:00`);

/** Where settings opens: `join` at Pod with Join with an invitation… open (a device with no pod). */
export type SettingsSection = "general" | "join" | "tools";

/**
 * Settings show one section at a time. On a phone each is a page, from a list (`PAGES`); on a computer they are
 * picked from a list at the panel's left, grouped by where the journals are (docs/epics/local-agent.md, LOCAL-3): this computer's own, and the
 * pod's. A group shows only while it has a journal, so with one kind the list is flat, with no headings.
 * With both, one group's sections show, the open journal's at first, and the other group is a row under
 * Appearance, the device's, which is outside the groups.
 */
type Pane = "journals" | "journal" | "day" | "agent" | "tools" | "pod" | "pod-journals" | "pod-day" | "pod-agent" | "pod-tools" | "appearance";
type Group = [title: string, panes: [id: Pane, title: string][]];
/**
 * The groups shown. `pod`: this device has one; `"joining"`: it has none and I asked to connect, so Pod alone
 * shows, with its forms.
 */
export function paneGroups(local: boolean, pod: boolean | "joining"): Group[] {
  const groups: Group[] = [];
  if (local) groups.push([msg("This computer"), [["journals", msg("Journals")], ["day", msg("Day")], ["agent", msg("Agent")], ["tools", msg("Tools")]]]);
  if (pod === "joining") groups.push([msg("The pod"), [["pod", "Pod"]]]);
  else if (pod) groups.push([msg("The pod"), [["pod", "Pod"], ["pod-journals", msg("Journals")], ["pod-day", msg("Day")], ["pod-agent", msg("Agent")], ["pod-tools", msg("Tools")]]]);
  groups.push(["", [["appearance", msg("Appearance")]]]);
  return groups;
}
/**
 * A phone's pages, each with the one it is reached from (`null`: the list). All journals are on one page, the
 * phone's and the pod's, and a journal's own page (`journal`, titled by its name) has its Day; the pod's page
 * has only what is the pod's (the developer, 2026-12-25: journals in two places, and no telling which was which).
 */
const PAGES: Partial<Record<Pane, { title: string; up: Pane | null }>> = {
  journals: { title: msg("Journals"), up: null },
  journal: { title: msg("Journal"), up: "journals" },
  appearance: { title: msg("Appearance"), up: null },
  pod: { title: "Pod", up: null },
  "pod-agent": { title: msg("Agent"), up: "pod" },
  "pod-tools": { title: msg("Tools"), up: "pod" },
};
/**
 * What leaving a pod came to, said over the settings. Kept here for a moment too: with the pod's journal open,
 * the app opens another and settings start afresh, and nothing told whether it had worked (the developer, 2026-12-25).
 */
type Outcome = { text: string; bad: boolean };
let outcomeNow: (Outcome & { at: number }) | null = null;
/** The section last shown, for the next time settings opens in this window; `null` before any was picked. */
let lastPane: Pane | null = null;
/**
 * The journal that was open when it was shown (its folder). With another journal open the section isn't come
 * back to: settings opened on the group of the journal I had left, under the other's name (seen 2027-01-01).
 */
let lastPaneFor: string | null = null;

const WEEKDAYS: JournalSettings["week_start"][] = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
/** Each as it is said. */
const WEEKDAY_NAMES: Record<JournalSettings["week_start"], string> = { sunday: msg("Sunday"), monday: msg("Monday"), tuesday: msg("Tuesday"), wednesday: msg("Wednesday"), thursday: msg("Thursday"), friday: msg("Friday"), saturday: msg("Saturday") };
const capitalized = (s: string) => s[0].toUpperCase() + s.slice(1);

/** The starter template's name; it is created when picked (template.rs). */
const STARTER = "default";

type Props = {
  journal: JournalInfo;
  /** `null` while loading, or when the journal's settings couldn't be read. */
  settings: JournalSettings | null;
  /** The day start shown: the saved one, or one picked but not yet applied. */
  dayStart: number;
  /** Scrolled into view on open. */
  section: SettingsSection;
  onDayStart: (hour: number) => void;
  /** `null`: no template. */
  onTemplate: (name: string | null) => void;
  /** Opens a template in the editor, in place of the day. */
  onEditTemplate: (name: string) => void;
  /** Opens one of the agent's memory files in the editor, in place of the day (MEM-4). */
  onOpenMemory: (name: string) => void;
  onWeekStart: (day: JournalSettings["week_start"]) => void;
  /** Sets whether the app shows past days' two words and summaries (`day_summaries` in `.todayd.json`). */
  onDaySummaries: (on: boolean) => void;
  /** Renames the journal (`name` in `.todayd.json`, which syncs). */
  onName: (name: string) => void;
  /** Sets what starts a log that asks the agent (`triggers` in `.todayd.json`). */
  onTriggers: (triggers: string[]) => void;
  /** Sets whether the pod keeps this journal's prompts (`keep_prompts` in `.todayd.json`, CRED-8). */
  onKeepPrompts: (on: boolean) => void;
  /** This computer's text size and theme; changes apply at once. */
  prefs: Prefs;
  onPref: <K extends keyof Prefs>(key: K, value: Prefs[K]) => void;
  /** Sets the city whose weather Today's icon shows; rejects when no city has the name. */
  onCity: (city: string) => Promise<void>;
  /** Import a folder… (desktop): closes settings and imports the folder picked as a journal. */
  onImportFolder: () => void;
  /** Switches to the journal `open` opens; `stay`: settings opens again on it (the Journal heading's menu). */
  onSwitchJournal: (open: () => Promise<JournalInfo>, stay?: boolean) => void;
  /** Removes the journal at `path` from this device, after asking. */
  onRemoveJournal: (path: string) => Promise<void>;
  /** The open journal was closed in Rust (unticked under Pod): the app opens another, or its welcome screen with none. */
  onJournalClosed: () => void;
  /** Runs a pod command that syncs, after saving the open day, and takes in what it received. */
  /** Runs a pod command after saving the open day (App.tsx, `syncPod`). */
  onSync: <T,>(run: () => Promise<T>) => Promise<T>;
  /** Called with the pod's agent as settings shows or changes it (its name for replies). */
  onAgent?: (info: AgentInfo) => void;
  /** The app's own update and what its row does (Update.tsx); no row without them. */
  update?: UpdateStatus | null;
  updateActions?: UpdateActions;
  onClose: () => void;
};

/**
 * The settings panel, drawn over the note. The note stays mounted underneath,
 * so closing the panel returns to it as it was. Esc is handled in App.tsx.
 */
export function Settings({
  journal,
  settings,
  dayStart,
  section,
  onDayStart,
  onTemplate,
  onEditTemplate,
  onOpenMemory,
  onWeekStart,
  onDaySummaries,
  onName,
  onTriggers,
  onKeepPrompts,
  prefs,
  onPref,
  onCity,
  onImportFolder,
  onSwitchJournal,
  onRemoveJournal,
  onJournalClosed,
  onSync,
  onAgent,
  update,
  updateActions,
  onClose,
}: Props) {
  // The agent's name, heard from the Agent section's answer: the template's line says to ask it. `null` with no pod.
  const [agentName, setAgentName] = useState<string | null>(null);
  const heardAgent = (info: AgentInfo) => {
    setAgentName(info.name);
    onAgent?.(info);
  };
  const panel = useRef<HTMLDivElement>(null);
  // The section shown on a computer.
  // On a phone, the page open, `null` the list of them: it opens at the list each time.
  const [pane, setPane_] = useState<Pane | null>(section === "join" ? "pod" : isPhone ? null : section === "tools" ? "tools" : lastPaneFor === journal.root ? lastPane : null);
  const setPane = (to: Pane | null) => {
    if (!isPhone) {
      lastPane = to;
      lastPaneFor = journal.root;
    }
    setPane_(to);
  };
  const [outcome, setOutcome] = useState<Outcome | null>(() => (outcomeNow && Date.now() - outcomeNow.at < 15_000 ? outcomeNow : null));
  // New journal, its form open under the journals.
  const [adding, setAdding] = useState(false);
  // Rename…, among the open journal's actions: its field over them.
  const [renaming, setRenaming] = useState(false);
  // This device's pod (PJ-8): `undefined` while asking, `null` before it has one.
  const [device, setDevice] = useState<DevicePod | null | undefined>(undefined);
  const loadDevice = () => void api.podDevice().then(setDevice, () => setDevice(null));
  // The journals this device has, each on the pod or not: which groups show, and whose rules Day shows.
  const [known, setKnown] = useState<KnownJournal[] | null>(null);
  const loadKnown = () => void api.knownJournals().then(setKnown, () => setKnown([]));
  // A journal the pod brought or took away while settings show (the developer, 2026-12-25).
  useEffect(() => onJournalsWorked(loadKnown), []);
  /** Counted up by Connect to a pod…, on a device with none: Pod shows, its join form open. */
  const [inviteAsked, setInviteAsked] = useState(section === "join" ? 1 : 0);
  // The open journal's sync with it, for its row.
  const [pod, setPod] = useState<PodStatus | null>(null);
  const [podError, setPodError] = useState<string | null>(null);
  useEffect(() => {
    loadDevice();
    loadKnown();
    api.podStatus().then(setPod, (e) => setPodError(errorText(e)));
    // Live syncs happen on their own; show each one's outcome.
    const stop = onPodSynced(setPod);
    return () => void stop.then((unlisten) => unlisten());
  }, []);
  // Put on the pod: the pod's count of journals changes with it.
  const tookPod = (status: PodStatus) => {
    setPod(status);
    loadDevice();
    loadKnown();
  };

  const nameOf = (k: KnownJournal) => (k.open ? (settings?.name ?? journal.name) : k.name);
  // A phone's page of one journal: which.
  const [atPath, setAtPath] = useState<string | null>(null);
  const at = (known ?? []).find((k) => k.path === atPath);
  // On a phone a pod just connected leads to its journals, to pick from.
  const [fresh, setFresh] = useState(false);

  const locals = (known ?? []).filter((k) => k.pod === null);
  const onPod = (known ?? []).filter((k) => k.pod !== null);
  // Where the open journal is: its own sync says, and before that answers, the list.
  const openOnPod = pod ? pod.connected : onPod.some((k) => k.open);
  const hasPod = device != null ? true : inviteAsked > 0 ? "joining" : false;
  // Nothing is listed before both are known, so no group shows and then goes.
  const loaded = known !== null && device !== undefined;
  const groups = loaded && !isPhone ? paneGroups(locals.length > 0 || !openOnPod || hasPod !== true, hasPod) : [];
  const both = groups.length === 3;
  // The section picked, while it is listed; before any was, the first of the open journal's group: with a
  // pod's journal open, settings opened on this computer's journals, the other group (2026-12-25).
  // A phone's: the page asked for; a journal's own that has gone leads back to all of them.
  const page: Pane | null = pane === "journal" && !at ? "journals" : pane?.startsWith("pod-") && !device ? "pod" : pane;
  const shown: Pane | null = !loaded ? null : isPhone ? page : pane !== null && groups.some(([, panes]) => panes.some(([id]) => id === pane)) ? pane : groups[both && openOnPod ? 1 : 0][1][0][0];
  // A section stays in the page while another shows, hidden, so a half-typed field in it isn't lost and
  // what it asked the pod isn't asked again.
  const paneClass = (id: Pane) => (id === shown ? "empty:hidden" : "hidden");
  // A computer with both groups: one shows at a time, the other a row that leads to it (2026-12-25: ten rows,
  // two of each name, to find Appearance under). The one of the section shown; with Appearance, the one
  // before it, and at first the open journal's.
  const inGroup = groups.findIndex(([title, panes]) => title !== "" && panes.some(([id]) => id === shown));
  const lastGroup = useRef<number | null>(null);
  if (inGroup >= 0) lastGroup.current = inGroup;
  const openGroup = lastGroup.current ?? (openOnPod ? 1 : 0);
  const openName = settings?.name ?? journal.name;
  // The open journal comes first, the others and a new one under it (the developer, 2026-12-25: New journal…
  // and Connect to a pod… stood over the journal in use).
  const others = locals.filter((k) => !k.open);
  const othersTitle = !openOnPod && others.length > 0 ? t("Other journals") : t("Journals");
  const connect = () => {
    setInviteAsked((n) => n + 1);
    setPane("pod");
  };
  /** A phone's page by its row's words: a journal's is under its name, and with no pod the pod's is the way to one. */
  const pageTitle = (id: Pane): string => (id === "pod" && !device ? t("Connect to a pod") : id === "journal" && at ? nameOf(at) : t(PAGES[id]?.title ?? ""));
  /** A phone's step back. */
  const up = () => setPane((shown && PAGES[shown]?.up) ?? null);
  const rowTo = (id: Pane, open = () => setPane(id)) => (
    <button key={id} data-page={id} className="flex w-full items-center gap-3 border-b border-line py-3.5 text-left text-base" onClick={open}>
      <span className="min-w-0 flex-1 truncate">{pageTitle(id)}</span>
      {/* The pod's name, beside what it is: alone it said nothing (the developer, 2026-12-25). */}
      {id === "pod" && device && <span className="max-w-[60%] truncate text-sm text-muted">{device.name}</span>}
      <ChevronRight size={18} className="shrink-0 text-muted" />
    </button>
  );
  const openJournal = (path: string) => onSwitchJournal(() => api.openKnownJournal(path), true);
  /** Open, on a phone: to the journal itself, settings closed. */
  const goTo = (path: string) => onSwitchJournal(() => api.openKnownJournal(path));
  const toJournal = (path: string) => {
    setAtPath(path);
    setPane("journal");
  };

  // Take the focus, so the keyboard works in the panel and not in the note.
  useEffect(() => {
    panel.current?.focus();
  }, [section]);

  // A phone's way back (Android's button, an iPhone's swipe) is an Escape: a page's goes to the list, the
  // list's closes settings (App.tsx). On the document, so a field that takes the key for itself comes first.
  const upNow = useRef(up);
  upNow.current = up;
  const inPage = isPhone && shown !== null;
  useEffect(() => {
    if (!inPage) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      e.preventDefault();
      upNow.current();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [inPage]);
  // Each page from its top.
  const body = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (isPhone && body.current) body.current.scrollTop = 0;
  }, [shown]);

  // On a phone the keyboard opening resizes the window: the field being typed in is brought back into
  // sight (a form opened low on the page had its field under the keyboard, 2026-11-20).
  useEffect(() => {
    if (!isPhone) return;
    const follow = () => {
      const field = document.activeElement;
      if (field instanceof HTMLElement && field.matches("input, textarea") && panel.current?.contains(field)) field.scrollIntoView({ block: "center" });
    };
    window.addEventListener("resize", follow);
    return () => window.removeEventListener("resize", follow);
  }, []);

  // The open journal's own rows: its name, where it is kept, and its actions (Rename…, Put on the pod, Remove…),
  // under the journals of the group it is in.
  const opened = (
    <div data-open-journal>
      <Section
        title={tc("Open", "the journal that is open")}
        heading={!isPhone &&
          <span className="flex min-w-0 flex-1 items-center gap-3">
            {/* Its folder, for whoever wants to find it on disk; not a thing to manage here. */}
            <span className="truncate text-sm font-semibold tracking-normal text-fg normal-case" title={journal.root}>
              {openName}
            </span>
            {pod && (
              <span className="ml-auto shrink-0 text-xs font-normal tracking-normal text-muted normal-case" data-journal-kind>
                {pod.connected ? t("on the pod") : t("this computer only")}
              </span>
            )}
          </span>
        }
      >
        {renaming && <RenameField name={openName} onName={onName} onClose={() => setRenaming(false)} />}
        {pod && device !== undefined && (
          <JournalSync
            status={pod}
            device={device}
            root={journal.root}
            name={openName}
            onStatus={tookPod}
            onSync={onSync}
            onOpen={openJournal}
            onRename={renaming ? undefined : () => setRenaming(true)}
            onRemove={() => void onRemoveJournal(journal.root)}
          />
        )}
        {podError && <p className="mt-1.5 text-xs text-danger select-text">{podError}</p>}
        {/* Its sync not known: the name can still be changed. */}
        {!(pod && device !== undefined) && !renaming && (
          <div className={actionLine}>
            <button className={rowAction} onClick={() => setRenaming(true)}>
              {t("Rename…")}
            </button>
          </div>
        )}
      </Section>
      {/* Everything this journal shares on the web, to look over and stop (NoteShare.tsx); nothing without a hosted pod. */}
      <SharedNotes />
    </div>
  );

  const dayRules = (journals: KnownJournal[]) => (
    <DayRules journals={journals} open={journal.root} settings={settings} dayStart={dayStart} onDayStart={onDayStart} onWeekStart={onWeekStart} onDaySummaries={onDaySummaries} onTemplate={onTemplate} onEditTemplate={onEditTemplate} agentName={agentName} />
  );

  return (
    // Clicking the dimmed area around the panel closes it, asking first
    // when a form in it holds words not yet saved (`useUnsaved`).
    <Modal discard={t("Close settings and discard what you typed?")} className="items-start p-6 pt-16 max-sm:p-0" onCancel={onClose}>
      <div
        ref={panel}
        tabIndex={-1}
        role="dialog"
        aria-label={t("Settings")}
        className={`flex max-h-full w-full flex-col rounded-lg border border-line bg-panel outline-none max-sm:h-full max-sm:max-w-none max-sm:rounded-none max-sm:border-0 ${
          // The panel keeps one size whichever section shows, so it doesn't jump between them.
          isPhone ? "h-[40rem] max-w-lg" : "h-[40rem] max-w-3xl"
        }`}
      >
        {/* On a phone as tall as the day list's top row, with a larger button for a finger, a band in the note's
            colour, set apart from the body (the developer, 2026-11-21). In a page, its name and the way back. */}
        <div className={`flex shrink-0 items-center border-b border-line px-4 ${isPhone ? "h-14 bg-bg" : "h-11"}`}>
          {inPage && (
            <button aria-label={t("Back")} className="-ml-2 rounded p-2 text-muted" onClick={up}>
              <ChevronLeft size={22} />
            </button>
          )}
          <h2 className={`min-w-0 flex-1 truncate font-semibold ${isPhone ? "text-lg" : ""}`}>{inPage && shown ? pageTitle(shown) : t("Settings")}</h2>
          {!inPage && (
            <button aria-label={t("Close")} className={`rounded text-muted hover:bg-hover hover:text-fg ${isPhone ? "p-2" : "p-1"}`} onClick={onClose}>
              <X size={isPhone ? 22 : 16} />
            </button>
          )}
        </div>

        <div className="flex min-h-0 flex-1">
        {!isPhone && (
          <nav className="w-44 shrink-0 overflow-y-auto border-r border-line p-2" aria-label={t("Sections")}>
            {/* With both kinds of journal, one group's sections show, flat: the open journal's at first. The other
                group is one row over the list, in a frame of its own, which leads to it (the developer,
                2027-01-01: two groups with the same four names each were eight rows where four apply; then that
                row right under Appearance read as part of Appearance; a switch of two halves over the list and the
                row at the list's foot, small and muted, were tried between). A group that isn't the open journal's says whose it is, over its rows. */}
            {both &&
              groups.map(([group, panes], i) =>
                group && i !== openGroup ? (
                  <button key={group} className="mb-2 flex w-full shrink-0 items-center gap-1.5 rounded border border-line px-2 py-1 text-left text-fg hover:bg-hover" data-pane-group onClick={() => setPane(panes[0][0])}>
                    <ArrowLeftRight size={13} className="shrink-0 text-muted" />
                    <span className="min-w-0 flex-1 truncate">{t(group)}</span>
                  </button>
                ) : null,
              )}
            {groups.map(([group, panes], i) =>
              both && group && i !== openGroup ? null : (
                <div key={group} className={both && !group ? "mt-2 border-t border-line pt-2" : "mb-3"} data-group={group}>
                  {both && group && i !== (openOnPod ? 1 : 0) && (
                    <p className="px-2 pt-1 pb-1 text-xs font-semibold tracking-wide text-muted uppercase" data-pane-caption>
                      {t(group)}
                    </p>
                  )}
                  {panes.map(([id, title]) => (
                    <button
                      key={id}
                      aria-current={shown === id}
                      className={`block w-full rounded py-1 pr-2 pl-2 text-left ${shown === id ? "bg-hover text-fg" : "text-muted hover:bg-hover hover:text-fg"}`}
                      onClick={() => setPane(id)}
                    >
                      {t(title)}
                    </button>
                  ))}
                </div>
              ),
            )}
          </nav>
        )}
        {/* Each section in a box of its own (`data-pane`), one shown at a time. */}
        <div ref={body} className="min-h-0 flex-1 overflow-y-auto px-4 pb-5">
          {outcome && (
            <p className={`pt-4 text-sm select-text ${outcome.bad ? "text-danger" : "text-fg"}`} role="status" data-outcome>
              {outcome.text}
            </p>
          )}
          {/* On a phone, a list of the pages (the developer, 2026-12-25: two rows of tabs, "Pod" in both, looked poor). */}
          {isPhone && loaded && shown === null && (
            <nav aria-label={t("Sections")}>
              {rowTo("journals")}
              {rowTo("appearance")}
              {rowTo("pod", device ? undefined : connect)}
            </nav>
          )}
          {/* On a phone, every journal on one page by where it is kept: the phone's here, the pod's under them
              (DevicePodSection), a new one last. */}
          {isPhone && (
            <div data-pane="journals" className={paneClass("journals")}>
              {fresh && device && <p className="pt-4 text-base font-semibold">{t("Connected. Which journals do you want on this phone?")}</p>}
              {locals.length > 0 && (
                <Section title={t("Journals")} heading={t("On this phone only")}>
                  {locals.map((k) => (
                    <JournalLine key={k.path} name={nameOf(k)} open={k.open} trouble={k.found ? null : t("folder not found")} onPage={() => toJournal(k.path)} onOpen={k.found ? () => goTo(k.path) : undefined} />
                  ))}
                </Section>
              )}
            </div>
          )}
          {/* One journal's page: where it is, its actions, and how its day is set up. */}
          {isPhone && (
            <div data-pane="journal" className={paneClass("journal")}>
              {at && <p className="pt-4 text-sm text-muted" data-journal-kind>{journalWhere(at)}</p>}
              <div className={at?.open ? "" : "hidden"}>{opened}</div>
              {at && !at.open && (
                <div className={actionLine}>
                  {at.found && (
                    <button className={rowAction} onClick={() => goTo(at.path)}>
                      {t("Open")}
                    </button>
                  )}
                  {at.pod === null && (
                    <button className={rowAction} onClick={() => void onRemoveJournal(at.path).then(loadKnown)}>
                      {t("Remove from {here}…", { here: t("this phone") })}
                    </button>
                  )}
                </div>
              )}
            </div>
          )}
          {/* This computer's journals: each to open or remove, a new one, and the way to a pod. */}
          {!isPhone && (
          <div data-pane="journals" className={paneClass("journals")}>
          {!openOnPod && opened}
          <Section title={othersTitle} untitled={!openOnPod && others.length === 0}>
            {others.length > 0 && <JournalRows journals={others} onOpen={openJournal} onRemove={(path) => void onRemoveJournal(path).then(loadKnown)} />}
            <div className={actionLine}>
              {!adding && (
                <button className={rowAction} onClick={() => setAdding(true)}>
                  {t("New journal…")}
                </button>
              )}
              <button className={rowAction} onClick={onImportFolder}>
                {t("Import a folder…")}
              </button>
              {/* The way to the other kind, quiet, only while this device has no pod: the pod's group shows with it. */}
              {device === null && (
                <button
                  className="text-xs text-muted hover:text-fg"
                  onClick={connect}
                >
                  {t("Connect to a pod…")}
                </button>
              )}
            </div>
            {adding && shown === "journals" && <NewJournal onSwitchJournal={onSwitchJournal} onCancel={() => setAdding(false)} />}
          </Section>
          </div>
          )}

          {!isPhone && <div data-pane="day" className={paneClass("day")}>{dayRules(locals)}</div>}

          {/* This computer's agent: a program on it answers in a journal that isn't on a pod (docs/epics/local-agent.md). */}
          {!isPhone && (
            <div data-pane="agent" className={paneClass("agent")}>
              {/* The ask words are the open journal's: shown by the agent that answers in it. */}
              <LocalAgentSettings triggers={openOnPod ? undefined : settings?.triggers} onTriggers={onTriggers} />
            </div>
          )}
          {!isPhone && (
            <div data-pane="tools" className={paneClass("tools")}>
              {/* The open journal's connections (its calendar, the markets) are set where it is: here for one that isn't on a pod, under the pod's Tools for one that is. */}
              <LocalTools
                switches={<MeaningSwitch />}
                connections={!openOnPod && <ToolsSettings key="tools here" own template={settings?.template ?? null} onInfo={heardAgent} />}
              />
            </div>
          )}

          {!isPhone && openOnPod && <div className={paneClass("pod-journals")}>{opened}</div>}
          {/* The pod's Pod and Journals are one component, which holds what it asked the pod: each shows its part. */}
          <div>
            {device !== undefined && (
              <DevicePodSection
                device={device}
                open={journal.root}
                show={shown === "pod-journals" || (isPhone && shown === "journals") ? "journals" : shown === "pod" ? "pod" : shown === "journal" ? "journal" : "none"}
                onDevice={(d) => {
                  setDevice(d);
                  loadKnown();
                }}
                one={shown === "journal" ? at?.path : undefined}
                onPage={toJournal}
                onOutcome={(said) => {
                  outcomeNow = said && { ...said, at: Date.now() };
                  setOutcome(said);
                  if (said && !said.bad && isPhone) setPane(null);
                }}
                onConnected={() => {
                  if (!isPhone) return;
                  setFresh(true);
                  setPane("journals");
                }}
                onSync={onSync}
                onJournalClosed={onJournalClosed}
                onOpen={isPhone ? goTo : openJournal}
                invite={inviteAsked}
                // A journal on this device only is offered to a pod just made, one click (beta-first-start.md, START-1).
                putUp={
                  pod && !pod.connected
                    ? {
                        name: openName,
                        run: async () => {
                          const status = await onSync(() => api.podConnect());
                          // Its folder moved into the pod's: the app opens it there, settings still open.
                          if (status.moved_to) onSwitchJournal(() => api.openKnownJournal(status.moved_to!), true);
                          else tookPod(status);
                        },
                      }
                    : undefined
                }
              />
            )}
          </div>
          {/* On a phone the pod's other pages are under its own. */}
          {isPhone && device != null && shown === "pod" && (
            <nav aria-label={t("The pod's sections")} className="mt-4 border-t border-line">
              {(["pod-agent", "pod-tools"] as const).map((id) => rowTo(id))}
            </nav>
          )}
          {isPhone && (
            <div className={paneClass("journals")}>
              <div className={actionLine}>
                {!adding && (
                  <button className={rowAction} onClick={() => setAdding(true)}>
                    {t("New journal…")}
                  </button>
                )}
              </div>
              {adding && shown === "journals" && <NewJournal onSwitchJournal={onSwitchJournal} onCancel={() => setAdding(false)} />}
              <LeftoverFolders />
            </div>
          )}
          {isPhone && at && (
            <div className={paneClass("journal")}>
              <h3 className="mt-6 border-t border-line pt-4 text-xs font-semibold tracking-wide text-muted uppercase">{t("Day")}</h3>
              {dayRules([at])}
            </div>
          )}
          {!isPhone && (
          <div className={paneClass("pod-journals")}>
            {/* The way to the other kind, quiet, while every journal here is the pod's. */}
            {locals.length === 0 && device != null && (
              <div className={actionLine}>
                {!adding && (
                  <button className="text-xs text-muted hover:text-fg" onClick={() => setAdding(true)}>
                    {t("New journal on this computer…")}
                  </button>
                )}
              </div>
            )}
            {adding && shown === "pod-journals" && <NewJournal onSwitchJournal={onSwitchJournal} onCancel={() => setAdding(false)} />}
          </div>
          )}
          {!isPhone && <div data-pane="pod-day" className={paneClass("pod-day")}>{dayRules(onPod)}</div>}
          {/* Asked again for a new pod. */}
          <div data-pane="pod-agent" className={paneClass("pod-agent")}>
            <AgentSettings key={`agent ${device?.address}`} onInfo={heardAgent} onOpenMemory={onOpenMemory} triggers={openOnPod ? settings?.triggers : undefined} onTriggers={onTriggers} keepPrompts={settings?.keep_prompts} onKeepPrompts={onKeepPrompts} />
          </div>
          <div data-pane="pod-tools" className={paneClass("pod-tools")}>
            {device != null && <ToolsSettings key={`tools ${device?.address}`} connections={openOnPod} template={settings?.template ?? null} onInfo={heardAgent} />}
          </div>

          <div data-pane="appearance" className={paneClass("appearance")}>
          <Section title={t("Appearance")}>
            {/* Of every row here, so over them: it stood under the last, as if said of that one (2026-12-25). */}
            <p className="mb-3 text-xs text-muted">
              {t("Applied at once, and saved on {here} rather than in the journal folder.", { here: isPhone ? t("this phone") : t("this computer") })}
            </p>
            <label className="flex items-center gap-3">
              <span className="flex-1">{t("Text size")}</span>
              <select
                className="rounded border border-line bg-bg px-2 py-1"
                value={prefs.text_size}
                onChange={(e) => onPref("text_size", Number(e.target.value))}
              >
                {(TEXT_SIZES.includes(prefs.text_size) ? TEXT_SIZES : [...TEXT_SIZES, prefs.text_size].sort((a, b) => a - b)).map(
                  (size) => (
                    <option key={size} value={size}>
                      {size === 17 ? t("17 (default)") : size}
                    </option>
                  ),
                )}
              </select>
            </label>
            {/* A few choices, all in view: pills, as the agent's names are, and each colour set drawn in its own
                colours. They were the system's dropdowns, grey slabs of three widths (2026-12-25). */}
            <div className="mt-4 flex flex-wrap items-center gap-x-3 gap-y-1.5">
              <span className="flex-1">{t("Theme")}</span>
              <Pills label={t("Theme")} value={prefs.theme} options={THEMES.map(([value, name]) => [value, t(name)] as const)} onChange={(theme) => onPref("theme", theme)} />
            </div>
            <div className="mt-4 flex flex-wrap items-center gap-x-3 gap-y-1.5">
              <span className="flex-1">{t("Language")}</span>
              <Pills label={t("Language")} value={prefs.language} options={LANGUAGES.map(([value, name]) => [value, t(name)] as const)} onChange={(language) => onPref("language", language)} />
            </div>
            <div className="mt-4 flex flex-wrap items-center gap-x-3 gap-y-1.5">
              <span className="flex-1">{t("Colours")}</span>
              <div role="radiogroup" aria-label={t("Colours")} className={isPhone ? "grid w-full grid-cols-5 gap-1.5" : "flex flex-wrap gap-1.5"}>
                {PALETTES.map(([value, name, said]) => (
                  <button
                    key={value}
                    type="button"
                    role="radio"
                    aria-checked={prefs.palette === value}
                    data-palette={value}
                    title={`${name}: ${t(said).toLowerCase()}`}
                    className={`flex ${isPhone ? "min-w-0" : "w-16"} flex-col items-center gap-1 rounded-lg border bg-bg px-1 pt-2 pb-1 text-xs text-fg ${
                      prefs.palette === value ? "border-accent ring-1 ring-accent" : "border-line hover:border-muted"
                    }`}
                    onClick={() => onPref("palette", value)}
                  >
                    <span className="flex items-center gap-1" aria-hidden>
                      <span className="size-3 rounded-full bg-accent" />
                      <span className="h-1 w-5 rounded-full bg-muted" />
                    </span>
                    {name}
                  </button>
                ))}
              </div>
            </div>
            <div className="mt-4 flex flex-wrap items-center gap-x-3 gap-y-1.5">
              <span className="flex-1">{t("Clock")}</span>
              <Pills
                label={t("Clock")}
                value={prefs.clock_12 ? "12" : "24"}
                options={[
                  ["24", "17:00"],
                  ["12", "5:00 pm"],
                ]}
                onChange={(clock) => onPref("clock_12", clock === "12")}
              />
            </div>
            <label className="mt-4 flex items-center gap-3">
              <span className="flex-1">{t(`Days listed before "Earlier"`)}</span>
              <DaysShown value={prefs.days_shown} onChange={(n) => onPref("days_shown", n)} />
            </label>
            <label className="mt-4 flex flex-wrap items-center gap-x-3 gap-y-1.5">
              <span className="flex-1">
                {t("City")}
                <span className="block text-xs text-muted">{t("Today's icon shows its weather, from Open-Meteo.com")}</span>
              </span>
              <City value={prefs.city} onChange={onCity} />
            </label>
            {/* What a day's first start shows while the pod wakes (Starting.tsx), to look at without waiting for a morning. */}
            <div className="mt-4 flex items-center gap-3">
              <span className="flex-1">{t("The drawings shown while a day starts")}</span>
              <span className="text-xs">
                <StartingPreview />
              </span>
            </div>
          </Section>
          {/* The version running and its update (Update.tsx). A computer's only: a phone's app is updated by a
              store or by hand, and "Check for updates" there did nothing (the developer, 2026-12-25). */}
          {!isPhone && update && updateActions && (
            <div className="mt-6">
              <Section title={t("This app")}>
                <UpdateRow status={update} actions={updateActions} />
              </Section>
            </div>
          )}
          {/* Apart from Appearance's rows: its heading sat right under their last line (seen in the window). */}
          <div className="mt-6">
            <Section title={t("A problem?")}>
              <CopyReport />
            </Section>
          </div>
          </div>

        </div>
        </div>
      </div>
    </Modal>
  );
}

/**
 * How a day is set up, a journal's own (`.todayd.json`): a group's Day shows the rules of one of its journals, the
 * only one, or with several the one picked at its top, the open journal first (LOCAL-3). The open journal's go
 * through the app, which follows them (a changed day start waits for settings to close); another journal's are
 * read and set by its folder, at once. Templates are edited in the page, so only the open journal's.
 */
function DayRules(props: {
  /** The group's journals. */
  journals: KnownJournal[];
  /** The open journal's folder, and its settings and handlers. */
  open: string;
  settings: JournalSettings | null;
  dayStart: number;
  onDayStart: (hour: number) => void;
  onWeekStart: (day: JournalSettings["week_start"]) => void;
  onDaySummaries: (on: boolean) => void;
  onTemplate: (name: string | null) => void;
  onEditTemplate: (name: string) => void;
  agentName: string | null;
}) {
  const { open, dayStart, onDayStart, onWeekStart, onDaySummaries, onTemplate, onEditTemplate, agentName } = props;
  const listed = [...props.journals.filter((k) => k.path === open), ...props.journals.filter((k) => k.path !== open && k.found)];
  const [picked, setPicked] = useState<string | null>(null);
  // Before the list is known, or for a journal it lacks, the open one.
  const path = picked && listed.some((k) => k.path === picked) ? picked : (listed[0]?.path ?? open);
  const isOpen = path === open;
  const [other, setOther] = useState<JournalSettings | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    setOther(null);
    setError(null);
    if (!isOpen) api.settingsAt(path).then(setOther, (e) => setError(errorText(e)));
  }, [path, isOpen]);
  const settings = isOpen ? props.settings : other;
  const change = <K extends "day_start" | "template" | "week_start" | "day_summaries">(key: K, value: JournalSettings[K]) =>
    void api.setSettingAt(path, key, value).then(
      (now) => (setOther(now), setError(null)),
      (e) => setError(errorText(e)),
    );
  const templates = settings?.templates ?? [];
  // The starter is offered until it exists; a template named in the file but
  // missing still shows, so the list matches the setting.
  const templateChoices = [...new Set([...templates, STARTER, ...(settings?.template ? [settings.template] : [])])].sort();
  return (
          <Section title={t("Day")}>
      {/* Whose rules these are, with several journals in the group; the open one first. */}
      {listed.length > 1 && (
        <label className="mb-4 flex items-center gap-3">
          <span className="flex-1">{t("Journal")}</span>
          <select aria-label={t("Journal")} className="rounded border border-line bg-bg px-2 py-1" value={path} onChange={(e) => setPicked(e.target.value)}>
            {listed.map((k) => (
              <option key={k.path} value={k.path}>
                {k.path === open ? t("{name} (in use)", { name: k.name }) : k.name}
              </option>
            ))}
          </select>
        </label>
      )}
      <label className="flex items-center gap-3">
        <span className="flex-1">{t("A new day starts at")}</span>
        <select
          className="rounded border border-line bg-bg px-2 py-1 disabled:opacity-50"
          value={isOpen ? dayStart : (settings?.day_start ?? 0)}
          disabled={!settings}
          onChange={(e) => (isOpen ? onDayStart(Number(e.target.value)) : change("day_start", Number(e.target.value)))}
        >
          {HOURS.map((h) => (
            <option key={h} value={h}>
              {hourText(h)}
            </option>
          ))}
        </select>
      </label>
      <p className="mt-1.5 text-xs text-muted">
        {isOpen
          ? t("Anything written before this hour goes into the previous day. Applied when you close settings; existing days are not changed.")
          : t("Anything written before this hour goes into the previous day. Existing days are not changed.")}
      </p>
      {settings?.warnings.map((w) => (
        <p key={w} className="mt-1.5 text-xs text-danger">
          {w}
        </p>
      ))}
      <label className="mt-4 flex items-center gap-3">
        <span className="flex-1">{t("The week starts on")}</span>
        <select
          className="rounded border border-line bg-bg px-2 py-1 disabled:opacity-50"
          value={settings?.week_start ?? "sunday"}
          disabled={!settings}
          onChange={(e) => (isOpen ? onWeekStart(e.target.value as JournalSettings["week_start"]) : change("week_start", e.target.value as JournalSettings["week_start"]))}
        >
          {WEEKDAYS.map((day) => (
            <option key={day} value={day}>
              {t(WEEKDAY_NAMES[day])}
            </option>
          ))}
        </select>
      </label>
      <p className="mt-1.5 text-xs text-muted">{t("For the day list's weeks and the week's plan.")}</p>
      {/* The agent's two words and summary of each past day, which some would rather not see (the developer, 2027-01-01): off, none is shown and a day's row says its counts; they are still written, for the agent's list of days. */}
      <div className="mt-4 flex items-center gap-3">
        <span className="flex-1">{t("Day summaries")}</span>
        <label className="-m-2 flex shrink-0 p-2" data-box><input
          type="checkbox"
          aria-label={t("Day summaries")}
          data-day="summaries"
          checked={settings?.day_summaries ?? true}
          disabled={!settings}
          onChange={(e) => (isOpen ? onDaySummaries(e.target.checked) : change("day_summaries", e.target.checked))}
        /></label>
      </div>
      <p className="mt-1.5 text-xs text-muted">{t("Two words and a short summary on each past day. Off, a day shows its counts; the agent still keeps them for itself.")}</p>
      {/* The daily template, once a section of its own: with the day's start and the week's, it is how a day is set up (the developer, 2026-11-12). */}
      <label className="mt-4 flex items-center gap-3">
        <span className="flex-1 shrink-0">{t("New days start with")}</span>
        <select
          className="min-w-0 max-w-[55%] rounded border border-line bg-bg px-2 py-1 disabled:opacity-50"
          value={settings?.template ?? ""}
          disabled={!settings}
          onChange={(e) => (isOpen ? onTemplate(e.target.value || null) : change("template", e.target.value || null))}
        >
          <option value="">{t("No template")}</option>
          {templateChoices.map((name) => (
            <option key={name} value={name}>
              {name === STARTER && !templates.includes(STARTER) ? t("{name} (a starter, created when picked)", { name }) : name}
            </option>
          ))}
        </select>
      </label>
      <p className="mt-1.5 text-xs text-muted">
        {t("The sections each new day opens with. A change applies from the next new day; earlier days keep theirs.")}
        {isPhone
          ? " " + (agentName ? t("To edit a template, use the desktop app, or ask {name} to change it.", { name: agentName }) : t("To edit a template, use the desktop app."))
          : isOpen && agentName && " " + t("Edit it here, or ask {name} to change it.", { name: agentName })}
      </p>
      {settings?.template_problem && (
        <p className="mt-1.5 text-xs text-danger select-text">
          {t("New days get no sections.")} {settings.template_problem}
        </p>
      )}
      {/* A phone reads the template picked above and doesn't edit it (the developer, 2026-12-09: view only
          is fine, any of the templates by picking it, and say that editing is the desktop app's). */}
      {isPhone && isOpen && settings?.template && (
        <div className="mt-3">
          <button className={`${rowAction} text-xs`} onClick={() => settings.template && onEditTemplate(settings.template)}>
            {t("View template")}
          </button>
        </div>
      )}
      {/* A template is edited in the page, which is the open journal's. */}
      {!isPhone && !isOpen && <p className="mt-3 text-xs text-muted">{listed.some((k) => k.path === path) ? t("To edit its templates, open {name}.", { name: listed.find((k) => k.path === path)!.name }) : t("To edit its templates, open this journal.")}</p>}
      {error && <p className="mt-1.5 text-xs text-danger select-text">{error}</p>}
      {!isPhone && isOpen && (
        <TemplateFiles
          active={settings?.template ?? null}
          templates={templates}
          disabled={!settings}
          onEdit={onEditTemplate}
        />
      )}
    </Section>
  );
}

/**
 * Under a journal being brought to the phone: how far it is, and that nobody has to wait for it (the developer,
 * 2026-12-25: a spinner alone, "I don't know whether I should wait"). The count is Rust's words ("… 40 of 442 files").
 */
function Coming({ words }: { words: string }) {
  const count = words.match(/(\d+) of (\d+)/);
  return (
    <div className="border-b border-line py-2.5 text-xs text-muted" data-coming>
      {count && (
        <div className="mb-1.5 h-1 overflow-hidden rounded bg-hover">
          <div className="h-full bg-accent transition-[width]" style={{ width: `${(100 * Number(count[1])) / Math.max(1, Number(count[2]))}%` }} />
        </div>
      )}
      <p className="text-fg">{count ? t("{n} of {total} files", { n: count[1], total: count[2] }) : t("Asking the pod for it…")}</p>
      <p className="mt-1">
        {t("It opens when it is ready. You don't have to wait: go back and write, and you are told. Keep Todayd open.")}
      </p>
    </div>
  );
}

/**
 * A journal on a phone's Journals page: its name, which leads to its own page, and at the line's end the one
 * thing to do with it: Open, or Add to phone for one of the pod's that isn't here.
 */
function JournalLine(props: { name: string; open: boolean; doing?: string; trouble?: string | null; onPage?: () => void; onOpen?: () => void; onAdd?: () => void }) {
  const name = (
    <>
      <span className="flex items-center gap-1 text-base">
        <span className="truncate">{props.name}</span>
        {/* That the name leads somewhere: its own page. */}
        {props.onPage && <ChevronRight size={16} className="shrink-0 text-muted" />}
      </span>
      {!props.doing && props.trouble && <span className="block truncate text-xs text-danger">{props.trouble}</span>}
    </>
  );
  const button = `${rowAction} shrink-0 px-3 py-1.5 text-sm`;
  return (
    <div className="flex min-h-12 items-center gap-3 border-b border-line" data-journal-line>
      {props.onPage ? (
        <button className="min-w-0 flex-1 py-2.5 text-left" onClick={props.onPage}>
          {name}
        </button>
      ) : (
        <span className="min-w-0 flex-1 py-2.5">{name}</span>
      )}
      {props.doing ? (
        <span className="flex shrink-0 items-center gap-2 text-xs text-muted">
          <LoaderCircle size={14} className="animate-spin" />
          {props.doing}
        </span>
      ) : props.open ? (
        <span className="flex shrink-0 items-center gap-1 text-sm text-accent">
          <Check size={16} />
          {t("In use")}
        </span>
      ) : props.onAdd ? (
        <button className={button} onClick={props.onAdd}>
          {t("Add to phone")}
        </button>
      ) : (
        props.onOpen && (
          <button className={button} onClick={props.onOpen}>
            {t("Open")}
          </button>
        )
      )}
    </div>
  );
}

/** A group's journals on this device, one to a line: the open one said, another opened or removed from here. */
function JournalRows({ journals, onOpen, onRemove }: { journals: KnownJournal[]; onOpen: (path: string) => void; onRemove: (path: string) => void }) {
  return (
    <div data-journals>
      {journals.map((k) => (
        <div key={k.path} className="flex items-center gap-3 py-0.5 max-sm:py-1" data-journal-row>
          <span className="min-w-0 flex-1 truncate" title={k.path}>
            {k.name}
          </span>
          {k.open ? (
            <span className="shrink-0 text-xs text-muted">{t("in use")}</span>
          ) : (
            <>
              {!k.found && <span className="shrink-0 text-xs text-danger">{t("folder not found")}</span>}
              {k.found && (
                <button className={`${rowAction} text-xs`} onClick={() => onOpen(k.path)}>
                  {t("Open")}
                </button>
              )}
              <button className={`${rowAction} text-xs`} onClick={() => onRemove(k.path)}>
                {t("Remove…")}
              </button>
            </>
          )}
        </div>
      ))}
    </div>
  );
}

/**
 * Editing, adding and finding template files. "New template" makes a new
 * file as a copy of a template (the active one unless I pick another, or
 * the starter's text): the way to keep a backup before editing one. The
 * copy opens, but doesn't become the active template.
 */
function TemplateFiles(props: {
  active: string | null;
  /** The templates in the journal, to copy from. */
  templates: string[];
  disabled: boolean;
  onEdit: (name: string) => void;
}) {
  const startFrom = (from: string | null) => ({ name: from ? `${from}-copy` : "", from: from ?? "" });
  /** The new template's name and what it copies (`""`: the starter); `null` while that form is closed. */
  const [form, setForm] = useState<{ name: string; from: string } | null>(null);
  const [error, setError] = useState<string | null>(null);
  // The same small button as every other action in settings (2026-11-21: these three were a size larger).
  const button = `${rowAction} text-xs`;
  useUnsaved(!!form?.name.trim());

  async function create() {
    if (!form) return;
    const name = form.name.trim();
    try {
      await api.createTemplate(name, form.from || null);
      props.onEdit(name);
    } catch (e) {
      setError(isApiError(e) ? e.message : String(e));
    }
  }

  async function openFolder() {
    try {
      await api.openTemplatesFolder();
    } catch (e) {
      setError(isApiError(e) ? e.message : String(e));
    }
  }

  return (
    <>
      <div className="mt-3 flex flex-wrap gap-2">
        <button className={button} disabled={props.disabled || !props.active} onClick={() => props.active && props.onEdit(props.active)}>
          {t("Edit template")}
        </button>
        <button className={button} disabled={props.disabled} onClick={() => (setForm(startFrom(props.active)), setError(null))}>
          {t("New template…")}
        </button>
        <button className={button} disabled={props.disabled} onClick={() => void openFolder()}>
          {t("Open templates folder")}
        </button>
      </div>
      {form && (
        <form
          className="mt-3 flex flex-col gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            void create();
          }}
        >
          <label className="flex items-center gap-3">
            <span className="w-16 text-muted">{t("Copy of")}</span>
            <select
              className="min-w-0 flex-1 rounded border border-line bg-bg px-2 py-1"
              value={form.from}
              onChange={(e) => (setForm(startFrom(e.target.value || null)), setError(null))}
            >
              {props.templates.map((name) => (
                <option key={name} value={name}>
                  {name}
                </option>
              ))}
              <option value="">{t("the starter template")}</option>
            </select>
          </label>
          <label className="flex items-center gap-3">
            <span className="w-16 text-muted">{t("Name")}</span>
            <input
              autoFocus
              className="min-w-0 flex-1 rounded border border-line bg-bg px-2 py-1"
              placeholder="weekend"
              value={form.name}
              onChange={(e) => (setForm({ ...form, name: e.target.value }), setError(null))}
              onKeyDown={(e) => {
                // Esc closes this form, not the whole panel (App.tsx skips
                // a key marked handled).
                if (e.key === "Escape") {
                  e.preventDefault();
                  setForm(null);
                }
              }}
            />
          </label>
          <div className="flex items-center gap-2">
            <span className="flex-1 text-xs text-muted">{t("Lowercase letters, digits and hyphens. The copy opens for editing.")}</span>
            <button type="submit" className={button} disabled={!form.name.trim()}>
              {t("Create")}
            </button>
            <button type="button" className={button} onClick={() => setForm(null)}>
              {t("Cancel")}
            </button>
          </div>
        </form>
      )}
      {error && <p className="mt-1.5 text-xs text-danger">{error}</p>}
    </>
  );
}

/**
 * Renaming the journal (its name is shared by every device): a field with
 * Save and Cancel, opened from Rename… at the Journal heading's end, so a
 * key pressed in passing never renames it (the developer, 2026-11-20).
 * Enter saves, Esc cancels.
 */
export function RenameField({ name, onName, onClose }: { name: string; onName: (name: string) => void; onClose: () => void }) {
  const [draft, setDraft] = useState(name);
  useUnsaved(draft.trim() !== name);
  const changed = draft.trim() !== "" && draft.trim() !== name;

  return (
    <form
      className="mb-2 flex items-center gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        if (changed) onName(draft.trim());
        onClose();
      }}
    >
      <input
        autoFocus
        aria-label={t("The journal's name")}
        className="min-w-0 flex-1 rounded border border-line bg-bg px-2 py-1"
        maxLength={60}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={(e) => {
          // Esc closes this field, not the whole panel (App.tsx skips a key marked handled).
          if (e.key === "Escape") {
            e.preventDefault();
            onClose();
          }
        }}
      />
      <button type="submit" className={buttonClass} disabled={!changed}>
        {t("Save")}
      </button>
      <button type="button" className="text-xs text-muted hover:text-fg" onClick={onClose}>
        {t("Cancel")}
      </button>
    </form>
  );
}

/** "New journal": one named here, on this device only until it is connected (decision 5). */
function NewJournal({ onSwitchJournal, onCancel }: { onSwitchJournal: Props["onSwitchJournal"]; onCancel: () => void }) {
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function make() {
    setBusy(true);
    setError(null);
    try {
      const folder = await api.createJournal(name);
      onSwitchJournal(() => api.openKnownJournal(folder));
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  }

  useUnsaved(name.trim() !== "");
  const named = name.trim() !== "" && !busy;
  return (
    <div className="mb-3 flex flex-col gap-2 rounded border border-line p-3">
      <div className="flex flex-wrap items-center gap-2">
        <input
          autoFocus
          className="min-w-0 flex-1 rounded border border-line bg-bg px-2 py-1 max-sm:basis-full"
          placeholder={t("The new journal's name")}
          maxLength={60}
          value={name}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && named) void make();
          }}
        />
        <button className={buttonClass} disabled={!named} onClick={() => void make()}>
          {t("Make")}
        </button>
        <button className="text-xs text-muted hover:text-fg" onClick={onCancel}>
          {t("Cancel")}
        </button>
      </div>
      <p className="text-xs text-muted">{t("On {here} only until you put it on a pod.", { here: isPhone ? t("this phone") : t("this computer") })}</p>
      {error && <p className="text-xs text-danger select-text">{error}</p>}
    </div>
  );
}

/**
 * This device's pod (pods-and-journals, PJ-8 and PJ-9), set up once: its
 * name in the section's heading, as the journal's is in its own; under it
 * the pod's journals, each ticked when this device keeps a copy, the open
 * one marked; then Manage pod, a fold for what is done a few times a year
 * (Add a device…, Switch pod…, the private pod's password), one of
 * them open at a time. With no pod yet, Connect to a pod… pairs with one
 * by its address and a code; a phone may scan a private pod's code instead.
 *
 * Switch pod…, and leaving the pod with none, untick every journal of
 * this one first, asked once: each folder goes once the pod has all of it,
 * and the local journals stay.
 */
/**
 * With the app closed, a timer of the system's wakes the private pod at its jobs' times (app-driven
 * jobs, WAKE-6): on by default, a quiet line to turn it off. Read and saved on its own, as App's
 * copy of the preferences doesn't use it.
 */
/**
 * How many days the day list shows before its "Earlier" row (7 to 365): a
 * number typed, saved when the box is left or Enter is pressed, so a number
 * half typed ("2" on the way to "21") saves nothing; one out of bounds goes
 * back to what it was.
 */
/**
 * Copy a report (beta-first-start.md, START-7): what helps find a problem,
 * put on the clipboard to send to whoever invited me. Made in Rust
 * (`report`), with nothing of the journal in it.
 */
export function CopyReport() {
  const [said, setSaid] = useState<string | null>(null);
  async function copy() {
    try {
      await navigator.clipboard.writeText(await api.report());
      setSaid(t("Copied: paste it in a message to the person who invited you."));
    } catch (e) {
      setSaid(t("Couldn't copy it: {why}", { why: errorText(e) }));
    }
  }
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex flex-wrap items-center gap-3">
        <button className={rowAction} onClick={() => void copy()}>
          {t("Copy a report")}
        </button>
        <span className="text-xs text-muted">{said ?? t("The app's version, this device, your pod's name and its sync. Nothing of your journal.")}</span>
      </div>
    </div>
  );
}

function DaysShown({ value, onChange }: { value: number; onChange: (n: number) => void }) {
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  const save = () => {
    const n = Number(text);
    if (Number.isInteger(n) && n >= 7 && n <= 365) {
      if (n !== value) onChange(n);
    } else setText(String(value));
  };
  return (
    <input
      type="number"
      min={7}
      max={365}
      title={t("7 to 365")}
      className="w-20 rounded border border-line bg-bg px-2 py-1 text-right tabular-nums"
      value={text}
      onChange={(e) => setText(e.target.value)}
      onBlur={save}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur();
      }}
    />
  );
}

/**
 * The city whose weather Today's icon shows (weather.tsx): typed, and looked
 * up when Enter is pressed or the field is left; it then reads as the weather
 * service names it. Emptied, there is no weather and the icon is the sun. A
 * name no city has stays in the field, with why under it.
 */
export function City({ value, onChange }: { value: string; onChange: (city: string) => Promise<void> }) {
  const [text, setText] = useState(value);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  useEffect(() => setText(value), [value]);
  const save = async () => {
    const city = text.trim();
    if (city === value || busy) return;
    setBusy(true);
    setProblem("");
    try {
      await onChange(city);
    } catch (e) {
      setProblem(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <span className="flex flex-col items-end gap-1">
      <input
        type="text"
        aria-label={t("City")}
        placeholder={t("None")}
        maxLength={80}
        autoCapitalize="words"
        autoCorrect="off"
        spellCheck={false}
        className="w-48 rounded border border-line bg-bg px-2 py-1"
        value={text}
        onChange={(e) => (setText(e.target.value), setProblem(""))}
        onBlur={() => void save()}
        onKeyDown={(e) => {
          if (e.key === "Enter") e.currentTarget.blur();
        }}
      />
      {problem && (
        <span role="alert" className="text-xs text-warning">
          {problem}
        </span>
      )}
    </span>
  );
}

export function DevicePodSection({
  device,
  open,
  onDevice,
  onSync,
  onJournalClosed,
  onOpen,
  putUp,
  invite = 0,
  show,
  one,
  onPage,
  onConnected,
  onOutcome,
}: {
  /** In settings, the part shown: the pod itself, or its journals (each a section of its own in the list). Both without it. */
  show?: "pod" | "journals" | "journal" | "none";
  /** With `journal` (a phone's page of one): its folder, for its Remove from this phone…. */
  one?: string;
  /** Shows a journal's own page (a phone). */
  onPage?: (path: string) => void;
  /** This device took a pod it can pick journals of: not one just made, whose password is to be saved first. */
  onConnected?: () => void;
  /** What leaving the pod came to; null as it is tried again. */
  onOutcome?: (outcome: Outcome | null) => void;
  device: DevicePod | null;
  /** The open journal's folder. */
  open: string;
  /** The open journal when it is on this device only: its name, and putting it on the pod. */
  putUp?: PutUp;
  /** Counted up from outside to open Join with an invitation… (the Journal menu's line). */
  invite?: number;
  onDevice: (device: DevicePod | null) => void;
  onSync: Props["onSync"];
  onJournalClosed: () => void;
  /** Opens a journal of the pod's that is here, by its folder. */
  onOpen: (path: string) => void;
}) {
  /** Add a device…: the pod's code for another device, shown. */
  const [adding, setAdding] = useState(false);
  /** Connect to a pod…, or Switch pod…: the form for its address and a code. */
  const [pairing, setPairing] = useState(false);
  /** Join with an invitation…: its form open, then what it made (shown until settings closes). */
  const [inviting, setInviting] = useState(false);
  const [joined, setJoined] = useState<Joined | null>(null);
  /** I have a pod…: its name and password, typed. */
  const [entering, setEntering] = useState(false);
  useEffect(() => {
    if (invite > 0 && !device) {
      setPairing(false);
      setJoined(null);
      setInviting(true);
    }
  }, [invite]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** The pod's journals as last listed; `null` while asking or when the pod can't be reached. */
  const [journals, setJournals] = useState<PodJournal[] | null>(null);
  const [unreached, setUnreached] = useState<string | null>(null);
  // Asked when the section shows, of the pod this device has.
  const room = usePodRoom(!!device);
  /** What this device is doing with each journal, by id (Rust's `pod-work`). */
  const [work, setWork] = useState<Record<string, string>>({});
  /** A journal's last failure, by id, in red on its row. */
  const [failed, setFailed] = useState<Record<string, string>>({});
  /** An untick refused for files the pod hasn't got, by id: what it said, with the ways out under it. */
  const [leftover, setLeftover] = useState<Record<string, string>>({});
  /** Where an untick moved the files the pod hadn't got. */
  const [movedTo, setMovedTo] = useState<string | null>(null);
  /** Counted up to shut the password's form (it is made anew) when a code or the pod's form opens beside it. */
  const [passwordShut, setPasswordShut] = useState(0);
  /**
   * A private pod this device has taken (a file loaded, a code scanned) and not joined yet, by its name: its
   * password is the rest of joining it, so the section is about that pod until it is made or entered, or given up.
   */
  const [waiting, setWaiting] = useState<string | null>(null);
  /** Manage pod, open: by a press, or by itself when the password asks for something. */
  const [managing, setManaging] = useState(false);
  /** The journals to untick once a scanned code is taken, as answered before the camera opened; null: declined. */
  const leaving = useRef<PodJournal[] | null>(null);
  /** This device's journals, for a ticked one's trouble with its sync (offline, couldn't sync). */
  const [known, setKnown] = useState<KnownJournal[]>([]);
  const here = isPhone ? t("this phone") : t("this computer");

  const list = () => {
    void api.knownJournals().then(setKnown, () => {});
    return device
      ? api.podJournals().then(
          (all) => {
            setJournals(all);
            setUnreached(null);
            return all;
          },
          (e) => {
            setUnreached(errorText(e));
            return null;
          },
        )
      : Promise.resolve(null);
  };
  useEffect(() => {
    void list();
    api.podWork().then(setWork, () => {});
    const stop = onPodWork(setWork);
    // A journal's name is in its settings file: once a sync has carried that file either way, the pod's
    // list is asked again, so a rename shows here too (2026-11-25: the list kept the old name).
    const settingsFile = (paths?: string[]) => paths?.includes(".todayd.json") ?? false;
    const synced = onPodSynced((status) => {
      if (settingsFile(status.last?.sent) || settingsFile(status.last?.received)) void list();
    });
    return () => {
      void stop.then((unlisten) => unlisten());
      void synced.then((unlisten) => unlisten());
    };
  }, [device?.address]);

  const fail = (id: string, why: string | null) => {
    setFailed((f) => ({ ...Object.fromEntries(Object.entries(f).filter(([k]) => k !== id)), ...(why ? { [id]: why } : {}) }));
  };
  /** Why the last untick was refused, by the journal's name: said where the pod is left, away from its row. */
  const refusal = useRef<string | null>(null);
  /**
   * While the pod is being left: the app hears that its open journal is gone only at the end (`release`). It
   * opens another then, and settings start afresh: told at once, they showed the pod still there (2026-12-25).
   */
  const holding = useRef<{ closed: boolean } | null>(null);
  const release = () => {
    const held = holding.current;
    holding.current = null;
    if (held?.closed) onJournalClosed();
  };
  const forgetLeftover = (id: string) => setLeftover((l) => Object.fromEntries(Object.entries(l).filter(([k]) => k !== id)));
  const refreshDevice = () => void api.podDevice().then(onDevice, () => {});
  const had = useRef(device);
  useEffect(() => {
    if (!had.current && device && !joined) onConnected?.();
    had.current = device;
  }, [device]);
  // Whether its journals are still looked at, once one has come: settings may be closed, or on another page.
  const looking = useRef(false);
  /** How many journals are being brought here. */
  const coming = useRef(0);
  useEffect(() => {
    looking.current = show === "journals";
    return () => void (looking.current = false);
  }, [show]);

  async function tick(journal: PodJournal) {
    fail(journal.id, null);
    let came = true;
    coming.current += 1;
    try {
      await api.podTick(journal.id, journal.name);
    } catch (e) {
      came = false;
      fail(journal.id, errorText(e));
    }
    coming.current -= 1;
    const path = (await list())?.find((j) => j.id === journal.id)?.path;
    // On a phone it opens at once while its line is looked at, the last of several; else the page says it is
    // ready (Arrived.tsx), as I may be writing in another by then.
    if (isPhone && came && path && looking.current && coming.current === 0) return onOpen(path);
    refreshDevice();
  }

  /**
   * Unticks one journal; whether it went. The open one is saved first, and
   * the app leaves it once it has gone. Files the pod hasn't got stop it,
   * with the ways out on its row (`leftovers` is the one picked).
   */
  async function untick(journal: PodJournal, leftovers?: "move" | "delete"): Promise<boolean> {
    if (!journal.path) return true;
    fail(journal.id, null);
    forgetLeftover(journal.id);
    try {
      const done = await onSync(() => api.podUntick(journal.path!, leftovers));
      if (done.moved_to) setMovedTo(done.moved_to);
      if (done.open && holding.current) holding.current.closed = true;
      else if (done.open) onJournalClosed();
      return true;
    } catch (e) {
      refusal.current = t("{name} is still on {here}: {why}.", { name: journal.name, here, why: errorText(e) }) + (isApiError(e) && e.kind === "not_on_pod" && isPhone ? " " + t("Remove it from its page in Journals first.") : "");
      if (isApiError(e) && e.kind === "not_on_pod" && !leftovers) {
        setLeftover((l) => ({ ...l, [journal.id]: e.message }));
      } else fail(journal.id, errorText(e));
      return false;
    } finally {
      await list();
      refreshDevice();
    }
  }

  /** A tick asks first: it brings the whole journal here, with how much that is when the pod says. */
  async function askTick(journal: PodJournal) {
    const size = await api.podJournalSize(journal.id).catch(() => null);
    const much = size ? `${size.files === 1 ? t("1 file") : t("{n} files", { n: size.files.toLocaleString(locale()) })}, ${sizeText(size.bytes)}. ` : "";
    const yes = await ask({
      title: t("Bring {name} to {here}?", { name: journal.name, here }),
      message: `${much}${t("Its text comes first, and it is ready then; its photos follow while you use it. It keeps syncing after.")}`,
      ok: t("Bring it here"),
      cancel: t("Cancel"),
    });
    if (yes) await tick(journal);
  }

  /** An untick asks first: the folder here is deleted. */
  async function askUntick(journal: PodJournal) {
    const yes = await ask({
      title: t("Remove {name} from {here}?", { name: journal.name, here }),
      message: isPhone
        ? t("Its folder here is deleted once the pod has all of it. The pod keeps it, and adding it again brings it back.")
        : t("Its folder here is deleted once the pod has all of it. The pod keeps it, and ticking it again brings it back."),
      ok: t("Remove"),
      cancel: t("Cancel"),
    });
    if (yes) await untick(journal);
  }

  /**
   * The question before this pod's journals leave (Switch pod…, leaving the pod): the ticked ones if I said
   * to go on, or there are none; null if I cancelled.
   */
  async function askUntickAll(why: string): Promise<PodJournal[] | null> {
    const all = await list();
    // Unreached, its journals here aren't known, nor whether the pod has all of them.
    if (!all && device && device.journals > 0) {
      setError(t("The pod can't be reached just now, and its journals can leave {here} only once it has all of them. Try again when it can.", { here }));
      return null;
    }
    const ticked = (all ?? []).filter((j) => j.ticked);
    if (ticked.length > 0) {
      const names = ticked.map((j) => j.name);
      const one = names.length === 1;
      const yes = await ask({
        title: why,
        // What happens, that nothing is lost, and the way to keep a journal here or take it along (the
        // developer, 2026-11-25: "Your local copies stay" said nothing to someone with no copy yet).
        message: one
          ? t("{names} leaves {here} and stays on the pod. To keep it here or move it to another pod, cancel and use Journal → Make a local copy… first.", { names: names[0], here })
          : t("{names} leave {here} and stay on the pod. To keep them here or move them to another pod, cancel and use Journal → Make a local copy… first.", { names: t("{first} and {last}", { first: names.slice(0, -1).join(", "), last: names.at(-1)! }), here }),
        ok: t("Go on"),
        cancel: t("Cancel"),
      });
      if (!yes) return null;
    }
    return ticked;
  }

  /** `ticked` unticked in turn, with no question; whether all went. */
  async function untickThese(ticked: PodJournal[]): Promise<boolean> {
    // The open one last: the app leaves it.
    const order = [...ticked].sort((a, b) => Number(a.path === open) - Number(b.path === open));
    for (const journal of order) if (!(await untick(journal))) return false;
    return true;
  }

  /** Every journal ticked here, unticked in turn after one question; whether all went. */
  async function untickAll(why: string): Promise<boolean> {
    const ticked = await askUntickAll(why);
    return ticked !== null && (await untickThese(ticked));
  }

  /** Load from a file…: the pod a JSON file defines, picked, paired, then shown as this computer's pod. */
  async function loadFile() {
    setError(null);
    setLoading(true);
    try {
      if (await api.podLoadFile()) {
        setPairing(false);
        refreshDevice();
        // A private pod's file with no password for it here yet is taken too (a new pod, a new computer): the
        // password's row is asked again, and the section goes on to it.
        setPasswordShut((n) => n + 1);
      }
    } catch (e) {
      setError(errorText(e));
    } finally {
      setLoading(false);
    }
  }

  function addDevice() {
    setError(null);
    setPairing(false);
    setPasswordShut((n) => n + 1);
    setAdding(true);
  }

  /** Disconnect…: every journal of this pod unticked, asked once, then none; `thenFile`: the pod a file defines after. */
  async function leave(thenFile = false) {
    setError(null);
    refusal.current = null;
    onOutcome?.(null);
    const name = device?.name;
    holding.current = { closed: false };
    try {
      if (!(await untickAll(thenFile ? t("Switch pod?") : t("Disconnect from this pod?")))) {
        if (refusal.current) onOutcome?.({ text: `${t("Not disconnected.")} ${refusal.current}`, bad: true });
        return;
      }
      await api.podLeave();
      setPairing(false);
      onDevice(null);
      if (thenFile) await loadFile();
      else onOutcome?.({ text: t("Disconnected from {name}. Its journals are still on the pod.", { name: String(name) }), bad: false });
    } catch (e) {
      onOutcome?.({ text: `${t("Not disconnected.")} ${errorText(e)}`, bad: true });
    } finally {
      release();
    }
  }

  /** A phone's camera on a pod's code: this pod's own again (a new image to trust), or another's to switch to. */
  const scan = (another: boolean) => (
    <ScanButton
      label={t("Scan a code")}
      className={`${rowAction} text-xs`}
      first={async () => {
        leaving.current = another ? await askUntickAll(t("Switch pod?")) : [];
        return leaving.current !== null;
      }}
      before={async (code) => {
        if (!another || code.same) return true;
        holding.current = { closed: false };
        if (!(await untickThese(leaving.current ?? []))) {
          release();
          return false;
        }
        await api.podLeave();
        return true;
      }}
      onDone={() => {
        release();
        setPairing(false);
        refreshDevice();
      }}
      onError={(why) => {
        setError(why);
        if (why) release();
        // The old pod may be left by now: shown as it is.
        if (why) refreshDevice();
      }}
    />
  );

  const pairForm = (action: string, hint: ReactNode, another: boolean) => (
    <div className="mt-2 flex flex-col gap-2 rounded border border-line p-3 in-data-connect:mt-0 in-data-connect:border-0 in-data-connect:p-0">
      <PairForm
        action={action}
        hint={hint}
        run={async (form) => {
          holding.current = { closed: false };
          try {
            if (another && !(await untickAll(t("Switch pod?")))) return;
            onDevice(await api.podPair(form.address, form.code, form.device));
            setPairing(false);
          } finally {
            release();
          }
        }}
      >
        {/* On a phone the camera is the short way. With a pod here already, the question about its journals
            leaving comes first, before the camera (the developer, 2026-11-25: it came after the scan); then the
            code is scanned and checked, then the journals leave (not for this pod's own code again, which
            changes nothing), then it is taken. Why not is said under the form's buttons. */}
        {isPhone && scan(another)}
        <button type="button" className="text-xs text-muted hover:text-fg in-data-connect:hidden" onClick={() => setPairing(false)}>
          {t("Cancel")}
        </button>
        {/* The form's rarer ways out, quiet at the line's end. */}
        <span className="ml-auto flex gap-3 text-xs text-muted">
          {!isPhone && (
            // A pod defined by a JSON file, ordinary or private (the developer, 2026-11-20): a quick way in.
            <button type="button" className="hover:text-fg" disabled={loading} onClick={() => void (another ? leave(true) : loadFile())}>
              {loading ? t("Reaching the pod…") : t("Load from a file…")}
            </button>
          )}
          {another && (
            <button type="button" className="hover:text-fg" onClick={() => void leave()}>
              {t("Disconnect…")}
            </button>
          )}
        </span>
      </PairForm>
    </div>
  );
  // The private pod's password, or a way to one (a phone's scan): set up
  // here only while no journal is on another pod. One of its forms opening
  // closes the fold's other panels; asking for something opens the fold.
  const password = (compact: boolean) => (
    <PrivatePassword
      key={passwordShut}
      compact={compact}
      needed={!device?.private}
      onChanged={() => void api.podDevice().then((d) => d && onDevice(d), () => {})}
      onNeeds={(pod) => {
        if (pod) setManaging(true);
        setWaiting(pod);
      }}
      onForm={() => {
        setAdding(false);
        setPairing(false);
      }}
    />
  );

  /** The heading's words after "POD": the pod's name (or "none") and its actions at the end. */
  const heading = (name: ReactNode, actions?: ReactNode) => (
    <span className="flex min-w-0 flex-1 items-baseline gap-3 font-normal tracking-normal normal-case">
      {name}
      {actions && <span className="ml-auto flex shrink-0 gap-3 text-xs">{actions}</span>}
    </span>
  );

  if (!device) {
    // Joining a private pod ends with its password (the developer, 2026-11-20: the file was taken in one form
    // and the password asked for in a row under "POD none", with nothing between them but an error).
    const joining = waiting !== null && !pairing;
    // On a phone a page of its own (`data-connect` sizes its fields and buttons for a finger): one way in at a
    // time, the invitation first, the other a line under it (the developer, 2026-12-25).
    if (isPhone && !joining) {
      const way = pairing ? "address" : entering ? "pod" : "code";
      const other = (label: string, to: "code" | "pod" | "address") => (
        <button
          type="button"
          className="block w-full py-3 text-left text-accent"
          onClick={() => {
            setError(null);
            setJoined(null);
            setInviting(to === "code");
            setEntering(to === "pod");
            setPairing(to === "address");
          }}
        >
          {label}
        </button>
      );
      return (
        <div data-pane="pod" data-connect className={`pt-5 ${show && show !== "pod" ? "hidden" : ""}`}>
          {error && <p className="mb-3 text-sm text-danger select-text">{error}</p>}
          {/* The code's scan. Always in the page: it is what knows of a pod taken and not joined yet. */}
          <div className={way === "pod" ? "mb-6" : "hidden"}>{password(false)}</div>
          {way === "code" && (
            <JoinForm
              onCancel={() => setInviting(false)}
              onJoined={(made) => {
                setInviting(false);
                setJoined(made);
                refreshDevice();
                setPasswordShut((n) => n + 1);
              }}
            />
          )}
          {way === "pod" && (
            <EnterForm
              still
              heading={t("Or its name and password:")}
              onEntered={() => {
                setEntering(false);
                refreshDevice();
              }}
            />
          )}
          {way === "address" && pairForm(t("Connect"), <>{codeHint} {t("Then pick the pod's journals you want here, or put one of yours on it.")}</>, false)}
          <div className="mt-4">
            {way !== "pod" && other(t("I already have a pod"), "pod")}
            {way === "pod" && other(t("A pod at its own address"), "address")}
            {way !== "code" && other(t("Join with an invitation"), "code")}
          </div>
        </div>
      );
    }
    return (
      <div data-pane="pod" className={show && show !== "pod" ? "hidden" : ""}>
      <Section
        title="Pod"
        heading={heading(
          joining ? (
            <>
              <span className="truncate text-sm font-semibold text-fg">{waiting}</span>
              <span className="text-xs text-muted">{t("not joined yet")}</span>
            </>
          ) : (
            <span className="text-sm text-muted">{t("none")}</span>
          ),
          joining ? (
            // Gives the pod up: its description goes, and the section is "none" again.
            <button
              className={rowAction}
              onClick={() => {
                setError(null);
                void api.podLeave().then(
                  () => {
                    setWaiting(null);
                    setPasswordShut((n) => n + 1);
                  },
                  (e) => setError(errorText(e)),
                );
              }}
            >
              {t("Cancel")}
            </button>
          ) : (
            !pairing &&
            !inviting &&
            !entering && (
              // An invitee's way in first: a code from me makes the account and its pod (beta-accounts.md, ACCT-2).
              <>
                <button
                  className={rowAction}
                  onClick={() => {
                    setError(null);
                    setJoined(null);
                    setPasswordShut((n) => n + 1);
                    setInviting(true);
                  }}
                >
                  {t("Join with an invitation…")}
                </button>
                {/* A pod in use on another device: its name and password, typed (beta-first-start.md, START-3). */}
                <button
                  className={rowAction}
                  onClick={() => {
                    setError(null);
                    setPasswordShut((n) => n + 1);
                    setEntering(true);
                  }}
                >
                  {t("I have a pod…")}
                </button>
                {/* A pod I run myself: rare, so quiet, in the welcome screen's words (START-5). */}
                <button className="text-xs text-muted hover:text-fg" onClick={() => setPairing(true)}>
                  {t("A pod at its own address…")}
                </button>
              </>
            )
          ),
        )}
      >
        {error && <p className="mt-1.5 text-xs text-danger select-text">{error}</p>}
        {joined && <JoinedNote joined={joined} putUp={putUp} />}
        {inviting && (
          <div className="mt-2">
            <JoinForm
              onCancel={() => setInviting(false)}
              onJoined={(made) => {
                setInviting(false);
                setJoined(made);
                refreshDevice();
                setPasswordShut((n) => n + 1);
              }}
            />
          </div>
        )}
        {entering && (
          <div className="mt-2 flex flex-col gap-2 rounded border border-line p-3">
            <EnterForm
              onEntered={() => {
                setEntering(false);
                refreshDevice();
              }}
            />
            <button className="self-end text-xs text-muted hover:text-fg" onClick={() => setEntering(false)}>
              {t("Cancel")}
            </button>
          </div>
        )}
        {pairing && pairForm(t("Connect"), <>{codeHint} {t("Then pick the pod's journals you want here, or put one of yours on it.")}</>, false)}
        {/* Not beside the form's own Scan a code. */}
        {!pairing && !inviting && !entering && password(false)}
      </Section>
      </div>
    );
  }

  /** The ways out of an untick refused for files the pod hasn't got. */
  const leftoversOf = (journal: PodJournal) =>
    leftover[journal.id] && !work[journal.id] && (
      <Leftovers
        said={leftover[journal.id]}
        onMove={() => void untick(journal, "move")}
        onDelete={async () => {
          const yes = await ask({
            title: t("Delete them with {name}?", { name: journal.name }),
            message: `${leftover[journal.id]}. ${t("Those files are on {here} only: they are deleted with the folder, for good.", { here })}`,
            ok: t("Delete"),
            cancel: t("Cancel"),
          });
          if (yes) await untick(journal, "delete");
        }}
        onShow={() => void api.podShowFolder(journal.path!).catch((e) => fail(journal.id, errorText(e)))}
        onCancel={() => forgetLeftover(journal.id)}
      />
    );
  const paged = one ? journals?.find((j) => j.ticked && j.path === one) : undefined;

  // The pod's journals, in view: a tick keeps one here (2026-11-20, late: a count with Choose… and Done hid them).
  const ticks = (
    <>
      {unreached && <p className="mb-1 text-xs text-muted select-text">{t("The pod can't be reached: {why}", { why: unreached })}</p>}
      {journals?.length === 0 && <p className="text-muted">{t("No journals on the pod yet.")}</p>}
      <div data-pod-journals>
        {journals?.map((journal) => {
          const doing = work[journal.id];
          // Said only when something is wrong: in step is the tick alone.
          const mine = known.find((k) => k.path === journal.path);
          const trouble = mine?.pod && mine.sync && mine.sync !== "in_step" ? journalWhere(mine).replace(/^[^·]* · /, "") : null;
          // Its text is here: it can be opened while its photos follow.
          const photos = doing?.startsWith("photos");
          const coming = doing?.startsWith("bringing");
          if (isPhone)
            return (
              <div key={journal.id} data-journal-id={journal.id}>
                <JournalLine
                  name={journal.name}
                  open={journal.path === open}
                  doing={photos ? undefined : coming ? t("adding…") : doing}
                  trouble={doing ? null : trouble}
                  onPage={journal.ticked && journal.path ? () => onPage?.(journal.path!) : undefined}
                  onOpen={journal.ticked && journal.path ? () => onOpen(journal.path!) : undefined}
                  onAdd={journal.ticked ? undefined : () => void askTick(journal)}
                />
                {photos && <p className="py-1.5 text-xs text-muted">{t("{doing}, coming while you use it", { doing: doing ?? "" })}</p>}
                {coming && <Coming words={doing!} />}
                {failed[journal.id] && <p className="text-xs text-danger select-text">{failed[journal.id]}</p>}
              </div>
            );
          return (
            <div key={journal.id} className="mt-1 first:mt-0" data-journal-id={journal.id}>
              <div className="flex items-center gap-3">
                <div className="flex min-w-0 flex-1 items-center gap-2 max-sm:py-1">
                  {doing ? (
                    <LoaderCircle size={14} className="shrink-0 animate-spin text-muted" aria-label={doing} />
                  ) : (
                    <label className="-m-2 flex shrink-0 p-2" data-box><input
                      type="checkbox"
                      className="shrink-0"
                      aria-label={journal.name}
                      checked={!!journal.ticked}
                      onChange={() => void (journal.ticked ? askUntick(journal) : askTick(journal))}
                    /></label>
                  )}
                  <span className="truncate">{journal.name}</span>
                  {doing && <span className="shrink-0 text-xs text-muted">{doing}</span>}
                  {!doing && trouble && <span className="shrink-0 text-xs text-danger">{trouble}</span>}
                  {!doing && journal.path === open && <span className="shrink-0 text-xs text-muted">{t("in use")}</span>}
                </div>
                {/* The way to it from here too, as a local journal's row has. */}
                {!doing && journal.ticked && journal.path && journal.path !== open && (
                  <button className={`${rowAction} shrink-0 text-xs`} onClick={() => onOpen(journal.path!)}>
                    {t("Open")}
                  </button>
                )}
              </div>
              {failed[journal.id] && <p className="ml-6 text-xs text-danger select-text">{failed[journal.id]}</p>}
              {leftoversOf(journal)}
            </div>
          );
        })}
      </div>
      {movedTo && (
        <p className="mt-1 text-xs text-muted select-text">
          {t("The files the pod hadn't got are in {where}.", { where: movedTo })}{" "}
          {!isPhone && (
            <button className="underline hover:text-fg" onClick={() => void api.podShowFolder(movedTo)}>
              {t("Show them")}
            </button>
          )}
        </p>
      )}
    </>
  );

  return (
    <>
    <div data-pane="pod" className={show && show !== "pod" ? "hidden" : ""}>
    <Section
      title="Pod"
      heading={heading(
        <span className="truncate text-sm font-semibold text-fg select-text" title={device.private ? t("{address}, a private pod, where {here} is {device}", { address: device.address, here, device: device.device }) : t("{address}, where {here} is {device}", { address: device.address, here, device: device.device })}>
          {device.name}
        </span>,
      )}
    >
      {isPhone && <p className="mb-3 text-sm text-muted">{t("Keeps your journals the same on all your devices, and runs the agent.")}</p>}
      {device.insecure && (
        <p className="mb-2 text-xs text-danger">
          {t("This address is plain HTTP on a private network: safe inside Tailscale or WireGuard; on a shared Wi-Fi others could read the token. An https:// address avoids it.")}
        </p>
      )}
      {joined && <JoinedNote joined={joined} putUp={putUp} />}
      {/* What is done a few times a year. On a phone folded away (2026-11-20, late: Add a device… and Switch pod…
          were the first things on the page, and their panels stacked over the open list), the folded row's words
          kept to what fits its width and gone while it is open. On a computer the pod has a section to itself,
          so its two or three buttons stand in it as they are (the developer, 2027-01-01: the fold opened to two
          buttons on an empty page). One panel at a time: a code or the pod's form shuts the password's form,
          and its forms shut them. */}
      <ManagePod summary={managing ? "" : device.hosted ? t("Add a device") : device.private ? t("Add a device · Password") : t("Add a device · Switch pod")} open={managing} onToggle={() => setManaging(!managing)}>
        {/* One line of buttons, the password's among them, and under it the one thing open (the developer's
            screenshot, 2026-11-20 22:12, "needs ui clean up": the folded row's words repeated the buttons under
            it, and the password had a row of its own, its name wrapped onto a second line). */}
        <div className="mt-1 flex flex-wrap items-start gap-2">
          <button className={`${rowAction} text-xs`} onClick={addDevice}>
            {t("Add a device…")}
          </button>
          {/* A hosted pod has no Switch pod… form, where a phone's camera was: its code is scanned again from here
              when the pod has a new image (the developer, 2026-12-01: the button was gone from the phone). */}
          {device.hosted && isPhone && scan(true)}
          {device.hosted ? (
            // A hosted pod isn't switched for one at an address and a code (beta-first-start.md, START-5): only left.
            <button className={`${rowAction} text-xs`} onClick={() => void leave()}>
              {t("Disconnect…")}
            </button>
          ) : (
            <button
              className={`${rowAction} text-xs`}
              onClick={() => {
                setAdding(false);
                setPasswordShut((n) => n + 1);
                setPairing(true);
              }}
            >
              {t("Switch pod…")}
            </button>
          )}
          {device.private ? password(true) : device.journals === 0 && password(true)}
        </div>
        {/* No switch for a private pod's jobs running with the app closed (the developer, 2026-11-30: why would anyone
            turn it off?): always on; `wake_closed` in the app's state file still turns it off by hand. */}
        {error && <p className="mt-1.5 text-xs text-danger select-text">{error}</p>}
        {adding && (
          <div className="mt-2">
            <DeviceCode onClose={() => setAdding(false)} hosted={device.hosted ? device.name : undefined} />
          </div>
        )}
        {pairing &&
          pairForm(
            t("Switch"),
            isPhone
              ? t("Scan the new pod's code on a device that has it, or get a code there to enter (settings, Pod, Add a device…). The journals of {name} leave {here} first: make a local copy of any to take along.", { name: device.name, here })
              : t("Get a code on a device that has the new pod (settings, Pod, Add a device…). The journals of {name} leave {here} first: make a local copy of any to take along.", { name: device.name, here }),
            true,
          )}
      </ManagePod>
      {/* How full the pod is, where it has a limit (a hosted pod): one quiet line, shaped as Manage pod's row, until it is
          nearly full (the developer, 2026-12-21: its bar and percent at 9% made the page heavier than they were worth). */}
      <StorageRow room={room} />
    </Section>
    </div>
    <div data-pane="pod-journals" className={!show ? "mt-6" : show === "journals" ? "" : "hidden"}>
      <Section title={t("Journals")} heading={isPhone && t("On your pod")}>
        {ticks}
      </Section>
    </div>
    {/* On a phone's page of one of them, its way off this phone. */}
    {paged && show === "journal" && (
      <div className="text-xs" data-pod-journal-remove>
        <button className={`${rowAction} mt-2`} disabled={!!work[paged.id]} onClick={() => void askUntick(paged)}>
          {work[paged.id] ?? t("Remove from {here}…", { here })}
        </button>
        {failed[paged.id] && <p className="mt-1 text-danger select-text">{failed[paged.id]}</p>}
        {leftoversOf(paged)}
      </div>
    )}
    </>
  );
}

/**
 * On a phone, the folders no journal uses (a removed local journal's, the
 * files an untick moved out): one quiet line, only when there are some, and
 * Delete… asked again (the developer, 2026-11-20). The app's storage is
 * closed to every file manager, so this is the only way they go.
 */
export function LeftoverFolders() {
  const [found, setFound] = useState<{ folders: string[]; bytes: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const load = () => void api.leftoverFolders().then(setFound, () => setFound(null));
  useEffect(load, []);

  async function remove() {
    if (!found) return;
    const n = found.folders.length;
    const yes = await ask({
      title: n === 1 ? t("Delete 1 folder no journal uses?") : t("Delete {n} folders no journal uses?", { n }),
      message:
        n === 1
          ? t("{folders}. It is on this phone only, where nothing else can reach it: {size}, deleted for good.", { folders: found.folders.join(", "), size: sizeText(found.bytes) })
          : t("{folders}. They are on this phone only, where nothing else can reach them: {size}, deleted for good.", { folders: found.folders.join(", "), size: sizeText(found.bytes) }),
      ok: t("Delete"),
      cancel: t("Cancel"),
    });
    if (!yes) return;
    setError(null);
    try {
      await api.deleteLeftoverFolders();
    } catch (e) {
      setError(errorText(e));
    }
    load();
  }

  if (!found || found.folders.length === 0) return error && <p className="mt-2 text-xs text-danger select-text">{error}</p>;
  const n = found.folders.length;
  return (
    <p className="mt-2 text-xs text-muted" data-leftover-folders>
      {n === 1 ? t("1 folder no journal uses, {size}", { size: sizeText(found.bytes) }) : t("{n} folders no journal uses, {size}", { n, size: sizeText(found.bytes) })} ·{" "}
      <button className="hover:text-fg" onClick={() => void remove()}>
        {t("Delete…")}
      </button>
      {error && <span className="block text-danger select-text">{error}</span>}
    </p>
  );
}

/** A size in bytes in few words: 69 MB, 2.4 GB. */
function sizeText(bytes: number): string {
  const units = ["bytes", "KB", "MB", "GB", "TB"];
  let n = bytes;
  let unit = 0;
  while (n >= 1000 && unit < units.length - 1) {
    n /= 1000;
    unit++;
  }
  return `${unit === 0 ? n : n < 10 ? n.toFixed(1) : Math.round(n)} ${units[unit]}`;
}

/**
 * An untick stopped by files the pod hasn't got: what it said, and the
 * ways out as buttons (the developer, 2026-11-20: "there is no actionable
 * message"). Moving them out first is the safe one, so it comes first;
 * Cancel leaves the journal ticked.
 */
function Leftovers({ said, onMove, onDelete, onShow, onCancel }: { said: string; onMove: () => void; onDelete: () => void; onShow: () => void; onCancel: () => void }) {
  return (
    <div className="ml-6 text-xs" data-leftovers>
      <p className="text-fg select-text">{said}.</p>
      <div className="mt-1 flex flex-wrap gap-3 text-muted">
        <button className="hover:text-fg" onClick={onMove}>
          {t("Move them out and remove")}
        </button>
        <button className="hover:text-fg" onClick={onDelete}>
          {t("Delete them too")}
        </button>
        {!isPhone && (
          <button className="hover:text-fg" onClick={onShow}>
            {t("Show them…")}
          </button>
        )}
        {/* Keeps the journal here as it is. */}
        <button className="hover:text-fg" onClick={onCancel}>
          {t("Cancel")}
        </button>
      </div>
    </div>
  );
}

/**
 * The open journal's sync and its actions (pods-and-journals, PJ-1, PJ-8
 * and PJ-9). Where it is kept is said at the Journal heading's end, "on
 * the pod" or "this computer only" (Settings); a Sync row shows only when something is
 * wrong (the pod can't be reached, this device's access was removed), and
 * a press on it syncs now. Under it, only when they apply: what went wrong
 * with the sync, a code to pair again when the pod removed this device,
 * and the export to GitHub. Then the journal's buttons: Rename…, and Put
 * on the pod (a local journal, while the device has a pod) or Make a local
 * copy… (a new journal, new id: a pod journal never becomes local in place).
 */
export function JournalSync({
  status,
  device,
  root,
  name,
  onStatus,
  onSync,
  onOpen,
  onRename,
  onRemove,
}: {
  status: PodStatus;
  device: DevicePod | null;
  /** The journal's folder, to copy, and its name. */
  root: string;
  name: string;
  /** Opens a journal of this device by its folder (the copy just made). */
  onOpen: (path: string) => void;
  onStatus: (status: PodStatus) => void;
  onSync: Props["onSync"];
  /** Rename…, first of the journal's actions; absent while its field is open. */
  onRename?: () => void;
  /** Remove from this device…, a local journal's last action. */
  onRemove?: () => void;
}) {
  const [busy, setBusy] = useState<"put" | "copy" | null>(null);
  /** While it is put on the pod: how far the sending is ("sending… 40 of 442 files"), as Rust says it (`pod-work`). */
  const [sending, setSending] = useState<string | null>(null);
  useEffect(() => {
    if (busy !== "put") return setSending(null);
    const stop = onPodWork((work) => setSending(Object.values(work).find((words) => words.startsWith("sending")) ?? null));
    return () => void stop.then((unlisten) => unlisten());
  }, [busy]);
  /** The copy just made: its folder and its name. */
  const [copied, setCopied] = useState<{ path: string; name: string } | null>(null);
  /** The files here that never sync, on a pod journal: said quietly, so an untick isn't the first word of them. */
  const [stayHere, setStayHere] = useState<string[]>([]);
  useEffect(() => {
    if (status.connected) api.podNeverSync().then(setStayHere, () => setStayHere([]));
  }, [status.connected]);
  const [pairing, setPairing] = useState(false);
  const [syncing, setSyncing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const here = isPhone ? t("this phone") : t("this computer");

  async function put() {
    setBusy("put");
    setError(null);
    try {
      const status = await onSync(() => api.podConnect());
      // Its folder moved into the pod's: the app opens it there, settings still open.
      if (status.moved_to) onOpen(status.moved_to);
      else onStatus(status);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  /** Make a local copy…, asked first, then said plainly with a way to open it (the developer, 2026-11-20: it ran with no word). */
  async function copy() {
    const yes = await ask({
      title: t("Make a local copy of {name}?", { name }),
      message: t(`A new journal on {here} only, "{name} - copy", beside the one on the pod. This one stays on the pod and keeps syncing.`, { here, name }),
      ok: t("Make a copy"),
      cancel: t("Cancel"),
    });
    if (!yes) return;
    setBusy("copy");
    setError(null);
    setCopied(null);
    try {
      setCopied(await onSync(() => api.podLocalCopy(root)));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  async function sync() {
    setSyncing(true);
    setError(null);
    try {
      onStatus(await onSync(api.podSync));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSyncing(false);
    }
  }

  // The journal's actions, one line of buttons under its rows (2026-11-20: Rename… was at the heading's end
  // and the others at their rows' ends, wrapped under them on a phone).
  // None of the journal's other actions while one of them works: its folder is moving to the pod's, or being
  // copied (the developer, 2026-11-20: Remove from this computer… could be pressed while it was put on the pod).
  const rename = onRename && (
    <button className={rowAction} disabled={busy !== null} onClick={onRename}>
      {t("Rename…")}
    </button>
  );

  if (!status.connected) {
    return (
      <>
        {error && <p className="text-xs text-danger select-text">{error}</p>}
        {(rename || device || onRemove) && (
          <div className={actionLine}>
            {rename}
            {device && (
              <button className={rowAction} disabled={busy !== null} onClick={() => void put()}>
                {busy === "put" ? t("Putting it on the pod…") : t("Put on the pod")}
              </button>
            )}
            {/* Counted beside the button: a whole journal goes up, and may take minutes. */}
            {sending && (
              <span className="text-muted" data-sending>
                {sending}. {t("If the app is closed it stops, and goes on from there when it is open again.")}
              </span>
            )}
            {/* Only a local journal, whose folder is its only copy (PJ-9): a pod journal is unticked under Pod. */}
            {onRemove && (
              <button className={rowAction} disabled={busy !== null} onClick={onRemove}>
                {t("Remove from {here}…", { here })}
              </button>
            )}
          </div>
        )}
      </>
    );
  }

  const last = status.last;
  // A sync that met the pod starting or asleep isn't trouble: out of reach is the live link's to say,
  // once it has lasted (`online`, OFFLINE_AFTER in pod.rs; the developer, 2026-11-21).
  const offline = (!!last?.error && !(last.unreached && status.live)) || (status.live && !status.online);
  // Said only when something is wrong (the developer, 2026-11-20: "synced 22:01" told nothing, a journal on
  // the pod is expected to be in step). A press on it syncs now.
  // No room to start a private pod just now (`full`, pod.rs) isn't a pod out of reach: the app keeps asking.
  const reached = status.reached ? shortTime(status.reached) : null;
  const trouble = status.refused
    ? t("its access was removed")
    : !offline
      ? null
      : status.full
        ? reached ? t("the service is full just now, last synced {time}", { time: reached }) : t("the service is full just now")
        : reached ? t("can't be reached, last synced {time}", { time: reached }) : t("can't be reached");
  return (
    <>
      {trouble && (
        <Row
          label={t("Sync")}
          value={
            <button className="text-left text-danger hover:text-fg" title={t("Sync now")} disabled={syncing || status.refused} onClick={() => void sync()}>
              {syncing ? t("syncing…") : trouble}
            </button>
          }
        />
      )}
      <div className="mt-1 flex flex-col gap-1 first:mt-0 empty:hidden">
        {copied && (
          <p className="text-xs text-fg select-text" data-copied>
            <span title={copied.path}>{t("Made a copy: {name}, on {here} only.", { name: copied.name, here })}</span>{" "}
            <button className="text-accent hover:underline" onClick={() => onOpen(copied.path)}>
              {t("Open it")}
            </button>
          </p>
        )}
        {stayHere.length > 0 && (
          <p className="text-xs text-muted" title={stayHere.slice(0, 20).join("\n")}>
            {stayHere.length === 1
              ? t("1 file here doesn't sync: only days, notes and attachments do, so it stays on {here} only.", { here })
              : t("{n} files here don't sync: only days, notes and attachments do, so they stay on {here} only.", { n: stayHere.length, here })}{" "}
            {!isPhone && (
              <button className="underline hover:text-fg" onClick={() => void api.podShowFolder(root)}>
                {t("Show them")}
              </button>
            )}
          </p>
        )}
        <SyncProblems status={status} />
        {status.refused && !status.private && (
          <div className="mt-1 flex flex-col gap-2 rounded border border-line p-3">
            <p className="text-danger">
              {t("{here}'s access to the pod was removed, so this journal doesn't sync. Its files here are as they were. A code from a device that has the journal brings it back.", { here: capitalized(here) })}
            </p>
            {pairing ? (
              <PairForm
                address={status.address}
                action={t("Connect")}
                run={async (form) => {
                  onStatus(await onSync(() => api.podConnect(form)));
                  setPairing(false);
                }}
              />
            ) : (
              <div>
                <button className={buttonClass} onClick={() => setPairing(true)}>
                  {t("Enter a code…")}
                </button>
              </div>
            )}
          </div>
        )}
        {error && <p className="text-xs text-danger select-text">{error}</p>}
      </div>
      {/* On a hosted pod too: the export is the one way a journal's files leave it (hidden for a day, 2026-11-30, and missed). */}
      {!status.refused && <StorageSettings phone={isPhone} />}
      <div className={actionLine}>
        {rename}
        <button className={rowAction} disabled={busy !== null} onClick={() => void copy()}>
          {busy === "copy" ? t("Copying…") : t("Make a local copy…")}
        </button>
      </div>
    </>
  );
}

/**
 * What went wrong with the last sync, a line each, only when something did:
 * why it stopped, files it took from the pod over changes here, files it
 * held back, and tool secrets another device's value replaced (plain HTTP
 * is said on the pod's row).
 */
function SyncProblems({ status }: { status: PodStatus }) {
  const last = status.last;
  const lines: { text: string; danger?: boolean }[] = [];
  if (last?.error && !status.refused) lines.push({ text: t("The last sync stopped: {error}", { error: last.error }), danger: true });
  if (last && last.overwritten.length > 0)
    lines.push({
      text: t("Changed here and on the pod, so the pod's copy was taken: {files}. The copies from here are in {backup}.", { files: last.overwritten.join(", "), backup: String(last.backup) }),
    });
  for (const h of last?.held ?? []) lines.push({ text: t("Not synced: {path}. {reason}.", { path: h.path, reason: h.reason }) });
  for (const r of status.secrets_replaced)
    lines.push({ text: t("{label}: this device now has the value saved on {by}, which the pod kept. Save it again in Tools to use another.", { label: r.label, by: r.by }) });
  if (lines.length === 0) return null;
  return (
    <ul className="flex flex-col gap-1 text-xs select-text">
      {lines.map((line) => (
        <li key={line.text} className={line.danger ? "text-danger" : "text-muted"}>
          {line.text}
        </li>
      ))}
    </ul>
  );
}

/** One choice of a few, each a pill and the chosen one filled, as the agent's names are (Agent.tsx). */
function Pills<T extends string>(props: { label: string; value: T; options: readonly (readonly [T, string])[]; onChange: (value: T) => void }) {
  return (
    <div role="radiogroup" aria-label={props.label} className="flex flex-wrap gap-1.5">
      {props.options.map(([value, text]) => (
        <button
          key={value}
          type="button"
          role="radio"
          aria-checked={value === props.value}
          className={`rounded-full border px-3 py-0.5 ${value === props.value ? "border-accent bg-accent text-bg" : "border-line text-fg hover:bg-hover"}`}
          onClick={() => props.onChange(value)}
        >
          {text}
        </button>
      ))}
    </div>
  );
}

/** The pod's few actions: a fold on a phone, and on a computer, where the pod has a section to itself, in the open. */
function ManagePod(props: { summary: string; open: boolean; onToggle: () => void; children: React.ReactNode }) {
  if (!isPhone) return <div data-manage-pod>{props.children}</div>;
  return (
    <Fold id="manage-pod" title={t("Manage pod")} summary={props.summary} open={props.open} onToggle={props.onToggle}>
      {props.children}
    </Fold>
  );
}

function Section(props: { title: string; /** No title: its rows go on from what is over them. */ untitled?: boolean; heading?: React.ReactNode; sectionRef?: React.Ref<HTMLElement>; children: React.ReactNode }) {
  // On a phone the page's title says it: only what follows it is kept (the journal's name, the pod's).
  return (
    <section ref={props.sectionRef} className="pt-4">
      {((!isPhone && !props.untitled) || props.heading) && (
        <h3 className="flex items-center gap-2 pb-2 text-xs font-semibold tracking-wide text-muted uppercase">
          {!isPhone && props.title}
          {props.heading}
        </h3>
      )}
      {props.children}
    </section>
  );
}
