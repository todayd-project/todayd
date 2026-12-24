import { useEffect, useRef, useState } from "react";
import { whenOnline } from "./online";
import { api, type WorkflowSummary, type Workflows as All } from "./api";
import { ask, Modal } from "./dialog";
import { errorText } from "./Pairing";

// The workflows' view (docs/epics/done/agent-workflows.md, WF-8): every workflow
// not finished, wherever it was asked for, and those finished in the last
// 30 days. Only the agent opens it, by its link (`todayd:workflows`), when
// a workflow elsewhere is in the way or I ask how they stand: nothing in the
// app points here on its own (a rare case, kept out of sight).
//
// The pod builds what it shows, Cancel's preview included; a button sends
// its word to the pod, whose runner takes it as it takes a plan's post's.
// In a journal with no pod the app's own Rust does both, from the plans
// kept beside the journal (docs/epics/local-agent.md, LOCAL-20): the same
// two commands, which turn there.

/** How often the view asks the pod again while open: the runner moves on by itself. */
const REFRESH_MS = 2000;

const LABELS: Record<string, [string, string]> = {
  "wf-start": ["Start", "Carry out the plan"],
  "wf-resume": ["Resume", "Carry on from the next step"],
  "wf-check": ["Check now", "I've approved or rejected the changes: look now"],
  "wf-keep": ["End here", "End it here, keeping what's done"],
  "wf-cancel": ["Undo all", "Put back what it did"],
};

const STATUS: Record<WorkflowSummary["status"], string> = {
  planned: "not started",
  running: "running",
  waiting: "waiting for you",
  paused: "paused",
  finished: "finished",
};

const MARKS: Record<string, string> = { done: "✓", failed: "✗" };

const capital = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/** How often the corner's indicator asks the pod (`useUnfinished`). */
const INDICATOR_MS = 15000;

/**
 * The corner's indicator (beside Notes and Reminders): every workflow not
 * finished, planned ones included, so it stays on until each is finished or
 * cancelled (the developer, 2026-11-09); `null` hides it. The ring
 * (`needsYou`) is for one waiting for me or paused; the tooltip says how
 * many of each kind.
 */
export function indicator(all: All | null): { count: number; needsYou: boolean; label: string } | null {
  const open = all?.active ?? [];
  if (open.length === 0) return null;
  const of = (...states: WorkflowSummary["status"][]) => open.filter((w) => states.includes(w.status)).length;
  const [needsYou, planned, running] = [of("waiting", "paused"), of("planned"), of("running")];
  const count = open.length;
  const head = count === 1 ? "1 unfinished workflow" : `${count} unfinished workflows`;
  const parts = [needsYou > 0 && `${needsYou} ${needsYou === 1 ? "needs" : "need"} you`, planned > 0 && `${planned} not started`, running > 0 && `${running} running`].filter(Boolean);
  return { count, needsYou: needsYou > 0, label: `${head}: ${parts.join(", ")}` };
}

/** The journal's workflows while they can be asked for (a pod reached, or a journal with none, whose own the app keeps), asked again every so often and when the window comes back: for the corner's indicator. `refresh` asks at once. */
export function useUnfinished(connected: boolean): { all: All | null; refresh: () => void } {
  const [all, setAll] = useState<All | null>(null);
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (!connected) {
      setAll(null);
      return;
    }
    let alive = true;
    const load = () =>
      void api
        .workflows()
        .then((next) => alive && setAll(next))
        .catch(() => alive && setAll(null));
    load();
    const timer = window.setInterval(load, INDICATOR_MS);
    window.addEventListener("focus", load);
    return () => {
      alive = false;
      window.clearInterval(timer);
      window.removeEventListener("focus", load);
    };
  }, [connected, tick]);
  return { all, refresh: () => setTick((n) => n + 1) };
}

/** What Undo all (Cancel, for a plan not started) asks before it acts: what it will put back, from the steps' undos. */
export function cancelQuestion(w: WorkflowSummary) {
  const message =
    w.undoes.length === 0 ? "Nothing has changed yet: the plan is dropped." : `This will:\n${w.undoes.map((u) => `• ${capital(u)}`).join("\n")}`;
  return w.undoes.length === 0
    ? { title: `Cancel “${w.title}”?`, message, ok: "Cancel it", cancel: "Keep it" }
    : { title: `Undo all of “${w.title}”?`, message, ok: "Undo all", cancel: "Keep it" };
}

type Props = {
  /**
   * A link in the view: a thread, a chat or a note's page. Closes the view.
   * `from`: where the workflow was asked for, the way back from a note's
   * page it waits on.
   */
  onLink: (target: string, from?: string) => void;
  onClose: () => void;
};

