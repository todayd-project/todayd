// Settings' Tools section (the developer, 2026-11-12): what the agent can
// use, in a few rows rather than a list of every tool.
//
// - The web has a row of its own: a switch and its search key.
// - Python and workflows each have a switch under it, in the open (the
//   developer, 2027-01-01: a fold named Advanced opened to two switches).
// - Connections folds what comes in from outside: my calendar and the
//   markets, each with its settings, and on a journal with a pod my Gmail
//   (docs/epics/gmail.md), whose app password is kept on the pod only.
// - Built in names the app's own abilities in six groups; a name opens
//   what the agent reads, writes at once, and asks me about first.
//
// A fold slides open in place. What needs me (a key or an address not yet
// given) shows on the folded row, so nothing that matters is a click away.
// A connection that is set up says only that: how to set it up, and what
// the pod's keeping it means, show before it is and while it is changed.
//
// The switches and the search key are the pod's agent's (`agentChange`);
// the calendar's and the markets' settings are the journal's
// (`setToolSetting`, tools/config.rs). With no pod only Connections shows.

import { useEffect, useRef, useState } from "react";
import { ChevronDown } from "lucide-react";
import { useUnsaved } from "./dialog";
import { isPhone } from "./device";
import { api, isApiError, type AgentChange, type AgentInfo, type MailInfo, type ToolField, type ToolGroup } from "./api";
import { errorText } from "./Pairing";
import { msg, t, tr } from "./i18n";

/**
 * The app's own abilities as the agent has them, by group: the text is
 * written here, from each tool's `Lands` (pod `agent/tools/`): `reads`
 * changes nothing, `writes` lands at once, `asks` waits for my approval;
 * `fills` is a section of the day a template's tool writes.
 * Change a line together with the tool it speaks of.
 */
export type Ability = { name: string; title: string; fills?: string; reads?: string; writes?: string; asks?: string; note?: string };
export const BUILT_IN: Ability[] = [
  {
    name: "journal",
    title: msg("Journal"),
    reads: msg("your earlier days, a search of your notes, your photos."),
    writes: msg("posts on today in its own name, marks posts done, a day's subtitle, a note at the end of a past day."),
    asks: msg("edits to your own text, deletions on today."),
  },
  {
    // What the daily template runs that isn't a connection, and what the
    // agent may do with the template. A plain section (a heading I write
    // under) is mine, not a tool, so none is named.
    name: "template",
    title: msg("Template"),
    reads: msg("your daily template."),
    asks: msg("changes to your template."),
    note: msg("A section with no tool is yours to write under. Calendar and Markets fill sections too: they are under Connections."),
  },
  {
    // The week's plan (`areas/plan.md`): one page a week, a list for the week and one for each day.
    name: "plan",
    title: msg("Plan"),
    fills: msg("Today's list, from your week's plan."),
    reads: msg("your week's plan, this week's or another's."),
    writes: msg("adds a line to a day or to the week, ticks one, rewords it, moves it or takes it out."),
  },
  {
    name: "notes",
    title: msg("Notes"),
    reads: msg("your notes and indexes, and their documents."),
    writes: msg("starts a note, changes its title, colour or summary, puts a log into a note or takes it out, merges what is new; makes a note with its text, starts an index, files a note in an index."),
    asks: msg("edits to a note's document, text moved between notes."),
  },
  {
    // A file added to a log for the agent (`areas/attachments.md`, Files
    // for the agent): kept on the pod, not in the journal.
    name: "files",
    title: msg("Files"),
    reads: msg("a file you add to a log (text, JSON, CSV, PDF, or a zip of them): what it holds, parts of it, or all of it with a Python program."),
    asks: msg("what a program would make in your journal (an import as notes), as a plan you start and can undo."),
    note: msg("Going over a whole file, or bringing in more than a few notes, needs Python, under Advanced."),
  },
  {
    // The reader (`areas/reader.md`): the pod keeps a long read from a link
    // I post, by itself; the agent's three tools for articles come with the
    // web's guide, so they go off with its switch.
    name: "articles",
    title: msg("Articles"),
    fills: msg("a To read section, if your template has one: the articles waiting to be read."),
    reads: msg("the articles you kept from the web, when you ask what you have to read or about one of them."),
    writes: msg("keeps a page as an article when you say you want to read it."),
    note: msg("A link to a long read that you post is kept by the app itself, to read here. The agent's part needs Search the web on."),
  },
  {
    name: "reminders",
    title: msg("Reminders and jobs"),
    reads: msg("your reminders and jobs."),
    writes: msg("adds, changes or cancels a reminder or a job."),
    note: msg("A job runs at its time, only reads, and posts what it found."),
  },
  {
    name: "memory",
    title: msg("Memory and skills"),
    reads: msg("its skills."),
    writes: msg("remembers, changes or forgets something when you ask, and learns from each day overnight."),
    asks: msg("a new skill, or a change to one."),
  },
];

