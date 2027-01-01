// Typed wrappers around the Rust commands in src-tauri/src/lib.rs. `invoke`
// serializes arguments to JSON, runs the command, and resolves with its
// return value (or rejects with its `Err`). The types mirror the Rust structs
// in journal.rs and lib.rs and must be kept in sync by hand.
import { invoke } from "@tauri-apps/api/core";
import { currentLanguage, t } from "./i18n";
import { listen } from "@tauri-apps/api/event";

/** One row of the day list. Dates are `YYYY-MM-DD` strings throughout. */
export type Day = {
  date: string;
  /** e.g. `Mon 12` */
  label: string;
  /** e.g. `October 2026` */
  month: string;
  /** First non-blank line of the log (first entry, else the text above the sections). */
  preview: string;
  /** The day's two words, or empty. */
  subtitle: string;
  /** The day in a sentence or two, shown on hovering it in the list; or empty (from an older app's core). */
  summary?: string;
  /** False when the day holds only the template's sections: shown muted. True for a day not read (`detailed`). */
  has_log: boolean;
  /** The row's words while the journal's day summaries are off (`day_summaries`): its counts ("6 posts · 1 note": its posts and the notes made that day), or a few words for a day with no log. Empty otherwise; `subtitle` and `summary` are empty while it is off. */
  stats?: string;
  /** False for a day known by its file's name alone: no preview, subtitle or summary. Rust reads only the days the list shows (`listDays`). */
  detailed?: boolean;
};

export type JournalInfo = {
  root: string;
  name: string;
  /** Days that have a file, newest first. */
  days: Day[];
};

export type FileText = {
  content: string;
  line_ending: "lf" | "crlf" | "mixed";
  /** `null` when the day has no file yet. */
  mtime: number | null;
};

/** Where a reminder came from (REM-3): its day's title and the entry's text, `null` if gone. */
export type LinkPreview = { title: string; text: string | null };

/** A reminder as the Reminders view shows it (REM-6). */
export type ReminderRow = {
  /** Its bullet line as written: how an edit finds it. */
  line: string;
  done: boolean;
  /** `YYYY-MM-DD HH:MM`, or `null` with no time the app can read. */
  when: string | null;
  /** Its time in words: `Today 18:00`, `Tomorrow 9:00`, `Mon 9 Nov 9:00`. */
  label: string;
  text: string;
  /** The day link it came from (`2026-11-06.md#09:12`). */
  context: string | null;
  /** How it repeats, in words (`every weekday`); `null` if it doesn't (JOB-2). */
  repeat: string | null;
  group: "overdue" | "today" | "tomorrow" | "later" | "no_time" | "done";
};

/** A choice on the time chip: its words and the time. */
export type QuickTime = { label: string; when: string };

/** An edit to one reminder from the Reminders view. */
export type ReminderEdit =
  | { kind: "done"; done: boolean }
  | { kind: "text"; text: string }
  | { kind: "when"; when: string }
  | { kind: "repeat"; repeat: string | null }
  | { kind: "delete" };

/** The repeats a reminder or job can have, as the list writes them (JOB-2). */
export const REPEATS = ["every day", "every weekday", "every week", "every month"] as const;

/**
 * The agent's jobs list (agent jobs epic, JOB-1): known to the app by this
 * name, kept in `jobs/Jobs.md`, shown after my reminder lists.
 */
export const JOBS = "@jobs";

/** A list's file, relative to the journal. */
export const listPath = (name: string) => (name === JOBS ? "jobs/Jobs.md" : `reminders/${name}.md`);

/** A list's name as the app shows it: the jobs list as the agent's ("Iris's jobs"). */
export const listTitle = (name: string, agent?: string) => (name === JOBS ? t("{agent}'s jobs", { agent: agent ?? t("The agent") }) : name);

/** A reminder list, for the Reminders tab (REM-1). */
export type ReminderList = {
  /** Its file name without `.md`, in `reminders/`; `JOBS` for the agent's jobs. */
  name: string;
  /** Reminders not ticked. */
  open: number;
  /** Of those, the ones whose time has come. */
  due: number;
  /** Of those, the ones due today or before: the list's count. */
  today: number;
  /** Of those, today's within the next hour or past: the tab's count. */
  soon: number;
  /** Of `soon`, those whose time has come: the tab's count shows red. */
  late: number;
};

export type OpenedDay = {
  /** e.g. `Tuesday, October 13` */
  title: string;
  file: FileText;
  /** Today's tool sections with nothing to refresh from (the weekly todo on the week's first day). */
  no_refresh: string[];
  /** What an emptied section starts again with, by section id: the active template's text for it. */
  starts: Record<string, string>;
  /** Today is still being made, by the pod or here: `onDayMade` says when it is there. */
  coming: boolean;
};

/** A problem in a template's text (template.rs, `Problem`). */
export type TemplateProblem = {
  /** From 1. */
  line: number;
  /** What is wrong and what to do about it. */
  message: string;
  /** New days get no sections from a file with it; otherwise it is text that does nothing. */
  breaks_days: boolean;
};

/** What a template can name, a tool or a skill: the name templates use, and its title. */
export type RunnableName = { name: string; title: string; skill: boolean };

/** This computer's preferences, from the app's config folder (prefs.rs). */
/** Which day sections are hidden: the default, and the section ids that differ from it. */
export type SectionView = {
  hidden_by_default: boolean;
  except: string[];
};

/** A local journal's agent: a program on this computer (`program`, its id; `title`, its name). */
export type LocalAgent = { id: string; name: string; program: string; title: string };

/** Settings' agent of this computer: each program Todayd can start and whether it is installed here. */
export type LocalAgentSettings = {
  programs: { id: string; title: string; provider: string; found: boolean; sign_in: string }[];
  picked: string | null;
  name: string;
  /** Of the picked program: the model a run is given ("" for the program's own choice), those it offers, and the depth of thought with those it takes (none for a program without the setting). */
  model: string;
  models: string[];
  effort: string | null;
  efforts: string[];
};

/** The offer of an agent in a local journal with none: the programs found on this computer, the name it would have, and whether the offer was answered before (then it isn't made by itself). */
export type LocalAgentOffer = {
  programs: { id: string; title: string; provider: string; found: boolean; sign_in: string }[];
  name: string;
  asked: boolean;
  /** The offer was turned down and the row over today that says the agent can be set up is due (1, 3, 7, 14 and 30 days after each close, in Rust). */
  nudge: boolean;
};

export type Prefs = {
  /** The note's text size in CSS pixels (14 to 20). */
  text_size: number;
  theme: "system" | "dark" | "light";
  /** The colour set (colors.css): each has a dark and a light look. */
  palette: "sunrise" | "dusk" | "slate" | "sky" | "paper";
  /** The language of the app's own words (i18n.tsx): `system` is the device's. A change reloads the page. */
  language: "system" | "en" | "ko";
  /** A language has been chosen on this device; until then the app asks at its start (LanguagePick.tsx). Read only. */
  language_chosen: boolean;
  /** Which sections are hidden, on every day. */
  section_view: SectionView;
  /** The private pod is woken for its jobs with the app closed, by a timer of the system's (app-driven jobs, WAKE-6). */
  wake_closed: boolean;
  /** Times shown on the 12-hour clock ("5:00 pm"); files keep `HH:MM` (clock.ts). */
  clock_12: boolean;
  /** The left pane kept open on a wide window, not hidden by itself or by Esc. */
  pane_pinned: boolean;
  /** The day list shows its latest `days_shown` days, the rest under "Earlier"; unfolded, every day. */
  days_folded: boolean;
  /** How many days the folded day list shows besides today (7 to 365). */
  days_shown: number;
  /** The Notes pane's Recent list is folded to its heading. */
  recent_folded: boolean;
  /** Which of its three emojis each weekday shows on the week's plan: seven numbers from 0 to 2, Sunday first. */
  day_emoji: number[];
  /** The city whose weather Today's icon shows, as the weather service names it; empty for none (`setCity`). */
  city: string;
};

/** A kind of sky, one for each icon (`Sky` in core/src/weather.rs, `SKY_ICONS` in weather.tsx). */
export type Sky = "clear" | "partly_cloudy" | "cloudy" | "fog" | "drizzle" | "rain" | "snow" | "thunder";

/** The weather now in the city set (core/src/weather.rs). */
export type Weather = {
  sky: Sky;
  /** After sunset there. */
  night: boolean;
  /** "Rain, 12°C in Lisbon, Portugal": the icon's tooltip. */
  said: string;
};

/** The open journal's settings, from `.todayd.json` (settings.rs). */
export type Settings = {
  /** The hour (0-23) at which a new day starts; 0 is midnight. */
  day_start: number;
  /** The active daily template (`.todayd/templates/<name>.md`), or null for none. */
  template: string | null;
  /** The templates in the journal, for the picker. */
  templates: string[];
  /** The first day of the week, for the weekly todo. */
  week_start: "monday" | "tuesday" | "wednesday" | "thursday" | "friday" | "saturday" | "sunday";
  /** Why new days get no sections from the active template, with what to do about it. */
  template_problem: string | null;
  /** The journal's id, if it has one (made where it was born; journals epic). */
  id: string | null;
  /** The journal's name, shared by every device; null if it has none (the folder's name shows). */
  name: string | null;
  /** What starts a log that asks the agent: one to three, `{name}` for its name as it is now. */
  triggers: string[];
  /** Whether the pod keeps the prompts sent to the models in `.todayd/prompts/` (CRED-8): off unless set. */
  keep_prompts: boolean;
  /** Whether the app shows past days' two words and summaries: on unless turned off. Off, a day's row says its counts (`Day.stats`); they are still written. */
  day_summaries: boolean;
  /** Problems found in the file, in plain words. */
  warnings: string[];
};

/** One tool setting, as the tool declares it (tools/mod.rs, `Setting`) with its current value (tools/config.rs, `Field`). */
export type ToolField = {
  key: string;
  label: string;
  help: string;
  /** `lines`: a list of text, one item per line. */
  kind: "lines" | "bool" | "number";
  /** Kept on this computer only; its value never comes to the page. */
  secret: boolean;
  default: unknown;
  /** The value in `.todayd.json`, or the default; always `null` for a secret. */
  value: unknown;
  /** For a secret: how many lines are saved (0: not set); `null` otherwise. */
  saved: number | null;
  /** Why the value in `.todayd.json` isn't used. */
  problem: string | null;
};

/** The settings of one tool the active template names. */
export type ToolGroup = {
  tool: string;
  title: string;
  /** The titles of the template's sections that use the tool. */
  sections: string[];
  fields: ToolField[];
};

/**
 * The `section-run` event (runner.rs): a tool's output for one section.
 * `body` is the whole output so far; ignore runs older than the newest seen
 * for the section.
 */
export type SectionRun = { date: string; section_id: string; run_id: number } & (
  | { kind: "progress" | "done"; body: string }
  | { kind: "error"; message: string }
);

/** An image kept in the journal (attachments.rs). */
export type Attachment = {
  /** Relative to the journal root, e.g. `attachments/2026-10-18/whiteboard.jpg`. */
  path: string;
  /** The image link for the entry, e.g. `![whiteboard](attachments/2026-10-18/whiteboard.jpg)`. */
  markdown: string;
};

/** The result of adding several image files (attachments.rs). */
export type Added = {
  added: Attachment[];
  /** Files not added, by name, with the reason unless it is "not an image". */
  refused: string[];
};

