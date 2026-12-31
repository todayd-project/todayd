// A note shared on the web by a link (docs/epics/share-note.md, SHARE-3).
//
// On a note's header: nothing until the note is shared, then a mark in the
// accent, "shared", by its title, plain to see, since what I write in the
// note from then on is on the web within a minute. The mark opens a small
// box: the link and Copy, the words shown above the note on its page (kept
// by the pod, never in the note's file), and Stop sharing. A note that isn't
// shared gets the same box from "Share on the web…" in its ⋯ menu.
//
// Only a journal on a hosted pod can share: for any other the pod's answer
// is "not offered", and neither the mark nor the menu's line shows.
//
// The rules are Rust's (src-tauri/src/pod.rs, `note_share…`): this file
// shows what they answer.

import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { Globe } from "lucide-react";
import { api, isApiError, type ShareList, type ShareState } from "./api";
import { copyText } from "./copylink";
import { choose } from "./dialog";
import { isPhone } from "./device";
import { awayWords, isOffline } from "./online";
import { LAYER } from "./layers";
import { msg, t } from "./i18n";

/** The most characters a description has (core `share::DESCRIPTION_MOST`, which is the rule). */
export const DESCRIPTION_MOST = 500;

// --- The names of the notes shared, for the list's marks: as the pod last said (`.todayd/shared.json`).

let shared: ReadonlySet<string> = new Set();
const listeners = new Set<() => void>();

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

/** Takes the shared notes' names; components that show a mark draw again if they changed. */
export function setSharedNotes(names: string[]) {
  if (names.length === shared.size && names.every((n) => shared.has(n))) return;
  shared = new Set(names);
  listeners.forEach((l) => l());
}

/** Reads the shared notes' names from the journal again. A journal that can't be read keeps what it had. */
export async function refreshSharedNotes(): Promise<void> {
  try {
    setSharedNotes(await api.notesShared());
  } catch {
    // As it was.
  }
}

/** Whether note `name` is shared on the web, as last read: for code outside a component. */
export function isSharedNote(name: string): boolean {
  return shared.has(name);
}

/** What a question about deleting a shared note adds: its link ends with it (the pod stops the share when the file is gone). */
export const DELETE_ENDS_LINK = msg("Its shared link will stop working.");

/**
 * Asked before a shared note is archived (the developer, 2026-12-19):
 * archived, it would stay on the web out of sight, which is how a share is
 * forgotten. Stops the share if that is the answer. Whether to go on and
 * archive; a share that couldn't be stopped throws, and nothing is archived.
 * A note that isn't shared is archived without a word.
 */
export async function beforeArchive(name: string, title: string): Promise<boolean> {
  if (!isSharedNote(name)) return true;
  const choice = await choose({
    title: t(`"{title}" is shared on the web`, { title }),
    message: t("Archived, it stays readable by its link."),
    ok: t("Stop sharing and archive"),
    other: t("Archive, keep sharing"),
    cancel: t("Cancel"),
  });
  if (choice === null) return false;
  if (choice === "ok") {
    await api.noteShareStop(name);
    await refreshSharedNotes();
  }
  return true;
}

/** Whether note `name` is shared on the web, kept current for a component. */
export function useShared(name: string): boolean {
  return useSyncExternalStore(subscribe, () => shared.has(name));
}

/**
 * A note's mark at the start of its row in a list: its colour's dot, or,
 * for a note shared on the web, a globe in that colour in the dot's place
 * (the developer, 2026-12-19: one mark a row, not a second after the title).
 * `color` is the CSS colour (`noteColor`).
 */
export function NoteDot({ name, color }: { name: string; color: string }) {
  if (!useShared(name)) return <span className="size-2 rounded-full" style={{ backgroundColor: color }} />;
  return (
    <span className="grid place-items-center" style={{ color }} title={t("Shared on the web by a link")} aria-label={t("Shared on the web")} data-shared>
      <Globe size={12} strokeWidth={2.25} />
    </span>
  );
}

