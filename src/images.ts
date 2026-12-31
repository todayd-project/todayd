import { EditorState, Facet, type Range, StateEffect, StateField, type Text, Transaction } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate, WidgetType } from "@codemirror/view";
import { convertFileSrc } from "@tauri-apps/api/core";
import type { RefObject } from "react";
import { api, isApiError, type Added } from "./api";
import { ask } from "./dialog";
import { holdStarted, inAgentText, notDrawn, notDrawnDeps, parseMarker, postAt, startEntryForInsert } from "./entries";
import { frozenAt } from "./pastday";
import { viewImage } from "./viewer";
import { t } from "./i18n";

// Image links: a markdown image link (`![alt](path)`) to a file in the
// journal, anywhere in a line and any number per line, is drawn as its name
// on every line, the cursor's included: the path is never
// shown, so it can't be half deleted. The link and its comment are one unit
// that the cursor steps over. Clicking the name shows the image under its
// line (several in link order), and clicking again hides it; a click on a
// shown image shows it whole, over the window (viewer.ts); the trash button
// on it takes the link out (the file stays). Whether it is shown is kept in the note itself,
// as a `<!-- shown -->` comment right after the link, so it survives a
// restart and other markdown apps ignore it.
//
// Images come from Rust over the `journal://` URL scheme (`serve_image` in
// lib.rs), which serves only files inside the open journal. A link whose file
// is missing gets a warning after it. Links to web URLs (anything with a
// scheme, such as `https:`) stay plain text.

const SHOWN = "<!-- shown -->";

/**
 * An image link (alt text, then the destination in `<...>` or bare, then an
 * optional title), with the ` <!-- shown -->` right after it if shown.
 * A bare destination ends at a space or a tab, as CommonMark has it, not at
 * any space Unicode knows (`\s`): a Mac's screenshot is named with a narrow
 * no-break space before its AM or PM, and its link was left as text (the
 * developer, 2026-12-11).
 */
