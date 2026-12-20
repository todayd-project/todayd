// Sharing to Todayd from another app on the phone (share.rs; use case
// "Collect from my phone"): what was shared becomes a new entry on today,
// its images and files first and then its words, and a reply is started under it, so
// a note or a `//` question can follow at once (the developer, 2026-11-06).

import type { EditorView } from "@codemirror/view";
import { api, type Added } from "./api";
import { closeThread, replyHere, startEntry } from "./entries";

/** What another app shared, as `take_share` gives it. */
export type Share = { text?: string | null; subject?: string | null; files: string[] };

/**
 * The new entry's text: the images' lines, then the subject (a page's
 * title, often) unless the text already has it, then the text. Blank lines
 * at either end go. Empty if there is nothing to add.
 */
export function shareBody(share: Share, images: string[]): string {
  // Line breaks as the day's file has them.
  const text = (share.text ?? "").replace(/\r\n?/g, "\n").trim();
  const subject = (share.subject ?? "").replace(/\r\n?/g, "\n").trim();
  const words = [subject && !text.includes(subject) ? subject : "", text].filter(Boolean).join("\n");
  return [...images, words].filter(Boolean).join("\n");
}

/** What `todaysEditor` asks of the page (App.tsx). */
export type SharePage = {
  /** Asks Rust what day it is, and moves on from a day that ended. */
  checkToday(): Promise<void>;
  /** Runs today's template if an automatic switch left it waiting; null if none was. */
  startToday(): Promise<void> | null;
  openToday(): Promise<void>;
  today(): string;
  /** The day open, "" when another page is. */
  date(): string;
  /** A number that changes whenever a page is opened, and its editor made anew. */
  opened(): number;
  view(): EditorView | null;
};

/**
 * Today's editor for a share, or null if today couldn't be opened. What
 * day it is is asked first: a share is often the first thing the app hears
 * after a night in the background, before the page's own check (every 30 s,
 * and at a focus) has run, and with yesterday still taken for today the
 * share went to yesterday's log and failed (the developer, 2026-11-27, a
 * tweet shared in the morning). A day that ended is left for today even
 * with entries in it, and today gets its template, as when I open it
 * myself. The editor waited for is the one made after the last opening:
 * the one before it stays for a moment after its day is left.
 */
export async function todaysEditor(page: SharePage, tries = 50, wait = 100): Promise<EditorView | null> {
  const before = { opened: page.opened(), view: page.view() };
  await page.checkToday();
  await page.startToday();
  if (page.date() !== page.today() || !page.view()) await page.openToday();
  const ready = () => {
    const view = page.view();
    if (!view || page.date() !== page.today()) return null;
    return page.opened() !== before.opened && view === before.view ? null : view;
  };
  for (let i = 0; i < tries && !ready(); i++) await new Promise((r) => setTimeout(r, wait));
  return ready();
}

/**
 * Adds `body` to today (`date`) as a new entry and starts a reply under it.
 * Always a new entry: a thread left open (the last share's reply) is
 * closed first, or the share would land in it as a reply (the developer's
 * finding, 2026-11-06). Its marker has `sent`: it came whole. Returns
 * whether it did.
 */
export function addSharedEntry(view: EditorView, date: string, dayStart: number, body: string, now = new Date()): boolean {
  if (!body) return false;
  closeThread(view);
  if (!startEntry(view, date, dayStart, now)) return false;
  const at = view.state.selection.main.head;
  // Marked `sent`, as Send marks a request: a share comes whole, so the pod
  // acts on it at once (a listed link's summary, `links.rs`) rather than
  // waiting for it to be quiet, as for a link I type (the developer, 2026-11-07).
  const marker = view.state.doc.lineAt(at).number > 1 ? view.state.doc.line(view.state.doc.lineAt(at).number - 1) : null;
  const sent = marker && marker.text.startsWith("<!-- entry ") && marker.text.endsWith(" -->") && !/ sent /.test(marker.text) ? [{ from: marker.to - 4, insert: " sent" }] : [];
  // The cursor after the words as the editor holds them: it makes a line
  // break of `\r\n`, one character, so counted from `body` it fell past the
  // end (the developer's finding, 2026-11-11: lines shared from a reading
  // app, "RangeError: Selection points outside of document", nothing added).
  const changes = view.state.changes([...sent, { from: at, insert: body }]);
  view.dispatch({ changes, selection: { anchor: changes.mapPos(at, 1) }, scrollIntoView: true });
  replyHere(view);
  return true;
}

/**
 * Keeps the share's files: an image in today's attachments, any other file
 * on the pod, for the agent (uploads.ts); none without files.
 */
export function addSharedFiles(date: string, share: Share): Promise<Added> {
  if (share.files.length === 0) return Promise.resolve({ added: [], refused: [] });
  return api.addSharedFiles(date, share.files);
}