/**
 * Said under a secret the pod holds too (the developer, 2026-11-28: the
 * privacy is built in, but there is no absolute guarantee).
 */
export const POD_RISK = msg("The pod is built so that no one else can read what it holds, but that can't be guaranteed absolutely.");

/**
 * The section. It keeps its own state and talks to Rust itself, as the
 * Agent section does: both ask the pod for the agent, and `onInfo` tells
 * the app what a change here answered. The tools' settings reload when the
 * template changes (they say which sections use each).
 */
export function ToolsSettings({ template, onInfo, own, connections: withConnections = true }: { template: string | null; onInfo?: (info: AgentInfo) => void; /** Under this computer's Tools, among its rows: the journal's connections alone, with no heading and no line about a pod. */ own?: boolean; /** `false` where the open journal's connections are shown by the other group's Tools. */ connections?: boolean }) {
  const [groups, setGroups] = useState<ToolGroup[]>([]);
  /** Why a value was refused, by `tool.key`. */
  const [errors, setErrors] = useState<Record<string, string>>({});
  // `undefined`: still asking; `null`: no pod, or its agent can't be asked.
  const [info, setInfo] = useState<AgentInfo | null | undefined>(undefined);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [connections, setConnections] = useState(false);
  // The journal's Gmail on its pod. `undefined`: still asking; `null`: the
  // journal has no pod, so there is no Gmail box; "unreachable": it has
  // one that didn't answer.
  const [mail, setMail] = useState<MailInfo | "unreachable" | null | undefined>(undefined);

  useEffect(() => {
    api.toolSettings().then(setGroups, () => setGroups([]));
  }, [template]);
  useEffect(() => {
    api.agentStatus().then(setInfo, () => setInfo(null));
    api.mailStatus().then(setMail, (e) => setMail(isApiError(e) && e.kind === "not_connected" ? null : "unreachable"));
  }, []);

  /** Saves one value; resolves with whether it was accepted, showing why not. */
  async function save(tool: string, key: string, value: string | boolean | number | null) {
    const id = `${tool}.${key}`;
    try {
      setGroups(await api.setToolSetting(tool, key, value));
      setErrors(({ [id]: _, ...rest }) => rest);
      return true;
    } catch (e) {
      setErrors((all) => ({ ...all, [id]: isApiError(e) ? e.message : String(e) }));
      return false;
    }
  }

  /** Changes the agent on the pod: a switch, or the search key. */
  async function change(c: AgentChange) {
    setBusy(true);
    setError(null);
    try {
      const next = await api.agentChange(c);
      setInfo(next);
      onInfo?.(next);
      return true;
    } catch (e) {
      setError(errorText(e));
      return false;
    } finally {
      setBusy(false);
    }
  }

  // Under this computer's Tools the pod's agent has no part, even with a pod connected: the connections alone.
  const switches = own ? [] : (info?.skills.filter((s) => s.tool) ?? []);
  const web = switches.find((s) => s.name === "web");
  const others = switches.filter((s) => s.name !== "web");
  // A secret not yet given is what a connection needs before it works.
  const missing = groups.filter((g) => g.fields.some((f) => f.secret && !f.saved)).map((g) => t("{name} isn't set up", { name: g.title }));
  if (info === undefined && groups.length === 0) return null;
  // The calendar's addresses sync to a pod; with none they stay here.
  const pod = mail !== null && mail !== undefined;
  const named = [...groups.map((g) => g.title), ...(typeof mail === "object" && mail?.connected ? ["Gmail"] : [])];

  return (
    <section className={own ? undefined : "pt-4"} data-tools>
      {/* On a phone the tab above says it. */}
      {!isPhone && !own && <h3 className="pb-2 text-xs font-semibold tracking-wide text-muted uppercase">{t("Tools")}</h3>}

      {web && (
        <div data-tool="web">
          <Switch skill={web} disabled={busy} onChange={(to) => void change({ skills: { web: to } })} />
          {/* Its search key is with the models' keys, in the Agent section (CRED-5). */}
          {web.on && !info?.has_search_key && !info?.search_todayds && <p className="mt-1 pl-4 text-xs text-muted">{t("Searching needs a Brave Search key: add it under Agent, with the models' keys.")}</p>}
        </div>
      )}
      {error && <p className="mt-1.5 text-xs text-danger select-text">{error}</p>}

      {others.map((tool) => (
        <div key={tool.name}>
          <Switch skill={tool} disabled={busy} onChange={(to) => void change({ skills: { [tool.name]: to } })} />
          {/* No sandbox yet (the developer, 2026-11-06): said where it's switched. */}
          {tool.name === "python" && tool.on && (
            <p className="mt-1 text-xs text-muted" data-python-note>
              {t("Only its instructions keep the code to calculating and to a file you gave it.")}
            </p>
          )}
        </div>
      ))}

      {withConnections && groups.length > 0 && (
        <Fold
          id="connections"
          title={t("Connections")}
          summary={missing.length > 0 ? missing.join(" · ") : named.join(" · ")}
          open={connections}
          onToggle={() => setConnections(!connections)}
        >
          {groups.map((group) => (
            <ToolBox key={group.tool} group={group}>
              {group.tool === "stocks" && <Markets group={group} />}
              {(group.tool === "stocks" ? [] : group.fields).map((field, i) => (
                <div key={field.key} className={i > 0 ? "mt-4" : undefined}>
                  <ToolInput
                    field={field}
                    save={(value) => save(group.tool, field.key, value)}
                    help={
                      <p className="mt-1.5 text-xs text-muted" data-help>
                        {field.help}{" "}
                        {field.secret
                          ? pod
                            ? `${t("Shared with your pod, so the agent and your day can read it.")} ${t(POD_RISK)}`
                            : t("Kept on this computer only, never in the journal folder.")
                          : t("Saved with this journal; used from the next refresh.")}
                      </p>
                    }
                  />
                  {[field.problem, errors[`${group.tool}.${field.key}`]].map(
                    (message) =>
                      message && (
                        <p key={message} className="mt-1.5 text-xs text-danger">
                          {message}
                        </p>
                      ),
                  )}
                </div>
              ))}
            </ToolBox>
          ))}
          {pod && <Gmail mail={mail} onMail={setMail} />}
        </Fold>
      )}

      {own ? null : info ? (
        <BuiltIn groups={BUILT_IN} />
      ) : (
        info === null &&
        !own && (
          <p className="mt-3 text-xs text-muted" data-no-pod>
            {t("The agent's other tools come with a pod.")}
          </p>
        )
      )}
    </section>
  );
}

