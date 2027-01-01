// The pod's agent (agent epic, AGT-1): its name, its backend and key, and
// what it has cost; its skills, each on or off (AGT-6). The agent lives on the pod, one per pod, shared by its
// journals; this only asks the pod (`api.agent*`) and shows its answer, so
// every device shows the same. The key goes to the pod once and never
// comes back.
//
// Two places: a quiet banner over today asking for its name, while the
// pod's agent has none, and the Agent section in settings. Both offer the
// same few names and a name of my own (`NamePicker`).
import { MEMORY_FILES, skillFile } from "./memory";
import { CostDetails } from "./CostDetails";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { ChevronLeft } from "lucide-react";
import { Modal, useUnsaved } from "./dialog";
import { isPhone } from "./device";
import { api, type AgentChange, type AgentInfo } from "./api";
import { buttonClass, errorText, shortTime } from "./Pairing";
import { CopyText } from "./PrivatePassword";
import { Fold } from "./Tools";
import { locale, msg, t, tr } from "./i18n";

/**
 * Whose key each provider's is, the models and the check: on a pod offered
 * Todayd's keys (a hosted one) they work as they come, so they are behind
 * one fold (beta-first-start.md, START-5), open by itself when a check
 * failed. On a pod of my own they are what must be set, and stay in view.
 */
function Advanced({ fold, open, onToggle, children }: { fold: boolean; open: boolean; onToggle: () => void; children: React.ReactNode }) {
  if (!fold) return <>{children}</>;
  return (
    <Fold id="agent-advanced" title={t("Advanced")} summary={open ? "" : t("Keys · Models")} open={open} onToggle={onToggle}>
      {children}
    </Fold>
  );
}

const inputClass = "min-w-0 flex-1 rounded border border-line bg-bg px-2 py-1";

/** Dollars in few words: cents, or "under a cent". */
function dollars(usd: number): string {
  if (usd === 0) return "$0";
  return usd < 0.01 ? t("under a cent") : `$${usd.toFixed(2)}`;
}

/** Todayd's credits to a tenth, rounded down so never more than is left (a credit is $0.10): "99.9 Todayd credits", none below zero. */
export function credits(left: number): string {
  const n = Math.max(0, Math.floor(left * 10 + 1e-9) / 10);
  const shown = n.toLocaleString(locale(), { maximumFractionDigits: 1 });
  return n === 1 ? t("{n} Todayd credit", { n: shown }) : t("{n} Todayd credits", { n: shown });
}

/**
 * What was spent, in dollars, on a pod with no credits. On one with Todayd's credits the app says
 * only how many are left, in its row above the keys (the developer, 2026-11-27: what matters to a
 * person is the credits left; no real money, and no sums beside it): nothing here.
 */
export function spent(c: AgentInfo["cost"], todayds: boolean): string {
  return todayds || c.credits ? "" : t("Cost today {today}, this month {month}.", { today: dollars(c.today), month: dollars(c.month) });
}

/**
 * Few credits are left (CRED-4): a quiet line says so. Under this many,
 * $2, a busy day's use, however many were ever granted: it was a tenth of
 * all the account's grants, so an account granted more each time warned
 * with more and more left (it now warns at a fixed number left).
 */
export const LOW_CREDITS = 20;
export function lowCredits(c: { left: number } | undefined): boolean {
  return c !== undefined && c.left < LOW_CREDITS;
}

/**
 * The name offered for the agent, the pod's own (`DEFAULT_NAME` in
 * `pod/src/agent/mod.rs`); "Other…" takes any name. One since 2026-12-25
 * (the developer: Iris and Salai were offered with it).
 */
export const AGENT_NAMES = ["Ada"];

/**
 * Each name's character in one line, shown once it is chosen: a summary of
 * what the pod's prompt gives it (`CHARACTERS` in `pod/src/agent/mod.rs`).
 */
export const AGENT_LINES: Record<string, string> = {
  Ada: msg("Exact and imaginative, after Ada Lovelace; names the pattern in what you're working on."),
};

/** A name of my own's character until I describe one (the pod's `PLAIN`). */
export const PLAIN_LINE = msg("Warm and plain-spoken; now and then points out something worth noticing in your day.");

/** The agent's character in one line: the one I described, else its name's. */
function characterLine(info: AgentInfo): string {
  return info.character || t(AGENT_LINES[info.name] || PLAIN_LINE);
}

/**
 * Its character in my words: empty, the name's applies, shown as the
 * placeholder. Saved on Enter or Save; Reset brings the name's back.
 */
/**
 * What starts a log that asks it (`triggers` in the journal's settings,
 * which sync): one to three words, `//`, its name and Hey by default (the
 * developer, 2026-11-10). Its name shows as it is now and is kept as
 * `{name}`, so a rename carries it along. Saved with Save or Enter, as the
 * character is.
 */
export function TriggersField(props: { name: string; triggers: string[]; onSave: (triggers: string[]) => void }) {
  const { name, triggers, onSave } = props;
  const shown = (list: string[]) => [0, 1, 2].map((i) => (list[i] === "{name}" ? name : (list[i] ?? "")));
  const [draft, setDraft] = useState(() => shown(triggers));
  const savedKey = JSON.stringify(shown(triggers));
  useEffect(() => setDraft(JSON.parse(savedKey)), [savedKey]);
  const list = draft.map((t) => t.trim()).filter(Boolean).map((t) => (name && t.toLowerCase() === name.toLowerCase() ? "{name}" : t));
  const dirty = JSON.stringify(draft.map((t) => t.trim())) !== savedKey && list.length > 0;
  useUnsaved(dirty);
  const save = () => dirty && onSave(list);
  return (
    <div className="flex min-w-0 flex-1 items-center gap-1.5">
      {draft.map((word, i) => (
        <input
          key={i}
          className={`${inputClass} w-0`}
          value={word}
          maxLength={30}
          aria-label={t("Trigger {n}", { n: i + 1 })}
          onChange={(e) => setDraft(draft.map((d, j) => (j === i ? e.target.value : d)))}
          onKeyDown={(e) => e.key === "Enter" && save()}
        />
      ))}
      {dirty && (
        <button className={buttonClass} onClick={save}>
          {t("Save")}
        </button>
      )}
    </div>
  );
}

