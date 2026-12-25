import { useEffect, useState } from "react";
import { api, type LocalAgentSettings as Info } from "./api";
import { TriggersField } from "./Agent";
import { errorText } from "./Pairing";

/** Sent on the window when this computer's agent is picked or renamed. */
export const LOCAL_AGENT_CHANGED = "todayd-local-agent";

/** A program's words for the depths of its thought, as settings says them. */
const EFFORTS: Record<string, string> = { low: "Low", medium: "Medium", high: "High", xhigh: "Higher", max: "Highest" };

/**
 * Settings' agent of this computer (docs/epics/local-agent.md, LOCAL-4): the agent program that answers in a
 * journal with no pod when I press Send, picked from those Todayd knows, and the agent's name there. Off until
 * one is picked; one that isn't installed can't be. A computer's only: nothing on a phone runs a program.
 *
 * Whether a program is signed in isn't known without running it, so the section says how to sign in, and a run
 * that finds it isn't says so in the thread (`Failure::said` in the core's local.rs).
 *
 * The model and the depth of thought are the picked program's, kept for each. The model is a name of the
 * program's, typed or taken from those it offers (a `datalist`: a text field with suggestions, so a model newer
 * than this build can be named); it starts as the middle model of those offered, and where none of those is
 * offered it is empty, the program answers with its own choice, and a line asks me to pick. The effort is shown
 * only for a program that takes one.
 */
export function LocalAgentSettings(props: {
  onChange?: () => void;
  /** What starts a log that asks it in the open journal, while that journal is this computer's own; with `onTriggers`, shown to change. */
  triggers?: string[];
  onTriggers?: (triggers: string[]) => void;
}) {
  const [info, setInfo] = useState<Info | null>(null);
  const [name, setName] = useState("");
  const [model, setModel] = useState("");
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.localAgentSettings().then(
      (found) => {
        setInfo(found);
        setName(found.name);
        setModel(found.model);
      },
      () => {},
    );
  }, []);
  if (!info) return null;

  const save = (program: string | null, named: string, more?: { model?: string; effort?: string }) =>
    api.localAgentSet(program, named, more).then(
      (next) => {
        setInfo(next);
        setName(next.name);
        setModel(next.model);
        setError(null);
        props.onChange?.();
        // The open journal's editor asks who answers again (App.tsx).
        window.dispatchEvent(new Event(LOCAL_AGENT_CHANGED));
      },
      (e) => setError(errorText(e)),
    );
  const picked = info.programs.find((p) => p.id === info.picked);

  return (
    <section className="pt-4">
      <h3 className="pb-2 text-xs font-semibold tracking-wide text-muted uppercase">Agent</h3>
      <p className="pb-2 text-xs text-muted">
        Runs on this computer, when you press Send in a journal that isn't on a pod: an agent program you already have, on your account with it.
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
          {/* As a pod's agent has it (Agent.tsx): the journal's own words, `//`, its name and Hey until changed. It was
              missing here, so a journal with no pod could only be asked with the defaults (the developer, 2026-12-25). */}
          {props.triggers && props.onTriggers && (
            <>
              <div className="flex items-center gap-3 pt-2">
                <span className="flex-1">Ask with</span>
                <div className="flex w-64 max-w-full">
                  <TriggersField name={info.name} triggers={props.triggers} onSave={props.onTriggers} />
                </div>
              </div>
              <p className="pt-1 text-xs text-muted">A log that starts with one of these asks {info.name}, in any case. Up to three, for this journal; its name follows a rename.</p>
            </>
          )}
          <label className="flex items-center gap-3 pt-2">
            <span className="flex-1">Model</span>
            <input
              aria-label="The agent's model"
              className="w-48 rounded border border-line bg-bg px-2 py-0.5 text-fg"
              list="local-agent-models"
              placeholder={`${picked.title}'s own choice`}
              value={model}
              onChange={(e) => setModel(e.target.value)}
              onBlur={() => model.trim() !== info.model && void save(info.picked, name, { model: model.trim() })}
            />
            <datalist id="local-agent-models">
              {info.models.map((m) => (
                <option key={m} value={m} />
              ))}
            </datalist>
          </label>
          {!info.model && <p className="pt-1 text-xs text-muted">Pick a model: a mid-tier reasoning model is recommended. Until then {picked.title} answers with its own choice.</p>}
          {info.effort && (
            <label className="flex items-center gap-3 pt-2">
              <span className="flex-1">Effort</span>
              <select aria-label="The agent's effort" className="rounded border border-line bg-bg px-2 py-1" value={info.effort} onChange={(e) => void save(info.picked, name, { effort: e.target.value })}>
                {info.efforts.map((effort) => (
                  <option key={effort} value={effort}>
                    {EFFORTS[effort] ?? effort}
                  </option>
                ))}
              </select>
            </label>
          )}
          <p className="pt-2 text-xs text-muted">
            What it reads from a journal goes to {picked.provider}. If {picked.title} isn't signed in, run <code>{picked.sign_in}</code> in a terminal.
          </p>
        </>
      )}
      {error && <p className="pt-2 text-xs text-danger">{error}</p>}
    </section>
  );
}
