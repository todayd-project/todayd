// A merge's Undo on a note's page, for a merge this device didn't press (the
// agent's, another device's): the pod says which merge can still be undone
// (`api.noteLastMerge`), and this device remembers up to when it has had a
// note's merge line and let it go, so the line comes once, not at each
// opening. Kept by the note's name, on this device only.

const KEY = "todayd.mergeSeen";
const KEPT = 300;
/**
 * An older merge isn't offered: its line would only be news on a note not
 * opened since. A day; a week until 2026-12-23 (the developer, of a merge of
 * the day before whose line came on a device that hadn't opened the note).
 */
export const OFFERED_FOR = 24 * 3600;

function read(): Record<string, number> {
  try {
    const seen: unknown = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    return seen && typeof seen === "object" ? (seen as Record<string, number>) : {};
  } catch {
    return {};
  }
}

/** The note's merge line was shown and went: merges up to `at` (seconds; now by default) aren't offered again. */
export function mergeSeen(note: string, at = Date.now() / 1000) {
  const seen = read();
  seen[note] = Math.max(seen[note] ?? 0, at);
  // The most recent ones kept.
  const kept = Object.entries(seen).sort((a, b) => b[1] - a[1]).slice(0, KEPT);
  try {
    localStorage.setItem(KEY, JSON.stringify(Object.fromEntries(kept)));
  } catch {
    // Not kept: the line may come once more.
  }
}

/** Whether a merge written at `at` (seconds) gets its line on the note's page: recent, and not had before. */
export function offersUndo(note: string, at: number, now = Date.now() / 1000): boolean {
  return now - at < OFFERED_FOR && at > (read()[note] ?? 0);
}
