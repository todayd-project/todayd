// The agent's cost in detail (the developer, 2026-11-08: what each feature
// costs, opened by a button in settings): over today, 7 or 30 days, by
// feature, by journal, and the items that cost the most, from the pod's
// record of every call (`Agent::usage` on the pod). Calls stopped or failed
// midway count too, their output estimated.

import { useEffect, useState } from "react";
import { api, type UsageReport, type UsageRow } from "./api";
import { errorText } from "./Pairing";

/** The features' names as the pod records them, in words. */
const FEATURES: Record<string, string> = {
  reply: "Answers in threads",
  route: "Note routing",
  merge: "Note merges",
  "write-up": "Note write-ups",
  note: "Naming new notes",
  "note-memory": "Note memory on Clear",
  "take-out": "Taking a log out of a note",
  reshape: "Reshaping a note",
  "note-edit": "Note edits I ask for",
  "note-move": "Moving text between notes",
  workflow: "Workflow plans",
  summary: "Note summaries",
  "note-digest": "Note updates on today",
  link: "Link summaries",
  image: "Image reads",
  subtitle: "Day subtitles",
  memory: "Memories overnight",
  job: "Jobs",
  section: "Agent sections",
  check: "Checks",
  research: "Research reading",
  search: "Web searches",
  post: "Long posts read on X",
  page: "Reading long pages",
  decide: "Deciding whether tools are needed",
  pick: "Picking skills",
};

const PERIODS = [
  { days: 1, label: "Today" },
  { days: 7, label: "7 days" },
  { days: 30, label: "30 days" },
];

function dollars(usd: number): string {
  if (usd === 0) return "$0";
  return usd < 0.01 ? "<$0.01" : `$${usd.toFixed(2)}`;
}

/**
 * What a row cost. On a pod that counts todayd's credits (`inCredits`) the app says credits and
 * never dollars (the developer, 2026-11-27: no real money on the app's side): the calls on
 * todayd's keys in credits, and a row all on my own key "my own key", whose bill is its
 * provider's. Elsewhere, where there are no credits, in dollars.
 */
export function cost(r: { usd: number; credits?: number }, inCredits = false): string {
  if (!r.credits) return inCredits ? "my own key" : dollars(r.usd);
  // A credit is $0.10: to the hundredth, a cent.
  const credits = Math.round(r.credits * 100) / 100;
  return credits === 0 ? "under 0.01 credits" : `${credits.toLocaleString("en-US", { maximumFractionDigits: 2 })} ${credits === 1 ? "credit" : "credits"}`;
}

function tokens(r: UsageRow): string {
  const k = (n: number) => (n >= 1000 ? `${Math.round(n / 1000)}k` : String(n));
  return `${k(r.input)} in, ${k(r.output)} out, ${k(r.cache_read)} cache read, ${k(r.cache_write)} cache written`;
}

export function CostDetails(props: { inCredits?: boolean }) {
  const inCredits = !!props.inCredits;
  const [days, setDays] = useState(1);
  const [report, setReport] = useState<UsageReport | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    setError(null);
    api
      .agentUsage(days)
      .then((r) => live && setReport(r))
      .catch((e) => live && setError(errorText(e)));
    return () => {
      live = false;
    };
  }, [days]);

  return (
    <div className="mt-2 rounded border border-line p-2 text-xs" data-agent="cost-details">
      <div className="flex flex-wrap items-center gap-1.5">
        {PERIODS.map((p) => (
          <button
            key={p.days}
            aria-pressed={p.days === days}
            className={`rounded-full border px-2.5 py-0.5 ${p.days === days ? "border-accent bg-accent/15 text-fg" : "border-line text-muted hover:text-fg"}`}
            onClick={() => setDays(p.days)}
          >
            {p.label}
          </button>
        ))}
      </div>
      {error && <p className="mt-2 text-danger select-text">{error}</p>}
      {report && (
        <>
          <p className="mt-2 text-muted">
            {inCredits && !report.credits ? "No credits spent" : cost(report, inCredits)} in {report.calls} {report.calls === 1 ? "call" : "calls"}
            {inCredits ? (report.own_usd ?? 0) > 0 && ", some of them on my own key" : report.stopped_usd > 0 && `, ${dollars(report.stopped_usd)} of it in calls stopped midway (estimated)`}.
          </p>
          <Table inCredits={inCredits} title="By feature" rows={report.features} name={(n) => FEATURES[n] ?? n} />
          {report.journals.length > 1 && <Table inCredits={inCredits} title="By journal" rows={report.journals} name={(n) => (n === "(none)" ? "The pod (checks)" : n)} />}
          {report.items.length > 0 && <Table inCredits={inCredits} title="Costliest" rows={report.items} name={(n) => n} />}
        </>
      )}
    </div>
  );
}

function Table({ title, rows, name, inCredits }: { title: string; rows: UsageRow[]; name: (n: string) => string; inCredits: boolean }) {
  if (rows.length === 0) return null;
  return (
    <table className="mt-3 w-full table-fixed">
      <thead>
        <tr className="text-left text-muted">
          <th className="font-medium">{title}</th>
          <th className="w-14 text-right font-medium">Calls</th>
          <th className="w-28 text-right font-medium">Cost</th>
        </tr>
      </thead>
      <tbody>
        {rows.map((r) => (
          <tr key={r.name} title={tokens(r)}>
            <td className="truncate py-0.5 pr-2 select-text">
              {name(r.name)}
              {r.stopped > 0 && <span className="text-muted"> · {r.stopped} stopped</span>}
            </td>
            <td className="text-right tabular-nums">{r.calls}</td>
            <td className={`text-right whitespace-nowrap tabular-nums ${inCredits && !r.credits ? "text-muted" : ""}`}>{cost(r, inCredits)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
