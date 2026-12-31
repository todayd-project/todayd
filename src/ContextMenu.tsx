// The note's right-click menu on the desktop, drawn by the app (the
// developer, 2026-11-21: GTK's own menu, which Tauri drew from a list of
// words, was "barebone and ugly"). The formatting is one row of the edit
// bar's icons; then what the click is on (a link to open, a post, note or
// section's link to copy, a table); then Cut, Copy and Paste with their
// keys. Kept short on purpose: numbered lists, code blocks, H1 and H3 and
// Clear Formatting left it, to the keys and the markdown; "Markdown help"
// left it too (the developer, 2026-12-12), the edit bar's "?" being its way.
//
// What is done with a selection comes in the order of how far it goes
// (2026-12-12): "Comment on selection" stays on the page, in the note's own
// thread; "Post selection to today" takes it to the day, with the day's
// icon; then "Copy link…", which isn't about the selection but the place
// (the section, the post) and goes to the clipboard, the row above Cut,
// Copy and Paste.
//
// Mounted at the pointer by `openContextMenu`, over the page, kept inside
// the window; a click elsewhere, Esc, the wheel or the window losing focus
// closes it.

import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import type { Command, EditorView } from "@codemirror/view";
import {
  BookOpen,
  BellDot,
  Bold,
  ClipboardPaste,
  Code,
  Copy,
  Heading,
  Italic,
  FileText,
  Link,
  Link2,
  List,
  ListChecks,
  MessageSquareQuote,
  NotebookPen,
  Quote,
  Scissors,
  SquareArrowOutUpRight,
  Strikethrough,
  Table,
  type LucideIcon,
} from "lucide-react";
import { api } from "./api";
import { ARTICLES_LINK, articleFor, copyLink, opensOnWeb } from "./articles";
import { keysHere } from "./keys";
import { linkKind, type LinkKind } from "./memory";
import * as format from "./format";
import * as tables from "./tables";
import { correct } from "./spelling";
import { LAYER } from "./layers";
import { t } from "./i18n";

const FORMAT = (): [title: string, Icon: LucideIcon, run: Command][] => [
  [t("Bold ({keys})", { keys: keysHere("Ctrl+B") }), Bold, format.toggleBold],
  [t("Italic ({keys})", { keys: keysHere("Ctrl+I") }), Italic, format.toggleItalic],
  [t("Strikethrough"), Strikethrough, format.toggleStrikethrough],
  [t("Code"), Code, format.toggleCode],
  [t("Link ({keys})", { keys: keysHere("Ctrl+K") }), Link, format.toggleLink],
  [t("Heading"), Heading, format.toggleHeading2],
  [t("Bullet list"), List, format.toggleBulletList],
  [t("Checklist"), ListChecks, format.toggleChecklist],
  [t("Quote"), Quote, format.toggleQuote],
];

export type MenuAt = {
  view: EditorView;
  x: number;
  y: number;
  /** The misspelled word clicked, and its corrections. */
  spelling?: { word: { from: number; to: number; text: string }; corrections: string[] } | null;
  /** The link in the selection, to open. */
  link?: string | null;
  /** Whether the link is read from a note, for its kind (`linkKind`). */
  linkInNotes?: boolean;
  onOpenLink?: (target: string) => void;
  /** Has the page at a web link kept and read in the app (docs/epics/reader.md). */
  onReadHere?: (target: string) => void;
  /** What Copy link would copy, in words (copylink.ts), and the copying. */
  copy?: string | null;
  onCopyLink?: () => void;
  /** A note's document with text selected: the selection quoted in a new comment under the note (comment.ts). */
  onComment?: () => void;
  /** A note's document or an article with text selected: the selection posted on today as a quote (comment.ts). */
  onPost?: () => void;
  /** The cursor is in a table: its rows and columns. */
  table?: boolean;
};

/** The icon of Open link for a link of `kind`. */
function openIcon(kind: LinkKind | null): LucideIcon {
  return kind === "day" ? NotebookPen : kind === "note" ? FileText : kind === "reminders" ? BellDot : kind === "article" ? BookOpen : SquareArrowOutUpRight;
}

