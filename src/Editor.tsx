import { useEffect, useRef, useState, type RefObject } from "react";
import { Compartment, EditorState, Prec } from "@codemirror/state";
import { clockFacet } from "./clock";
import { EditorView, drawSelection, keymap, placeholder } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { search, searchKeymap } from "@codemirror/search";
import { tags } from "@lezer/highlight";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { ArrowUp, Plus } from "lucide-react";
import { PaneButtons, type Corner } from "./PaneButtons";
import { onScrolled } from "./flow";
import { answers, applyAnswers } from "./answers";
import { sendButtons } from "./send";
import { mailDrafts } from "./maildraft";
import { workflowPlans } from "./workflow";
import { api, isApiError, onAgentAnswers, onSectionRun, type DayLink, type FileText, type PendingConflict, type SectionView, type TemplateProblem } from "./api";
import { ARTICLES_CHANGED, READ_HERE_EVENT, keptChanged } from "./articles";
import { frozenAt, pastDay } from "./pastday";
import { addendumOpen, addendumRanges, dayLog, entries, entryNotesFacet, footEvents, inAgentText, noteThreads, openNoteFacet, setFootParts, type FootPart, setAuthors, setNoteDots, sending, startEntry, threadOpen, noteDotMenuFacet, type OpenEntryNotes, type NoteDot } from "./entries";
import { formatKeymap } from "./format";
import { linkClicks, openTarget, selectedLink } from "./links";
import { hideMarkup, markLinkKinds, OPEN_LINK_EVENT, setTriggers } from "./markup";
import { isOnline, whenOnline } from "./online";
import { inTable, tables } from "./tables";
import { copyLabel, copyLinkAt, headingAt, linkHome, pasteFromRoot } from "./copylink";
import { emptyDay } from "./emptyday";
import { selectedText } from "./comment";
import { openContextMenu } from "./ContextMenu";
import { postMenu } from "./postmenu";
import { correctionsFor, misspelledAt, spelling } from "./spelling";
import { applyRun, beginRefresh, followDayEmoji, followSectionView, planStart, refreshQuestion, sectionDay, sections, showRunError } from "./sections";
import { addImages, imageDir, images, insertImageLinks, READ_ONLY_IMAGES } from "./images";
import { uploads } from "./uploads";
import { ask } from "./dialog";
import { templateMarkers } from "./templates";
import { conflicts, offScreenChanges, setConflicts } from "./conflicts";
import { isIOS, isPhone } from "./device";
import { footRoom } from "./footroom";
import { heldWord } from "./heldword";
import { secondPress } from "./secondpress";
import { tapCursor } from "./tapcursor";
import { keysHere } from "./keys";
import { searchMarks } from "./searchmarks";
import { changeMarks } from "./changemarks";
import { type RefreshSummary, type SummaryOwner, noteSummary } from "./notesummary";
import { setNoteFoot, noteFoot } from "./notetimes";
import { noteSlot } from "./noteslot";
import { addReminder, reminderEnter, reminderList } from "./reminders";
import { fileKey, takesSuggestions, type JournalFile } from "./memory";
import { planOfFile } from "./plan";
import { planDrag } from "./plandrag";
import { planRows } from "./planrows";
import { msg, t } from "./i18n";

/** Loads the conflicts waiting for the day `date` into its editor (conflicts.ts). */
export async function loadConflicts(view: EditorView, date: string): Promise<PendingConflict[]> {
  // This computer's name on its pod, to tell its own changes apart.
  const [pending, here] = await Promise.all([api.dayConflicts(date), api.podStatus().then((s) => s.device, () => "")]);
  for (const p of pending) {
    p.fromHere = !p.by && here !== "" && p.device === here;
    p.file = date;
  }
  if (view.dom.isConnected) view.dispatch({ effects: setConflicts.of(pending) });
  return pending;
}

/** Shown when an image is dropped or pasted into a template. */
const NO_IMAGES_IN_TEMPLATE = msg("Images belong to a day, not to a template.");
/** Shown when an image is dropped or pasted into a reminder list. */
const NO_IMAGES_IN_LIST = msg("Images belong to a day, not to a reminder list.");
/** Shown when an image is dropped or pasted into a memory file. */
const NO_IMAGES_IN_MEMORY = msg("Images belong to a day, not to the agent's memory.");
/** Shown when an image is dropped or pasted into a week's plan. */
const NO_IMAGES_IN_PLAN = msg("Images belong to a day, not to a plan.");

// CodeMirror is configured by composing "extensions" rather than passing
// options. There is deliberately no `basicSetup` here: that bundle adds line
// numbers and code-folding gutters, which suit code more than prose.

// How far apart the lines of what I write and of the agent's answers are set,
// as a multiple of the text's size. 1.55 until 2026-12-23 (the developer, from
// the Mac: the text a little tight; 1.7 was tried and was too roomy); an
// article keeps its own 1.75.
const LINE_HEIGHT = "1.6";