/**
 * A row that slides open to what is inside. `summary` is what the folded
 * row says of it: what is on, or what still needs me.
 */
export function Fold(props: { id: string; title: string; summary: string; open: boolean; onToggle: () => void; children: React.ReactNode }) {
  return (
    <div className="mt-2" data-fold={props.id}>
      <button className="-mx-1 flex w-[calc(100%+0.5rem)] items-center gap-3 rounded px-1 py-0.5 text-left hover:bg-hover" aria-expanded={props.open} onClick={props.onToggle}>
        <span className="shrink-0">{props.title}</span>
        <span className="min-w-0 flex-1 truncate text-xs text-muted" data-summary>
          {props.summary}
        </span>
        <ChevronDown size={14} className={`shrink-0 text-muted transition-transform duration-200 ${props.open ? "rotate-180" : ""}`} />
      </button>
      <Slide open={props.open}>
        <div className="pt-1 pb-2 pl-4">{props.children}</div>
      </Slide>
    </div>
  );
}

/**
 * The Built in row, a row like the folds: its title in their type, the groups' names where a fold's summary is; a name
 * opens what the agent reads, writes at once and asks me about first. The pod's Tools and this computer's
 * (LocalTools.tsx) both show it, each with its own groups.
 */
export function BuiltIn({ groups }: { groups: Ability[] }) {
  /** The group open, by name. */
  const [ability, setAbility] = useState<string | null>(null);
  // The one last open, so its text is still there while it slides shut.
  const last = useRef<string | null>(null);
  if (ability) last.current = ability;
  const opened = groups.find((g) => g.name === last.current);
  return (
    <>
      <div className="mt-2 flex items-baseline gap-3 py-0.5">
        <span className="shrink-0">{t("Built in")}</span>
        <span className="min-w-0 flex-1 text-xs text-muted" data-built-in>
          {groups.map((group, i) => (
            <span key={group.name}>
              {i > 0 && " · "}
              <button
                className={`underline-offset-2 hover:text-fg hover:underline ${ability === group.name ? "text-fg underline" : ""}`}
                aria-expanded={ability === group.name}
                onClick={() => setAbility(ability === group.name ? null : group.name)}
              >
                {t(group.title)}
              </button>
            </span>
          ))}
        </span>
      </div>
      <Slide open={ability !== null}>
        {opened && (
          <dl className="mt-2 rounded border border-line p-3 text-xs" data-ability={opened.name}>
            {(
              [
                [t("Fills"), opened.fills],
                [t("Reads"), opened.reads],
                [t("Writes at once"), opened.writes],
                [t("Asks you first"), opened.asks],
              ] as const
            ).map(
              ([how, what]) =>
                what && (
                  <div key={how} className="mb-1.5 flex gap-3 last:mb-0">
                    <dt className="w-24 shrink-0 text-muted">{how}</dt>
                    <dd className="min-w-0 flex-1">{t(what)[0].toUpperCase() + t(what).slice(1)}</dd>
                  </div>
                ),
            )}
            {opened.note && <p className="mt-2 text-muted">{t(opened.note)}</p>}
          </dl>
        )}
      </Slide>
    </>
  );
}

