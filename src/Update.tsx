// The app's own updates on a computer (src-tauri/src/update.rs): one line in the accent above the search field when a
// newer release is found, and a row in Settings with the version and a way to look now. Rust looks, installs
// and restarts; this only says where it is. Nothing shows with nothing to say, and a failed look of the app's
// own says nothing.
import { useEffect, useState } from "react";
import { CircleArrowUp, LoaderCircle, RotateCw } from "lucide-react";
import { api, onUpdate, type UpdateStatus } from "./api";
import { t } from "./i18n";

export type UpdateActions = {
  check: () => void;
  /** Asks "Update and restart?", and at a yes installs the release found and starts the app again as it. */
  install: () => void;
  /** Saves the open note, then starts the app again as the version installed: the way on if `install`'s restart was held back. */
  restart: () => void;
  /** Opens the release's page in the browser. */
  notes: () => void;
};

/** Where the app is with its update, kept current by Rust's `update` events. `null` until heard. */
export function useUpdate(): UpdateStatus | null {
  const [status, setStatus] = useState<UpdateStatus | null>(null);
  useEffect(() => {
    let gone = false;
    const unlisten = onUpdate((now) => !gone && setStatus(now));
    api.updateStatus().then((now) => !gone && setStatus(now), () => {});
    return () => {
      gone = true;
      void unlisten.then((stop) => stop());
    };
  }, []);
  return status;
}

/** An update found waits to be installed: also after an install that failed, which can be tried again. */
const waits = (status: UpdateStatus) => !!status.version && (status.step === "available" || status.step === "failed");

/** Whether the line has something to say: its room above the search field is taken only then. */
export const updateShows = (status: UpdateStatus | null) => !!status && (waits(status) || status.step === "updating" || status.step === "ready");

/** Above the search field, in the accent: nothing, until a newer release is found. At the pane's foot, muted and then lit, it went unseen (the developer, 2026-12-23). */
export function UpdateLine({ status, actions }: { status: UpdateStatus | null; actions: UpdateActions }) {
  if (!status || !updateShows(status)) return null;
  const lit = "flex items-center gap-1 font-medium text-accent hover:underline";
  return (
    <div data-update-line role="status" className="flex shrink-0 justify-end pr-2 text-xs whitespace-nowrap">
      {waits(status) ? (
        <button className={lit} onClick={actions.install}>
          <CircleArrowUp size={13} className="shrink-0" />
          {t("New version ({version}) is available", { version: status.version ?? "" })}
        </button>
      ) : status.step === "updating" ? (
        <span className="flex items-center gap-1 text-accent">
          <LoaderCircle size={13} className="shrink-0 animate-spin" />
          {t("Updating…")}
        </span>
      ) : (
        <button className={lit} onClick={actions.restart}>
          <RotateCw size={13} className="shrink-0" />
          {t("Restart to finish")}
        </button>
      )}
    </div>
  );
}

/** Settings' row: the version running, and its update. A build that doesn't update itself says its version only. */
export function UpdateRow({ status, actions }: { status: UpdateStatus | null; actions: UpdateActions }) {
  if (!status) return null;
  const link = (label: string, onClick: () => void) => (
    <button className="text-accent hover:underline" onClick={onClick}>
      {label}
    </button>
  );
  const { step, version } = status;
  return (
    <div data-update-row className="flex items-center gap-3">
      <span className="flex-1">Todayd {status.current}</span>
      <span role="status" className="flex items-center gap-3 text-xs text-muted">
        {step === "idle" && link(t("Check for updates"), actions.check)}
        {step === "checking" && t("Checking…")}
        {step === "up_to_date" && t("Up to date")}
        {step === "available" && (
          <>
            {t("{version} is available", { version: version ?? "" })}
            {link(t("Update"), actions.install)}
            {link(t("What's new"), actions.notes)}
          </>
        )}
        {step === "updating" && t("Updating…")}
        {step === "ready" && link(t("Restart to finish"), actions.restart)}
        {step === "failed" && (version ? <>{t("Couldn't update")}{link(t("Update"), actions.install)}</> : <>{t("Couldn't check")}{link(t("Check for updates"), actions.check)}</>)}
      </span>
    </div>
  );
}
