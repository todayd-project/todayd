import { type EditorState, type Range, StateEffect, StateField, type Text } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate, WidgetType } from "@codemirror/view";
import { api, isApiError } from "./api";
import { ask } from "./dialog";
import { t } from "./i18n";
import { agentTextRanges, answeredTextRanges } from "./entries";
import { onPress } from "./images";
import { frozenAt } from "./pastday";

// Files for the agent (docs/epics/done/uploads.md, UP-1): a file that isn't a
// photo is kept on the pod, never in the journal, and the day names it in
// one line, `[keep.zip](upload:7f3a9c21) <!-- 48 MB -->`. Here that line is
// drawn as a chip: a paperclip, the file's name and its size. There is no
// way to open it: the file is the agent's to work on. The link and its
// comment are one unit the cursor steps over, as an image's link is. The
// chip's trash button takes the line out and deletes the file on the pod,
// after asking. A file the pod no longer keeps (30 days) is drawn muted and
// says so.

/** `[name](upload:id)`, with the ` <!-- size -->` right after it. */
const UPLOAD_LINK = /\[([^\]\n]*)\]\(upload:([0-9a-f]{8,32})\)( *<!-- ([^>\n]*?) -->)?/g;

export type UploadLink = {
  /** The line. */
  from: number;
  to: number;
  /** The link with its comment. */
  linkFrom: number;
  linkTo: number;
  id: string;
  name: string;
  /** As the comment says it: `48 MB`. */
  size: string;
};

export function uploadLinks(doc: Text): UploadLink[] {
  const links: UploadLink[] = [];
  for (let n = 1; n <= doc.lines; n++) {
    const line = doc.line(n);
    // Cheap test first; most lines are prose.
    if (!line.text.includes("](upload:")) continue;
    for (const m of line.text.matchAll(UPLOAD_LINK)) {
      const linkFrom = line.from + m.index;
      links.push({ from: line.from, to: line.to, linkFrom, linkTo: linkFrom + m[0].length, id: m[2], name: m[1], size: m[4] ?? "" });
    }
  }
  return links;
}

/** Lucide's paperclip and trash icons, drawn in the text's colour. */
const SVG = '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">';
const PAPERCLIP = `${SVG}<path d="m16 6-8.414 8.586a2 2 0 0 0 2.829 2.829l8.414-8.586a4 4 0 1 0-5.657-5.657l-8.379 8.551a6 6 0 1 0 8.485 8.485l8.379-8.551"/></svg>`;
const TRASH = `${SVG}<path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/></svg>`;

class UploadWidget extends WidgetType {
  constructor(
    readonly id: string,
    readonly name: string,
    readonly size: string,
    readonly gone: boolean,
    /** The link's start as the widget was built: whether the day lets it be removed there. */
    readonly at: number,
  ) {
    super();
  }

  eq(other: UploadWidget) {
    return this.id === other.id && this.name === other.name && this.size === other.size && this.gone === other.gone;
  }

  toDOM(view: EditorView) {
    const el = document.createElement("span");
    el.className = this.gone ? "cm-upload cm-upload-gone" : "cm-upload";
    el.title = this.gone ? t("{name}: no longer kept on the pod", { name: this.name }) : t("{name}: a file for the agent, kept on the pod", { name: this.name });
    el.insertAdjacentHTML("beforeend", PAPERCLIP);
    const name = el.appendChild(document.createElement("span"));
    name.className = "cm-upload-name";
    name.textContent = this.name;
    const note = this.gone ? t("gone") : this.size;
    if (note) {
      const size = el.appendChild(document.createElement("span"));
      size.className = "cm-upload-size";
      size.textContent = note;
    }
    // A press on the chip does nothing, and doesn't move the cursor into it.
    onPress(el, (target) => {
      if (target instanceof Element && target.closest(".cm-upload-remove")) void confirmRemove(view, this);
    });
    // No trash in a past day's frozen text (PD-1), or on a read-only day;
    // nor on a file already gone whose line stays (a post the agent answered).
    const at = Math.min(this.at, view.state.doc.length);
    if (!view.state.readOnly && !frozenAt(view.state, at) && !(this.gone && held(view.state, at))) {
      const remove = el.appendChild(document.createElement("button"));
      remove.className = "cm-upload-remove";
      remove.title = this.gone ? t("Remove this line") : t("Remove the file: it is deleted from the pod");
      remove.setAttribute("aria-label", t("Remove file"));
      remove.innerHTML = TRASH;
    }
    return el;
  }

  ignoreEvent() {
    return true;
  }
}

/**
 * Whether the text at `pos` can't be changed by me: a post the agent
 * answered, or the agent's own (entries.ts). A file named there keeps its
 * line: the answer was to it. False in an editor without posts.
 */
function held(state: EditorState, pos: number): boolean {
  try {
    return [...answeredTextRanges(state), ...agentTextRanges(state)].some((r) => r.from <= pos && pos <= r.to);
  } catch {
    return false;
  }
}

/** Sets which uploads the pod no longer keeps, after asking it. */
const setGone = StateEffect.define<Set<string>>();

type Uploads = { links: UploadLink[]; gone: Set<string>; decorations: DecorationSet };