/**
 * Slides its children open and shut. A CSS grid row animates from no
 * height (`0fr`) to the content's own (`1fr`), which plain `height` can't
 * do without knowing the height. The children stay in the page while shut,
 * so a half-typed field isn't lost; `inert` keeps them out of Tab's and a
 * click's reach meanwhile.
 */
function Slide({ open, children }: { open: boolean; children: React.ReactNode }) {
  return (
    <div className={`grid transition-[grid-template-rows] duration-200 ${open ? "grid-rows-[1fr]" : "grid-rows-[0fr]"}`}>
      <div className="min-h-0 overflow-hidden" inert={!open}>
        {children}
      </div>
    </div>
  );
}

/** One switch. Its description shows on hovering it. */
function Switch(props: { skill: AgentInfo["skills"][number]; disabled: boolean; onChange: (on: boolean) => void }) {
  const { skill } = props;
  return (
    <label className="mt-2 flex items-center gap-3" data-skill={skill.name} title={skill.description}>
      <span className="flex-1">{skill.title}</span>
      <input type="checkbox" checked={skill.on} disabled={props.disabled} onChange={(e) => props.onChange(e.target.checked)} />
    </label>
  );
}

/** The names of the indices most asked for, by Yahoo Finance symbol; any other shows as its symbol. */
const INDICES: Record<string, string> = {
  "^GSPC": "S&P 500",
  "^IXIC": "Nasdaq",
  "^DJI": "Dow Jones",
  "^N225": "Nikkei 225",
  "^KS11": "KOSPI",
};

/**
 * The markets, said in a sentence: the indices are what the tool is given,
 * not a setting of mine to keep (the developer, 2026-11-12: a box of
 * symbols with a default was the old plugins' way). A section in the
 * template says its own (`symbols=^GSPC,^IXIC` on its line, `inputs.rs`);
 * the list named here is what a section without them reads.
 */
