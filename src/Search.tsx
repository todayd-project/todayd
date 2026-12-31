import { Fragment, useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { ArrowLeft, BellDot, BookOpen, Bookmark, Brain, Calendar, History, LoaderCircle, Search as SearchIcon, Signpost, X } from "lucide-react";
import { api, isApiError, onMeaningStatus, onSearchReady, type ArticleFound, type FactFound, type MeaningNudge, type PlanFound, type ReminderFound, type SearchOnly, type SearchPiece, type SearchResult, type SearchResults, type SearchShown, type NoteFound } from "./api";
import { asksForArticles } from "./articles";
import { isPhone } from "./device";
import { MEMORY_HOLDS, memoryAsked, type MemoryFile } from "./memory";
import { noteColor } from "./NoteList";
import { LAYER } from "./layers";
import { msg, t } from "./i18n";

/**
 * How long a search waits for its results by meaning before it shows the
 * words alone (docs/epics/done/search-by-meaning.md, Q3). Later ones, up to
 * the app's 20 s, add what they found that isn't shown, after everything,
 * so nothing shown moves; only while no result has been picked
 * (docs/epics/private-pod-memory.md, PM-18).
 */
export const MEANING_WAIT_MS = 300;
/**
 * How long an ask waits for the search's results by meaning, from the
 * search's start, before it is sent: the answer is read from the results
 * on the page, those found by meaning among them. Until 2026-12-12 it was
 * sent with whatever `MEANING_WAIT_MS` had brought, so the same question
 * was read from other results as the pod was quick or slow, and answered
 * one time and not the next (the developer).
 */
export const ANSWER_MEANING_WAIT_MS = 1500;
/** From how long into a search's wait for meaning a quiet sign says more may come. */
export const MEANING_SIGN_MS = 1000;

/**
 * How many of the notes' sections and of the days' results shown an answer
 * is read from, the notes first as they are shown: about what a screen
 * holds, and a call of some 10,000 tokens on the pod (`agent/lookup.rs`).
 */
const ANSWER_FROM = { notes: 6, days: 16 } as const;

/** A search's answer (ASK-4): being read, said, or none to say. */
type Answer = { state: "asking" } | { state: "answered"; text: string } | { state: "none" } | { state: "failed"; why: string } | { state: "skipped" } | { state: "today" };

/**
 * Whether a search asks for its answer: not at all; if its words read as a
 * question or a phrase (the search by words says: `asks`, `Query::asks` in
 * core), which a word or two looked up don't ("Otis", "travel": the
 * developer, 2026-12-12, each cost a call and a wait for an answer the
 * results couldn't hold); or whatever its words, when I press Ask.
 */
type AskMode = "no" | "auto" | "force";

/** What is suggested under the box while I type: a search made before, or a word of mine to end the one being typed or to come next. */
type Suggestion = { kind: "recent"; text: string } | { kind: "word"; word: string };

/** The word being typed, the box's last: what a word suggested takes the place of. None after a space, where the word comes next. */
const lastWord = (text: string) => /(\S+)$/.exec(text)?.[1] ?? "";

/** How many results a search shows. */
const LIMIT = 50;
/** How many recent searches show in an empty box, and how many as suggestions while typing. */
const RECENT_SHOWN = 20;
const SUGGESTED = 3;
/**
 * How many of each group show before its "more", while more than one group
 * has results (TOP-7): the facts I had memorized first, each an answer in
 * a line; then notes, the distilled answer; then the reminders still
 * open, the results I can act on (the developer, 2026-11-16: one sat under
 * the days and their "more"); then the days, their raw material; the
 * reminders done last. The days alone show them all.
 */
const FIRST = { facts: 3, notes: 3, reminders: 3, plans: 3, days: 5, articles: 3, done: 3 } as const;
type Group = keyof typeof FIRST;

/** A result as a row of the list, whatever its kind. */
type Row = { kind: "fact"; fact: FactFound } | { kind: "note"; note: NoteFound } | { kind: "day"; day: SearchResult } | { kind: "reminder"; reminder: ReminderFound } | { kind: "plan"; plan: PlanFound } | { kind: "article"; article: ArticleFound } | { kind: "page"; page: Page };

/** A page found by its name, not by what it says: the list of articles, or one of the agent's memory files. */
type Page = "articles" | MemoryFile;

/** The pages `query` asks for by name ("articles", "reading list"; "about me", "memory"): their rows lead the results. */
const pagesAsked = (query: string): Page[] => [...(asksForArticles(query) ? (["articles"] as const) : []), ...memoryAsked(query)];

/** Results by meaning that came after the words were shown: added at the end, apart from the groups (PM-18). */
type Late = { days: SearchResult[]; notes: NoteFound[] };
const NONE_LATE: Late = { days: [], notes: [] };

const dayKey = (d: SearchResult) => `${d.date} ${d.kind} ${d.ordinal}`;
const noteKey = (t: NoteFound) => `${t.note} ${t.line}`;

/** What `meant` found that the results shown (`shown`) don't have. */
function lateOf(meant: SearchResults, shown: SearchResults): Late {
  const days = new Set(shown.found.map(dayKey));
  const sections = new Set((shown.notes ?? []).map(noteKey));
  return { days: meant.found.filter((d) => !days.has(dayKey(d))), notes: (meant.notes ?? []).filter((t) => !sections.has(noteKey(t))) };
}

/**
 * The days of a group: its first few are the best matches, as the search
 * ranked them, read newest first (the developer, 2026-11-16: by rank alone
 * a handful of days from the same weeks looked shuffled); those with only
 * some of the words stay after those with all. The rest follow by rank
 * under "more", so unfolding moves no row.
 */
function daysOf(found: SearchResult[]): SearchResult[] {
  const newest = (a: SearchResult, b: SearchResult) => Number(a.partial) - Number(b.partial) || b.date.localeCompare(a.date) || b.line - a.line;
  return [...found.slice(0, FIRST.days).sort(newest), ...found.slice(FIRST.days)];
}

/** The rows the results show, by group, with the groups not unfolded cut to their first few; `total` is each group's count uncut. */
function rowsOf(r: { found: SearchResult[]; notes?: NoteFound[]; reminders?: ReminderFound[]; plans?: PlanFound[]; facts?: FactFound[]; articles?: ArticleFound[] }, unfolded: Set<Group>, late: Late = NONE_LATE) {
  const notes = r.notes ?? [];
  const reminders = (r.reminders ?? []).filter((x) => !x.done);
  const done = (r.reminders ?? []).filter((x) => x.done);
  const facts = r.facts ?? [];
  const plans = r.plans ?? [];
  const articles = r.articles ?? [];
  // Articles alone (their chip) are one list, not a group among others.
  const grouped = notes.length > 0 || reminders.length > 0 || done.length > 0 || plans.length > 0 || facts.length > 0 || (articles.length > 0 && r.found.length > 0);
  const first = <T,>(items: T[], group: Group) => (grouped && !unfolded.has(group) ? items.slice(0, FIRST[group]) : items);
  return {
    grouped,
    facts: first(facts, "facts"),
    notes: first(notes, "notes"),
    reminders: first(reminders, "reminders"),
    plans: first(plans, "plans"),
    days: first(grouped ? daysOf(r.found) : r.found, "days"),
    // A stranger's writing, after my own (the developer, 2026-12-05: an article ranks below my notes and days).
    articles: first(articles, "articles"),
    done: first(done, "done"),
    late: [...late.notes.map((note): Row => ({ kind: "note", note })), ...late.days.map((day): Row => ({ kind: "day", day }))],
    total: { facts: facts.length, notes: notes.length, reminders: reminders.length, plans: plans.length, days: r.found.length, articles: articles.length, done: done.length },
  };
}

/** Those rows as one list, in the order shown: what the arrows go through. */
function listOf(shown: ReturnType<typeof rowsOf>, pages: Page[]): Row[] {
  return [
    // The pages asked for by their names (`pagesAsked`): first.
    ...pages.map((page): Row => ({ kind: "page", page })),
    ...shown.facts.map((fact): Row => ({ kind: "fact", fact })),
    ...shown.notes.map((note): Row => ({ kind: "note", note })),
    ...shown.reminders.map((reminder): Row => ({ kind: "reminder", reminder })),
    ...shown.plans.map((plan): Row => ({ kind: "plan", plan })),
    ...shown.days.map((day): Row => ({ kind: "day", day })),
    ...shown.articles.map((article): Row => ({ kind: "article", article })),
    ...shown.done.map((reminder): Row => ({ kind: "reminder", reminder })),
    ...shown.late,
  ];
}

/**
 * The types a search can be limited to, one at a time (the developer,
 * 2026-11-08, after Keep's search: Types picked before typing).
 */
const TYPES: { only: SearchOnly | null; label: string; /** The box's placeholder with the type picked. */ search: string }[] = [
  { only: null, label: msg("All"), search: msg("Search Todayd") },
  { only: "days", label: msg("Days"), search: msg("Search days") },
  { only: "notes", label: msg("Notes"), search: msg("Search notes") },
  { only: "reminders", label: msg("Reminders"), search: msg("Search reminders") },
  { only: "plan", label: msg("Plan"), search: msg("Search plan") },
  { only: "links", label: msg("Links"), search: msg("Search links") },
  { only: "images", label: msg("Images"), search: msg("Search images") },
  { only: "articles", label: msg("Articles"), search: msg("Search articles") },
];

/** Types that list their latest with nothing typed. */
const browsable = (only: SearchOnly | null) => only === "links" || only === "images" || only === "articles";

type Props = {
  /** Puts the focus back in the search box when it changes. */
  focus: number;
  /**
   * Opens a result's day in the results' place, scrolled to it with the
   * matches of `words` (the query without a time said) highlighted. `go`
   * is always true: a result is gone into, never shown beside the list
   * (docs/epics/search-answers.md, ASK-1).
   */
  onShow: (result: SearchResult, words: string, go: boolean) => void;
  /** Shows a note found (TOP-7): its page, scrolled to the section, the words highlighted. */
  onShowNote: (found: NoteFound, words: string, go: boolean) => void;
  /** Shows a reminder found: its list, the reminder flashed. */
  onShowReminder: (found: ReminderFound, go: boolean) => void;
  /** Shows a row of a week's plan found: the plan, on its week. */
  onShowPlan: (found: PlanFound, go: boolean) => void;
  /** Shows a fact found: the Facts file, at its line. */
  onShowFact: (found: FactFound, go: boolean) => void;
  /** Shows an article found: in the reader (docs/epics/reader.md). */
  onShowArticle: (found: ArticleFound, go: boolean) => void;
  /** Opens the list of articles: a way to it from the Articles type. */
  onArticles: () => void;
  /** Shows one of the agent's memory files, found by its name. */
  onShowMemory: (file: MemoryFile, go: boolean) => void;
  /** The agent's name, over its answer and on the way to today; "the agent" until the pod has said it. */
  agent?: string;
  /** Opens a link of an answer: a day at an entry, a note, a web page. */
  onOpenLink: (target: string) => void;
  /**
   * On to today with what was asked (ASK-5): a new entry there starts with
   * `question`, and `answer` quoted under it when there was one, for me to
   * send to the agent with its tools.
   */
  onAskToday: (question: string, answer: string | null) => void;
  /** Opens settings where search by meaning is switched on (This computer's Tools). */
  onMeaningSettings?: () => void;
  onClose: () => void;
  onError: (message: string) => void;
};

/**
 * Search all days (SRCH-1): a search box over the results, a page over the
 * one open, in its column (ASK-1; until 2026-12-12 in the day list's place,
 * far from the field pressed and too narrow). Results follow the typing,
 * after a short pause; Enter asks for the answer (ASK-4: the pod's
 * conversation model reads the results shown and says it over them, or
 * says nothing); ↑ and ↓ pick a result, Enter on one or a click goes into
 * it, Esc closes search. A time said
 * in the query (SRCH-5) shows as a chip over the results; removing it
 * searches the phrase as words. Recent searches (SRCH-3) show while the box
 * is empty, and those that start as typed are suggested over the results
 * (Tab takes the first); a search is remembered when a result is opened.
 */
export function Search({ focus, onShow, onShowNote, onShowReminder, onShowPlan, onShowFact, onShowArticle, onArticles, onShowMemory, agent = t("the agent"), onOpenLink, onAskToday, onMeaningSettings, onClose, onError }: Props) {
  const [query, setQuery] = useState("");
  /** The type picked, or all; a ref too, for the `search-ready` listener. */
  const [only, setOnly] = useState<SearchOnly | null>(null);
  const onlyRef = useRef(only);
  onlyRef.current = only;
  const [results, setResults] = useState<SearchResult[]>([]);
  /** Notes' sections and reminders found (TOP-7). */
  const [notes, setNotes] = useState<NoteFound[]>([]);
  const [reminders, setReminders] = useState<ReminderFound[]>([]);
  const [plans, setPlans] = useState<PlanFound[]>([]);
  const [facts, setFacts] = useState<FactFound[]>([]);
  const [articles, setArticles] = useState<ArticleFound[]>([]);
  /** The groups whose "more" was picked. */
  const [unfolded, setUnfolded] = useState<Set<Group>>(new Set());
  /** The query the results are for. */
  const [searched, setSearched] = useState("");
  // In a local journal with search by meaning off or not ready yet: the line under the results that says so. Rust
  // decides (meaning.rs); asked again as the switch or the download moves on.
  const [nudge, setNudge] = useState<MeaningNudge | null>(null);
  useEffect(() => {
    const ask = () => void api.meaningNudge().then(setNudge, () => setNudge(null));
    ask();
    const stop = onMeaningStatus(ask);
    return () => void stop.then((unlisten) => unlisten());
  }, []);
  /** The time said in it, and its words without the time. */
  const [when, setWhen] = useState<SearchResults["when"]>(null);
  const [words, setWords] = useState("");
  /**
   * A time phrase whose chip was removed: searched as words while it is in
   * the query. A ref, as the `search-ready` listener runs searches too.
   */
  const undated = useRef<string | null>(null);
  const [ready, setReady] = useState(true);
  /** The selected result, or recent search while the box is empty. */
  const [selected, setSelected] = useState(-1);
  /** This computer's recent searches, the newest first. */
  const [recent, setRecent] = useState<string[]>([]);
  /** The search last remembered, so going through its results remembers it once. */
  const remembered = useRef("");
  /** The words I'm likely to type next (`api.searchHints`), and the number of the newest ask for them. */
  const [wordsLike, setWordsLike] = useState<string[]>([]);
  const wordsAsk = useRef(0);
  /** The query the results are for, for the `search-ready` listener. */
  const searchedRef = useRef("");
  /**
   * The number of the newest search. Each search's answer is shown only if
   * no newer one has started, so a slow answer can't replace a newer one.
   */
  const latest = useRef(0);
  /** A result has been picked since the results last changed: late results by meaning don't re-sort them. */
  const picked = useRef(false);
  /** The results are mixed with search by meaning: no "some of the words" headings. */
  const [mixed, setMixed] = useState(false);
  /** Results by meaning that came late, shown after the rest. */
  const [late, setLate] = useState<Late>(NONE_LATE);
  /** The search's meaning is still awaited, past `MEANING_SIGN_MS`: the quiet sign shows. */
  const [awaiting, setAwaiting] = useState(false);
  const signTimer = useRef(0);
  /** The answer to the search, once asked for with Enter, and what it was asked of. */
  const [answer, setAnswer] = useState<Answer | null>(null);
  const answerFor = useRef("");
  /** The number of the newest ask: an answer to an older one is dropped. */
  const asking = useRef(0);
  /**
   * The search whose answer is to be asked for once its results are in. A
   * ref of its own, not the running search's: a search run again for the
   * same words (the index just built, a type picked) takes the ask over,
   * where it used to be dropped with the search it had started in.
   */
  const wanted = useRef<{ text: string; force: boolean } | null>(null);
  /** A search is running: no "Nothing found." yet. */
  const [loading, setLoading] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const rows = useRef<HTMLDivElement>(null);
  useEffect(() => () => window.clearTimeout(signTimer.current), []);
  useEffect(() => {
    api
      .recentSearches()
      .then(setRecent)
      .catch(() => {});
  }, []);

  // Whether the index is still being built, from the moment search opens;
  // when it is done, the note goes and the search runs again, so the days
  // that were missing show.
  useEffect(() => {
    let live = true;
    const check = () =>
      api
        .searchReady()
        .then((built) => {
          if (!live) return;
          setReady(built);
          // What was searched, not what is being typed: typing runs no search.
          if (built && searchedRef.current.trim()) run(searchedRef.current);
        })
        .catch(() => {});
    // Checked once listening, so a build that ends in between isn't missed.
    const stop = onSearchReady(check);
    void stop.then(check);
    return () => {
      live = false;
      void stop.then((unlisten) => unlisten());
    };
  }, []);
  // On opening, and when asked again.
  useEffect(() => input.current?.focus(), [focus]);

  /**
   * Asks the pod for the answer to `text` from the results shown (`from`):
   * the notes' sections first, then the days', as the list has them. No
   * results, no call. Whatever comes of it, the results stand.
   */
  function ask(text: string, from: Pick<SearchResults, "found" | "notes">) {
    const shown: SearchShown[] = [
      ...(from.notes ?? []).slice(0, ANSWER_FROM.notes).map((t): SearchShown => ({ in: "note", note: t.note, line: t.line })),
      ...from.found.slice(0, ANSWER_FROM.days).map((d): SearchShown => ({ in: "day", date: d.date, kind: d.kind, ordinal: d.ordinal })),
    ];
    const n = ++asking.current;
    answerFor.current = text.trim();
    if (shown.length === 0) return setAnswer({ state: "none" });
    setAnswer({ state: "asking" });
    api.searchAnswer(text.trim(), shown).then(
      (said) => n === asking.current && setAnswer(said ? { state: "answered", text: said } : { state: "none" }),
      // Why it couldn't be asked, in the answer's place (the developer, 2026-12-12: credits run out looked like no answer).
      // A journal with no pod has nothing to read the results with: only the ask on today is offered, which this computer's agent answers.
      (e) => n === asking.current && setAnswer(isApiError(e) && e.kind === "no_pod" ? { state: "today" } : { state: "failed", why: isApiError(e) ? e.message : String(e) }),
    );
  }

  /**
   * Runs the search for `text` now. With `mode` "auto" or "force", or when
   * an ask for this text is still owed (`wanted`), its answer is asked for
   * once the results are in, those by meaning too (up to
   * `ANSWER_MEANING_WAIT_MS`): in "auto" only if the words read as a
   * question or a phrase, else the page offers the ask.
   */
  function run(text: string, mode: AskMode = "no") {
    const before = searchedRef.current;
    searchedRef.current = text;
    setWordsLike([]);
    wordsAsk.current++;
    const owed = wanted.current?.text === text.trim() ? wanted.current : null;
    const want = !text.trim() ? null : mode === "no" ? owed : { text: text.trim(), force: mode === "force" || !!owed?.force };
    wanted.current = want;
    let asks = want !== null;
    // Another search: the answer to the last one goes, and one still awaited is dropped.
    if (text.trim() !== answerFor.current) {
      asking.current++;
      answerFor.current = "";
      setAnswer(null);
    }
    // Said from the start when I asked for it: the answer is being found, the search's results on their way.
    // Else once the search by words has said the words ask.
    const saysAsking = () => {
      asking.current++;
      answerFor.current = text.trim();
      setAnswer({ state: "asking" });
    };
    if (want?.force) saysAsking();
    const n = ++latest.current;
    const kind = onlyRef.current;
    window.clearTimeout(signTimer.current);
    setAwaiting(false);
    if (!text.trim() && browsable(kind)) {
      // The latest links or images: words only, nothing to mark.
      api
        .search("", false, LIMIT, kind)
        .then((r) => {
          if (n !== latest.current) return;
          setResults(r.found);
          setNotes([]);
          setReminders([]);
      setPlans([]);
          setPlans([]);
          setFacts([]);
          setArticles(r.articles ?? []);
          setSearched("");
          setWhen(null);
          setWords("");
          setSelected(-1);
          setLoading(false);
        })
        .catch((e) => n === latest.current && (setLoading(false), onError(isApiError(e) ? e.message : String(e))));
      return;
    }
    if (!text.trim()) {
      setLoading(false);
      setResults([]);
      setNotes([]);
      setReminders([]);
      setPlans([]);
      setFacts([]);
      setArticles([]);
      setSearched("");
      setWhen(null);
      setSelected(-1);
      return;
    }
    // Other words than the results shown are for: those go now, so the page
    // is this search's from the key on. The same words again: they stay
    // until the new ones are in.
    if (text.trim() !== before.trim()) {
      setResults([]);
      setNotes([]);
      setReminders([]);
      setPlans([]);
      setFacts([]);
      setArticles([]);
      setLate(NONE_LATE);
      setWhen(null);
      setWords("");
      setSearched(text);
      setSelected(-1);
    }
    setLoading(true);
    const removed = undated.current;
    const dates = !(removed && text.toLowerCase().includes(removed.toLowerCase()));
    if (dates) undated.current = null;
    const apply = ({ ready, found, notes, reminders, plans, facts, articles, when, words }: SearchResults, byMeaning: boolean) => {
      setReady(ready);
      setResults(found);
      setNotes(notes ?? []);
      setReminders(reminders ?? []);
      setPlans(plans ?? []);
      setFacts(facts ?? []);
      setArticles(articles ?? []);
      setUnfolded(new Set());
      setMixed(byMeaning);
      setLate(NONE_LATE);
      setSearched(text);
      setWhen(when);
      setWords(words);
      setSelected(-1);
      setLoading(false);
      picked.current = false;
    };
    // Words and meaning are asked at once; the words come first from this
    // computer, the meaning through the pod. No meaning this time (no pod,
    // vectors still being copied, the pod failing lately: the Rust side
    // answers at once then) only means words.
    const byWords = api.search(text, dates, LIMIT, kind);
    const byMeaning = api.searchMeaning(text, dates, LIMIT, kind).then(
      (r) => (r.meaning ? r : null),
      () => null,
    );
    const waited = new Promise<null>((done) => window.setTimeout(() => done(null), MEANING_WAIT_MS));
    // Past a second still waiting, a quiet sign; gone when the answer comes or gives up.
    signTimer.current = window.setTimeout(() => n === latest.current && !picked.current && setAwaiting(true), MEANING_SIGN_MS);
    void byMeaning.then(() => {
      if (n !== latest.current) return;
      window.clearTimeout(signTimer.current);
      setAwaiting(false);
    });
    void (async () => {
      try {
        const words = await byWords;
        if (n !== latest.current) return;
        if (want && !want.force) {
          if (words.asks) saysAsking();
          else {
            // A word or two looked up: no call. The ask is offered in the answer's place.
            asks = false;
            if (wanted.current === want) wanted.current = null;
            asking.current++;
            answerFor.current = text.trim();
            setAnswer({ state: "skipped" });
          }
        }
        const first = await Promise.race([byMeaning, waited]);
        if (n !== latest.current) return;
        apply(first ?? words, first !== null);
        /** What the page shows, and so what an answer is read from. */
        let from: Pick<SearchResults, "found" | "notes"> = first ?? words;
        if (!first) {
          // Late: what it found that the words shown don't have goes after
          // them, so nothing shown moves; once a result is picked, nothing.
          const add = (meant: SearchResults | null) => {
            if (!meant || n !== latest.current || picked.current) return;
            const more = lateOf(meant, words);
            setLate(more);
            from = { found: [...words.found, ...more.days], notes: [...(words.notes ?? []), ...more.notes] };
          };
          if (asks) {
            // The ask waits for them a while, and goes without them past that; they are added when they come.
            const rest = new Promise<undefined>((done) => window.setTimeout(() => done(undefined), ANSWER_MEANING_WAIT_MS - MEANING_WAIT_MS));
            const meant = await Promise.race([byMeaning, rest]);
            if (meant === undefined) void byMeaning.then(add);
            else add(meant);
          } else add(await byMeaning);
          if (n !== latest.current) return;
        }
        // Still owed: not taken over by a search run again, which asks itself.
        if (asks && wanted.current?.text === text.trim()) {
          wanted.current = null;
          ask(text, from);
        }
      } catch (e) {
        if (n !== latest.current) return;
        setLoading(false);
        if (asks) {
          wanted.current = null;
          asking.current++;
          answerFor.current = "";
          setAnswer(null);
        }
        onError(isApiError(e) ? e.message : String(e));
      }
    })();
  }

  /** Limits the search to one type, or all; a second tap on it is all again. */
  function pickType(kind: SearchOnly | null) {
    const next = kind === only ? null : kind;
    setOnly(next);
    onlyRef.current = next;
    // The search made, in the type picked; its answer stands, or is asked for if it has none.
    search(query, false);
    input.current?.focus();
  }

  /** Searches the time phrase as words: other results, so their answer is asked for again. */
  function removeWhen() {
    if (!when) return;
    undated.current = when.phrase;
    run(searchedRef.current, answer && answer.state !== "skipped" ? "force" : "auto");
    input.current?.focus();
  }

  /**
   * Searches `text` and asks for its answer in one go (Enter, a recent
   * search picked): the results show as they are found, the answer over
   * them when it is read. `again`: asked even if this text has its answer.
   */
  function search(text: string, again = true) {
    if (!text.trim()) return run(text);
    // Asked or being asked for these words: a type picked leaves it be (`run` goes on with one still owed).
    const has = text.trim() === answerFor.current;
    if (again || !has) remember(text);
    run(text, again || !has ? "auto" : "no");
  }

  /**
   * Typing runs no search (the developer, 2026-12-12: one at every key was
   * sluggish, and whether the results would change was a guess): under the
   * box are the searches made before and the words I'm likely to type
   * next (the developer, 2026-12-21: every word of the index that starts
   * so predicted nothing); Enter searches.
   */
  function onType(text: string) {
    setQuery(text);
    setSelected(-1);
    // Emptying the box clears the results at once.
    if (!text.trim()) return run(text);
    hint(text);
  }

  /** Asks for the words likely to come next in `text`; a later ask's answer wins. */
  function hint(text: string) {
    const n = ++wordsAsk.current;
    api
      .searchHints(text)
      .then((found) => n === wordsAsk.current && setWordsLike(found))
      .catch(() => {});
  }

  /** Ends the word being typed with `word`, or adds it after a space; no search, and the words that go with it are suggested next. */
  function complete(word: string) {
    const text = `${query.slice(0, query.length - lastWord(query).length)}${word} `;
    setQuery(text);
    setSelected(-1);
    setWordsLike([]);
    hint(text);
    input.current?.focus();
  }

  /** The box holds what the results are for: they show. Typed since: the suggestions show in their place, until Enter. */
  const fresh = query.trim() === searched.trim();
  const shown = fresh ? rowsOf({ found: results, notes, reminders, plans, facts, articles }, unfolded, late) : rowsOf({ found: [] }, unfolded);
  /** The search is for a page itself ("articles", "reading list", "about me", "memory"): its row comes first (the developer, 2026-12-05 and 12-07). */
  const pages = only === null && fresh ? pagesAsked(searched) : [];
  const list = listOf(shown, pages);
  /** Where each group starts in `list`. */
  const at = { facts: pages.length, notes: 0, reminders: 0, plans: 0, days: 0, articles: 0, done: 0, late: 0 };
  at.notes = at.facts + shown.facts.length;
  at.reminders = at.notes + shown.notes.length;
  at.plans = at.reminders + shown.reminders.length;
  at.days = at.plans + shown.plans.length;
  at.articles = at.days + shown.days.length;
  at.done = at.articles + shown.articles.length;
  at.late = at.done + shown.done.length;
  /** A reminder's row, open or done; `i` is its place in `list`. */
  const reminderRow = (r: ReminderFound, i: number) => (
    <ResultButton key={`reminder ${r.list} ${r.line}`} selected={i === selected} onShow={(go) => show(i, go)}>
      <div className="flex items-center gap-1.5 text-xs text-muted">
        <BellDot size={12} className="shrink-0" />
        <span className="shrink-0">{r.label || t("No time")}</span>
        <span className="truncate">{r.list}</span>
        {r.done && <span className="ml-auto shrink-0 italic">{t("done")}</span>}
      </div>
      <Snippet pieces={r.snippet} />
    </ResultButton>
  );

  /** A row of a week's plan; `i` is its place in `list`. */
  const planRow = (p: PlanFound, i: number) => (
    <ResultButton key={`plan ${p.week} ${p.day ?? ""} ${p.line}`} selected={i === selected} onShow={(go) => show(i, go)}>
      <div className="flex items-center gap-1.5 text-xs text-muted">
        <Signpost size={12} className="shrink-0" />
        <span className="truncate">{p.label}</span>
        {p.done && <span className="ml-auto shrink-0 italic">{t("done")}</span>}
      </div>
      <Snippet pieces={p.snippet} />
    </ResultButton>
  );

  /** A note's section; `i` is its place in `list`. */
  const noteRow = (found: NoteFound, i: number) => (
    <ResultButton key={`note ${noteKey(found)}`} selected={i === selected} onShow={(go) => show(i, go)}>
      <div className="flex items-center gap-1.5 text-xs text-muted">
        <span className="shrink-0 font-bold" style={{ color: noteColor(found.color) }}>
          T
        </span>
        <span className="shrink-0 text-fg">{found.title || found.note}</span>
        {found.heading && <span className="truncate">{found.heading}</span>}
        {(found.archived || found.related) && (
          <span className="ml-auto shrink-0 italic" title={found.related ? t("Found by meaning: it has none of the words") : undefined}>
            {[found.archived && t("archived"), found.related && t("related")].filter(Boolean).join(", ")}
          </span>
        )}
      </div>
      {/* What the whole note holds, beside a section of it (TC-7); a match on the note itself shows it as its snippet. */}
      {found.line > 0 && found.summary && <p className="truncate text-xs text-muted">{found.summary}</p>}
      <Snippet pieces={found.snippet} />
    </ResultButton>
  );
  /** An article's row: its title, where it is from and how long, then the words found; `i` is its place in `list`. */
  const articleRow = (a: ArticleFound, i: number) => (
    <ResultButton key={`article ${a.article}`} selected={i === selected} onShow={(go) => show(i, go)}>
      <div className="flex items-center gap-1.5 text-xs text-muted">
        <BookOpen size={12} className="shrink-0" />
        <span className="truncate text-fg">{a.title || a.article}</span>
        <span className="ml-auto shrink-0">{[a.site, t("{n} min", { n: a.minutes }), a.read ? t("read") : ""].filter(Boolean).join(" · ")}</span>
      </div>
      <Snippet pieces={a.snippet} />
    </ResultButton>
  );
  /** A day's result; `i` is its place in `list`. */
  const dayRow = (result: SearchResult, i: number) => (
    <ResultButton selected={i === selected} onShow={(go) => show(i, go)}>
      <div className="flex gap-2 text-xs text-muted">
        <span className="shrink-0">{result.day}</span>
        {result.title && <span className="truncate">{result.title}</span>}
        {/* A section that says the same day after day: one row for them all (ASK-3). */}
        {!!result.alike && (
          <span data-alike className="shrink-0 italic" title={t("Other days' results say the same but for their numbers")}>
            {result.alike === 1 ? t("and 1 more day like it") : t("and {n} more days like it", { n: result.alike })}
          </span>
        )}
        {result.related && (
          <span className="ml-auto shrink-0 italic" title={t("Found by meaning: it has none of the words")}>
            {t("related")}
          </span>
        )}
      </div>
      {result.image ? (
        <div className="mt-1 flex gap-2">
          <img src={convertFileSrc(result.image, "journal")} alt="" draggable={false} className="h-16 w-16 shrink-0 rounded object-cover" />
          <Snippet pieces={result.snippet} />
        </div>
      ) : (
        <Snippet pieces={result.snippet} />
      )}
    </ResultButton>
  );

  /** Shows a row, a day's, a note's or a reminder's, in its place. */
  function open(row: Row, words: string, go: boolean) {
    // Found by meaning alone: the query's words aren't why, so nothing is marked.
    if (row.kind === "page") row.page === "articles" ? onArticles() : onShowMemory(row.page, go);
    else if (row.kind === "fact") onShowFact(row.fact, go);
    else if (row.kind === "article") onShowArticle(row.article, go);
    else if (row.kind === "note") onShowNote(row.note, row.note.related ? "" : words, go);
    else if (row.kind === "reminder") onShowReminder(row.reminder, go);
    else if (row.kind === "plan") onShowPlan(row.plan, go);
    else onShow(row.day, words, go);
  }

  /** Picks row `i` (the arrows), and with `go` (Enter, a click) goes into it: the page it opens takes the results' place. */
  function show(i: number, go: boolean) {
    const row = list[i];
    if (!row) return;
    setSelected(i);
    picked.current = true;
    // What is still awaited won't be added now.
    window.clearTimeout(signTimer.current);
    setAwaiting(false);
    rows.current?.querySelectorAll<HTMLElement>("[data-result]")[i]?.scrollIntoView?.({ block: "nearest" });
    if (!go) return;
    remember(searched);
    open(row, words, true);
  }

  /** Shows a group's results past its first few. */
  function unfold(group: Group) {
    setUnfolded((u) => new Set(u).add(group));
    input.current?.focus();
  }

  /** Keeps `text` as a recent search; failing to only loses that. */
  function remember(text: string) {
    if (text === remembered.current) return;
    remembered.current = text;
    api
      .recordSearch(text)
      .then(setRecent)
      .catch(() => {});
  }

  function forget(text: string) {
    api
      .forgetSearch(text)
      .then(setRecent)
      .catch(() => {});
    input.current?.focus();
  }

  function clear() {
    api
      .clearSearches()
      .then(() => setRecent([]))
      .catch(() => {});
    setSelected(-1);
    input.current?.focus();
  }

  /** Runs an earlier search, as if typed and entered. */
  function pick(text: string) {
    setQuery(text);
    search(text);
    input.current?.focus();
  }

  const typing = query.trim() !== "" || browsable(only);
  const lower = query.trim().toLowerCase();
  const suggested: Suggestion[] =
    typing && !fresh
      ? [
          ...recent
            .filter((r) => r.toLowerCase().startsWith(lower) && r.toLowerCase() !== lower)
            .slice(0, SUGGESTED)
            .map((text): Suggestion => ({ kind: "recent", text })),
          ...wordsLike.map((word): Suggestion => ({ kind: "word", word })),
        ]
      : [];
  /** Takes a suggestion: a search made before is searched, a word ends the one being typed. */
  const take = (s: Suggestion) => (s.kind === "recent" ? pick(s.text) : complete(s.word));
  const recentShown = recent.slice(0, RECENT_SHOWN);

  function onKeyDown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      // Marked handled, so the app's own Escape (App.tsx) leaves it alone.
      e.preventDefault();
      onClose();
    } else if ((e.key === "ArrowDown" || e.key === "ArrowUp") && !typing) {
      e.preventDefault();
      const next = selected + (e.key === "ArrowDown" ? 1 : -1);
      setSelected(Math.min(recentShown.length - 1, Math.max(0, next)));
    } else if ((e.key === "ArrowDown" || e.key === "ArrowUp") && !fresh) {
      // Typed since the search: the arrows go through the suggestions; up from the first, back to what I typed.
      e.preventDefault();
      const next = selected + (e.key === "ArrowDown" ? 1 : -1);
      setSelected(Math.min(suggested.length - 1, Math.max(-1, next)));
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const next = selected + (e.key === "ArrowDown" ? 1 : -1);
      show(Math.min(list.length - 1, Math.max(0, next)), false);
    } else if (e.key === "Tab" && suggested[0] && e.target === input.current) {
      e.preventDefault();
      take(suggested[Math.max(0, selected)] ?? suggested[0]);
    } else if (e.key === "Enter" && !typing) {
      e.preventDefault();
      if (recentShown[selected]) pick(recentShown[selected]);
    } else if (e.key === "Enter") {
      e.preventDefault();
      // A result picked with the arrows: into it. A suggestion picked: taken.
      if (fresh && selected >= 0) return show(selected, true);
      if (!fresh && suggested[selected]) return take(suggested[selected]);
      if (!query.trim()) return;
      // Else Enter searches and asks for the answer (ASK-4), again if it is the search shown.
      search(query);
    }
  }

  return (
    <section data-search-page aria-label={t("Search")} className={`absolute inset-0 ${LAYER.search} flex flex-col bg-bg`} onKeyDown={onKeyDown}>
     {/* The page's own column and paddings (App.tsx, a day's header), so the box is where the day's Search field was pressed. */}
     <div className={`mx-auto flex min-h-0 w-full max-w-(--page-width) flex-1 flex-col ${isPhone ? "" : "pt-12 pr-(--page-gutter-text) pl-(--page-gutter)"}`}>
      {/* On a phone as tall as the day list's top row, with larger buttons for a finger; on a computer the day's field, grown to the column. */}
      <div className={`flex shrink-0 items-center gap-2 text-muted ${isPhone ? "h-14 border-b border-line px-3 text-lg" : "field-h rounded-full bg-hover px-4"}`}>
        {isPhone ? (
          <button title={t("Close search")} aria-label={t("Close search")} className="-ml-1 rounded p-2 hover:bg-line hover:text-fg" onClick={onClose}>
            <ArrowLeft size={22} />
          </button>
        ) : (
          <SearchIcon size={16} className="shrink-0" />
        )}
        <input
          ref={input}
          value={query}
          onChange={(e) => onType(e.target.value)}
          placeholder={t(TYPES.find((type) => type.only === only)!.search)}
          aria-label={t("Search")}
          // A phone's keyboard says Search on its Enter, which asks for the answer.
          enterKeyHint="search"
          spellCheck={false}
          className="min-w-0 flex-1 bg-transparent text-fg outline-none placeholder:text-muted"
        />
        {!isPhone && (
          <button title={t("Close search (Esc)")} className="rounded p-1 hover:bg-line hover:text-fg" onClick={onClose}>
            <X size={16} />
          </button>
        )}
      </div>
      <div className={`flex shrink-0 flex-wrap gap-1.5 pb-1 ${isPhone ? "px-3 pt-2.5 text-sm" : "pt-4 text-xs"}`} role="group" aria-label={t("Search in")}>
        {TYPES.map((type) => (
          <button
            key={type.label}
            aria-pressed={type.only === only}
            className={`rounded-full border px-2.5 py-1 ${
              type.only === only ? "border-accent bg-accent/15 text-fg" : "border-line text-muted hover:bg-hover hover:text-fg"
            }`}
            onClick={() => pickType(type.only)}
          >
            {t(type.label)}
          </button>
        ))}
      </div>
      {!ready && (
        <p className={`shrink-0 pt-2 text-xs text-muted ${isPhone ? "px-3" : ""}`}>{t("Search is still getting ready: some days may be missing.")}</p>
      )}
      {when && query.trim() === searched.trim() && (
        <div className={`flex shrink-0 pt-2 ${isPhone ? "px-3" : ""}`}>
          <span
            className="flex items-center gap-1 rounded border border-line py-0.5 pr-0.5 pl-1.5 text-xs text-muted"
            title={t(`"{phrase}" read as a time`, { phrase: when.phrase })}
          >
            <Calendar size={12} className="shrink-0" />
            {when.days}
            <button
              title={t(`Search "{phrase}" as words`, { phrase: when.phrase })}
              aria-label={t(`Search "{phrase}" as words`, { phrase: when.phrase })}
              className="rounded p-0.5 hover:bg-line hover:text-fg"
              onClick={removeWhen}
            >
              <X size={12} />
            </button>
          </span>
        </div>
      )}
      <div ref={rows} className={`min-h-0 flex-1 overflow-y-auto ${isPhone ? "p-1.5" : "-mx-2 pt-2 pb-8"}`}>
        {!typing && recentShown.length > 0 && (
          <div className={`flex items-center justify-between px-2 pt-1 pb-1 text-muted ${isPhone ? "text-sm" : "text-xs"}`}>
            <span>{t("Recent searches")}</span>
            <button title={t("Clear search history")} className="rounded px-1 hover:bg-line hover:text-fg" onClick={clear}>
              {t("Clear")}
            </button>
          </div>
        )}
        {!typing &&
          recentShown.map((text, i) => (
            <Earlier key={text} text={text} selected={i === selected} onPick={() => pick(text)} onForget={() => forget(text)} />
          ))}
        {suggested.map((s, i) =>
          s.kind === "recent" ? (
            <Earlier key={`recent ${s.text}`} text={s.text} selected={i === selected} onPick={() => pick(s.text)} onForget={() => forget(s.text)} />
          ) : (
            <button
              key={`word ${s.word}`}
              data-word={s.word}
              // The box keeps the keyboard: a press completes the word, and typing goes on.
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => complete(s.word)}
              className={`flex w-full items-center gap-2 rounded px-2 text-left text-fg hover:bg-hover ${isPhone ? "py-1.5 text-base" : "py-1 text-sm"} ${i === selected ? "bg-hover" : ""}`}
            >
              <SearchIcon size={isPhone ? 16 : 14} className="shrink-0 text-muted" />
              <span className="truncate">
                {query.slice(0, query.length - lastWord(query).length)}
                <strong>{s.word}</strong>
              </span>
            </button>
          ),
        )}
        {typing && !fresh && query.trim() && <p data-enter-hint className={`px-2 pt-2 text-muted ${isPhone ? "text-sm" : "text-xs"}`}>{isPhone ? t("Search to search") : t("Enter to search")}</p>}
        {/* The answer to what was searched, asked for with Enter, over the results it was read from; none: only the way on to today. */}
        {answer && typing && fresh && (
          <div data-search-answer={answer.state} className="px-2 pt-1 pb-3">
            {answer.state === "asking" && (
              // In the agent's colour, a turning circle before it: the wait is some seconds (the developer, 2026-12-12: too muted, and no sign of going on).
              <p role="status" className="flex items-center gap-2 rounded-r border-l-2 border-link bg-link/10 py-2 pr-2 pl-3 font-medium text-link">
                <LoaderCircle size={14} className="shrink-0 animate-spin" aria-hidden />
                {t("{agent} is looking for an answer…", { agent })}
              </p>
            )}
            {answer.state === "answered" && (
              // Drawn as the agent's reply in a thread is: its name in its colour, its line down the side.
              <div className="rounded-r border-l-2 border-link bg-link/10 py-2 pr-2 pl-3">
                <p className="pb-0.5 text-sm font-semibold text-link">{agent}</p>
                <AnswerText text={answer.text} onOpenLink={onOpenLink} />
              </div>
            )}
            {/* Always said, so a search with no answer isn't one still waited for; why, when it couldn't be asked. */}
            {answer.state === "none" && list.length > 0 && <p className="text-muted">{t("No answer in these results.")}</p>}
            {answer.state === "failed" && <p data-answer-failed className="text-muted">{t("{agent} couldn't be asked: {why}", { agent, why: answer.why })}</p>}
            {/* A word or two looked up: not asked, so no wait and no call; one press asks of these results. */}
            {answer.state === "skipped" && (
              <button data-ask-here className={`text-link hover:underline ${isPhone ? "text-sm" : "text-xs"}`} onClick={() => run(searchedRef.current, "force")}>
                {t("Ask {agent} →", { agent })}
              </button>
            )}
            {answer.state !== "asking" && answer.state !== "skipped" && (
              <button data-ask-today className={`mt-2 text-link hover:underline ${isPhone ? "text-sm" : "text-xs"}`} onClick={() => onAskToday(answerFor.current, answer.state === "answered" ? answer.text : null)}>
                {answer.state === "answered" ? t("Go on with {agent} on today →", { agent }) : t("Ask {agent} on today →", { agent })}
              </button>
            )}
          </div>
        )}
        {/* Under an answer, the results it was read from get their title (the developer, 2026-12-12). */}
        {answer && answer.state !== "skipped" && typing && fresh && list.length > 0 && <p data-results-title className="mx-2 border-t border-line pt-3 text-sm font-semibold text-fg">{t("Search results")}</p>}
        {/* With results or with none (the developer, 2026-12-24): what was searched went by words only, and where to change that. Over the results, so a long list doesn't push it out of sight. */}
        {nudge && fresh && !loading && searched && (
          <p data-meaning-nudge className="px-2 pt-1 pb-2 text-xs text-muted">
            {nudge.text}
            {nudge.action && (
              <button className="ml-2 text-link hover:underline" onClick={onMeaningSettings}>
                {nudge.action}
              </button>
            )}
          </p>
        )}
        {fresh && !loading && (searched || (browsable(only) && !query.trim())) && list.length === 0 && <p className="px-2 pt-2 text-muted">{t("Nothing found.")}</p>}
        {/* The pages asked for by name: the list of articles, the agent's memory files. */}
        {pages.map((page, k) => (
          <ResultButton key={`page ${page}`} selected={selected === k} onShow={(go) => show(k, go)}>
            <div data-page={page} className="flex items-center gap-1.5">
              {page === "articles" ? <BookOpen size={14} className="shrink-0 text-muted" /> : <Brain size={14} className="shrink-0 text-muted" />}
              <span className="text-fg">{page === "articles" ? t("Articles") : page}</span>
              <span className="truncate text-xs text-muted">{page === "articles" ? t("Your reading list") : t(MEMORY_HOLDS[page])}</span>
            </div>
          </ResultButton>
        ))}
        {/* What I had the agent memorize (memory/Facts.md): an answer in a line, so first. */}
        {shown.facts.length > 0 && <GroupHeading>{t("Facts")}</GroupHeading>}
        {shown.facts.map((f, k) => (
          <ResultButton key={`fact ${f.line}`} selected={at.facts + k === selected} onShow={(go) => show(at.facts + k, go)}>
            <div className="flex items-start gap-1.5">
              <Bookmark size={12} className="mt-1 shrink-0 text-muted" />
              <div className="min-w-0 flex-1">
                <Snippet pieces={f.snippet} />
              </div>
            </div>
          </ResultButton>
        ))}
        <More group="facts" total={shown.total.facts} shown={shown.facts.length} onUnfold={unfold} />
        {shown.notes.length > 0 && <GroupHeading>{t("Notes")}</GroupHeading>}
        {shown.notes.map((t, k) => noteRow(t, at.notes + k))}
        <More group="notes" total={shown.total.notes} shown={shown.notes.length} onUnfold={unfold} />
        {shown.reminders.length > 0 && <GroupHeading>{t("Reminders")}</GroupHeading>}
        {shown.reminders.map((r, j) => reminderRow(r, at.reminders + j))}
        <More group="reminders" total={shown.total.reminders} shown={shown.reminders.length} onUnfold={unfold} />
        {shown.plans.length > 0 && <GroupHeading>{t("Plan")}</GroupHeading>}
        {shown.plans.map((p, j) => planRow(p, at.plans + j))}
        <More group="plans" total={shown.total.plans} shown={shown.plans.length} onUnfold={unfold} />
        {shown.grouped && shown.days.length > 0 && <GroupHeading>{t("Days")}</GroupHeading>}
        {shown.days.map((result, j) => {
          const i = at.days + j;
          return (
            <Fragment key={`${result.date} ${result.kind} ${result.ordinal}`}>
              {!mixed && result.partial && !shown.days[j - 1]?.partial && (
                <p className="px-2 pt-3 pb-1 text-xs text-muted">{j === 0 ? t("Nothing has every word; some of them:") : t("Some of the words:")}</p>
              )}
              {dayRow(result, i)}
            </Fragment>
          );
        })}
        {shown.grouped && <More group="days" total={shown.total.days} shown={shown.days.length} onUnfold={unfold} />}
        {/* The articles kept from the web: after my own writing. With their type picked, the way to their list. */}
        {only === "articles" && (
          <button data-all-articles className={`flex items-center gap-1.5 px-2 pt-2 pb-1 text-muted hover:text-fg ${isPhone ? "text-sm" : "text-xs"}`} onClick={onArticles}>
            <BookOpen size={12} /> {t("All articles")}
          </button>
        )}
        {shown.grouped && shown.articles.length > 0 && <GroupHeading>{t("Articles")}</GroupHeading>}
        {shown.articles.map((a, j) => articleRow(a, at.articles + j))}
        <More group="articles" total={shown.total.articles} shown={shown.articles.length} onUnfold={unfold} />
        {shown.done.length > 0 && <GroupHeading>{t("Done reminders")}</GroupHeading>}
        {shown.done.map((r, j) => reminderRow(r, at.done + j))}
        <More group="done" total={shown.total.done} shown={shown.done.length} onUnfold={unfold} />
        {/* Found by meaning after the rest was shown: at the end, so nothing shown moves (PM-18). */}
        {shown.grouped && shown.late.length > 0 && <GroupHeading>{t("Related")}</GroupHeading>}
        {shown.late.map((row, k) =>
          row.kind === "note" ? noteRow(row.note, at.late + k) : row.kind === "day" ? <Fragment key={`late ${dayKey(row.day)}`}>{dayRow(row.day, at.late + k)}</Fragment> : null,
        )}
        {awaiting && searched && <p className={`px-2 pt-2 text-muted ${isPhone ? "text-sm" : "text-xs"}`}>{t("Looking for related results…")}</p>}
      </div>
     </div>
    </section>
  );
}

