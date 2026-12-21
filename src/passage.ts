// A link to a passage (the developer, 2026-12-11: a quote from an article
// with no headings opened the article at its top; "I want one solution for
// both note and the article"). The link a quote is posted with names the
// passage by its first and last words, after the section's anchor, as the
// web's text fragments do:
//
//   notes/Kotor%20trip.md#where-to-eat:~:text=Ramen%20near,the%20station.
//   https://example.com/essay#:~:text=When%20a%20town,better%20people%3F
//
// Opened, the note or the article goes to those words; where they are no
// longer there (a note is rewritten: by me, by `edit_note`, by a merge), to
// the section, and with no section to the top, as before. Nothing is
// written in the file linked to: a mark there would be the app writing in
// my note, lost when an article is kept again, and unknown to a browser,
// which reads this form on the real page.
//
// The words are the text as drawn, not as written: `plainOf` leaves out a
// link's address and the marks of emphasis, in the quote and in the file
// alike, so a passage with a link in it is still found.

import { anchorOf, plain } from "./articles";

/** What a link says of a passage: how it starts, and how it ends when it is longer than that. */
export type Passage = { start: string; end: string | null };

/** What sets the passage off from the anchor before it, in a link. */
const MARK = ":~:text=";

/** The most words of each end of a passage a link holds, and the most characters (a text without spaces is one word). */
const WORDS = 5;
const CHARS = 48;

