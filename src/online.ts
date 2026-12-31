// Whether the pod can be reached, for what needs it (the developer,
// 2026-11-10: with the VPN off, Ask was still offered and a log's notes
// menu showed the raw "Could not reach the pod at …" error).
//
// What I ask while offline isn't refused: it waits and goes once the pod is
// back ("ask again once back online"), and the control says so. Requests
// written into the files (Ask in a day, a note chat's Send) go by
// themselves with the next sync; a call to the pod (a merge, a take-out, a
// workflow's button) waits here (`whenOnline`).

import { useSyncExternalStore } from "react";
import { isApiError } from "./api";
import { t } from "./i18n";

let online = true;
/** Out of reach because the service has no room to start a private pod just now (`full`, pod.rs). */
let full = false;
const listeners = new Set<() => void>();

function notify() {
  listeners.forEach((l) => l());
}

/**
 * Set from the pod link (App.tsx): reachable, or no pod to reach; `isFull` when it is out of reach
 * because the service is full, which is said in other words than offline.
 */
export function setOnline(value: boolean, isFull = false) {
  const nowFull = !value && isFull;
  if (value === online && nowFull === full) return;
  online = value;
  full = nowFull;
  notify();
}

/** How the pod is out of reach, for what says so: not at all, offline, or the service full. */
export type Away = false | "offline" | "full";

export function away(): Away {
  return online ? false : full ? "full" : "offline";
}

/** What an action that needed the pod says when it couldn't reach it. */
export function awayWords(): string {
  return full ? t("The service is full just now: try again in a moment.") : t("Offline: the pod can't be reached now.");
}

export function isOnline(): boolean {
  return online;
}

/** Calls `listener` at each change, until the function returned is called. */
export function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

/** Whether the pod can be reached, kept current for a component. */
export function useOnline(): boolean {
  return useSyncExternalStore(subscribe, isOnline);
}

/** How long a waiting call waits before it tries again by itself, should no news of the pod come. */
const RETRY_MS = 30_000;

/** Resolves once the pod can be reached, or after `RETRY_MS`. */
function back(): Promise<void> {
  if (online) return Promise.resolve();
  return new Promise((resolve) => {
    const done = () => {
      listeners.delete(listener);
      clearTimeout(timer);
      resolve();
    };
    const listener = () => online && done();
    const timer = setTimeout(done, RETRY_MS);
    listeners.add(listener);
  });
}

/** Whether `e` says the pod couldn't be reached (`offline` in the core's sync client). */
export function isOffline(e: unknown): boolean {
  return isApiError(e) && e.kind === "offline";
}

/**
 * Runs `call`, which needs the pod, now or once it can be reached again: a
 * call that finds it unreachable marks it so and waits too, to be tried
 * again when it is back.
 */
export async function whenOnline<T>(call: () => Promise<T>): Promise<T> {
  for (;;) {
    await back();
    try {
      return await call();
    } catch (e) {
      if (!isOffline(e)) throw e;
      setOnline(false);
    }
  }
}
