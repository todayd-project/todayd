import { useEffect, useState, type ReactNode } from "react";
import { api, type LocalAbilities } from "./api";

/**
 * Settings' Tools for this computer (docs/epics/local-agent.md, LOCAL-4): what the agent program can do in a journal
 * that isn't on a pod, and what needs a pod, in rows drawn as the pod's Tools draws its own (Tools.tsx): a title in
 * the pane's type with the names small and muted beside it, a switch's box at the right. `children` are the switches
 * that come first, as the pod's do (search by meaning). One thing to switch: Run Python, off until turned on,
 * since it runs a program on this computer (in a sandbox); where it can't run, the reason stands in the switch's
 * place. The rest is as given: the journal's tools and the program's own web search. A name opens its lines under
 * the row, as the pod's Built in does.
 * The words are Rust's, from the guides (`skills::local_abilities`), so the page and the agent's own instructions say
 * the same.
 */
export function LocalTools({ children }: { children?: ReactNode }) {
  const [said, setSaid] = useState<LocalAbilities | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  useEffect(() => {
    api.localAgentAbilities().then(setSaid, () => setSaid(null));
  }, []);
  if (!said) return null;
  const opened = said.works.find((a) => a.title === open);

  return (
    <section className="pt-4" data-local-tools>
      <h3 className="pb-2 text-xs font-semibold tracking-wide text-muted uppercase">Tools</h3>
      {children}
      <div className="mt-2 flex items-baseline gap-3 py-0.5">
        <span className="shrink-0">Built in</span>
        <span className="min-w-0 flex-1 text-xs text-muted" data-works>
          {said.works.map((a, i) => (
            <span key={a.title}>
              {i > 0 && " · "}
              <button
                aria-expanded={open === a.title}
                className={`underline-offset-2 hover:text-fg hover:underline ${open === a.title ? "text-fg underline" : ""}`}
                onClick={() => setOpen(open === a.title ? null : a.title)}
              >
                {a.title}
              </button>
            </span>
          ))}
        </span>
      </div>
      {opened && (
        <div className="mt-2 rounded border border-line p-3 text-xs" data-local-ability>
          <p>{opened.short}</p>
          {opened.here && <p className="mt-1.5 text-muted">{opened.here}</p>}
          {opened.pod_only && <p className="mt-1.5 text-muted">{opened.pod_only}</p>}
          {opened.name === "python" &&
            (said.python.unavailable ? (
              <p className="mt-2 text-muted" data-python-unavailable>
                {said.python.unavailable}
              </p>
            ) : (
              <label className="mt-2 flex items-center gap-3" data-python-switch>
                <span className="flex-1">Let the agent run Python on this computer</span>
                <input type="checkbox" checked={said.python.on} onChange={(e) => api.localPythonSet(e.target.checked).then(setSaid, () => {})} />
              </label>
            ))}
        </div>
      )}
      <div className="mt-2 flex items-baseline gap-3 py-0.5">
        <span className="shrink-0">Needs a pod</span>
        <span className="min-w-0 flex-1 text-xs text-muted" data-needs-pod>
          {said.pod.join(" · ")}
        </span>
      </div>
    </section>
  );
}
