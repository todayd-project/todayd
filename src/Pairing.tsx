/**
 * Pairing this device with its pod (an address with a code) and getting
 * one of the pod's journals here (pods-and-journals epic), or restoring
 * one kept in a GitHub repo onto it (storage epic, STOR-4), used by the
 * first-start screen and by settings. A device has one pod (PJ-8): every
 * form acts on it. Each
 * component keeps its own form state (`useState`) and calls Rust itself;
 * what the parent needs back comes through a callback prop (`onPaired`,
 * `onPick`), the usual way a React child reports to its parent.
 */
import { useEffect, useState } from "react";
import { useUnsaved } from "./dialog";
import { api, isApiError, onPodWork, type DevicePod, type KnownJournal, type PodJournal, type PodRestore } from "./api";
import { isPhone } from "./device";
import { clockStamp, clockTime } from "./clock";
import { EnterForm, ScanButton } from "./PrivatePassword";
import { t, tr } from "./i18n";

/** What this device is called in the forms' words. */
const thisDevice = isPhone ? t("this phone") : t("this computer");

/** A form's one button. In a phone's Connect to a pod page (`data-connect`, Settings.tsx), as wide as the page. */
export const buttonClass =
  "rounded bg-hover px-3 py-1 hover:bg-line disabled:opacity-50 in-data-connect:w-full in-data-connect:rounded-lg in-data-connect:bg-accent in-data-connect:py-3 in-data-connect:font-medium in-data-connect:text-bg";
/** What a field takes on in that page, for a finger. */
export const fieldInPage = "in-data-connect:rounded-lg in-data-connect:px-3 in-data-connect:py-3 in-data-connect:text-base";
const inputClass = `min-w-0 flex-1 rounded border border-line bg-bg px-2 py-1 ${fieldInPage}`;

