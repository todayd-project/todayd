// Where the pod keeps the open journal besides itself (storage epic,
// STOR-3): the GitHub row under the journal's Pod row in settings. The pod holds the connection and
// the key; this only asks it (`api.storage*`) and shows its answer, so
// every device shows the same.
//
// Quiet by default: "not exported" with a small Export… when the journal
// isn't kept anywhere, the repo and its last save once it is. The one screen with more on it is the step people
// must do on GitHub themselves: adding the pod's key. Check only checks;
// the pod then saves in the background, and while a save runs this asks
// again every few seconds, so its progress shows.
//
// A pod that keeps its journals encrypted in an object store only exports
// (`export_only`; private-pod-store, PP-B2): nothing goes to the repo by
// itself. The same screens then say "export", the kept line has the one
// button that sends, and it says the repo's files are plain text.
//
// On a phone, connecting stays on the desktop (adding a key on GitHub is
// desktop work): the row shows only once an export-only repo's key has
// been checked, as the line with Export now, without Disconnect.
import { LoaderCircle } from "lucide-react";
import { Row, rowAction } from "./SettingsRow";
import { useEffect, useState } from "react";
import { useUnsaved } from "./dialog";
import { api, onPodSynced, type StorageInfo } from "./api";
import { ask } from "./dialog";
import { buttonClass, errorText, shortTime } from "./Pairing";
import { locale, t, tr } from "./i18n";

type Busy = "connect" | "check" | "export" | "disconnect" | null;

/** How often to ask again while the pod saves. */
const POLL_MS = 3000;

