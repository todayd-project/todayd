import { useEffect, useState } from "react";
import { api, type LocalAbilities } from "./api";

/**
 * Settings' Tools for this computer (docs/epics/local-agent.md, LOCAL-4): what the agent program can do in a journal
 * that isn't on a pod, and in one muted line what needs a pod. Nothing to switch: the program is given the journal's
 * tools and its own web search, and nothing else. A name opens its lines under the row, as the pod's Built in does.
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
        </div>
      )}
      <p className="mt-4 text-xs text-muted" data-needs-pod>
        Needs a pod: {said.pod.join(", ")}.
      </p>
    </section>
  );
}
