import type { EditorState } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate, WidgetType } from "@codemirror/view";
import { agentName, parseMarker } from "./entries";
import { askTriggers } from "./markup";
import { parseSectionMarker } from "./sections";

// An empty day's one quiet line (2026-12-25): a day with nothing written
// was a time over a blank page, and nothing said what goes there or how the
// agent is asked. Drawn after the cursor on the day's first empty line while
// no line of the day has a word; gone at the first letter. Not text: nothing
// of it is saved, selected or copied.
//
// A template's sections at the top of the day aren't my words (2026-12-31,
// the developer: the line showed in a journal with no template only, so a
// pod's journal, whose days start with the plan and the calendar, never had
// it): the lines from a section's bar to the first entry don't count, and
// the line is drawn in the log under them.

/** The line's words: what to do, and how to ask the agent once its name is known. */
export function emptyDayWords(trigger: string | null, agent: string | null): string {
  const write = "Write what's on your mind.";
  return trigger && agent ? `${write} Start a line with ${trigger} to ask ${agent}.` : write;
}

/**
 * Where the line is drawn: the first empty line after the day's last marker (the first line of a day with none), if
 * no line of the log has a word; else `null`. A day's sections, from the first section's bar to the first entry,
 * are the template's and not the log: skipped, so the line is never drawn among them.
 */
export function emptyDayAt(state: EditorState): number | null {
  const doc = state.doc;
  let at: number | null = null;
  let sections = false;
  for (let n = 1; n <= doc.lines; n++) {
    const line = doc.line(n);
    if (parseMarker(line.text)) {
      at = null;
      sections = false;
    } else if (sections || parseSectionMarker(line.text)) {
      sections = true;
      at = null;
    } else if (line.text.trim()) return null;
    else if (at === null) at = line.from;
  }
  return sections ? null : at;
}

class EmptyDayWidget extends WidgetType {
  constructor(readonly words: string) {
    super();
  }
  eq(other: EmptyDayWidget) {
    return other.words === this.words;
  }
  toDOM() {
    const span = document.createElement("span");
    span.className = "cm-empty-day";
    span.setAttribute("aria-hidden", "true");
    span.textContent = this.words;
    return span;
  }
  ignoreEvent() {
    return false;
  }
}

function draw(state: EditorState): DecorationSet {
  const at = emptyDayAt(state);
  if (at === null) return Decoration.none;
  const words = emptyDayWords(askTriggers(state)[0] ?? null, agentName(state));
  return Decoration.set([Decoration.widget({ widget: new EmptyDayWidget(words), side: 1 }).range(at)]);
}

export const emptyDay = [
  ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;
      constructor(view: EditorView) {
        this.decorations = draw(view.state);
      }
      update(update: ViewUpdate) {
        // Any change may be the first letter, the agent's name coming or its ask word changing.
        if (update.docChanged || update.transactions.some((tr) => tr.effects.length > 0)) this.decorations = draw(update.state);
      }
    },
    { decorations: (plugin) => plugin.decorations },
  ),
  EditorView.baseTheme({
    ".cm-empty-day": { color: "var(--color-muted)", opacity: "0.75", pointerEvents: "none", userSelect: "none" },
  }),
];