/** What one sync with the pod did (core/src/sync/state.rs, `Summary`). Paths are relative to the journal. */
export type SyncSummary = {
  /** Local time, `YYYY-MM-DD HH:MM`. */
  time: string;
  sent: string[];
  received: string[];
  /** Changed here and on the pod: replaced by the pod's copy, this computer's copy saved in `backup`. */
  overwritten: string[];
  /** Changed here and on the pod, merged; lines both changed wait in `.todayd/conflicts/`. */
  merged?: string[];
  /** Deleted here because they were deleted on the pod. */
  removed: string[];
  /** Deleted on the pod because they were deleted here. */
  removed_on_pod: string[];
  /** The folder this sync's backups went to. */
  backup: string | null;
  /** Not synced this time, with why. */
  held: { path: string; reason: string }[];
  /** Why the sync stopped (the pod couldn't be reached), if it did. */
  error: string | null;
  /** It stopped because the pod refused this computer's token (its access was removed). */
  refused?: boolean;
  /**
   * It stopped because the pod couldn't be reached (or a private pod was asleep): the live link
   * says so once it has lasted (`online`, 30 s: `OFFLINE_AFTER` in pod.rs), not this.
   */
  unreached?: boolean;
};

/** The open journal's connection to a pod (src-tauri/src/pod.rs). */
/** A restore from a git repo (mirrors core `sync::api::Restore`): the journal made, or the key to add to the repo first. */
export type PodRestore = {
  journal?: { id: string; name: string };
  /** e.g. `github.com/me/journal`. */
  place: string;
  public_key?: string;
  key_page?: string;
  /** Why the pod can't read the repo yet (most often: its key isn't added). */
  waiting?: string;
};

/** The pod's agent, shared by its journals (mirrors core `sync::api::AgentInfo`); never its key. */
export type AgentInfo = {
  /** Someone named it; until then `name` is the name offered. */
  named: boolean;
  /** Its id in reply markers (`by a1`). */
  id: string;
  name: string;
  /** The character I described; empty: its name's (missing from an older pod). */
  character?: string;
  provider: string;
  /** The reasoning model: answers that use tools. */
  model: string;
  /** The conversation model: replies that need none; the reasoning model's until picked (empty from an older pod). */
  chat_model: string;
  models: { id: string; label: string }[];
  /** The decision model, for quick yes/no calls (how hard a research's answer thinks); empty or missing: none. */
  decision_model?: string;
  /** The decision models it can be given (missing from an older pod). */
  /** In the answer to the change that named it first on a new pod: its journal was given the welcome's six lessons. */
  lessons?: boolean;
  /** The conversation model's choices; missing from a pod before 2026-12-01, whose `models` were for both. */
  chat_models?: { id: string; label: string }[];
  decision_models?: { id: string; label: string }[];
  /** A decision model is always used (on Todayd's keys): settings offers no None. */
  decision_required?: boolean;
  /** What "Recommended" (the model id `recommended`) stands for now, by name: Todayd's defaults on Todayd's keys; empty for none. */
  recommended?: { model: string; chat_model: string; decision_model: string };
  /** The models' costs are in credits: some of its providers are on Todayd's keys. */
  in_credits?: boolean;
  /** Every key its two models need is saved. */
  has_key: boolean;
  /** The keys its models need, one per provider, the reasoning model's first, a decision model's last (missing from an older pod). */
  /** `todayds`: the key is Todayd's, not mine (CRED-5). */
  keys?: { provider: string; name: string; has_key: boolean; todayds?: boolean }[];
  /** The web's search key (Brave's) is saved on the pod (false from an older pod). */
  has_search_key?: boolean;
  /** The search key is Todayd's, not mine. */
  search_todayds?: boolean;
  /** The pod has a key for X's API, Todayd's or mine saved: a long post on X is read whole with it. */
  has_x_key?: boolean;
  /** X's key is Todayd's, not mine. */
  x_todayds?: boolean;
  /** The pod is offered Todayd's keys (a hosted pod): each provider Todayd's or my own. */
  offers_todayds?: boolean;
  /** In a change's answer only: the models picked that it put back to Recommended, by name (a provider moved to Todayd's keys). */
  to_recommended?: string[];
  /**
   * The last check of the backend, since the model or key changed; `time` is the pod's `YYYY-MM-DD HH:MM`.
   * `instead`: the provider whose key of mine failed, when Todayd's can be used in its place.
   */
  check?: { time: string; said?: string; error?: string; instead?: string };
  /** US dollars, by the pod's local date. */
  /** `credits`: Todayd's credits left and granted in all, on a pod that counts them, once heard. */
  cost: { today: number; month: number; credits?: { left: number; granted: number } };
  /**
   * What of it has a switch (AGT-6): the tools that reach beyond the journal
   * (`tool`: the web, Python), then its skills. `description` says when it
   * uses one. `needs` names the switched-off tools a skill can't do without:
   * it isn't offered until they are on.
   */
  skills: { name: string; title: string; description: string; on: boolean; tool?: boolean; needs?: string }[];
};

/**
 * The agent's answer in one thread as it is written (AGT-3; mirrors core
 * `sync::api::ThreadAnswer`): the thread is the day's entry at `entry` (its
 * place among the entries) created at `created`. `written`: in the day,
 * which the next sync brings; `ended`: nothing to show.
 */
export type ThreadAnswer = { date: string; entry: number; created: string } & (
  /**
   * `post`: drawn after the thread's entry text (0) or its reply `post - 1`, where its request ends;
   * `tools`: what its tools did so far, in words (`read Tue, Oct 4`); `stop`: it answers a request
   * of mine, so it can be stopped (`agentStop`).
   */
  | { state: "writing"; replies: string[]; post?: number; tools?: string[]; thinking?: string; stop?: boolean }
  /** `instead`: the provider whose key of mine failed, when Todayd's can be used in its place ("Use Todayd's instead"). */
  | { state: "failed"; message: string; instead?: string }
  | { state: "written" | "ended" }
);

/** A change to the agent: only what is given changes; an empty key removes it. */
export type AgentChange = {
  name?: string;
  /** The character I describe; empty brings back its name's. */
  character?: string;
  model?: string;
  chat_model?: string;
  /** The decision model; empty for none. */
  decision_model?: string;
  key?: string;
  /** Whose key `key` is (`AgentInfo.keys`); the reasoning model's provider's when not said. */
  key_provider?: string;
  /** The web's Brave Search key; empty removes it. */
  search_key?: string;
  /** My key for X's API (a bearer token); empty removes it. */
  x_key?: string;
  /** Where each provider's key comes from (`anthropic`, `google`, `brave`, `x`): Todayd's or my own. */
  key_sources?: Record<string, "todayd" | "own">;
  skills?: Record<string, boolean>;
};

/** The open journal's Gmail as its pod has it (mirrors core `sync::api::MailInfo`). The app password is the pod's alone. */
export type MailInfo = {
  /** An app password is saved on the pod: the agent can read this account's mail. */
  connected: boolean;
  address?: string;
  /** The label the agent is held to; all mail without. */
  mailbox?: string;
};

/** Where the pod keeps the open journal besides itself (mirrors core `sync::api::StorageInfo`). */
export type StorageInfo = {
  connected: boolean;
  /**
   * The pod only exports there, when asked (`storageExport`): nothing goes by
   * itself and nothing comes from the repo. `reached` is then the last export.
   */
  export_only?: boolean;
  /** e.g. `github.com/me/journal`. */
  place: string;
  /** A git repo: the pod's deploy key for it, and GitHub's page to add it on. */
  public_key?: string;
  key_page?: string;
  /** The pod's local time a sync last reached the storage, `YYYY-MM-DD HH:MM`; absent: not yet. */
  reached?: string;
  /** A check passed since it was connected: the first save follows by itself. */
  checked: boolean;
  /** A save to the storage is running now. */
  syncing: boolean;
  error?: string;
  failing_since?: string;
  /** Files the last sync held back, each as "path: reason". */
  held?: string[];
  /** Export only: what the last export didn't send, by kind; absent before one on this connection. */
  pending?: { days: number; notes: number; images: number; other: number };
  /** Export only: the export running now, `checking` files or sending `images` (`done` of `total`), or `saving`. */
  progress?: { step: "checking" | "images" | "saving"; done: number; total: number };
};

/** How full this device's pod is, as Rust says it (`RoomSaid` in core/src/sync/api.rs). */
export type PodRoom = {
  used: number;
  room: number;
  /** Rounded down; 100 only when nothing more fits. */
  percent: number;
  /** `535 MB of 5 GB`. */
  words: string;
  /** `nearly` from 90%, `full` when nothing more fits. */
  level: "fine" | "nearly" | "full";
};

export type PodStatus = {
  connected: boolean;
  address: string;
  /** What settings calls the pod: a private pod's own name, else its host. */
  name: string;
  /** The name the pod knows this computer by. */
  device: string;
  /** Plain HTTP to another machine on a private network (public addresses need https and are refused). */
  insecure: boolean;
  /** A private pod: it runs only while it is used, and the app checks what it is before sending it anything. */
  private?: boolean;
  /** The live loop is running: changes sync by themselves (SYNC-4). */
  live: boolean;
  /** The live loop has the pod's live updates (its WebSocket) connected. */
  online: boolean;
  /** Not online because there is no room to start a private pod just now. */
  full?: boolean;
  /** Why it isn't online, as `PodLink.why`. */
  why?: Away | null;
  last: SyncSummary | null;
  /** When a sync last reached the pod, local `YYYY-MM-DD HH:MM`. */
  reached: string | null;
  /** Tool secrets here that took another device's value from the pod (SYNC-6); `by` is that device. */
  secrets_replaced: { key: string; label: string; by: string }[];
  /** The pod refused this computer's token at the last sync: its access was removed, and the syncs stopped until it pairs again. */
  refused: boolean;
  /** Put on the pod moved the journal's folder into its pod's (PJ-10): where it is now, to open it there. */
  moved_to?: string | null;
};

/** Replace `from..to` with `insert` (core/src/textdiff.rs); positions in the editor's units. */
export type TextChange = { from: number; to: number; insert: string };

/**
 * Lines both sides changed (SYNC-5, core/src/merge.rs): `kept` is in the
 * day, `other` waits to be accepted in its place or rejected. `block` is
 * the marker line of the entry or section they are in ("" outside one).
 */
export type Conflict = { block: string; base: string; kept: string; other: string };

/**
 * A conflict waiting for the open day: `path` is its conflicts file, `device`
 * where `other` came from ("disk": the file changed under the editor).
 * `fromHere` (set by the editor): `device` is this computer.
 */
/** A conflict waiting in its file; `by` the agent's id for an edit it suggests (AGT-7). */
/** `asked_in`: for the agent's suggestions, the thread asked in, by its entry's created time. */
/** `file`: the journal file it is for, without `.md`, as the editor loaded it (`loadConflicts`). */
export type PendingConflict = { path: string; device: string; at: string; by?: string; asked_in?: string; conflict: Conflict; fromHere?: boolean; file?: string };

/**
 * A journal this computer has opened (the switcher, pod.rs): `pod` is its
 * pod's address, `null` when it is on this computer only; `sync` says
 * whether it is in step with that pod.
 */
export type KnownJournal = {
  path: string;
  name: string;
  open: boolean;
  /** Its folder is where it was last opened. */
  found: boolean;
  /** The address of this device's pod when it is on it; `null`: on this device only. */
  pod: string | null;
  sync: "coming" | "in_step" | "offline" | "full" | "failed" | "refused" | null;
  /** When a sync last reached its pod. */
  reached: string | null;
};