/** Before a line's words: a quote's bar, a heading's marks, a list's bullet or number, a checkbox. */
const LINE_START = /[ \t]*(?:>[ \t]?)*(?:#{1,6}[ \t]+|[-*+][ \t]+(?:\[[ xX]\][ \t]+)?|\d+[.)][ \t]+)?/y;

/**
 * `source` as its words are drawn, and where each character is in
 * `source`: without a link's brackets and address, the marks of emphasis
 * and code, a line's bullet or heading marks, and comments; white space,
 * line breaks too, as one space.
 */
export function plainOf(source: string): { text: string; at: number[] } {
  let text = "";
  const at: number[] = [];
  let i = 0;
  let lineStart = true;
  while (i < source.length) {
    if (lineStart) {
      LINE_START.lastIndex = i;
      i += LINE_START.exec(source)?.[0].length ?? 0;
      lineStart = false;
      continue;
    }
    const c = source[i];
    if (c === "\n" || c === "\r" || c === " " || c === "\t") {
      if (text && !text.endsWith(" ")) {
        text += " ";
        at.push(i);
      }
      lineStart = c === "\n";
      i++;
    } else if (source.startsWith("<!--", i)) {
      const end = source.indexOf("-->", i + 4);
      i = end < 0 ? source.length : end + 3;
    } else if (c === "\\" && i + 1 < source.length && /[!-/:-@[-`{-~]/.test(source[i + 1])) {
      text += source[i + 1];
      at.push(i + 1);
      i += 2;
    } else if (c === "]" && source[i + 1] === "(") {
      // A link's address, to its closing bracket; one in it stands for itself only in pairs.
      let depth = 0;
      let j = i + 1;
      for (; j < source.length && source[j] !== "\n"; j++) {
        if (source[j] === "(") depth++;
        else if (source[j] === ")" && --depth === 0) break;
      }
      i = source[j] === ")" ? j + 1 : i + 1;
    } else if (c === "*" || c === "_" || c === "`" || c === "~" || c === "[" || c === "]" || (c === "!" && source[i + 1] === "[")) {
      i++;
    } else {
      text += c;
      at.push(i);
      i++;
    }
  }
  if (text.endsWith(" ")) {
    text = text.slice(0, -1);
    at.pop();
  }
  return { text, at };
}

/** A character as a link holds it: letters and digits as they are (Korean stays readable), the rest as `%XX`. */
const held = (text: string) =>
  text.replace(/[^\p{L}\p{N}.!']/gu, (c) => {
    const coded = encodeURIComponent(c);
    return coded === c ? `%${c.charCodeAt(0).toString(16).toUpperCase().padStart(2, "0")}` : coded;
  });

/**
 * What a link to the passage `quote` (as written in the file) ends with,
 * after its anchor: `:~:text=first words,last words`, or the whole of a
 * short one. Empty for a quote with no words.
 */
export function passageMark(quote: string): string {
  const { text } = plainOf(quote);
  if (!text) return "";
  const words = text.split(" ");
  if (words.length <= WORDS * 2 && text.length <= CHARS * 2) return `${MARK}${held(text)}`;
  const start = words.slice(0, WORDS).join(" ").slice(0, CHARS).trim();
  const end = words.slice(-WORDS).join(" ").slice(-CHARS).trim();
  return `${MARK}${held(start)},${held(end)}`;
}

/** A markdown `link` (`[words](target)`) with the passage `quote` named at its target's end. */
export function withPassage(link: string, quote: string): string {
  const mark = passageMark(quote);
  if (!mark || !link.endsWith(")")) return link;
  const target = link.slice(link.lastIndexOf("](") + 2, -1);
  return `${link.slice(0, -1)}${target.includes("#") ? "" : "#"}${mark})`;
}

/**
 * A link's `target`, or its anchor alone, without the passage it names,
 * and the passage. Read before anything is decoded: a comma in the words
 * is written `%2C`, and the bare one parts the start from the end.
 */
export function splitPassage(target: string): { rest: string; passage: Passage | null } {
  const at = target.indexOf(MARK);
  if (at < 0) return { rest: target, passage: null };
  const rest = target.slice(0, at).replace(/#$/, "");
  const read = (part: string) => {
    try {
      return decodeURIComponent(part);
    } catch {
      return part;
    }
  };
  // The web's form also allows words before and after, `before-,start,end,-after`: not ours, and not needed to find it.
  const parts = target
    .slice(at + MARK.length)
    .split("&")[0]
    .split(",")
    .filter((p) => p && !p.endsWith("-") && !p.startsWith("-"))
    .map(read);
  if (parts.length === 0 || !parts[0].trim()) return { rest, passage: null };
  return { rest, passage: { start: parts[0], end: parts.length > 1 ? parts[parts.length - 1] : null } };
}

/** As compared: no case, each character still one. */
const folded = (text: string) => [...text].map((c) => (c.toLowerCase().length === c.length ? c.toLowerCase() : c)).join("");

/**
 * Where `passage` is in `source` (a note's document, an article's text):
 * the first place at or after `after` whose words start as it does, to
 * where its end's words close, else anywhere; `null` when its start is no
 * longer there.
 */
export function findPassage(source: string, passage: Passage, after = 0): { from: number; to: number } | null {
  const { text, at } = plainOf(source);
  const all = folded(text);
  const start = folded(plainOf(passage.start).text);
  if (!start) return null;
  const first = at.findIndex((pos) => pos >= after);
  let a = first < 0 ? -1 : all.indexOf(start, first);
  if (a < 0) a = all.indexOf(start);
  if (a < 0) return null;
  let b = a + start.length;
  const end = passage.end ? folded(plainOf(passage.end).text) : "";
  if (end) {
    const e = all.indexOf(end, b);
    if (e >= 0) b = e + end.length;
  }
  return { from: at[a], to: at[b - 1] + 1 };
}

/** The line (1-based) of the heading whose anchor is `section` in `text`, or `null`: a site's own anchor names none. */
export function sectionLine(text: string, section: string): number | null {
  const want = anchorOf(section);
  if (!want) return null;
  const lines = text.split(/\r?\n/);
  for (let n = 0; n < lines.length; n++) {
    const m = /^#{1,6}\s+(.+?)\s*#*\s*$/.exec(lines[n]);
    // A note's link takes its anchor from the heading as written, an article's from its words.
    if (m && (anchorOf(m[1]) === want || anchorOf(plain(m[1])) === want)) return n + 1;
  }
  return null;
}

/**
 * The line (1-based) a link lands on in `text`: where its `passage`
 * starts, looked for from its `section` down; without it, or with the
 * passage gone, the section's heading; `null` for neither (the top).
 */
export function landingLine(text: string, section: string | null | undefined, passage: Passage | null | undefined): number | null {
  const heading = section ? sectionLine(text, section) : null;
  const lineStart = (line: number) => {
    let pos = 0;
    for (let n = 1; n < line; n++) pos = text.indexOf("\n", pos) + 1;
    return pos;
  };
  const found = passage ? findPassage(text, passage, heading ? lineStart(heading) : 0) : null;
  if (!found) return heading;
  return text.slice(0, found.from).split("\n").length;
}
