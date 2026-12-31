import { type EditorState, type Extension, RangeSetBuilder, StateField } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, WidgetType } from "@codemirror/view";
import { ask } from "./dialog";
import { markerLine, parseMarker, sending } from "./entries";
import { msg, t } from "./i18n";

// A workflow's plan (docs/epics/done/agent-workflows.md, WF-4 to WF-6): the
// agent's post in the thread I asked in, marked `workflow` and its state
// (`planned`, `running`, `waiting`, `paused`, `finished`), a checklist the
// pod keeps up to date. Under it, a row of small buttons for that state.
// A button puts its word on the post's marker (`wf-start`, …), as Send puts
// `sent`: the pod reads it from the synced file and acts, then takes the
// word away. My words in the thread do the same through the agent.

/** What starts a step's note in the checklist the pod writes (`render` in workflows.rs): "⟵ waits for you: …". */
const WAITS = "⟵ ";
const waitsMark = Decoration.mark({ class: "cm-plan-waits" });

/** The marker word of a plan's post. */
export const WORKFLOW = "workflow";

export type State = "planned" | "running" | "waiting" | "paused" | "finished";
const STATES: readonly State[] = ["planned", "running", "waiting", "paused", "finished"];

/** The buttons each state shows: label, the word it writes, what it says on hover */
export const BUTTONS: Record<State, [string, string, string][]> = {
  planned: [
    [msg("Start"), "wf-start", msg("Carry out the plan")],
    [msg("Cancel"), "wf-cancel", msg("Drop the plan: nothing has changed")],
  ],
  // Undo all and End here, not Cancel and Keep as is (the developer's second
  // pass, 2026-11-09: they didn't say they roll back or end keeping what's
  // done); not "Stop here", which in a thread pauses (decision 13).
  running: [[msg("Undo all"), "wf-cancel", msg("Stop it and put back what it did")]],
  // Not "Done" (the developer, 2026-11-09: read as "the workflow is done").
  waiting: [
    [msg("Check now"), "wf-check", msg("I've approved or rejected the changes: look now")],
    [msg("Undo all"), "wf-cancel", msg("Stop it and put back what it did")],
  ],
  paused: [
    [msg("Resume"), "wf-resume", msg("Carry on from the next step")],
    [msg("End here"), "wf-keep", msg("End it here, keeping what's done")],
    [msg("Undo all"), "wf-cancel", msg("Put back what it did")],
  ],
  finished: [],
};

/** On a plan's post that changes a lot at once (a program's calls, docs/epics/done/uploads.md): Start asks once more. */
export const LARGE = "large";

/** On a program's plan with everything made, resting for me to keep or undo: nothing to resume. */
export const MADE = "made";

/** A marker's words, if it is a plan's post: its state, a button's word pressed already, whether it is a large change, and whether all of it is made. */
export function planState(rest: string): { state: State; pressed: boolean; large: boolean; made: boolean } | null {
  const words = rest.split(" ");
  if (!words.includes(WORKFLOW)) return null;
  const state = STATES.find((s) => words.includes(s));
  if (!state) return null;
  return { state, pressed: words.some((w) => w.startsWith("wf-")), large: words.includes(LARGE), made: words.includes(MADE) };
}

/** What Start asks before a large plan runs. */
export const LARGE_QUESTION = { title: t("Start this plan?"), message: t("It changes a lot at once: what it adds is said at the plan's top. Undo all takes it out again."), ok: t("Start"), cancel: t("Not yet") };

/** The marker words the header leaves out: the plan's own. */
export const isPlanWord = (word: string) => word === WORKFLOW || word === LARGE || word === MADE || (STATES as readonly string[]).includes(word) || word.startsWith("wf-");

class PlanButtons extends WidgetType {
  constructor(
    readonly marker: number,
    readonly state: State,
    readonly pressed: boolean,
    readonly large = false,
    readonly made = false,
  ) {
    super();
  }

  eq(other: PlanButtons) {
    return other.marker === this.marker && other.state === this.state && other.pressed === this.pressed && other.large === this.large && other.made === this.made;
  }