export type Arrivals = {
  journals: { id: string; name: string; path: string; /** Its text is all here. */ ready: boolean }[];
  /** How to switch journals is to be said, the once. */
  hint: boolean;
};

export type ApiError = {
  kind:
    | "conflict"
    | "not_found"
    | "invalid"
    | "io"
    | "no_journal"
    | "not_image"
    | "offline"
    | "unauthorized"
    | "pod"
    | "not_connected"
    | "bad_code"
    | "too_many"
    | "other_journal"
    | "exists"
    | "name_taken"
    /** Another pod can't be this device's while a journal is on its pod (PJ-8). */
    | "on_pod"
    /** An untick refused for files the pod hasn't got (PJ-9). */
    | "not_on_pod"
    /** A reminder changed or went before an edit to it (REM-6). */
    | "gone"
    /** The private pod (private.rs): it can't be had, has no password here yet, refused the password, or didn't answer a new one. */
    | "private_pod"
    | "private_pod_setup"
    | "private_pod_password"
    | "private_pod_unanswered"
    // The journal has no pod, so what only a pod does isn't tried (the search's answer).
    | "no_pod";
  message: string;
};

export function isApiError(e: unknown): e is ApiError {
  return typeof e === "object" && e !== null && "kind" in e && "message" in e;
}

// Tauri converts camelCase argument names here to the snake_case Rust
// parameters (`seenMtime` -> `seen_mtime`).
/** A piece of a search result's snippet; `hit` marks a matching word (search/found.rs). */
export type SearchPiece = { text: string; hit: boolean };

/**
 * One kind of thing a search is limited to (search/found.rs, `Only`); null
 * is all. Links and images: entries holding one in my own posts.
 */
export type SearchOnly = "days" | "notes" | "reminders" | "plan" | "links" | "images" | "articles";

/** One search result: an entry, a section, or a day's free text (search/found.rs, `Found`). */
export type SearchResult = {
  date: string;
  /** `Today`, `Yesterday`, `Mon, Oct 26`, or with the year if another. */
  day: string;
  kind: "entry" | "section" | "preamble";
  /** An entry's time, a section's title; empty for a day's free text. */
  title: string;
  /** The words around the first match. */
  snippet: SearchPiece[];
  /** The line (from 1) where it starts in the day file. */
  line: number;
  /** Which of the day's entries or sections it is, for `searchLocate`. */
  ordinal: number;
  /** It has only some of the words searched for (they come after those with all). */
  partial: boolean;
  /** Found by meaning only: none of the words, nothing to highlight (search by meaning). */
  related?: boolean;
  /** Its first image of mine, a path in the journal: given when searching images. */
  image?: string;
  /** How many other days' results said the same but for their numbers and are shown as this one (ASK-3); left out when none. */
  alike?: number;
};

/** A result shown, by where it is in the journal: what a search's answer is read from (`sync::api::Shown`). */
export type SearchShown = { in: "day"; date: string; kind: SearchResult["kind"]; ordinal: number } | { in: "note"; note: string; line: number };

/** A section of a note's document found by search, or the note itself (TOP-7, search/more.rs). */
export type NoteFound = {
  note: string;
  /** What it shows: its title, or its name (WF-2). */
  title: string;
  color: string | null;
  archived: boolean;
  /** The section's heading; empty for the text above the first, or the note itself (its title and summary). */
  heading: string;
  /** The line (from 1) it starts on in the document as the note's page has it; 0 for the note itself. */
  line: number;
  snippet: SearchPiece[];
  related: boolean;
  /** What the whole note holds (TC-7), shown beside a section of it. */
  summary?: string;
};

/** A reminder found by search (TOP-7). */
export type ReminderFound = {
  list: string;
  /** Its bullet line as written, to find it in the list. */
  line: string;
  done: boolean;
  /** Its time in words (`Tomorrow 9:00`); empty without one. */
  label: string;
  snippet: SearchPiece[];
};

/** A row of a week's plan found by search (search/more.rs). */
export type PlanFound = {
  /** The week's first day: its plan. */
  week: string;
  /** The day whose list has the row; `null` in the week's own list. */
  day: string | null;
  /** Where it is, in words: `Mon, Dec 28`, or the week (`Dec 27 – Jan 2`). */
  label: string;
  /** Its line as written. */
  line: string;
  done: boolean;
  snippet: SearchPiece[];
};

/** How full a memory file is: its size and limit in characters, and the lines at its end the agent isn't given. */
export type MemoryRoom = { size: number; limit: number; unseen: number };

/** A fact I had the agent memorize, found by search (`memory/Facts.md`; search/more.rs). */
export type FactFound = {
  /** Its line in the file, from 1. */
  line: number;
  /** Its bullet as written, to find it in the file. */
  bullet: string;
  snippet: SearchPiece[];
};

/** An article found (Rust: `search::more::ArticleFound`): one row an article. */
export type ArticleFound = { article: string; title: string; site: string; minutes: number; read: boolean; snippet: SearchPiece[] };

export type SearchResults = {
  /** False while the index is still being built: results may miss days. */
  ready: boolean;
  found: SearchResult[];
  /** Notes' sections and reminders with the words, over and under the days. */
  notes: NoteFound[];
  reminders: ReminderFound[];
  /** Rows of the weeks' plans with the words, after the reminders. */
  plans?: PlanFound[];
  /** Facts with the words, shown first. */
  facts: FactFound[];
  /** The articles kept from the web with the words, one row each: shown after my own writing. */
  articles?: ArticleFound[];
  /** The time said in the query (`last march`) and the days it covers (`March 2026`), if read as one. */
  when: { phrase: string; days: string } | null;
  /** The query without the time said: the words to highlight in an opened result. */
  words: string;
  /** Whether the query reads as a question or a phrase, not a word or two looked up (`Query::asks` in core): the page asks for an answer only then. From the search by words. */
  asks?: boolean;
};

/** A match on one line (from 1); columns from the line's start, as CodeMirror counts. */
/** A link to a day of the journal (daylinks.rs): an entry's creation time or a section's id as its anchor. */
/** A reminder that just came due, for the desktop's pop-up. */
export interface JustDue {
  list: string;
  /** `YYYY-MM-DD HH:MM`. */
  when: string;
  /** Its time in words (`Today 9:00`). */
  label: string;
  text: string;
  /** A job's answer (JOB-5, `list` is `JOBS`): the day link to open. */
  target?: string;
}

/** One row of the agent's cost in detail (pod `UsageRow`), costliest first. */
export interface UsageRow {
  name: string;
  calls: number;
  input: number;
  output: number;
  cache_read: number;
  cache_write: number;
  usd: number;
  /** Calls stopped or failed midway. */
  stopped: number;
  /** In Todayd's credits, the calls on its keys (CRED-8). */
  credits?: number;
  /** Of `usd`, the calls on my own keys. */
  own_usd?: number;
}

/** The journal's workflows (pod `Workflows`, WF-8): those not finished, and those finished in the last 30 days. */
export interface Workflows {
  active: WorkflowSummary[];
  done: WorkflowSummary[];
}

export interface WorkflowSummary {
  id: string;
  title: string;
  /** What I asked, in my words. */
  asked: string;
  status: "planned" | "running" | "waiting" | "paused" | "finished";
  /** Its thread or its plan's post is gone. */
  orphaned: boolean;
  /** When orphaned, where it went: "Thread deleted", "Cleared from Car's chat"; empty otherwise. */
  gone: string;
  /** Where it was asked for: a link target the app opens; null when gone. */
  from: { label: string; target: string } | null;
  steps: { says: string; state: "to_do" | "waits_for_me" | "done" | "failed" | "undone" | "dropped"; result: string; waits: { title: string; target: string; left: number }[] }[];
  note: string;
  made: string;
  ended: string | null;
  /** The words of the buttons it has now (`wf-start`, `wf-cancel`, …). */
  actions: string[];
  /** What Cancel would do, a line each. */
  undoes: string[];
}

/** What the agent's calls cost over some days (pod `UsageReport`). */
export interface UsageReport {
  days: number;
  from: string;
  calls: number;
  usd: number;
  /** Of `usd`, what calls stopped midway cost (estimated). */
  stopped_usd: number;
  /** What calls on Todayd's keys cost in its credits (CRED-8). */
  credits?: number;
  /** Of `usd`, the calls on my own keys. */
  own_usd?: number;
  features: UsageRow[];
  journals: UsageRow[];
  items: UsageRow[];
}

/** A note in the Notes tab (topics epic, `core/src/notes.rs`). */
export interface Note {
  /** Its file's name: what the app and the pod know it by. */
  name: string;
  /** What it shows: its `title:`, or its name (WF-2). */
  title: string;
  /** What it holds, kept up to date by the agent (topics-by-content, TC-1); empty for a new note. */
  summary: string;
  status: "active" | "archived";
  /** A section colour's name, its dot's colour. */
  color: string | null;
  /** Logs waiting in its New. */
  new: number;
  /** The day of the oldest log waiting in its New (`YYYY-MM-DD`), if any. */
  oldest?: string | null;
  /** The day its document last changed (`YYYY-MM-DD`), if its file says: the log's menu lists those changed last first. */
  updated?: string | null;
}

/** A note's share on the web (docs/epics/share-note.md), as the pod says it. */
export interface ShareState {
  /** Whether this journal's pod shares notes at all: a hosted pod's. */
  offered: boolean;
  /** The share, if the note has one. */
  shared?: {
    link: string;
    /** The words above the note on its page; empty for none. */
    description: string;
    /** When the page was last written, in Unix seconds. */
    published_at?: number;
    /** Why the page as the note is now couldn't be written: the link shows the one before. */
    failed?: string;
  } | null;
}

/** Every note the journal shares on the web, the oldest share first (settings' list). */
export interface ShareList {
  offered: boolean;
  shares: { name: string; title: string; link: string; description: string; published_at?: number; failed?: string }[];
}

/** An index as the Notes pane draws it (note indexes, `core/src/indexes.rs`): a file of `notes/` whose body is links. */
export interface NoteIndex {
  name: string;
  title: string;
  /** The files it links that are there, in order: notes, notes and indexes, the archived among them (not drawn). */
  rows: string[];
  /** How many notes below it, at any depth, have logs waiting in New; worked out, never kept in the file. */
  waiting: number;
  /** The day of the oldest log waiting below it. */
  oldest?: string | null;
  /** Lines that hold a link and give no row. */
  unread: number;
  /** A sync left changes to its file to review. */
  review: boolean;
}

/** The Notes pane beyond the notes: every index (the top one, `index`, when its file is there), and what it doesn't lead to. */
export interface NotesPane {
  indexes: NoteIndex[];
  unsorted: string[];
  /** A note's links to other notes (epic links, LINK-8): the graph draws them beside the indexes' rows. */
  links?: { from: string; to: string }[];
}

/** A note's front matter. */
export interface NoteMeta {
  /** Its `title:`; empty when it shows its file's name (WF-2). */
  title: string;
  /** What it holds (TC-1): the agent's, or mine when I edited it; empty for a new note. */
  summary: string;
  status: "active" | "archived";
  color: string | null;
  /** An index (`kind: index`, note indexes): its body is links to notes, notes and other indexes. */
  index?: boolean;
  /** The day it was made and the day its document last changed (`YYYY-MM-DD`; `notes::stamped` in the core); null when its file has none. */
  created?: string | null;
  updated?: string | null;
}

