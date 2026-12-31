import { useEffect, useState } from "react";
import { Sparkles, X } from "lucide-react";
import { api, type LocalAgentOffer as Offer, type LocalAgentSettings as Info } from "./api";
import { MeetDialog, TriggersField } from "./Agent";
import { Modal } from "./dialog";
import { buttonClass, errorText } from "./Pairing";
import { msg, t, tr } from "./i18n";

/** Sent on the window when this computer's agent is picked or renamed. */
export const LOCAL_AGENT_CHANGED = "todayd-local-agent";

/** A program's words for the depths of its thought, as settings says them. */
const EFFORTS: Record<string, string> = { low: msg("Low"), medium: msg("Medium"), high: msg("High"), xhigh: msg("Higher"), max: msg("Highest") };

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
      <h3 className="pb-2 text-xs font-semibold tracking-wide text-muted uppercase">{t("Agent")}</h3>
      <p className="pb-2 text-xs text-muted">
        {t("Runs on this computer, when you press Send in a journal that isn't on a pod: an agent program you already have, on your account with it.")}
      </p>
      <label className="flex items-center gap-3">
        <span className="flex-1">{t("Answers with")}</span>
        <select aria-label={t("Answers with")} className="rounded border border-line bg-bg px-2 py-1" value={info.picked ?? ""} onChange={(e) => void save(e.target.value || null, name)}>
          <option value="">{t("Off")}</option>
          {info.programs.map((p) => (
            <option key={p.id} value={p.id} disabled={!p.found}>
              {p.found ? p.title : t("{title} (not found on this computer)", { title: p.title })}
            </option>
          ))}
        </select>
      </label>
      {picked && (
        <>
          <label className="flex items-center gap-3 pt-2">
            <span className="flex-1">{t("Name")}</span>
            <input
              aria-label={t("The agent's name")}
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
                <span className="flex-1">{t("Ask with")}</span>
                <div className="flex w-64 max-w-full">
                  <TriggersField name={info.name} triggers={props.triggers} onSave={props.onTriggers} />
                </div>
              </div>
              <p className="pt-1 text-xs text-muted">{t("A log that starts with one of these asks {name}, in any case. Up to three, for this journal; its name follows a rename.", { name: info.name })}</p>
            </>
          )}
          <label className="flex items-center gap-3 pt-2">
            <span className="flex-1">{t("Model")}</span>
            <input
              aria-label={t("The agent's model")}
              className="w-48 rounded border border-line bg-bg px-2 py-0.5 text-fg"
              list="local-agent-models"
              placeholder={t("{title}'s own choice", { title: picked.title })}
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
          {!info.model && <p className="pt-1 text-xs text-muted">{t("Pick a model: a mid-tier reasoning model is recommended. Until then {title} answers with its own choice.", { title: picked.title })}</p>}
          {info.effort && (
            <label className="flex items-center gap-3 pt-2">
              <span className="flex-1">{t("Effort")}</span>
              <select aria-label={t("The agent's effort")} className="rounded border border-line bg-bg px-2 py-1" value={info.effort} onChange={(e) => void save(info.picked, name, { effort: e.target.value })}>
                {info.efforts.map((effort) => (
                  <option key={effort} value={effort}>
                    {t(EFFORTS[effort] ?? effort)}
                  </option>
                ))}
              </select>
            </label>
          )}
          <p className="pt-2 text-xs text-muted">
            {tr("What it reads from a journal goes to {provider}. If {title} isn't signed in, run {command} in a terminal.", { provider: picked.provider, title: picked.title, command: <code>{picked.sign_in}</code> })}
          </p>
        </>
      )}
      {error && <p className="pt-2 text-xs text-danger">{error}</p>}
    </section>
  );
}

/**
 * The offer of an agent in a journal with no pod (the developer, 2026-12-31: someone who starts writing with no
 * pod never opens settings, so the agent isn't found): the programs Todayd found on this computer, one to pick,
 * and the name it answers to. Where what it reads goes is said before the pick, by the program picked. Made once
 * on today's page (`App.tsx`), and again from a post that asks with no one to answer (`send.ts`).
 *
 * A pick is saved as settings saves it, and the welcome's dialog follows (`MeetDialog`), as it follows the naming
 * of a pod's agent. "Not now" is kept, so the offer isn't made by itself again; a click outside only closes it.
 */
