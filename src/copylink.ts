// Copy link (2026-11-21, the developer: copy a log's or a note's link, to
// paste it in a note or a day and reflect on it there). What is copied is
// a markdown link written from the journal's root, as a day writes it:
// `[Call the dentist](2026-11-21.md#09:00)`, `[Kotor trip](notes/Kotor.md)`.
// Pasted into a note's document it is rewritten from that folder
// (`fromRootLinks`), as an image's link is (`fromFolder` in images.ts).
//
// Where each is copied from: a post by the right-click menu on the desktop
// and a long press on its header on a phone (`postmenu.ts`); a note from
// its header's fold, and a note's section from the right-click menu.
// Rust words a post's link and picks its anchor (`daylinks::post_link`).

import { type EditorState, Facet } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { api } from "./api";
import { postAt } from "./entries";
import { imageDir } from "./images";
import { t } from "./i18n";

/** What the editor holds, for a link to it: a day's file, or a note's document. */
export type LinkHome = { day: string } | { note: string; title: string };

export const linkHome = Facet.define<LinkHome | null, LinkHome | null>({ combine: (values) => values[0] ?? null });

/** A heading's anchor, as GitHub and Obsidian make it: lowercased, words joined by `-`, other marks left out. */
export function slug(heading: string): string {
  return heading
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s-]/gu, "")
    .replace(/\s/g, "-");
}

/** The link to the note `name`, from the journal's root. */
export function noteLink(name: string, title: string, heading?: string): string {
  const target = `notes/${encodeURI(name)}.md${heading ? `#${slug(heading)}` : ""}`;
  return `[${words(heading ? `${title} › ${heading}` : title)}](${target})`;
}

/** A link's words: nothing that would end them early. */
const words = (text: string) => text.replace(/[[\]]/g, "").trim();

/** The heading over `pos` in a note's document (`##` and the like), or `null` above the first. */
export function headingAt(state: EditorState, pos = state.selection.main.head): string | null {
  for (let n = state.doc.lineAt(pos).number; n >= 1; n--) {
    const m = /^#{1,6}\s+(.+?)\s*#*\s*$/.exec(state.doc.line(n).text);
    if (m) return m[1];
  }
  return null;
}

/**
 * What a right-click at the cursor would copy, in the menu's words: the
 * post's link in a day, the section's or the note's in a note; `null`
 * outside a post, or with nothing to link to.
 */
export function copyLabel(state: EditorState): string | null {
  const home = state.facet(linkHome);
  if (!home) return null;
  if ("day" in home) return postAt(state) ? t("Copy link to this post") : null;
  return headingAt(state) ? t("Copy link to this section") : t("Copy link to this note");
}

/** The markdown link to what the cursor is in (`copyLabel`), or `null`. */
export async function linkAt(state: EditorState, pos = state.selection.main.head): Promise<string | null> {
  const home = state.facet(linkHome);
  if (!home) return null;
  if ("note" in home) return noteLink(home.note, home.title, headingAt(state, pos) ?? undefined);
  const span = postAt(state, pos);
  if (!span) return null;
  const line = state.doc.lineAt(span.from).number;
  const link = await api.postLink(home.day, state.doc.toString(), line);
  return link ? `[${words(link.words)}](${link.target})` : null;
}

/**
 * Puts `text` on the clipboard: the webview's clipboard, or, where it
 * refuses (no focus, an older webview), a copy from a hidden field.
 */
export async function copyText(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
    return;
  } catch {
    // Below.
  }
  const field = document.body.appendChild(document.createElement("textarea"));
  field.value = text;
  field.style.position = "fixed";
  field.style.opacity = "0";
  field.select();
  const done = document.execCommand("copy");
  field.remove();
  if (!done) throw new Error(t("The clipboard isn't reachable"));
}

/**
 * Copies the link to what is at `pos` and says so where the eye is: the
 * post's time reads "Link copied" for a moment. `onError` hears a failure.
 */
export async function copyLinkAt(view: EditorView, pos: number, onError: (message: string) => void): Promise<void> {
  try {
    const link = await linkAt(view.state, pos);
    if (!link) return;
    await copyText(link);
    flashCopied(view, pos);
  } catch (e) {
    onError(t("Link not copied: {error}", { error: e instanceof Error ? e.message : String(e) }));
  }
}

/** The post's header at `pos`, its time reading "Link copied" for 1.5 s; elsewhere, the line flashes. */
function flashCopied(view: EditorView, pos: number) {
  const span = view.state.facet(linkHome) && "day" in view.state.facet(linkHome)! ? postAt(view.state, pos) : null;
  let node: Node | null = null;
  try {
    node = view.domAtPos(span ? span.from : view.state.doc.lineAt(pos).from).node;
  } catch {
    return;
  }
  const el = node instanceof HTMLElement ? node : node?.parentElement;
  const time = span ? (el?.closest(".cm-line")?.querySelector<HTMLElement>(".cm-entry-time") ?? el?.querySelector<HTMLElement>(".cm-entry-time")) : null;
  if (time) {
    const was = time.textContent;
    time.textContent = t("Link copied");
    time.classList.add("cm-link-copied");
    setTimeout(() => {
      time.textContent = was;
      time.classList.remove("cm-link-copied");
    }, 1500);
    return;
  }
  const line = el?.closest(".cm-line");
  line?.classList.add("cm-link-copied-line");
  setTimeout(() => line?.classList.remove("cm-link-copied-line"), 1500);
}

/** A link's target written from the journal's root: a day, a note, a reminder list or an attachment. */
const FROM_ROOT = /^(?:\d{4}-\d{2}-\d{2}\.md(?:#[^)\s]*)?|(?:notes|reminders|attachments)\/[^)\s]+)$/;

/**
 * `text`'s links written from the journal's root, rewritten for a file in
 * `dir` (`notes/`): beside it when in the same folder (`Kotor.md`), else
 * up and over (`../2026-11-21.md#09:00`). Anything else as it is.
 */
export function fromRootLinks(text: string, dir: string): string {
  const parts = dir.split("/").filter(Boolean);
  if (parts.length === 0) return text;
  return text.replace(/(\]\(\s*)(<?)([^)\s>]+)/g, (all, open: string, angle: string, target: string) => {
    if (!FROM_ROOT.test(target)) return all;
    const here = `${parts.join("/")}/`;
    const rewritten = target.startsWith(here) ? target.slice(here.length) : "../".repeat(parts.length) + target;
    return `${open}${angle}${rewritten}`;
  });
}

/** A paste into a file in a folder (a note's document): its journal links rewritten for it. */
export const pasteFromRoot = EditorView.clipboardInputFilter.of((text, state) => fromRootLinks(text, state.facet(imageDir)));