/** A note opened on its page: its document as a note, and its fields. */
export interface NotePage {
  file: FileText;
  meta: NoteMeta;
  /** The logs waiting in its New. */
  new: Logged[];
}

/** A log listed in a note: its link's words and its target (`2026-11-08.md#12:40`). */
export interface Logged {
  label: string;
  target: string;
  /** Merged before; back as an update, its thread grown since. */
  updated: boolean;
  /** Left out by the last merge: the document doesn't use it. Taken out, or merged anyway. */
  left_out: boolean;
  /** Mine to merge: the next merge folds it in, however loose a fit. */
  forced: boolean;
  /** How the log bears on the note, one line by the agent (epic proposals); empty for a log I picked the note for. */
  line?: string;
}

/** A log the agent proposed (`core/src/proposals.rs`): a thread that fits a note, waiting for me to keep or drop it. */
export interface Proposal {
  /** The log, as a day link's target (`2026-12-02.md#07:56`). */
  thread: string;
  /** The note's file name. */
  note: string;
  /** The thread's first words. */
  words: string;
  /** How the log bears on the note, one line. */
  line: string;
  /** When it was proposed, `YYYY-MM-DD HH:MM`. */
  proposed: string;
}

/** One link a note's text makes (core `links::Link`, epic links): to a log, a day, a note or a web page. */
export interface NoteLink {
  kind: "log" | "day" | "note" | "web";
  /** From the journal's root, `%20` decoded, its anchor kept: `2026-12-03.md#01:01`, `notes/Kotor trip.md#Plan`; a page's address. */
  target: string;
  words: string;
}

/** What an article's front matter says (Rust: `articles::Meta`), with its name and its reading time. */
export type Article = {
  /** Its file's name, without `.md`. */
  name: string;
  /** The page's address. */
  url: string;
  title: string;
  site: string;
  author: string;
  published: string | null;
  kept: string | null;
  /** The day I finished it; `null` while it waits to be read. */
  read: string | null;
  words: number;
  /** The post it came from (`2026-12-04.md#23:27`), when kept as my link landed. */
  from: string | null;
  /** The page says it isn't free to read: this may be its opening only. */
  paid: boolean;
  /** The page's other addresses, which find the copy too. */
  also: string[];
  /** Figures of the page the copy hasn't: charts the page draws itself, pictures that couldn't be fetched. */
  lost: number;
  /** The page reads better on the web: its link and its row open the page in the browser, the copy stays. */
  web: boolean;
  minutes: number;
};

/** An article open in the reader: its text without the front matter. */
export type ArticlePage = { name: string; file: FileText; meta: Omit<Article, "name" | "minutes">; minutes: number };

/** A file that links a note (core `links::From`): a note or a day. */
export interface LinkFrom {
  /** `notes/A.md`, `2026-12-03.md`. */
  path: string;
  /** A note's title, a day's date. */
  title: string;
  index: boolean;
  archived: boolean;
  color: string | null;
}

/** A note's links both ways (core `links::NoteLinks`): Sources, what its text links; Linked from, the notes and days that link it. */
export interface NoteLinks {
  sources: NoteLink[];
  linked_from: LinkFrom[];
  /** What links it, in words, for the delete box (LINK-9): "Linked from 3 notes"; null when nothing does. */
  said: string | null;
}

/** A note in the Notes pane's Recent list: what last changed what it knows, and the logs proposed for it. */
export interface RecentNote {
  name: string;
  title: string;
  color: string | null;
  /** When, `YYYY-MM-DD HH:MM`. */
  at: string;
  /** Proposals to check, its document changed, a comment in its thread, a log put in New. */
  why: "check" | "changed" | "comment" | "log";
  /** The logs in its New, not merged: with `proposals`, the rows of New on its page. */
  new: number;
  proposals: Proposal[];
}

/** What "Route now" did: the notes a log went into, was in already, and went back to as an update. */
export interface NoteRouted {
  added: string[];
  already: string[];
  updated: string[];
}

/** How a merge should go, this once: the logs to merge (all without), and my note for each or for all. */
export interface MergeHow {
  note?: string;
  only?: string[];
  notes?: Record<string, string>;
}

/** What the pod's agent says of the logs waiting in a note's New, by target. */
export interface NotePlans {
  /** How it would fold the log in, one line reading on from "would". */
  plans: Record<string, string>;
  /** For an update: how many of its thread's posts were merged before. */
  merged?: Record<string, number>;
}

/** A note's document as it was (the pod's history): its earlier versions, the newest first. */
export interface NoteHistory {
  versions: { rev: number; at: number; agent: boolean; from?: NoteChangeFrom | null }[];
  /** How many days back it goes. */
  days: number;
}

/** Where a change to a note's document came from (docs/epics/note-threads.md): a thread under the note, a thread on a day, or a merge; its first words and a link the app opens. */
export interface NoteChangeFrom {
  kind: "thread" | "day" | "merge";
  label: string;
  target: string;
}

/** One earlier version: the document, and its paragraphs the document doesn't have now (1-based line ranges). */
export interface NoteVersion {
  document: string;
  gone: [number, number][];
}

/** The agent's name for a new note, from the log it starts from (TC-4). */
export interface NoteCheck {
  title: string;
}

/** Where a tapped reminder notification goes: its journal, list and the entry it links to. */
export interface NotificationTap {
  journal: string;
  list: string;
  /** The day link, as a list's rows give it (`2026-11-06.md#09:12`). */
  context: string | null;
}

export type DayLink = { date: string; anchor: string | null };

export type MatchSpan = { line: number; from: number; to: number };

/** A post of a thread as a log's card shows it (posts.rs): its markdown, and that as HTML. */
export interface ThreadPost {
  mine: boolean;
  at: string;
  text: string;
  html: string;
}

/** A week, for its plan's page (`plan_week`). Dates are `YYYY-MM-DD`. */
export type PlanWeek = {
  /** The week's first day, which names its plan. */
  week: string;
  /** "Dec 27 – Jan 2", with the year when it isn't today's. */
  title: string;
  /** The first days of the week before and the week after. */
  before: string;
  after: string;
  /** The week today is in, by its first day, and today. */
  this_week: string;
  today: string;
};