/**
 * The field that opens search, at the top right of a day, a note and the
 * Articles page (ASK-2): the same corner everywhere. `small` is its icon
 * alone, where the row has no room (a phone's row with a way back in it).
 */
export function SearchField({ onOpen, small = false, above }: { onOpen: () => void; small?: boolean; above?: ReactNode }) {
  if (small)
    return (
      <button data-search-field title={t("Search")} aria-label={t("Search")} className="ml-auto shrink-0 rounded-full p-2 text-muted hover:bg-accent/12 hover:text-fg" onClick={onOpen}>
        <SearchIcon size={20} />
      </button>
    );
  // A computer's field gives way before the day's title does: in a narrow page the date was cut while the field kept its width (2026-12-25).
  const field = (
    <button data-search-field title={t("Search")} className={`flex items-center gap-2 rounded-full bg-hover px-4 text-muted hover:text-fg ${above ? "" : "ml-auto"} field-h ${isPhone ? "min-w-0 flex-1 shrink basis-0" : "w-60 min-w-12 shrink-[9999]"}`} onClick={onOpen}>
      <SearchIcon size={isPhone ? 18 : 16} className="shrink-0" />
      <span className="truncate">{t("Search")}</span>
    </button>
  );
  // A line over the field, in its corner (the app's update, Update.tsx): the two as one column.
  return above ? (
    <div className="ml-auto flex min-w-0 shrink flex-col items-stretch gap-2.5">
      {above}
      {field}
    </div>
  ) : (
    field
  );
}

