// A note's links both ways (epic links, LINK-6): Sources, what its text links
// (logs, days, notes, web pages), and Linked from, the notes and days that
// link it. Drawn from the link index in core (`note_links`), nothing of it in
// the note's file. Both are parts of the note's one foot line, with its
// comments (the developer, 2026-12-04: three folded lines under the text, one
// under the other, were "not good"): "› 2 sources  › linked from 2  › 2
// comments · 4d ago". The thread's editor draws the line while the note
// has comments (entries.ts, `FootPart`); without, the page draws it here. A
// part pressed unfolds its list under the line, one at a time, the comments
// folded. A click opens a row; a log's row has an X that takes the log out of
// the note (App's `takeOutOfNote`), as the X on a New row does.

import { useLayoutEffect, useRef } from "react";
import { BookOpen, Globe, FileText, NotebookPen, X } from "lucide-react";
import { readableAt, readHere } from "./articles";
import type { LinkFrom, NoteLink, NoteLinks as Links } from "./api";
import { isPhone } from "./device";
import { footButton, type FootPart } from "./entries";
import { t } from "./i18n";

/**
 * The delete box's words for a note (LINK-9): what a deletion would break
 * first, the notes and days whose links to it would lead nowhere (`said`,
 * from Rust's `linked_from_words`), then where it goes.
 */
export function deleteMessage(said: string | null | undefined): string {
  const where = t("Its document and comments go to the journal's trash folder (.todayd/trash/notes), on every device. Its logs stay in their days.");
  return said ? `${t("{said}: those links will lead nowhere.", { said })} ${where}` : where;
}

export type FootList = "sources" | "linked_from";

/** The foot line's parts for a note's links, `open` the list unfolded; none for an empty one. */
export function footParts(links: Links | null, open: FootList | null): FootPart[] {
  if (!links) return [];
  const parts: FootPart[] = [];
  const n = links.sources.length;
  if (n > 0) parts.push({ key: "sources", label: n === 1 ? t("1 source") : t("{n} sources", { n }), open: open === "sources" });
  if (links.linked_from.length > 0) parts.push({ key: "linked_from", label: t("linked from {n}", { n: links.linked_from.length }), open: open === "linked_from" });
  return parts;
}

/**
 * The foot line drawn by the page, for a note with no comments: the same
 * buttons as the thread's line (`footButton`, the editor's `.cm-note-fold`
 * look), in the document's column. Nothing with no parts.
 */
export function NoteFootLine({ parts, onPress }: { parts: FootPart[]; onPress: (key: string) => void }) {
  const line = useRef<HTMLDivElement>(null);
  const press = useRef(onPress);
  press.current = onPress;
  const key = JSON.stringify(parts);
  useLayoutEffect(() => {
    line.current?.replaceChildren(
      ...(JSON.parse(key) as FootPart[]).map((part) => {
        const button = footButton(part.open, part.label);
        button.dataset.footPart = part.key;
        button.onclick = () => press.current(part.key);
        return button;
      }),
    );
  }, [key]);
  if (parts.length === 0) return null;
  return (
    <div className={`mx-auto w-full max-w-(--page-width) ${isPhone ? "px-[11px]" : "px-(--page-gutter-text)"}`} style={{ fontSize: "var(--text-size)" }}>
      <div ref={line} data-note-foot className={`note-foot ${isPhone ? "phone" : ""}`} />
    </div>
  );
}

/** The icon of a link's kind, as the document marks its links (`markLinkKinds`): the pane's tabs' notebook and layers, a globe for the web. */
function KindIcon({ kind, article = false }: { kind: NoteLink["kind"]; article?: boolean }) {
  // A page with a kept article opens in the reader: its icon is the article's, not the web's (one icon a thing).
  const Icon = kind === "note" ? FileText : kind === "web" ? (article ? BookOpen : Globe) : NotebookPen;
  const title = kind === "note" ? t("A note") : kind === "web" ? (article ? t("An article, read here") : t("A web page")) : kind === "log" ? t("A log") : t("A day");
  return (
    <span className="grid w-4 shrink-0 place-items-center text-muted" title={title} aria-label={title}>
      <Icon size={13} aria-hidden />
    </span>
  );
}

// A row is as wide as its words, its X right after them (a control next to what it acts on).
const ROW = `flex min-w-0 items-center gap-2 rounded-full px-2 text-left text-sm outline-none hover:bg-hover focus-visible:ring-1 focus-visible:ring-accent row-h`;

interface ListProps {
  which: FootList;
  links: Links;
  /** A Sources row: a log, a day, a note or a page, by its link. */
  onOpenLink: (link: NoteLink) => void;
  /** A Linked from row: the note or day that links this one. */
  onOpenFrom: (from: LinkFrom) => void;
  /** The X on a log's row; none: no X (an archived note's page). */
  onTakeOut?: (target: string) => void;
}

/** The list a foot part unfolds, under the line, in the document's column. */
export function NoteLinkList({ which, links, onOpenLink, onOpenFrom, onTakeOut }: ListProps) {
  const column = `mx-auto mb-2 w-full max-w-(--page-width) ${isPhone ? "px-[11px]" : "px-(--page-gutter-text)"}`;
  if (which === "sources")
    return (
      <ul data-sources className={column}>
        {links.sources.map((l) => (
          <li key={l.target} data-source={l.target} className="flex min-w-0 items-center">
            <button className={ROW} title={l.kind === "web" ? l.target : undefined} onClick={() => onOpenLink(l)}>
              <KindIcon kind={l.kind} article={l.kind === "web" && (readHere(l.target) !== null || readableAt(l.target))} />
              <span className="truncate text-fg">{l.words || l.target}</span>
            </button>
            {l.kind === "log" && onTakeOut && (
              <button
                data-take-out
                className={`grid shrink-0 place-items-center rounded-full text-muted/60 hover:bg-hover hover:text-fg h-(--row) ${isPhone ? "w-10" : "w-7"}`}
                title={t("Take this log out of the note")}
                aria-label={t("Take this log out of the note")}
                onClick={() => onTakeOut(l.target)}
              >
                <X size={14} aria-hidden />
              </button>
            )}
          </li>
        ))}
      </ul>
    );
  return (
    <ul data-linked-from className={column}>
      {links.linked_from.map((f) => (
        <li key={f.path} data-from={f.path} className="flex min-w-0">
          <button className={ROW} onClick={() => onOpenFrom(f)}>
            <KindIcon kind={f.path.startsWith("notes/") ? "note" : "day"} />
            <span className={`truncate ${f.archived ? "text-muted" : "text-fg"}`}>{f.title}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}