export const api = {
  /** Import a folder… (desktop): the folder picked becomes a journal (an id and a name), opened; null if cancelled. Rejects with `copy` for a second folder of a journal here. */
  pickJournal: () => invoke<JournalInfo | null>("pick_journal"),
  restoreJournal: () => invoke<JournalInfo | null>("restore_journal"),
  /** Full path of the folder offered on first launch (`~/My Journal`). */
  defaultJournal: () => invoke<string>("default_journal"),
  /** Opens the default journal, creating its folder if it doesn't exist. */
  createDefaultJournal: () => invoke<JournalInfo>("create_default_journal"),
  /** Makes a journal called `name` in ~/Journals, with an id; its folder, not yet opened. */
  createJournal: (name: string) => invoke<string>("create_journal", { name }),
  today: () => invoke<string>("today"),
  /** The days, newest first; read for their previews are those the list shows, and those of `months` (`YYYY-MM`). */
  listDays: (latest: number, months: string[] = []) => invoke<Day[]>("list_days", { latest, months }),
  readDay: (date: string) => invoke<OpenedDay>("read_day", { date }),
  /**
   * The changes that take `theirs` (the open day as now on disk) into the
   * editor's `ours`, both changed from `base`, the text last saved or loaded.
   * Texts with `\n` line breaks.
   */
  takeIn: (date: string, base: string, ours: string, theirs: string, list: string | null = null, memory: string | null = null, note: string | null = null) =>
    invoke<TextChange[]>("take_in", { date, list, memory, note, base, ours, theirs }),
  /** The notes, by name (topics epic). */
  notes: () => invoke<Note[]>("notes"),
  /** The Notes pane's Recent list: the notes by what last changed what they know, the latest first. */
  recentNotes: () => invoke<RecentNote[]>("recent_notes"),
  /** A note's Sources and Linked from, from the link index (epic links, LINK-6). */
  noteLinks: (name: string) => invoke<NoteLinks>("note_links", { name }),
  /** The articles kept in the journal: the ones waiting to be read, then the ones read (docs/epics/reader.md). */
  articles: () => invoke<Article[]>("articles"),
  /** Each kept address's key (`addressKey`) and its article's name. */
  keptArticles: () => invoke<Record<string, string>>("kept_articles"),
  /** The kept articles whose page is opened on the web, not the copy: their names. */
  webArticles: () => invoke<string[]>("web_articles"),
  /** The keys of the pages judged readable while the agent read them, not kept yet: kept when opened. */
  readablePages: () => invoke<string[]>("readable_pages"),
  /** An article, to read. */
  readArticle: (name: string) => invoke<ArticlePage>("read_article", { name }),
  /** The notes and days that link an article's page. */
  articleLinks: (name: string) => invoke<LinkFrom[]>("article_links", { name }),
  /** Marks an article read today, or waiting again. */
  setArticleRead: (name: string, read: boolean) => invoke<void>("set_article_read", { name, read }),
  /** Posts a quoted passage (the quote, its link under it) on today, in its file: the day and the time of the entry it is in. */
  postQuote: (text: string) => invoke<{ date: string; time: string }>("post_quote", { text }),
  /** Deletes an article: the copy only. */
  deleteArticle: (name: string) => invoke<void>("delete_article", { name }),
  /** Whether a web address is never read here, by the address alone. */
  neverReadHere: (link: string) => invoke<boolean>("never_read_here", { link }),
  /** Has the pod keep the page at `url` as an article and brings it here: its name, or why it can't be read here. */
  keepArticle: (url: string) => invoke<{ name?: string; why?: string }>("keep_article", { url }),
  /** Keeps a proposed log, on the pod: the log goes into the note's New with its line. */
  noteKeep: (note: string, thread: string) => invoke<boolean>("note_keep", { note, thread }),
  /** Drops a proposed log, on the pod: a wrong match. */
  noteDrop: (note: string, thread: string) => invoke<boolean>("note_drop", { note, thread }),
  /** Makes a note titled `title` (TC-4: a note starts with its name); its name. */
  createNote: (title: string) => invoke<string>("create_note", { title }),
  /** A note's document (without its front matter) and its fields. */
  readNote: (name: string) => invoke<NotePage>("read_note", { name }),
  /** Writes a note's document, its front matter kept; as `writeDay` writes a day. */
  writeNote: (name: string, content: string, seenMtime: number | null, force: boolean) =>
    invoke<number | null>("write_note", { name, content, seenMtime, force }),
  /** The indexes and Unsorted, for the Notes pane (note indexes). */
  notesPane: () => invoke<NotesPane>("notes_pane"),
  /** Makes an index titled `title`, linked at the end of index `within`; its name. */
  createIndex: (title: string, within: string) => invoke<string>("create_index", { title, within }),
  /** Links `name` (a note, an index) at the end of index `index`, or (`filed` false) takes its link out; whether anything changed. */
  fileInIndex: (index: string, name: string, filed: boolean) => invoke<boolean>("file_in_index", { index, name, filed }),
  /** Moves a row of index `index` to place `to` (from 0) among the rows shown, where it was dropped. */
  moveInIndex: (index: string, name: string, to: number) => invoke<void>("move_in_index", { index, name, to }),
  /** Deletes an index into the journal's trash; what was only in it shows in Unsorted. */
  deleteIndex: (name: string) => invoke<void>("delete_index", { name }),
  /** Sets a note's `title`, `summary` (mine; the agent's next one starts from it), `status` (active, archived) or `color`. */
  setNoteField: (name: string, key: "title" | "summary" | "status" | "color", value: string) => invoke<void>("set_note_field", { name, key, value }),
  /** Deletes an archived note into the journal's trash, `.todayd/trash/notes/` (WF-2). */
  deleteNote: (name: string) => invoke<void>("delete_note", { name }),
  /** The agent folds a note's New into its document (TOP-4, on the pod); how many logs went in. */
  /** `note`: how I want this merge done, this once (TOP-10). */
  noteMerge: (name: string, how: MergeHow = {}) =>
    invoke<{ merged: number; left_out: number; logs?: string[] }>("note_merge", { name, note: how.note?.trim() || null, only: how.only ?? null, notes: how.notes ?? null }),
  /** How the pod's agent would fold each log waiting in a note's New into it (the hint on its card). */
  notePlans: (name: string) => invoke<NotePlans>("note_plans", { name }),
  noteHistory: (name: string) => invoke<NoteHistory>("note_history", { name }),
  noteVersion: (name: string, rev: number) => invoke<NoteVersion>("note_version", { name, rev }),
  /** What changed a note's document, and from where, the newest first (the pod's record; docs/epics/note-threads.md). */
  /** The thread of a log (`2026-11-08.md#12:40`) as messages, for its card in a note's New; empty when it is gone. */
  noteLog: (target: string) => invoke<ThreadPost[]>("note_log", { target }),
  /** Marks a log the last merge left out to merge anyway. */
  forceNoteLog: (name: string, target: string) => invoke<boolean>("force_note_log", { name, target }),
  /** The note's last merge, while Undo would still put it back (the pod's word): `at` in seconds, `merged` null when not kept. */
  noteLastMerge: (name: string) => invoke<{ at: number; merged: number | null; took_out: boolean } | null>("note_last_merge", { name }),
  /** Puts back a note's document from before its last merge. */
  noteUndo: (name: string) => invoke<void>("note_undo", { name }),
  /** What changed in the note's document since this device last showed it: 1-based line ranges (TOP-10). */
  noteChanges: (name: string) => invoke<[number, number][]>("note_changes", { name }),
  /** The note's document as it is now has been shown on this device. */
  noteSeen: (name: string) => invoke<void>("note_seen", { name }),
  /** The entries of `date` in a note (TOP-2): creation time, note and colour. */
  noteDots: (date: string) => invoke<{ created: string; note: string; title: string; color: string | null }[]>("note_dots", { date }),
  /** Puts a day's log (`2026-11-08.md#12:40`) in a note's New; `false` if it is there already. */
  addToNote: (name: string, label: string, target: string) => invoke<boolean>("add_to_note", { name, label, target }),
  /** Takes a log out of a note (TOP-3): New and the document's links. */
  dismissFromNote: (name: string, target: string) => invoke<boolean>("dismiss_from_note", { name, target }),
  /** Skips an update to a merged log: out of New, still a source. */
  skipNoteUpdate: (name: string, target: string) => invoke<boolean>("skip_note_update", { name, target }),
  /** Takes a log out of a note on the pod, what was merged from it too (Undo as a merge). */
  noteTakeOut: (name: string, target: string) => invoke<boolean>("note_take_out", { name, target }),
  /** Routes a log's thread now: the agent puts it in the notes it fits (on the pod). */
  noteRoute: (target: string) => invoke<NoteRouted>("note_route", { target }),
  /** The agent's name for a note starting from `words` (a log). Fails off a pod or without an agent. */
  noteCheck: (words: string) => invoke<NoteCheck>("note_check", { words }),
  /** The skills of the open journal, built in and my own (`mine`), for settings' list. */
  journalSkills: () => invoke<{ name: string; title: string; mine: boolean }[]>("journal_skills"),
  /** Why the agent can't use the skill `name` as written, in words, or `null`. */
  skillProblem: (name: string, content: string) => invoke<string | null>("skill_problem", { name, content }),
  /** The built-in skill's text as shipped with the app; `null` for a skill of mine alone. */
  builtInSkill: (name: string) => invoke<string | null>("built_in_skill", { name }),
  /** Takes my copy of a built-in skill out (to the journal's trash), so the built-in one is used again. */
  useBuiltInSkill: (name: string) => invoke<void>("use_built_in_skill", { name }),
  /** How full the memory file `name` is with `content` (`memory::Room`); `null` for one with no limit, or a skill. */
  memoryRoom: (name: string, content: string) => invoke<MemoryRoom | null>("memory_room", { name, content }),
  /** The week `date` is in (this week, with none), for its plan's page (plan.ts). */
  planWeek: (date?: string) => invoke<PlanWeek>("plan_week", { date: date ?? null }),
  /** The agent's memory file `name` (one of `MEMORY_FILES`), a skill (`skillFile`) or a week's plan (`planFile`); empty if it has none yet. */
  readMemory: (name: string) => invoke<FileText>("read_memory", { name }),
  /** Writes a memory file, as `writeDay` writes a day. */
  writeMemory: (name: string, content: string, seenMtime: number | null, force: boolean) =>
    invoke<number | null>("write_memory", { name, content, seenMtime, force }),
  /** The reminder lists, the default one first; made if there is none. */
  reminderLists: () => invoke<ReminderList[]>("reminder_lists"),
  readList: (name: string) => invoke<FileText>("read_list", { name }),
  /** Writes a reminder list, as `writeDay` writes a day. */
  writeList: (name: string, content: string, seenMtime: number | null, force: boolean) =>
    invoke<number | null>("write_list", { name, content, seenMtime, force }),
  /** The changes that put a list's reminders in order: open by time, then the completed. */
  tidyList: (text: string) => invoke<TextChange[]>("tidy_list", { text }),
  /** A list's reminders for the Reminders view, in groups. */
  reminderRows: (name: string) => invoke<ReminderRow[]>("reminder_rows", { name }),
  /** The time chip's quick choices now. */
  reminderTimes: () => invoke<QuickTime[]>("reminder_times"),
  /** A time (`YYYY-MM-DD HH:MM`) in the chip's words now: `Wed 25 Nov 15:00`. */
  reminderLabel: (when: string) => invoke<string>("reminder_label", { when }),
  /** Adds a reminder (`when` null: tomorrow 9:00); the list's rows after. */
  reminderAdd: (name: string, text: string, when: string | null, repeat: string | null = null) =>
    invoke<ReminderRow[]>("reminder_add", { name, text, when, repeat }),
  /** Edits the reminder with this line; the rows after. `kind: "gone"` if it changed meanwhile. */
  reminderEdit: (name: string, line: string, edit: ReminderEdit) => invoke<ReminderRow[]>("reminder_edit", { name, line, edit }),
  reminderClearCompleted: (name: string) => invoke<ReminderRow[]>("reminder_clear_completed", { name }),
  /** The entry a reminder's link points at (`2026-11-06.md#09:12`), for its preview; `null` if not a day link. */
  linkPreview: (target: string) => invoke<LinkPreview | null>("link_preview", { target }),
  /** The changes that take a list's completed reminders out (Clear completed). */
  clearCompletedList: (text: string) => invoke<TextChange[]>("clear_completed_list", { text }),
  /** Conflicts waiting for the day `date`, oldest first. */
  dayConflicts: (date: string) => invoke<PendingConflict[]>("day_conflicts", { date }),
  /** Takes a conflict out of its file, after the editor accepted it or on reject. */
  resolveConflict: (path: string, conflict: Conflict) => invoke<void>("resolve_conflict", { path, conflict }),
  /**
   * Tells Rust which day the editor shows (`null`: none), before reading it.
   * Tool results for that day come to the editor as events; for other days
   * Rust writes them into the file itself.
   */
  setOpenDay: (date: string | null) => invoke<void>("set_open_day", { date }),
  /**
   * Opens today, creating its file from the active template if it has none; sections then fill through `section-run`
   * events. A journal with a pod has it made there: waited for `waitMs` at most, then answered as it is, `coming`.
   */
  startDay: (date: string, waitMs: number) => invoke<OpenedDay>("start_day", { date, waitMs }),
  /** Adds the active template's sections to today, which has a file but none; resolves with the day as written. */
  addSections: (date: string) => invoke<OpenedDay>("add_sections", { date }),
  /** Runs a section's tool again (today only); resolves with the run's id. */
  refreshSection: (date: string, sectionId: string) => invoke<number>("refresh_section", { date, sectionId }),
  /** Whether today's sections differ in layout from the active template (after it was edited). */
  templateDiffers: (date: string) => invoke<boolean>("template_differs", { date }),
  /**
   * Gives today the active template's layout: kept sections keep their
   * content, new ones fill through `section-run` events, removed ones go.
   * Today must not be open in the editor.
   */
  applyTemplate: (date: string) => invoke<OpenedDay>("apply_template", { date }),
  /** Runs again today's sections left `pending` by an earlier session. */
  runPending: (date: string) => invoke<void>("run_pending", { date }),
  /**
   * `seenMtime` is the mtime from the last read or write (`null`: no file).
   * Rejects with `kind: "conflict"` if the file changed since, unless `force`.
   * Resolves with the new mtime, or `null` if there was nothing to create.
   */
  writeDay: (date: string, content: string, seenMtime: number | null, force: boolean) =>
    invoke<number | null>("write_day", { date, content, seenMtime, force }),
  /** Copies image files (a drop) into the day's attachments. */
  addImageFiles: (date: string, paths: string[]) => invoke<Added>("add_image_files", { date, paths }),
  /** Keeps one image given as base64 (Android's picker and camera give no path). */
  addImageData: (date: string, name: string, data: string) => invoke<Attachment>("add_image_data", { date, name, data }),
  /**
   * Adds files (a drop) to a day: an image into its attachments, any other
   * file to the pod as a file for the agent (uploads.ts), its `markdown`
   * the line that names it. Each file not added is refused with its reason.
   */
  addFiles: (date: string, paths: string[]) => invoke<Added>("add_files", { date, paths }),
  /** Opens the native file picker and adds the chosen files as `addFiles` does; empty if cancelled. */
  pickFiles: (date: string) => invoke<Added>("pick_files", { date }),
  /** Keeps one file given as base64 (Android's picker gives no path): an image in the journal, another file on the pod. */
  addFileData: (date: string, name: string, data: string) => invoke<Attachment>("add_file_data", { date, name, data }),
  /** The ids of the files for the agent the pod keeps. */
  uploadIds: () => invoke<string[]>("upload_ids"),
  /** Deletes a file for the agent on the pod. */
  removeUpload: (id: string) => invoke<void>("remove_upload", { id }),
  /** Opens the native file picker for images and adds the chosen files; empty if cancelled. */
  pickImages: (date: string) => invoke<Added>("pick_images", { date }),
  /**
   * Keeps the image on the clipboard as `pasted-HHMM.png` in the day's
   * attachments; `null` if the clipboard holds no image. Rust reads the
   * clipboard: WebKitGTK doesn't pass clipboard images to the page.
   */
  pasteImage: (date: string) => invoke<Attachment | null>("paste_image", { date }),
  /** For each link path (relative to the journal, decoded), whether the image exists. */
  imagesExist: (paths: string[]) => invoke<boolean[]>("images_exist", { paths }),
  getSettings: () => invoke<Settings>("get_settings"),
  /** Changes one setting; resolves with all settings as they now are. */
  /** Where the app is with its own update (update.rs); each change comes by `onUpdate` too. */
  updateStatus: () => invoke<UpdateStatus>("update_status"),
  /** Looks for a newer release now. */
  updateCheck: () => invoke<UpdateStatus>("update_check"),
  /** Downloads and installs the release found; the app runs on as it is until `updateRestart`. */
  updateInstall: () => invoke<UpdateStatus>("update_install"),
  updateRestart: () => invoke<void>("update_restart"),
  /** Opens the found release's page in the browser. */
  updateNotes: () => invoke<void>("update_notes"),
  /** The page's background and the app's theme, for the room an iPhone's bars stand in (`ios.rs`). */
  /** The room under the page by an iPhone's home bar, and beside it; null: as the room above the page. */
  setFoot: (color: string | null) => invoke<void>("set_foot", { color }),
  setBars: (color: string, theme: Prefs["theme"]) => invoke<void>("set_bars", { color, theme }),
  getPrefs: () => invoke<Prefs>("get_prefs"),
  /** Changes one preference; resolves with all of them as they now are. */
  setPref: <K extends keyof Prefs>(key: K, value: Prefs[K]) => invoke<Prefs>("set_pref", { key, value }),
  /** Sets the city whose weather Today shows, looked up by its name; empty for none. Rejects, changing nothing, when no city has the name. */
  setCity: (city: string) => invoke<Prefs>("set_city", { city }),
  /** The weather now in the city set; null with none, or while it isn't known. */
  weather: () => invoke<Weather | null>("weather"),
  /** Opens the right-click menu of an image at `x`, `y` in the page; the chosen item comes back as an `image-menu` event (viewer.ts). */
  /** Tells Rust the language the page draws in, for what Rust words: a day's title. */
  setLanguage: (language: string) => invoke<void>("set_language", { language }),
  showImageMenu: (x: number, y: number) => invoke<void>("show_image_menu", { x, y, language: currentLanguage() }),
  /** Asks where, then saves a copy of the journal's image at `path` there; `false` if cancelled. */
  saveImageCopy: (path: string) => invoke<boolean>("save_image_copy", { path }),
  /** Puts the journal's image at `path` on the clipboard. */
  copyImage: (path: string) => invoke<void>("copy_image", { path }),
  /** For each word, whether it is spelled correctly (English). */
  checkSpelling: (words: string[]) => invoke<boolean[]>("check_spelling", { words }),
  /** Corrections for each word, best first. */
  suggestSpelling: (words: string[]) => invoke<string[][]>("suggest_spelling", { words }),
  /** Opens a web or mail link from a note in the default browser. */
  openLink: (link: string) => invoke<void>("open_link", { link }),
  /** The day, entry or section a link points at in the journal (`2026-10-12.md#09:12`), or `null`. */
  dayLink: (target: string) => invoke<DayLink | null>("day_link", { target }),
  /** The open journal's reminders that came due within the last hour (the desktop's pop-up). */
  remindersJustDue: () => invoke<JustDue[]>("reminders_just_due"),
  /** Makes the phone's scheduled notifications match the reminder lists (notifications.rs). */
  reconcileNotifications: () => invoke<void>("reconcile_notifications"),
  /** The reminder notification tapped last, once (the phone; notifications.rs). */
  takeNotificationTap: () => invoke<NotificationTap | null>("take_notification_tap"),
  /** What another app shared to Todayd, waiting for the page (share.rs); taken once. */
  takeShare: () => invoke<{ text?: string | null; subject?: string | null; files: string[] } | null>("take_share"),
  /** Keeps a share's images in the attachments of `date`. */
  addSharedFiles: (date: string, files: string[]) => invoke<Added>("add_shared_files", { date, files }),
  /** The line (1-based) of the entry or section `anchor` names in a day's text, or `null`. */
  locateAnchor: (text: string, anchor: string) => invoke<number | null>("locate_anchor", { text, anchor }),
  /** The link to the post whose marker is at `line` (1-based) in `date`'s text: its target and words (Copy link). */
  postLink: (date: string, text: string, line: number) => invoke<{ target: string; words: string } | null>("post_link", { date, text, line }),
  /** Settings for the tools the active template names; secrets are only counted. */
  toolSettings: () => invoke<ToolGroup[]>("tool_settings"),
  /**
   * Changes one tool setting: a list as text, one item per line; `null` or
   * a blank list removes it. Rejects with `kind: "invalid"` and a message if
   * the value doesn't fit. Resolves with the tool settings as they now are.
   */
  setToolSetting: (tool: string, key: string, value: string | boolean | number | null) =>
    invoke<ToolGroup[]>("set_tool_setting", { tool, key, value }),
  /** Reads `.todayd/templates/<name>.md` for the editor. */
  readTemplate: (name: string) => invoke<FileText>("read_template", { name }),
  /** Saves a colour picked on today's section bar into the active template too. */
  setTemplateColor: (sectionId: string, color: string) => invoke<void>("set_template_color", { sectionId, color }),
  /** Every problem in a template's text, by line; checked before each save. */
  checkTemplate: (content: string) => invoke<TemplateProblem[]>("check_template", { content }),
  /** Saves a template from the editor; same conflict rules as `writeDay`. Check it first. */
  writeTemplate: (name: string, content: string, seenMtime: number | null, force: boolean) =>
    invoke<number | null>("write_template", { name, content, seenMtime, force }),
  /**
   * Creates the template `name` as a copy of `from` (the starter's text if
   * `null`). Rejects with `kind: "invalid"` if the name is taken or not
   * `[a-z0-9-]+`.
   */
  createTemplate: (name: string, from: string | null) => invoke<void>("create_template", { name, from }),
  /** Shows `.todayd/templates` in the file manager. */
  openTemplatesFolder: () => invoke<void>("open_templates_folder"),
  /** What a template can name, tools then skills, for the template editor's labels. */
  runnableNames: () => invoke<RunnableName[]>("runnable_names"),
  /** Whether the open journal is connected to a pod, and its last sync. */
  podStatus: () => invoke<PodStatus>("pod_status"),
  /** How full this device's pod is; `null` for a pod with no limit, or one that hasn't counted yet. */
  podRoom: () => invoke<PodRoom | null>("pod_room"),
  /**
   * Put on the pod (pods-and-journals, PJ-1 and PJ-8): puts the open journal
   * on this device's pod; with an address and a code, pairs first (a journal
   * whose access was removed). The pod makes it or has it (merged by the
   * first sync); a name the pod has for another journal renames this one.
   * Rejects with `bad_code`, `offline`, `not_connected` (no pod) or
   * `invalid`. Flush the open day first.
   */
  podConnect: (pair?: { address: string; code: string; device: string }) =>
    invoke<PodStatus>("pod_connect", { address: null, code: null, device: null, ...pair }),
  /** Syncs now; a pod that can't be reached resolves with `last.error`. Flush the open day first. */
  podSync: () => invoke<PodStatus>("pod_sync"),
  /** Starts the open journal's live sync if it has a pod (each sync then sends `pod-synced`). */
  podStart: () => invoke<PodStatus>("pod_start"),
  /** I am at this computer (real input, `present.ts`): keeps a private pod's session. */
  podPresent: () => invoke<void>("pod_present"),
  /** Whether the day is as this computer last synced it with the pod; `null` without a pod. */
  daySynced: (date: string) => invoke<boolean | null>("day_synced", { date }),
  /**
   * The best `limit` results with every word of `query`; the last word also
   * matches as the start of a word unless the query ends in a space. With
   * `dates`, a time said in it (`last march`) limits the results to its days.
   */
  search: (query: string, dates: boolean, limit: number, only: SearchOnly | null = null) => invoke<SearchResults>("search", { query, dates, limit, only }),
  /**
   * `search` mixed with search by meaning, through the pod's model
   * (docs/epics/done/search-by-meaning.md); `meaning` false when it couldn't be
   * (no pod, no model, offline): then the results are words only.
   */
  searchMeaning: (query: string, dates: boolean, limit: number, only: SearchOnly | null = null) =>
    invoke<SearchResults & { meaning: boolean }>("search_meaning", { query, dates, limit, only }),
  /**
   * The answer to `query`, read by the pod's conversation model from the
   * results shown (docs/epics/search-answers.md, ASK-4): markdown with links
   * to the logs and notes it was read from. `null` when they don't answer it;
   * rejects with why when it can't be asked (no pod, offline, no credits),
   * which the page says in the answer's place.
   */
  searchAnswer: (query: string, shown: SearchShown[]) => invoke<string | null>("search_answer", { query, shown }),
  /**
   * The words I am likely to type next, for the search box's text so far: my own, those that go with the
   * words already typed first, then those searched before; after a space, before any letter, only the
   * first kind. Suggested under the box, no search run.
   */
  searchHints: (typed: string) => invoke<string[]>("search_hints", { typed }),
  /** This computer's recent searches, the newest first (across journals, not synced). */
  recentSearches: () => invoke<string[]>("recent_searches"),
  /** Remembers a search a result was opened from; resolves with all the recent searches. */
  recordSearch: (query: string) => invoke<string[]>("record_search", { query }),
  /** Forgets one recent search; resolves with those left. */
  forgetSearch: (query: string) => invoke<string[]>("forget_search", { query }),
  /** Forgets all the recent searches. */
  clearSearches: () => invoke<void>("clear_searches"),
  /** Whether the open journal's search index is built; false while it is built for the first time. */
  searchReady: () => invoke<boolean>("search_ready"),
  /** The days a typed date names (`mar 14`, `last friday`, `2025-03`), when all of `text` is one; dates as `YYYY-MM-DD`. */
  readDate: (text: string) => invoke<{ from: string; to: string } | null>("read_date", { text }),
  /** Where a result is in its day's text as the editor has it, and its matches there; `null` if it is gone. */
  /** Where `query` matches in `text`, a note's document opened from search (TOP-7). */
  searchSpans: (text: string, query: string) => invoke<MatchSpan[]>("search_spans", { text, query }),
  searchLocate: (text: string, kind: SearchResult["kind"], ordinal: number, query: string) =>
    invoke<{ line: number; matches: MatchSpan[] } | null>("search_locate", { text, kind, ordinal, query }),
  /** Ticks a journal of this device's pod (PJ-9): its copy brought here and kept in step; the app stays on the open journal. */
  podTick: (id: string, name: string) => invoke<void>("pod_tick", { id, name }),
  /**
   * Unticks the pod journal at `path`: a last sync, then its folder deleted
   * once the pod has all of it; rejects with why otherwise (`offline`;
   * `not_on_pod`, files the pod hasn't got, their count first), nothing
   * deleted. `leftovers`: what to do with those files, moved to a folder
   * beside the journals or deleted with it. Resolves with whether it was
   * the open journal, which is closed, and where the files went. Flush the
   * open day first.
   */
  podUntick: (path: string, leftovers?: "move" | "delete") =>
    invoke<{ open: boolean; moved_to: string | null }>("pod_untick", { path, leftovers: leftovers ?? null }),
  /** The open journal's files that never sync: they stay on this device only. */
  podNeverSync: () => invoke<string[]>("pod_never_sync"),
  /** Opens a journal's folder (or the one its files were moved out to) in the file manager. */
  podShowFolder: (path: string) => invoke<void>("pod_show_folder", { path }),
  /** Make a local copy… of the pod journal at `path`: a new local journal, new id, named "<name> - copy"; its folder and name. */
  podLocalCopy: (path: string) => invoke<{ path: string; name: string }>("pod_local_copy", { path }),
  /** Removes this device's pod, once no journal is on it (each unticked first). */
  podLeave: () => invoke<void>("pod_leave"),
  /** The journals being brought to this phone, or here and not yet opened (arrivals.rs). */
  arrivals: () => invoke<Arrivals>("arrivals"),
  /** Not now, of one that is here. */
  arrivalLetBe: (id: string) => invoke<Arrivals>("arrival_let_be", { id }),
  /** The line on how to switch journals was put away: it is said once. */
  switchHintSaid: () => invoke<void>("switch_hint_said"),
  /** How much a journal of this device's pod holds: its files and their bytes (asked before it is ticked). */
  podJournalSize: (id: string) => invoke<{ files: number; bytes: number }>("pod_journal_size", { id }),
  /** Whether this device is working on the open journal now (its photos still coming). */
  podBusy: () => invoke<boolean>("pod_busy"),
  /** What this device is doing with its pod's journals now, by id ("bringing it here…"). */
  podWork: () => invoke<Record<string, string>>("pod_work"),
  /**
   * Makes the pod at `address` this device's, paired with a pairing code (or
   * a `tdp_` token), known there as `device`. Rejects with `on_pod` (another
   * pod has journals of this device on it), `bad_code`, `too_many`,
   * `offline` or `invalid`.
   */
  podPair: (address: string, code: string, device: string) => invoke<DevicePod>("pod_pair", { address, code, device }),
  /**
   * Load from a file… (desktop, a quick way in): a JSON file picked is an invitation to a pod of either kind
   * ({"version", "pod", "join"}: docs/areas/pod-manifest.md), and its pod becomes this computer's.
   * Only with no pod. False if nothing was picked.
   */
  podLoadFile: () => invoke<boolean>("pod_load_file"),
  /** The folders no journal uses under the journals' folder (a phone's: none reaches them), and their bytes. */
  leftoverFolders: () => invoke<{ folders: string[]; bytes: number }>("leftover_folders"),
  /** Deletes those folders, for good (asked first); how many went. */
  deleteLeftoverFolders: () => invoke<number>("delete_leftover_folders"),
  /** This device's pod; null before it has one. */
  podDevice: () => invoke<DevicePod | null>("pod_device"),
  /** This computer's private pod and what it keeps of its password; null unless this device's pod is a private one. */
  privatePodStatus: () => invoke<PrivatePodStatus | null>("private_pod_status"),
  /** A new password, as a password manager makes them. */
  privatePodNewPassword: () => invoke<string>("private_pod_new_password"),
  /** Why a password of my own isn't taken; empty if it is (breach check included). */
  privatePodCheckPassword: (password: string) => invoke<string[]>("private_pod_check_password", { password }),
  /** Sets up, sets or replaces the private pod's password, confirmed from my manager; the keyring's generation. */
  privatePodSetPassword: (password: string, current?: string) =>
    invoke<number>("private_pod_set_password", { password, current: current ?? null }),
  /** Whether the private pod can be reached now (asked before a password is set over the key or replaced). */
  privatePodReach: () => invoke<void>("private_pod_reach"),
  /** Whether a password is the one this computer keeps (asked before replacing it). */
  privatePodIsCurrent: (password: string) => invoke<boolean>("private_pod_is_current", { password }),
  /** The private pod's password, typed: kept if the pod takes it. */
  privatePodUsePassword: (password: string) => invoke<void>("private_pod_use_password", { password }),
  /** Join with an invitation…: the account made at the hosted service from the code and the password, then its pod opened. */
  /** Whether an invitation's code would make a pod now; false when the service can't check one yet. */
  privatePodCheckCode: (code: string) => invoke<boolean>("private_pod_check_code", { code }),
  privatePodJoin: (code: string, password: string) => invoke<Joined>("private_pod_join", { code, password }),
  /** Copy a report: the build, the device, the pod's name and where the sync stands, as text; nothing of the journal. */
  report: () => invoke<string>("report"),
  /** A hosted pod in use on another device becomes this one's: its name and its password, typed. Refused in words, nothing kept. */
  privatePodEnter: (name: string, password: string) => invoke<void>("private_pod_enter", { name, password }),
  /** Whether the private pod has a password already (asked of the pod): entered then, and made for a pod with none. */
  privatePodHasPassword: () => invoke<boolean>("private_pod_has_password"),
  /** Add a device…: this device's pod's code for another device, as an SVG QR code; an ordinary pod's with its pairing code as text too. */
  podDeviceCode: () => invoke<DeviceCode>("pod_device_code"),
  /** What a scanned code is for, before anything is changed for it; refused if this device can't take it. */
  podCheckCode: (code: string) => invoke<CodeFor>("pod_check_code", { code }),
  /** A scanned code taken, of either kind of pod: this device is on that pod after. */
  podTakeCode: (code: string) => invoke<void>("pod_take_code", { code }),
  /** Scans a code with the phone's camera; null if I backed out. */
  privatePodScan: () => invoke<string | null>("private_pod_scan"),
  /** This computer's name, offered as its name on the pod. */
  deviceName: () => invoke<string>("device_name"),
  /** The journals on this device's pod; `here` marks the open folder's. */
  podJournals: () => invoke<PodJournal[]>("pod_journals"),
  /**
   * Makes the journal kept in the git repo at `url` on this device's pod, or
   * answers with the key to add there first. Rejects with `storage` and why
   * for a repo holding no journal, or one the pod has.
   */
  podRestore: (url: string) => invoke<PodRestore>("pod_restore", { url }),
  /** Opens a pod's journal here: its folder if this device has one (put on the pod if it wasn't), else a new one in ~/Journals, connected and synced. */
  podOpenJournal: (journal: { id: string; name: string }) => invoke<JournalInfo>("pod_open_journal", { id: journal.id, name: journal.name }),
  /** The open journal's Gmail on its pod. Rejects with `not_connected` without a pod, or when the pod can't be reached. */
  mailStatus: () => invoke<MailInfo>("mail_status"),
  /**
   * Has the pod sign in to Gmail with an app password and keep the account;
   * without `password` the saved one stays. Rejects with `mail` and why
   * (Google refused it, no such label).
   */
  mailConnect: (address: string, password: string | null, mailbox: string | null) => invoke<MailInfo>("mail_connect", { address, password, mailbox }),
  /** Has the pod forget the account and its password. */
  mailDisconnect: () => invoke<MailInfo>("mail_disconnect"),
  /** Where the open journal's pod keeps it besides itself. Rejects without a pod, or when it can't be reached. */
  storageStatus: () => invoke<StorageInfo>("storage_status"),
  /**
   * Asks the pod to keep the open journal in a git repo too (`github.com/me/journal`,
   * an https or SSH address); resolves with the deploy key to add there. Rejects
   * with `storage` and a reason for an address that isn't a repo's.
   */
  storageConnect: (url: string) => invoke<StorageInfo>("storage_connect", { url }),
  /** Asks the pod to check it can read and push to the repo; rejects with `storage` and why. */
  storageCheck: () => invoke<StorageInfo>("storage_check"),
  /**
   * Has the pod bring the repo to the journal as it is now, in one commit, on
   * a pod that only exports; resolves when the pod is done. Rejects with
   * `storage` and why.
   */
  storageExport: () => invoke<StorageInfo>("storage_export"),
  /** Stops keeping the journal there; the repo keeps what it has. */
  storageDisconnect: () => invoke<StorageInfo>("storage_disconnect"),
  /** The open journal's pod's agent. Rejects with `not_connected` for a journal with no pod. */
  agentStatus: () => invoke<AgentInfo>("agent_status"),
  /**
   * The agent of the open journal when it is a local one with a program picked on this computer
   * (docs/epics/local-agent.md): its id and name, as a pod's agent's; `null` for a pod's journal, or with none picked.
   */
  localAgent: () => invoke<LocalAgent | null>("local_agent"),
  /** This computer's local agent as settings shows it: the programs Todayd knows, the one picked, the name. */
  localAgentSettings: () => invoke<LocalAgentSettings>("local_agent_settings"),
  /** The offer of an agent for the open journal: `null` for a pod's, with a program picked, or with none found here. */
  localAgentOffer: () => invoke<LocalAgentOffer | null>("local_agent_offer"),
  /** "Not now": the offer isn't made by itself again on this computer. */
  localAgentOfferAnswered: () => invoke<void>("local_agent_offer_answered"),
  /** The × of the row over today: it is back after the next of its waits. */
  localAgentNudgeClosed: () => invoke<void>("local_agent_nudge_closed"),
  /** What that agent can do in a local journal, and the titles of what needs a pod (the words are Rust's). */
  localAgentAbilities: () => invoke<LocalAbilities>("local_agent_abilities"),
  /** Search by meaning in a local journal, on this computer: the switch and how far its download is (meaning.rs). */
  meaningSettings: () => invoke<MeaningSettings>("meaning_settings"),
  /** Turns it on or off. On, the model is downloaded and run only while a local journal is open. */
  meaningSet: (on: boolean) => invoke<MeaningSettings>("meaning_set", { on }),
  /** The line under a search's results while search by meaning isn't helping it in a local journal; `null` when there is nothing to say. */
  meaningNudge: () => invoke<MeaningNudge | null>("meaning_nudge"),
  /** Turns Python on or off for this computer's agent: it takes with the next thing asked. */
  localPythonSet: (on: boolean) => invoke<LocalAbilities>("local_python_set", { on }),
  /** Picks the program (`null`: none) and names the agent. */
  localAgentSet: (program: string | null, name: string, more?: { model?: string; effort?: string }) => invoke<LocalAgentSettings>("local_agent_set", { program, name, ...more }),
  /** Starts the picked program on each request of the day `date` that was sent. Nothing for a pod's journal. */
  localAsk: (date: string) => invoke<void>("local_ask", { date }),
  /** Names the agent, picks its model or sends its key to the pod; rejects with `agent` and why. */
  agentChange: (change: AgentChange) => invoke<AgentInfo>("agent_change", { change }),
  /** Has the pod call the agent's model once; how it went is in `check`. */
  agentCheck: () => invoke<AgentInfo>("agent_check"),
  /** What the agent's calls cost over the last `days` days (1: today), by feature, journal and item. */
  agentUsage: (days: number) => invoke<UsageReport>("agent_usage", { days }),
  /** The journal's workflows, for the workflows' view (WF-8). */
  workflows: () => invoke<Workflows>("workflows_list"),
  /** A button of the workflows' view: its word, taken by the pod's runner as a plan's post's. What the pod says. */
  workflowAct: (id: string, word: string) => invoke<string>("workflow_act", { id, word }),
  /** Asks the agent again in a thread whose answer failed (`ThreadAnswer`). */
  /** The requests to the agent `agent`, called `name`, in a day's text or a note's threads waiting for Send (send.ts), found by the core. */
  agentRequests: (text: string, agent: string, name: string) =>
    invoke<{ entry: number; created: string; post: number; asked: boolean }[]>("agent_requests", { text, agent, name }),
  /** Whose a note's line is on the pod (TC-9): `agent`, `mine`, or `none`. With `handBack`, a line of mine becomes the agent's to keep. */
  noteLine: (name: string, handBack = false) => invoke<string>("note_line", { name, handBack }),
  /** The names of the notes shared on the web, as the pod last said. */
  notesShared: () => invoke<string[]>("notes_shared"),
  /** Every note the journal shares, with its title and link: settings' list. */
  notesShares: () => invoke<ShareList>("notes_shares"),
  /** Whether the journal's pod shares notes, and this note's share. */
  noteShareState: (name: string) => invoke<ShareState>("note_share_state", { name }),
  /** Shares a note on the web by a link, with words above it on its page (empty for none). */
  noteShare: (name: string, description: string) => invoke<ShareState>("note_share", { name, description }),
  /** Changes the words above a shared note on its page. */
  noteShareDescribe: (name: string, description: string) => invoke<ShareState>("note_share_describe", { name, description }),
  /** Stops sharing a note: its link stops working. */
  noteShareStop: (name: string) => invoke<ShareState>("note_share_stop", { name }),
  /** Has the pod's agent write a note's summary again now (TC-8): `written`, `suggested`, `unchanged`, `waiting`, `busy` or `empty`. */
  noteSummary: (name: string) => invoke<string>("note_summary", { name }),
  /** A note's threads (docs/epics/note-threads.md), in the day log's format; empty if it has none yet. */
  readThreads: (name: string) => invoke<FileText>("read_threads", { name }),
  writeThreads: (name: string, content: string, seenMtime: number | null, force: boolean) => invoke<number | null>("write_threads", { name, content, seenMtime, force }),
  /** Stops an answer under way: nothing of it is written, and its request waits for Ask again, as before I sent it. */
  agentStop: (answer: ThreadAnswer) => invoke<void>("agent_stop", { date: answer.date, entry: answer.entry, created: answer.created }),
  agentAgain: (answer: ThreadAnswer) => invoke<void>("agent_again", { date: answer.date, entry: answer.entry, created: answer.created }),
  /** "Use Todayd's instead" on an answer whose own key failed (CRED-5): `provider` moved to Todayd's key, then asked again. */
  agentAgainOnTodayds: async (answer: ThreadAnswer, provider: string) => {
    await invoke<AgentInfo>("agent_change", { change: { key_sources: { [provider]: "todayd" } } });
    await invoke<void>("agent_again", { date: answer.date, entry: answer.entry, created: answer.created });
  },
  /** Add a device…: a pairing code from the open journal's own pod. */
  podPairingCode: () => invoke<PairingCode>("pod_pairing_code"),
  /** The journals this computer has opened, in the order first opened. */
  knownJournals: () => invoke<KnownJournal[]>("known_journals"),
  /** Opens a journal from `knownJournals`. */
  openKnownJournal: (path: string) => invoke<JournalInfo>("open_known_journal", { path }),
  /** Remove from this device (PJ-4): off the list and disconnected; its folder stays, and the pod keeps its copy. Whether it was the open one. */
  forgetJournal: (path: string) => invoke<boolean>("forget_journal", { path }),
  setSetting: <K extends "day_start" | "template" | "week_start" | "name" | "triggers" | "keep_prompts" | "day_summaries">(key: K, value: Settings[K]) =>
    invoke<Settings>("set_setting", { key, value }),
  /** The settings of a journal this device knows, by its folder: settings' Day shows one that isn't the open journal. */
  settingsAt: (path: string) => invoke<Settings>("settings_at", { path }),
  /** Changes one of them, at once. */
  setSettingAt: <K extends "day_start" | "template" | "week_start" | "day_summaries">(path: string, key: K, value: Settings[K]) =>
    invoke<Settings>("set_setting_at", { path, key, value }),
};

