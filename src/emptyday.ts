import { type EditorState, StateEffect } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate, WidgetType } from "@codemirror/view";
import { agentName, parseMarker } from "./entries";
import { askTriggers } from "./markup";
import { t } from "./i18n";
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

/**
 * A journal with no agent yet, on a computer where one can be set up (an agent program is found: App.tsx): the
 * line says how one is asked, and the post that asks leads to setting it up (`send.ts`). The developer,
 * 2026-12-31: skipping the offer is fine, not knowing the app can do this isn't.
 */
let offered = false;
const OFFERED = "todayd-assistant-offered";
export function setAssistantOffered(on: boolean) {
  if (offered === on) return;
  offered = on;
  // The open editors draw the line again.
  if (typeof window !== "undefined") window.dispatchEvent(new Event(OFFERED));
}
/** Nothing changed in the text: the line's words did. */
const drawAgain = StateEffect.define<null>();

/** The line's words: what to do, and how to ask the agent once its name is known, or an assistant where one can be set up. */
export function emptyDayWords(trigger: string | null, agent: string | null, canSetUp = false): string {
  if (trigger && agent) return t("Write what's on your mind. Start a line with {trigger} to ask {agent}.", { trigger, agent });
  return trigger && canSetUp ? t("Write what's on your mind. Start a line with {trigger} to ask an AI assistant.", { trigger }) : t("Write what's on your mind.");
}

/**
 * Where the line is drawn: the first empty line after the day's last marker (the first line of a day with none), if
 * no line of the log has a word; else `null`. A day's sections, from the first section's bar to the first entry,
 * are the template's and not the log: skipped, so the line is never drawn among them. A day with sections and
 * no post yet has no entry in its file (the first one's time is only drawn until a letter is typed, entries.ts):
 * there the line is on the first empty line under the sections' last text, where that post will be written.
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
    } else if (parseSectionMarker(line.text)) {
      sections = true;
      at = null;
    } else if (line.text.trim()) {
      // A section's own line: the log starts under the last of them.
      if (!sections) return null;
      at = null;
    } else if (at === null) at = line.from;
  }
  return at;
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
  const words = emptyDayWords(askTriggers(state)[0] ?? null, agentName(state), offered);
  return Decoration.set([Decoration.widget({ widget: new EmptyDayWidget(words), side: 1 }).range(at)]);
}

export const emptyDay = [
  ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;
      readonly again: () => void;
      constructor(view: EditorView) {
        this.decorations = draw(view.state);
        this.again = () => view.dispatch({ effects: drawAgain.of(null) });
        window.addEventListener(OFFERED, this.again);
      }
      destroy() {
        window.removeEventListener(OFFERED, this.again);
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
