import { useEffect, useState } from "react";
import { api, type LocalAgentSettings as Info } from "./api";
import { errorText } from "./Pairing";

/** Sent on the window when this computer's agent is picked or renamed. */
export const LOCAL_AGENT_CHANGED = "todayd-local-agent";

/**
 * Settings' agent of this computer (docs/epics/local-agent.md, LOCAL-4): the agent program that answers in a
 * journal with no pod when I press Send, picked from those Todayd knows, and the agent's name there. Off until
 * one is picked; one that isn't installed can't be. A computer's only: nothing on a phone runs a program.
 *
 * Whether a program is signed in isn't known without running it, so the section says how to sign in, and a run
 * that finds it isn't says so in the thread (`Failure::said` in the core's local.rs).
 */
export function LocalAgentSettings(props: { onChange?: () => void }) {
  const [info, setInfo] = useState<Info | null>(null);
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.localAgentSettings().then(
      (found) => {
        setInfo(found);
        setName(found.name);
      },
      () => {},
    );
  }, []);
  if (!info) return null;

  const save = (program: string | null, named: string) =>
    api.localAgentSet(program, named).then(
      (next) => {
        setInfo(next);
        setName(next.name);
        setError(null);
        props.onChange?.();
        // The open journal's editor asks who answers again (App.tsx).
        window.dispatchEvent(new Event(LOCAL_AGENT_CHANGED));
      },
      (e) => setError(errorText(e)),
    );
  const picked = info.programs.find((p) => p.id === info.picked);

  return (
    <section className="pt-6">
      <h3 className="pb-2 text-xs font-semibold tracking-wide text-muted uppercase">Agent on this computer</h3>
      <p className="pb-2 text-xs text-muted">
        Answers in a journal that isn't on a pod, when you press Send: an agent program you already have on this computer, on your account with it.
      </p>
      <label className="flex items-center gap-3">
        <span className="flex-1">Answers with</span>
        <select aria-label="Answers with" className="rounded border border-line bg-bg px-2 py-1" value={info.picked ?? ""} onChange={(e) => void save(e.target.value || null, name)}>
          <option value="">Off</option>
          {info.programs.map((p) => (
            <option key={p.id} value={p.id} disabled={!p.found}>
              {p.found ? p.title : `${p.title} (not found on this computer)`}
            </option>
          ))}
        </select>
      </label>
      {picked && (
        <>
          <label className="flex items-center gap-3 pt-2">
            <span className="flex-1">Name</span>
            <input
              aria-label="The agent's name"
              className="w-32 rounded border border-line bg-bg px-2 py-0.5 text-fg"
              value={name}
              onChange={(e) => setName(e.target.value)}
              onBlur={() => name.trim() !== info.name && void save(info.picked, name)}
            />
          </label>
          <p className="pt-2 text-xs text-muted">
            What it reads from a journal goes to {picked.provider}. If {picked.title} isn't signed in, run <code>{picked.sign_in}</code> in a terminal.
          </p>
        </>
      )}
      {error && <p className="pt-2 text-xs text-danger">{error}</p>}
    </section>
  );
}