/** A pod sync's `YYYY-MM-DD HH:MM` time in few words: the time alone if it is today. */
export function shortTime(time: string): string {
  const now = new Date();
  const today = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(now.getDate()).padStart(2, "0")}`;
  return time.startsWith(today) ? clockTime(time.slice(11)) : clockStamp(time);
}

/** Where a journal of this device is, in a few words: the same in the switcher, settings and the welcome screen. */
export function journalWhere(k: KnownJournal): string {
  if (!k.found) return t("Folder not found");
  if (!k.pod) return isPhone ? t("This phone only") : t("This computer only");
  // One pod per device (PJ-8): no pod's name on a journal's line.
  // A phone's settings and day list say "On your pod" (the developer, 2026-12-25: which is which?).
  const on = isPhone ? t("On your pod") : t("On the pod");
  if (k.sync === "refused") return `${on} · ${t("access removed")}`;
  const state = { coming: t("still copying"), in_step: t("in step"), offline: t("offline"), full: t("the service is full"), failed: t("couldn't sync") }[k.sync ?? "offline"];
  const since = k.sync !== "in_step" && k.reached ? `, ${t("last synced {time}", { time: shortTime(k.reached) })}` : "";
  return `${on} · ${state}${since}`;
}

/**
 * Calls `then` when the pod's work with a journal starts or ends, not at each file counted: the list of journals
 * is read again then. The way to stop.
 */
export function onJournalsWorked(then: () => void): () => void {
  let last = "";
  const stop = onPodWork((work) => {
    const now = Object.keys(work).sort().join();
    if (now !== last || now === "") then();
    last = now;
  });
  return () => void stop.then((unlisten) => unlisten());
}

/** Where a pairing code comes from: under the fields of every form that asks for one. */
export const codeHint = (
  <>
    {tr("Get a code from a device that has the journal (settings, Manage pod, Add a device…), or on the pod with {command}.", { command: <code>todayd-pod pair</code> })}
  </>
);

export function errorText(e: unknown): string {
  return isApiError(e) ? e.message : String(e);
}

/**
 * The pod's address (`address`: filled in, to pair again), a code and this
 * device's name on the pod; `run` does what the form is for (pair, or
 * Connect), named by `action`.
 */
export function PairForm({
  address = "",
  action = t("Pair"),
  hint = codeHint,
  children,
  run,
}: {
  address?: string;
  action?: string;
  /** The words under the fields, in place of where a code comes from. */
  hint?: React.ReactNode;
  /** After the form's button, on its line: Cancel and the form's other ways out. */
  children?: React.ReactNode;
  run: (form: { address: string; code: string; device: string }) => Promise<void>;
}) {
  const [form, setForm] = useState({ address, code: "", device: "" });
  useUnsaved(form.code.trim() !== "" || form.device.trim() !== "" || form.address.trim() !== address.trim());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Offer the computer's name once, when the form first shows.
  useEffect(() => {
    api.deviceName().then((device) => setForm((f) => (f.device ? f : { ...f, device })), () => {});
  }, []);

  async function pair() {
    setBusy(true);
    setError(null);
    try {
      await run(form);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const field = (label: string, key: keyof typeof form, placeholder: string, mono = false) => (
    <label className="flex items-center gap-3">
      <span className="w-20 shrink-0 text-muted">{label}</span>
      <input
        className={`${inputClass} ${mono ? "font-mono" : ""}`}
        placeholder={placeholder}
        spellCheck={false}
        value={form[key]}
        onChange={(e) => setForm({ ...form, [key]: e.target.value })}
      />
    </label>
  );

  return (
    <form
      className="flex w-full flex-col gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        void pair();
      }}
    >
      {field(t("Address"), "address", "https://pod.example.ts.net")}
      {field(t("Code"), "code", "K7QM-4TXP", true)}
      {field(isPhone ? t("This phone") : t("This computer"), "device", isPhone ? t("phone") : t("laptop"))}
      <p className="text-xs text-muted">{hint}</p>
      {error && <p className="text-xs text-danger select-text">{error}</p>}
      {/* The form's buttons together on its last line (2026-11-20: Use sat beside one paragraph, No pod… and Cancel beside another). */}
      <div className="flex flex-wrap items-center gap-3">
        <button type="submit" className={buttonClass} disabled={busy || !form.address.trim() || !form.code.trim()}>
          {busy ? "…" : action}
        </button>
        {children}
      </div>
    </form>
  );
}

/** The journals on this device's pod, each with a button (`action`). `extra` goes under the list. */
export function PodJournalList({
  action,
  onPick,
  intro,
  extra,
}: {
  action: string;
  onPick: (journal: PodJournal) => Promise<void>;
  /** Over the list, in place of "The pod has no journals yet". */
  intro?: (journals: PodJournal[]) => React.ReactNode;
  extra?: (journals: PodJournal[]) => React.ReactNode;
}) {
  const [journals, setJournals] = useState<PodJournal[] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** What this device is doing with each journal (Rust's `pod-work`): the count while one is brought here. */
  const [work, setWork] = useState<Record<string, string>>({});

  useEffect(() => {
    api.podJournals().then(setJournals, (e) => setError(errorText(e)));
    const stop = onPodWork(setWork);
    return () => void stop.then((unlisten) => unlisten());
  }, []);

  async function pick(journal: PodJournal) {
    setBusy(journal.id);
    setError(null);
    try {
      await onPick(journal);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  return (
    <div className="flex w-full flex-col gap-2">
      {journals && intro?.(journals)}
      {journals?.length === 0 && !intro && <p className="text-muted">{t("The pod has no journals yet.")}</p>}
      {journals?.map((journal) => (
        <div key={journal.id} className="flex items-center gap-3">
          <span className="flex min-w-0 flex-1 flex-col">
            <span className="truncate">
              {journal.name}
              {journal.here ? (
                <span className="text-muted"> {t("(this folder)")}</span>
              ) : (
                journal.local && <span className="text-muted"> {t("(on {device})", { device: thisDevice })}</span>
              )}
            </span>
            {/* Its text first, counted; it opens once that is here, and its photos follow. */}
            {busy === journal.id && work[journal.id] && <span className="truncate text-xs text-muted">{work[journal.id]}</span>}
          </span>
          <button className={buttonClass} disabled={busy !== null} onClick={() => void pick(journal)}>
            {busy === journal.id ? "…" : action}
          </button>
        </div>
      ))}
      {journals && extra?.(journals)}
      {error && <p className="text-xs text-danger select-text">{error}</p>}
    </div>
  );
}

/**
 * Getting a journal from the pod: at first start ("I already have a
 * journal on a pod") and from settings (Get a journal from the pod…). A
 * device with no pod pairs with one first, by its address and a code; then
 * one of the pod's journals is opened here by `onOpen`. A pod with no
 * journals may have one restored from the GitHub repo an earlier pod kept
 * it in. Journals are made on a device and then connected (decision 5), so
 * none is made on the pod here.
 */
export function GetJournal({ onOpen, onBack }: { onOpen: (journal: PodJournal) => Promise<void>; onBack?: () => void }) {
  // `undefined` until known; `null`: this device has no pod yet.
  const [pod, setPod] = useState<DevicePod | null | undefined>(undefined);
  /** An empty pod: restoring a journal from its repo. */
  const [restoring, setRestoring] = useState(false);
  const refresh = () => void api.podDevice().then(setPod, () => {});

  useEffect(() => {
    api.podDevice().then(setPod, () => setPod(null));
  }, []);

  if (pod === undefined) return null;
  return (
    <div className="flex w-full max-w-md flex-col gap-4">
      {!pod ? (
        <>
          {/* On a phone the camera is the short way, so it comes first, as a button (the developer, 2026-12-01: "Or
              scan a pod's code", muted under Open, was "too muted"). */}
          {isPhone && (
            <div className="flex flex-col gap-1.5">
              <ScanButton label={t("Scan your pod's code")} onDone={refresh} />
              <p className="text-xs text-muted">{t("On a device that has your pod: settings, Pod, Manage pod, Add a device…")}</p>
            </div>
          )}
          {/* The way that works between any two devices (beta-first-start.md, START-3): what was saved at the join, typed. */}
          <EnterForm onEntered={refresh} heading={isPhone ? t("Or type your pod's name and its password:") : undefined} still={isPhone} />
          {/* No "A pod at its own address…" here (the developer, 2026-12-01: read as the invitation's code of the screen
              before): a pod run outside Todayd's service is connected from settings, Pod. */}
        </>
      ) : (
        <>
          <p className="text-xs text-muted select-text">
            {tr("On {address} as {device}.", { address: <span className="text-accent">{pod.address}</span>, device: pod.device })}
            {pod.private && ` ${t("A private pod, checked before anything is sent to it.")}`}
          </p>
          <PodJournalList
            action={t("Open")}
            onPick={onOpen}
            intro={(journals) =>
              journals.length > 0 ? (
                <p>{t("Which journal do you want on {device}?", { device: thisDevice })}</p>
              ) : restoring ? (
                <p>{t("This pod has no journals yet. Restore one from the GitHub repo it was kept in:")}</p>
              ) : (
                <p>
                  {t("This pod has no journals yet. Start writing on {device}, then put the journal on the pod in settings.", { device: thisDevice })}
                </p>
              )
            }
            extra={(journals) =>
              journals.length > 0 ? null : restoring ? (
                <RestoreForm onRestored={(journal) => onOpen({ ...journal, here: false, local: false })} onCancel={() => setRestoring(false)} />
              ) : (
                <button className="self-start text-xs text-muted hover:text-fg" onClick={() => setRestoring(true)}>
                  {t("Restore from a GitHub repo…")}
                </button>
              )
            }
          />
        </>
      )}
      {onBack && (
        <button className="self-start text-xs text-muted hover:text-fg" onClick={onBack}>
          {t("Back")}
        </button>
      )}
    </div>
  );
}

/**
 * Making a journal on this device's pod from the GitHub repo it was kept in
 * (STOR-4): a pod replaced or wiped. The repo's address, then the pod's key
 * to add there and Check, until the pod can read the repo and has made the
 * journal; `onRestored` gets it. The pod keeps the key between tries.
 */
export function RestoreForm({
  onRestored,
  onCancel,
}: {
  onRestored: (journal: { id: string; name: string }) => Promise<void>;
  onCancel: () => void;
}) {
  const [address, setAddress] = useState("");
  useUnsaved(address.trim() !== "");
  // The pod's answer while it waits for its key to be added.
  const [waiting, setWaiting] = useState<PodRestore | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  /** Asks the pod to restore; `check`: the key should be added by now, so say why if it isn't. */
  async function restore(check: boolean) {
    setBusy(true);
    setError(null);
    try {
      const answer = await api.podRestore(address);
      if (answer.journal) {
        await onRestored(answer.journal);
        return;
      }
      setWaiting(answer);
      if (check) setError(answer.waiting ?? null);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function copy(key: string) {
    try {
      await navigator.clipboard.writeText(key);
      setCopied(true);
    } catch {
      setError(t("Couldn't copy it: select the key and copy it by hand."));
    }
  }

  const errorLine = error && <p className="text-xs text-danger select-text">{error}</p>;
  const cancel = (
    <button type="button" className="text-xs text-muted hover:text-fg" disabled={busy} onClick={onCancel}>
      {t("Cancel")}
    </button>
  );

  if (waiting?.public_key) {
    const key = waiting.public_key;
    return (
      <div className="flex flex-col gap-2 rounded border border-line p-3" data-restore="key">
        <p>
          {tr(`To read {place}, the pod needs its key added to the repo as a deploy key, with "Allow write access" ticked. Remove the old pod's key there too.`, { place: <span className="text-accent">{waiting.place}</span> })}
        </p>
        <p className="rounded bg-hover px-2 py-1 font-mono text-xs break-all select-text">{key}</p>
        <div className="flex gap-2">
          <button className={buttonClass} onClick={() => void copy(key)}>
            {copied ? t("Copied") : t("Copy")}
          </button>
          {waiting.key_page && (
            <button className={buttonClass} onClick={() => void api.openLink(waiting.key_page!)}>
              {t("Open the repo's keys page")}
            </button>
          )}
          <button className={buttonClass} disabled={busy} onClick={() => void restore(true)}>
            {busy ? t("Restoring…") : t("Check")}
          </button>
          <span className="flex-1" />
          {cancel}
        </div>
        <p className="text-xs text-muted">
          {t("Then press Check: the pod copies the journal from the repo and opens it here.")}
        </p>
        {errorLine}
      </div>
    );
  }

  return (
    <form
      className="flex flex-col gap-2 rounded border border-line p-3"
      data-restore="form"
      onSubmit={(e) => {
        e.preventDefault();
        void restore(false);
      }}
    >
      <p className="text-xs text-muted">
        {t("A journal kept in a GitHub repo by a pod before comes back on this pod as it is in the repo, and is kept there again. Devices that had it merge in what they wrote since its last save.")}
      </p>
      <div className="flex items-center gap-2">
        <input
          className="min-w-0 flex-1 rounded border border-line bg-transparent px-2 py-1"
          placeholder="github.com/you/journal"
          value={address}
          autoFocus
          onChange={(e) => setAddress(e.target.value)}
        />
        <button type="submit" className={buttonClass} disabled={busy || !address.trim()}>
          {busy ? "…" : t("Next")}
        </button>
        {cancel}
      </div>
      {errorLine}
    </form>
  );
}