function Markets({ group }: { group: ToolGroup }) {
  const field = group.fields.find((f) => f.key === "symbols");
  const names = (Array.isArray(field?.value) ? field.value : []).map((symbol) => INDICES[String(symbol)] ?? String(symbol));
  const list = names.length > 1 ? t("{first} and {last}", { first: names.slice(0, -1).join(", "), last: names[names.length - 1] }) : names[0];
  return (
    <>
      <p className="text-xs text-muted" data-markets>
        {list
          ? t("Reads each index's latest value and its change for your day's markets section: the ones the daily template names, or {list} when it names none. The agent reads any index you name.", { list })
          : t("Reads each index's latest value and its change for your day's markets section: the ones the daily template names. The agent reads any index you name.")}
      </p>
      {field?.problem && <p className="mt-1.5 text-xs text-danger">{field.problem}</p>}
    </>
  );
}

/** One connection's settings in a box, so it is clear which fields belong to which. */
function ToolBox({ group, children }: { group: ToolGroup; children: React.ReactNode }) {
  const used = group.sections.map((s) => `"${s}"`).join(", ");
  return (
    <div className="mt-2 rounded border border-line p-3" data-connection={group.tool}>
      <div className="mb-3 border-b border-line pb-2">
        <span className="font-semibold text-accent">{group.title}</span>
        {group.sections.length > 0 && (
          <p className="mt-0.5 text-xs text-muted">
            {group.sections.length === 1 ? t("Fills the section {used} in the template", { used }) : t("Fills the sections {used} in the template", { used })}
          </p>
        )}
      </div>
      {children}
    </div>
  );
}

const FIELD = "w-full rounded border border-line bg-bg px-2 py-1";

/**
 * Where an app password is made, as Google's help gives it (checked
 * 2026-11-28: support.google.com/accounts/answer/185833 names only this
 * page; the path through Security and 2-Step Verification it once gave is
 * gone from it).
 */
const APP_PASSWORDS = "https://myaccount.google.com/apppasswords";

/**
 * My Gmail for the agent (docs/epics/gmail.md, MAIL-1): the address and an
 * app password, which goes to the pod and is kept nowhere here. The pod
 * signs in before it keeps anything, so a wrong password says so at once.
 * The label is for holding the agent to part of my mail; all of it without.
 */