const theme = EditorView.theme(
  {
    "&": {
      height: "100%",
      fontSize: "var(--text-size)",
      color: "var(--color-fg)",
      "--thread-line": "color-mix(in srgb, var(--color-accent) 20%, var(--color-line))",
      // How far a thread's bar is set in from the entry's text; its replies
      // start 16px after it. Twice as far on the desktop (the developer,
      // 2026-11-14: "bit more indentation to the threads"); a phone has no
      // width to spare.
      "--thread-indent": isPhone ? "14px" : "28px",
    },
    "&.cm-focused": { outline: "none" },
    // The scrollbar's room kept on both sides, so the column is centred in the
    // window as the header above it is: centred in the room left of the
    // scrollbar, it sat half a scrollbar to the left, the title starting right
    // of the text and a note's times ending past it (the developer's
    // screenshot, 2026-11-19). A phone's scrollbar takes no room.
    ".cm-scroller": { fontFamily: "var(--font-sans)", lineHeight: LINE_HEIGHT, ...(isPhone ? {} : { scrollbarGutter: "stable both-edges" }) },
    // A centred column of readable width, with room to scroll past the end.
    // A phone has no width to spare: the text starts 13px in and stops 13px
    // short of the right edge (with the 2px the lines have each side). Until
    // 2026-11-24 it was 12px and 16px (the developer, from the phone: "1px more
    // margin on the left", "left and right margins differ"); the reminders'
    // view (ReminderView.tsx) keeps the same.
    ".cm-content": {
      // 48 times the text's size, to 52 in a wide window (`--page-width`, index.css): 816px to 884px at 17. It was
      // 814px at any size until 2026-12-11, and 740 until 2026-11-07.
      maxWidth: "var(--page-width)",
      margin: "0 auto",
      padding: isPhone ? "8px 11px 40vh" : "8px var(--page-gutter-text) 40vh",
      caretColor: "var(--color-fg)",
    },
    ".cm-cursor": { borderLeftColor: "var(--color-fg)" },
    // On a section's bar it was a line as tall as the bar, at the card's edge (`cursorOnBar`, sections.ts).
    "&.cm-cursor-on-bar .cm-cursorLayer": { display: "none" },
    "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground":
      { backgroundColor: "var(--color-selection)" },
    // Entry headers (entries.ts): quiet, so the entry text leads.
    ".cm-entry-header": {
      display: "flex",
      gap: "10px",
      alignItems: "baseline",
      // Matches the 6px left padding CodeMirror gives each text line.
      padding: "6px 2px 0 6px",
      // Relative to the note's text size (a preference), like headings. 15%
      // larger on a phone, whose header buttons (fold, delete) were
      // too small to hit (the developer, 2026-11-06); its icons are sized in em.
      fontSize: isPhone ? "0.8625em" : "0.75em",
      lineHeight: "1.4",
      color: "var(--color-muted)",
      cursor: "text",
      // A long press on a phone opens the post's menu (postmenu.ts), not a selection of the time's digits.
      userSelect: "none",
      WebkitUserSelect: "none",
      WebkitTouchCallout: "none",
    },
    ".cm-entry-gap": { lineHeight: "0.6" },
    // Every entry after the day's first, with its thread: a muted rule above
    // it, with room on both sides, so each idea reads as its own block. The
    // rule is drawn inside the header's top padding, not as a border or with
    // a margin: a border hugged the entry above (the developer, 2026-11-22),
    // and CodeMirror measures a block widget's box without its margins.
    // 14px on each side of the rule. "Reply…" hangs there under the entry above, on the rule's right
    // end, which it covers (`.cm-thread-reply`). For some hours of 2026-11-26 the room over the rule
    // was 22px, the word wholly above it: too tall a gap between entries (the developer, from the phone).
    ".cm-entry-header.cm-entry-ruled": { position: "relative", paddingTop: "28px" },
    ".cm-entry-header.cm-entry-ruled::before": {
      content: '""',
      position: "absolute",
      top: "14px",
      left: "0",
      right: "0",
      // Faint rather than thin (the developer, 2026-11-22): a full pixel, two on a HiDPI screen.
      height: "1px",
      background: "color-mix(in srgb, var(--color-line) 40%, transparent)",
    },
    // The sparkle (entries.ts). In a header only the lit one is left; the one to press is beside
    // "Reply…" (`.cm-reply-ask`, below).
    ".cm-ask": { display: "inline-flex", alignSelf: "center", padding: isPhone ? "6px 8px" : "0 2px", margin: isPhone ? "-6px -6px" : "0", border: "none", background: "transparent", color: "inherit", cursor: "pointer", lineHeight: "1" },
    // Pressed: its star filled, so the press shows on the icon (the developer, 2026-12-14).
    ".cm-ask.cm-ask-pressed svg path:first-child": { fill: "currentColor" },
    // Lit: the agent has answered in this thread. Its one mark, on the first log, always seen,
    // in the agent's blue (as a trigger's sparkle in the text was, `.cm-md-ask`); not a button.
    ".cm-ask.cm-ask-lit": { color: "var(--color-link)", cursor: "default" },
    // Threads (entries.ts): replies set in a little under their entry, with
    // a quiet line at their left.
    // Replies a little smaller than entries, and the line at their left a
    // hint of the accent, so a thread reads as one aside.
    // Room over each reply, more than a paragraph's gap inside one: at the entry header's own 6px a
    // reply's start read as its next paragraph (the developer, 2026-12-31: "hard to distinguish").
    // Padding, not a margin, so the line at the left runs through it.
    ".cm-reply-header": { marginLeft: "var(--thread-indent)", paddingTop: "16px", paddingLeft: "16px", borderLeft: "2px solid var(--thread-line)" },
    // A reply's time lighter and thinner than an entry's: semibold in the quiet colour, it sat too near
    // the text under it to mark where a reply starts (the same day).
    ".cm-reply-header .cm-entry-time": { fontWeight: "500", color: "color-mix(in srgb, var(--color-muted) 75%, var(--color-bg))" },
    ".cm-reply-line": { marginLeft: "var(--thread-indent)", paddingLeft: "16px !important", borderLeft: "2px solid var(--thread-line)", fontSize: "0.94em" },
    // The agent's replies (AGT-2): its name over them, and its own line at
    // their left, in the links' blue rather than the accent.
    // A writer's name larger than the header's time: it says whose words follow.
    ".cm-entry-author": { fontWeight: "600", fontSize: "1.2em", color: "var(--color-fg)" },
    // The agent's name is in the blue of its line, not the text's own colour: in that, tried for a
    // day, its words weren't easily told from mine (the developer, 2026-12-25).
    ".cm-agent-header .cm-entry-author": { color: "var(--color-link)" },
    ".cm-agent-header, .cm-agent-line": { borderLeftColor: "color-mix(in srgb, var(--color-link) 45%, var(--color-line))" },
    // No fill behind the agent's words, in a thread or in an entry it posted (the post
    // skill): its name and the line at a reply's left say whose they are. A tint behind
    // every line made a long day a wall of slabs (2026-12-25; a reminder keeps its own).
    // A reminder come due (entries.ts): the accent instead of the agent's blue,
    // a bar at its left, and a bell with the word in its header.
    ".cm-agent-entry-line.cm-reminder-line": {
      backgroundColor: "color-mix(in srgb, var(--color-accent) 10%, transparent)",
      borderLeft: "3px solid var(--color-accent)",
    },
    // A past day's addendum (past-days epic, PD-4): written later, looking
    // back. A note and "Later" in its header, muted, its text in the serif
    // italic of the day's summary with a bar at its left. Until 2026-12-27
    // the word was "Addendum", in bold amber over a tint; files keep that
    // word in the marker.
    ".cm-addendum-tag": { display: "inline-flex", alignItems: "center", gap: "4px", alignSelf: "center", color: "var(--color-muted)" },
    ".cm-addendum-line": {
      fontFamily: "var(--font-serif)",
      fontStyle: "italic",
      borderLeft: "3px solid color-mix(in srgb, var(--color-warning) 70%, transparent)",
      paddingLeft: "10px !important",
    },
    ".cm-addendum-reply": { fontFamily: "var(--font-serif)", fontStyle: "italic" },
    // A post not seen yet (JOB-6): an accent dot before the name.
    ".cm-new-dot": { width: "7px", height: "7px", borderRadius: "999px", background: "var(--color-accent)", alignSelf: "center", flexShrink: "0" },
    ".cm-folded-new button": { color: "var(--color-accent)", fontWeight: "600" },
    ".cm-job-tag": { display: "inline-flex", alignItems: "center", gap: "4px", alignSelf: "center", color: "var(--color-muted)", fontSize: "0.9em" },
    ".cm-reminder-tag": { display: "inline-flex", alignItems: "center", gap: "4px", alignSelf: "center", color: "var(--color-accent)", fontWeight: "600" },
    // A blank line between the agent's paragraphs (entries.ts): as short as the gap between entries.
    ".cm-agent-gap": { lineHeight: "0.6" },
    // A long thread's earlier replies, as one line in the day view (entries.ts).
    ".cm-earlier-replies": { marginLeft: "var(--thread-indent)", padding: "4px 0 0 16px", borderLeft: "2px solid var(--thread-line)" },
    ".cm-earlier-replies button": {
      padding: "1px 10px",
      border: "none",
      borderRadius: "999px",
      background: "var(--color-panel)",
      color: "var(--color-muted)",
      fontFamily: "var(--font-sans)",
      fontSize: "0.75em",
      cursor: "pointer",
    },
    ".cm-earlier-replies button:hover": { color: "var(--color-fg)", backgroundColor: "var(--color-hover)" },
    // A folded thread (entries.ts): its replies as one muted line under the entry.
    ".cm-folded": { marginLeft: "var(--thread-indent)", padding: "2px 0 2px 16px", borderLeft: "2px solid var(--thread-line)" },
    ".cm-folded button": {
      display: "inline-flex",
      alignItems: "center",
      gap: "4px",
      padding: "1px 10px 1px 6px",
      border: "none",
      borderRadius: "999px",
      background: "transparent",
      color: "var(--color-muted)",
      fontFamily: "var(--font-sans)",
      fontSize: "0.8em",
      cursor: "pointer",
    },
    ".cm-folded button:hover": { color: "var(--color-fg)", backgroundColor: "var(--color-hover)" },
    // Under a thread's last reply: the way back to the day.
    ".cm-thread-bar": { padding: "0 0 4px" },
    // "Reply…" (entries.ts), in the day view and the thread's alike: a muted word, the accent colour
    // with the pointer on it (there for a follow-up, not asking for one), in a row of its own under the
    // last row of the entry's text or of its last reply's, at the right end: it doesn't move as I write,
    // isn't after the last letter (where it took the click meant for the text's end) and isn't over
    // the text (the developer, 2026-11-24). In the day view the row has no height and the word hangs
    // in the gap under the entry, so nothing moves when it comes and goes with the pointer or the cursor;
    // in a thread's view, where it is always there, the row is a real one above Back.
    // Over what comes after it (`zIndex`): the next entry's header is positioned too (its rule's space,
    // `.cm-entry-ruled`) and comes later, so with no blank line between it lay over the word, which then
    // took no click, and the pointer on it counted as on the next entry (the developer, 2026-11-26).
    ".cm-reply-row": { position: "relative", height: "0", zIndex: "1" },
    ".cm-reply-row-thread": { height: "auto", display: "flex", justifyContent: "flex-end", paddingRight: "2px" },
    ".cm-thread-write": {
      position: "absolute",
      right: "2px",
      // Centred on the next entry's rule, 14px under the entry when no blank line is between
      // (`.cm-entry-ruled`): its box is about 15px tall on the desktop, 21px on the phone, in a gap
      // of 28px. In the day view it covers the rule's end (`.cm-thread-reply`, below): bare, the rule
      // went through the word (the developer's screenshots, 2026-11-26).
      top: isPhone ? "4px" : "7px",
      padding: isPhone ? "3px 8px" : "0 6px",
      border: "none",
      borderRadius: "4px",
      background: "none",
      color: "var(--color-muted)",
      fontFamily: "var(--font-sans)",
      fontSize: "0.8em",
      lineHeight: isPhone ? "1.2" : "1.15",
      cursor: "pointer",
      userSelect: "none",
    },
    ".cm-reply-row-thread .cm-thread-write": { position: "static" },
    // The row's right end, the sparkle and the word in it (entries.ts): placed as the word alone was.
    ".cm-reply-end": { position: "absolute", right: "2px", top: isPhone ? "4px" : "7px", display: "inline-flex", alignItems: "center", gap: isPhone ? "6px" : "2px" },
    ".cm-reply-row-thread .cm-reply-end": { position: "static" },
    ".cm-reply-end .cm-thread-write": { position: "static" },
    // Its sparkle (`replyAsk`): seen whenever the row is, muted as the word, with a finger's target on a phone.
    ".cm-ask.cm-reply-ask": { display: "inline-flex", alignItems: "center", opacity: "1", margin: "0", padding: isPhone ? "4px 10px" : "1px 5px", borderRadius: "4px", color: "var(--color-muted)", fontSize: "0.85em" },
    ".cm-ask.cm-reply-ask:hover": { color: "var(--color-link)", backgroundColor: "var(--color-hover)" },
    ".cm-reply-row:not(.cm-reply-row-thread) .cm-reply-ask": { backgroundColor: "var(--color-bg)" },
    // Pressed, at the left of "Ask Ada" (send.ts), where the words "Just a log" were.
    // The same muted colour and size as the unpressed one: only its star is filled (the developer,
    // 2026-12-25: in the text's colour it was "too highlighted").
    ".cm-send-row .cm-ask.cm-reply-ask": { marginRight: "0" },
    // "Comment…" under a note's last comment: set off from the text over it (the developer's screenshot,
    // 2026-11-30: "slight margin needed above"). Its colour is "Reply…"'s: the accent was tried and taken back.
    ".cm-comment-row": { paddingTop: "8px", justifyContent: "space-between" },
    // "Clear comments" at the row's left end, at the comments' rail; red with the pointer on it.
    ".cm-thread-write.cm-comments-clear:hover": { color: "var(--color-danger)" },
    // The day view's word: the page's colour behind it, so the rule under it ends at the word.
    ".cm-thread-write.cm-thread-reply": { backgroundColor: "var(--color-bg)" },
    ".cm-thread-write:hover": { color: "var(--color-accent)", backgroundColor: "var(--color-hover)" },
    ".cm-thread-back": {
      display: "block",
      marginTop: "8px",
      padding: "2px 8px",
      border: "none",
      borderRadius: "4px",
      background: "none",
      color: "var(--color-muted)",
      fontFamily: "var(--font-sans)",
      fontSize: "0.8em",
      cursor: "pointer",
    },
    ".cm-thread-back:hover": { color: "var(--color-fg)", backgroundColor: "var(--color-hover)" },
    // A note's thread as one line (entries.ts, docs/epics/note-threads.md): all of it while folded, and
    // the line over it that folds it again. A folded thread's look on a day, without the rail: the
    // note over it is its entry.
    // A note's foot line: the comments' part, and before it its Sources' and Linked from's (NoteLinks.tsx draws it the same).
    // On a phone, tighter (the developer, 2026-12-05: "› 2 sources › linked from 2 › 12 comments · Nov 29" took two
    // lines): less room around each part's words and the chevron's empty sides cut, about 36px on a full line, some
    // five characters. Keep `.note-foot.phone` in index.css alike.
    ".cm-note-fold": { marginLeft: "var(--thread-indent)", padding: "8px 0 2px", display: "flex", flexWrap: "wrap", columnGap: "2px" },
    ".cm-note-fold button": {
      display: "inline-flex",
      alignItems: "center",
      gap: "4px",
      padding: isPhone ? "6px 4px 6px 2px" : "2px 10px 2px 4px",
      border: "none",
      borderRadius: "999px",
      background: "transparent",
      color: "var(--color-muted)",
      fontFamily: "var(--font-sans)",
      fontSize: "0.8em",
      cursor: "pointer",
    },
    ...(isPhone ? { ".cm-note-fold svg": { margin: "0 -2px" } } : {}),
    // The agent has answered in the note's comments (entries.ts): the lit sparkle, as on a day's thread's first log.
    ".cm-fold-lit": { display: "inline-flex", marginLeft: "6px", color: "var(--color-link)" },
    ".cm-note-fold button:hover": { color: "var(--color-fg)", backgroundColor: "var(--color-hover)" },
    // The unfolded part: filled, in the text's colour (footButton).
    ".cm-note-fold button[aria-expanded=true]": { color: "var(--color-fg)", backgroundColor: "var(--color-hover)" },
    // The agent's answer as it writes it, or why it couldn't (answers.ts):
    // drawn as its replies are, the text as it comes.
    ".cm-answer-text": { padding: "0 2px 0 6px", whiteSpace: "pre-wrap", lineHeight: LINE_HEIGHT },
    ".cm-answer-note": { fontStyle: "italic" },
    ".cm-answer-failed": { color: "var(--color-muted)" },
    // Send under a request to the agent (send.ts): a filled button with a
    // paper plane at the right of its own row, as a message box's Send.
    // The size, the place and the sparkle's distance of "Reply…" (`.cm-thread-write`, `.cm-reply-end`), whose
    // place it takes when the post is for the agent (the developer, 2026-12-25: "I want them consistent"):
    // the same letters and box, filled. It was a larger button until then.
    ".cm-send-row": { display: "flex", justifyContent: "flex-end", alignItems: "center", gap: isPhone ? "6px" : "2px", padding: isPhone ? "2px 2px 4px 0" : "4px 2px 4px 0" },
    ".cm-send": {
      display: "inline-flex",
      alignItems: "center",
      gap: "5px",
      // A filled box wants more room round the same letters than the bare word has: at Reply's own
      // padding it was "too tight" (the developer, 2026-12-25). The row's top makes up for it.
      // On a desktop taller than that again, in two steps (the developer, 2026-12-31): 24px to about 32px.
      padding: isPhone ? "6px 11px" : "8px 9px",
      fontFamily: "var(--font-sans)",
      fontSize: "0.8em",
      fontWeight: "600",
      lineHeight: isPhone ? "1.2" : "1.15",
      color: "#fff",
      backgroundColor: "var(--color-link)",
      border: "none",
      borderRadius: "6px",
      cursor: "pointer",
    },
    ".cm-send:hover": { filter: "brightness(1.1)" },
    // Offline (send.ts): still pressable, muted, it says it goes once the pod is back.
    ".cm-send.cm-send-offline": { color: "var(--color-muted)", backgroundColor: "transparent", border: "1px solid var(--color-line)", boxShadow: "none", fontWeight: "500" },
    // Reached by Tab (send.ts): a ring, so it's plain where the key went.
    ".cm-send:focus-visible": { outline: "2px solid var(--color-link)", outlineOffset: "2px" },
    ".cm-send:active": { transform: "translateY(1px)" },
    // Beside it, quiet: the reply is a note, not for the agent (send.ts).
    ".cm-send-note": {
      marginRight: "10px",
      padding: "4px 10px",
      fontSize: "0.85em",
      color: "var(--color-muted)",
      background: "none",
      border: "none",
      borderRadius: "8px",
      cursor: "pointer",
    },
    ".cm-send-note:hover": { color: "var(--color-fg)", backgroundColor: "var(--color-hover)" },
    // Three lines at most, the latest steps: a long research's reads and
    // searches filled the screen (the developer, 2026-11-13). The text sits
    // at the box's end, so what is cut is its start.
    ".cm-answer-tools": { color: "var(--color-muted)", fontSize: "0.85em", display: "flex", flexDirection: "column", justifyContent: "flex-end", maxHeight: "3lh", overflow: "hidden" },
    // One line, cut with an ellipsis: it changes as the agent thinks.
    ".cm-answer-thinking": { color: "var(--color-muted)", fontSize: "0.85em", fontStyle: "italic", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" },
    ".cm-answer-again": {
      marginLeft: "8px",
      padding: "0 8px",
      border: "1px solid var(--color-line)",
      borderRadius: "4px",
      background: "none",
      color: "var(--color-fg)",
      fontFamily: "var(--font-sans)",
      fontSize: "0.85em",
      cursor: "pointer",
    },
    ".cm-answer-again:hover": { backgroundColor: "var(--color-hover)" },
    // Stop, beside "thinking…": quiet until the pointer is on it.
    ".cm-answer-stop": { color: "var(--color-muted)", fontStyle: "normal" },
    ".cm-answer-stop:hover": { color: "var(--color-fg)" },
    ".cm-answer-stop:disabled": { cursor: "default", borderColor: "transparent" },
    // Conflicts (conflicts.ts): the day's lines red, the other side's green
    // below, as a diff.
    ".cm-conflict-kept": { backgroundColor: "color-mix(in srgb, var(--color-danger) 16%, transparent)" },
    ".cm-conflict": {
      margin: "0",
      padding: "4px 6px 6px",
      backgroundColor: "color-mix(in srgb, var(--color-section-green) 16%, transparent)",
      borderLeft: "3px solid var(--color-section-green)",
    },
    ".cm-conflict-confirm": { color: "var(--color-danger)" },
    // Buttons after the first sit beside it, at the row's right end.
    ".cm-conflict-button + .cm-conflict-button": { marginLeft: "8px" },
    ".cm-conflict-all": { color: "var(--color-link)" },
    ".cm-conflict-head": { display: "flex", gap: "10px", alignItems: "baseline", fontSize: "0.75em", color: "var(--color-muted)" },
    // "In the day now", under the red lines: tinted like them.
    ".cm-conflict-kept-head": {
      padding: "0 6px 4px",
      backgroundColor: "color-mix(in srgb, var(--color-danger) 16%, transparent)",
    },
    ".cm-conflict-button": {
      marginLeft: "auto",
      // Its word whole on a narrow phone, where the question beside it
      // wraps instead ("Dele/te", the developer, 2026-11-13).
      flexShrink: "0",
      whiteSpace: "nowrap",
      padding: "0 6px",
      border: "1px solid var(--color-line)",
      borderRadius: "4px",
      background: "var(--color-panel)",
      color: "var(--color-fg)",
      cursor: "pointer",
    },
    ".cm-conflict-button:hover": { background: "var(--color-hover)" },
    ".cm-conflict-other": { whiteSpace: "pre-wrap" },
    // The agent's name over its suggested edit, in its replies' blue.
    ".cm-conflict-by": { color: "var(--color-link)" },
    // Under the thread asked in, pointing to the agent's suggestions
    // elsewhere in the day: small and muted, its Show beside the words.
    ".cm-suggest-pointer": { display: "flex", gap: "6px", alignItems: "baseline", padding: "2px 0 6px", fontSize: "0.8em", color: "var(--color-muted)" },
    ".cm-suggest-pointer .cm-conflict-button": { marginLeft: "4px" },
    // Changes to review off screen in a note's document (conflicts.ts): a pill at that edge.
    ".cm-offscreen-changes": {
      position: "absolute",
      left: "50%",
      transform: "translateX(-50%)",
      zIndex: "5",
      padding: "3px 12px",
      border: "1px solid var(--color-accent)",
      borderRadius: "999px",
      background: "var(--color-panel)",
      color: "var(--color-accent)",
      fontSize: "0.8em",
      whiteSpace: "nowrap",
      boxShadow: "0 2px 8px rgb(0 0 0 / 0.2)",
      cursor: "pointer",
    },
    ".cm-offscreen-up": { top: "8px" },
    ".cm-offscreen-down": { bottom: "8px" },
    // Section header bars (sections.ts): the marker line and heading drawn
    // as one quiet bar, a stripe at its left in the section's `color=` (set
    // inline). Block widgets get padding, never vertical margins: CodeMirror
    // leaves margins out when it measures them, and clicks below would land
    // off target.
    // A section is a card tinted with its colour (2026-11-04: a wall of
    // plain text read as dull): the bar is its top, the body lines
    // (`.cm-section-body`) the rest.
    ".cm-section-bar": { padding: "12px 0 0", cursor: "text" },
    ".cm-section-bar-inner": {
      display: "flex",
      alignItems: "center",
      gap: "8px",
      position: "relative",
      padding: "6px 4px 2px 12px",
      borderRadius: "12px 12px 0 0",
      backgroundColor: "var(--card)",
      fontSize: "0.85em",
      lineHeight: "1.6",
      color: "var(--color-muted)",
      cursor: "text",
    },
    ".cm-section-alone .cm-section-bar-inner": { borderRadius: "12px", paddingBottom: "6px" },
    ".cm-section-bar, .cm-section-body, .cm-section-stream": { "--card": "color-mix(in srgb, var(--swatch) 11%, transparent)" },
    ".cm-line.cm-section-body": { padding: "0 12px 0 14px", backgroundColor: "var(--card)" },
    ".cm-line.cm-section-body-last": { paddingBottom: "8px", borderRadius: "0 0 12px 12px" },
    ".cm-section-title": { fontWeight: "600", color: "color-mix(in srgb, var(--swatch) 75%, var(--color-fg))" },
    // A week's plan (plan.ts): today's card says so, and the days before it step back.
    ".cm-section-today": { padding: "0 7px", borderRadius: "999px", fontSize: "0.72rem", fontWeight: "600", lineHeight: "1.5", color: "var(--color-bg)", backgroundColor: "color-mix(in srgb, var(--swatch) 75%, var(--color-fg))" },
    ".cm-section-past .cm-section-title": { opacity: "0.55" },
    // The colour as a dot before the title, which opens the colours to pick from.
    ".cm-section-emoji": { fontSize: "1.2rem", lineHeight: "1", width: "1.6rem", height: "1.6rem", padding: "0", textAlign: "center", marginLeft: "-4px", border: "none", borderRadius: "5px", background: "none", cursor: "pointer" },
    ".cm-section-emoji:hover": { backgroundColor: "color-mix(in srgb, var(--swatch) 22%, transparent)" },
    ".cm-section-emoji-pick": { fontSize: "1.15rem", lineHeight: "1", width: "2rem", height: "2rem", padding: "0", border: "none", borderRadius: "6px", background: "none", cursor: "pointer" },
    ".cm-section-emoji-pick:hover": { backgroundColor: "color-mix(in srgb, currentColor 10%, transparent)" },
    // A week's plan: more air between the days than between a day's sections.
    ".cm-section-planned": { paddingTop: "30px" },
    ".cm-section-swatch": {
      width: "10px",
      height: "10px",
      flexShrink: "0",
      padding: "0",
      border: "none",
      borderRadius: "50%",
      background: "var(--swatch)",
      cursor: "pointer",
    },
    ".cm-section-swatch:hover": { outline: "2px solid var(--swatch)", outlineOffset: "2px" },
    // Changes in a section, as a tool like Markets writes them.
    ".cm-gain": { color: "var(--color-section-green)", fontWeight: "500" },
    ".cm-loss": { color: "var(--color-section-red)", fontWeight: "500" },
    // A phone's one button on a bar, and the column it opens (sections.ts).
    ".cm-section-more-box": { position: "relative" },
    ".cm-section-more": {
      padding: "2px 12px",
      border: "none",
      background: "none",
      color: "var(--color-muted)",
      fontSize: "1rem",
      lineHeight: "1",
      cursor: "pointer",
    },
    ".cm-section-menu": {
      position: "absolute",
      top: "100%",
      right: "0",
      zIndex: "10",
      display: "flex",
      flexDirection: "column",
      minWidth: "110px",
      padding: "4px",
      borderRadius: "6px",
      border: "1px solid var(--color-line)",
      backgroundColor: "var(--color-panel)",
      boxShadow: "0 4px 12px rgba(0, 0, 0, 0.25)",
    },
    ".cm-section-menu-item": {
      padding: "8px 12px",
      border: "none",
      borderRadius: "4px",
      background: "none",
      color: "var(--color-fg)",
      fontFamily: "var(--font-sans)",
      fontSize: "0.875rem",
      textAlign: "left",
      cursor: "pointer",
    },
    // The colours to pick from, opened from the stripe.
    ".cm-section-palette": {
      position: "absolute",
      top: "100%",
      left: "0",
      zIndex: "10",
      display: "flex",
      gap: "6px",
      padding: "6px 8px",
      marginTop: "2px",
      borderRadius: "6px",
      border: "1px solid var(--color-line)",
      backgroundColor: "var(--color-panel)",
      boxShadow: "0 4px 12px rgba(0, 0, 0, 0.25)",
    },
    ".cm-section-color": { width: "16px", height: "16px", padding: "0", border: "none", borderRadius: "50%", cursor: "pointer" },
    ".cm-section-color:hover": { outline: "2px solid var(--color-fg)", outlineOffset: "1px" },
    ".cm-section-state": { fontSize: "0.85em", color: "var(--color-muted)" },
    ".cm-section-error": { color: "var(--color-warning)" },
    ".cm-section-buttons": { marginLeft: "auto", display: "flex", gap: "2px" },
    // A running tool's text so far, drawn over the section's body until
    // the run ends (sections.ts); plain text, rendered once it is written.
    ".cm-section-stream": { padding: "0 12px 8px 14px", whiteSpace: "pre-wrap", backgroundColor: "var(--card)", borderRadius: "0 0 12px 12px" },
    ".cm-section-loading": { color: "var(--color-muted)", fontStyle: "italic" },
    // The row that ends a section longer than it shows (sections.ts,
    // `SECTION_LINES`): small and muted, the card's rounded end.
    ".cm-section-fold": { "--card": "color-mix(in srgb, var(--swatch) 11%, transparent)", padding: "0 12px 6px 14px", backgroundColor: "var(--card)", borderRadius: "0 0 12px 12px" },
    ".cm-section-unfold": { padding: "0", border: "none", background: "none", font: "inherit", fontSize: "0.8em", color: "var(--color-muted)", cursor: "pointer" },
    ".cm-section-unfold:hover": { color: "var(--color-fg)", textDecoration: "underline" },
    // The row above the sections (sections.ts): a pill for each hidden
    // section, tinted with its colour, a dot before its title and a
    // checklist's count after it; then "Show all" and "Hide all" as icons.
    ".cm-section-top": { display: "flex", flexWrap: "wrap", justifyContent: "flex-end", alignItems: "center", gap: "6px", padding: "4px 0 0" },
    ".cm-section-all": { display: "flex", padding: "3px 4px" },
    // Each on one line: a row too narrow for them all wraps between them.
    ".cm-section-chip, .cm-section-all": { whiteSpace: "nowrap" },
    ".cm-section-chip": {
      display: "inline-flex",
      alignItems: "center",
      gap: "6px",
      padding: "1px 10px 1px 8px",
      fontSize: "0.75rem",
      lineHeight: "20px",
      borderRadius: "999px !important",
      backgroundColor: "color-mix(in srgb, var(--swatch) 14%, transparent) !important",
    },
    ".cm-section-chip::before": { content: '""', width: "7px", height: "7px", borderRadius: "50%", background: "var(--swatch)" },
    ".cm-section-chip[data-summary]::after": { content: "attr(data-summary)", fontVariantNumeric: "tabular-nums", opacity: "0.75" },
    ".cm-section-chip, .cm-section-all, .cm-section-button": {
      border: "none",
      background: "none",
      color: "var(--color-muted)",
      fontFamily: "var(--font-sans)",
      cursor: "pointer",
      borderRadius: "4px",
    },
    ".cm-section-button": { padding: "1px 8px", fontSize: "0.75rem", opacity: "0" },
    // A touch has no hover to show them.
    "@media (hover: none)": { ".cm-section-button": { padding: "6px 10px", opacity: "1" } },
    ".cm-section-retry": { opacity: "1" },
    // The buttons show when the pointer is on the bar, as in other apps.
    ".cm-section-bar-inner:hover .cm-section-button, .cm-section-button:focus-visible": { opacity: "1" },
    ".cm-section-chip:hover, .cm-section-all:hover, .cm-section-button:hover": { color: "var(--color-fg)", backgroundColor: "var(--color-hover)" },
    // Entry headers, bars and hidden sections' chips that a selection takes
    // in (entries.ts, sections.ts): copying or deleting the selection takes
    // them along, so they show it.
    ".cm-entry-header.cm-selected, .cm-section-bar.cm-selected, .cm-section-chip.cm-selected": {
      backgroundColor: "var(--color-selection)",
    },
    // The divider between the sections and the log.
    ".cm-log-divider": { padding: "14px 6px 6px" },
    ".cm-log-divider > div": { borderTop: "1px solid var(--color-line)" },
    // The "new" header above the empty line where a new entry is written (entries.ts).
    ".cm-new-label": { color: "var(--color-accent)" },
    // The time in a muted accent: a warm mark for each entry, quieter than the text.
    // The quiet text's colour, not the accent: a day has a time on every entry and reply,
    // and in the accent they were the page's loudest thing (2026-12-25).
    ".cm-entry-time": { fontWeight: "600", fontVariantNumeric: "tabular-nums", color: "var(--color-muted)", whiteSpace: "nowrap", flexShrink: "0" },
    // Copy link's word, where the time was for a moment (copylink.ts); a note's line, a moment's tint.
    ".cm-link-copied": { fontWeight: "500" },
    ".cm-link-copied-line": { backgroundColor: "color-mix(in srgb, var(--color-accent) 15%, transparent)", transition: "background-color 0.3s" },
    // An entry's time folds its thread (entries.ts), the one way since the chevron went: it says so under the pointer.
    ".cm-entry-time-fold": { cursor: "pointer" },
    ".cm-entry-time-fold:hover": { textDecoration: "underline", textUnderlineOffset: "3px" },
    // The notes an entry is in (TOP-2): a bold "T" in each one's colour, a finger's target on a phone.
    ".cm-note-dots": { display: "inline-flex", alignItems: "center", gap: "3px", alignSelf: "center" },
    ".cm-note-dot": {
      border: "none",
      background: "none",
      padding: "0 1px",
      font: "inherit",
      fontWeight: "800",
      lineHeight: "1",
      cursor: "pointer",
      flexShrink: "0",
      // A larger target than the letter.
      outline: "6px solid transparent",
    },
    ".cm-entry-meta": { opacity: "0.75" },
    // An answer's count of sources and its time (entries.ts): small and muted, on a row of its own
    // under the answer's text, at the left, inside the answer. Until 2026-11-26 it was at the right
    // end of the last row, or under it when that row was full: right over "Reply…", two controls at
    // one place, the wrong one easily taken (the developer). "Reply…" keeps the right end; the list
    // of sources unfolds under the label, from the same left edge.
    // The row of its own is a line break of the label's own, before its words (`::before`), and the
    // label stays inline: as a block it left an empty row under it, for what CodeMirror puts after a
    // widget at a line's end (the developer's screenshots, 2026-11-26).
    ".cm-research-note": { fontSize: "0.8em", color: "var(--color-muted)", whiteSpace: "pre", userSelect: "none", cursor: "default" },
    ".cm-research-note::before": { content: '"\\A"' },
    // With the pages listed under the answer the label unfolds them (answersources.ts):
    // the same muted words, the accent colour with the pointer on it or while the list is open.
    ".cm-research-list": { cursor: "pointer", borderRadius: "4px", padding: isPhone ? "4px 8px 4px 0" : "0" },
    ".cm-research-list:hover, .cm-research-list-open": { color: "var(--color-accent)" },
    // Delete on a header (entries.ts): a trash at its right end, seen on hover (always on a phone, muted);
    // asking, it stays with Delete and Cancel.
    // Nothing under the header yet: nothing to delete (entries.ts).
    // Nor to file in a note.
    ".cm-post-empty :is(.cm-post-delete, .cm-entry-notes)": { display: "none" },
    // At the header's right end, alone.
    ".cm-post-delete": { marginLeft: "auto", display: "inline-flex", gap: "8px", alignItems: "center", fontSize: "0.95em", color: "var(--color-muted)" },
    // With room to hit (the developer, 2026-11-12: two pixels of padding around two letters were
    // hard to click). Always seen from then until 2026-12-13, when the developer chose every
    // control of the header unseen until hover on a computer (`.cm-ask`, above).
    ".cm-entry-notes": { padding: isPhone ? "6px 10px" : "3px 8px", margin: isPhone ? "-6px -7px" : "-3px -6px", border: "none", borderRadius: "6px", background: "transparent", color: "inherit", cursor: "pointer", opacity: isPhone ? "0.6" : "0", fontSize: "1.1em", lineHeight: "1", fontWeight: "700", whiteSpace: "nowrap" },
    ".cm-entry-header:hover .cm-entry-notes, .cm-entry-notes:focus-visible": { opacity: "0.8" },
    ".cm-entry-notes:hover": { opacity: "1", color: "var(--color-fg)", background: "var(--color-hover)" },
    // A thread kept out of routing (TOP-11): the button struck through, so it shows why no "T" comes.
    ".cm-entry-notes-off": { textDecoration: "line-through" },
    ".cm-post-trash": { padding: isPhone ? "6px 8px" : "0 2px", margin: isPhone ? "-6px -6px" : "0", border: "none", background: "transparent", color: "inherit", cursor: "pointer", opacity: isPhone ? "0.6" : "0", lineHeight: "1" },
    ".cm-entry-header:hover .cm-post-trash, .cm-post-trash:focus-visible": { opacity: "0.8" },
    ".cm-post-trash:hover": { opacity: "1", color: "var(--color-fg)" },
    ".cm-post-confirm, .cm-post-cancel": { padding: "0 8px", borderRadius: "999px", cursor: "pointer", fontSize: "inherit", lineHeight: "1.6", whiteSpace: "nowrap", flexShrink: "0" },
    // Asking, the header's other controls give it their room (the developer's
    // finding, 2026-11-07: on the phone the time and the buttons broke up).
    ".cm-entry-header:has(.cm-post-asking) :is(.cm-entry-notes, .cm-ask, .cm-note-dots)": { display: "none" },
    ".cm-post-confirm": { border: "1px solid var(--color-danger)", color: "var(--color-danger)", background: "transparent" },
    ".cm-post-cancel": { border: "1px solid var(--color-line)", color: "var(--color-muted)", background: "transparent" },
    ".cm-entry-edited": { display: "inline-flex", alignSelf: "center", opacity: "0.6", cursor: "default" },
    // The "Merge" button (entries.ts): drawn over the right end of the first
    // line of selected text, so it takes no room in the text. Accent colours,
    // which both themes define, so it stands out from the selection.
    ".cm-line:has(> .cm-merge-button)": { position: "relative" },
    ".cm-merge-button": {
      position: "absolute",
      top: "3px",
      right: "2px",
      padding: "1px 10px",
      borderRadius: "4px",
      border: "none",
      fontSize: "0.75rem",
      lineHeight: "18px",
      fontFamily: "var(--font-sans)",
      fontWeight: "600",
      backgroundColor: "var(--color-accent)",
      color: "var(--color-bg)",
      boxShadow: "0 1px 3px rgba(0, 0, 0, 0.25)",
      cursor: "pointer",
    },
    ".cm-merge-button:hover": { filter: "brightness(1.1)" },
    // Image links (images.ts): drawn as the image's name, which shows or
    // hides it; a shown image sits under its line, with a trash button on
    // its corner that takes the link out.
    // One line, the name cut short with "…": Android draws the caret after
    // a wrapped name at its wrap, in the middle of the name.
    ".cm-image-link": {
      display: "inline-flex",
      alignItems: "baseline",
      verticalAlign: "bottom",
      whiteSpace: "nowrap",
      color: "var(--color-link)",
      cursor: "pointer",
      borderRadius: "3px",
      userSelect: "none",
      WebkitUserSelect: "none",
    },
    ".cm-image-name": { overflow: "hidden", textOverflow: "ellipsis", maxWidth: "14em" },
    ".cm-image-link:hover": { backgroundColor: "var(--color-hover)" },
    // A file for the agent (uploads.ts): a quiet chip, its name and size;
    // nothing to open. Its trash is muted until the pointer is on the chip.
    ".cm-upload": {
      display: "inline-flex",
      alignItems: "center",
      gap: "0.35em",
      verticalAlign: "bottom",
      whiteSpace: "nowrap",
      padding: "0 0.45em",
      border: "1px solid var(--color-line)",
      borderRadius: "999px",
      backgroundColor: "var(--color-panel)",
      fontSize: "0.92em",
      userSelect: "none",
      WebkitUserSelect: "none",
    },
    ".cm-upload svg": { flexShrink: "0", color: "var(--color-muted)" },
    ".cm-upload-name": { overflow: "hidden", textOverflow: "ellipsis", maxWidth: "16em" },
    ".cm-upload-size": { color: "var(--color-muted)", fontSize: "0.9em" },
    ".cm-upload-gone .cm-upload-name": { color: "var(--color-muted)", textDecoration: "line-through" },
    ".cm-upload-remove": { display: "inline-flex", alignItems: "center", padding: "2px", borderRadius: "3px", opacity: "0.45", cursor: "pointer" },
    ".cm-upload:hover .cm-upload-remove, .cm-upload-remove:hover": { opacity: "1", backgroundColor: "var(--color-hover)" },
    ".cm-image": { padding: "4px 2px 8px 6px" },
    ".cm-image-item": { position: "relative", display: "block", width: "fit-content", maxWidth: "100%" },
    // On the photo itself, whatever its colours: white on a dark disc, big
    // enough for a finger; a trash icon, so it doesn't read as closing.
    ".cm-image-remove": {
      position: "absolute",
      top: "6px",
      right: "6px",
      width: "30px",
      height: "30px",
      borderRadius: "50%",
      display: "flex",
      alignItems: "center",
      justifyContent: "center",
      color: "white",
      backgroundColor: "rgb(0 0 0 / 0.45)",
      cursor: "pointer",
    },
    ".cm-image-remove:hover": { backgroundColor: "rgb(0 0 0 / 0.7)" },
    ".cm-image img": {
      display: "block",
      maxWidth: "100%",
      maxHeight: "70vh",
      borderRadius: "4px",
      cursor: "zoom-in",
    },
    // An agent's picture is small. In a reply a picture is inside the
    // thread's line, as the reply's text is (`.cm-reply-line`), and an
    // agent's in its line and tint (`.cm-agent-line`).
    ".cm-image-agent img": { maxWidth: "min(100%, 420px)", maxHeight: "300px" },
    ".cm-image-reply": { marginLeft: "var(--thread-indent)", paddingLeft: "16px", borderLeft: "2px solid var(--thread-line)" },
    ".cm-image-agent.cm-image-reply": {
      borderLeftColor: "color-mix(in srgb, var(--color-link) 45%, var(--color-line))",
      backgroundColor: "color-mix(in srgb, var(--color-link) 5%, transparent)",
    },
    ".cm-image-warning": {
      marginLeft: "8px",
      fontSize: "0.75em",
      color: "var(--color-warning)",
    },
    // Rendered markdown (markup.ts): a quote's `>` becomes a bar, a list
    // bullet a dot.
    ".cm-md-quote": { borderLeft: "3px solid var(--color-muted)", paddingLeft: "12px" },
    ".cm-md-bullet": { color: "var(--color-muted)" },
    // A list's item after its first (markup.ts): room above it, inside the line, so a thread's bar and a section's card run on.
    ".cm-line.cm-md-item": { paddingTop: "0.35em" },
    // A reminder's context link, as an icon (markup.ts).
    ".cm-md-context": {
      display: "inline-flex",
      verticalAlign: "-0.1em",
      marginLeft: "0.3em",
      padding: "1px 3px",
      border: "none",
      borderRadius: "4px",
      background: "none",
      color: "var(--color-link)",
      cursor: "pointer",
    },
    ".cm-md-context:hover": { backgroundColor: "var(--color-hover)" },
    // Where a link goes, after its words in a note's document (markup.ts): small and muted.
    // In the link's colour, a little lighter: muted grey, it read as disabled
    // beside its link (the developer's screenshot, 2026-11-23).
    // On a phone it takes no tap of its own: at a line's end it sat where a finger aims to write on, and
    // opened the link even while writing (the developer, from the phone, 2026-12-09). A tap on it goes to
    // the text under it, where it counts as the link's words (`drawnAt` in links.ts): it opens the link
    // by the words' own rule, while reading.
    // Where a link goes (markup.ts). On a phone, after the words and always there. On a
    // computer it takes no room in the line and is drawn only while the pointer is in its
    // paragraph, small and raised at the link's end as a footnote's mark is: three kinds
    // of icon after the links of a sentence were noise in running text (2026-12-25).
    ".cm-link-kind": isPhone
      ? { display: "inline-flex", verticalAlign: "-0.05em", marginLeft: "0.25em", color: "color-mix(in srgb, var(--color-link) 80%, transparent)", cursor: "pointer", pointerEvents: "none" }
      : { display: "inline-block", position: "relative", width: "0", height: "0", color: "color-mix(in srgb, var(--color-link) 80%, transparent)", cursor: "pointer" },
    ...(isPhone
      ? {}
      : {
          ".cm-link-kind svg": { position: "absolute", left: "1px", bottom: "0.5em", width: "0.7em", height: "0.7em", padding: "2px", boxSizing: "content-box", opacity: "0", transition: "opacity 120ms" },
          ".cm-line:hover .cm-link-kind svg": { opacity: "1" },
        }),
    ".cm-link-kind:hover": { color: "var(--color-link)" },
    // A request's `//` (markup.ts): a sparkle in the agent's blue.
    ".cm-md-ask": { display: "inline-flex", verticalAlign: "-0.1em", marginRight: "0.35em", color: "var(--color-link)" },
    // Checklist boxes (markup.ts); a ticked item's text looks done.
    ".cm-md-checkbox": {
      margin: "0 2px 0 0",
      verticalAlign: "middle",
      accentColor: "var(--color-accent)",
      cursor: "pointer",
    },
    ".cm-md-checkbox:disabled": { cursor: "default" },
    // Done items fade, struck through only faintly: they shouldn't be the loudest lines.
    ".cm-md-done": {
      color: "color-mix(in srgb, var(--color-muted) 80%, transparent)",
      textDecoration: "line-through",
      textDecorationColor: "color-mix(in srgb, var(--color-muted) 45%, transparent)",
    },
    // A table off the cursor (tables.ts), drawn as a grid. Spacing as
    // padding: CodeMirror doesn't count a block widget's margins.
    ".cm-table": { padding: "4px 0 8px", overflowX: "auto" },
    ".cm-table table": { borderCollapse: "collapse" },
    ".cm-table th, .cm-table td": {
      border: "1px solid var(--color-line)",
      padding: "3px 10px",
      minWidth: "3em",
      textAlign: "left",
      verticalAlign: "top",
      cursor: "text",
    },
    ".cm-table th": { fontWeight: "600", backgroundColor: "var(--color-panel)" },
    ".cm-table code": { color: "var(--color-code)", fontFamily: "var(--font-mono)" },
    ".cm-table-link": { color: "var(--color-link)" },
    // Spelling (spelling.ts).
    ".cm-misspelled": { textDecoration: "underline wavy var(--color-misspelled)", textDecorationSkipInk: "none", textUnderlineOffset: "3px" },
    // A search result's matches (searchmarks.ts).
    // What changed in a note's document since I last read it (TOP-10): a quiet bar at the line's left.
    ".cm-changed": { boxShadow: "inset 3px 0 0 color-mix(in srgb, var(--color-accent) 60%, transparent)" },
    // A note's summary, its document's first paragraph (TC-8, notesummary.ts): muted, indented, the agent's icon in the room it leaves, its note under it.
    ".cm-note-summary": { color: "var(--color-muted)", paddingLeft: "28px !important", position: "relative", fontSize: "0.9em" },
    // The page's own element under the scope line (`noteslot.ts`): the app's text size, not the document's.
    // It takes the document's width and never sets it: its rows are single lines that don't wrap (they end in "…"),
    // and as wide as their text they widened the whole page, off a phone's screen, the title row and the scope
    // line with them (the developer's screenshot from the phone, 2026-12-03: "obvious problem"). `width: 0` with
    // `min-width: 100%` gives it no width of its own to ask for and then all there is.
    // Its own white space too: the editor keeps a document's line breaks as written (`pre-wrap`), and inherited
    // here, the break after each post's HTML was drawn as an empty line between the posts of an opened log.
    ".cm-note-slot": { fontSize: "0.8em", lineHeight: "1.5", paddingBottom: "0.6em", width: "0", minWidth: "100%", boxSizing: "border-box", overflow: "hidden", whiteSpace: "normal" },
    // Not drawn as a quote: the icon marks it.
    ".cm-note-summary.cm-md-quote": { borderLeft: "none" },
    // The agent's icon: a tap on it opens the note under the summary.
    ".cm-note-summary-mark": { position: "absolute", left: "0", top: "0.1em", width: "22px", height: "22px" },
    ".cm-note-summary-mark, .cm-note-summary-refresh": {
      display: "grid", placeItems: "center",
      border: "none", borderRadius: "5px", background: "transparent", color: "var(--color-muted)", opacity: "0.75", cursor: "pointer", padding: "0",
    },
    ".cm-note-summary-mark:hover, .cm-note-summary-mark[aria-expanded=true]": { opacity: "1", color: "var(--color-fg)", backgroundColor: "var(--color-panel)" },
    ".cm-note-summary-mark svg": { width: "15px", height: "15px" },
    // The note: a tinted, outlined card in smaller words, so it doesn't read as more of the summary
    // (the developer, 2026-11-12: the two were hard to tell apart). The refresh icon at its bottom right.
    ".cm-note-summary-note": {
      margin: "4px 0 10px 28px", padding: "7px 8px 7px 11px", display: "flex", flexWrap: "wrap", justifyContent: "flex-end", alignItems: "flex-end", gap: "6px 8px",
      fontSize: "0.8em", lineHeight: "1.45", color: "var(--color-fg)",
      backgroundColor: "var(--color-float)", border: "1px solid color-mix(in srgb, var(--color-accent) 35%, var(--color-line))", borderRadius: "6px",
    },
    ".cm-note-summary-note > span": { flex: "1 1 14em", minWidth: "0" },
    // A line of mine (TC-9): a pin in the Bot's place, in the accent.
    ".cm-note-summary-mine": { color: "var(--color-accent)", opacity: "0.9" },
    // "Let <agent> keep it", on the note of a line of mine: a quiet text button beside the refresh icon.
    ".cm-note-summary-give": {
      flexShrink: "0", border: "1px solid color-mix(in srgb, var(--color-accent) 35%, var(--color-line))", borderRadius: "5px", background: "transparent",
      color: "var(--color-fg)", font: "inherit", padding: "2px 8px", cursor: "pointer", whiteSpace: "nowrap",
    },
    ".cm-note-summary-give:hover": { backgroundColor: "var(--color-hover)" },
    ".cm-note-summary-refresh": { flexShrink: "0", width: "26px", height: "26px", color: "var(--color-fg)" },
    ".cm-note-summary-refresh:hover:not(:disabled)": { opacity: "1", backgroundColor: "var(--color-hover)" },
    ".cm-note-summary-refresh:disabled": { cursor: "default" },
    ".cm-note-summary-refresh svg": { width: "16px", height: "16px" },
    ".cm-note-summary-refreshing svg": { animation: "cm-note-summary-spin 1s linear infinite" },
    "@keyframes cm-note-summary-spin": { to: { transform: "rotate(360deg)" } },
    ".cm-search-hit": {
      backgroundColor: "var(--color-search-hit)",
      borderRadius: "2px",
    },
    ".cm-panels": {
      backgroundColor: "var(--color-panel)",
      color: "var(--color-fg)",
      borderColor: "var(--color-line)",
    },
  },
);

/**
 * Whether the theme is dark, which CodeMirror's own default styles (search
 * matches, for example) follow. In a compartment, so it can change while a
 * day is open.
 */
const darkness = new Compartment();
/** The clock times are shown on (clock.ts), so the headers are drawn again when it changes. */
const clockSetting = new Compartment();

// Maps syntax-tree node types to styles. Off the lines being edited the
// markers are hidden (markup.ts); there the styled text is all that shows.
const highlight = HighlightStyle.define([
  { tag: tags.heading1, fontSize: "1.7em", fontWeight: "700" },
  { tag: tags.heading2, fontSize: "1.4em", fontWeight: "700" },
  { tag: tags.heading3, fontSize: "1.2em", fontWeight: "600" },
  { tag: [tags.heading4, tags.heading5, tags.heading6], fontWeight: "600" },
  { tag: tags.strong, fontWeight: "700" },
  { tag: tags.emphasis, fontStyle: "italic" },
  { tag: tags.strikethrough, textDecoration: "line-through" },
  { tag: [tags.link, tags.url], color: "var(--color-link)" },
  // No ligatures: notes should show `<!--` and `->` as typed, not as arrows.
  {
    tag: tags.monospace,
    fontFamily: "var(--font-mono)",
    fontSize: "0.9em",
    fontVariantLigatures: "none",
    color: "var(--color-code)",
  },
  { tag: tags.quote, color: "var(--color-muted)" },
  // The markup characters themselves: #, *, >, -, ``` and so on.
  { tag: [tags.processingInstruction, tags.contentSeparator, tags.labelName], color: "var(--color-muted)" },
]);

type Props = {
  /** The day this is (`YYYY-MM-DD`), for edit stamps. */
  date: string;
  file: FileText;
  /** Today's tool sections that get no refresh button (nothing to refresh from). */
  noRefresh: string[];
  /** What an emptied section starts again with, by section id: the template's text for it. */
  starts?: Record<string, string>;
  /** Start with the cursor after the last line (today, where new entries go). */
  cursorAtEnd: boolean;
  /** Take the keyboard focus on mount (not while the day list has it). */
  autoFocus: boolean;
  /**
   * Set when this is today (`YYYY-MM-DD`): Ctrl+Enter starts a new entry, and
   * so does typing at the end after a pause (`autoEntries`).
   */
  entryDate?: string;
  /** The journal's day start (an hour), read when needed: it can change while mounted. */
  dayStart: () => number;
  /** Set to the live editor while mounted, so the parent can read the text. */
  viewRef: RefObject<EditorView | null>;
  /** An edit; `sent` when it sends a post to the agent (`sending` in entries.ts), to be saved and synced at once. */
  onChange: (sent: boolean) => void;
  /**
   * Saves what was typed now, before a suggestion approved or rejected is
   * told resolved: the pod sees the note as approved before the suggestion
   * gone (the developer's split of 2026-12-04: resolved at once and saved
   * a moment later, a move settled in between and lost both copies).
   */
  saveFirst?: () => Promise<void>;
  /** Shows a message about something that went wrong (a dropped file that isn't an image). */
  onError: (message: string) => void;
  /** The theme in effect is dark. Unlike the other props, followed while mounted. */
  dark: boolean;
  /** Times on the 12-hour clock (clock.ts). Like `dark`, followed while mounted. */
  twelveHour?: boolean;
  /** Which sections are hidden, on every day. Like `dark`, followed while mounted. */
  sectionView: SectionView;
  /** Called when the user hides or shows sections. */
  onSectionView: (view: SectionView) => void;
  /** Who writes replies, by id (`by a1`): the agent's name. Like `dark`, followed while mounted. */
  authors?: Record<string, string>;
  /** What starts a post that asks the agent, its name as it is now (markup.ts, the sparkle). */
  triggers?: string[];
  /** The day's entries in a note (TOP-2), by creation time: a dot each in the entry's header. */
  noteDots?: Record<string, NoteDot[]>;
  /** Opens a note, from a dot. */
  onOpenNote?: (name: string) => void;
  /** A day: the notes button in an entry's header (its creation time, first words, the button's place). */
  onEntryNotes?: OpenEntryNotes;
  /** A note's "T" held or right-clicked: its note, the entry's creation time, the "T"'s place. */
  onNoteDotMenu?: (note: string, created: string, at: DOMRect) => void;
  /** Called when a thread's view opens or closes (entries.ts), and with `false` on unmount. */
  onThread?: (open: boolean) => void;
  /** A note's thread: the foot line's other parts, drawn on its comments' line (entries.ts, `FootPart`). */
  footParts?: FootPart[];
  /** A press on the foot line: a part's key, or `comments`. */
  onFootPress?: (key: string) => void;
  /** Whether the thread draws the foot line (it has a post); the page draws it otherwise. */
  onFootDrawn?: (drawn: boolean) => void;
  /** The day ended while a post was being written, which stays writable until left (`true`), or it froze (`false`). */
  onGrace?: (open: boolean) => void;
  /** Whether the day has an addendum (past-days epic, PD-3), on opening and when it changes: the header's icon. */
  onAddendum?: (has: boolean) => void;
  /** Whether a past day's addendum thread is open in the thread view: new replies start there (PD-3). */
  onAddendumThread?: (open: boolean) => void;
  /** Starts a new entry (today only): the "+" button, on a phone while the keyboard is down. */
  onNewEntry?: () => void;
  /**
   * The round buttons in the bottom-left corner (`PaneButtons`): the other
   * places a tap away, and the workflows' sign (the developer, 2026-11-08).
   * Unset where they don't belong (a template, a memory file, or the pane
   * already open).
   */
  corner?: Corner;
  /** Called once the editor is mounted, after the cursor is placed (a search result is revealed then). */
  onReady?: (view: EditorView) => void;
  /** Opens a link to a day of the journal (`2026-10-12.md#09:12`), clicked in the note. */
  onDayLink?: (link: DayLink) => void;
  /**
   * Set when this is a daily template rather than a day: the built-in
   * tools' titles by name, and the problems found in it as opened. A
   * template has no entries, sections that run, or images; its markers stay
   * plain text (templates.ts).
   */
  template?: { name: string; tools: Map<string, string>; problems: TemplateProblem[] };
  /**
   * Set when this is a reminder list rather than a day (REM-2): its name.
   * Its reminders are kept in order (reminders.ts); no entries, sections
   * or images.
   */
  list?: string;
  /**
   * Set when this is one of the agent's memory files (MEM-4): its name.
   * Plain markdown, its links to days one folder down; no entries,
   * sections or images.
   */
  memory?: string;
  /** For a week's plan (plan.ts): today's date, whose card says so and before which the days are dimmed. */
  planToday?: string;
  /** On a week's plan: which of its emojis each weekday shows, and what keeps a pick. */
  dayEmoji?: number[];
  onDayEmoji?: (picks: number[]) => void;
  /**
   * Set when this is a note's document (topics epic): its name. Plain
   * markdown, as a memory file is: its links to days one folder down.
   */
  note?: string;
  /**
   * Set when this is an article in the reader (docs/epics/reader.md): its
   * name. Read only, with its pictures and tables drawn; a plain click
   * opens a link, as in any text I can't change.
   */
  article?: string;
  /**
   * A note's document: the day whose attachments keep the images added to
   * it (today), linked from the note as `../attachments/…`.
   */
  imagesTo?: string;
  /** A note's title, for a link to it (Copy link); its name when it has none. */
  noteTitle?: string;
  /**
   * A note's document (not an index's): its summary at the top shown
   * as the agent's to keep current, and a placeholder while it is empty
   * (TC-8, `notesummary.ts`). The agent's name.
   */
  summaryBy?: string;
  /** An element of the page's, placed under a note's scope line (`noteslot.ts`): the logs proposed in its New. */
  slot?: HTMLElement;
  /** A note's times in words, at the bottom right of its document (notetimes.ts); empty for none. */
  foot?: string;
  /** The pod's rewrite of the summary now, behind the icon under the agent's (none without a pod). */
  refreshSummary?: RefreshSummary;
  /** Asks the pod whose a note's line is, the agent's or mine, and hands mine back (TC-9, notesummary.ts). */
  summaryOwner?: SummaryOwner;
  /** Opens a link to the agent's memory file (`memory/About%20me.md`). */
  onFileLink?: (file: JournalFile) => void;
  /**
   * Set when this is a note's threads (docs/epics/note-threads.md): the
   * note's name. `date` is then the file's key (`notes/<name>/threads`),
   * which stands for a day's date in the editor and the answers; one thread
   * is open, as a thread's view on a day, and `imagesTo` is where its images
   * are kept.
   */
  threadsOf?: string;
  /**
   * As tall as its text, with no scrolling of its own: the page around it
   * scrolls (flow.ts), as a note's document and its thread do as one. The
   * corner buttons and the way back to the top are then the page's to draw.
   */
  flow?: boolean;
  /** Read only whatever its file: an archived note's thread. */
  frozen?: boolean;
  /**
   * A note's document whose page takes comments: the text selected, and the
   * heading it is under, for a comment on it (comment.ts). Read as the menu
   * opens, so a note that gets or loses its comments is followed.
   */
  onCommentOn?: (quote: string, heading: string | null) => void;
  /** "Post selection to today" in the menu, for a note's document and an article: the selection and the heading over it. */
  onPostOn?: (quote: string, heading: string | null) => void;
};

/**
 * One CodeMirror instance for one opened day. Props are read once, at mount:
 * the parent gives each opened day a new React `key`, which discards this
 * component and mounts a fresh one (with its own undo history) instead of
 * updating it. The document lives inside CodeMirror, not in React state.
 */
/** Whether the day has an addendum's thread. */
const hasAddendum = (state: EditorState) => addendumRanges(state).length > 0;

/**
 * Whether the cursor's line was on the screen while the window was `height` high: only then does it stay in sight as
 * the keyboard comes up. One left elsewhere, as in a note never tapped in, isn't where I am (2026-12-26: a long press
 * on a word took a note to its top).
 */
function cursorSeen(view: EditorView, height: number): boolean {
  const at = view.coordsAtPos(view.state.selection.main.head);
  return at !== null && at.bottom >= 0 && at.top <= height;
}

export function Editor({
  date,
  file,
  noRefresh,
  starts,
  cursorAtEnd,
  autoFocus,
  entryDate,
  dayStart,
  viewRef,
  onChange,
  saveFirst,
  onError,
  dark,
  twelveHour = false,
  sectionView,
  onSectionView,
  authors,
  noteDots,
  triggers,
  onOpenNote,
  onNoteDotMenu,
  onEntryNotes,
  onThread,
  footParts,
  onFootPress,
  onFootDrawn,
  onGrace,
  onAddendum,
  onAddendumThread,
  onNewEntry,
  corner,
  template,
  onReady,
  onDayLink,
  list,
  memory,
  planToday,
  dayEmoji,
  onDayEmoji,
  note,
  noteTitle,
  imagesTo,
  summaryBy,
  slot,
  foot,
  refreshSummary,
  summaryOwner,
  onFileLink,
  threadsOf,
  article,
  flow = false,
  frozen = false,
  onCommentOn,
  onPostOn,
}: Props) {
  // The newest keeper of an emoji pick: the editor is made once.
  const onDayEmojiRef = useRef(onDayEmoji);
  onDayEmojiRef.current = onDayEmoji;
  const commentOnRef = useRef(onCommentOn);
  commentOnRef.current = onCommentOn;
  const postOnRef = useRef(onPostOn);
  postOnRef.current = onPostOn;
  /** Not a day: a template, a reminder list or a memory file, with no images, entries or sections. */
  const noImages = template
    ? NO_IMAGES_IN_TEMPLATE
    : list !== undefined
      ? NO_IMAGES_IN_LIST
      : memory !== undefined
        ? planOfFile(memory) ? NO_IMAGES_IN_PLAN : NO_IMAGES_IN_MEMORY
        : null;
  /** The day whose attachments keep an added image: this day, or a note's today. */
  // A ref: the handlers below are set up once, and a note's today moves on at midnight.
  const addTo = useRef("");
  addTo.current = note !== undefined || threadsOf !== undefined ? (imagesTo ?? "") : date;
  /** Not a day, so no runs, answers or conflicts of a day. */
  const notADay = Boolean(template) || list !== undefined || memory !== undefined || note !== undefined || article !== undefined;
  /**
   * Whose conflicts and suggestions the editor shows: the day's, a note
   * document's (`notes/<name>`, TOP-5), or a template's or a skill's,
   * where a change the agent drafted waits (`.todayd/templates/<name>`,
   * `skills/<name>`).
   */
  /** A skill, or Facts with a fact past its day to forget or keep. */
  const suggested = takesSuggestions(memory);
  const conflictsKey = note !== undefined ? `notes/${note}` : template ? `.todayd/templates/${template.name}` : suggested ? fileKey(memory!) : date;
  /** In a folder of the journal: its links to days start with `../`. */
  const oneDown = list !== undefined || memory !== undefined || note !== undefined || article !== undefined;
  const host = useRef<HTMLDivElement>(null);
  const [dragging, setDragging] = useState(false);
  /** Scrolled far enough down a long day that going back up by hand is tedious. */
  const [farDown, setFarDown] = useState(false);
  /** The note has the focus: being edited, so the way back to the top stays out of the way. */
  const [editing, setEditing] = useState(false);
  // On a phone, typing in a field outside the editor (a waiting log's note
  // on a note's page): the keyboard is up as when editing.
  const [typingElsewhere, setTypingElsewhere] = useState(false);
  useEffect(() => {
    if (!isPhone) return;
    const follow = () => {
      const el = document.activeElement;
      setTypingElsewhere(el instanceof HTMLTextAreaElement || (el instanceof HTMLInputElement && !["checkbox", "radio", "button", "submit", "range", "color", "file"].includes(el.type)));
    };
    // After the focus has moved: on focusout the next element isn't the active one yet.
    const later = () => setTimeout(follow);
    document.addEventListener("focusin", follow);
    document.addEventListener("focusout", later);
    follow();
    return () => {
      document.removeEventListener("focusin", follow);
      document.removeEventListener("focusout", later);
    };
  }, []);

  // Files dropped on the window. Tauri reports them with their paths (the
  // browser's own drop event doesn't give paths); Rust copies each image
  // into the day's attachments and the links go in at the cursor, wherever
  // in the window the files were dropped.
  useEffect(() => {
    const unlisten = getCurrentWebview().onDragDropEvent(({ payload }) => {
      setDragging(payload.type === "enter" || payload.type === "over");
      const view = viewRef.current;
      if (payload.type !== "drop" || !view) return;
      if (noImages) {
        onError(t(noImages));
        return;
      }
      if (view.state.readOnly || frozenAt(view.state, view.state.selection.main.head)) {
        onError(READ_ONLY_IMAGES);
        return;
      }
      // A note asks nothing of the agent by a file: its files, and its thread's, are images only.
      addImages(viewRef, note !== undefined || threadsOf !== undefined ? api.addImageFiles(addTo.current, payload.paths) : api.addFiles(addTo.current, payload.paths), onError);
    });
    return () => void unlisten.then((stop) => stop());
  }, []);

  useEffect(() => {
    // On today; and in a past day's addendum thread, a new reply (PD-3):
    // `startEntry` checks which.
    const onNewEntry = (view: EditorView) => {
      if (view.state.readOnly || (!entryDate && !addendumOpen(view.state))) return false;
      return startEntry(view, entryDate ?? date, dayStart());
    };

    // Pasting an image (a screenshot, an image copied in a browser): when
    // the clipboard has no plain text, Rust reads the clipboard (WebKitGTK
    // doesn't hand images to the page), keeps the image as `pasted-HHMM.png`
    // in the day's attachments, and its link goes in at the cursor, as for a
    // drop. Anything with plain text pastes as usual.
    const pasteImage = EditorView.domEventHandlers({
      paste(event, view) {
        if (event.clipboardData?.types.includes("text/plain")) return false;
        event.preventDefault();
        if (noImages) {
          onError(t(noImages));
          return true;
        }
        if (view.state.readOnly || frozenAt(view.state, view.state.selection.main.head)) {
          onError(READ_ONLY_IMAGES);
          return true;
        }
        api
          .pasteImage(addTo.current)
          .then((added) => {
            if (added && viewRef.current === view) insertImageLinks(view, [added.markdown]);
          })
          .catch((e) => onError(t("Not pasted: {error}", { error: isApiError(e) ? e.message : String(e) })));
        return true;
      },
    });

    // Right-click opens our menu (ContextMenu.tsx) instead of WebKit's. As
    // in other text apps, a right-click outside the selection first moves
    // the cursor there, so the menu acts on what was clicked.
    const contextMenu = EditorView.domEventHandlers({
      contextmenu(event, view) {
        // A phone's long press is its own: it selects the word.
        if (isPhone) return false;
        event.preventDefault();
        const pos = view.posAtCoords({ x: event.clientX, y: event.clientY });
        const inSelection = view.state.selection.ranges.some((r) => pos !== null && pos >= r.from && pos <= r.to);
        if (pos !== null && !inSelection && view.contentDOM.contains(event.target as Node)) {
          view.dispatch({ selection: { anchor: pos } });
        }
        const word = pos === null ? null : misspelledAt(view, pos);
        // The app's own menu (ContextMenu.tsx); no Mark Done (the developer, 2026-11-21: "useless": the header's check does it).
        openContextMenu({
          view,
          x: event.clientX,
          y: event.clientY,
          spelling: word ? { word, corrections: correctionsFor(word.text) ?? [] } : null,
          link: selectedLink(view.state),
          linkInNotes: note !== undefined,
          onOpenLink: (target) =>
            void openTarget(target, (link) => onDayLink?.(link), oneDown, onFileLink, note !== undefined).catch((err) => onError(isApiError(err) ? err.message : String(err))),
          // Kept and read here: App's to do (the pod fetches the page), told by an event the window hears.
          onReadHere: (target) => view.dom.dispatchEvent(new CustomEvent(READ_HERE_EVENT, { detail: target, bubbles: true })),
          onComment: commentOnRef.current && selectedText(view.state) ? () => commentOnRef.current?.(selectedText(view.state), headingAt(view.state, view.state.selection.main.from)) : undefined,
          onPost: postOnRef.current && selectedText(view.state) ? () => postOnRef.current?.(selectedText(view.state), headingAt(view.state, view.state.selection.main.from)) : undefined,
          copy: copyLabel(view.state),
          onCopyLink: () => void copyLinkAt(view, view.state.selection.main.head, onError),
          table: inTable(view.state),
        });
        return true;
      },
    });

    // Refresh (and Retry) on a section's bar: tools run for today only.
    // An edited section asks first (dialog.tsx); tool writes are not undo
    // steps, so the question is the safeguard.
    const refreshSection = async (view: EditorView, id: string) => {
      const question = refreshQuestion(view.state, id);
      if (question && !(await ask({ title: t("Replace this section?"), message: question, ok: t("Replace"), cancel: t("Keep it") }))) return;
      if (viewRef.current !== view) return;
      beginRefresh(view, id);
      try {
        await api.refreshSection(date, id);
      } catch (e) {
        if (viewRef.current === view) showRunError(view, id, isApiError(e) ? e.message : String(e));
      }
    };

    // A colour picked on today's bar also goes into the template, so the
    // next days keep it; the day's marker is changed by the editor.
    const colorPicked = (id: string, color: string) =>
      api.setTemplateColor(id, color).catch((e) => onError(isApiError(e) ? e.message : String(e)));

    // A conflict accepted (the editor changed the day) or rejected leaves
    // its file; the rest are loaded again.
    const conflictResolved = (view: EditorView, pending: PendingConflict) =>
      (saveFirst?.() ?? Promise.resolve())
        .then(() => api.resolveConflict(pending.path, pending.conflict))
        .then(() => loadConflicts(view, conflictsKey))
        .then(() => {})
        .catch((e) => onError(isApiError(e) ? e.message : String(e)));

    // Clear completed on a list: asks first, as it deletes them from the file.
    const clearCompleted = async (view: EditorView) => {
      const ok = await ask({
        title: t("Clear completed reminders?"),
        message: keysHere(t("The ticked reminders are deleted from the list. Ctrl+Z brings them back while the list is open.")),
        ok: t("Clear completed"),
        cancel: t("Keep them"),
      });
      if (!ok || viewRef.current !== view) return;
      const changes = await api.clearCompletedList(view.state.sliceDoc());
      if (viewRef.current === view && changes.length) view.dispatch({ changes, userEvent: "delete" });
    };

    const state = EditorState.create({
      doc: file.content,
      selection: memory !== undefined && planOfFile(memory) ? { anchor: planStart(file.content) } : undefined,
      extensions: [
        // CodeMirror stores lines without their separators. For a CRLF file,
        // telling it the separator makes `sliceDoc()` write CRLF back out.
        file.line_ending === "crlf" ? EditorState.lineSeparator.of("\r\n") : [],
        EditorState.readOnly.of(file.line_ending === "mixed" || frozen || article !== undefined),
        history(),
        drawSelection(),
        EditorView.lineWrapping,
        markdown({ base: markdownLanguage }),
        syntaxHighlighting(highlight),
        // A day's entries, sections and images; a template's plain markers.
        template
          // Its markers as plain text, and a change the agent drafted, to approve or reject.
          ? [templateMarkers(template.tools, template.problems), conflicts(conflictResolved), offScreenChanges]
          : list !== undefined
            ? reminderList({
                tidy: api.tidyList,
                clearCompleted: (view) => void clearCompleted(view).catch((e) => onError(isApiError(e) ? e.message : String(e))),
                preview: api.linkPreview,
                openContext: (target) =>
                  void api
                    .dayLink(target)
                    .then((link) => link && onDayLink?.(link))
                    .catch((e) => onError(isApiError(e) ? e.message : String(e))),
              })
            : memory !== undefined
              // A skill shows a change the agent drafted to it, to approve or reject; Facts, a fact past its day to forget or keep.
              // A week's plan (plan.ts): its week and days as a day's section cards, all shown; lines changed here and elsewhere at once, to settle.
              ? planOfFile(memory)
                ? [sections, sectionDay.of({ today: false, noRefresh: [], refresh: () => {}, plan: { today: planToday ?? "", emoji: dayEmoji, emojiPicked: (picks) => onDayEmojiRef.current?.(picks) } }), planDrag, planRows, conflicts(conflictResolved), offScreenChanges]
                : suggested ? [conflicts(conflictResolved), offScreenChanges] : []
              : article !== undefined
                // An article's pictures and tables, as a note's: its links read from `articles/`.
                ? [images, imageDir.of("articles/"), tables]
              : note !== undefined
                // The agent's write-up of the note's chat (TOP-5), its changes to approve or reject.
                // Its images as a day's are (images.ts), its links read from `notes/` (the developer's finding,
                // 2026-11-19: a screenshot merged in from a log showed as its markdown).
                // Its tables as grids too (the developer's finding, 2026-11-19: a merged table showed as its pipes).
                // Its link to copy, and links pasted in rewritten from `notes/` (copylink.ts).
                ? [conflicts(conflictResolved), offScreenChanges, images, imageDir.of("notes/"), tables, linkHome.of({ note, title: noteTitle || note }), pasteFromRoot]
              : [
              entries,
              // A note's threads: one open, under its document; an empty file says what goes there.
              // One quiet word, as Reply… under a post (the developer, 2026-12-01: the line, in the text's size right
              // under an empty note, read as the place to write the note).
              threadsOf !== undefined
                ? [noteThreads.of(true), placeholder(t("Comment…")), footEvents.of({ press: (key) => footPressRef.current?.(key), drawn: (drawn) => footDrawnRef.current?.(drawn) })]
                : [],
              // A post's link, to copy (copylink.ts); on a phone, a long press on its header (postmenu.ts).
              // Not a post of a note's thread: no link opens one yet.
              threadsOf !== undefined ? [] : linkHome.of({ day: date }),
              // An empty day says what goes there (emptyday.ts); a note's thread has its own word.
              threadsOf !== undefined ? [] : emptyDay,
              postMenu(onError),
              openNoteFacet.of((name) => openNoteRef.current?.(name)),
              noteDotMenuFacet.of((note, created, at) => noteDotMenuRef.current?.(note, created, at)),
              onEntryNotes ? entryNotesFacet.of((created, label, at, routing) => entryNotesRef.current?.(created, label, at, routing)) : [],
              sections,
              sectionDay.of({ today: entryDate === date, noRefresh, starts, refresh: refreshSection, colorPicked, view: sectionView, viewChanged: onSectionView }),
              images,
              uploads,
              tables,
              dayLog({ date, today: entryDate === date, dayStart }),
              // A past day's log can't be changed (PD-1).
              pastDay({ date, dayStart, onGrace }),
              conflicts(conflictResolved),
              answers(
                (answer, instead) =>
                  whenOnline(() => (instead ? api.agentAgainOnTodayds(answer, instead) : api.agentAgain(answer))).catch((e) => onError(isApiError(e) ? e.message : String(e))),
                (answer) => void api.agentStop(answer).catch((e) => onError(isApiError(e) ? e.message : String(e))),
                isOnline,
              ),
              entryDate === date ? sendButtons(api.agentRequests) : [],
              // A workflow's plan: Start, Done, Cancel… under its post (WF-4).
              workflowPlans(),
              mailDrafts(),
              searchMarks,
              changeMarks,
            ],
        hideMarkup,
        // Where a link goes, marked (markup.ts): every link in a note's document, a day's links into the journal.
        // An article's links are the web's, nearly all: marked like a day's, only where one opens in the app.
        note !== undefined ? markLinkKinds.of("all") : article !== undefined ? markLinkKinds.of("journal") : notADay ? [] : markLinkKinds.of("journal"),
        summaryBy !== undefined ? noteSummary(summaryBy, () => refreshSummaryRef.current, () => summaryOwnerRef.current) : [],
        note !== undefined ? noteFoot(footRef.current ?? "") : [],
        slot ? noteSlot(slot) : [],
        // An article isn't my writing: its words aren't checked.
        article !== undefined ? [] : spelling,
        pasteImage,
        contextMenu,
        linkClicks(onError, (link) => onDayLink?.(link), oneDown, onFileLink, article !== undefined ? () => true : inAgentText, note !== undefined, note !== undefined),
        search({ top: true }),
        keymap.of([
          { key: "Mod-Enter", run: (view) => (list !== undefined ? (addReminder(view), true) : onNewEntry(view)) },
          { key: "Enter", run: (view) => list !== undefined && reminderEnter(view) },
          ...formatKeymap,
          // Not the default keymap's Ctrl+/ (it toggles a comment, which would put `<!-- -->` into
          // the note) nor its Ctrl+M (Tab then leaves the note instead of indenting).
          ...defaultKeymap.filter((binding) => binding.key !== "Mod-/" && binding.key !== "Ctrl-m"),
          ...historyKeymap,
          ...searchKeymap,
          indentWithTab,
        ]),
        theme,
        isIOS ? tapCursor() : [],
        isPhone && !isIOS ? heldWord() : [],
        secondPress,
        footRoom,
        // In flow the page scrolls: the editor is as tall as its text, and the page keeps the scrollbar's room.
        // The room under the last line is the page's too, not each editor's.
        // Ahead of the theme above in precedence: listed after it, its rules lost to the theme's, and each editor
        // kept the 40vh of room under its last line (the developer's screenshot, 2026-11-30: a note's thread
        // started most of a screen under its document).
        flow ? Prec.highest(EditorView.theme({ "&": { height: "auto" }, ".cm-scroller": { overflow: "visible", scrollbarGutter: "auto" }, ".cm-content": { paddingBottom: "12px" } })) : [],
        // An article is read, not typed in: a long press selects its words and no keyboard comes up.
        article !== undefined ? EditorView.contentAttributes.of({ inputmode: "none" }) : [],
        // An article is set to be read at length: a narrower column, a little larger, its lines further apart.
        article !== undefined
          ? Prec.highest(
              EditorView.theme({
                ".cm-content": { fontSize: "1.06em", lineHeight: "1.75" },
                // A picture is the article's, shown: not its file's name over it (the developer's screenshot,
                // 2026-12-05: "https-3A-2F-2Fsubstack-post…" in blue above the painting), nor a trash to take it out.
                ".cm-image-link, .cm-image-remove": { display: "none" },
              }),
            )
          : [],
        // A note's comments start where the note's text does: there is no entry over them to be set in from
        // (the developer's screenshot, 2026-11-30: "do we need the indentation"). The bar at their left stays.
        threadsOf !== undefined ? Prec.highest(EditorView.theme({ "&": { "--thread-indent": "0px" }, ".cm-placeholder": { fontSize: "0.8em", color: "var(--color-muted)" } })) : [],
        darkness.of(EditorView.darkTheme.of(dark)),
        clockSetting.of(clockFacet.of(twelveHour)),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) onChange(update.transactions.some((tr) => tr.annotation(sending) === true));
          if (threadOpen(update.state) !== threadOpen(update.startState)) onThread?.(threadOpen(update.state));
          if (update.docChanged && hasAddendum(update.state) !== hasAddendum(update.startState)) onAddendum?.(hasAddendum(update.state));
          if (addendumOpen(update.state) !== addendumOpen(update.startState)) onAddendumThread?.(addendumOpen(update.state));
        }),
      ],
    });
    const view = new EditorView({ state, parent: host.current! });
    viewRef.current = view;
    // A context icon clicked (markup.ts): its link opens, as a Ctrl+click would.
    const openLink = (e: Event) =>
      void openTarget((e as CustomEvent<string>).detail, (link) => onDayLink?.(link), oneDown, onFileLink, note !== undefined).catch((err) => onError(isApiError(err) ? err.message : String(err)));
    view.dom.addEventListener(OPEN_LINK_EVENT, openLink);
    // An article kept or deleted: this text's links to it are marked again.
    const keptNow = () => view.dispatch({ effects: keptChanged.of(null) });
    window.addEventListener(ARTICLES_CHANGED, keptNow);
    // Tool output for this day, starting with what came before the mount.
    const stopRuns = notADay ? () => {} : onSectionRun(date, (event) => applyRun(view, event));
    // The agent's answers in today's threads as it writes them (AGT-3).
    const stopAnswers = notADay ? () => {} : onAgentAnswers(date, (changes, all) => applyAnswers(view, changes, all));
    if (cursorAtEnd) {
      view.dispatch({ selection: { anchor: view.state.doc.length }, scrollIntoView: true });
    }
    if (autoFocus) view.focus();
    // The keyboard opening or the phone unfolding resizes the window: the
    // line being typed stays in sight. The keyboard closing (same width, much
    // taller) ends editing, back to reading. Folding closes the keyboard as
    // the width changes, so then the height is compared with the screen's:
    // without the keyboard only the system bars (about 80px) are missing.
    let size = { width: window.innerWidth, height: window.innerHeight };
    const followWindow = () => {
      const was = size;
      size = { width: window.innerWidth, height: window.innerHeight };
      // Nothing is typed in a text that is only read (an article, a frozen file): no line to keep in
      // sight. A long press mid-article focused it, and this took the page to the cursor, at the
      // article's start (the developer, 2026-12-10).
      if (!view.hasFocus || view.state.readOnly) return;
      // An iPhone ends the editing itself, and hides its keyboard at the first key from one that is attached,
      // which is no end: this stopped the typing there after two letters (2026-12-25).
      const closed = !isIOS && (size.width === was.width ? size.height > was.height + 100 : window.screen.height - size.height < 200);
      if (closed) view.contentDOM.blur();
      else if (size.width !== was.width || cursorSeen(view, was.height)) view.dispatch({ effects: EditorView.scrollIntoView(view.state.selection.main.head, { yMargin: 48 }) });
    };
    if (isPhone) window.addEventListener("resize", followWindow);
    // The way back to the top shows once more than a screen and a half has
    // gone by, so only on a day long enough to need it.
    const stopScroll = flow ? () => {} : onScrolled(view, () => setFarDown(view.scrollDOM.scrollTop > view.scrollDOM.clientHeight * 1.5));
    const onFocus = () => setEditing(true);
    const onBlur = () => setEditing(false);
    view.contentDOM.addEventListener("focus", onFocus);
    view.contentDOM.addEventListener("blur", onBlur);
    // Focused before these listeners were added (autoFocus).
    setEditing(view.hasFocus);
    onAddendum?.(hasAddendum(view.state));
    // A microtask later, and not for a view gone by then: in development
    // React's StrictMode mounts, unmounts and mounts again at once, and what
    // waits for the editor (a link's entry to show) would go to the first,
    // thrown-away view and be lost (the developer, 2026-11-13: a link from a
    // note opened today at its end, not at the entry).
    let gone = false;
    queueMicrotask(() => !gone && onReady?.(view));
    if (!notADay || note !== undefined || template || suggested) loadConflicts(view, conflictsKey).catch((e) => onError(isApiError(e) ? e.message : String(e)));
    return () => {
      gone = true;
      onThread?.(false);
      onAddendumThread?.(false);
      stopRuns();
      stopAnswers();
      window.removeEventListener("resize", followWindow);
      window.removeEventListener(ARTICLES_CHANGED, keptNow);
      stopScroll();
      view.contentDOM.removeEventListener("focus", onFocus);
      view.contentDOM.removeEventListener("blur", onBlur);
      view.dom.removeEventListener(OPEN_LINK_EVENT, openLink);
      view.destroy();
      viewRef.current = null;
    };
  }, []);

  useEffect(() => {
    viewRef.current?.dispatch({ effects: darkness.reconfigure(EditorView.darkTheme.of(dark)) });
  }, [dark]);

  useEffect(() => {
    viewRef.current?.dispatch({ effects: clockSetting.reconfigure(clockFacet.of(twelveHour)) });
  }, [twelveHour]);

  useEffect(() => {
    if (note !== undefined) viewRef.current?.dispatch({ effects: setNoteFoot.of(foot ?? "") });
  }, [foot, note]);

  const footKey = JSON.stringify(footParts ?? []);
  useEffect(() => {
    if (threadsOf !== undefined) viewRef.current?.dispatch({ effects: setFootParts.of(JSON.parse(footKey)) });
  }, [footKey, threadsOf]);

  useEffect(() => {
    if (viewRef.current) followSectionView(viewRef.current, sectionView);
  }, [sectionView]);
  useEffect(() => {
    if (viewRef.current && dayEmoji) followDayEmoji(viewRef.current, dayEmoji);
  }, [dayEmoji]);

  useEffect(() => {
    if (authors) viewRef.current?.dispatch({ effects: setAuthors.of(authors) });
  }, [authors]);

  useEffect(() => {
    if (noteDots) viewRef.current?.dispatch({ effects: setNoteDots.of(noteDots) });
  }, [noteDots]);

  useEffect(() => {
    if (triggers) viewRef.current?.dispatch({ effects: setTriggers.of(triggers) });
  }, [triggers]);

  // Read through a ref by the facet, so a new callback needs no reconfigure.
  const openNoteRef = useRef(onOpenNote);
  openNoteRef.current = onOpenNote;
  const footRef = useRef(foot);
  footRef.current = foot;
  const footPressRef = useRef(onFootPress);
  footPressRef.current = onFootPress;
  const footDrawnRef = useRef(onFootDrawn);
  footDrawnRef.current = onFootDrawn;
  const refreshSummaryRef = useRef(refreshSummary);
  refreshSummaryRef.current = refreshSummary;
  const summaryOwnerRef = useRef(summaryOwner);
  summaryOwnerRef.current = summaryOwner;
  const noteDotMenuRef = useRef(onNoteDotMenu);
  noteDotMenuRef.current = onNoteDotMenu;
  const entryNotesRef = useRef(onEntryNotes);
  entryNotesRef.current = onEntryNotes;

  // On a phone the keyboard would cover it, so it shows only while the
  // keyboard is down; a desktop has the room to show it all the time.
  const newEntryButton = onNewEntry !== undefined && (!isPhone || !editing);

  // Hidden with the keyboard up on a phone, as the "+" is: over the
  // keyboard they sat on the field being typed in and its buttons (the
  // developer, 2026-11-13: on a waiting log's note, over Merge).
  const paneButtons = corner !== undefined && (!isPhone || !(editing || typingElsewhere));

  // While files are dragged over the window, a dashed outline shows they can be dropped.
  // In flow, only the text: the page draws what lies over it.
  if (flow) return <div ref={host} className={`select-text ${dragging ? "outline-2 -outline-offset-4 outline-dashed outline-accent" : ""}`} />;
  return (
    <div className="relative h-full min-h-0">
      <div
        ref={host}
        className={`h-full min-h-0 select-text ${dragging ? "outline-2 -outline-offset-4 outline-dashed outline-accent" : ""}`}
      />
      {paneButtons && corner && <PaneButtons corner={corner} />}
      {/*
        The way back to the top, and the "+". On the desktop they sit just
        right of the text's column (`--page-width` wide, centred), not in the window's
        corner: in a wide window that was far from the text (the developer,
        2026-11-15); a narrow window keeps them 24px from its edge.
      */}
      <div className={`absolute z-10 flex items-center ${isPhone ? "right-4 bottom-4 gap-4" : "right-[max(1.5rem,calc(50%_-_var(--page-width)/2_-_4.5rem))] bottom-6 gap-3"}`}>
        {farDown && !editing && !typingElsewhere && (
          <button
            title={t("Back to the top")}
            aria-label={t("Back to the top")}
            className={`flex items-center justify-center rounded-full border border-accent/30 bg-float/70 text-fg backdrop-blur-md shadow-lg shadow-black/40 hover:brightness-110 ${isPhone ? "size-12" : "size-10"}`}
            onClick={() => viewRef.current?.scrollDOM.scrollTo({ top: 0, behavior: "smooth" })}
          >
            <ArrowUp size={isPhone ? 22 : 18} />
          </button>
        )}
        {/* As in other phone apps: a new entry is one tap away, with the keyboard down too. Focusing in the tap opens the keyboard. The desktop has it too, next to Ctrl+Enter. */}
        {newEntryButton && (
          <button
            title={isPhone ? (list !== undefined ? t("New reminder") : t("New entry")) : list !== undefined ? t("New reminder ({keys})", { keys: keysHere("Ctrl+Enter") }) : t("New entry ({keys})", { keys: keysHere("Ctrl+Enter") })}
            aria-label={list !== undefined ? t("New reminder") : t("New entry")}
            className={`flex items-center justify-center rounded-2xl bg-accent text-bg shadow-lg ${isPhone ? "size-14" : "size-12 hover:brightness-110"}`}
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => {
              onNewEntry?.();
              viewRef.current?.focus();
            }}
          >
            <Plus size={isPhone ? 26 : 24} />
          </button>
        )}
      </div>
    </div>
  );
}
