/**
 * My password for the private pod (docs/areas/private-pod.md, "My
 * password, as built"; PP-C4): one secret on all my devices, kept in my
 * password manager as the recovery copy.
 *
 * Quiet once set: one muted line and a small "Replace…". Before, one main
 * choice: make a password (or, with a key from before passwords, make one
 * that keeps it). Setting one goes choose → save → confirm: the app copies
 * it for me to save in my manager, then clears the clipboard and asks me
 * to fill it back from the manager, so what is filled can only have come
 * from where I saved it. Nothing is set before that.
 *
 * The form's fields carry the `autocomplete` names a password manager
 * looks for (`username`, `new-password`, `current-password`), with the
 * username `todayd: <pod>`, the name the entry is found under.
 *
 * Another device gets it by a code (slice 2): a device with the password
 * shows a QR code of it with the pod's file (`DeviceCode`, behind Add a
 * device… in settings' Manage pod); the phone scans it ("Scan a pod's
 * code": `ScanButton` takes an ordinary pod's code the same way), and is in.
 */
import { ask, useUnsaved } from "./dialog";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Row, rowAction } from "./SettingsRow";
import { api, isApiError, type CodeFor, type DeviceCode as DeviceCodeInfo, type Joined, type PrivatePodStatus } from "./api";
import { isPhone } from "./device";
import { buttonClass, errorText, fieldInPage } from "./Pairing";
import { msg, t, tc, tr } from "./i18n";

type Mode = "setup" | "convert" | "replace" | "join";

/**
 * A field the password manager reads but nobody sees: the entry's name, and
 * the new password on the save step. Not `hidden`, which a manager skips as
 * a field nobody can fill; drawn out of sight instead.
 */
const unseen = "sr-only";

/** A form's buttons on one line; under the wide one in a phone's page (`data-connect`). */
const formLine = "flex items-center gap-3 in-data-connect:flex-wrap";

/**
 * `needed`: only when it asks for something (no password here yet, one
 * replaced elsewhere, a phone with no private pod), not the quiet line of
 * one set: for a journal that isn't on the private pod.
 */
export function PrivatePassword({
  onChanged,
  needed,
  compact,
  onNeeds,
  onForm,
}: {
  onChanged?: () => void;
  needed?: boolean;
  /**
   * In a line of buttons (settings' Manage pod): once set, it is one button, "Replace password…", beside the
   * others, with no row of its own; whatever else it shows (a form, a need) takes the whole line under them.
   */
  compact?: boolean;
  /**
   * Told each time its state is known: the private pod's name when it asks for something (no password here yet,
   * or one replaced elsewhere), so whatever folds it away opens; null when it asks for nothing.
   */
  onNeeds?: (pod: string | null) => void;
  /** Told when one of its forms opens, so another panel beside it closes. */
  onForm?: () => void;
}) {
  const [status, setStatus] = useState<PrivatePodStatus | null>(null);
  const [mode, setMode_] = useState<Mode | "type" | null>(null);
  const setMode = (to: Mode | "type" | null) => {
    setMode_(to);
    if (to) onForm?.();
  };
  const [done, setDone] = useState<string | null>(null);
  const [loaded, setLoaded] = useState(false);

  const load = () =>
    api.privatePodStatus().then(
      (s) => {
        setStatus(s);
        setLoaded(true);
        onNeeds?.(s && (!s.password || s.refused) ? s.pod : null);
      },
      () => {
        setStatus(null);
        setLoaded(true);
        onNeeds?.(null);
      },
    );
  useEffect(() => void load(), []);

  const finished = (said: string) => {
    setMode(null);
    setDone(said);
    void load();
    onChanged?.();
  };
  const scanned = () => finished(t("The code was taken: this phone is in."));

  if (!status) {
    if (!isPhone || !loaded) return null;
    // Connecting: the short way to a pod another device has, so a button as wide as the page (the developer,
    // 2026-12-25: a muted line there was missed).
    if (!compact)
      return (
        <div className="flex flex-col gap-2">
          <ScanButton label={t("Scan its code")} onDone={scanned} />
          <p className="text-xs text-muted">{t("The code is on your other device: Settings, Manage pod, Add a device.")}</p>
        </div>
      );
    // A phone on another kind of pod: the way to a private one, a button beside Manage pod's others.
    return <ScanButton label={t("Scan a pod's code")} className={`${rowAction} text-xs`} onDone={scanned} />;
  }
  const name = `todayd: ${status.pod}`;
  const row = (value: ReactNode, actions?: ReactNode, under?: ReactNode) => {
    const whole = (
      <Row label={t("Password")} value={value} actions={actions}>
        {under}
      </Row>
    );
    return compact ? <div className="basis-full">{whole}</div> : whole;
  };

  if (mode === "type") return row(null, null, <TypeForm name={name} onCancel={() => setMode(null)} onDone={() => finished(t("The password opened the private pod."))} />);
  if (mode) return row(null, null, <SetForm mode={mode} name={name} onCancel={() => setMode(null)} onDone={(generation) => finished(doneText(mode, name, generation))} />);

  if (status.password && status.refused) {
    // Replacing it on another device removed this one: the new password is
    // all it takes to come back.
    return row(
      <span className="text-danger">{t("replaced on another device")}</span>,
      <>
        <button className={rowAction} onClick={() => setMode("type")}>
          {t("Enter the new password")}
        </button>
        {isPhone && <ScanButton label={t("Scan the new code")} className={rowAction} onDone={scanned} />}
      </>,
      <p className="text-xs text-muted">
        {isPhone
          ? t("The password on this phone no longer opens the private pod: it was replaced on another device. Enter the new one, and this phone is back.")
          : t("The password on this computer no longer opens the private pod: it was replaced on another device. Enter the new one, and this computer is back.")}
      </p>,
    );
  }
  if (status.password) {
    if (needed) return null;
    // A hosted pod's password can't be replaced yet (beta-accounts.md, Q2).
    if (status.hosted) return compact ? null : row(<span className="block text-muted select-text [overflow-wrap:anywhere]">{tr("saved as {name}", { name: <span className="font-mono">{name}</span> })}</span>);
    if (compact)
      return (
        <>
          <button className={`${rowAction} text-xs`} title={t("Saved as {name}", { name })} onClick={() => setMode("replace")}>
            {t("Replace password…")}
          </button>
          {done && <p className="basis-full text-xs text-muted select-text">{done}</p>}
        </>
      );
    return row(
      // Wrapped, not cut: in Manage pod on a phone the pod's name was the part cut off.
      <span className="block text-muted select-text [overflow-wrap:anywhere]">
        {tr("saved as {name}", { name: <span className="font-mono">{name}</span> })}
      </span>,
      <button className={rowAction} onClick={() => setMode("replace")}>
        {t("Replace…")}
      </button>,
      done && <p className="text-xs text-muted select-text">{done}</p>,
    );
  }
  if (status.key) {
    return row(
      <span className="text-muted">{t("none yet")}</span>,
      <button className={rowAction} onClick={() => setMode("convert")}>
        {t("Make a password…")}
      </button>,
      <p className="text-xs text-muted">{t("Make a password for the private pod: one secret for all your devices. Its journals stay as they are.")}</p>,
    );
  }
  return <Needed onMake={() => setMode("setup")} onEnter={() => setMode("type")} onScanned={scanned} row={row} />;
}

