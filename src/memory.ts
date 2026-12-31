import { asksFor, readableAt, readHere, sectionOf } from "./articles";
import { type Passage, splitPassage } from "./passage";
import { planOfFile } from "./plan";
import { locale, t } from "./i18n";

// The agent's memory files (docs/epics/done/memories.md): their names, and
// links to them (`memory/About%20me.md`), opened in the app (MEM-4).

/**
 * The agent's memory files (docs/epics/done/memories.md), in `memory/` of the
 * journal, as Rust's `memory::all` names them. Facts is the one not in
 * its prompt: what I had it memorize to look up later, found by search.
 */
export const FACTS_FILE = "Facts";
export const MEMORY_FILES = ["About me", "Memories", FACTS_FILE] as const;
export type MemoryFile = (typeof MEMORY_FILES)[number];

/** The words that name each memory file in a search, as typed in full; "memory" names the three. */
const ASKED: Record<MemoryFile, string[]> = {
  "About me": ["about me", "aboutme", "memory", "profile", "내 소개", "나에 대해"],
  Memories: ["memories", "memory", "메모리", "기억"],
  Facts: ["facts", "memory", "memorized", "팩트", "사실"],
};

/** What each memory file holds, in a few words: beside its name in a search's results. */
export const MEMORY_HOLDS: Record<MemoryFile, string> = {
  "About me": t("Who you are and how you like things"),
  Memories: t("What has happened and is coming"),
  Facts: t("What you had memorized"),
};

/**
 * The memory files a search asks for by name, as the Articles page is
 * (`asksFor` in articles.ts): each one's row leads the results (the
 * developer, 2026-12-07).
 */
export const memoryAsked = (query: string): MemoryFile[] => MEMORY_FILES.filter((file) => asksFor(query, ASKED[file]));

/**
 * The memory file a link's `target` points at (`memory/About%20me.md`, or
 * `../memory/…` from a file one folder down), or `null`.
 */