// Tool output (runner.rs) is listened to from app start, and the latest
// event of each section is kept: an error sent while today's file was being
// created, or a result that ended while the editor was switching days,
// still reaches the editor that opens the day later.
const latestRuns = new Map<string, SectionRun>();
const runListeners = new Set<(event: SectionRun) => void>();
void listen<SectionRun>("section-run", ({ payload }) => {
  const key = `${payload.date} ${payload.section_id}`;
  const previous = latestRuns.get(key);
  if (!previous || payload.run_id >= previous.run_id) latestRuns.set(key, payload);
  runListeners.forEach((listener) => listener(payload));
});

/** Calls `onEvent` with the latest event of each section of `date` so far, then with each new one, until the returned function is called. */
export function onSectionRun(date: string, onEvent: (event: SectionRun) => void): () => void {
  for (const event of latestRuns.values()) if (event.date === date) onEvent(event);
  const listener = (event: SectionRun) => {
    if (event.date === date) onEvent(event);
  };
  runListeners.add(listener);
  return () => runListeners.delete(listener);
}

// The agent's answers (AGT-3) are listened to from app start too, and those
// shown kept, so a day opened mid-answer shows it at once.
const shownAnswers = new Map<string, ThreadAnswer>();
const answerListeners = new Set<(answers: ThreadAnswer[], all: boolean) => void>();
const answerKey = (a: ThreadAnswer) => `${a.date} ${a.entry} ${a.created}`;
void listen<{ answers: ThreadAnswer[]; all: boolean }>("agent-answers", ({ payload }) => {
  if (payload.all) shownAnswers.clear();
  for (const answer of payload.answers) {
    if (answer.state === "writing" || answer.state === "failed") shownAnswers.set(answerKey(answer), answer);
    else shownAnswers.delete(answerKey(answer));
  }
  answerListeners.forEach((listener) => listener(payload.answers, payload.all));
});