  toDOM(view: EditorView) {
    const row = document.createElement("div");
    row.className = "cm-plan-row";
    for (const [label, word, title] of BUTTONS[this.state]) {
      // All made: End here keeps it, Undo all takes it out; nothing is left to resume.
      if (this.made && word === "wf-resume") continue;
      const button = row.appendChild(document.createElement("button"));
      // The step forward stands out: Start, Resume, and End here once all of it is made (keeping it).
      button.className = label === "Start" || label === "Resume" || (this.made && word === "wf-keep") ? "cm-plan-go" : "cm-plan-button";
      button.textContent = t(label);
      button.title = t(title);
      // Pressed: the pod hasn't taken it in yet.
      button.disabled = this.pressed;
      button.addEventListener("mousedown", (e) => e.preventDefault());
      button.addEventListener("click", () => {
        // A lot at once: asked once more before it starts.
        if (word === "wf-start" && this.large) void ask(LARGE_QUESTION).then((yes) => yes && press(view, this.marker, word));
        else press(view, this.marker, word);
      });
    }
    return row;
  }

  ignoreEvent() {
    return true;
  }
}

/** Puts `word` on the marker line starting at `from`. */
export function press(view: EditorView, from: number, word: string): boolean {
  const line = view.state.doc.lineAt(from);
  const marker = parseMarker(line.text);
  if (!marker || !planState(marker.rest) || marker.rest.split(" ").includes(word)) return false;
  // Saved at once, as a post sent is (`sending`): the pod reads the word from the synced file, and in a local journal the app's own runner is told the day was saved (docs/epics/local-agent.md, LOCAL-19).
  view.dispatch({ changes: { from: line.from, to: line.to, insert: markerLine(marker.created, marker.edited, `${marker.rest} ${word}`, marker.kind) }, annotations: sending.of(true) });
  return true;
}

function decorate(state: EditorState): DecorationSet {
  const builder = new RangeSetBuilder<Decoration>();
  const doc = state.doc;
  for (let n = 1; n <= doc.lines; n++) {
    const line = doc.line(n);
    if (!line.text.startsWith("<!-- ") || !line.text.includes(` ${WORKFLOW} `)) continue;
    const marker = parseMarker(line.text);
    const plan = marker && planState(marker.rest);
    if (!plan || BUTTONS[plan.state].length === 0) continue;
    // Under the post's last line of text. What a step waits on me for
    // stands out in the accent (the developer, 2026-11-09: "waits for you:
    // 5 changes…" read as one more line of the list).
    let end = line.to;
    for (let m = n + 1; m <= doc.lines; m++) {
      const next = doc.line(m);
      if (next.text.startsWith("<!-- ")) break;
      if (next.text.trim()) end = next.to;
      const at = next.text.indexOf(WAITS);
      if (at >= 0) builder.add(next.from + at, next.to, waitsMark);
    }
    builder.add(end, end, Decoration.widget({ widget: new PlanButtons(line.from, plan.state, plan.pressed, plan.large, plan.made), block: true, side: 1 }));
  }
  return builder.finish();
}

const plans = StateField.define<DecorationSet>({
  create: decorate,
  update: (value, tr) => (tr.docChanged ? decorate(tr.state) : value),
  provide: (field) => EditorView.decorations.from(field),
});

/** The plan's buttons, under each plan's post. */
export function workflowPlans(): Extension {
  return [
    plans,
    EditorView.baseTheme({
      ".cm-plan-row": {
        display: "flex",
        gap: "0.5rem",
        // As the agent's post it is under (Editor.tsx, .cm-reply-line and .cm-agent-line): its indent, bar and tint.
        marginLeft: "var(--thread-indent, 14px)",
        padding: "0.25rem 0 0.6rem 16px",
        borderLeft: "2px solid color-mix(in srgb, var(--color-link) 45%, var(--color-line))",
        backgroundColor: "color-mix(in srgb, var(--color-link) 5%, transparent)",
      },
      // Never squeezed by a note beside them: on a phone a mail's "Nothing is sent…" broke Send into "Sen / d" (2026-11-29); the note wraps instead.
      ".cm-plan-go, .cm-plan-button": { fontSize: "0.8em", borderRadius: "0.375rem", padding: "0.1rem 0.6rem", cursor: "pointer", flexShrink: "0", whiteSpace: "nowrap" },
      ".cm-plan-go": { background: "var(--color-accent)", color: "var(--color-bg)", fontWeight: "600" },
      ".cm-plan-button": { color: "var(--color-muted)", border: "1px solid var(--color-line)" },
      ".cm-plan-go:disabled, .cm-plan-button:disabled": { opacity: "0.5", cursor: "default" },
      ".cm-plan-waits": { color: "var(--color-accent)", fontWeight: "600" },
    }),
  ];
}
