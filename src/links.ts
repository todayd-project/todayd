import type { EditorState } from "@codemirror/state";
import { syntaxTree } from "@codemirror/language";
import { EditorView } from "@codemirror/view";
import { api, isApiError, type DayLink } from "./api";
import { journalFileOf, type JournalFile } from "./memory";
import { isPhone } from "./device";

// Opening links: Ctrl+click on a link, or "Open Link" in the right-click
// menu when the selection touches exactly one link. This file only finds
// links in the text. A link to a day of the journal (`2026-10-12.md#09:12`,
// read by Rust: daylinks.rs) opens that day in the app, and one to the
// agent's memory file (`memory/About%20me.md`) that file; any other goes to
// Rust, which opens web and mail links in the browser (links.rs) and
// refuses the rest.

type Found = { from: number; to: number; target: string };

/**
 * The links in `from`..`to`, from the markdown syntax tree: `[text](url)`,
 * `<url>` and bare URLs. Image links are left out (a click shows the image,
 * images.ts), and so are reference links, whose URL is elsewhere.
 */
function linksBetween(state: EditorState, from: number, to: number): Found[] {
  const found: Found[] = [];
  syntaxTree(state).iterate({
    from,
    to,
    enter: (n) => {
      if (n.name === "Image") return false;
      if (n.name === "Link" || n.name === "Autolink") {
        const url = n.node.getChild("URL");
        if (url) found.push({ from: n.from, to: n.to, target: state.sliceDoc(url.from, url.to) });
        return false;
      }
      // A bare URL (GFM): not one inside a link or image, which return above.
      if (n.name === "URL") found.push({ from: n.from, to: n.to, target: state.sliceDoc(n.from, n.to) });
    },
  });
  return found;
}

/**
 * The target of the one link the selection touches (a cursor touches the
 * link it is in or at the edge of), or `null` when it touches none or more
 * than one.
 */
export function selectedLink(state: EditorState): string | null {
  const links = new Map<number, Found>();
  for (const range of state.selection.ranges) {
    for (const link of linksBetween(state, range.from, range.to)) {
      const touches = range.empty ? link.from <= range.head && range.head <= link.to : link.to > range.from && link.from < range.to;
      if (touches) links.set(link.from, link);
    }
  }
  return links.size === 1 ? [...links.values()][0].target : null;
}

/**
 * Opens a link's target: a day of the journal or a memory file in the
 * app, anything else in the browser. `inNotes`: the text is a file of
 * `notes/`, whose bare `X.md` links are the files beside it. `oneDown`: the text is in a folder of
 * the journal (a reminder list in `reminders/`, a memory file in
 * `memory/`), so its links to days start with `../`.
 */
export async function openTarget(target: string, onDayLink: (link: DayLink) => void, oneDown = false, onFile?: (file: JournalFile) => void, inNotes = false) {
  const file = journalFileOf(target, inNotes);
  if (file && onFile) return onFile(file);
  const link = await api.dayLink(oneDown && target.startsWith("../") ? target.slice(3) : target);
  if (link) onDayLink(link);
  else await api.openLink(target);
}

/** The link at `pos`, if any. */
export function linkAt(state: EditorState, pos: number): Found | undefined {
  return linksBetween(state, pos, pos).find((l) => l.from <= pos && pos < l.to);
}

/**
 * How far outside a link's drawn words a click still counts as on them, in
 * CSS pixels: a pointer's 3, a finger's 8, which also takes in the gap
 * between two lines of text (the developer, from the phone, 2026-12-11: a
 * tap that missed the link by a little put the cursor in it, and its line
 * turned into the link as written, the address and all).
 */
const LINK_SLACK = isPhone ? 8 : 3;

const near = (r: { left: number; right: number; top: number; bottom: number }, x: number, y: number) =>
  x >= r.left - LINK_SLACK && x <= r.right + LINK_SLACK && y >= r.top - LINK_SLACK && y <= r.bottom + LINK_SLACK;

/**
 * Whether the point is on the link's words as drawn. `posAtCoords` gives the
 * nearest place in the text, not what is under the pointer: the empty rest
 * of a line that ends with `[words](url)` is nearest to the hidden `](url)`,
 * inside the link, and so is the margin before a line that starts with one.
 * A tap there, meant to write on at the line's end, opened the link (the
 * developer, from the phone, 2026-12-09). On a phone the kind icon after
 * the words (markup.ts) counts as the link's: it takes no tap itself there,
 * and it is what a finger aims at ("to click the link icon correctly … I
 * often end up tapping the text area", 2026-12-11).
 */
