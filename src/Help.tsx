import { useEffect, useRef, useState, type ReactNode } from "react";
import { Square, SquareCheck, X } from "lucide-react";
import { Modal } from "./dialog";
import { isPhone } from "./device";
import { isMac, keysHere } from "./keys";
import { t } from "./i18n";

// The help dialog: the markdown the note understands, each as typed and as it
// shows, then (on a computer) the keyboard shortcuts. Opened from the edit
// bar's "?" (and until 2026-12-12 the right-click menu's "Markdown help"; the developer,
// 2026-12-07: help to hand where one writes). It replaced the shortcuts'
// section in settings, so there is still one place for help.
//
// `showHelp` can be called from anywhere, like `ask` in dialog.tsx: it hands
// the request to the one mounted `<Help />`.

let open: (() => void) | null = null;

/** Opens the help dialog. */
export function showHelp() {
  open?.();
}

/**
 * Every keyboard shortcut: only what helps while writing (the developer,
 * 2026-11-28: "too many keyboard shortcuts"). The keys themselves are handled
 * in Editor.tsx and entries.ts (the CodeMirror keymaps) and App.tsx (Esc);
 * change this list together with them.
 */
export const SHORTCUTS: [keys: string, action: string][] = [
  ["Ctrl+Enter", t("Start a new entry (today); in a thread, a new reply")],
  ["Ctrl+Shift+Enter", t("Reply to the entry the cursor is in")],
  ["Alt+Enter", t("Ask the assistant with the post the cursor is in")],
  ["Ctrl+B", t("Bold the selection or the word at the cursor (again to remove it)")],
  ["Ctrl+I", t("Italic (likewise)")],
  ["Ctrl+K", t("Link (on a link: back to its text)")],
  ["Ctrl+V", t("Paste text, or an image from the clipboard")],
  // A Mac redoes with Shift and Z, as its other apps do.
  [isMac ? "Ctrl+Z / Ctrl+Shift+Z" : "Ctrl+Z / Ctrl+Y", t("Undo / redo")],
  ["Ctrl+F", t("Find in the day")],
  ["Tab / Shift+Tab", t("In a table: next / previous cell; Tab in the last cell, or Enter, adds a row; Enter twice ends the table")],
  [t("Ctrl+click"), t("Open a link in the browser (or right-click it: Open Link)")],
  ["Esc", t("Back to today; closes a thread, past days or settings first")],
];

const code = "rounded bg-hover px-1 font-mono text-[0.9em]";
const link = "text-accent underline";

/**
 * The markdown the editor draws (markup.ts, tables.ts, images.ts), as typed,
 * as it shows, and the key or menu item that writes it. Change it with them.
 */
const MARKDOWN: [typed: string, shows: ReactNode, how?: string][] = [
  ["# Title", <span className="text-xl font-bold">Title</span>],
  ["## Heading", <span className="text-lg font-bold">Heading</span>, t("Heading button")],
  ["### Subheading", <span className="font-bold">Subheading</span>],
  ["**bold**", <strong>bold</strong>, "Ctrl+B"],
  ["*italic*", <em>italic</em>, "Ctrl+I"],
  ["~~struck~~", <s>struck</s>, t("Right-click")],
  ["`code`", <code className={code}>code</code>, t("Right-click")],
  ["```\ncode block\n```", <pre className={`${code} block py-1`}>code block</pre>],
  ["- item", <span>• item</span>, t("Bullet list button")],
  ["1. item", <span>1. item</span>],
  [
    "- [ ] to do\n- [x] done",
    <span className="flex flex-col">
      <span className="flex items-center gap-1"><Square size={14} /> to do</span>
      <span className="flex items-center gap-1 text-muted line-through"><SquareCheck size={14} /> done</span>
    </span>,
    t("Checklist button"),
  ],
  ["> quoted", <span className="border-l-2 border-line pl-2 text-muted">quoted</span>, t("Quote button")],
  ["[text](https://…)", <span className={link}>text</span>, "Ctrl+K"],
  ["[the dentist](2026-10-12.md#09:12)", <span className={link}>the dentist</span>, t("A day, at its 09:12 entry")],
  ["[Kyoto](Kyoto%20trip.md)", <span className={link}>Kyoto</span>, t("A note")],
  ["![photo](attachments/…/photo.jpg)", <span className="text-muted">{t("the picture")}</span>, t("Paste or drop an image")],
  [
    "| a | b |\n|---|---|\n| 1 | 2 |",
    <table className="border-collapse text-sm">
      <tbody>
        <tr><th className="border border-line px-2">a</th><th className="border border-line px-2">b</th></tr>
        <tr><td className="border border-line px-2">1</td><td className="border border-line px-2">2</td></tr>
      </tbody>
    </table>,
    t("Table button"),
  ],
];