function CharacterField(props: { info: AgentInfo; disabled?: boolean; onSave: (character: string) => void }) {
  const { info, disabled, onSave } = props;
  const saved = info.character ?? "";
  const [draft, setDraft] = useState(saved);
  useEffect(() => setDraft(saved), [saved]);
  const dirty = draft.trim() !== saved;
  useUnsaved(dirty);
  const save = () => dirty && onSave(draft.trim());
  return (
    <div className="flex min-w-0 flex-1 items-center gap-1.5">
      <input
        className={inputClass}
        value={draft}
        maxLength={300}
        placeholder={t(AGENT_LINES[info.name] ?? PLAIN_LINE)}
        aria-label={t("Its character")}
        disabled={disabled}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={(e) => e.key === "Enter" && save()}
      />
      {dirty ? (
        <button className={buttonClass} disabled={disabled} onClick={save}>
          {t("Save")}
        </button>
      ) : (
        saved && (
          <button className="text-xs text-muted hover:text-fg" disabled={disabled} onClick={() => onSave("")}>
            {t("Reset")}
          </button>
        )
      )}
    </div>
  );
}

const pill = "rounded-full border px-3 py-0.5 disabled:opacity-50";

/**
 * The names offered, one tap each, and "Other…" for a name of my own: a
 * field that names it on Enter or Name it. Used by the banner and settings,
 * so naming works the same in both.
 */