export function drawnAt(view: EditorView, link: { from: number; to: number }, x: number, y: number): boolean {
  const from = view.domAtPos(link.from);
  const to = view.domAtPos(link.to);
  const range = document.createRange();
  range.setStart(from.node, from.offset);
  range.setEnd(to.node, to.offset);
  for (const r of range.getClientRects()) {
    if (r.width > 0 && near(r, x, y)) return true;
  }
  if (!isPhone) return false;
  for (const icon of view.contentDOM.querySelectorAll(".cm-link-kind")) {
    try {
      if (view.posAtDOM(icon) === link.to && near(icon.getBoundingClientRect(), x, y)) return true;
    } catch {
      // Not in the text any more.
    }
  }
  return false;
}

/**
 * Whether a click on a link opens it rather than placing the cursor: with
 * Ctrl (Cmd on a Mac); always in text that can't be edited (`readOnly`,
 * an agent's post: the developer, 2026-11-06); on a phone, which has no
 * Ctrl, with a tap while reading.
 */
export function clickOpens(click: { ctrl: boolean; readOnly: boolean; phoneReading: boolean }): boolean {
  return click.ctrl || click.readOnly || click.phoneReading;
}

/**
 * Whether a click comes while reading, so a plain one opens a link: on a
 * phone, or in a text mostly read (`readsFirst`), while the editor hasn't
 * the cursor.
 */
export function reading(phone: boolean, readsFirst: boolean, focused: boolean): boolean {
  return (phone || readsFirst) && !focused;
}

/**
 * Clicks on links (`clickOpens`), and the pointer as a hand over a link a
 * click would open. `readOnlyAt` says where the text can't be edited.
 * `readsFirst`: a text mostly read (a note's document beside its chat), where
 * a plain click opens a link while the editor hasn't the cursor, as a tap
 * does on a phone (the developer, 2026-11-07: the links in a note's
 * document didn't open with a click); once editing, Ctrl+click.
 */
export function linkClicks(
  onError: (message: string) => void,
  onDayLink: (link: DayLink) => void,
  oneDown = false,
  onFile?: (file: JournalFile) => void,
  readOnlyAt: (state: EditorState, pos: number) => boolean = () => false,
  readsFirst = false,
  inNotes = false,
) {
  // The last pointer position, so pressing Ctrl over a link shows the hand.
  let last: { x: number; y: number } | null = null;
  const opensAt = (view: EditorView, x: number, y: number, ctrl: boolean): Found | undefined => {
    const pos = view.posAtCoords({ x, y });
    if (pos === null) return undefined;
    // On the icon after a link, the nearest place is the link's end, just outside it.
    const link = linkAt(view.state, pos) ?? (pos > 0 ? linkAt(view.state, pos - 1) : undefined);
    if (!link || !drawnAt(view, link, x, y) || !clickOpens({ ctrl, readOnly: readOnlyAt(view.state, pos), phoneReading: reading(isPhone, readsFirst, view.hasFocus) })) return undefined;
    return link;
  };
  const pointer = (view: EditorView, ctrl: boolean) => {
    const hand = last !== null && opensAt(view, last.x, last.y, ctrl) !== undefined;
    view.contentDOM.style.cursor = hand ? "pointer" : "";
  };
  return EditorView.domEventHandlers({
    mousedown(event, view) {
      if (event.button !== 0) return false;
      const link = opensAt(view, event.clientX, event.clientY, event.ctrlKey || event.metaKey);
      if (!link) return false;
      event.preventDefault();
      openTarget(link.target, onDayLink, oneDown, onFile, inNotes).catch((e) => onError(isApiError(e) ? e.message : String(e)));
      return true;
    },
    mousemove(event, view) {
      last = { x: event.clientX, y: event.clientY };
      pointer(view, event.ctrlKey || event.metaKey);
      return false;
    },
    mouseleave(_event, view) {
      last = null;
      view.contentDOM.style.cursor = "";
      return false;
    },
    keydown(event, view) {
      if (event.key === "Control" || event.key === "Meta") pointer(view, true);
      return false;
    },
    keyup(event, view) {
      if (event.key === "Control" || event.key === "Meta") pointer(view, false);
      return false;
    },
  });
}
