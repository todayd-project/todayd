/**
 * The welcome screen, shown with no journal open (docs/epics/beta-first-start.md,
 * "The plan"). Two ways to start, the same size, each with one line on what
 * it gives: writing on this device with no pod, or joining with an
 * invitation, which makes a pod. A step down, the way in for a device whose
 * pod is already in use elsewhere. The word "pod" isn't on the first
 * screen: the join's first step explains it.
 *
 * It keeps no state of its own but the pod a join made: the step is the
 * parent's (`App.tsx` also sets it when a journal is closed), and each way
 * in ends in a callback that opens a journal there.
 */
import { useState } from "react";
import { ArrowLeft, BookOpen, Cloud } from "lucide-react";
import type { Joined, KnownJournal, PodJournal } from "./api";
import { GetJournal, journalWhere } from "./Pairing";
import { JoinForm, JoinedNote } from "./PrivatePassword";
import { t } from "./i18n";

/**
 * `known`: the journals this device knows, to open one; `choose`: the ways
 * in; `join`: an invitation's steps; `pod`: a device whose pod is in use
 * on another.
 */
export type WelcomeStep = "known" | "choose" | "join" | "pod";

/** The journal an invitation starts with, named on the button that opens it. */
export const FIRST_JOURNAL = "My Journal";

export function Welcome({
  step,
  onStep,
  known,
  error,
  onStart,
  onKnown,
  onPodJournal,
  onJoined,
}: {
  step: WelcomeStep;
  onStep: (step: WelcomeStep) => void;
  /** The journals this device knows whose folders are there. */
  known: KnownJournal[];
  error: string | null;
  /** Start writing: a journal on this device, with no pod. */
  onStart: () => void;
  onKnown: (journal: KnownJournal) => void;
  /** A journal of the pod picked to open here. */
  onPodJournal: (journal: PodJournal) => Promise<void>;
  /** A pod was made from an invitation: its first journal is made on it and opened. */
  onJoined: (joined: Joined) => Promise<void>;
}) {
  /** What the invitation made, shown until its journal opens. */
  const [joined, setJoined] = useState<Joined | null>(null);
  const [opening, setOpening] = useState(false);

  return (
    <div className="flex h-full flex-col items-center justify-center gap-4 px-4">
      <h1 className="text-2xl font-semibold">Todayd</h1>
      {joined ? (
        <div className="flex w-full max-w-md flex-col gap-3">
          <JoinedNote joined={joined} first />
          <button
            className="self-center rounded bg-accent px-3 py-1 text-bg hover:brightness-110 disabled:opacity-50"
            disabled={opening}
            onClick={() => {
              setOpening(true);
              void onJoined(joined).finally(() => setOpening(false));
            }}
          >
            {opening ? t("Opening…") : t("Open {name}", { name: FIRST_JOURNAL })}
          </button>
          {/* A new pod's first start takes up to a minute (55 s on a phone): said while it does. */}
          {opening && <p className="self-center text-xs text-muted">{t("Your pod is starting: the first time takes up to a minute.")}</p>}
        </div>
      ) : step === "join" ? (
        <div className="w-full max-w-md">
          <JoinForm onCancel={() => onStep("choose")} onJoined={setJoined} />
        </div>
      ) : step === "pod" ? (
        <GetJournal onOpen={onPodJournal} onBack={() => onStep("choose")} />
      ) : step === "known" ? (
        <>
          <p className="text-muted">{t("Which journal do you want to open?")}</p>
          <div className="flex w-80 max-w-full flex-col gap-1 rounded border border-line bg-panel p-1">
            {known.map((k) => (
              <button key={k.path} title={k.path} className="flex flex-col rounded px-3 py-1.5 text-left hover:bg-hover" onClick={() => onKnown(k)}>
                <span className="truncate text-fg">{k.name}</span>
                <span className="truncate text-xs text-muted">{journalWhere(k)}</span>
              </button>
            ))}
          </div>
          <button className="text-xs text-muted hover:text-fg" onClick={() => onStep("choose")}>
            {t("Another journal…")}
          </button>
        </>
      ) : (
        <>
          {/* Two ways to start, as important as each other (the developer, 2026-11-30): the same size, one line each. */}
          <div className="flex w-64 max-w-full flex-col gap-4">
            <Way label={t("Start writing")} icon={<BookOpen size={16} />} line={t("Your journal, on this device.")} onClick={onStart} />
            <Way
              accent
              label={t("I have an invitation")}
              icon={<Cloud size={16} />}
              line={t("Adds sync between your devices and an AI assistant.")}
              onClick={() => onStep("join")}
            />
          </div>
          {/* A step down: it follows one of the two above, done on another device. A button, not text, which read as a statement (2026-11-21). */}
          <button className="mt-2 rounded bg-hover px-3 py-1 text-xs text-muted hover:bg-line hover:text-fg" onClick={() => onStep("pod")}>
            {t("I use Todayd on another device")}
          </button>
          {/* No "Import a folder…" here (the developer, 2026-11-30: four choices were too many): it is in settings' Journal menu. */}
          {known.length > 0 && (
            <button className="text-xs text-muted hover:text-fg" onClick={() => onStep("known")}>
              <ArrowLeft size={12} className="mr-1 inline" />
              {t("Back to my journals")}
            </button>
          )}
        </>
      )}
      {error && <p className="text-danger select-text">{error}</p>}
    </div>
  );
}

/** One of the two ways to start: its button, the column's width, and what it gives under it. */
function Way({ label, icon, line, accent, onClick }: { label: string; icon: React.ReactNode; line: string; accent?: boolean; onClick: () => void }) {
  const color = accent ? "bg-accent text-bg hover:brightness-110" : "bg-hover text-fg hover:bg-line";
  return (
    <div className="flex flex-col gap-1">
      <button onClick={onClick} className={`flex items-center justify-center gap-2 rounded px-3 py-1.5 ${color}`}>
        {icon} {label}
      </button>
      <p className="text-center text-xs text-balance text-muted">{line}</p>
    </div>
  );
}
