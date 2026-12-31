// A note's document over its thread (docs/epics/note-threads.md; until
// 2026-11-30 beside its chat). The page's main editor is the note's threads
// (`openChat` in App.tsx); this is a second editor, for the document, with a
// save and a take-in of its own: changes typed here are saved a moment
// later, and the file as a sync or the agent left it (a merge, a change
// approved) is taken in beside them, as App does for the open day. The
// agent's changes wait here to be approved or rejected (`conflicts` on a
// note's editor).
//
// It is as tall as its text and doesn't scroll: the page does, with the
// thread under it, so the two read as one log with its replies (flow.ts).

import { useEffect, useRef, useState, type RefObject } from "react";
import { ChangeSet, Transaction } from "@codemirror/state";
import { addChangeMarks, lineRanges } from "./changemarks";
import { EditorView } from "@codemirror/view";
import { api, isApiError, type DayLink, type FileText } from "./api";
import { onScrolled, topLine } from "./flow";
import { Editor, loadConflicts } from "./Editor";
import { t } from "./i18n";
import { landingLine, type Passage, sectionLine } from "./passage";
import { reveal as revealIn, revealLine } from "./searchmarks";
import type { SectionView } from "./api";
import type { JournalFile } from "./memory";

/** How long after the last change the document is saved, as a day is. */
const SAVE_AFTER_MS = 1000;

type Props = {
  name: string;
  /** When it was made and last changed, in words (notetimes.ts), at the bottom right of its document. */
  times?: string;
  /** The page's element for the logs proposed in its New, placed under the scope line (`noteslot.ts`). */
  slot?: HTMLElement;
  /** Changes when the document may have changed on disk (a sync, the agent): it is taken in. */
  version: number;
  /**
   * Asked once the document is in: whether this opening is a way back to
   * the note, which opens it where I was reading (`readingAt`).
   */
  resume?: () => boolean;
  /** A section opened from search (TOP-7): scrolled to, the words highlighted, then `onRevealed`. */
  /** Or a section by its heading's anchor (a copied link, `slug` in copylink.ts): scrolled to its heading. */
  reveal?: { line: number; words: string; n: number; heading?: string; passage?: Passage | null } | null;
  onRevealed?: () => void;
  /** The pod's agent's name, keeping the summary current (TC-8). */
  agentName?: string;
  /** Has the pod's agent write the summary again now (TC-8): what came of it. None without a pod. */
  onRefreshSummary?: () => Promise<string>;
  /** Asks the pod whose the line is; with `handBack`, mine becomes the agent's to keep (TC-9). None without a pod. */
  onSummaryOwner?: (handBack?: boolean) => Promise<string>;
  dark: boolean;
  sectionView: SectionView;
  onSectionView: (view: SectionView) => void;
  onDayLink: (link: DayLink) => void;
  onFileLink: (file: JournalFile) => void;
  /** I typed in it: a merge's Undo no longer applies (App clears its line). */
  onEdited?: () => void;
  /** The document was written to its file. */
  onSaved?: () => void;
  onError: (message: string) => void;
  /** The document's editor, for App's edit bar (formatting, photos) while it has the focus. */
  viewRef: RefObject<EditorView | null>;
  /** Today: images added to the document are kept in its attachments. */
  today: string;
  /** Its title, for a link to it (Copy link). */
  title?: string;
  /** Text selected in the document, to comment on under the note; none where the note takes no comments. */
  onCommentOn?: (quote: string, heading: string | null) => void;
  /** "Post selection to today" in the document's menu. */
  onPostOn?: (quote: string, heading: string | null) => void;
  /** Just made from the pane: the cursor goes in the document, to write; `onStarted` once it has. */
  startWriting?: boolean;
  /** Whether the document has text, told when it loads and as it is written: its comments wait for some (App). */
  onFilled?: (filled: boolean) => void;
  onStarted?: () => void;
};

/**
 * Where I was reading each note's document this run: the first line at
 * the top of its view, by position (CodeMirror only estimates the heights
 * of lines off screen, so a pixel offset would land elsewhere). A way back
 * to the note opens it there (the developer, 2026-11-09: back from a
 * day, a long note opened at its top).
 */