export function Workflows({ onLink, onClose }: Props) {
  const [all, setAll] = useState<All | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const alive = useRef(true);

  async function load() {
    try {
      const next = await api.workflows();
      if (alive.current) {
        setAll(next);
        setError("");
      }
    } catch (e) {
      if (alive.current) setError(errorText(e));
    }
  }

  useEffect(() => {
    alive.current = true;
    void load();
    const timer = window.setInterval(() => void load(), REFRESH_MS);
    return () => {
      alive.current = false;
      window.clearInterval(timer);
    };
  }, []);

  async function press(w: WorkflowSummary, word: string) {
    if (word === "wf-cancel" && !(await ask(cancelQuestion(w)))) return;
    setBusy(w.id);
    try {
      await whenOnline(() => api.workflowAct(w.id, word));
    } catch (e) {
      setError(errorText(e));
    }
    await load();
    setBusy(null);
  }

  const open = (target: string, from?: string) => {
    onClose();
    onLink(target, from);
  };

  return (
    <Modal onCancel={onClose} className="items-start p-6 pt-16 max-sm:p-0">
      {/* On a phone the whole screen, as Settings: sized to its content, the
          day showed under it and, dimmed on a dark theme, read as part of
          it (the developer's finding, 2026-11-09). */}
      <div role="dialog" aria-label="Workflows" className="flex max-h-[80vh] w-full max-w-xl flex-col rounded-lg border border-line bg-panel max-sm:h-full max-sm:max-h-full max-sm:max-w-none max-sm:rounded-none max-sm:border-0">
        <div className="flex items-center justify-between border-b border-line px-5 py-3">
          <h2 className="font-semibold">Workflows</h2>
          <button className="px-1 text-muted hover:text-fg" aria-label="Close" onClick={onClose}>
            ×
          </button>
        </div>
        <div className="overflow-y-auto px-5 py-3">
          {error && <p className="mb-2 text-sm text-danger select-text">{error}</p>}
          {all && all.active.length === 0 && <p className="text-sm text-muted">No workflow is open.</p>}
          {all?.active.map((w) => (
            <Workflow key={w.id} w={w} busy={busy === w.id} onPress={(word) => void press(w, word)} onLink={open} />
          ))}
          {all && all.done.length > 0 && (
            <details className="mt-3 text-sm">
              <summary className="cursor-pointer text-muted">Finished in the last 30 days ({all.done.length})</summary>
              {all.done.map((w) => (
                <Workflow key={w.id} w={w} busy={false} onPress={() => {}} onLink={open} />
              ))}
            </details>
          )}
        </div>
      </div>
    </Modal>
  );
}

function Workflow({ w, busy, onPress, onLink }: { w: WorkflowSummary; busy: boolean; onPress: (word: string) => void; onLink: (target: string, from?: string) => void }) {
  const link = (label: string, target: string, from?: string) => (
    <a
      href={target}
      className="text-link hover:underline"
      onClick={(e) => {
        e.preventDefault();
        onLink(target, from);
      }}
    >
      {label}
    </a>
  );
  return (
    <section className="border-b border-line py-3 text-sm last:border-b-0" data-workflow={w.id}>
      <div className="flex items-baseline justify-between gap-3">
        <h3 className="font-medium">{w.title}</h3>
        <span className="shrink-0 text-xs text-muted">{STATUS[w.status]}</span>
      </div>
      {/* Where the eye goes first, under the title (the developer's second pass, 2026-11-09: "thread deleted" at the end of the quote went unseen). */}
      {w.gone && <p className="mt-0.5 text-xs font-medium text-accent">{w.gone}</p>}
      <p className="mt-0.5 text-xs text-muted">
        You asked: “{w.asked}”{w.from && <> · {link(w.from.label, w.from.target)}</>}
      </p>
      <ol className="mt-2 space-y-0.5">
        {w.steps.map((s, i) => (
          <li key={i} className={s.state === "undone" || s.state === "dropped" ? "text-muted line-through" : ""}>
            <span className="inline-block w-4 text-muted">{MARKS[s.state] ?? "○"}</span>
            {i + 1}. {s.says}
            {s.state === "failed" && s.result && <span className="text-muted"> · didn't go: {s.result}</span>}
            {s.waits.map((wait) => (
              <span key={wait.target} className="text-accent">
                {" "}
                · {link(wait.left === 0 ? `settled on ${wait.title}` : `${wait.left} ${wait.left === 1 ? "change" : "changes"} to approve on ${wait.title}`, wait.target, w.from?.target)}
              </span>
            ))}
          </li>
        ))}
      </ol>
      {w.note && <p className="mt-2 text-xs text-muted">{w.note.replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")}</p>}
      {w.actions.length > 0 && (
        <div className="mt-2 flex gap-2">
          {w.actions.map((word) => {
            // A plan not started has nothing to undo: Cancel drops it.
            const [label, title] = word === "wf-cancel" && w.status === "planned" ? ["Cancel", "Drop the plan: nothing has changed"] : (LABELS[word] ?? [word, ""]);
            // With nothing left to start or resume (a program's plan, all made), End here is the step forward.
            const go = word === "wf-start" || word === "wf-resume" || (word === "wf-keep" && !w.actions.includes("wf-resume") && w.status === "paused");
            return (
              <button
                key={word}
                title={title}
                disabled={busy}
                className={`rounded-md px-2.5 py-0.5 text-xs disabled:opacity-50 ${go ? "bg-accent font-semibold text-bg" : "border border-line text-muted hover:text-fg"}`}
                onClick={() => onPress(word)}
              >
                {label}
              </button>
            );
          })}
        </div>
      )}
    </section>
  );
}
