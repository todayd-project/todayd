// A note's document as it was (the developer, 2026-11-13: a merge lands
// as the model wrote it, so the earlier contents have to be there to read
// and to take from by hand). The pod keeps every version of a file; this
// lists the note's, the newest first, and shows one as plain markdown to
// select and copy. It changes nothing: what I want back, I put back myself.
//
// One row of controls over the text, as small on a phone as on the
// desktop: the version (a native select, which a phone shows as its own
// picker), a step older and newer, Copy, and close.

import { useEffect, useState } from "react";
import { ChevronLeft, ChevronRight, X } from "lucide-react";
import { api, isApiError, type NoteHistory as History, type NoteVersion } from "./api";
import { Modal } from "./dialog";
import { clockTime } from "./clock";
import { locale, t, tr } from "./i18n";

/** When a version was written, as its row says it: "Fri, Nov 13, 17:04" (or "5:04 pm", clock.ts). */
export function versionTime(at: number): string {
  const d = new Date(at * 1000);
  const day = d.toLocaleDateString(locale(), { weekday: "short", month: "short", day: "numeric" });
  return `${day}, ${clockTime(`${d.getHours()}:${String(d.getMinutes()).padStart(2, "0")}`)}`;
}

export function NoteHistory({ name, title, agentName, before, onOpen, onClose }: {
  name: string;
  /** Opened from a thread's "The note before": the file's rev from before its change. The version shown first is the newest up to it. */
  before?: number;
  /** Opens where a version's change was asked for: a thread under the note or on a day (docs/epics/note-threads.md). */
  onOpen?: (target: string) => void;
  /** The note's title, as its page shows it. */
  title: string;
  /** The pod's agent's name: its versions say so. */
  agentName?: string;
  onClose: () => void;
}) {
  const [history, setHistory] = useState<History | null>(null);
  // Which version is shown, by its place in the list (0 is the newest).
  const [at, setAt] = useState(0);
  const [shown, setShown] = useState<{ rev: number; version: NoteVersion } | null>(null);
  const [failed, setFailed] = useState("");
  const [copied, setCopied] = useState(false);
  const fail = (e: unknown) => setFailed(isApiError(e) ? e.message : String(e));

  useEffect(() => {
    let gone = false;
    api
      .noteHistory(name)
      .then((h) => {
        if (gone) return;
        setHistory(h);
        // The newest version written up to `before`: the note as it was before that change.
        const i = before === undefined ? -1 : h.versions.findIndex((v) => v.rev <= before);
        setAt(i < 0 ? 0 : i);
      })
      .catch((e) => !gone && fail(e));
    return () => {
      gone = true;
    };
  }, [name, before]);

  const rev = history?.versions[at]?.rev;
  useEffect(() => {
    if (rev === undefined) return;
    let gone = false;
    setCopied(false);
    api
      .noteVersion(name, rev)
      .then((version) => !gone && setShown({ rev, version }))
      .catch((e) => !gone && fail(e));
    return () => {
      gone = true;
    };
  }, [name, rev]);

  // Esc closes it, as the other panels.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      onClose();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onClose]);

  const versions = history?.versions ?? [];
  // Where the change this version holds was asked for, when the pod knows.
  const from = versions[at]?.from ?? null;
  const fromLink = from && (
    <button
      className="text-accent hover:underline"
      onClick={() => {
        onOpen?.(from.target);
        onClose();
      }}
    >
      {from.label || t("open it")}
    </button>
  );
  const fromLine = from?.kind === "merge" ? tr("From a merge of {link}", { link: fromLink }) : from?.kind === "day" ? tr("From a thread on a day: {link}", { link: fromLink }) : tr("From a thread on this note: {link}", { link: fromLink });
  const by = (agent: boolean) => (agent ? (agentName ?? t("the agent")) : t("me"));
  // The lines of the version the document doesn't have now, 1-based.
  const gone = new Set<number>();
  for (const [from, to] of shown?.version.gone ?? []) for (let n = from; n <= to; n++) gone.add(n);
  const step = "flex size-8 items-center justify-center rounded text-muted hover:bg-hover hover:text-fg disabled:opacity-30 disabled:hover:bg-transparent";

  return (
    <Modal onCancel={onClose} className="items-start p-6 pt-16 max-sm:p-2 max-sm:pt-8">
      <div role="dialog" aria-label={t("History of {title}", { title })} className="flex max-h-full w-full max-w-3xl flex-col rounded-lg border border-line bg-panel">
        <div className="flex items-center gap-1 border-b border-line px-3 py-2">
          <h2 className="mr-2 min-w-0 truncate text-sm font-semibold">{t("History")}</h2>
          {versions.length > 0 && (
            <>
              <button className={step} title={t("Older")} aria-label={t("Older")} disabled={at >= versions.length - 1} onClick={() => setAt(at + 1)}>
                <ChevronLeft size={18} />
              </button>
              <select
                aria-label={t("Version")}
                className="min-w-0 flex-1 truncate rounded border border-line bg-bg px-2 py-1 text-sm text-fg sm:flex-none"
                value={at}
                onChange={(e) => setAt(Number(e.target.value))}
              >
                {versions.map((v, i) => (
                  <option key={v.rev} value={i}>
                    {t("{time} · by {who}", { time: versionTime(v.at), who: by(v.agent) })}
                  </option>
                ))}
              </select>
              <button className={step} title={t("Newer")} aria-label={t("Newer")} disabled={at === 0} onClick={() => setAt(at - 1)}>
                <ChevronRight size={18} />
              </button>
              <button
                className="ml-auto rounded border border-line px-2 py-1 text-sm text-fg hover:bg-hover"
                disabled={!shown}
                onClick={() =>
                  shown &&
                  void navigator.clipboard
                    .writeText(shown.version.document)
                    .then(() => setCopied(true))
                    .catch(fail)
                }
              >
                {copied ? t("Copied") : t("Copy all")}
              </button>
            </>
          )}
          <button className={`${step} ${versions.length > 0 ? "" : "ml-auto"}`} title={t("Close")} aria-label={t("Close")} onClick={onClose}>
            <X size={18} />
          </button>
        </div>
        {failed ? (
          <p className="px-3 py-4 text-sm text-danger">{failed}</p>
        ) : !history ? (
          <p className="px-3 py-4 text-sm text-muted">{t("Loading…")}</p>
        ) : versions.length === 0 ? (
          <p className="px-3 py-4 text-sm text-muted">{t("No earlier version in the last {days} days: the document is as it was first written.", { days: history.days })}</p>
        ) : (
          <>
            <div data-version className="min-h-0 flex-1 overflow-y-auto px-3 py-2 font-mono text-[0.85em] leading-relaxed whitespace-pre-wrap text-fg select-text">
              {shown &&
                shown.rev === rev &&
                shown.version.document.split("\n").map((line, i) => (
                  <div key={i} data-gone={gone.has(i + 1) || undefined} className={gone.has(i + 1) ? "-mx-1 rounded-sm bg-accent/15 px-1" : undefined}>
                    {line || " "}
                  </div>
                ))}
            </div>
            {from && (
              <p data-from className="border-t border-line px-3 py-1.5 text-xs text-muted">
                {fromLine}
              </p>
            )}
            <p className="border-t border-line px-3 py-1.5 text-xs text-muted">
              {gone.size > 0 ? t("Marked: changed or taken out since.") : t("The document still has all of this.")}{" "}
              {t("Copy what you want back into the document. Kept for {days} days.", { days: history.days })}
            </p>
          </>
        )}
      </div>
    </Modal>
  );
}
