// An invitation's first journal while its pod can't take it yet
// (docs/epics/beta-first-start.md, START-1): the service full, or no
// network at "Open My Journal". The journal opens on this device only, is
// remembered here by its folder, and is put on the pod by itself once the
// pod can be reached: tried again as the app comes back into view and every
// minute (App.tsx). Kept in the page's local storage, on this device: a
// journal put on the pod by hand meanwhile has another folder and waits no
// more.

/** The folder of the journal that waits, in the page's local storage. */
const KEY = "todayd:first-waits-for-pod";

/** Whether the journal in `root` still waits for its pod. */
export function firstWaits(root: string | undefined): boolean {
  return !!root && localStorage.getItem(KEY) === root;
}

/** The journal in `root` couldn't go on its pod yet. */
export function waitForPod(root: string) {
  localStorage.setItem(KEY, root);
}

let trying = false;

/**
 * Tries once more to put the open journal (`root`) on the pod, if it is the
 * one that waits: `connect` puts it there (flushing the open day first) and
 * answers where its folder moved to, if it moved; `opened` then opens it
 * there, or starts its sync where it is. Still out of reach, it goes on
 * waiting, quietly. One try at a time. Whether it went up.
 */
export async function putUpWaiting(root: string | undefined, connect: () => Promise<{ moved_to?: string | null }>, opened: (movedTo: string | null) => Promise<void> | void): Promise<boolean> {
  if (!root || trying || !firstWaits(root)) return false;
  trying = true;
  try {
    const status = await connect();
    localStorage.removeItem(KEY);
    await opened(status.moved_to ?? null);
    return true;
  } catch {
    return false;
  } finally {
    trying = false;
  }
}