/** Draws the help dialog while it is open. Mount once, in App. */
export function Help() {
  const [shown, setShown] = useState(false);
  const panel = useRef<HTMLDivElement>(null);

  useEffect(() => {
    open = () => setShown(true);
    return () => {
      open = null;
    };
  }, []);

  useEffect(() => {
    if (!shown) return;
    panel.current?.focus();
    // Esc closes it, ahead of the app's own Esc (which would go back to today).
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      setShown(false);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [shown]);

  if (!shown) return null;
  const heading = "pt-4 pb-1 text-xs font-semibold tracking-wide text-muted uppercase";
  return (
    <Modal className="items-start p-6 pt-16 max-sm:p-0" onCancel={() => setShown(false)}>
      <div
        ref={panel}
        tabIndex={-1}
        role="dialog"
        aria-label={t("Help")}
        className="flex max-h-full w-full max-w-2xl flex-col rounded-lg border border-line bg-panel outline-none max-sm:h-full max-sm:rounded-none max-sm:border-0"
      >
        <div className={`flex shrink-0 items-center border-b border-line px-4 ${isPhone ? "h-14" : "h-11"}`}>
          <h2 className={`flex-1 font-semibold ${isPhone ? "text-lg" : ""}`}>{t("Help")}</h2>
          <button aria-label={t("Close")} className={`rounded text-muted hover:bg-hover hover:text-fg ${isPhone ? "p-2" : "p-1"}`} onClick={() => setShown(false)}>
            <X size={isPhone ? 22 : 16} />
          </button>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto px-4 pb-5">
          <h3 className={heading}>Markdown</h3>
          <table className="w-full" data-help="markdown">
            <tbody>
              {MARKDOWN.map(([typed, shows, how]) => (
                <tr key={typed} className="border-b border-line/50 last:border-0">
                  <td className="py-1.5 pr-4 align-top">
                    <pre className="font-mono text-xs whitespace-pre-wrap text-accent">{typed}</pre>
                  </td>
                  <td className="py-1.5 pr-4 align-top">{shows}</td>
                  {/* How to write it from the keys or a button; a phone's bar has the same buttons, but no keys. */}
                  {!isPhone && <td className="py-1.5 align-top text-xs text-muted">{how && keysHere(how)}</td>}
                </tr>
              ))}
            </tbody>
          </table>
          {/* A phone has no keyboard shortcuts: its edit bar does them. */}
          {!isPhone && (
            <>
              <h3 className={heading}>{t("Keyboard shortcuts")}</h3>
              <table className="w-full" data-help="shortcuts">
                <tbody>
                  {SHORTCUTS.map(([keys, action]) => (
                    <tr key={keys}>
                      <td className="py-1 pr-4 align-top whitespace-nowrap">
                        <kbd className="font-mono text-xs text-accent">{keysHere(keys)}</kbd>
                      </td>
                      <td className="py-1 text-muted">{action}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </>
          )}
        </div>
      </div>
    </Modal>
  );
}