function build(links: UploadLink[], gone: Set<string>): Uploads {
  const ranges: Range<Decoration>[] = links.map((link) =>
    Decoration.replace({ widget: new UploadWidget(link.id, link.name, link.size, gone.has(link.id), link.linkFrom) }).range(link.linkFrom, link.linkTo),
  );
  return { links, gone, decorations: Decoration.set(ranges, true) };
}

const uploadsField = StateField.define<Uploads>({
  create: (state) => build(uploadLinks(state.doc), new Set()),
  update: (value, tr) => {
    const effect = tr.effects.find((e) => e.is(setGone));
    if (tr.docChanged) return build(uploadLinks(tr.state.doc), effect ? effect.value : value.gone);
    return effect ? build(value.links, effect.value) : value;
  },
  provide: (field) => [
    EditorView.decorations.from(field, (value) => value.decorations),
    EditorView.atomicRanges.from(field, (value) => () => value.decorations),
  ],
});

// Asks the pod which uploads it keeps: when the day opens, when the day's
// uploads change, and when the window gets the focus back. Without an
// answer (no pod, offline) nothing is said to be gone.
const kept = ViewPlugin.fromClass(
  class {
    timer: number | undefined;
    checked: string | null = null;
    onFocus = () => {
      this.checked = null;
      this.schedule(0);
    };

    constructor(readonly view: EditorView) {
      this.schedule(0);
      window.addEventListener("focus", this.onFocus);
    }

    update(update: ViewUpdate) {
      if (update.docChanged) this.schedule(400);
    }

    schedule(ms: number) {
      clearTimeout(this.timer);
      this.timer = window.setTimeout(() => void this.check(), ms);
    }

    async check() {
      const ids = [...new Set(this.view.state.field(uploadsField).links.map((l) => l.id))];
      const key = ids.join("\n");
      if (key === this.checked || ids.length === 0) return;
      let there: string[];
      try {
        there = await api.uploadIds();
      } catch {
        return;
      }
      this.checked = key;
      this.view.dispatch({ effects: setGone.of(new Set(ids.filter((id) => !there.includes(id)))) });
    }

    destroy() {
      clearTimeout(this.timer);
      window.removeEventListener("focus", this.onFocus);
    }
  },
);

/**
 * The trash button: asks, deletes the file on the pod, then takes the line
 * out. If the pod can't be reached it says why, and the line stays unless
 * I take it out anyway: the pod then deletes the file when its 30 days end.
 */
async function confirmRemove(view: EditorView, upload: UploadWidget) {
  if (view.state.readOnly) return;
  const stays = held(view.state, Math.min(upload.at, view.state.doc.length));
  const message = upload.gone
    ? t("\"{name}\" is no longer kept on the pod. Its line goes out of the note.", { name: upload.name })
    : stays
      ? t("\"{name}\" is deleted from the pod, and the agent can no longer use it. Its line stays in the thread, marked gone: the agent answered it.", { name: upload.name })
      : t("\"{name}\" goes out of the note and is deleted from the pod. The agent can no longer use it.", { name: upload.name });
  if (!(await ask({ title: t("Remove this file?"), message, ok: t("Remove"), cancel: t("Keep it") }))) return;
  if (!upload.gone) {
    try {
      await api.removeUpload(upload.id);
    } catch (e) {
      // The pod keeps it 30 days at most, so the line may go without it.
      const why = isApiError(e) ? e.message : String(e);
      const anyway = await ask({ title: t("The file couldn't be deleted from the pod"), message: t("{why} Without its line, the pod still deletes it 30 days after it was added.", { why }), ok: t("Take the line out"), cancel: t("Keep the line") });
      if (!anyway) return;
    }
  }
  // Found again by its id: the chip may have been drawn anew meanwhile
  // (the window's focus coming back from the question asks the pod which
  // files it keeps), and `el` is then no longer in the page.
  const link = view.state.field(uploadsField).links.find((l) => l.id === upload.id);
  const before = view.state.doc;
  if (link) removeUploadLink(view, link.linkFrom);
  // Its line couldn't go (a post the agent answered is read-only): the chip
  // says the file is gone at once, not at the next look at the pod.
  if (view.state.doc === before && !upload.gone) {
    const gone = new Set(view.state.field(uploadsField).gone);
    gone.add(upload.id);
    view.dispatch({ effects: setGone.of(gone) });
  }
}

/**
 * Takes the upload's link at `pos` out of the note, with its comment, and
 * its line when nothing else is on it. A user edit, so it stamps the entry.
 */
export function removeUploadLink(view: Pick<EditorView, "state" | "dispatch">, pos: number): boolean {
  const { state } = view;
  const link = state.field(uploadsField).links.find((l) => pos >= l.linkFrom && pos <= l.linkTo);
  if (!link || state.readOnly) return false;
  let from = link.linkFrom;
  let to = link.linkTo;
  const rest = state.sliceDoc(link.from, from) + state.sliceDoc(to, link.to);
  if (rest.trim() === "") {
    // The whole line, with the line break before it (or after it, on the first line).
    from = link.from > 0 ? link.from - 1 : link.from;
    to = link.from > 0 || link.to === state.doc.length ? link.to : link.to + 1;
  } else if (state.sliceDoc(to, to + 1) === " ") {
    to += 1;
  }
  view.dispatch({ changes: { from, to }, selection: { anchor: from }, userEvent: "delete" });
  return true;
}

export const uploads = [uploadsField, kept];