/**
 * Calls `onAnswers` with the agent's answers shown for `date` so far (as
 * all of them), then with each change, until the returned function is
 * called. `all`: they replace those shown.
 */
export function onAgentAnswers(date: string, onAnswers: (answers: ThreadAnswer[], all: boolean) => void): () => void {
  onAnswers([...shownAnswers.values()].filter((a) => a.date === date), true);
  const listener = (answers: ThreadAnswer[], all: boolean) => {
    const ours = answers.filter((a) => a.date === date);
    if (ours.length || all) onAnswers(ours, all);
  };
  answerListeners.add(listener);
  return () => answerListeners.delete(listener);
}

/** This computer's private pod (private.rs): what it keeps of its password. */
export type PrivatePodStatus = {
  pod: string;
  address: string;
  password: boolean;
  key: boolean;
  generation: number;
  /** The pod refused the password kept here: replaced on another device, or wrong. */
  refused: boolean;
  /** A hosted pod's: its password can't be replaced yet (beta-accounts.md, Q2), so Replace… isn't offered. */
  hosted?: boolean;
};

/** What Join with an invitation… made (private.rs, `Joined`): the pod's name, and why it didn't open yet, if not. */
export type Joined = { pod: string; address: string; opened: boolean; why: string | null };

/**
 * This device's one pod (pod.rs, `DevicePod`; PJ-8): `name` a private pod's
 * own, else the host; `journals` how many of this device's are on it
 * (another pod can take its place only with none).
 */