const readingAt = new Map<string, number>();

export function NoteDoc({ name, times, slot, version, resume, reveal, onRevealed, agentName, onRefreshSummary, onSummaryOwner, dark, sectionView, onSectionView, onDayLink, onFileLink, onEdited, onSaved, onError, viewRef, today, title, startWriting = false, onStarted, onFilled, onCommentOn, onPostOn }: Props) {
  const [note, setNote] = useState<FileText | null>(null);
  // An index has no summary: a quote at its top is its own.
  const [plain, setPlain] = useState(false);
  // What is on disk as last loaded or saved, as App's session keeps for the day.
  const s = useRef({ saved: "", mtime: null as number | null, dirty: false, timer: 0, takingIn: false, busy: Promise.resolve() });
  const fail = (e: unknown) => onError(isApiError(e) ? e.message : String(e));
  /** Loads the changes the agent drafted to it into the editor, to approve or reject. */
  const suggestions = (view: EditorView) => loadConflicts(view, `notes/${name}`).then(() => {});

  useEffect(() => {
    let gone = false;
    api
      .readNote(name)
      .then(({ file: note, meta }) => {
        if (gone) return;
        Object.assign(s.current, { saved: note.content.replace(/\r\n/g, "\n"), mtime: note.mtime, dirty: false });
        setPlain(!!meta.index);
        setNote(note);
        onFilled?.(note.content.trim() !== "");
      })
      .catch(fail);
    return () => {
      gone = true;
      // Leaving: what was typed is saved, and the document as it is now is
      // what I have seen (its marks go).
      window.clearTimeout(s.current.timer);
      void save()
        .then(() => api.noteSeen(name))
        .catch(() => undefined);
    };
  }, [name]);

  // A new note's cursor is in: a later opening of it is a plain one.
  useEffect(() => {
    if (note && startWriting) onStarted?.();
  }, [note]);

  // Opened: what changed since I last read it, marked.
  useEffect(() => {
    const view = viewRef.current;
    if (!note || !view) return;
    api
      .noteChanges(name)
      .then((lines) => {
        if (viewRef.current !== view || lines.length === 0) return;
        view.dispatch({ effects: addChangeMarks.of(lineRanges(view.state.doc, lines)) });
      })
      .catch(() => undefined);
  }, [note]);

  // One save or take-in at a time.
  const exclusive = (work: () => Promise<void>) => (s.current.busy = s.current.busy.then(work, work));

  function save(): Promise<void> {
    return exclusive(async () => {
      const view = viewRef.current;
      if (!view || !s.current.dirty) return;
      const doc = view.state.doc;
      try {
        s.current.mtime = await api.writeNote(name, doc.toString(), s.current.mtime, false);
        onSaved?.();
        s.current.saved = doc.toString();
        s.current.dirty = view.state.doc !== doc;
      } catch (e) {
        // Changed on disk meanwhile: taken in beside what was typed, then saved.
        if (isApiError(e) && e.kind === "conflict") {
          await takeIn(view);
          s.current.timer = window.setTimeout(() => void save(), SAVE_AFTER_MS);
        } else fail(e);
      }
    });
  }

  async function takeIn(view: EditorView) {
    const { file: now } = await api.readNote(name);
    if (now.mtime === s.current.mtime || now.mtime === null) return;
    const theirs = now.content.replace(/\r\n/g, "\n");
    for (;;) {
      const doc = view.state.doc;
      const changes = theirs === s.current.saved ? [] : await api.takeIn("", s.current.saved, doc.toString(), theirs, null, null, name);
      if (viewRef.current !== view) return;
      if (view.state.doc !== doc) continue;
      s.current.takingIn = true;
      try {
        // What came in is marked as changed (TOP-10).
        const set = ChangeSet.of(changes, doc.length);
        const came: { from: number; to: number }[] = [];
        set.iterChangedRanges((_fromA, _toA, fromB, toB) => {
          if (toB > fromB) came.push({ from: fromB, to: toB });
        });
        view.dispatch({ changes: set, effects: addChangeMarks.of(came), annotations: Transaction.addToHistory.of(false) });
      } finally {
        s.current.takingIn = false;
      }
      Object.assign(s.current, { saved: theirs, mtime: now.mtime });
      s.current.dirty = view.state.doc.toString() !== theirs;
      suggestions(view).catch(fail);
      return;
    }
  }

  // A sync or the agent changed it: taken in, and its suggestions loaded again.
  useEffect(() => {
    const view = viewRef.current;
    if (!view || version === 0) return;
    void exclusive(() => takeIn(view)).catch(fail);
    suggestions(view).catch(fail);
  }, [version]);

  // Where I read, kept as I scroll; a way back opens it there.
  useEffect(() => {
    const view = viewRef.current;
    if (!note || !view) return;
    const at = readingAt.get(name);
    if (resume?.() && at !== undefined) view.dispatch({ effects: EditorView.scrollIntoView(Math.min(at, view.state.doc.length), { y: "start" }) });
    return onScrolled(view, () => readingAt.set(name, topLine(view)));
  }, [note]);

  // Opened from search: once the editor has the document, the section's
  // first line goes to the top and the words are marked, those in it first.
  const show = (view: EditorView) => {
    if (!reveal) return;
    onRevealed?.();
    if (reveal.heading !== undefined || reveal.passage) {
      // A link to a section, or to a passage in it (passage.ts): the passage's line flashed where its words
      // still stand, else the section's heading at the top.
      const text = view.state.doc.toString();
      const line = landingLine(text, reveal.heading, reveal.passage);
      if (line === null) return;
      if (reveal.passage && line !== sectionLine(text, reveal.heading ?? "")) revealLine(view, line);
      else revealIn(view, line, []);
      return;
    }
    if (reveal.line < 1) return;
    api
      .searchSpans(view.state.doc.toString(), reveal.words)
      .then((spans) => {
        if (viewRef.current !== view) return;
        const after = spans.filter((m) => m.line >= reveal.line);
        revealIn(view, reveal.line, [...after, ...spans.filter((m) => m.line < reveal.line)]);
      })
      .catch(fail);
  };
  // A note already open when the link is followed. One opening now is shown by its editor's `onReady` below:
  // in development React mounts the editor, throws it away and mounts it again, and an effect here, run once
  // between the two, reveals in the editor thrown away (the developer, 2026-12-11: a passage's link opened an
  // article at its top; Editor.tsx, `onReady`).
  useEffect(() => {
    if (note && viewRef.current) show(viewRef.current);
  }, [note, reveal?.n]);

  if (!note) return <div className="h-16" />;
  return (
        <Editor
          key={name}
          dark={dark}
          sectionView={sectionView}
          onSectionView={onSectionView}
          date=""
          file={note}
          noRefresh={[]}
          cursorAtEnd={false}
          autoFocus={startWriting}
          dayStart={() => 0}
          note={name}
          noteTitle={title}
          onCommentOn={onCommentOn}
          onPostOn={onPostOn}
          onReady={show}
          flow
          imagesTo={today}
          summaryBy={plain ? undefined : agentName || t("The agent")}
          slot={plain ? undefined : slot}
          foot={times}
          refreshSummary={onRefreshSummary}
          summaryOwner={onSummaryOwner}
          onFileLink={onFileLink}
          viewRef={viewRef}
          onChange={() => {
            const doc = viewRef.current?.state.doc;
            if (doc) onFilled?.(doc.length > 0 && /\S/.test(doc.sliceString(0, Math.min(doc.length, 4000))));
            if (s.current.takingIn) return;
            onEdited?.();
            s.current.dirty = true;
            window.clearTimeout(s.current.timer);
            s.current.timer = window.setTimeout(() => void save(), SAVE_AFTER_MS);
          }}
          saveFirst={() => {
            window.clearTimeout(s.current.timer);
            return save();
          }}
          onError={onError}
          onDayLink={onDayLink}
        />
  );
}