/**
 * A private pod with no password on this device yet: joining it. The pod
 * is asked whether it has one, and the one way that fits is offered: Make
 * a password… for a new pod, Enter its password… for a pod that has one
 * (the developer, 2026-11-20: both were offered, for me to know which).
 */
function Needed({ onMake, onEnter, onScanned, row }: { onMake: () => void; onEnter: () => void; onScanned: () => void; row: (value: ReactNode, actions?: ReactNode, under?: ReactNode) => ReactNode }) {
  // `null` while asking; then whether it has one, or why the pod couldn't say.
  const [has, setHas] = useState<boolean | string | null>(null);
  const ask = () => {
    setHas(null);
    api.privatePodHasPassword().then(setHas, (e) => setHas(errorText(e)));
  };
  useEffect(ask, []);

  if (has === null) return row(<span className="text-muted">{t("asking the pod…")}</span>);
  if (typeof has === "string")
    return row(
      <span className="text-danger">{t("needed")}</span>,
      <button className={rowAction} onClick={ask}>
        {t("Try again")}
      </button>,
      <p className="text-xs text-danger select-text">{t("The pod couldn't be asked whether it has a password: {why}", { why: has })}</p>,
    );
  return row(
    <span className="text-danger">{t("needed")}</span>,
    has ? (
      <>
        <button className={rowAction} onClick={onEnter}>
          {t("Enter its password…")}
        </button>
        {isPhone && <ScanButton label={t("Scan its code")} className={rowAction} onDone={onScanned} />}
      </>
    ) : (
      <button className={rowAction} onClick={onMake}>
        {t("Make a password…")}
      </button>
    ),
    <p className="text-xs text-muted">
      {has
        ? t("This pod has a password: enter it to join. It is where you saved it when the pod was set up.")
        : t("A new pod: make its password to join, and keep a copy of it.")}
    </p>,
  );
}

function doneText(mode: Mode, name: string, generation: number) {
  if (mode === "replace")
    return t("The password is replaced (the pod's keyring {generation}). Every other device needs the new password now, and the old one opens nothing. Now delete the old entry {name}, and rename {name} (new) to it.", { generation, name });
  return t("The private pod opens with your password now, saved as {name}.", { name });
}