/** `hosted`: at the hosted service, made by an invitation; settings shows nothing that only a pod I run myself needs. */
/** One thing a local journal's agent can do: what it is for, how it is done there, and the part that needs a pod. */
export type LocalAbility = { name: string; title: string; short: string; here: string; pod_only: string };
/** `python`: the one with a switch (`name` "python"); `unavailable` says why it can't run on this computer, when it can't. */
export type LocalAbilities = { works: LocalAbility[]; pod: string[]; python: { on: boolean; unavailable: string | null } };
/** Search by meaning on this computer: whether it can run here, the switch, and a line on how far it is (`failed`: on what went wrong). */
/** `action`: the words of the link to the switch in settings; empty where there is only to wait. */
export type MeaningNudge = { text: string; action: string };
export type MeaningSettings = { offered: boolean; on: boolean; line: string; failed: boolean };

export type DevicePod = { address: string; name: string; device: string; private: boolean; hosted?: boolean; insecure: boolean; journals: number };

/**
 * A journal on this device's pod: `here` it is the open folder's, `local`
 * this device has a folder for it, `ticked` that folder syncs with the pod
 * (PJ-9), at `path`.
 */
export type PodJournal = {
  id: string;
  name: string;
  here: boolean;
  local: boolean;
  ticked?: boolean;
  path?: string | null;
};

/** This device's pod's code for another device (`pod_device_code`): `code` and `minutes` for an ordinary pod's pairing code. */
export type DeviceCode = { svg: string; private: boolean; address: string; code: string | null; minutes: number | null };

/** What a scanned code is for (`pod_check_code`): the pod's name, and whether it is this device's own pod. */
export type CodeFor = { name: string; private: boolean; same: boolean; /** My own pod, with other images to trust. */ trusts: boolean };

/** A code another device pairs with, good for `minutes`. */
export type PairingCode = { code: string; minutes: number };

/** The open journal's link to its pod (`pod-link`, pod.rs): `connected` false when it has no pod. */
export type PodLink = {
  connected: boolean;
  online: boolean;
  /** Not online because there is no room to start a private pod just now: said as that, not as offline. */
  full?: boolean;
  /** Why it isn't online, when it is for more than being offline (pod.rs, `PodLink::why`): the footer says it. */
  why?: Away | null;
};

/** Why a pod is out of reach, beyond offline: no room, a password to type, the account suspended, a sandbox this device doesn't trust, this device's access removed. */
export type Away = "full" | "password" | "suspended" | "untrusted" | "removed";

/** Calls `onLink` whenever the open journal's link to its pod changes, until the returned promise's function is called. */
export function onPodLink(onLink: (link: PodLink) => void): Promise<() => void> {
  return listen<PodLink>("pod-link", ({ payload }) => onLink(payload));
}

/** Calls `onSync` after every sync with the pod, whoever started it, until the returned promise's function is called. */
/** The open journal's search index has finished building (`search-ready`). */
export function onSearchReady(onReady: () => void): Promise<() => void> {
  return listen("search-ready", () => onReady());
}

/** What this device is doing with its pod's journals, each time it changes (`pod-work`). */
export function onPodWork(onWork: (work: Record<string, string>) => void): Promise<() => void> {
  return listen<Record<string, string>>("pod-work", ({ payload }) => onWork(payload));
}

/** A journal is on its way from the pod, or has all its text here (`arrivals`). */
export function onArrivals(onChange: () => void): Promise<() => void> {
  return listen("arrivals", () => onChange());
}

/** Today's making is over (`OpenedDay.coming`): its file is there, unless nothing makes one. */
export function onDayMade(onMade: (date: string) => void): Promise<() => void> {
  return listen<string>("day-made", ({ payload }) => onMade(payload));
}

/**
 * Files of the open journal Rust wrote by itself, as a sync writes them: a reminder's entry on today
 * written when it came due (app-driven jobs, WAKE-7), by their paths in the journal.
 */
export function onWrittenHere(onWritten: (paths: string[]) => void): Promise<() => void> {
  return listen<string[]>("written-here", ({ payload }) => onWritten(payload));
}

export function onPodSynced(onSync: (status: PodStatus) => void): Promise<() => void> {
  return listen<PodStatus>("pod-synced", ({ payload }) => onSync(payload));
}


/** Where the app is with its own update (update.rs). `off`: this build doesn't update itself. `failed` with a `version` is an install that failed, without one a look. */
export type UpdateStatus = {
  /** The version running. */
  current: string;
  step: "off" | "idle" | "checking" | "up_to_date" | "available" | "updating" | "ready" | "failed";
  /** The newer version found. */
  version: string | null;
};

/** Calls `onStatus` each time search by meaning on this computer moves on (a download's progress, ready, failed), until the returned promise's function is called. */
export function onMeaningStatus(onStatus: (status: MeaningSettings) => void): Promise<() => void> {
  return listen<MeaningSettings>("meaning-status", ({ payload }) => onStatus(payload));
}

/** Calls `onStatus` each time the app's update moves on (`update`), until the returned promise's function is called. */
export function onUpdate(onStatus: (status: UpdateStatus) => void): Promise<() => void> {
  return listen<UpdateStatus>("update", ({ payload }) => onStatus(payload));
}