/**
 * What a new entry on today starts with when a search goes on there
 * (ASK-5), the cursor to be put at its end. With no answer: the question
 * as a request to the agent (`trigger`, the journal's first: `//`, or its
 * name), mine to add to or send. With an answer: what was searched and the
 * answer, quoted with its links, and under them the trigger alone, for
 * what I ask next; the agent starts from the quote. Until 2026-12-12 the
 * question came first and the quote under it: it read as a finished post
 * that repeated a question already answered, with only Ask left to press
 * (the developer).
 */
export function askText(trigger: string, question: string, answer: string | null): string {
  const asked = `${trigger}${/\w$/.test(trigger) ? " " : trigger.endsWith(" ") ? "" : " "}${question.trim()}`;
  if (!answer) return asked;
  const quoted = answer
    .trim()
    .split("\n")
    .map((line) => (line.trim() ? `> ${line}` : ">"))
    .join("\n");
  const mark = `${trigger}${trigger.endsWith(" ") ? "" : " "}`;
  return `> Search: ${question.trim()}\n>\n${quoted}\n\n${mark}`;
}

/** `[words](target)` and `**bold**`: the markdown an answer is written in (`agent/lookup.rs` writes its links). */
const MARKED = /\[([^\]]+)\]\(([^)\s]+)\)|\*\*([^*]+)\*\*/g;