const IMAGE_LINK =
  /(!\[([^\]\n]*)\]\(\s*(?:<([^>\n]*)>|([^ \t\n\r()<>]+))(?:\s+(?:"[^"\n]*"|'[^'\n]*'))?\s*\))( *<!-- shown -->)?/g;

/** `https:`, `data:`, `file:` and the like; also a Windows drive (`C:`), which is fine to leave as text. */
const HAS_SCHEME = /^[a-z][a-z0-9+.-]*:/i;

type ImageLink = {
  /** The line. */
  from: number;
  to: number;
  /** The `![alt](path)` part. */
  linkFrom: number;
  alt: string;
  linkTo: number;
  /** The ` <!-- shown -->` part, with the space before it, when the image is shown. */
  shown: { from: number; to: number } | null;
  /** Relative to the journal root, percent-decoded. */
  path: string;
};

/**
 * The folder of the file the editor holds, from the journal's root: `notes/`
 * for a note's document, empty for a day. Set by the editor.
 */
export const imageDir = Facet.define<string, string>({ combine: (values) => values[0] ?? "" });

/**
 * A link's destination as a path from the journal's root. One relative to
 * the file's folder (`../attachments/…` in a note) climbs out of it; one
 * without (`attachments/…`, as a day writes it, and as merges copied it into
 * notes until 2026-11-19) is taken from the root, as it always was.
 */
function fromRoot(destination: string, dir: string): string {
  if (!dir || !destination.startsWith("../")) return destination.replace(/^\.\//, "");
  const parts = dir.split("/").filter(Boolean);
  let rest = destination;
  while (rest.startsWith("../") && parts.length > 0) {
    parts.pop();
    rest = rest.slice(3);
  }
  return [...parts, rest].join("/");
}

/**
 * A link as Rust writes it, from the journal's root (`attachments/…`), made
 * relative to the folder of the file it goes into: `../attachments/…` in a
 * note, so other markdown apps find the image too. Anything else as it is.
 */
export function fromFolder(markdown: string, dir: string): string {
  const up = dir.split("/").filter(Boolean).length;
  return up === 0 ? markdown : markdown.replace(/\]\((<?)attachments\//, `]($1${"../".repeat(up)}attachments/`);
}

function imageLinks(doc: Text, dir = ""): ImageLink[] {
  const links: ImageLink[] = [];
  for (let n = 1; n <= doc.lines; n++) {
    const line = doc.line(n);
    // Cheap test first; most lines are prose.
    if (!line.text.includes("![")) continue;
    for (const m of line.text.matchAll(IMAGE_LINK)) {
      const destination = m[3] ?? m[4];
      if (HAS_SCHEME.test(destination)) continue;
      const linkFrom = line.from + m.index;
      const linkTo = linkFrom + m[1].length;
      links.push({
        from: line.from,
        to: line.to,
        linkFrom,
        linkTo,
        alt: m[2],
        shown: m[5] ? { from: linkTo, to: linkTo + m[5].length } : null,
        path: fromRoot(decodePath(destination), dir),
      });
    }
  }
  return links;
}

/** Link destinations are percent-encoded (`my%20photo.png`); a stray `%` is taken as written. */
function decodePath(destination: string): string {
  try {
    return decodeURIComponent(destination);
  } catch {
    return destination;
  }
}

/** The shown images of one line, under it, in link order. */
/** A shown image under its line: its path and the name its link is drawn as. */
type Shown = { path: string; name: string };

/** Lucide's trash icon, drawn in the button's colour. */
const TRASH =
  '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' +
  '<path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/>' +
  '<line x1="10" x2="10" y1="11" y2="17"/><line x1="14" x2="14" y1="11" y2="17"/></svg>';

/**
 * The shown images of a line, each with a trash button on its top-right
 * corner that takes its link out of the note, after asking. Beside the
 * link's name, an × caught taps meant to show or hide the image; an × on
 * the image read as closing it, as in other apps (the developer's
 * findings, 2026-11-05). A hidden image is removed by showing it first.
 */
class ImagesWidget extends WidgetType {
  readonly images: Shown[];
  /** The end of the line the images are under, as the widget was built: whether the day lets them be removed there. */
  readonly at: number;

  constructor(images: Shown[], at: number) {
    super();
    this.images = images;
    this.at = at;
  }

  // Same pictures: CodeMirror keeps the existing DOM instead of reloading them.
  eq(other: ImagesWidget) {
    return this.images.map((i) => `${i.path}\t${i.name}`).join("\n") === other.images.map((i) => `${i.path}\t${i.name}`).join("\n");
  }

  toDOM(view: EditorView) {
    const el = document.createElement("div");
    el.className = "cm-image";
    // An agent's picture, one it took from the web with its answer, is
    // drawn small and inside its post: it illustrates the words, and at
    // the page's width it took the answer's place (the developer,
    // 2026-11-28). A click still shows it whole. My photos stay large.
    const line = view.state.doc.lineAt(Math.min(this.at, view.state.doc.length));
    // In a reply, mine too, it is set inside the thread's line, as the
    // reply's text is: at the page's margin it stood out of its thread
    // (the developer's screenshot, 2026-12-13).
    if (inAgentText(view.state, line.from)) el.classList.add("cm-image-agent");
    if (postAt(view.state, line.from)?.marker.kind === "reply") el.classList.add("cm-image-reply");
    this.images.forEach(({ path, name }, i) => {
      const item = el.appendChild(document.createElement("span"));
      item.className = "cm-image-item";
      const img = item.appendChild(document.createElement("img"));
      img.src = convertFileSrc(path, "journal");
      img.draggable = false;
      // The height is only known once the image has loaded; tell CodeMirror
      // to measure again so the lines below are placed right.
      img.onload = () => view.requestMeasure();
      // It exists (checked in Rust) but can't be drawn, e.g. a broken file.
      img.onerror = () => {
        img.replaceWith(warning(t("Image could not be shown")));
        view.requestMeasure();
      };
      // A press shows it whole, over the window (viewer.ts); on a read-only day too.
      img.title = t("Click to see it whole");
      onPress(img, () => viewImage(img.src));
      // No trash in a past day's frozen text (past-days epic, PD-1); its addendum has one.
      if (view.state.readOnly || frozenAt(view.state, Math.min(this.at, view.state.doc.length))) return;
      const remove = item.appendChild(document.createElement("button"));
      remove.className = "cm-image-remove";
      remove.title = t("Remove the image from the note (its file stays)");
      remove.setAttribute("aria-label", t("Remove image"));
      remove.innerHTML = TRASH;
      // Which of the line's links this is: the nth shown one with its path.
      const nth = this.images.slice(0, i).filter((other) => other.path === path).length;
      onPress(remove, () => void confirmRemove(view, el, name, (line) => shownLinks(view.state, line).filter((l) => l.path === path)[nth]));
    });
    return el;
  }

  // Clicks on the image don't move the cursor.
  ignoreEvent() {
    return true;
  }
}

function warning(text: string): HTMLElement {
  const el = document.createElement("span");
  el.className = "cm-image-warning";
  el.textContent = `⚠ ${text}`;
  return el;
}

/**
 * Calls `press` for a click or a phone's tap on `el`, as the checkbox does
 * (markup.ts): `preventDefault` keeps the editor from moving the cursor,
 * and on a phone in reading mode from opening the keyboard. A phone's tap
 * is taken at `touchend`: cancelling it there stops Android from making the
 * tap a selection of the whole name, after which taps went to the selection.
 * A touch that moved is a scroll.
 */
export function onPress(el: HTMLElement, press: (target: EventTarget | null) => void) {
  el.addEventListener("mousedown", (e) => {
    e.preventDefault();
    if (e.button === 0) press(e.target);
  });
  let touch: { x: number; y: number } | null = null;
  el.addEventListener(
    "touchstart",
    (e) => (touch = e.touches.length === 1 ? { x: e.touches[0].clientX, y: e.touches[0].clientY } : null),
    { passive: true },
  );
  el.addEventListener("touchend", (e) => {
    const end = e.changedTouches[0];
    const tap = touch && end && Math.hypot(end.clientX - touch.x, end.clientY - touch.y) < 10;
    touch = null;
    if (!tap || !e.cancelable) return;
    e.preventDefault();
    press(e.target);
  });
  el.addEventListener("click", (e) => e.preventDefault());
}

/**
 * An image link drawn as its name (the alt text, else the file's name), in
 * place of `![alt](path)` and its comment; a press shows or hides the image.
 * The name stays on one line, cut short with "…" (Editor.tsx): a name that
 * wrapped made Android draw the caret after it at the wrap, mid-name.
 */
class ImageLinkWidget extends WidgetType {
  constructor(
    readonly name: string,
    readonly shown: boolean,
  ) {
    super();
  }

  eq(other: ImageLinkWidget) {
    return this.name === other.name && this.shown === other.shown;
  }

  toDOM(view: EditorView) {
    const el = document.createElement("span");
    el.className = "cm-image-link";
    el.title = this.shown ? t("{name}: click to hide the image", { name: this.name }) : t("{name}: click to show the image", { name: this.name });
    const name = el.appendChild(document.createElement("span"));
    name.className = "cm-image-name";
    name.textContent = this.name;
    onPress(el, () => toggle(view, view.posAtDOM(el)));
    return el;
  }

  ignoreEvent() {
    return true;
  }
}

/** The name an image link is drawn as: its alt text, else the file's name. */
function linkName(link: ImageLink): string {
  return link.alt.trim() || link.path.slice(link.path.lastIndexOf("/") + 1);
}

/**
 * After a missing image's link: not found, or, while the journal's photos
 * are still coming from the pod (a journal just ticked, PJ-9), that it is
 * on its way, quieter.
 */
class MissingWidget extends WidgetType {
  constructor(readonly coming: boolean) {
    super();
  }

  eq(other: MissingWidget) {
    return other.coming === this.coming;
  }

  toDOM() {
    if (!this.coming) return warning(t("Image not found"));
    const el = document.createElement("span");
    el.className = "cm-image-coming text-muted";
    el.textContent = t("Still coming from the pod");
    return el;
  }
}

/** Sets which image paths have no file, after a check in Rust, and whether they are still coming. */
const setMissing = StateEffect.define<{ missing: Set<string>; coming: boolean }>();

type Images = {
  links: ImageLink[];
  missing: Set<string>;
  coming: boolean;
  decorations: DecorationSet;
  /** The links drawn as names, comments included, which the cursor steps over. */
  hidden: DecorationSet;
};

const missingWidget = Decoration.widget({ widget: new MissingWidget(false), side: 1 });
const comingWidget = Decoration.widget({ widget: new MissingWidget(true), side: 1 });

function build(links: ImageLink[], missing: Set<string>, coming = false): Images {
  const ranges: Range<Decoration>[] = [];
  const hidden: Range<Decoration>[] = [];
  // Shown images to draw under each line, keyed by the line's end.
  const underLine = new Map<number, Shown[]>();
  for (const link of links) {
    const end = link.shown ? link.shown.to : link.linkTo;
    hidden.push(Decoration.replace({ widget: new ImageLinkWidget(linkName(link), !!link.shown) }).range(link.linkFrom, end));
    if (missing.has(link.path)) {
      ranges.push((coming ? comingWidget : missingWidget).range(end));
    } else if (link.shown) {
      underLine.set(link.to, [...(underLine.get(link.to) ?? []), { path: link.path, name: linkName(link) }]);
    }
  }
  for (const [lineEnd, images] of underLine) {
    ranges.push(Decoration.widget({ widget: new ImagesWidget(images, lineEnd), block: true, side: 1 }).range(lineEnd));
  }
  return { links, missing, coming, decorations: Decoration.set(ranges, true), hidden: Decoration.set(hidden, true) };
}

// The image under a line is a block widget, which changes the layout, so the
// decorations come from a StateField (as the entry headers in entries.ts do).
const imagesField = StateField.define<Images>({
  create: (state) => build(imageLinks(state.doc, state.facet(imageDir)), new Set()),
  update: (value, tr) => {
    const effect = tr.effects.find((e) => e.is(setMissing));
    const found = effect ? effect.value : { missing: value.missing, coming: value.coming };
    if (tr.docChanged) return build(imageLinks(tr.state.doc, tr.state.facet(imageDir)), found.missing, found.coming);
    return effect ? build(value.links, found.missing, found.coming) : value;
  },
  provide: (field) => [
    // Nothing under a line that isn't drawn (`notDrawn`): at the end of a folded thread, its picture stayed.
    EditorView.decorations.compute([field, ...notDrawnDeps], (state) => {
      const hidden = notDrawn(state);
      const { decorations } = state.field(field);
      return hidden.length === 0 ? decorations : decorations.update({ filter: (pos) => !hidden.some((r) => r.from < pos && pos <= r.to) });
    }),
    EditorView.decorations.from(field, (value) => value.hidden),
    EditorView.atomicRanges.from(field, (value) => () => value.hidden),
  ],
});

// Asks Rust which linked images exist: when the day opens, shortly after the
// text stops changing, and when the window gets the focus back (a file may
// have been added or removed outside the app).
const existence = ViewPlugin.fromClass(
  class {
    timer: number | undefined;
    checked = "";
    onFocus = () => {
      this.checked = "";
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
      const paths = [...new Set(this.view.state.field(imagesField).links.map((l) => l.path))];
      const key = paths.join("\n");
      if (key === this.checked) return;
      let exists: boolean[];
      try {
        exists = await api.imagesExist(paths);
      } catch {
        return;
      }
      this.checked = key;
      const missing = new Set(paths.filter((_, i) => !exists[i]));
      // Photos still coming (a journal just ticked): said so, and looked for again shortly.
      const coming = missing.size > 0 && (await Promise.resolve().then(api.podBusy).catch(() => false));
      if (coming) {
        this.checked = "";
        this.schedule(5000);
      }
      this.view.dispatch({ effects: setMissing.of({ missing, coming }) });
    }

    destroy() {
      clearTimeout(this.timer);
      window.removeEventListener("focus", this.onFocus);
    }
  },
);

/**
 * Shows or hides the image of the link at `pos` by adding or removing its
 * `<!-- shown -->` comment. An ordinary undoable change that autosave
 * writes, but not an edit of the entry's text: it carries no user event, so
 * it doesn't stamp the entry as edited.
 */
function toggle(view: EditorView, pos: number): boolean {
  const link = view.state.field(imagesField).links.find((l) => pos >= l.linkFrom && pos <= l.linkTo);
  if (!link || view.state.readOnly) return false;
  const changes = link.shown
    ? { from: link.shown.from, to: link.shown.to }
    : { from: link.linkTo, insert: ` ${SHOWN}` };
  view.dispatch({ changes });
  return true;
}

/** The shown links of the line ending at, or holding, `pos`, in order. */
function shownLinks(state: EditorState, pos: number): ImageLink[] {
  const line = state.doc.lineAt(pos);
  return state.field(imagesField).links.filter((l) => l.from === line.from && l.shown);
}

/**
 * The trash button: asks first, since a slip of the finger takes the photo out of the
 * entry (the developer's finding, 2026-11-04). The link is found again after
 * the answer, where it is then, from the images' widget (`el`), whose
 * position is its line's end.
 */
async function confirmRemove(view: EditorView, el: HTMLElement, name: string, find: (line: number) => ImageLink | undefined) {
  const sure = await ask({ title: t("Remove this image?"), message: t(`"{name}" goes out of the note. Its file stays in the journal's attachments.`, { name }), ok: t("Remove"), cancel: t("Keep it") });
  if (!sure || !el.isConnected) return;
  const link = find(view.posAtDOM(el));
  if (link) removeImage(view, link.linkFrom);
}

/**
 * Takes the image link at `pos` out of the note, with its comment, and its
 * line when nothing else is on it. The file stays in `attachments/`: removing
 * a link never deletes a file. A user edit, so it stamps the entry as edited.
 */
export function removeImage(view: Pick<EditorView, "state" | "dispatch">, pos: number): boolean {
  const { state } = view;
  const link = state.field(imagesField).links.find((l) => pos >= l.linkFrom && pos <= l.linkTo);
  if (!link || state.readOnly) return false;
  let from = link.linkFrom;
  let to = link.shown ? link.shown.to : link.linkTo;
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

// Text typed right after a shown image's link goes after its hidden
// `<!-- shown -->`, so the comment stays attached to the link.
const keepShownAttached = EditorState.transactionFilter.of((tr) => {
  if (!tr.docChanged || !tr.isUserEvent("input")) return tr;
  const changes: { from: number; to: number; text: string }[] = [];
  tr.changes.iterChanges((from, to, _fromB, _toB, inserted) => changes.push({ from, to, text: inserted.toString() }));
  if (changes.length !== 1 || changes[0].from !== changes[0].to) return tr;
  const { from, text } = changes[0];
  const link = tr.startState.field(imagesField).links.find((l) => l.shown && l.linkTo === from);
  if (!link?.shown) return tr;
  const at = link.shown.to;
  return {
    changes: { from: at, insert: text },
    selection: { anchor: at + text.length },
    scrollIntoView: true,
    userEvent: tr.annotation(Transaction.userEvent),
  };
});

export const images = [imagesField, existence, keepShownAttached];

/**
 * Adds image links (from `add_image_file`) at the cursor, one per line, and
 * puts the cursor after the last. They go on the cursor's line if it is
 * blank, otherwise on new lines under it. On today, a new entry starts first
 * when typing there would (`startEntryForInsert`). New images start
 * hidden: the link shows, and clicking it shows the image. Returns false on
 * a read-only day.
 */
export function insertImageLinks(view: EditorView, links: string[]): boolean {
  if (view.state.readOnly || frozenAt(view.state, view.state.selection.main.head)) return false;
  if (links.length === 0) return true;
  startEntryForInsert(view);
  const { doc, selection } = view.state;
  const line = doc.lineAt(selection.main.head);
  const dir = view.state.facet(imageDir);
  const text = links.map((link) => fromFolder(link, dir)).join("\n");
  const blank = line.text.trim() === "";
  const marker = !blank && parseMarker(line.text) !== null;
  const changes = blank
    ? { from: line.from, to: line.to, insert: text }
    : marker && line.to < doc.length
      ? // On an entry header: the links start the entry's text.
        { from: line.to + 1, insert: text + "\n" }
      : { from: line.to, insert: "\n" + text };
  view.dispatch({
    changes,
    selection: { anchor: (blank ? line.from : line.to + 1) + text.length },
    scrollIntoView: true,
    // A user edit, so the entry is stamped as edited like typing would. The
    // one exception is a header on the last line, where the marker guard
    // (entries.ts) would move the text: that entry is empty, so there is
    // nothing to stamp.
    userEvent: marker && line.to === doc.length ? undefined : "input.drop",
  });
  return true;
}

export const IMAGE_TYPES = t("only PNG, JPEG, GIF, WebP and SVG images can be added");
export const READ_ONLY_IMAGES = t("This day is read-only, so images can't be added to it.");

/**
 * Adds the images that `adding` (a drop, the file dialog) kept: their links
 * go in at the cursor of the editor in `viewRef`, and files that weren't
 * added are named through `onError`. Nothing is inserted if another day was
 * opened in the meantime.
 */
export function addImages(
  viewRef: RefObject<EditorView | null>,
  adding: Promise<Added>,
  onError: (message: string) => void,
  onDone?: () => void,
) {
  const view = viewRef.current;
  adding
    .then(({ added, refused }) => {
      if (!view || viewRef.current !== view) return;
      insertImageLinks(view, added.map((a) => a.markdown));
      view.focus();
      if (refused.length) onError(t("Not added: {files}", { files: refused.join("; ") }));
    })
    .catch((e) => onError(t("Images not added: {error}", { error: isApiError(e) ? e.message : String(e) })))
    .finally(() => onDone?.());
}

/** Longest side of a photo kept from a phone, in pixels. */
const PHOTO_MAX_SIDE = 2048;
/** A JPEG up to this size is kept as it is, in bytes. */
const PHOTO_KEEP_UNDER = 1_500_000;

/** The size to draw a photo at: fits `PHOTO_MAX_SIDE`, and is never made larger. */
export function photoSize(width: number, height: number): { width: number; height: number } {
  const scale = Math.min(1, PHOTO_MAX_SIDE / Math.max(width, height));
  return { width: Math.round(width * scale), height: Math.round(height * scale) };
}

/**
 * A large JPEG redrawn smaller, or else the file as it is. The webview does
 * this since it can already decode and turn a photo upright (a browser's
 * `createImageBitmap` follows the camera's orientation tag); the tags aren't
 * copied, so neither is the place the photo was taken. Other formats may have
 * transparency or animation and are left alone.
 */
async function photoBlob(file: File): Promise<Blob> {
  if (file.type !== "image/jpeg" || file.size <= PHOTO_KEEP_UNDER) return file;
  try {
    const bitmap = await createImageBitmap(file);
    const { width, height } = photoSize(bitmap.width, bitmap.height);
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    canvas.getContext("2d")!.drawImage(bitmap, 0, 0, width, height);
    bitmap.close();
    const blob = await new Promise<Blob | null>((done) => canvas.toBlob(done, "image/jpeg", 0.85));
    return blob && blob.size < file.size ? blob : file;
  } catch {
    return file;
  }
}

/** A blob's bytes as base64, by the webview's own reader. */
function base64Of(blob: Blob): Promise<string> {
  return new Promise((done, fail) => {
    const reader = new FileReader();
    reader.onload = () => done((reader.result as string).split(",")[1]);
    reader.onerror = () => fail(reader.error);
    reader.readAsDataURL(blob);
  });
}

/** Keeps files the page was given, one by one: one that can't be kept doesn't stop the others. */
export async function addPhotos(date: string, files: File[], keep?: typeof api.addImageData): Promise<Added> {
  const result: Added = { added: [], refused: [] };
  for (const file of files) {
    try {
      result.added.push(await (keep ?? api.addImageData)(date, file.name, await base64Of(await photoBlob(file))));
    } catch (e) {
      const notImage = isApiError(e) && e.kind === "not_image";
      result.refused.push(notImage ? `${file.name} (${IMAGE_TYPES})` : `${file.name} (${isApiError(e) ? e.message : e})`);
    }
  }
  return result;
}

// Held while Android's picker is open: nothing else refers to the input, and
// the page could lose it, and its answer, in the meantime.
const picking = new Set<HTMLInputElement>();

/**
 * A phone's gallery, or its camera: a file input is the webview's way to both
 * (wry's `onShowFileChooser`), and needs no permission of the app's own.
 * Must run in a tap's click. Cancelling sends nothing, and nothing is added.
 * `onAdding` is told while the photos are made smaller and kept, which takes
 * a few seconds for a camera's photo. `from` "files" opens Android's file
 * picker instead, for a file for the agent (uploads.ts): what is picked
 * there goes to the pod unless it is an image.
 */
export function pickPhotos(
  viewRef: RefObject<EditorView | null>,
  date: string,
  onError: (message: string) => void,
  from: "gallery" | "camera" | "files",
  onAdding: (adding: boolean) => void,
  keep: typeof api.addImageData = api.addFileData,
) {
  const input = document.createElement("input");
  input.type = "file";
  if (from !== "files") input.accept = "image/*";
  if (from === "camera") input.capture = "environment";
  else input.multiple = true;
  // A reply or entry just started, still empty, stays for the photo while
  // the picker has the focus (`holdStarted`); let go once the photo is in,
  // or nothing was picked.
  const view = viewRef.current;
  const hold = (held: boolean) => view?.dispatch({ effects: holdStarted.of(held) });
  input.onchange = () => {
    picking.delete(input);
    const files = [...(input.files ?? [])];
    if (files.length === 0) return hold(false);
    onAdding(true);
    addImages(viewRef, addPhotos(date, files, keep).finally(() => onAdding(false)), onError, () => hold(false));
  };
  input.oncancel = () => {
    picking.delete(input);
    hold(false);
  };
  picking.clear();
  picking.add(input);
  hold(true);
  input.click();
}

/**
 * The edit bar's button: picks files in the native file dialog
 * (opened by Rust) and adds them: an image to the journal, any other file
 * to the pod, for the agent (uploads.ts). The focus coming back from the
 * dialog is not coming back to the log (`holdStarted`). `imagesOnly` (a
 * note's document, which asks nothing of the agent): images alone.
 */
export function pickImages(viewRef: RefObject<EditorView | null>, date: string, onError: (message: string) => void, onAdding?: (adding: boolean) => void, imagesOnly = false) {
  const view = viewRef.current;
  if (!view) return;
  if (view.state.readOnly || frozenAt(view.state, view.state.selection.main.head)) return onError(READ_ONLY_IMAGES);
  view.dispatch({ effects: holdStarted.of(true) });
  // A file for the agent travels to the pod, which can take a while.
  onAdding?.(true);
  addImages(viewRef, (imagesOnly ? api.pickImages(date) : api.pickFiles(date)).finally(() => onAdding?.(false)), onError, () => view.dispatch({ effects: holdStarted.of(false) }));
}

/** An image's path in the journal, as its link has it, as the webview loads it (outside the editor: a log's card). */
export function journalSrc(path: string): string {
  let decoded = path;
  try {
    decoded = decodeURIComponent(path);
  } catch {
    // Not percent-encoded as expected: as written.
  }
  return convertFileSrc(decoded, "journal");
}