/**
 * Join with an invitation… (docs/epics/beta-accounts.md, ACCT-2, ACCT-3): the
 * code I was sent, then my password as for a new pod (choose, save, fill
 * back), then the account is made and its pod opened. The pod's name comes
 * only then, so the manager's entry is saved under a name of its own and
 * renamed after (`JoinedNote`).
 */
export function JoinForm({ onCancel, onJoined }: { onCancel: () => void; onJoined: (joined: Joined) => void }) {
  return <SetForm mode="join" name={JOIN_ENTRY} onCancel={onCancel} onDone={() => {}} onJoined={onJoined} />;
}

/**
 * A pod in use on another device, typed (beta-first-start.md, START-3): its
 * name and its password, as they were saved when the pod was made. It
 * becomes this device's pod, or says why not and keeps nothing.
 */
export function EnterForm({ onEntered, heading = t("Your pod's name and its password:"), still }: { onEntered: () => void; heading?: string; /** Not the screen's first way in: the focus (and a phone's keyboard) isn't taken. */ still?: boolean }) {
  const [name, setName] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useUnsaved(name.trim() !== "" || password !== "");

  async function enter() {
    setBusy(true);
    setError(null);
    try {
      await api.privatePodEnter(name, password);
      onEntered();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form
      className="flex w-full flex-col gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        void enter();
      }}
    >
      <p>{heading}</p>
      <input
        type="text"
        name="pod"
        autoComplete="off"
        spellCheck={false}
        autoCapitalize="off"
        placeholder="maple-harbor"
        className={`rounded border border-line bg-bg px-2 py-1 font-mono ${fieldInPage}`}
        value={name}
        onChange={(e) => setName(e.target.value)}
        autoFocus={!still}
      />
      {/* What a password manager files the entry under, so it offers the pod's. */}
      <input type="text" name="username" autoComplete="username" value={`todayd: ${name.trim().toLowerCase()}`} readOnly tabIndex={-1} className={unseen} />
      <PasswordField name="current-password" value={password} onChange={setPassword} placeholder={t("Its password")} still />
      <p className="text-xs text-muted">{t("Both are where you saved them when you joined.")}</p>
      {error && <p className="text-xs text-danger select-text">{error}</p>}
      <button type="submit" className={`self-start ${buttonClass}`} disabled={busy || !name.trim() || !password}>
        {busy ? t("Opening…") : t("Open")}
      </button>
    </form>
  );
}

/** A journal on this device only, offered to a pod just made: its name, and putting it there. */
export type PutUp = { name: string; run: () => Promise<void> };

/**
 * What the promise covers, said at the join before the password is made
 * (beta-first-start.md, START-8): short points only, the rest on the page.
 */
export const PROMISE = [
  msg("Only your password opens your journal. Todayd can't read it, and can't reset it."),
  msg("What you ask the AI assistant goes to its provider, which may keep it for a while."),
];
/**
 * The details, folded under the points until asked for (the developer's first-start try, 2026-12-01: the page
 * they were to link to isn't there). The same facts as Ada's tour's last step (core/guides/tour.md).
 */
export const PROMISE_DETAILS = [
  msg("Your journal is encrypted with a key made from your password. The password never leaves your devices."),
  msg("Your pod is sealed: no one at Todayd can look inside. Your devices check this before sending it anything."),
  msg("To answer you, the AI assistant sends your question, and the parts of your journal it reads, to its provider."),
];

/**
 * An invitation code as typed, shaped as it was sent: letters and digits in upper case, a dash after each four
 * (a try on a foldable phone, 2026-12-01: the dashes were typed by hand). The dash comes with the fourth
 * and the eighth character, not with the one after, which left it to be typed (the developer, the same night);
 * not while deleting (`before`: the field as it was), or the dash could never be taken out. The service ignores
 * dashes and case, so a code typed or pasted any way reads the same; anything past twelve is kept, for the
 * service to refuse.
 */
export function invitationShape(typed: string, before = ""): string {
  const plain = typed.replace(/[^A-Za-z0-9]/g, "").toUpperCase();
  if (plain.length > 12) return plain;
  const shaped = (plain.match(/.{1,4}/g) ?? []).join("-");
  const growing = typed.length > before.length;
  return growing && (plain.length === 4 || plain.length === 8) ? `${shaped}-` : shaped;
}

/** The manager's entry for a password whose pod has no name yet. */
const JOIN_ENTRY = "todayd: new pod";

/** What a join made: the pod's name to keep with the password, and whether it opened. */
/** Copy beside what it copies, as the password's (the developer, 2026-12-01: the pod's name had none). */
export function CopyText({ text }: { text: string }) {
  const [copied, setCopied] = useState<boolean | null>(null);
  return (
    <button
      type="button"
      className="text-xs text-muted hover:text-fg"
      onClick={() =>
        void navigator.clipboard.writeText(text).then(
          () => setCopied(true),
          () => setCopied(false),
        )
      }
    >
      {copied === null ? t("Copy") : copied ? t("Copied") : t("Select it to copy")}
    </button>
  );
}