function NamePicker(props: { current: string | null; disabled?: boolean; onPick: (name: string) => void }) {
  const { current, disabled, onPick } = props;
  const custom = current !== null && !AGENT_NAMES.includes(current);
  // The field for my own name: open while the name is one of my own.
  const [typing, setTyping] = useState(custom);
  const [mine, setMine] = useState(custom ? current : "");
  useEffect(() => {
    if (current !== null && !AGENT_NAMES.includes(current)) {
      setTyping(true);
      setMine(current);
    }
  }, [current]);
  useUnsaved(typing && mine.trim() !== "" && mine.trim() !== current);
  const take = () => mine.trim() && mine.trim() !== current && onPick(mine.trim());
  return (
    <div className="flex min-w-0 flex-wrap items-center gap-1.5" role="group" aria-label={t("The agent's name")}>
      {AGENT_NAMES.map((n) => {
        const on = n === current;
        return (
          <button
            key={n}
            className={`${pill} ${on ? "border-accent bg-accent text-bg" : "border-line text-fg hover:bg-hover"}`}
            aria-pressed={on}
            disabled={disabled}
            onClick={() => {
              setTyping(false);
              if (!on) onPick(n);
            }}
          >
            {n}
          </button>
        );
      })}
      {typing ? (
        <>
          <input
            className="w-32 rounded border border-line bg-bg px-2 py-0.5 text-fg"
            value={mine}
            autoFocus={!custom}
            placeholder={t("Any name")}
            aria-label={t("A name of my own")}
            disabled={disabled}
            onChange={(e) => setMine(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && take()}
          />
          {mine.trim() !== current && (
            <button className={buttonClass} disabled={disabled || !mine.trim()} onClick={take}>
              {t("Name it")}
            </button>
          )}
        </>
      ) : (
        <button className={`${pill} border-line text-muted hover:text-fg`} disabled={disabled} onClick={() => setTyping(true)}>
          {t("Other…")}
        </button>
      )}
    </div>
  );
}

/** The free credits a new pod's agent starts with, on Todayd's keys; nothing on keys of one's own. */
function startCredits(info: AgentInfo): string {
  if (!info.offers_todayds) return "";
  const left = info.cost.credits?.left;
  return left && left > 0 ? t("You start with {credits}, free.", { credits: credits(left) }) : t("You start with free Todayd credits.");
}

/**
 * The dialog's one story, page to page (the developer, 2026-12-01: "connect the 4 pages with one example
 * narrative", a simple trip being planned): a post, a later thought in its thread, a question to the agent
 * there, and the thread become a note, which is what the app is for.
 */
const TRIP_POST = msg("Thinking about **Kyoto** this spring\n- see the cherry blossoms\n- stay near the old town\n- a day trip to Nara");
const TRIP_REPLY = msg("Checked the forecast: the blossoms peak around March 28. Going that week, 4 nights.");
const TRIP_ASK = msg("what shouldn't we miss in 4 days?");
const TRIP_KEEP = msg("Yes. And keep all of this in a note.");
const TRIP_KEPT = msg("Done: it's in Kyoto trip. I'll add to it as you write more.");
/** The note the thread became: every line of it from a post above. */
const TRIP_NOTE: [string, string][] = [
  [msg("When"), msg("the week of March 28, 4 nights")],
  [msg("Stay"), msg("near the old town")],
  [msg("See"), msg("the Philosopher's Path, Fushimi Inari, Nishiki market")],
  [msg("Day trip"), msg("Nara")],
];
/** What is left to do goes on the week's plan (2026-12-31): asked for in the same thread, and the plan as its page lists it. */
const TRIP_PLAN = msg("put booking the flights on Thursday");
const TRIP_PLANNED = msg("On Thursday's list: book the flights.");
const TRIP_WEEK: [string, string[]][] = [
  [msg("Any day"), [msg("Renew the passports")]],
  [msg("Thursday"), [msg("Book the flights")]],
];
const TRIP_ANSWER = msg("The Philosopher's Path for the blossoms, Fushimi Inari early, Nishiki market, and Nara for your day trip. Want a day-by-day plan?");

/** One post of a demo: its time, who wrote it (an agent's name, or mine), whether it is typed out or shows at once, and whether it is a reply. */
type DemoPost = {
  time: string;
  text: string;
  agent?: string;
  typed?: boolean;
  reply?: boolean;
  /** The thread's earlier posts, folded to one faint line: the pages before showed them. */
  earlier?: boolean;
  /** Not a post: a note as the agent keeps it, its title and its lines. */
  note?: { title: string; lines: [string, string][] };
  /** Not a post: the week's plan, its lists by their headings, each line a box. */
  plan?: [string, string[]][];
};

/**
 * Markdown as the log shows it, raw and styled: `**bold**` bold with its marks faint, and a list's `- ` faint at the
 * line's start (the log is styled markdown, not a preview: `areas/day-log.md`).
 */
function Styled({ text }: { text: string }) {
  return (
    <>
      {text.split("\n").map((line, i) => {
        const mark = /^- /.exec(line)?.[0] ?? "";
        const parts = line.slice(mark.length).split(/(\*\*[^*]+\*\*)/);
        return (
          <span key={i} className="block min-h-5">
            {mark && <span className="text-muted">{mark}</span>}
            {parts.map((p, j) =>
              p.startsWith("**") && p.endsWith("**") && p.length > 4 ? (
                <strong key={j}>
                  <span className="font-normal text-muted">**</span>
                  {p.slice(2, -2)}
                  <span className="font-normal text-muted">**</span>
                </strong>
              ) : (
                <span key={j}>{p}</span>
              ),
            )}
          </span>
        );
      })}
    </>
  );
}

/**
 * Posts as the log draws them, played once: each in turn, typed letter by letter or shown at once, a reply under
 * its post with the thread's border, an agent's name and tint in the link colour, times in the accent
 * (`Editor.tsx`). Shown whole, still, for someone who asks for less motion.
 */
function LogDemo({ posts, label, playing }: { posts: DemoPost[]; label: string; /** Its page is the one shown: it plays from then, and stays as it ended. */ playing: boolean }) {
  const still = typeof window !== "undefined" && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  // Which post is playing, and how much of it is typed.
  const [at, setAt] = useState(still ? posts.length : 0);
  const [typed, setTyped] = useState(0);
  useEffect(() => {
    if (still || !playing || at >= posts.length) return;
    const post = posts[at];
    if (!post.typed) {
      const next = window.setTimeout(() => (setAt(at + 1), setTyped(0)), at === 0 ? 300 : 700);
      return () => window.clearTimeout(next);
    }
    if (typed < post.text.length) {
      const key = window.setTimeout(() => setTyped(typed + 1), 40);
      return () => window.clearTimeout(key);
    }
    const next = window.setTimeout(() => (setAt(at + 1), setTyped(0)), 500);
    return () => window.clearTimeout(next);
  }, [at, typed, posts, still, playing]);
  return (
    <div className="mt-1 rounded border border-line bg-bg p-3 text-sm lg:p-4" data-agent="demo" aria-label={label}>
      <div aria-hidden className="flex flex-col gap-2">
        {posts.map((post, i) => {
          if (i > at) return null;
          if (post.earlier) {
            return (
              <p key={i} className="truncate text-xs text-muted">
                <span className="font-semibold">{post.time}</span> {post.text} …
              </p>
            );
          }
          if (post.note) {
            return (
              <div key={i} className="rounded border border-line bg-panel p-2.5" data-demo="note">
                <p className="mb-1 flex items-baseline gap-2">
                  <span className="font-semibold">{post.note.title}</span>
                  <span className="text-xs text-muted">{t("a note")}</span>
                </p>
                {/* What each line is about, then what the posts said of it: drawn plain, the log's marks left to the log. */}
                {post.note.lines.map(([about, said]) => (
                  <p key={about}>
                    <span className="font-semibold">{t(about)}</span> <span>{t(said)}</span>
                  </p>
                ))}
              </div>
            );
          }
          if (post.plan) {
            return (
              <div key={i} className="rounded border border-line bg-panel p-2.5" data-demo="plan">
                <p className="mb-1 flex items-baseline gap-2">
                  <span className="font-semibold">{t("This week")}</span>
                  <span className="text-xs text-muted">{t("the plan")}</span>
                </p>
                {post.plan.map(([list, rows]) => (
                  <div key={list} className="pt-1">
                    <p className="text-xs font-semibold text-muted">{t(list)}</p>
                    {rows.map((row) => (
                      <p key={row} className="flex items-center gap-2">
                        <span className="inline-block h-3 w-3 shrink-0 rounded-sm border border-muted" />
                        <span>{t(row)}</span>
                      </p>
                    ))}
                  </div>
                ))}
              </div>
            );
          }
          const text = i < at || !post.typed ? post.text : post.text.slice(0, typed);
          const head = (
            <p>
              {post.agent && <span className="mr-1.5 font-semibold text-link">{post.agent}</span>}
              <span className="text-xs font-semibold text-accent">{post.time}</span>
            </p>
          );
          const body = (
            <div>
              <Styled text={text} />
              {i === at && post.typed && typed < post.text.length && <span className="inline-block h-4 w-px animate-pulse bg-fg align-middle" />}
            </div>
          );
          return post.reply ? (
            <div key={i} className={`border-l-2 py-1 pl-2 ${post.agent ? "border-link/45 bg-link/5" : "border-line"}`}>
              {head}
              {body}
            </div>
          ) : (
            <div key={i}>
              {head}
              {body}
            </div>
          );
        })}
      </div>
    </div>
  );
}

/**
 * Said once the agent is named, in a dialog of pages that slide (the developer's try, 2026-12-01: the banner
 * over today held it all in two long lines, "sorta ugly"). The basics first: writing, with the little markdown
 * the log uses, then adding to an earlier post in its thread; then who the agent is and how to ask it; the thread
 * become a note, and what is left to do put on the week's plan; then the free credits, the welcome's lessons if
 * the pod added them (beta-first-start.md, "The lessons"), and a first question, which starts its tour
 * (core/guides/tour.md).
 *
 * A local journal's agent has it too, once a program is picked for it (`LocalAgentOffer`, LocalAgent.tsx): the
 * same story, with no character (its instructions give it none), no credits and no lessons, which a pod has.
 */
export function MeetDialog({
  name,
  character,
  credit,
  lessons,
  onClose,
}: {
  name: string;
  /** Its character in a line; empty where it has none to tell of. */
  character: string;
  /** The free credits it starts with, as a sentence; empty for none. */
  credit: string;
  lessons: boolean;
  onClose: () => void;
}) {
  const [page, setPage] = useState(0);
  const called = name.toLowerCase();
  const first = t("{name}, what can this app do for me?", { name: called });
  const pages = [
    // The basics first (the developer, 2026-12-01): writing, with the little markdown the log uses, then threads.
    <>
      <h2 className="text-lg font-semibold lg:text-xl">{t("Write as you go")}</h2>
      <p>{t("Jot thoughts down as they come. Each one gets its time.")}</p>
      <p className="text-xs text-muted">
        {tr("Plain text, with two marks: {bold} and {dash}for a list.", { bold: <span className="font-mono">**bold**</span>, dash: <span className="font-mono">- </span> })}
      </p>
      <LogDemo
        playing={page === 0}
        label={t("An example post: Thinking about Kyoto this spring, with a list: see the cherry blossoms, stay near the old town, a day trip to Nara.")}
        posts={[{ time: "09:12", typed: true, text: t(TRIP_POST) }]}
      />
    </>,
    <>
      <h2 className="text-lg font-semibold lg:text-xl">{t("Add to it later")}</h2>
      <p>{t("Come back to a thought any time: Reply… adds to it, right under it.")}</p>
      <LogDemo
        playing={page === 1}
        label={t("An example thread: the morning's post about Kyoto, and a reply in the afternoon: the blossoms peak around March 28, going that week, 4 nights.")}
        posts={[
          { time: "09:12", text: t(TRIP_POST) },
          { time: "14:40", typed: true, reply: true, text: t(TRIP_REPLY) },
        ]}
      />
    </>,
    <>
      <h2 className="text-lg font-semibold lg:text-xl">{t("Meet {name}", { name })}</h2>
      {character && <p className="text-muted">{character}</p>}
      <p data-agent="how">
        {tr("Start a post with {called} or {slashes} to ask {name}.", { called: <span className="font-semibold">{called}</span>, slashes: <span className="font-mono">//</span>, name })}
      </p>
      {/* Shown, not told (the developer's try, 2026-12-01: the page "feels too empty"). */}
      <LogDemo
        playing={page === 2}
        label={t("An example, in the same thread: {called}, {ask} {name} answers: {answer}", { called, ask: t(TRIP_ASK), name, answer: t(TRIP_ANSWER) })}
        posts={[
          // The thread so far, whole, as the pages before left it: the writing goes on from there.
          { time: "09:12", text: t(TRIP_POST) },
          { time: "14:40", reply: true, text: t(TRIP_REPLY) },
          { time: "14:41", typed: true, reply: true, text: `${called}, ${t(TRIP_ASK)}` },
          { time: "14:41", agent: name, reply: true, text: t(TRIP_ANSWER) },
        ]}
      />
    </>,
    // What the app is for (the developer, 2026-12-01: "An agent that turns quick bursts of thought into a living
    // knowledge base"): the story's end is the thread become a note.
    <>
      <h2 className="text-lg font-semibold lg:text-xl">{t("Quick thoughts become what you know")}</h2>
      <p data-agent="idea">
        {t("{name} turns bursts like these into notes: a knowledge base of your own, that grows as you write.", { name })}
      </p>
      <LogDemo
        playing={page === 3}
        label={t("The thread goes on: {keep} {name} answers: {kept} The note Kyoto trip then holds: {lines}.", { keep: t(TRIP_KEEP), name, kept: t(TRIP_KEPT), lines: TRIP_NOTE.map(([about, said]) => `${t(about)} ${t(said)}`).join("; ") })}
        posts={[
          { time: "09:12", earlier: true, text: t("Thinking about Kyoto this spring") },
          { time: "14:43", typed: true, reply: true, text: t(TRIP_KEEP) },
          { time: "14:43", agent: name, reply: true, text: t(TRIP_KEPT) },
          { time: "", text: "", note: { title: t("Kyoto trip"), lines: TRIP_NOTE } },
        ]}
      />
    </>,
    // What is left to do (2026-12-31): the week's plan, asked for in the same thread and shown as its page lists it.
    <>
      <h2 className="text-lg font-semibold lg:text-xl">{t("Plan the week")}</h2>
      <p data-agent="plan">{t("What's left to do goes on the week's plan: a list for each day, and today's shows on today.")}</p>
      <LogDemo
        playing={page === 4}
        label={t("The thread goes on: {called}, {plan} {name} answers: {planned} The week's plan then holds: {lists}.", { called, plan: t(TRIP_PLAN), name, planned: t(TRIP_PLANNED), lists: TRIP_WEEK.map(([list, rows]) => `${t(list)}: ${rows.map((row) => t(row)).join(", ")}`).join("; ") })}
        posts={[
          { time: "09:12", earlier: true, text: t("Thinking about Kyoto this spring") },
          { time: "14:45", typed: true, reply: true, text: `${called}, ${t(TRIP_PLAN)}` },
          { time: "14:45", agent: name, reply: true, text: t(TRIP_PLANNED) },
          { time: "", text: "", plan: TRIP_WEEK },
        ]}
      />
    </>,
    <>
      <h2 className="text-lg font-semibold lg:text-xl">{t("To start")}</h2>
      <div className="flex flex-col gap-2" data-agent="start">
        {credit && <p>{credit}</p>}
        {lessons && <p>{t("Each morning this week at 8, {name} shows you one thing Todayd can do.", { name })}</p>}
        <p>
          {t("Try now:")} <span className="font-semibold">"{first}"</span> <CopyText text={first} />
        </p>
      </div>
    </>,
  ];
  const last = page === pages.length - 1;
  // The dialog is as tall as the page shown, not as the tallest (the developer's screenshots, 2026-12-01: the
  // short pages were mostly empty): the shown page is measured, again as its demo grows, and the height eased.
  const shownPage = useRef<HTMLDivElement | null>(null);
  const [height, setHeight] = useState<number | null>(null);
  useLayoutEffect(() => {
    const el = shownPage.current;
    if (!el) return;
    const measure = () => setHeight(el.offsetHeight || null);
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(measure);
    watch.observe(el);
    return () => watch.disconnect();
  }, [page]);
  return (
    // A click outside does nothing (the developer, 2026-12-31: one beside the dialog and the tutorial was gone, with
    // no way back to it): it is left by Done at its end, or by Skip.
    <Modal busy onCancel={onClose} className="items-center p-6 max-sm:p-3">
      {/* In a wide window it is a step wider and roomier, its text the same (the developer, 2026-12-31: at a phone's size it was lost in a wide desktop window; twice that with larger text was too large). */}
      <div role="dialog" aria-label={t("Meet {name}", { name })} className="w-full max-w-sm overflow-hidden rounded-lg border border-line bg-panel lg:max-w-lg" data-agent="name">
        {/* The pages side by side, the track moved by one page's width: a slide, with no library. */}
        {/* Never taller than the screen: on a small phone the tallest page scrolls inside, the buttons staying in view. */}
        <div className="max-h-[calc(100dvh-7rem)] overflow-x-hidden overflow-y-auto transition-[height] duration-300 ease-out" style={height ? { height } : undefined}>
          <div className="flex items-start transition-transform duration-300 ease-out" style={{ transform: `translateX(-${page * 100}%)` }}>
            {pages.map((content, i) => (
              <div key={i} ref={i === page ? shownPage : undefined} className="flex w-full shrink-0 flex-col gap-3 p-5 lg:gap-4 lg:p-7" aria-hidden={i !== page} inert={i !== page}>
                {content}
              </div>
            ))}
          </div>
        </div>
        <div className="flex items-center gap-3 border-t border-line px-5 py-3 lg:px-7">
          <div className="flex gap-1.5" aria-label={t("Page {page} of {pages}", { page: page + 1, pages: pages.length })}>
            {pages.map((_, i) => (
              <span key={i} className={`h-1.5 w-1.5 rounded-full ${i === page ? "bg-accent" : "bg-line"}`} />
            ))}
          </div>
          {!last && (
            <button className="ml-auto text-xs text-muted hover:text-fg" onClick={onClose}>
              {t("Skip")}
            </button>
          )}
          {page > 0 && (
            <button className={`${last ? "ml-auto" : ""} text-xs text-muted hover:text-fg`} onClick={() => setPage(page - 1)}>
              {t("Back")}
            </button>
          )}
          <button className={buttonClass} autoFocus onClick={() => (last ? onClose() : setPage(page + 1))}>
            {last ? t("Done") : t("Next")}
          </button>
        </div>
      </div>
    </Modal>
  );
}

/**
 * Asks for the agent's name while the pod's agent has none: one line over
 * today. A name is one tap, so no device asks again.
 */
export function AgentNameBanner(props: { onInfo?: (info: AgentInfo) => void }) {
  const [info, setInfo] = useState<AgentInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  // The name just chosen, while its line is shown; closed by its ×.
  const [met, setMet] = useState<string | null>(null);
  // The pod gave the journal the welcome's lessons as it was named.
  const [lessons, setLessons] = useState(false);

  useEffect(() => {
    api.agentStatus().then(setInfo, () => setInfo(null));
  }, []);

  async function save(chosen: string) {
    setError(null);
    try {
      const named = await api.agentChange({ name: chosen });
      setLessons(!!named.lessons);
      setMet(named.name);
      setInfo(named);
      props.onInfo?.(named);
    } catch (e) {
      setError(errorText(e));
    }
  }

  if (met && info) return <MeetDialog name={met} character={characterLine(info)} credit={startCredits(info)} lessons={lessons} onClose={() => setMet(null)} />;
  if (!info || info.named) return null;
  return (
    <div className="flex shrink-0 flex-wrap items-center gap-2 border-y border-line bg-panel px-4 py-2 text-muted" data-agent="name">
      <span>{t("Your pod has an agent to answer you. Name it:")}</span>
      <NamePicker current={null} onPick={(n) => void save(n)} />
      {error && <span className="text-xs text-danger">{error}</span>}
    </div>
  );
}

type Busy = "save" | "check" | null;

/** Brave's key, for the web's search, among the keys (`key_sources`). */
const SEARCH = "brave";
/** X's key, for long posts read whole, among the keys as Brave's is; the web works without it. */
const X = "x";

/** A provider's key Todayd's (in credits) or my own (in dollars), CRED-5: two small choices beside its row. */
function KeySource(props: { todayds: boolean; name: string; disabled: boolean; onChange: (to: "todayd" | "own") => void }) {
  const choice = (to: "todayd" | "own", label: string) => {
    const on = (to === "todayd") === props.todayds;
    return (
      <button
        role="radio"
        aria-checked={on}
        className={`px-2 py-0.5 ${on ? "bg-accent/15 font-medium text-fg" : "text-muted hover:text-fg"}`}
        disabled={props.disabled}
        onClick={() => !on && props.onChange(to)}
      >
        {label}
      </button>
    );
  };
  return (
    <span role="radiogroup" aria-label={t("Whose {name} key", { name: props.name })} className="flex shrink-0 overflow-hidden rounded border border-line text-xs">
      {choice("todayd", t("Todayd's"))}
      {choice("own", t("My own key"))}
    </span>
  );
}

/**
 * Settings' Agent section: name, model, key, the backend's check, the cost,
 * and the skills, each a link to its file. `onInfo` hears each answer from the pod, so a
 * rename reaches the replies' headers at once. `onOpenMemory` opens one of
 * its memory files (MEM-4).
 */
export function AgentSettings(props: {
  onInfo?: (info: AgentInfo) => void;
  onOpenMemory?: (name: string) => void;
  /** The journal's triggers (`{name}` for its name), and saving them. */
  triggers?: string[];
  onTriggers?: (triggers: string[]) => void;
  /** Whether the pod keeps this journal's prompts, and setting it (CRED-8). */
  keepPrompts?: boolean;
  onKeepPrompts?: (on: boolean) => void;
}) {
  // `undefined`: still asking; `null`: no agent to show (`why` says why).
  const [info, setInfo] = useState<AgentInfo | null | undefined>(undefined);
  const [why, setWhy] = useState<string | null>(null);
  // The key as typed; `null` while its field is closed.
  const [key, setKey] = useState<string | null>(null);
  // Whose key the open field is for (`AgentInfo.keys`).
  const [keyFor, setKeyFor] = useState("");
  const [busy, setBusy] = useState<Busy>(null);
  // This journal's skills, built in and my own, by name (`journal_skills`).
  const [skills, setSkills] = useState<{ name: string; title: string; mine: boolean }[]>([]);
  useEffect(() => {
    api.journalSkills().then(setSkills, () => setSkills([]));
  }, []);
  const [error, setError] = useState<string | null>(null);
  // The cost in detail, opened from the cost line (the developer, 2026-11-08).
  const [costShown, setCostShown] = useState(false);
  /** Advanced, on a pod with Todayd's keys: opened by me. */
  const [advanced, setAdvanced] = useState(false);
  /** In it, the keys' rows and the models' pickers, each one row while all are as they came: opened by Change…. */
  const [keysOpen, setKeysOpen] = useState(false);
  const [modelsOpen, setModelsOpen] = useState(false);
  useUnsaved(!!key?.trim());
  const { onInfo } = props;
  function took(next: AgentInfo) {
    setInfo(next);
    onInfo?.(next);
  }

  useEffect(() => {
    api.agentStatus().then(took, (e) => {
      setInfo(null);
      setWhy(
        typeof e === "object" && e && "kind" in e && e.kind === "not_connected"
          ? t("The agent lives on a pod: connect this device to one, above, to have it.")
          : typeof e === "object" && e && "kind" in e && e.kind === "no_agent"
            ? errorText(e)
            : t("The pod can't be asked about its agent now. {error}", { error: errorText(e) }),
      );
    });
  }, []);

  async function run(kind: Busy, call: () => Promise<AgentInfo>) {
    setBusy(kind);
    setError(null);
    try {
      took(await call());
      return true;
    } catch (e) {
      setError(errorText(e));
      return false;
    } finally {
      setBusy(null);
    }
  }

  const change = (c: AgentChange) => run("save", () => api.agentChange(c));

  async function saveKey() {
    if (!key?.trim()) return;
    // Brave's key is the web's: no model to check it with.
    if (keyFor === SEARCH) {
      if (await change({ search_key: key })) setKey(null);
      return;
    }
    if (keyFor === X) {
      if (await change({ x_key: key })) setKey(null);
      return;
    }
    // A new key is checked at once: the answer is what tells it works.
    // An older pod has one key and isn't told whose.
    if (await change(info?.keys?.length ? { key, key_provider: keyFor } : { key })) {
      setKey(null);
      await run("check", api.agentCheck);
    }
  }

  // A provider's key Todayd's or my own (CRED-5); my own with none saved
  // opens its field at once.
  async function source(provider: string, to: "todayd" | "own", saved: boolean) {
    if (!(await change({ key_sources: { [provider]: to } }))) return;
    if (to === "own" && !saved) {
      setKeyFor(provider);
      setKey("");
    } else if (to === "todayd" && provider !== SEARCH && provider !== X) {
      await run("check", api.agentCheck);
    }
  }

  if (info === undefined) return null;
  if (info === null) {
    return (
      <Section>
        <p className="text-xs text-muted">{why}</p>
      </Section>
    );
  }
  const check = info.check;
  // One key per provider of its models: a second row only when they
  // differ; then Brave's for the web's search while the web is on.
  const keys: { provider: string; name: string; has_key: boolean; todayds?: boolean; optional?: boolean }[] = info.keys?.length ? [...info.keys] : [{ provider: info.provider, name: "Anthropic", has_key: info.has_key }];
  if (info.skills.some((s) => s.name === "web" && s.on)) {
    keys.push({ provider: SEARCH, name: "Brave", has_key: !!info.has_search_key, todayds: info.search_todayds });
    // X's last: nothing needs it, so none of my own is no error.
    keys.push({ provider: X, name: "X", has_key: !!info.has_x_key, todayds: info.x_todayds, optional: true });
  }
  const keyHelp: Record<string, [string, string]> = {
    anthropic: ["sk-ant-…", t("An Anthropic API key, from console.anthropic.com.")],
    google: ["AIza…", t("A Gemini API key, from aistudio.google.com. On a project with billing: Google may use what a free key sends to improve its products.")],
    [SEARCH]: ["BSA…", t("A Brave Search key, from api-dashboard.search.brave.com (a free plan has about 2,000 searches a month); $5 per 1,000 searches on a paid one.")],
    [X]: ["Bearer token", t("An X API bearer token, from console.x.com, with credits bought there. A post on X is read free; only a long one, which X cuts short, is read whole with this key, at $0.005 a post.")],
  };
  // On Todayd's keys with nothing changed, the keys are one row and the models one (the developer, 2027-01-01:
  // four rows of "Todayd's / My own key" and three models with a paragraph each, all saying "as it came").
  // A key of my own, a model I picked, or Change… shows them all, as a pod of my own always does.
  const keysAsOne = !!info.offers_todayds && !keysOpen && key === null && keys.every((k) => k.todayds);
  const asCame = (value: string | undefined, choices: { id: string }[] | undefined) => !choices?.length || choices.length === 1 || value === "recommended";
  const modelsAsOne =
    !!info.offers_todayds &&
    !modelsOpen &&
    !info.to_recommended?.length &&
    asCame(info.model, info.models) &&
    asCame(info.chat_model || info.model, info.chat_models?.length ? info.chat_models : info.models) &&
    (!info.decision_models?.length || (info.decision_required && info.decision_models.length === 1) || info.decision_model === "recommended");
  const asOne = (id: string, label: string, value: string, open: () => void) => (
    <div className="mt-3 flex items-center gap-3" data-agent={id}>
      <span className="w-24 shrink-0">{label}</span>
      <span className="min-w-0 flex-1 text-muted">{value}</span>
      <button className={buttonClass} aria-expanded={false} onClick={open}>
        {t("Change…")}
      </button>
    </div>
  );
  return (
    <>
    {/* What used the credits, on a page of its own in the section's place (the developer, 2027-01-01: two tables
        unrolled in the middle of the agent's settings). The settings stay in the page under it, hidden, so a
        key half typed isn't lost. */}
    {costShown && (
      <section className="pt-4" data-agent="cost-page">
        <button className="-ml-1 flex items-center gap-1 rounded px-1 py-0.5 text-sm text-muted hover:bg-hover hover:text-fg" data-agent="cost-back" onClick={() => setCostShown(false)}>
          <ChevronLeft size={14} />
          {t("Agent")}
        </button>
        <h3 className="pt-3 text-xs font-semibold tracking-wide text-muted uppercase">{info.cost.credits || info.offers_todayds ? t("Credits") : t("Cost")}</h3>
        {info.cost.credits && <p className="pt-1 font-medium">{t("{credits} left", { credits: credits(info.cost.credits.left) })}</p>}
        <CostDetails inCredits={!!info.cost.credits || !!info.offers_todayds} />
      </section>
    )}
    <div className={costShown ? "hidden" : undefined}>
    <Section>
      <div className="flex items-center gap-3">
        <span className="w-24 shrink-0">{t("Name")}</span>
        <NamePicker current={info.name} disabled={busy !== null} onPick={(name) => void change({ name })} />
      </div>
      {props.triggers && props.onTriggers && (
        <>
          <div className="mt-3 flex items-center gap-3">
            <span className="w-24 shrink-0">{t("Ask with")}</span>
            <TriggersField name={info.name} triggers={props.triggers} onSave={props.onTriggers} />
          </div>
          <p className="mt-1.5 text-xs text-muted">{t("A log that starts with one of these asks {name}, in any case. Up to three, for this journal; its name follows a rename.", { name: info.name })}</p>
        </>
      )}
      <div className="mt-3 flex items-center gap-3" title={t("How it talks: empty, its name's.")}>
        <span className="w-24 shrink-0">{t("Character")}</span>
        <CharacterField info={info} disabled={busy !== null} onSave={(character) => void change({ character })} />
      </div>
      {/* The balance first, in the text's own weight (the developer, 2026-11-27: what matters to
          the person in highlight): the warning colour under `LOW_CREDITS`, the danger's at none. Then
          whose key each provider's is, above the models it prices. */}
      {info.cost.credits && (
        <div className="mt-3 flex flex-wrap items-baseline gap-x-3 gap-y-1" data-agent="credits">
          <span className="w-24 shrink-0">{t("Credits")}</span>
          <span className={`font-medium ${info.cost.credits.left <= 0 ? "text-danger" : lowCredits(info.cost.credits) ? "text-warning" : "text-fg"}`} data-agent="credits-left">
            {t("{credits} left", { credits: credits(info.cost.credits.left) })}
          </span>
          {/* What used them, beside the balance it explains: as a muted line under the check it went unseen (the developer, 2026-11-29). */}
          <button className="text-sm text-accent hover:underline" data-agent="cost" onClick={() => setCostShown(true)}>
            {t("Details")}
          </button>
          {lowCredits(info.cost.credits) && (
            <span className={`text-xs ${info.cost.credits.left <= 0 ? "text-danger" : "text-warning"}`} data-agent="credits-low">
              {info.cost.credits.left <= 0 ? t("Todayd's credits have run out: more come from the person who invited you.") : t("Few credits are left: more come from the person who invited you.")}
            </span>
          )}
        </div>
      )}
      <Advanced fold={!!info.offers_todayds} open={advanced || !!check?.error} onToggle={() => setAdvanced(!advanced)}>
      {keysAsOne && asOne("keys", t("Keys"), t("Todayd's"), () => setKeysOpen(true))}
      {!keysAsOne && keys.map((k) => {
        const open = key !== null && keyFor === k.provider;
        const [placeholder, help] = keyHelp[k.provider] ?? ["", t("{name}'s API key.", { name: k.name })];
        return (
          <div key={k.provider}>
            <div className="mt-3 flex flex-wrap items-center gap-x-3 gap-y-1.5" data-key={k.provider}>
              <span className="w-24 shrink-0">{keys.length > 1 ? t("{name} key", { name: k.name }) : t("Key")}</span>
              {info.offers_todayds && (
                <KeySource todayds={!!k.todayds} name={k.name} disabled={busy !== null} onChange={(to) => void source(k.provider, to, k.has_key)} />
              )}
              {k.todayds ? (
                <span className="flex-1" />
              ) : !open ? (
                <>
                  <span className={`flex-1 ${k.has_key || k.optional || keys.length === 1 ? "text-muted" : "text-danger"}`}>
                    {k.has_key ? t("Saved on the pod") : k.optional ? t("Optional: reads long posts whole") : k.provider === SEARCH ? t("Needed to search the web") : keys.length > 1 ? t("Needed for the {name} model", { name: k.name }) : t("None yet")}
                  </span>
                  <button
                    className={buttonClass}
                    onClick={() => {
                      setKeyFor(k.provider);
                      setKey("");
                    }}
                  >
                    {k.has_key ? t("Replace…") : t("Add…")}
                  </button>
                </>
              ) : (
                <>
                  <input
                    className={`${inputClass} basis-40`}
                    type="password"
                    aria-label={t("{name} key", { name: k.name })}
                    placeholder={placeholder}
                    autoFocus
                    value={key}
                    onChange={(e) => setKey(e.target.value)}
                    onKeyDown={(e) => e.key === "Enter" && void saveKey()}
                  />
                  <button className={buttonClass} disabled={busy !== null || !key.trim()} onClick={() => void saveKey()}>
                    {t("Save")}
                  </button>
                  <button className={buttonClass} disabled={busy !== null} onClick={() => setKey(null)}>
                    {t("Cancel")}
                  </button>
                </>
              )}
            </div>
            {open && (
              <p className="mt-1.5 text-xs text-muted">
                {help} {t("It goes to the pod and stays there: no device gets it back, and it is never written in a journal.")}
              </p>
            )}
          </div>
        );
      })}

      {!!info.to_recommended?.length && (
        <p className="mt-1.5 text-xs text-muted" data-agent="to-recommended">
          {info.to_recommended.length > 1
            ? t("{models} aren't on Todayd's credits: Recommended answers in their place.", { models: info.to_recommended.join(` ${t("and")} `) })
            : t("{models} isn't on Todayd's credits: Recommended answers in its place.", { models: info.to_recommended.join(` ${t("and")} `) })}
        </p>
      )}

      {modelsAsOne && asOne("models", t("Models"), t("Recommended"), () => setModelsOpen(true))}
      {!modelsAsOne && (
      <>
      {/* Two models (the developer, 2026-11-05): the conversation model answers
          first; an answer that needs a tool goes to the reasoning model. */}
      {(
        [
          [t("Reasoning"), "model", info.model, t("Answers that look things up or change text, with tools."), info.recommended?.model, info.models, t("Reasoning model")],
          [
            t("Conversation"),
            "chat_model",
            info.chat_model || info.model,
            t("Plain replies in a thread; a cheaper model does well here."),
            info.recommended?.chat_model,
            info.chat_models?.length ? info.chat_models : info.models,
            t("Conversation model"),
          ],
        ] as const
      ).map(([label, field, value, hint, recommended, choices, named]) => (
        <label key={field} className={PICKER} title={hint}>
          <span className={isPhone ? undefined : "w-24 shrink-0"}>{label}</span>
          {/* One choice is no choice: said as text (Todayd's keys converse with Haiku alone, 2026-12-01). */}
          {choices.length === 1 ? (
            <span className="min-w-0 flex-1 px-2 py-1" aria-label={named} data-agent-model={field}>
              {recommendedLabel(choices[0], recommended)}
            </span>
          ) : (
            <select
              className={`min-w-0 rounded border border-line bg-bg px-2 py-1 ${isPhone ? "" : "flex-1"}`}
              aria-label={named}
              value={value}
              disabled={busy !== null}
              onChange={(e) => void change({ [field]: e.target.value })}
            >
              {choices.map((m) => (
                <option key={m.id} value={m.id}>
                  {recommendedLabel(m, recommended)}
                </option>
              ))}
            </select>
          )}
        </label>
      ))}
      <p className="mt-1.5 text-xs text-muted">
        {t("Reasoning for answers that use tools, Conversation for plain replies.")}{" "}
        {!info.in_credits
          ? t("Priced in dollars per million tokens in and out.")
          : keys.some((k) => k.provider !== SEARCH && k.provider !== X && !k.todayds)
            ? t("On Todayd's keys, priced in credits for an answer that uses tools; on your own, in dollars per million tokens in and out.")
            : t("Priced in credits for an answer that uses tools.")}
      </p>
      {/* A decision model (2026-11-13, a trial): it answers yes or no with a
          probability and writes nothing, so it has a list of its own. Not
          shown by a pod that has none. */}
      {!!info.decision_models?.length && (
        <>
          <label className={PICKER} title={t("A quick yes or no, in a fraction of a second, for a fraction of a cent. What you ask the agent is sent to this model's provider.")}>
            <span className={isPhone ? undefined : "w-24 shrink-0"}>{t("Decision")}</span>
            {/* Always one on Todayd's keys (the developer, 2026-12-01): no None, and one model is said as text. */}
            {info.decision_required && info.decision_models.length === 1 ? (
              <span className="min-w-0 flex-1 px-2 py-1" aria-label={t("Decision model")} data-agent-model="decision_model">
                {recommendedLabel(info.decision_models[0], info.recommended?.decision_model)}
              </span>
            ) : (
              <select
                className={`min-w-0 rounded border border-line bg-bg px-2 py-1 ${isPhone ? "" : "flex-1"}`}
                aria-label={t("Decision model")}
                value={info.decision_model ?? ""}
                disabled={busy !== null}
                onChange={(e) => void change({ decision_model: e.target.value })}
              >
                {!info.decision_required && <option value="">{t("None")}</option>}
                {info.decision_models.map((m) => (
                  <option key={m.id} value={m.id}>
                    {recommendedLabel(m, info.recommended?.decision_model)}
                  </option>
                ))}
              </select>
            )}
          </label>
          {info.decision_model && <p className="mt-1.5 text-xs text-muted">{t("Judges whether what you ask needs a tool: if so, the reasoning model answers at once, without the conversation model trying first.")}</p>}
        </>
      )}
      </>
      )}

      <div className="mt-3 flex items-center gap-3 text-xs" data-agent="check">
        <span className={`min-w-0 flex-1 select-text ${check?.error ? "text-danger" : "text-muted"}`}>
          {busy === "check"
            ? t("Asking {name}…", { name: info.name })
            : check?.said
              ? t("{name} answered {time}: “{said}”", { name: info.name, time: shortTime(check.time), said: check.said })
              : check?.error
                ? t("No answer {time}: {error}", { time: shortTime(check.time), error: check.error })
                : info.has_key
                  ? t("Not checked since the model or key changed.")
                  : t("{name} needs a key to answer.", { name: info.name })}
        </span>
        {/* My own key failed: Todayd's offered, never taken by itself (CRED-5). */}
        {busy !== "check" && check?.error && check.instead && (
          <button className={buttonClass} disabled={busy !== null} onClick={() => void source(check.instead!, "todayd", true)}>
            {t("Use Todayd's instead")}
          </button>
        )}
        <button className={buttonClass} disabled={busy !== null || !info.has_key} onClick={() => void run("check", api.agentCheck)}>
          {t("Check")}
        </button>
      </div>
      </Advanced>
      {/* With a balance its Details sit beside it, above. */}
      {!info.cost.credits && (
        <p className="mt-1.5 flex items-center gap-2 text-xs text-muted" data-agent="cost">
          {spent(info.cost, !!info.offers_todayds) && <span>{spent(info.cost, !!info.offers_todayds)}</span>}
          <button className="text-accent hover:underline" onClick={() => setCostShown(true)}>
            {spent(info.cost, !!info.offers_todayds) ? t("Details") : t("What used the credits")}
          </button>
        </p>
      )}
      {error && <p className="mt-1.5 text-xs text-danger select-text">{error}</p>}

      {/* What it remembers: each file opens in place of the day. */}
      {props.onOpenMemory && (
        <p className="mt-3 text-xs text-muted" data-memory-files>
          {t("What it remembers:")}{" "}
          {MEMORY_FILES.map((name, i) => (
            <span key={name}>
              {i > 0 && " · "}
              <button className="underline-offset-2 hover:text-fg hover:underline" onClick={() => props.onOpenMemory?.(name)}>
                {name}
              </button>
            </span>
          ))}
        </p>
      )}

      {/* Each skill opens as its markdown, to read and change; the agent can change or write one too (the developer, 2026-11-12). Its tools are in settings' Tools section (Tools.tsx). */}
      {/* A row like Name and Key above: its label in their column and type (the developer, 2026-11-12: a small muted heading read as a different kind of thing). */}
      <div className="mt-3 flex items-baseline gap-3">
      <span className="w-24 shrink-0">Skills</span>
      <p className="min-w-0 flex-1" data-skills>
        {skills.length === 0
          ? t("None yet.")
          : skills.map((skill, i) => (
              <span key={skill.name}>
                {i > 0 && " · "}
                {props.onOpenMemory ? (
                  <button className="underline decoration-line underline-offset-2 hover:decoration-fg" title={t("Open this skill to read or change it")} onClick={() => props.onOpenMemory?.(skillFile(skill.name))}>
                    {skill.title}
                  </button>
                ) : (
                  skill.title
                )}
              </span>
            ))}
      </p>
      </div>
      <p className="mt-1.5 text-xs text-muted" data-skills-how>
        {t("A skill is instructions for one job. Open one to read or change it, or ask {name} to change it or write a new one: \"write me a skill for my weekly review\".", { name: info.name })}
      </p>
      <p className="mt-3 text-xs text-muted">
        {t("One agent per pod, shared by every journal on it.")}
      </p>
      {/* For a developer who wants to read them (CRED-8): rare, so small and muted; on a computer, where they are kept. */}
      {!isPhone && props.onKeepPrompts && !info.offers_todayds && (
        <label className="mt-2 flex items-center gap-1.5 text-xs text-muted" data-agent="keep-prompts" title={t("Lines of JSON, a part per session: docs/areas/prompts.md in Todayd's repo says how to read them")}>
          <input type="checkbox" checked={props.keepPrompts ?? false} onChange={(e) => props.onKeepPrompts?.(e.target.checked)} />
          {t("Keep the prompts sent to the models: 7 days, in this journal's .todayd/prompts/, on your computers")}
        </label>
      )}
    </Section>
    </div>
    </>
  );
}

function Section(props: { children: React.ReactNode }) {
  return (
    <section className="pt-4">
      {/* On a phone the tab above says it. */}
      {!isPhone && <h3 className="pb-2 text-xs font-semibold tracking-wide text-muted uppercase">{t("Agent")}</h3>}
      {props.children}
    </section>
  );
}

/** A model's picker and its name: on a phone the name stands over it, since beside it a model's own name was cut short. */
const PICKER = `mt-3 flex ${isPhone ? "flex-col items-stretch gap-1" : "items-center gap-3"}`;

/**
 * A model's line in a picker: "Recommended" with the model it stands for now (CRED-2: Todayd's default on Todayd's
 * keys). A pod since 2026-12-01 names it in the label itself, with its cost; an older one sends only "Recommended".
 */
function recommendedLabel(m: { id: string; label: string }, now: string | undefined): string {
  return m.id === "recommended" && m.label === "Recommended" && now ? `Recommended: ${now}` : m.label;
}