/** Why a share's ask failed, in words for the box. */
function why(e: unknown): string {
  if (isOffline(e)) return awayWords();
  return isApiError(e) ? e.message : String(e);
}

type Props = {
  name: string;
  /** Counts up at each "Share on the web…" of the note's menu: the box opens. */
  ask: number;
  /** Saves the note's edits first, so the page is the note as I see it. */
  save: () => Promise<void>;
  /** Whether this journal can share and this note isn't shared yet: the menu shows its line then. */
  onCanShare: (can: boolean) => void;
};

export function NoteShare({ name, ask, save, onCanShare }: Props) {
  const [state, setState] = useState<ShareState | null>(null);
  const [at, setAt] = useState<{ left: number; top: number } | null>(null);
  /** The description as typed in the box. */
  const [words, setWords] = useState("");
  const [busy, setBusy] = useState<"share" | "describe" | "stop" | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  /** "Stop sharing…" was pressed: it asks once more, in place. */
  const [stopping, setStopping] = useState(false);
  const mark = useRef<HTMLButtonElement>(null);
  const canShare = useRef(onCanShare);
  canShare.current = onCanShare;

  const take = (next: ShareState) => {
    setState(next);
    setWords(next.shared?.description ?? "");
    canShare.current(next.offered && !next.shared);
  };

  // What the pod says of this note, as its page opens. Offline, or with no pod, nothing shows.
  useEffect(() => {
    let current = true;
    setState(null);
    setAt(null);
    canShare.current(false);
    api.noteShareState(name).then(
      (next) => current && take(next),
      () => {},
    );
    return () => {
      current = false;
    };
  }, [name]);

  const openBox = () => {
    setFailed(null);
    setStopping(false);
    // Under the mark if there is one, else under the title's line.
    const r = mark.current?.getBoundingClientRect();
    const width = Math.min(352, window.innerWidth - 16);
    setAt({ left: Math.max(8, Math.min(r?.left ?? window.innerWidth / 2 - width / 2, window.innerWidth - width - 8)), top: (r?.bottom ?? 88) + 4 });
  };

  // The menu's "Share on the web…".
  const asked = useRef(ask);
  useEffect(() => {
    if (ask === asked.current) return;
    asked.current = ask;
    openBox();
  }, [ask]);

  const run = async (what: "share" | "describe" | "stop", call: () => Promise<ShareState>) => {
    setBusy(what);
    setFailed(null);
    try {
      take(await call());
      setStopping(false);
      void refreshSharedNotes();
      if (what === "stop") setAt(null);
    } catch (e) {
      setFailed(why(e));
    } finally {
      setBusy(null);
    }
  };

  const sharedNow = state?.shared ?? null;
  const tooLong = [...words.trim()].length > DESCRIPTION_MOST;
  const button = `rounded px-3 ${isPhone ? "h-10" : "h-7"}`;

  return (
    <>
      {sharedNow && (
        <button
          ref={mark}
          className="flex shrink-0 items-center gap-1 rounded-full border border-accent/60 px-2 text-sm text-accent hover:bg-accent/12"
          title={t("Shared on the web: anyone with the link can read this note, and the page follows your edits")}
          aria-expanded={at !== null}
          data-note-shared
          onClick={() => (at ? setAt(null) : openBox())}
        >
          <Globe size={13} /> {t("shared")}
        </button>
      )}
      {at && state?.offered && (
        <>
          {/* A click anywhere else closes it. */}
          <button className={`fixed inset-0 ${LAYER.box} cursor-default`} aria-label={t("Close")} tabIndex={-1} onClick={() => setAt(null)} />
          <div
            role="dialog"
            aria-label={t("Share on the web")}
            className={`fixed ${LAYER.top} w-88 max-w-[calc(100vw-1rem)] rounded-lg border border-line bg-panel p-3 text-sm font-normal shadow-lg shadow-black/30`}
            style={at}
            data-share-box
          >
            {sharedNow ? (
              <>
                <div className="flex items-center gap-2">
                  <span className="min-w-0 flex-1 truncate text-muted select-text" data-share-link>
                    {sharedNow.link}
                  </span>
                  <button
                    className={`${button} shrink-0 bg-accent text-bg hover:brightness-110`}
                    onClick={() =>
                      void copyText(sharedNow.link).then(
                        () => {
                          setCopied(true);
                          window.setTimeout(() => setCopied(false), 1500);
                        },
                        (e) => setFailed(why(e)),
                      )
                    }
                  >
                    {copied ? t("Copied") : t("Copy link")}
                  </button>
                </div>
                <p className="mt-2 text-xs text-muted">{t("Anyone with the link can read this note. The page follows your edits, about a minute behind.")}</p>
                {sharedNow.failed && (
                  <p className="mt-2 text-xs text-warning" role="status" data-share-behind>
                    {t("The page shows the note as it was: {why}", { why: sharedNow.failed })}
                  </p>
                )}
              </>
            ) : (
              <p className="text-fg">{t("Anyone with the link can read this note. The page follows your edits.")}</p>
            )}
            <textarea
              className="mt-2 block h-20 w-full resize-none rounded border border-line bg-bg p-2 text-sm text-fg outline-none placeholder:text-muted focus:border-accent"
              placeholder={t("A description for readers, above the note on its page (optional)")}
              aria-label={t("Description")}
              value={words}
              onChange={(e) => setWords(e.target.value)}
            />
            {tooLong && (
              <p className="mt-1 text-xs text-danger" role="alert">
                {t("{n} characters: {most} at most.", { n: [...words.trim()].length, most: DESCRIPTION_MOST })}
              </p>
            )}
            {failed && (
              <p className="mt-2 text-xs text-danger" role="alert" data-share-failed>
                {failed}
              </p>
            )}
            {/* What Stop does, said in full on a line of its own before it is pressed (the developer, 2026-12-19). */}
            {sharedNow && stopping && (
              <p className="mt-2 text-xs text-fg" role="alert" data-share-stop-words>
                {t("This link stops working for good. Sharing again makes a new link.")}
              </p>
            )}
            <div className="mt-2 flex items-center gap-2">
              {!sharedNow && (
                <button
                  className={`${button} bg-accent text-bg hover:brightness-110 disabled:opacity-50`}
                  disabled={busy !== null || tooLong}
                  onClick={() => void run("share", async () => (await save(), api.noteShare(name, words)))}
                >
                  {busy === "share" ? t("Sharing…") : t("Share")}
                </button>
              )}
              {sharedNow && words.trim() !== sharedNow.description && (
                <button className={`${button} bg-hover text-fg hover:bg-line disabled:opacity-50`} disabled={busy !== null || tooLong} onClick={() => void run("describe", () => api.noteShareDescribe(name, words))}>
                  {busy === "describe" ? t("Saving…") : t("Save description")}
                </button>
              )}
              {sharedNow && !stopping && (
                // A button drawn as one (the developer, 2026-12-19: muted words read as a label).
                <button className={`${button} ml-auto bg-hover text-fg hover:bg-line hover:text-danger`} onClick={() => setStopping(true)}>
                  {t("Stop sharing…")}
                </button>
              )}
              {sharedNow && stopping && (
                <span className="ml-auto flex items-center gap-2" data-share-stop>
                  <button className={`${button} bg-hover text-danger hover:bg-line disabled:opacity-50`} disabled={busy !== null} onClick={() => void run("stop", () => api.noteShareStop(name))}>
                    {busy === "stop" ? t("Stopping…") : t("Stop")}
                  </button>
                  <button className={`${button} bg-hover text-fg hover:bg-line`} onClick={() => setStopping(false)}>
                    {t("Keep")}
                  </button>
                </span>
              )}
            </div>
          </div>
        </>
      )}
    </>
  );
}