/**
 * An answer's text: its paragraphs, its bold, and its links, each a press
 * that opens the log or the note it names. Drawn here, not by the editor:
 * a few sentences nothing is typed in.
 */
function AnswerText({ text, onOpenLink }: { text: string; onOpenLink: (target: string) => void }) {
  const line = (words: string) => {
    const out: ReactNode[] = [];
    let at = 0;
    for (const found of words.matchAll(MARKED)) {
      if (found.index > at) out.push(words.slice(at, found.index));
      const [, label, target, bold] = found;
      out.push(
        bold !== undefined ? (
          <strong key={found.index}>{bold}</strong>
        ) : (
          <button key={found.index} data-answer-link={target} className="text-link hover:underline" onClick={() => onOpenLink(target)}>
            {label}
          </button>
        ),
      );
      at = found.index + found[0].length;
    }
    if (at < words.length) out.push(words.slice(at));
    return out;
  };
  return (
    <div className="text-fg select-text">
      {text
        .split(/\n+/)
        .filter((p) => p.trim())
        .map((p, i) => (
          <p key={i} className={i ? "mt-1.5" : ""}>
            {line(p)}
          </p>
        ))}
    </div>
  );
}

/** An earlier search: picked to run it again, × to forget it. */
function Earlier({ text, selected, onPick, onForget }: { text: string; selected: boolean; onPick: () => void; onForget: () => void }) {
  return (
    // Larger on a phone, where the small text was hard to read.
    <div className={`group flex items-center rounded text-muted ${isPhone ? "text-base" : "text-sm"} ${selected ? "bg-hover" : "hover:bg-hover"}`}>
      <button data-earlier className={`flex min-w-0 flex-1 items-center gap-2 px-2 text-left outline-none ${isPhone ? "py-1.5" : "py-1"}`} onClick={onPick}>
        <History size={isPhone ? 16 : 14} className="shrink-0" />
        <span className="truncate text-fg">{text}</span>
      </button>
      <button
        title={t("Forget this search")}
        aria-label={t(`Forget "{text}"`, { text })}
        className={`mr-1 rounded p-0.5 hover:bg-line hover:text-fg ${selected ? "" : "invisible group-hover:visible"}`}
        onClick={onForget}
      >
        <X size={12} />
      </button>
    </div>
  );
}

