import type { RefObject } from "react";
import { undo } from "@codemirror/commands";
import type { Command, EditorView } from "@codemirror/view";
import { Bold, Camera, CircleHelp, Heading, ImagePlus, Italic, Link, List, ListChecks, Paperclip, Plus, Quote, Table, Undo2, type LucideIcon } from "lucide-react";
import { isPhone } from "./device";
import { keysHere } from "./keys";
import * as format from "./format";
import { insertTable } from "./tables";
import { showHelp } from "./Help";
import { t } from "./i18n";

const TOOLS: [title: string, Icon: LucideIcon, run: Command, keys?: string][] = [
  [t("Bold"), Bold, format.toggleBold, "Ctrl+B"],
  [t("Italic"), Italic, format.toggleItalic, "Ctrl+I"],
  [t("Checklist"), ListChecks, format.toggleChecklist],
  [t("Bullet list"), List, format.toggleBulletList],
  [t("Heading"), Heading, format.toggleHeading2],
  [t("Quote"), Quote, format.toggleQuote],
  [t("Table"), Table, insertTable],
  [t("Link"), Link, format.toggleLink, "Ctrl+K"],
  [t("Undo"), Undo2, undo, "Ctrl+Z"],
];

/**
 * The note's editing tools, shown while the note has the focus: on a phone a
 * row above the keyboard, standing in for Ctrl+Enter and the right-click menu;
 * on the desktop floating over the note's foot, no wider than leaves the
 * New entry button's corner free (in a narrow window it ran under the
 * button, 2026-12-25; it scrolls sideways there). A reply has no button here:
 * "Reply…" is by the text it answers (entries.ts). Each button cancels its
 * `mousedown`: that is the event that would move the focus out of the note
 * (and on a phone close the keyboard).
 */
export function EditBar(props: {
  viewRef: RefObject<EditorView | null>;
  onNewEntry?: () => void;
  /**
   * Set on a day: adds a photo from the gallery or, on a phone, the camera,
   * or a file for the agent from the phone's files. On the desktop one
   * button opens the file picker for all of them.
   */
  onAddPhoto?: (from: "gallery" | "camera" | "files") => void;
  /** With photos, files for the agent too (a day's); a note's document takes photos only. */
  files?: boolean;
}) {
  const button = `flex shrink-0 items-center justify-center gap-1 rounded text-muted ${
    isPhone ? "h-10 px-2.5 active:bg-hover active:text-fg" : "h-7 px-2 hover:bg-hover hover:text-fg"
  }`;
  const size = isPhone ? 18 : 15;
  const run = (command: Command) => {
    const view = props.viewRef.current;
    if (view) command(view);
  };
  return (
    <div
      className={
        isPhone
          ? "flex shrink-0 items-center overflow-x-auto border-t border-line bg-panel px-1"
          : "absolute bottom-8 left-1/2 z-10 flex max-w-[calc(100%-11rem)] -translate-x-1/2 items-center overflow-x-auto rounded-lg border border-line bg-panel p-1 shadow-lg"
      }
      onMouseDown={(e) => e.preventDefault()}
    >
      {props.onNewEntry && (
        <button title={isPhone ? t("New entry") : `${t("New entry")} (${keysHere("Ctrl+Enter")})`} aria-label={t("New entry")} className={`${button} text-accent`} onClick={props.onNewEntry}>
          {/* The plus of the floating New entry button: one icon for one action (the return arrow read as a key). */}
          <Plus size={size} />
        </button>
      )}
      {props.onAddPhoto && (
        <>
          <button title={isPhone ? t("Add a photo") : props.files === false ? t("Add images") : t("Add images or a file for the agent")} aria-label={t("Add a photo")} className={button} onClick={() => props.onAddPhoto?.("gallery")}>
            <ImagePlus size={size} />
          </button>
          {isPhone && (
            <button title={t("Take a photo")} aria-label={t("Take a photo")} className={button} onClick={() => props.onAddPhoto?.("camera")}>
              <Camera size={size} />
            </button>
          )}
          {isPhone && props.files !== false && (
            <button title={t("Add a file for the agent")} aria-label={t("Add a file")} className={button} onClick={() => props.onAddPhoto?.("files")}>
              <Paperclip size={size} />
            </button>
          )}
        </>
      )}
      {TOOLS.map(([title, Icon, command, keys]) => (
        <button
          key={title}
          title={keys && !isPhone ? `${title} (${keysHere(keys)})` : title}
          aria-label={title}
          className={button}
          onClick={() => run(command)}
        >
          <Icon size={size} />
        </button>
      ))}
      {/* The markdown and the keys, to hand while writing (the developer, 2026-12-07). */}
      <button title={t("Markdown help")} aria-label={t("Markdown help")} className={button} onClick={showHelp}>
        <CircleHelp size={size} />
      </button>
    </div>
  );
}