/**
 * Everything this journal shares on the web, in settings (the developer,
 * 2026-12-20): one place to look over, so no share is forgotten, with each
 * note's link to copy and Stop beside it. Nothing shows for a journal
 * whose pod doesn't share, or while the pod can't be asked. `onOpen`
 * opens a note from its title.
 */
export function SharedNotes({ onOpen }: { onOpen?: (name: string) => void }) {
  const [list, setList] = useState<ShareList | null>(null);
  /** The note whose Stop was pressed, which asks once more in place; the one being stopped; the one whose link was copied. */
  const [stopping, setStopping] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [copied, setCopied] = useState<string | null>(null);
  const [failed, setFailed] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    api.notesShares().then(
      (next) => current && setList(next),
      () => {},
    );
    return () => {
      current = false;
    };
  }, []);

  if (!list?.offered) return null;
  const button = `rounded bg-hover whitespace-nowrap text-fg hover:bg-line disabled:opacity-50 ${isPhone ? "px-3 py-1" : "px-2 py-0.5 max-sm:px-3 max-sm:py-1"}`;
  const stop = async (name: string) => {
    setBusy(name);
    setFailed(null);
    try {
      await api.noteShareStop(name);
      setList(await api.notesShares());
      setStopping(null);
      void refreshSharedNotes();
    } catch (e) {
      setFailed(why(e));
    } finally {
      setBusy(null);
    }
  };
  return (
    <section className="pt-6" data-shared-notes>
      <h3 className="flex items-center gap-2 pb-2 text-xs font-semibold tracking-wide text-muted uppercase">{t("Shared on the web")}</h3>
      {list.shares.length === 0 ? (
        <p className="text-muted">{t("No note of this journal is shared.")}</p>
      ) : (
        <ul>
          {list.shares.map((s) => (
            <li key={s.name} className="mt-2.5 first:mt-0" data-shared-note={s.name}>
              <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
                <span className="flex min-w-0 flex-1 items-baseline gap-2">
                  {onOpen ? (
                    <button className="truncate text-left text-fg hover:underline" title={t("Open the note")} onClick={() => onOpen(s.name)}>
                      {s.title || s.name}
                    </button>
                  ) : (
                    <span className="truncate text-fg">{s.title || s.name}</span>
                  )}
                </span>
                <span className="flex shrink-0 flex-wrap items-center gap-2 text-xs">
                  {stopping === s.name ? (
                    <>
                      <span className="text-muted">{t("The link stops working for good.")}</span>
                      <button className={`${button} text-danger`} disabled={busy !== null} onClick={() => void stop(s.name)}>
                        {busy === s.name ? t("Stopping…") : t("Stop")}
                      </button>
                      <button className={button} onClick={() => setStopping(null)}>
                        {t("Keep")}
                      </button>
                    </>
                  ) : (
                    <>
                      <button
                        className={button}
                        onClick={() =>
                          void copyText(s.link).then(
                            () => {
                              setCopied(s.name);
                              window.setTimeout(() => setCopied(null), 1500);
                            },
                            (e) => setFailed(why(e)),
                          )
                        }
                      >
                        {copied === s.name ? t("Copied") : t("Copy link")}
                      </button>
                      <button className={button} onClick={() => setStopping(s.name)}>
                        {t("Stop sharing…")}
                      </button>
                    </>
                  )}
                </span>
              </div>
              <div className="truncate text-xs text-muted select-text">{s.link}</div>
              {s.failed && <div className="text-xs text-warning">{t("The page shows the note as it was: {why}", { why: s.failed })}</div>}
            </li>
          ))}
        </ul>
      )}
      {failed && (
        <p className="mt-2 text-xs text-danger" role="alert">
          {failed}
        </p>
      )}
    </section>
  );
}