/** A group's heading over its results, when more than one group has some (TOP-7). */
function GroupHeading({ children }: { children: string }) {
  // In the accent color, as a day's times are: the eye finds where a group starts among rows whose first lines are muted too.
  return <p className={`px-2 pt-3 pb-1 font-semibold text-accent ${isPhone ? "text-sm" : "text-xs"}`}>{children}</p>;
}

/** "3 more" under a group cut to its first few; nothing when all show. */
function More({ group, total, shown, onUnfold }: { group: Group; total: number; shown: number; onUnfold: (group: Group) => void }) {
  if (total <= shown) return null;
  return (
    <button className={`px-2 py-1 text-muted hover:text-fg ${isPhone ? "text-sm" : "text-xs"}`} onClick={() => onUnfold(group)}>
      {t("{n} more", { n: total - shown })}
    </button>
  );
}

/** A result's row: a click goes into it. */
function ResultButton({ selected, onShow, children }: { selected: boolean; onShow: (go: boolean) => void; children: ReactNode }) {
  return (
    <button
      data-result
      className={`block w-full rounded px-2 py-1.5 text-left outline-none ${selected ? "bg-hover" : "hover:bg-hover"}`}
      onClick={() => onShow(true)}
    >
      {children}
    </button>
  );
}

/** The words around a result's first match, the matches marked. */
function Snippet({ pieces }: { pieces: SearchPiece[] }) {
  return (
    <div className="line-clamp-3 text-sm break-words text-fg">
      {pieces.map((piece, j) =>
        piece.hit ? (
          <mark key={j} className="rounded-sm bg-search-hit text-fg">
            {piece.text}
          </mark>
        ) : (
          <span key={j}>{piece.text}</span>
        ),
      )}
    </div>
  );
}