export function JoinedNote({ joined, first, putUp }: { joined: Joined; first?: boolean; putUp?: PutUp }) {
  const [putting, setPutting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  return (
    <div className="mt-2 flex flex-col gap-1.5 rounded border border-line p-3">
      <p className="flex flex-wrap items-baseline gap-x-3">
        <span>{tr("Your pod is {pod}.", { pod: <span className="font-mono text-accent select-all">{joined.pod}</span> })}</span>
        <CopyText text={joined.pod} />
      </p>
      <p className="text-xs text-muted">
        {tr("Rename the entry {entry} in your password manager to {name} {copy}. The name and the password are what open it on another device.", {
          entry: <span className="font-mono">{JOIN_ENTRY}</span>,
          name: <span className="font-mono select-all">todayd: {joined.pod}</span>,
          copy: <CopyText text={`todayd: ${joined.pod}`} />,
        })}
      </p>
      {joined.opened ? (
        // At the first start its first journal is made on it by the button under this note (Welcome.tsx).
        putUp ? (
          // The journal open, on this device only: one click puts it on the new pod (the developer, 2026-11-27).
          <div className="flex flex-wrap items-center gap-3">
            <button
              className={buttonClass}
              disabled={putting}
              onClick={() => {
                setPutting(true);
                setError(null);
                putUp.run().catch((e) => setError(errorText(e))).finally(() => setPutting(false));
              }}
            >
              {putting ? t("Putting it on the pod…") : t("Put {name} on it", { name: putUp.name })}
            </button>
            {error && <span className="text-xs text-danger select-text">{error}</span>}
          </div>
        ) : (
          !first && <p className="text-xs text-muted">{t("Put a journal on it from the Journal menu, or make a new one there.")}</p>
        )
      ) : (
        <p className="text-xs text-danger select-text">
          {t("It didn't open yet: {why}. The account is made and the password kept here: it opens by itself once it can.", { why: joined.why ?? "" })}
        </p>
      )}
    </div>
  );
}

/** Choose a password, save it in the manager, fill it back from there; then set it. */
function SetForm({
  mode,
  name,
  onCancel,
  onDone,
  onJoined,
}: {
  mode: Mode;
  name: string;
  onCancel: () => void;
  onDone: (generation: number) => void;
  onJoined?: (joined: Joined) => void;
}) {
  // Replacing starts with the current password: asked before the new one
  // is saved over it in my manager, and checked again by the pod. Joining
  // starts with the invitation's code.
  const [step, setStep] = useState<"code" | "promise" | "current" | "choose" | "save" | "confirm">(mode === "replace" ? "current" : mode === "join" ? "code" : "choose");
  // The promise's details, unfolded by "The details".
  const [details, setDetails] = useState(false);
  const [code, setCode] = useState("");
  /** The code as checked at Next: true, good for one pod; false, the service can't check one yet. */
  const [checked, setChecked] = useState<boolean | null>(null);
  /** A pod was asked for with this password: a code changed after goes straight back to Make my pod. */
  const [tried, setTried] = useState(false);
  const [current, setCurrent] = useState("");
  const [password, setPassword] = useState("");
  const [own, setOwn] = useState(false);
  const [problems, setProblems] = useState<string[]>([]);
  const [confirm, setConfirm] = useState("");
  const [copied, setCopied] = useState(false);
  /** One of my own, shown here as typed: dots unless asked. */
  const [revealed, setRevealed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Over a key or a password, the pod is reached before anything is begun:
  // a change that can't be finished isn't started, nor saved in the manager.
  // `null` while asking, then true, or why not.
  const [reached, setReached] = useState<true | string | null>(mode === "setup" || mode === "join" ? true : null);
  // A phone's page for joining has its own way back.
  const cancelClass = `ml-auto text-xs text-muted hover:text-fg ${mode === "join" ? "in-data-connect:hidden" : ""}`;
  // A replacement is saved as a new entry beside the old one, kept until it is done.
  const entry = mode === "replace" ? `${name} (new)` : name;

  const make = () => api.privatePodNewPassword().then(setPassword);
  useEffect(() => void make(), []);
  useEffect(() => {
    if (mode !== "setup" && mode !== "join") api.privatePodReach().then(() => setReached(true), (e) => setReached(errorText(e)));
  }, []);

  async function checkCurrent() {
    setBusy(true);
    setError(null);
    try {
      if (await api.privatePodIsCurrent(current)) setStep("choose");
      else setError(t("That isn't the current password."));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function chosen() {
    setError(null);
    if (mode === "replace" && password.normalize("NFC") === current.normalize("NFC")) {
      setProblems([t("That's the current password: choose another")]);
      return;
    }
    if (own) {
      setBusy(true);
      const found = await api.privatePodCheckPassword(password).catch((e) => [errorText(e)]);
      setBusy(false);
      setProblems(found);
      if (found.length > 0) return;
    }
    setStep("save");
  }

  async function copy() {
    try {
      await navigator.clipboard.writeText(password);
      setCopied(true);
    } catch {
      setError(t("Couldn't copy it: select it and copy it by hand."));
    }
  }

  /** Join's Next: the code checked before any password, said here if it makes no pod. */
  async function checkCode() {
    setBusy(true);
    setError(null);
    try {
      setChecked(await api.privatePodCheckCode(code));
      // What the promise covers, said once before the password is made (beta-first-start.md, START-8).
      setStep(tried ? "confirm" : "promise");
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function saved() {
    // Cleared, so the confirm can't be filled from this copy.
    await navigator.clipboard.writeText("").catch(() => {});
    setCopied(false);
    setStep("confirm");
  }

  async function set() {
    setBusy(true);
    setError(null);
    if (mode === "join") {
      setTried(true);
      // A code refused leaves the password as it is: saved, and good for the next code.
      try {
        onJoined?.(await api.privatePodJoin(code, confirm));
      } catch (e) {
        setError(errorText(e));
      } finally {
        setBusy(false);
      }
      return;
    }
    try {
      onDone(await api.privatePodSetPassword(confirm, mode === "replace" ? current : undefined));
    } catch (e) {
      // Not answered: it may have been taken, and the core says so. Else
      // nothing changed, and nothing is left pending.
      const unanswered = isApiError(e) && e.kind === "private_pod_unanswered";
      setError(
        unanswered || (mode !== "replace" && mode !== "convert")
          ? errorText(e)
          : mode === "replace"
            ? t("{error}. Nothing changed: the old password still opens the pod. Delete the new entry {entry}, or try again.", { error: errorText(e), entry })
            : t("{error}. Nothing changed: this computer's key still opens the pod. Delete the entry {entry}, or try again.", { error: errorText(e), entry }),
      );
    } finally {
      setBusy(false);
    }
  }

  const title = mode === "replace" ? t("Replace the private pod's password") : mode === "join" ? t("Join with an invitation") : t("Make the private pod's password");
  return (
    <form className="flex flex-col gap-2 rounded border border-line p-3 in-data-connect:border-0 in-data-connect:p-0" onSubmit={(e) => e.preventDefault()}>
      <p className="font-semibold">{title}</p>
      {/* Past the code: the code as taken, then the password's steps under a heading of their own. */}
      {mode === "join" && step === "promise" && (
        // A few short points, the details on a page (the developer, 2026-11-30: the app says little).
        <>
          <p className="mt-1 font-semibold">{t("Before you make your pod")}</p>
          <ul className="flex list-disc flex-col gap-1.5 pl-5">
            {PROMISE.map((point) => (
              <li key={point}>{t(point)}</li>
            ))}
          </ul>
          {details && (
            <ul className="flex list-disc flex-col gap-1 pl-5 text-xs text-muted" data-promise="details">
              {PROMISE_DETAILS.map((point) => (
                <li key={point}>{t(point)}</li>
              ))}
            </ul>
          )}
          <div className={formLine}>
            <button className={buttonClass} onClick={() => setStep("choose")} autoFocus>
              {t("Continue")}
            </button>
            {!details && (
              <button type="button" className="text-xs text-muted underline hover:text-fg" onClick={() => setDetails(true)}>
                {t("The details")}
              </button>
            )}
            <button className={cancelClass} onClick={onCancel}>
              {t("Cancel")}
            </button>
          </div>
        </>
      )}
      {mode === "join" && step !== "code" && step !== "promise" && (
        <>
          <p className="text-sm">
            {tr("Invitation {code}", { code: <span className="font-mono">{code.trim()}</span> })}
            {checked ? <span className="text-muted">{t(": good for one pod")}</span> : <span className="text-muted">{t(": checked when your pod is made")}</span>}
            <button className="ml-3 text-xs text-muted hover:text-fg" onClick={() => setStep("code")}>
              {t("Change")}
            </button>
          </p>
          <p className="mt-1 font-semibold">{t("Your pod's password")}</p>
        </>
      )}
      {/* What a password manager files the entry under: the old one while it is asked for. */}
      <input type="text" name="username" autoComplete="username" value={step === "current" ? name : entry} readOnly tabIndex={-1} className={unseen} />
      {reached === null && <p className="text-xs text-muted">{t("Reaching the pod…")}</p>}
      {typeof reached === "string" && (
        <>
          <p className="text-xs text-danger select-text">{t("The pod can't be reached now: try again when it can. ({why})", { why: reached })}</p>
          <button className="self-end text-xs text-muted hover:text-fg" onClick={onCancel}>
            {t("Cancel")}
          </button>
        </>
      )}
      {step === "code" && (
        <>
          <p>{t("The invitation code you were sent:")}</p>
          <input
            type="text"
            name="invitation"
            autoComplete="off"
            spellCheck={false}
            autoCapitalize="characters"
            placeholder="XXXX-XXXX-XXXX"
            className={`rounded border border-line bg-bg px-2 py-1 font-mono ${fieldInPage}`}
            value={code}
            onChange={(e) => {
              setCode(invitationShape(e.target.value, code));
              setError(null);
            }}
            autoFocus
          />
          {/* The one place "pod" is explained (beta-first-start.md, The plan): the welcome screen doesn't say the word. */}
          <p className="text-xs text-muted">{t("It makes your pod: a private server for your journal. Only you can open it.")}</p>
          <div className={formLine}>
            <button className={buttonClass} disabled={busy || code.trim().length === 0} onClick={() => void checkCode()}>
              {busy ? t("Checking…") : t("Next")}
            </button>
            <button className={cancelClass} onClick={onCancel}>
              {t("Cancel")}
            </button>
          </div>
        </>
      )}
      {reached === true && step === "current" && (
        <>
          <p>{t("First, the current password:")}</p>
          <p className="text-xs text-muted">{t("Saved as {name}.", { name })}</p>
          <PasswordField name="current-password" value={current} onChange={setCurrent} />
          <div className={formLine}>
            <button className={buttonClass} disabled={busy || current.length === 0} onClick={() => void checkCurrent()}>
              {busy ? t("Checking…") : t("Next")}
            </button>
            <button className={cancelClass} onClick={onCancel}>
              {t("Cancel")}
            </button>
          </div>
        </>
      )}
      {reached === true && step === "choose" && (
        <>
          {own ? (
            <>
              <PasswordField
                name="new-password"
                placeholder={t("15 characters or more, with upper and lower case and digits")}
                value={password}
                onChange={(value) => {
                  setPassword(value);
                  setProblems([]);
                }}
              />
              {problems.length > 0 && (
                <ul className="text-xs text-danger">
                  {problems.map((p) => (
                    <li key={p}>{p}.</li>
                  ))}
                </ul>
              )}
              <p className="text-xs text-muted">
                {t("Checked here for patterns and known breaches. The password itself never leaves this device.")}
              </p>
            </>
          ) : (
            <div className="flex items-baseline gap-3">
              <span className="font-mono text-lg tracking-wide text-accent select-all">{password}</span>
              <button className="text-xs text-muted hover:text-fg" onClick={() => void make()}>
                {t("Another")}
              </button>
            </div>
          )}
          {/* Without symbols it can look weak: said where the doubt arises. 87 bits, each guess 64 MiB of
              Argon2id: at a billion guesses a second, half the space takes about 2.5 billion years. */}
          {!own && (
            <p className="text-xs text-muted">
              {t("Very strong: guessing it would take billions of years. 15 letters and digits, easy to type on a phone.")}
            </p>
          )}
          <div className={formLine}>
            <button className={buttonClass} disabled={busy || password.length === 0} onClick={() => void chosen()}>
              {busy ? t("Checking…") : t("Use it")}
            </button>
            <button
              className="text-xs text-muted hover:text-fg"
              onClick={() => {
                setOwn(!own);
                setProblems([]);
                if (own) void make();
                else setPassword("");
              }}
            >
              {own ? t("Make one for me") : t("Use one of my own")}
            </button>
            <button className={cancelClass} onClick={onCancel}>
              {t("Cancel")}
            </button>
          </div>
        </>
      )}
      {reached === true && step === "save" && (
        <>
          <p>
            {mode === "replace" ? (
              tr("Save it as a new entry, {entry}, and keep the old one until this is done:", { entry: <span className="font-mono">{entry}</span> })
            ) : (
              tr("Save it as {entry}, best in a password manager:", { entry: <span className="font-mono">{entry}</span> })
            )}
          </p>
          {/* For a password manager that offers to save what a form sends (Android's, in the webview): the
              new password as a field of the form, which I saved it sends. */}
          <input type="password" name="new-password" autoComplete="new-password" value={password} readOnly tabIndex={-1} className={unseen} />
          {/* The password, with Copy beside what it copies; the step's one button is I saved it. */}
          <div className="flex items-baseline gap-3">
            <span className="font-mono text-lg tracking-wide text-accent select-all">
              {own && !revealed ? "•".repeat(password.length) : password}
            </span>
            {own && (
              <button className="text-xs text-muted hover:text-fg" onClick={() => setRevealed(!revealed)}>
                {revealed ? t("Hide") : t("Show")}
              </button>
            )}
            <button className="text-xs text-muted hover:text-fg" onClick={() => void copy()}>
              {copied ? t("Copied") : t("Copy")}
            </button>
          </div>
          <p className="rounded border border-danger/40 px-2 py-1.5">
            {tr("{strong} If you lose this password and every device, your journals on the pod are gone for good: nobody can recover it.", { strong: <span className="font-semibold">{t("There is no reset.")}</span> })}
          </p>
          <p className="text-xs text-muted">
            {t("Best in a password manager.")}
          </p>
          <div className={formLine}>
            <button className={buttonClass} onClick={() => void saved()}>
              {t("I saved it")}
            </button>
            <button className={cancelClass} onClick={onCancel}>
              {t("Cancel")}
            </button>
          </div>
        </>
      )}
      {reached === true && step === "confirm" && (
        <>
          <p>{t("Now fill it back from where you saved it: let your password manager fill it, or type it.")}</p>
          <PasswordField name="current-password" value={confirm} onChange={setConfirm} />
          {confirm.length > 0 && confirm !== password && (
            <p className="text-xs text-danger">{t("That isn't the password: check what you saved as {entry}.", { entry })}</p>
          )}
          {mode === "replace" && (
            <p className="text-xs text-muted">
              {t("Every other device will need the new password: until it is entered there, it can't reach the pod. The old password opens nothing.")}
            </p>
          )}
          <div className={formLine}>
            <button className={buttonClass} disabled={busy || confirm !== password} onClick={() => void set()}>
              {busy ? (mode === "join" ? t("Making your pod…") : t("Setting…")) : mode === "replace" ? tc("Replace", "the password") : mode === "join" ? t("Make my pod") : t("Set it")}
            </button>
            <button className="text-xs text-muted hover:text-fg" onClick={() => setStep("save")}>
              {t("Back")}
            </button>
            <button className={cancelClass} onClick={onCancel}>
              {t("Cancel")}
            </button>
          </div>
        </>
      )}
      {error && <p className="text-xs text-danger select-text">{error}</p>}
    </form>
  );
}

/** The password, typed or filled from the manager: a new computer, or one replaced on another device. */
function TypeForm({ name, onCancel, onDone }: { name: string; onCancel: () => void; onDone: () => void }) {
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function open() {
    setBusy(true);
    setError(null);
    try {
      await api.privatePodUsePassword(password);
      onDone();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form
      className="flex flex-col gap-2 rounded border border-line p-3"
      onSubmit={(e) => {
        e.preventDefault();
        void open();
      }}
    >
      <p>{t("The private pod's password:")}</p>
      <p className="text-xs text-muted">{t("Saved as {name}.", { name })}</p>
      <input type="text" name="username" autoComplete="username" value={name} readOnly tabIndex={-1} className={unseen} />
      <PasswordField name="current-password" value={password} onChange={setPassword} />
      <div className="flex items-center gap-3">
        <button type="submit" className={buttonClass} disabled={busy || password.length === 0}>
          {busy ? t("Opening…") : t("Open")}
        </button>
        <button type="button" className="ml-auto text-xs text-muted hover:text-fg" onClick={onCancel}>
          {t("Cancel")}
        </button>
      </div>
      {error && <p className="text-xs text-danger select-text">{error}</p>}
    </form>
  );
}

/** How long a private pod's code is shown, in seconds. */
const SHOWN_FOR = 60;

/**
 * Add a device…: this device's pod's code for another device, as a QR code
 * a phone scans (every pod has one: the developer, 2026-11-20). Shown at
 * once (asking the password first would save nothing over typing it on the
 * other device), and gone when this closes. A private pod's holds the
 * password; an ordinary pod's holds its address and a pairing code made
 * now, also given as text to type on a computer. A private pod's hides
 * after `SHOWN_FOR` seconds.
 */
export function DeviceCode({ onClose, hosted }: { onClose: () => void; /** A hosted pod's name: a computer joins by typing it with the password. */ hosted?: string }) {
  const [made, setMade] = useState<DeviceCodeInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [left, setLeft] = useState(SHOWN_FOR);
  // Asked once: Rust shows a system dialog before a private pod's code (it holds the password), and React
  // runs an effect twice in development (StrictMode), which would show two.
  const asked = useRef(false);
  const show = () => {
    setError(null);
    void api.podDeviceCode().then(
      (code) => {
        setMade(code);
        setLeft(SHOWN_FOR);
      },
      (e) => setError(errorText(e)),
    );
  };
  useEffect(() => {
    if (asked.current) return;
    asked.current = true;
    show();
  }, []);
  // A private pod's code is its password: hidden after a minute, in case it's left open (the developer,
  // 2026-11-28). Shown again only through the system's warning. An ordinary pod's runs out by itself.
  const counting = made?.private === true;
  useEffect(() => {
    if (!counting) return;
    const tick = setInterval(() => setLeft((s) => s - 1), 1000);
    return () => clearInterval(tick);
  }, [counting]);
  useEffect(() => {
    if (counting && left <= 0) setMade(null);
  }, [counting, left]);
  const hidden = !made && left <= 0;

  return (
    <div className="flex flex-col gap-2 rounded border border-line p-3">
      <p className="font-semibold">{t("A code for another device")}</p>
      {/* Black on white whatever the theme: a scanner reads it best so. Drawn by Rust (qrcode). */}
      {made && <div className="w-64 self-center bg-white" data-device-code dangerouslySetInnerHTML={{ __html: made.svg }} />}
      {made?.private && (
        <p className="text-xs text-muted">
          {t(`On a phone: "I use Todayd on another device", then scan this.`)}
          {hosted && (
            <>
              {" "}
              {tr("On a computer: the same, then type {pod} and your password.", { pod: <span className="font-mono text-accent select-all">{hosted}</span> })}
            </>
          )}{" "}
          {t("The code holds the password: don't photograph or share it. Hides in {time}.", { time: `${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}` })}
        </p>
      )}
      {hidden && (
        <p className="text-xs text-muted">
          {t("Hidden, as it holds the password.")}{" "}
          <button className="text-accent hover:underline" onClick={show}>
            {t("Show again")}
          </button>
        </p>
      )}
      {made && !made.private && (
        <p className="text-xs text-muted select-text">
          {tr(`On a phone: "I use Todayd on another device", then scan this. On a computer: the same, then "A pod at its own address…", with {code} and the address {address}. Good for {minutes} minutes, once.`, {
            code: <span className="font-mono text-accent">{made.code}</span>,
            address: made.address,
            minutes: made.minutes,
          })}
        </p>
      )}
      {error && <p className="text-xs text-danger select-text">{error}</p>}
      <div>
        <button className={buttonClass} onClick={onClose}>
          {t("Done")}
        </button>
      </div>
    </div>
  );
}

/**
 * Scans a pod's code with the phone's camera and takes it, whatever the
 * pod's kind; says why not, beside itself (or to `onError`). The code is
 * checked first, so one this phone can't take changes nothing; `before`
 * then does what must come first (Switch pod…: the old pod's journals
 * leave) and may stop it. Also on the phone's welcome screen (`GetJournal`).
 */
export function ScanButton({
  label,
  className,
  first,
  before,
  onDone,
  onError,
}: {
  label: string;
  /** In place of the button's own look. */
  className?: string;
  /** Asked before the camera opens; false, and nothing is scanned. */
  first?: () => Promise<boolean>;
  /** Done once the code is scanned and checked, before it is taken; false, and it isn't taken. */
  before?: (code: CodeFor) => Promise<boolean>;
  onDone: () => void;
  onError?: (why: string | null) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const say = onError ?? setError;

  async function scan() {
    say(null);
    try {
      if (first && !(await first())) return;
      const code = await api.privatePodScan();
      if (!code) return;
      setBusy(true);
      const what = await api.podCheckCode(code);
      // A code for my own pod that changes which sandbox images this device trusts: after a new image is
      // deployed that is the update, but from anyone else it would have the device trust their image.
      if (what.trusts && !(await ask({ title: t("Trust a new image for {name}?", { name: what.name }), message: t("This code changes which sandbox images this device trusts for your pod. Take it only if it is from your own pod's settings, or from whoever runs your pod."), ok: t("Trust it"), cancel: t("Cancel") }))) return;
      if (before && !(await before(what))) return;
      await api.podTakeCode(code);
      onDone();
    } catch (e) {
      say(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <span className="flex flex-col gap-1">
      <button type="button" className={className ?? buttonClass} disabled={busy} onClick={() => void scan()}>
        {busy ? t("Opening…") : label}
      </button>
      {error && <span className="text-xs text-danger select-text">{error}</span>}
    </span>
  );
}

/**
 * A password field with a small Show beside it: the field's `type` switches
 * between `password` (dots) and `text`. Its `name` is also its
 * `autocomplete`, which a password manager reads to save or fill it.
 */
function PasswordField(props: { name: "new-password" | "current-password"; value: string; onChange: (value: string) => void; placeholder?: string; /** Not the form's first field: the focus isn't taken. */ still?: boolean }) {
  const [shown, setShown] = useState(false);
  return (
    <div className="flex items-center gap-2">
      <input
        type={shown ? "text" : "password"}
        name={props.name}
        autoComplete={props.name}
        spellCheck={false}
        autoCapitalize="off"
        className={`flex-1 rounded border border-line bg-bg px-2 py-1 font-mono ${fieldInPage}`}
        placeholder={props.placeholder}
        value={props.value}
        onChange={(e) => props.onChange(e.target.value)}
        autoFocus={!props.still}
      />
      <button type="button" className="w-10 text-xs text-muted hover:text-fg" onClick={() => setShown(!shown)}>
        {shown ? t("Hide") : t("Show")}
      </button>
    </div>
  );
}