export function LocalAgentOffer({ offer, onClose }: { offer: Offer; onClose: () => void }) {
  const [picked, setPicked] = useState(offer.programs[0].id);
  const [name, setName] = useState(offer.name);
  const [error, setError] = useState<string | null>(null);
  // The name it was given, while the welcome's dialog shows.
  const [met, setMet] = useState<string | null>(null);
  const program = offer.programs.find((p) => p.id === picked) ?? offer.programs[0];
  const one = offer.programs.length === 1;

  const use = () =>
    api.localAgentSet(program.id, name.trim() || offer.name).then(
      (next) => {
        // The open journal's editor asks who answers again (App.tsx).
        window.dispatchEvent(new Event(LOCAL_AGENT_CHANGED));
        setMet(next.name);
      },
      (e) => setError(errorText(e)),
    );
  const notNow = () => {
    void api.localAgentOfferAnswered().catch(() => {});
    onClose();
  };

  if (met) return <MeetDialog name={met} character="" credit="" lessons={false} onClose={onClose} />;
  return (
    <Modal onCancel={onClose} className="items-center p-6 max-sm:p-3">
      <div role="dialog" aria-label={t("An agent for your journal")} className="flex w-full max-w-sm flex-col gap-3 rounded-lg border border-line bg-panel p-5 lg:max-w-md lg:gap-4 lg:p-7" data-agent="offer">
        <h2 className="text-lg font-semibold lg:text-xl">{t("An agent for your journal")}</h2>
        {one ? (
          <p>{t("Todayd found {title} on this computer. It can answer when you ask in your log.", { title: program.title })}</p>
        ) : (
          <>
            <p>{t("Todayd found these on this computer. Pick one, and it answers when you ask in your log.")}</p>
            <div className="flex flex-col gap-1" role="radiogroup" aria-label={t("Answers with")}>
              {offer.programs.map((p) => (
                <label key={p.id} className="flex items-center gap-2">
                  <input type="radio" name="local-agent-offer" checked={p.id === program.id} onChange={() => setPicked(p.id)} />
                  <span>{p.title}</span>
                </label>
              ))}
            </div>
          </>
        )}
        <label className="flex items-center gap-3">
          <span>{t("Name")}</span>
          <input aria-label={t("The agent's name")} className="w-32 rounded border border-line bg-bg px-2 py-0.5 text-fg" value={name} onChange={(e) => setName(e.target.value)} />
        </label>
        <p className="text-xs text-muted" data-agent="offer-goes">
          {t("It runs on your account with it. What it reads from your journal goes to {provider}.", { provider: program.provider })}
        </p>
        {error && <p className="text-xs text-danger">{error}</p>}
        <div className="flex items-center gap-3">
          <button className="ml-auto text-xs text-muted hover:text-fg" onClick={notNow}>
            {t("Not now")}
          </button>
          <button className={buttonClass} autoFocus onClick={() => void use()}>
            {t("Use {title}", { title: program.title })}
          </button>
        </div>
      </div>
    </Modal>
  );
}

/** The programs' names as one of them to pick: "Claude Code", "Claude Code or Codex", "Claude Code, Codex or Devin". */
function named(titles: string[]): string {
  return titles.length < 2 ? titles.join("") : t("{titles} or {last}", { titles: titles.slice(0, -1).join(", "), last: titles[titles.length - 1] });
}

/**
 * One line over today for someone who turned the offer down (the developer, 2026-12-31: skipping is fine, not
 * knowing the app can do this isn't): the programs found on this computer can answer in the journal, with the way
 * to the offer. Its × takes it away for a while: when it is back is Rust's (`nudge` in the offer; 1, 3, 7, 14 and
 * 30 days after each ×, then never).
 *
 * A quiet line in the text's column, under the day's title: no bar (the developer, 2026-12-31, of a bar across
 * the page with its button at the far edge: "too ugly"). Its two controls follow its words.
 */
export function LocalAgentNudge({ offer, onSetUp, onClose }: { offer: Offer; onSetUp: () => void; onClose: () => void }) {
  const titles = offer.programs.map((p) => p.title);
  return (
    <div className="mx-auto flex w-full max-w-(--page-width) shrink-0 flex-wrap items-center gap-x-2 pr-(--page-gutter-text) pb-2 pl-(--page-gutter) text-sm text-muted max-sm:px-4" data-agent="nudge">
      <Sparkles size={14} className="shrink-0 text-link" aria-hidden />
      <span>{t("{programs} can answer you here.", { programs: named(titles) })}</span>
      <button className="text-link hover:underline" onClick={onSetUp}>
        {t("Set it up")}
      </button>
      <button className="rounded p-0.5 text-muted hover:bg-hover hover:text-fg" aria-label={t("Not now")} title={t("Not now")} onClick={onClose}>
        <X size={13} />
      </button>
    </div>
  );
}