export function memoryFileOf(target: string): string | null {
  let path: string;
  try {
    path = decodeURIComponent(target.trim());
  } catch {
    return null;
  }
  path = path.replace(/^\.\//, "").replace(/^\.\.\//, "");
  const name = path.match(/^memory\/(.+)\.md$/)?.[1];
  return MEMORY_FILES.find((f) => f === name) ?? null;
}

/**
 * What a memory file's page says of its size, or `null`: nothing until it
 * is nine tenths full (rare, so quiet until then), its size when nearly
 * full, and over its limit, what the agent then misses. `over` marks the
 * last, drawn as a problem.
 */
export function roomLine(room: { size: number; limit: number; unseen: number } | null, agent: string): { text: string; over: boolean } | null {
  if (!room || room.size * 10 < room.limit * 9) return null;
  const [size, limit] = [room.size.toLocaleString(locale()), room.limit.toLocaleString(locale())];
  if (room.size <= room.limit) return { text: t("{size} of {limit} characters.", { size, limit }), over: false };
  const text =
    room.unseen === 1
      ? t("{size} of {limit} characters: over its limit. {agent} isn't given the last line, and can only shorten this file until it fits.", { size, limit, agent })
      : t("{size} of {limit} characters: over its limit. {agent} isn't given the last {n} lines, and can only shorten this file until it fits.", { size, limit, agent, n: room.unseen });
  return { text, over: true };
}

/** A file of the journal a link opens in the app: a memory file, a note (WF-1) or a reminder list; or the workflows' view (WF-8), or the active daily template's editor. */
export type JournalFile = {
  /** `article`: a kept article, in the reader (docs/epics/reader.md); `articles`: their list; `page`: a web page judged readable and not kept, its address as `name`: kept as it opens, in the reader. */
  kind: "memory" | "note" | "reminders" | "workflows" | "template" | "skill" | "history" | "article" | "articles" | "page";
  name: string;
  /** A note's section, or an article's: its heading's anchor (`#stay`, copylink.ts's `slug`). */
  anchor?: string;
  /** The passage of a note or an article a link names after its anchor (passage.ts): opened at it, where it is still there. */
  passage?: Passage;
  /** A note's thread (docs/epics/note-threads.md): its entry's creation time, as its marker has it (`2026-11-30 12:31`). */
  thread?: string;
  /** A note's History (`kind: "history"`): the file's rev from before a change; the version shown is the newest up to it. */
  rev?: number;
};

/** The start of the link to a note's History at the version before a change, `todayd:history/Kotor%20trip/412` (pod `agent::changes::history_link`). */
export const HISTORY_LINK = "todayd:history/";

/** The start of the link the agent gives to a skill, `todayd:skill/research` (pod `tools::skill::link`). */
export const SKILL_LINK = "todayd:skill/";

/**
 * A skill, as the file open where a memory file would be: `skill:research`
 * (`SKILL_FILE` in Rust, whose memory commands read and write `skills/`).
 * A skill opens the way a memory file does, plain markdown in place of
 * the day, so it rides in the same slot.
 */
export const skillFile = (name: string) => `skill:${name}`;

/** The skill's name, if `file` (an open memory file's name) is a skill's. */
export const skillOfFile = (file: string | null | undefined): string | null => (file?.startsWith("skill:") ? file.slice("skill:".length) : null);

/**
 * Whether an open memory file or skill shows the agent's suggestions for it:
 * a skill, a change it drafted; Facts, a fact past its day to forget or keep
 * (pod `agent/expiry.rs`); a week's plan, lines changed here and on another
 * device at once.
 */
export const takesSuggestions = (file: string | null | undefined): boolean => skillOfFile(file) !== null || file === FACTS_FILE || planOfFile(file) !== null;

/** Where an open memory file or skill is in the journal, without `.md`: its suggestions are found by it. */
export const fileKey = (file: string) => {
  const skill = skillOfFile(file);
  const plan = planOfFile(file);
  return plan ? `plans/${plan}` : skill ? `skills/${skill}` : `memory/${file}`;
};

/** The link the agent gives to the workflows' view (pod `workflows::MANAGE`). */
export const WORKFLOWS_LINK = "todayd:workflows";

/** The link the agent gives to the active daily template's editor, where a change it drafted waits (pod `tools::template::LINK`). */
export const TEMPLATE_LINK = "todayd:template";

/**
 * The journal file a link's `target` opens in the app: one of the agent's
 * memory files, a note (`notes/Kotor%20trip.md`, or `../notes/…`
 * from a file one folder down) or a reminder list (`reminders/…`), or `null`.
 * `inNotes`: the link is written in a file of `notes/` (a note's
 * document, an index), where a bare `Kotor%20trip.md` is the file beside
 * it (note indexes); a bare date stays a day.
 */
export function journalFileOf(target: string, inNotes = false): JournalFile | null {
  // A passage named at the link's end is read first, and the rest as any link.
  const { rest, passage } = splitPassage(target);
  if (!passage) return fileOf(target, inNotes);
  const file = fileOf(rest, inNotes);
  return file && (file.kind === "note" || file.kind === "article") ? { ...file, passage } : file;
}

function fileOf(target: string, inNotes: boolean): JournalFile | null {
  if (target.trim() === WORKFLOWS_LINK) return { kind: "workflows", name: "" };
  if (target.trim() === TEMPLATE_LINK) return { kind: "template", name: "" };
  // A skill, by the agent's link to it or by its file in the journal.
  const linked = target.trim().startsWith(SKILL_LINK) ? target.trim().slice(SKILL_LINK.length) : null;
  if (linked !== null) return /^[a-z0-9-]+$/.test(linked) ? { kind: "skill", name: linked } : null;
  // A note's History, at the version from before a change a thread made.
  if (target.trim().startsWith(HISTORY_LINK)) {
    const m = target.trim().slice(HISTORY_LINK.length).match(/^([^/#]+)\/(\d+)$/);
    try {
      return m ? { kind: "history", name: decodeURIComponent(m[1]), rev: Number(m[2]) } : null;
    } catch {
      return null;
    }
  }
  // A web address with a kept article opens the copy, in the reader; not one whose page is the web's to read.
  const article = readHere(target);
  if (article) return withSection({ kind: "article", name: article }, sectionOf(target));
  // A page the agent read and the pod judged readable: kept when opened, in the reader.
  if (readableAt(target)) return { kind: "page", name: target.trim() };
  const memory = memoryFileOf(target);
  if (memory) return { kind: "memory", name: memory };
  let path: string;
  try {
    path = decodeURIComponent(target.trim());
  } catch {
    return null;
  }
  const withAnchor = (name: string, anchor: string | undefined): JournalFile => (anchor ? { kind: "note", name, anchor } : { kind: "note", name });
  const near = inNotes ? path.replace(/^\.\//, "").match(/^([^/#]+)\.md(?:#(.*))?$/) : null;
  const beside = near?.[1];
  if (beside && !/^\d{4}-\d{2}-\d{2}$/.test(beside) && !/^[a-z][a-z0-9+.-]*:/i.test(beside)) return withAnchor(beside, near?.[2]);
  path = path.replace(/^\.\//, "").replace(/^\.\.\//, "");
  // A thread under a note: its page, with that thread open.
  const thread = path.match(/^notes\/([^/#]+)\/threads\.md(?:#(.*))?$/);
  if (thread) return thread[2] ? { kind: "note", name: thread[1], thread: thread[2].replace("T", " ") } : { kind: "note", name: thread[1] };
  // A note, or one of its sections (`#stay`, Copy link).
  const note = path.match(/^notes\/([^/#]+)\.md(?:#(.*))?$/);
  if (note) return withAnchor(note[1], note[2]);
  const skill = path.match(/^skills\/([a-z0-9-]+)\.md$/)?.[1];
  if (skill) return { kind: "skill", name: skill };
  // An article by its file, and the list of them by their folder.
  if (/^articles\/?$/.test(path)) return { kind: "articles", name: "" };
  const kept = path.match(/^articles\/([^/#]+)\.md(?:#(.*))?$/);
  if (kept) return withSection({ kind: "article", name: kept[1] }, kept[2] || null);
  // A reminder list (`reminders/Reminders.md`), opened as its list.
  const list = path.match(/^reminders\/([^/]+)\.md$/)?.[1];
  return list ? { kind: "reminders", name: list } : null;
}

/** An article's file with the section its link names, if it names one. */
const withSection = (file: JournalFile, section: string | null): JournalFile => (section ? { ...file, anchor: section } : file);

/** Where a link goes, as a note's document marks it (`markup.ts`). */
/** `article`: a kept article or their list, read in the app (a web address with a kept copy is one, not `web`). */
export type LinkKind = "day" | "note" | "reminders" | "web" | "article";

/**
 * Where a link's `target` goes: a day of the journal, a note, a reminder
 * list or the web; `null` for anything else (a memory file, the workflows'
 * view, a link the app can't open). The same rules as opening it
 * (`openTarget`; Rust's `daylinks::parse` and `links::web_url`), checked
 * here because the editor draws its marks at once, without a call to Rust.
 */
export function linkKind(target: string, inNotes = false): LinkKind | null {
  const t = target.trim();
  if (/\s/.test(t)) return null;
  if (/^(https?:\/\/.|mailto:.|www\..)/i.test(t)) return readHere(t) || readableAt(t) ? "article" : "web";
  const file = journalFileOf(t, inNotes);
  if (file) return file.kind === "note" || file.kind === "reminders" ? file.kind : file.kind === "article" || file.kind === "articles" || file.kind === "page" ? "article" : null;
  return /^(\.\.?\/)?\d{4}-\d{2}-\d{2}\.md(#[A-Za-z0-9:-]*)?$/.test(t) ? "day" : null;
}
