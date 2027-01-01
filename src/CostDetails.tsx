// The agent's cost in detail (the developer, 2026-11-08: what each feature
// costs, opened by a button in settings): over today, 7 or 30 days, by
// feature, by journal, and the items that cost the most, from the pod's
// record of every call (`Agent::usage` on the pod). Calls stopped or failed
// midway count too, their output estimated.

import { useEffect, useState } from "react";
import { api, type UsageReport, type UsageRow } from "./api";
import { errorText } from "./Pairing";
import { locale, msg, t } from "./i18n";

/** The features' names as the pod records them, in words. */
const FEATURES: Record<string, string> = {
  reply: msg("Answers in threads"),
  route: msg("Note routing"),
  merge: msg("Note merges"),
  "write-up": msg("Note write-ups"),
  note: msg("Naming new notes"),
  "note-memory": msg("Note memory on Clear"),
  "take-out": msg("Taking a log out of a note"),
  reshape: msg("Reshaping a note"),
  "note-edit": msg("Note edits I ask for"),
  "note-move": msg("Moving text between notes"),
  workflow: msg("Workflow plans"),
  summary: msg("Note summaries"),
  "note-digest": msg("Note updates on today"),
  link: msg("Link summaries"),
  image: msg("Image reads"),
  subtitle: msg("Day subtitles"),
  memory: msg("Memories overnight"),
  job: msg("Jobs"),
  section: msg("Agent sections"),
  check: msg("Checks"),
  research: msg("Research reading"),
  search: msg("Web searches"),
  post: msg("Long posts read on X"),
  page: msg("Reading long pages"),
  decide: msg("Deciding whether tools are needed"),
  light: msg("Deciding whether a request is a small one"),
  pick: msg("Picking skills"),
};

const PERIODS = [
  { days: 1, label: msg("Today") },
  { days: 7, label: msg("7 days") },
  { days: 30, label: msg("30 days") },
];

function dollars(usd: number): string {
  if (usd === 0) return "$0";
  return usd < 0.01 ? "<$0.01" : `$${usd.toFixed(2)}`;
}

/**
 * What a row cost. On a pod that counts Todayd's credits (`inCredits`) the app says credits and
 * never dollars (the developer, 2026-11-27: no real money on the app's side): the calls on
 * Todayd's keys in credits, and a row all on my own key "my own key", whose bill is its
 * provider's. Elsewhere, where there are no credits, in dollars.
 */
export function cost(r: { usd: number; credits?: number }, inCredits = false): string {
  if (!r.credits) return inCredits ? t("my own key") : dollars(r.usd);
  // A credit is $0.10: to the hundredth, a cent.
  const credits = Math.round(r.credits * 100) / 100;
  return credits === 0 ? t("under 0.01 credits") : credits === 1 ? t("1 credit") : t("{n} credits", { n: credits.toLocaleString(locale(), { maximumFractionDigits: 2 }) });
}

function tokens(r: UsageRow): string {
  const k = (n: number) => (n >= 1000 ? `${Math.round(n / 1000)}k` : String(n));
  return t("{input} in, {output} out, {read} cache read, {written} cache written", { input: k(r.input), output: k(r.output), read: k(r.cache_read), written: k(r.cache_write) });
}

/** The line over the tables: what the period cost, in how many calls, and what of it was on my own key or in calls stopped midway. */
function spent(report: UsageReport, inCredits: boolean): string {
  const what = inCredits && !report.credits ? t("No credits spent") : cost(report, inCredits);
  const one = report.calls === 1;
  const n = report.calls;
  if (inCredits) {
    if ((report.own_usd ?? 0) > 0) return one ? t("{cost} in 1 call, some of them on my own key.", { cost: what }) : t("{cost} in {n} calls, some of them on my own key.", { cost: what, n });
  } else if (report.stopped_usd > 0) {
    const stopped = dollars(report.stopped_usd);
    return one ? t("{cost} in 1 call, {stopped} of it in calls stopped midway (estimated).", { cost: what, stopped }) : t("{cost} in {n} calls, {stopped} of it in calls stopped midway (estimated).", { cost: what, n, stopped });
  }
  return one ? t("{cost} in 1 call.", { cost: what }) : t("{cost} in {n} calls.", { cost: what, n });
}

/**
 * A costly item in words, from the pod's name for it, a journal and a file in it ("My Journal · 2026-03-02.md#09:15",
 * "My Journal · notes/Garden/threads.md"): a day as its date with the entry's time, a note as its title, and the
 * journal's name only where the pod has several (the developer, 2027-01-01: file paths in a table for a person).
 * A name of another shape stays as it is.
 */
export function itemName(raw: string, journals: number): string {
  const cut = raw.indexOf(" · ");
  const [journal, file] = cut < 0 ? ["", raw] : [raw.slice(0, cut), raw.slice(cut + 3)];
  const day = /^(\d{4})-(\d{2})-(\d{2})\.md(?:#(\d{2}:\d{2}))?/.exec(file);
  const note = /^notes\/([^/]+?)(\.md)?(\/.*)?$/.exec(file);
  const what = day
    ? [new Date(Number(day[1]), Number(day[2]) - 1, Number(day[3])).toLocaleDateString(locale(), { month: "short", day: "numeric" }), day[4]].filter(Boolean).join(", ")
    : note
      ? note[1]
      : file;
  return journals > 1 && journal ? `${journal} · ${what}` : what;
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
            {t(p.label)}
          </button>
        ))}
      </div>
      {error && <p className="mt-2 text-danger select-text">{error}</p>}
      {report && (
        <>
          <p className="mt-2 text-muted">
            {spent(report, inCredits)}
          </p>
          <Table inCredits={inCredits} title={t("By feature")} rows={report.features} name={(n) => (FEATURES[n] ? t(FEATURES[n]) : n)} />
          {report.journals.length > 1 && <Table inCredits={inCredits} title={t("By journal")} rows={report.journals} name={(n) => (n === "(none)" ? t("The pod (checks)") : n)} />}
          {report.items.length > 0 && <Table inCredits={inCredits} title={t("Costliest")} rows={report.items} name={(n) => itemName(n, report.journals.filter((j) => j.name !== "(none)").length)} />}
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
          <th className="w-14 text-right font-medium">{t("Calls")}</th>
          <th className="w-28 text-right font-medium">{t("Cost")}</th>
        </tr>
      </thead>
      <tbody>
        {rows.map((r) => (
          <tr key={r.name} title={tokens(r)}>
            <td className="truncate py-0.5 pr-2 select-text">
              {name(r.name)}
              {r.stopped > 0 && <span className="text-muted"> · {t("{n} stopped", { n: r.stopped })}</span>}
            </td>
            <td className="text-right tabular-nums">{r.calls}</td>
            <td className={`text-right whitespace-nowrap tabular-nums ${inCredits && !r.credits ? "text-muted" : ""}`}>{cost(r, inCredits)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