export function StorageSettings({ phone = false }: { phone?: boolean }) {
  // `null`: unknown, or the pod can't be asked (nothing is shown).
  const [info, setInfo] = useState<StorageInfo | null>(null);
  // The repo's address as typed; `null` while the form is closed.
  const [address, setAddress] = useState<string | null>(null);
  const [busy, setBusy] = useState<Busy>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  useUnsaved(!!address?.trim());

  const load = () => api.storageStatus().then(setInfo, () => setInfo(null));

  useEffect(() => {
    void load();
    // Each sync with the pod is a moment its storage may have moved on too.
    const stop = onPodSynced(() => void load());
    return () => void stop.then((unlisten) => unlisten());
  }, []);

  // The first save after a good check, until it reaches the repo or fails.
  const exports = !!info?.export_only;
  const firstSave = !exports && !!info?.connected && !info.reached && (info.syncing || (info.checked && !info.error));
  // An export is asked for and answered once done: its progress is asked for meanwhile.
  const saving = firstSave || !!info?.syncing || busy === "export";
  useEffect(() => {
    if (!saving) return;
    const timer = setInterval(() => void load(), POLL_MS);
    return () => clearInterval(timer);
  }, [saving]);

  /** Runs one of the pod's storage calls, showing its refusal in words. */
  async function run(kind: Busy, call: () => Promise<StorageInfo>) {
    setBusy(kind);
    setError(null);
    try {
      setInfo(await call());
      return true;
    } catch (e) {
      setError(errorText(e));
      return false;
    } finally {
      setBusy(null);
    }
  }

  async function connect() {
    if (address && (await run("connect", () => api.storageConnect(address)))) setAddress(null);
  }

  async function disconnect(waiting: boolean) {
    const yes = await ask({
      title: waiting ? t("Cancel keeping it in this repo?") : t("Disconnect from {place}?", { place: String(info?.place) }),
      message: waiting
        ? t("The pod forgets this repo and its key. If you added the key on GitHub, remove it there too.")
        : t("The pod stops writing to the repo and forgets its key. The repo keeps what it has, history and all. Remove the pod's deploy key in the repo's settings too."),
      ok: waiting ? t("Cancel it") : t("Disconnect"),
      cancel: t("Keep"),
    });
    if (yes) await run("disconnect", api.storageDisconnect);
  }

  async function copy(key: string) {
    try {
      await navigator.clipboard.writeText(key);
      setCopied(true);
    } catch {
      setError(t("Couldn't copy it: select the key and copy it by hand."));
    }
  }

  if (!info) return null;
  if (phone && !(info.export_only && info.connected && (info.checked || info.reached))) return null;
  const errorLine = error && <p className="text-xs text-danger select-text">{error}</p>;
  const muted = (text: string) => <span className="text-muted">{text}</span>;

  if (!info.connected) {
    const begin = (
      <button className={rowAction} onClick={() => setAddress("")}>
        {exports ? t("Export…") : t("Keep in a repo…")}
      </button>
    );
    if (address === null) return <Row label="GitHub" value={muted(exports ? t("not exported") : t("not kept"))} actions={begin} />;
    return (
      <Row label="GitHub" value={muted(exports ? t("not exported") : t("not kept"))}>
        <div className="flex flex-col gap-2 rounded border border-line p-3" data-storage="form">
          <p className="text-xs text-muted">
            {exports
              ? t("The pod writes this journal's files to a private repo of yours when you press Export, and never takes anything from it. The files there are plain text: the pod's encryption doesn't cover them.")
              : t("The pod writes this journal's files to a private repo of yours half an hour after you stop writing, and takes in changes made there. Every version stays in the repo's history, deleted days included.")}
          </p>
          <div className="flex gap-2">
            <input
              className="min-w-0 flex-1 rounded border border-line bg-transparent px-2 py-1"
              placeholder="github.com/you/journal"
              value={address}
              autoFocus
              onChange={(e) => setAddress(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && void connect()}
            />
            <button className={buttonClass} disabled={busy !== null || !address.trim()} onClick={() => void connect()}>
              {busy === "connect" ? "…" : t("Next")}
            </button>
            <button className={buttonClass} disabled={busy !== null} onClick={() => setAddress(null)}>
              {t("Cancel")}
            </button>
          </div>
          {errorLine}
        </div>
      </Row>
    );
  }

  if (firstSave) {
    return (
      <Row label="GitHub" value={<span className="truncate">{info.place}</span>}>
        <div className="text-xs text-muted" data-storage="saving">
          <p>{t("Saving the journal to {place} for the first time…", { place: info.place })}</p>
          <p className="mt-1">{t("With many images this can take a few minutes; it carries on with settings closed.")}</p>
        </div>
      </Row>
    );
  }

  if (!info.reached && info.public_key && !(exports && info.checked)) {
    const key = info.public_key;
    return (
      <Row label="GitHub" value={<span className="truncate">{info.place}</span>}>
        <div className="flex flex-col gap-2 rounded border border-line p-3" data-storage="key">
          <p>
            {exports
              ? tr(`To export it to {place}, add the pod's key to the repo as a deploy key, with "Allow write access" ticked:`, { place: <span className="text-accent">{info.place}</span> })
              : tr(`To keep it in {place}, add the pod's key to the repo as a deploy key, with "Allow write access" ticked:`, { place: <span className="text-accent">{info.place}</span> })}
          </p>
          <p className="rounded bg-hover px-2 py-1 font-mono text-xs break-all select-text">{key}</p>
          <div className="flex flex-wrap gap-2">
            <button className={buttonClass} onClick={() => void copy(key)}>
              {copied ? t("Copied") : t("Copy")}
            </button>
            {info.key_page && (
              <button className={buttonClass} onClick={() => void api.openLink(info.key_page!)}>
                {t("Open the repo's keys page")}
              </button>
            )}
            <button className={buttonClass} disabled={busy !== null} onClick={() => void run("check", api.storageCheck)}>
              {busy === "check" ? t("Checking…") : t("Check")}
            </button>
            <span className="flex-1" />
            <button className="text-xs text-muted hover:text-fg" disabled={busy !== null} onClick={() => void disconnect(true)}>
              {t("Cancel")}
            </button>
          </div>
          <p className="text-xs text-muted">
            {exports ? t("Then press Check.") : t("Then press Check: the pod saves the journal there right after.")}
          </p>
          {info.checked && info.error && !error && <p className="text-xs text-danger select-text">{t("The first save failed: {error}", { error: info.error })}</p>}
          {errorLine}
        </div>
      </Row>
    );
  }

  const disconnectButton = (
    <button className={rowAction} disabled={busy !== null} onClick={() => void disconnect(false)}>
      {t("Disconnect…")}
    </button>
  );

  if (exports) {
    const running = busy === "export" || info.syncing;
    return (
      <Row
        label="GitHub"
        value={
          <span className="block truncate select-text" title={info.place}>
            {info.place}
            <span className="text-muted"> · {running ? t("exporting…") : info.reached ? t("exported {time}", { time: shortTime(info.reached) }) : t("not exported yet")}</span>
          </span>
        }
        actions={
          <>
            <button className={rowAction} disabled={busy !== null || running} onClick={() => void run("export", api.storageExport)}>
              {t("Export now")}
            </button>
            {!phone && disconnectButton}
          </>
        }
      >
        <div className="text-xs text-muted select-text" data-storage="export">
          {running ? (
            <p className="mb-1 flex items-center gap-1.5 text-fg" data-storage="progress">
              <LoaderCircle size={12} className="animate-spin" aria-hidden />
              {progressWords(info.progress)}
            </p>
          ) : (
            waiting(info.pending) && <p className="mb-1 text-fg" data-storage="pending">{t("To export: {what}", { what: waiting(info.pending) })}</p>
          )}
          <p>{t("The files there are plain text: the pod's encryption doesn't cover them.")}</p>
          {info.error && !error && (
            <p className="mt-1 text-danger">
              {info.failing_since ? t("The last export failed ({since}): {error}", { since: shortTime(info.failing_since), error: info.error }) : t("The last export failed: {error}", { error: info.error })}
            </p>
          )}
          {info.held && info.held.length > 0 && (
            <ul className="mt-1">
              {info.held.map((h) => (
                <li key={h}>{t("Not sent: {file}", { file: h })}</li>
              ))}
            </ul>
          )}
          {error && <p className="mt-1 text-danger">{error}</p>}
        </div>
      </Row>
    );
  }

  const problems = !!info.error || (info.held?.length ?? 0) > 0 || !!error;
  return (
    <Row
      label="GitHub"
      value={
        <span className="block truncate select-text" title={info.place}>
          {info.place}
          <span className="text-muted"> · {info.syncing ? t("saving…") : info.reached ? t("saved {time}", { time: shortTime(info.reached) }) : t("not saved yet")}</span>
        </span>
      }
      actions={disconnectButton}
    >
      {problems && (
        <div className="text-xs text-muted select-text" data-storage="kept">
          {info.error && (
            <p className="text-danger">
              {info.failing_since ? t("Not saved there since {since}: {error}", { since: shortTime(info.failing_since), error: info.error }) : t("Not saved there since the last try: {error}", { error: info.error })}
            </p>
          )}
          {info.held && info.held.length > 0 && (
            <ul className="mt-1">
              {info.held.map((h) => (
                <li key={h}>{t("Waiting: {file}", { file: h })}</li>
              ))}
            </ul>
          )}
          {error && <p className="mt-1 text-danger">{error}</p>}
        </div>
      )}
    </Row>
  );
}

/** A count as it is written: "12", "1,204". */
const count = (n: number) => n.toLocaleString(locale());

/** What waits for the next export, in words ("3 days, 1 note, 12 images"); "" when nothing does or it isn't known. */
export function waiting(pending: StorageInfo["pending"]): string {
  if (!pending) return "";
  const parts = [
    pending.days && (pending.days === 1 ? t("1 day") : t("{n} days", { n: count(pending.days) })),
    pending.notes && (pending.notes === 1 ? t("1 note") : t("{n} notes", { n: count(pending.notes) })),
    pending.images && (pending.images === 1 ? t("1 image") : t("{n} images", { n: count(pending.images) })),
    pending.other && (pending.other === 1 ? t("1 other file") : t("{n} other files", { n: count(pending.other) })),
  ];
  return parts.filter(Boolean).join(", ");
}

/** How far the export running is, in words: the files checked, the images sent, or the commit. */
export function progressWords(progress: StorageInfo["progress"]): string {
  if (!progress) return t("Exporting…");
  const of = `${count(progress.done)} / ${count(progress.total)}`;
  if (progress.step === "checking") return t("Checking files {count}", { count: of });
  if (progress.step === "images") return t("Sending images {count}", { count: of });
  return t("Saving to GitHub…");
}