function Gmail({ mail, onMail }: { mail: MailInfo | "unreachable"; onMail: (mail: MailInfo) => void }) {
  const info = mail === "unreachable" ? null : mail;
  /** What is being typed, while connecting or changing. */
  const [form, setForm] = useState<{ address: string; password: string; mailbox: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useUnsaved(!!form?.password);

  async function run(ask: () => Promise<MailInfo>) {
    setBusy(true);
    setError(null);
    try {
      onMail(await ask());
      setForm(null);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }
  const connect = () => form && run(() => api.mailConnect(form.address, form.password || null, form.mailbox.trim() || null));
  const onEnter = (e: React.KeyboardEvent) => e.key === "Enter" && void connect();

  return (
    <div className="mt-2 rounded border border-line p-3" data-connection="gmail">
      <div className="mb-3 border-b border-line pb-2">
        <span className="font-semibold text-accent">Gmail</span>
        <p className="mt-0.5 text-xs text-muted">{t("The agent searches and reads your mail when you ask, and can write a mail that goes out only when you press Send. It can't delete or mark anything.")}</p>
      </div>
      {!info ? (
        <p className="text-xs text-muted">{t("Your pod can't be reached now.")}</p>
      ) : form === null ? (
        <div className="flex items-center gap-2">
          <span className="min-w-0 flex-1 truncate" data-gmail-status>
            {info.connected ? (
              <>
                {info.address} <span className="text-muted">· {info.mailbox ? t("the label {label}", { label: info.mailbox }) : t("all mail")}</span>
              </>
            ) : (
              <span className="text-muted">{t("Not connected")}</span>
            )}
          </span>
          {info.connected && (
            <button className="rounded px-3 py-1 text-muted hover:bg-hover hover:text-fg" disabled={busy} onClick={() => void run(() => api.mailDisconnect())}>
              {t("Remove")}
            </button>
          )}
          <button className="rounded bg-hover px-3 py-1 hover:bg-line" onClick={() => setForm({ address: info.address ?? "", password: "", mailbox: info.mailbox ?? "" })}>
            {info.connected ? t("Change…") : t("Connect…")}
          </button>
        </div>
      ) : (
        <div className="flex flex-col gap-2">
          <label>
            <span className="mb-1 block">{t("Address")}</span>
            <input autoFocus type="email" spellCheck={false} className={FIELD} placeholder="you@gmail.com" value={form.address} onChange={(e) => setForm({ ...form, address: e.target.value })} onKeyDown={onEnter} />
          </label>
          <label>
            <span className="mb-1 block">{t("App password")}</span>
            <input
              type="password"
              autoComplete="off"
              className={`${FIELD} font-mono`}
              placeholder={info.connected ? t("Leave empty to keep the one saved") : t("16 letters")}
              value={form.password}
              onChange={(e) => setForm({ ...form, password: e.target.value })}
              onKeyDown={onEnter}
            />
          </label>
          <label>
            <span className="mb-1 block">
              {tr("Only this label {optional}", { optional: <span className="text-muted">{t("(optional)")}</span> })}
            </span>
            <input spellCheck={false} className={FIELD} placeholder={t("All mail")} value={form.mailbox} onChange={(e) => setForm({ ...form, mailbox: e.target.value })} onKeyDown={onEnter} />
          </label>
          <div className="flex justify-end gap-2">
            <button
              className="rounded px-3 py-1 text-muted hover:bg-hover hover:text-fg"
              onClick={() => {
                setForm(null);
                setError(null);
              }}
            >
              {t("Cancel")}
            </button>
            <button className="rounded bg-hover px-3 py-1 hover:bg-line" disabled={busy} onClick={() => void connect()}>
              {busy ? t("Signing in…") : t("Connect")}
            </button>
          </div>
        </div>
      )}
      {error && <p className="mt-1.5 text-xs text-danger select-text">{error}</p>}
      {/* How to get the password and what it can do: said before it is given and while it is changed, not under a mailbox that is connected. */}
      {(form !== null || (info && !info.connected)) && (
      <p className="mt-1.5 text-xs text-muted" data-gmail-risk>
        {tr("An app password is made at {link}, with 2-Step Verification on. Kept on your pod only. {risk} Anyone who got it could read, send and delete your mail; revoke it in your Google Account at any time.", {
          link: (
            <button className="underline underline-offset-2 hover:text-fg" data-gmail-link onClick={() => void api.openLink(APP_PASSWORDS)}>
              myaccount.google.com/apppasswords
            </button>
          ),
          risk: t(POD_RISK),
        })}
      </p>
      )}
    </div>
  );
}

type Save = (value: string | boolean | number | null) => Promise<boolean>;

/**
 * The field for one setting, by its kind, and under it `help`: how to fill it and where it is kept. A secret
 * that is saved shows its help only while it is replaced (`SecretLines`).
 */
function ToolInput({ field, save, help }: { field: ToolField; save: Save; help: React.ReactNode }) {
  if (field.secret) return <SecretLines field={field} save={save} help={help} />;
  switch (field.kind) {
    case "lines":
      return (
        <>
          <Lines field={field} save={save} />
          {help}
        </>
      );
    case "bool":
      return (
        <>
          <label className="flex items-center gap-3">
            <span className="flex-1">{field.label}</span>
            <input type="checkbox" checked={field.value === true} onChange={(e) => void save(e.target.checked)} />
          </label>
          {help}
        </>
      );
    case "number":
      return (
        <>
          <NumberInput field={field} save={save} />
          {help}
        </>
      );
  }
}

/** A list, one item per line; saved with the Save button. Saving it blank goes back to the default. */
function Lines({ field, save }: { field: ToolField; save: Save }) {
  const text = (value: unknown) => (Array.isArray(value) ? value.join("\n") : "");
  /** The text being typed; `null` while it shows the saved value. */
  const [draft, setDraft] = useState<string | null>(null);
  const shown = draft ?? text(field.value);
  useUnsaved(draft !== null && draft !== text(field.value));
  const isDefault = text(field.value) === text(field.default);
  return (
    <>
      <span className="mb-1.5 block">{field.label}</span>
      <textarea
        rows={Math.min(Math.max(shown.split("\n").length, 2), 8)}
        spellCheck={false}
        className="w-full resize-y rounded border border-line bg-bg px-2 py-1 font-mono text-xs"
        value={shown}
        onChange={(e) => setDraft(e.target.value)}
      />
      <div className="mt-1 flex justify-end gap-2">
        {draft !== null ? (
          <>
            <button className="rounded px-3 py-1 text-muted hover:bg-hover hover:text-fg" onClick={() => setDraft(null)}>
              {t("Cancel")}
            </button>
            <button
              className="rounded bg-hover px-3 py-1 hover:bg-line"
              onClick={async () => {
                if (await save(draft)) setDraft(null);
              }}
            >
              {t("Save")}
            </button>
          </>
        ) : (
          !isDefault && (
            <button className="rounded px-3 py-1 text-muted hover:bg-hover hover:text-fg" onClick={() => void save(null)}>
              {t("Use the default")}
            </button>
          )
        )}
      </div>
    </>
  );
}

/**
 * A secret list (the calendar's addresses). What is saved is never shown
 * again, only counted, so the panel can be on screen without giving it away.
 * Once some is saved the row is all there is: `help`, how to get one and what
 * the pod's keeping it means, is for setting it up and for replacing it (the
 * developer, 2027-01-01: five lines under a calendar that had worked for weeks).
 */
function SecretLines({ field, save, help }: { field: ToolField; save: Save; help: React.ReactNode }) {
  /** The text being typed, while changing it. */
  const [draft, setDraft] = useState<string | null>(null);
  useUnsaved(!!draft?.trim());
  const saved = field.saved ?? 0;
  const status = saved === 0 ? t("None saved yet") : saved === 1 ? t("1 saved") : t("{n} saved", { n: saved });
  return draft === null ? (
    <>
    <div className="flex items-center gap-2">
      <span className="flex-1">
        {field.label}: <span className="text-muted">{status}</span>
      </span>
      {saved > 0 && (
        <button className="rounded px-3 py-1 text-muted hover:bg-hover hover:text-fg" onClick={() => void save(null)}>
          {t("Remove")}
        </button>
      )}
      <button className="rounded bg-hover px-3 py-1 hover:bg-line" onClick={() => setDraft("")}>
        {saved > 0 ? t("Replace…") : t("Add…")}
      </button>
    </div>
    {saved === 0 && help}
    </>
  ) : (
    <>
      <span className="mb-1.5 block">{field.label}</span>
      <textarea
        autoFocus
        rows={3}
        spellCheck={false}
        placeholder={t("One per line")}
        className="w-full resize-y rounded border border-line bg-bg px-2 py-1 font-mono text-xs"
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
      />
      <div className="mt-1 flex justify-end gap-2">
        <button className="rounded px-3 py-1 text-muted hover:bg-hover hover:text-fg" onClick={() => setDraft(null)}>
          {t("Cancel")}
        </button>
        <button
          className="rounded bg-hover px-3 py-1 hover:bg-line"
          onClick={async () => {
            if (await save(draft)) setDraft(null);
          }}
        >
          {t("Save")}
        </button>
      </div>
      {help}
    </>
  );
}

/** A number, saved when the field loses the focus or on Enter; a refused one goes back to the saved value. */
function NumberInput({ field, save }: { field: ToolField; save: Save }) {
  const [draft, setDraft] = useState<string | null>(null);
  async function commit() {
    if (draft === null) return;
    // Blank goes back to the default; something that isn't a number is left for Rust to refuse.
    const value = draft.trim() === "" ? null : Number.isFinite(Number(draft)) ? Number(draft) : draft;
    if (value !== field.value) await save(value);
    setDraft(null);
  }
  return (
    <label className="flex items-center gap-3">
      <span className="flex-1">{field.label}</span>
      <input
        type="number"
        className="w-24 rounded border border-line bg-bg px-2 py-1"
        value={draft ?? String(field.value ?? "")}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => void commit()}
        onKeyDown={(e) => e.key === "Enter" && void commit()}
      />
    </label>
  );
}