function Item({ icon: Icon, label, keys, onClick }: { icon: LucideIcon; label: string; keys?: string; onClick: () => void }) {
  return (
    <button role="menuitem" className="flex h-8 w-full items-center gap-2.5 rounded px-2 text-left text-fg hover:bg-hover" onClick={onClick}>
      <Icon size={15} className="shrink-0 text-muted" />
      <span className="flex-1">{label}</span>
      {keys && <span className="text-xs text-muted">{keysHere(keys)}</span>}
    </button>
  );
}

const Rule = () => <div className="mx-1 my-1 border-t border-line" />;

export function ContextMenu({ at, onClose }: { at: MenuAt; onClose: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  const { view } = at;
  const editable = !view.state.readOnly;
  const run = (work: () => void) => () => {
    onClose();
    view.focus();
    work();
  };
  /** The browser's own cut, copy or paste in the note, as the keys do (clipboard access: lib.rs). */
  const clip = (id: "cut" | "copy" | "paste") =>
    run(() => {
      if (document.execCommand(id) || id !== "paste") return;
      void navigator.clipboard.readText().then((text) => view.dispatch(view.state.replaceSelection(text)), () => undefined);
    });

  // Whether the link's page may be read here, asked of Rust (the list of sites never read here is its own).
  const [readable, setReadable] = useState(false);
  useEffect(() => {
    const link = at.link?.trim();
    if (!link || !/^https?:\/\//i.test(link) || !at.onReadHere) return;
    let gone = false;
    void api.neverReadHere(link).then((never) => !gone && setReadable(!never), () => undefined);
    return () => {
      gone = true;
    };
  }, [at.link]);

  // At the pointer, kept inside the window.
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const { width, height } = el.getBoundingClientRect();
    el.style.left = `${Math.max(4, Math.min(at.x, window.innerWidth - width - 4))}px`;
    el.style.top = `${Math.max(4, at.y + height > window.innerHeight - 4 ? at.y - height : at.y)}px`;
  }, [at, readable]);

  const sections: ReactNode[][] = [];
  if (at.spelling) {
    sections.push([
      <div key="spell" className="flex flex-wrap gap-1 px-1 py-1">
        {at.spelling.corrections.length === 0 ? (
          <span className="px-1 text-muted">{t("No suggestions")}</span>
        ) : (
          at.spelling.corrections.map((c) => (
            <button key={c} className="rounded-full border border-line px-2 py-0.5 text-fg hover:bg-hover" onClick={run(() => correct(view, at.spelling!.word, c))}>
              {c}
            </button>
          ))
        )}
      </div>,
    ]);
  }
  if (editable) {
    sections.push([
      <div key="format" className="flex items-center justify-between px-0.5" role="group" aria-label={t("Format")}>
        {FORMAT().map(([title, Icon, command]) => (
          <button key={title} title={title} aria-label={title.replace(/ \(.*\)$/, "")} className="grid size-7 place-items-center rounded text-muted hover:bg-hover hover:text-fg" onClick={run(() => command(view))}>
            <Icon size={15} />
          </button>
        ))}
      </div>,
    ]);
  }
  const middle: ReactNode[] = [];
  // Open link's icon says where it goes, as the link's mark does: the "open outside" square only for the web, which
  // opens in the browser; a day, a note or a list opens in the app (the developer, 2026-12-05).
  const kind = at.link ? linkKind(at.link, at.linkInNotes) : null;
  const onWeb = !!at.link && /^https?:\/\//i.test(at.link.trim());
  if (at.link && at.onOpenLink) middle.push(<Item key="open" icon={openIcon(kind)} label={kind === "article" && onWeb ? t("Open article") : t("Open link")} onClick={run(() => at.onOpenLink!(at.link!))} />);
  // An article is read here, and its page is one click away in the browser; any other page can be read here by asking
  // (the pod keeps it), unless its address is one never read here (a tweet, a video, a quote page).
  if (at.link && onWeb && kind === "article") {
    middle.push(<Item key="browser" icon={SquareArrowOutUpRight} label={t("Open in browser")} onClick={run(() => void api.openLink(at.link!).catch(() => undefined))} />);
    // A way to the list of articles, from where one is (it has no tab).
    if (at.onOpenLink) middle.push(<Item key="articles" icon={BookOpen} label={t("All articles")} onClick={run(() => at.onOpenLink!(ARTICLES_LINK))} />);
  }
  // A kept page that reads better on the web opens there; its copy is here, for a page gone or a train with no network.
  if (at.link && onWeb && kind === "web" && at.onOpenLink && opensOnWeb(at.link)) {
    const saved = copyLink(articleFor(at.link)!);
    middle.push(
      <Item key="saved" icon={BookOpen} label={t("Open saved text")} onClick={run(() => at.onOpenLink!(saved))} />,
      <Item key="articles" icon={BookOpen} label={t("All articles")} onClick={run(() => at.onOpenLink!(ARTICLES_LINK))} />,
    );
  } else if (at.link && onWeb && kind === "web" && at.onReadHere && readable) middle.push(<Item key="read" icon={BookOpen} label={t("Read here")} onClick={run(() => at.onReadHere!(at.link!))} />);
  if (at.onComment) middle.push(<Item key="comment" icon={MessageSquareQuote} label={t("Comment on selection")} onClick={run(at.onComment)} />);
  if (at.onPost) middle.push(<Item key="post" icon={NotebookPen} label={t("Post selection to today")} onClick={run(at.onPost)} />);
  if (at.copy && at.onCopyLink) middle.push(<Item key="copy-link" icon={Link2} label={at.copy} onClick={run(at.onCopyLink)} />);
  if (editable && at.table) {
    middle.push(
      <Item key="col" icon={Table} label={t("Add column")} onClick={run(() => tables.addColumn(view))} />,
      <Item key="row-" icon={Table} label={t("Delete row")} onClick={run(() => tables.deleteRow(view))} />,
      <Item key="col-" icon={Table} label={t("Delete column")} onClick={run(() => tables.deleteColumn(view))} />,
    );
  } else if (editable) middle.push(<Item key="table" icon={Table} label={t("Insert table")} onClick={run(() => tables.insertTable(view))} />);
  if (middle.length) sections.push(middle);
  sections.push([
    ...(editable ? [<Item key="cut" icon={Scissors} label={t("Cut")} keys="Ctrl+X" onClick={clip("cut")} />] : []),
    <Item key="copy" icon={Copy} label={t("Copy")} keys="Ctrl+C" onClick={clip("copy")} />,
    ...(editable ? [<Item key="paste" icon={ClipboardPaste} label={t("Paste")} keys="Ctrl+V" onClick={clip("paste")} />] : []),
  ]);

  return (
    <div
      ref={box}
      role="menu"
      className={`fixed ${LAYER.top} w-64 rounded-lg border border-line bg-panel p-1 text-sm shadow-lg`}
      style={{ left: at.x, top: at.y }}
      // The note keeps its selection: a press here doesn't take the focus.
      onMouseDown={(e) => e.preventDefault()}
      onContextMenu={(e) => e.preventDefault()}
    >
      {sections.map((items, i) => (
        <div key={i}>
          {i > 0 && <Rule />}
          {items}
        </div>
      ))}
    </div>
  );
}

/** The open menu's closing, if any: one at a time. */
let closeOpen: (() => void) | null = null;

/** Opens the menu at the pointer; a second right-click replaces it. */
export function openContextMenu(at: MenuAt) {
  closeOpen?.();
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  const outside = (e: Event) => {
    if (!host.contains(e.target as Node)) close();
  };
  const esc = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      close();
    }
  };
  function close() {
    window.removeEventListener("mousedown", outside, true);
    window.removeEventListener("keydown", esc, true);
    window.removeEventListener("wheel", close, true);
    window.removeEventListener("blur", close);
    window.removeEventListener("resize", close);
    if (closeOpen === close) closeOpen = null;
    // After the click that chose an item has run.
    setTimeout(() => {
      root.unmount();
      host.remove();
    });
  }
  closeOpen = close;
  window.addEventListener("mousedown", outside, true);
  window.addEventListener("keydown", esc, true);
  window.addEventListener("wheel", close, true);
  window.addEventListener("blur", close);
  window.addEventListener("resize", close);
  root.render(<ContextMenu at={at} onClose={close} />);
}
