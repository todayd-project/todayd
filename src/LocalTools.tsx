import { useEffect, useState } from "react";
import { api, type LocalAbilities } from "./api";

/**
 * Settings' Tools for this computer (docs/epics/local-agent.md, LOCAL-4): what the agent program can do in a journal
 * that isn't on a pod, and in one muted line what needs a pod. One thing to switch: Run Python, off until turned on,
 * since it runs a program on this computer (in a sandbox); where it can't run, the reason stands in the switch's
 * place. The rest is as given: the journal's tools and the program's own web search. A name opens its lines under
 * the row, as the pod's Built in does.
 * The words are Rust's, from the guides (`skills::local_abilities`), so the page and the agent's own instructions say
 * the same.
 */
export function LocalTools() {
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
      <p className="pb-2 text-xs text-muted">What the agent on this computer can do in a journal that isn't on a pod.</p>
      <p className="flex flex-wrap gap-x-3 gap-y-1">
        {said.works.map((a) => (
          <button
            key={a.title}
            aria-expanded={open === a.title}
            className={`underline decoration-line underline-offset-4 hover:text-fg ${open === a.title ? "text-fg" : ""}`}
            onClick={() => setOpen(open === a.title ? null : a.title)}
          >
            {a.title}
          </button>
        ))}
      </p>
      {opened && (
        <div className="mt-2 rounded border border-line p-3 text-sm" data-local-ability>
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
      <p className="mt-4 text-xs text-muted" data-needs-pod>
        Needs a pod: {said.pod.join(", ")}.
      </p>
    </section>
  );
}
