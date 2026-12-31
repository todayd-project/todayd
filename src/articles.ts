import { StateEffect } from "@codemirror/state";
import { t } from "./i18n";

// Articles (docs/epics/reader.md): a long read from the web kept in the
// journal by the pod, read in the app. A link to its page stays the plain
// web address I wrote; the app knows which addresses have a kept copy and
// opens the copy, in the reader. The list is asked of Rust (`refreshKept`
// in Reader.tsx) and kept here, because the editor marks its links at
// once, without a call to Rust. Nothing here calls Rust: the editor's own
// modules read it.

/** Query fields that say how I came to a page, not which page it is (Rust: `articles::TRACKING`). */
const TRACKING = ["fbclid", "gclid", "gbraid", "wbraid", "gad_source", "gad_campaignid", "mc_cid", "mc_eid", "igshid", "ref_src", "ref_url", "s"];

/**
 * What two addresses of one page have in common, as Rust's `articles::key`
 * works it out (the same cases are checked on both sides): the host without
 * `www.` or `m.`, the path without a slash at its end, the query without
 * its tracking fields; no scheme, no fragment. `null` for what isn't a web
 * address.
 */
export function addressKey(address: string): string | null {
  let url: URL;
  try {
    url = new URL(address.trim());
  } catch {
    return null;
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") return null;
  if (!url.hostname) return null;
  const host = url.hostname.toLowerCase().replace(/^(www|m)\./, "");
  const path = url.pathname.replace(/\/+$/, "");
  const kept: string[] = [];
  for (const [k, v] of url.searchParams) {
    if (k.startsWith("utm_") || TRACKING.includes(k)) continue;
    kept.push(v === "" ? k : `${k}=${v}`);
  }
  return `${host}${path}${kept.length ? `?${kept.join("&")}` : ""}`;
}

/** The link that opens the list of articles (Rust: `articles::LIST_LINK`). */
export const ARTICLES_LINK = "articles/";

/** The words that name the Articles page in a search, as typed in full. */
const ASKED = ["articles", "reading list", "read later", "to read", "reader", "essays", "아티클", "읽을 글", "읽을거리"];

/**
 * Whether a search is for a page itself, by its `names`: the query is one
 * of them or the start of one ("artic", "reading", "my reading list"), four
 * letters at least (two in Korean). The page's row then leads the results.
 */
export function asksFor(query: string, names: readonly string[]): boolean {
  const q = query.trim().toLowerCase().replace(/\s+/g, " ").replace(/^my /, "");
  const least = /[가-힣]/.test(q) ? 2 : 4;
  return q.length >= least && names.some((name) => name.startsWith(q));
}

/** Whether a search is for the Articles page itself (`asksFor`). */
export const asksForArticles = (query: string): boolean => asksFor(query, ASKED);

/** An article's link, to paste in a day or a note: its page's web address under its title, which opens the kept copy in the app and is what the agent's `read_article` takes. */
export function articleLink(title: string, url: string): string {
  return `[${title.replace(/[[\]]/g, "").trim() || url}](${url.replace(/\(/g, "%28").replace(/\)/g, "%29")})`;
}

/** A heading's anchor, as a note's section has it (copylink.ts's `slug`, the same rule: that file reads the editor, this one doesn't). */
export const anchorOf = (heading: string) =>
  heading
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s-]/gu, "")
    .replace(/\s/g, "-");

/**
 * The link to a section of an article, under a passage quoted from it
 * (Reader.tsx): the page's web address, as `articleLink` gives it, with the
 * heading's anchor after `#`. The app opens the kept copy at that heading
 * (`sectionOf`); a browser opens the page, at the heading only where the
 * site happens to name it the same.
 */
