import { useEffect, useState, type ReactNode } from "react";
import { api, type LocalAbilities } from "./api";
import { BuiltIn, type Ability } from "./Tools";

/**
 * What a local journal's agent has of the app's own abilities, in the pod's groups and words (Tools.tsx, `BUILT_IN`)
 * so the two panes read alike; a group's note says what of it needs a pod. Change a line together with the tool it
 * speaks of (`todayd-mcp`; the guides' `local:` lines name the tools).
 */
export const LOCAL_BUILT_IN: Ability[] = [
  {
    name: "journal",
    title: "Journal",
    reads: "your earlier days, a search of your notes, your photos, your calendar and the markets.",
    writes: "posts on today in its own name, a note at the end of a past day.",
    asks: "edits to your own text, deletions on today.",
    note: "The program searches the web by itself, if it can. A day's subtitle, and marking posts done, need a pod.",
  },
  {
    name: "template",
    title: "Template",
    reads: "your daily template.",
    asks: "changes to your template.",
    note: "A section with no tool is yours to write under. Calendar and Markets fill sections too: they are under Connections.",
  },
  {
    name: "plan",
    title: "Plan",
    fills: "Today's list, from your week's plan.",
    note: "Reading and changing the plan when you ask needs a pod.",
  },
  {
    name: "notes",
    title: "Notes",
    reads: "your notes and indexes, and their documents.",
    writes: "starts a note, changes its title, colour or summary, puts a log into a note or takes it out; starts an index, files a note in an index.",
    asks: "edits to a note's document, a merge of what is new, text moved between notes.",
    note: "A task that changes several notes is planned first and shown to you to start; Undo all puts back what it did.",
  },
  {
    name: "articles",
    title: "Articles",
    reads: "the articles you kept from the web, when you ask what you have to read or about one of them.",
    note: "Keeping a page as an article needs a pod.",
  },
  {
    name: "memory",
    title: "Memory and skills",
    reads: "its memory of you, and your skills.",
    writes: "remembers, changes or forgets something when you ask.",
    note: "Learning from each day overnight, and a new skill or a change to one, need a pod.",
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
      <h3 className="pb-2 text-xs font-semibold tracking-wide text-muted uppercase">Tools</h3>
      {switches}
      <label className="mt-2 flex items-center gap-3" data-python-switch>
        <span className="flex-1">Run Python</span>
        {!python.unavailable && <input type="checkbox" checked={python.on} onChange={(e) => api.localPythonSet(e.target.checked).then(setSaid, () => {})} />}
      </label>
      <p className="mt-1 pl-4 text-xs text-muted" data-python-line>
        {python.unavailable ?? "In a sandbox on this computer: no network, none of your files."}
      </p>
      {connections}
      <BuiltIn groups={LOCAL_BUILT_IN} />
      <p className="mt-4 text-xs text-muted" data-needs-pod>
        Mail, reminders, jobs, files and research need a pod.
      </p>
    </section>
  );
}
