import { useEffect, useState, type ReactNode } from "react";
import { api, type LocalAbilities } from "./api";
import { BuiltIn, type Ability } from "./Tools";
import { t } from "./i18n";

/**
 * What a local journal's agent has of the app's own abilities, in the pod's groups and words (Tools.tsx, `BUILT_IN`)
 * so the two panes read alike; a group's note says what of it needs a pod. Change a line together with the tool it
 * speaks of (`todayd-mcp`; the guides' `local:` lines name the tools).
 */
export const LOCAL_BUILT_IN: Ability[] = [
  {
    name: "journal",
    title: t("Journal"),
    reads: t("your earlier days, a search of your notes, your photos, your calendar and the markets."),
    writes: t("posts on today in its own name, a note at the end of a past day."),
    asks: t("edits to your own text, deletions on today."),
    note: t("The program searches the web by itself, if it can. A day's subtitle, and marking posts done, need a pod."),
  },
  {
    name: "template",
    title: t("Template"),
    reads: t("your daily template."),
    asks: t("changes to your template."),
    note: t("A section with no tool is yours to write under. Calendar and Markets fill sections too: they are under Connections."),
  },
  {
    name: "plan",
    title: t("Plan"),
    fills: t("Today's list, from your week's plan."),
  },
  {
    name: "notes",
    title: t("Notes"),
    reads: t("your notes and indexes, and their documents."),
    writes: t("starts a note, changes its title, colour or summary, puts a log into a note or takes it out; starts an index, files a note in an index."),
    asks: t("edits to a note's document, a merge of what is new, text moved between notes."),
    note: t("A task that changes several notes is planned first and shown to you to start; Undo all puts back what it did."),
  },
  {
    name: "articles",
    title: t("Articles"),
    reads: t("the articles you kept from the web, when you ask what you have to read or about one of them."),
    note: t("Keeping a page as an article needs a pod."),
  },
  {
    name: "memory",
    title: t("Memory and skills"),
    reads: t("its memory of you, and your skills."),
    writes: t("remembers, changes or forgets something when you ask."),
    note: t("Learning from each day overnight, and a new skill or a change to one, need a pod."),
  },
];

/**
 * Settings' Tools for this computer (docs/epics/local-agent.md, LOCAL-4): what the agent program has in a journal
 * that isn't on a pod, laid out as the pod's Tools is (Tools.tsx) so the two read alike: what I can switch first
 * (`switches`, search by meaning; then Run Python, off until turned on, since it runs a program on this computer, in a
 * sandbox: where it can't run, the reason stands in the box's place), the open journal's `connections`, the Built in
 * row with the pod's groups, and one muted line for what needs a pod.
 */
export function LocalTools({ switches, connections }: { switches?: ReactNode; connections?: ReactNode }) {
  const [said, setSaid] = useState<LocalAbilities | null>(null);
  useEffect(() => {
    api.localAgentAbilities().then(setSaid, () => setSaid(null));
  }, []);
  if (!said) return null;
  const { python } = said;

  return (
    <section className="pt-4" data-local-tools>
      <h3 className="pb-2 text-xs font-semibold tracking-wide text-muted uppercase">{t("Tools")}</h3>
      {switches}
      <div className="mt-2 flex items-center gap-3" data-python-switch>
        <span className="flex-1">{t("Run Python")}</span>
        {!python.unavailable && <label className="-m-2 flex shrink-0 p-2" data-box><input type="checkbox" aria-label={t("Run Python")} checked={python.on} onChange={(e) => api.localPythonSet(e.target.checked).then(setSaid, () => {})} /></label>}
      </div>
      <p className="mt-1 pl-4 text-xs text-muted" data-python-line>
        {python.unavailable ?? t("In a sandbox on this computer: no network, none of your files.")}
      </p>
      {connections}
      <BuiltIn groups={LOCAL_BUILT_IN} />
      <p className="mt-4 text-xs text-muted" data-needs-pod>
        {t("Mail, reminders, jobs, files and research need a pod.")}
      </p>
    </section>
  );
}