export function articleSectionLink(title: string, url: string, heading: string): string {
  const words = (text: string) => text.replace(/[[\]]/g, "").trim();
  const anchor = anchorOf(heading);
  const address = url.replace(/#.*$/, "").replace(/\(/g, "%28").replace(/\)/g, "%29");
  return `[${[words(title), words(heading)].filter(Boolean).join(" › ") || url}](${address}${anchor ? `#${anchor}` : ""})`;
}

/** The section a link to an article names: what follows `#` in its `target` (the passage it names taken off first, `splitPassage`), or `null`. */
export function sectionOf(target: string): string | null {
  const at = target.indexOf("#");
  if (at < 0 || at === target.length - 1) return null;
  const raw = target.slice(at + 1).trim();
  try {
    return decodeURIComponent(raw) || null;
  } catch {
    return raw || null;
  }
}

/** A heading's words without the marks around them: a link's address, emphasis, code. */
export const plain = (heading: string) =>
  heading
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/[*_`~]/g, "")
    .trim();

/** Each kept address's key, and its article's name. */
let kept = new Map<string, string>();

/** Sent on `window` when the kept articles changed: editors mark their links again. */
export const ARTICLES_CHANGED = "todayd-articles-changed";

/** Sent up from an editor's menu to read a page here: its address in `detail` (App keeps it and opens the reader). */
export const READ_HERE_EVENT = "todayd-read-here";

/** Tells an editor the kept articles changed, so its links are marked again (markup.ts). */
export const keptChanged = StateEffect.define<null>();

/** The article kept for a link's `target`, if it is a web address with one. */
export function articleFor(target: string): string | null {
  if (kept.size === 0 || !/^https?:\/\//i.test(target.trim())) return null;
  const key = addressKey(target);
  return key ? (kept.get(key) ?? null) : null;
}

/**
 * The kept articles whose page reads better on the web than the copy does
 * (most of its figures couldn't be kept: `open: web` in the file, set by
 * the pod), by name. A link to one is the web's: it opens the page in the
 * browser, and the copy is a step away (its link's menu, its row's "saved
 * text"), for the day the page is gone.
 */
let onWeb = new Set<string>();

/** Whether a link's `target` has a kept article that is opened on the web, not here. */
export function opensOnWeb(target: string): boolean {
  if (onWeb.size === 0) return false;
  const name = articleFor(target);
  return name !== null && onWeb.has(name);
}

/** The article read here for a link's `target`: a kept one that isn't the web's to open (`opensOnWeb`). */
export function readHere(target: string): string | null {
  const name = articleFor(target);
  return name !== null && !onWeb.has(name) ? name : null;
}

/** The link that opens the kept copy of article `name`, whatever its page's link opens. */
export const copyLink = (name: string) => `articles/${encodeURIComponent(name)}.md`;

/** Sets the articles opened on the web (`refreshKept` in Reader.tsx, and tests). */
export function setOnWeb(names: string[]) {
  const before = [...onWeb].join("\n");
  onWeb = new Set(names);
  if ([...onWeb].join("\n") !== before && typeof window !== "undefined") window.dispatchEvent(new CustomEvent(ARTICLES_CHANGED));
}

/**
 * The keys of the pages the pod judged readable while the agent read them
 * for an answer, not kept yet. A link to one is marked as an article's and
 * its page is kept when I open it (the reader fetches it then).
 */
let readable = new Set<string>();

/** Whether a link's `target` is a page judged readable and not kept: opening it keeps it, in the reader. */
export function readableAt(target: string): boolean {
  if (readable.size === 0 || !/^https?:\/\//i.test(target.trim())) return false;
  const key = addressKey(target);
  return key !== null && readable.has(key) && !kept.has(key);
}

/** Sets the pages judged readable (`refreshKept` in Reader.tsx, and tests). */
export function setReadable(keys: string[]) {
  const before = [...readable].join("\n");
  readable = new Set(keys);
  if ([...readable].join("\n") !== before && typeof window !== "undefined") window.dispatchEvent(new CustomEvent(ARTICLES_CHANGED));
}

/** Sets the kept articles (`refreshKept` in Reader.tsx, and tests). */
export function setKept(next: Record<string, string>) {
  const before = [...kept].join("\n");
  kept = new Map(Object.entries(next));
  if ([...kept].join("\n") !== before && typeof window !== "undefined") window.dispatchEvent(new CustomEvent(ARTICLES_CHANGED));
}

/** A reading time in words: "14 min". */
export const minutes = (n: number) => t("{n} min", { n });
