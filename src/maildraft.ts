import { type EditorState, type Extension, RangeSetBuilder, StateField } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, WidgetType } from "@codemirror/view";
import { ask } from "./dialog";
import { t } from "./i18n";
import { markerLine, parseMarker } from "./entries";

// A mail the agent wrote for me to send (docs/epics/gmail.md, MAIL-7): its
// post in the thread I asked in, marked `mail-draft`. The post's own lines
// are the mail (To, Cc, Subject, then the text), which I can change. Under
// it, Send and Discard: a button puts its word on the post's marker
// (`mail-send`, `mail-drop`), as a plan's buttons do (workflow.ts), and
// the pod reads it from the synced file. The agent can't press: the pod
// sends what the post says when I do, once, and marks it `mail-sent`.
//
// Send asks once more, naming who the mail goes to: it is the one thing
// here that can't be undone.

export type State = "draft" | "sending" | "sent" | "dropped" | "failed";
const STATES: readonly State[] = ["draft", "sending", "sent", "dropped", "failed"];
const SEND = "mail-send";
const DROP = "mail-drop";

/** A marker's words, if it is a mail's post: its state, whether a button was pressed already, the addresses to point out, and when it was sent. */
export function draftState(rest: string): { state: State; pressed: boolean; strangers: string[]; at: string | null } | null {
  const words = rest.split(" ");
  const state = STATES.find((s) => words.includes(`mail-${s}`));
  if (!state || !words.some((w) => w.startsWith("mail="))) return null;
  const value = (start: string) => words.find((w) => w.startsWith(start))?.slice(start.length) ?? null;
  return { state, pressed: words.includes(SEND) || words.includes(DROP), strangers: value("strangers=")?.split(",").filter(Boolean) ?? [], at: value("mail-at=") };
}

/** The marker words the header leaves out: the draft's own. */
export const isMailWord = (word: string) => word.startsWith("mail-") || word.startsWith("mail=") || word.startsWith("strangers=");

/** Who a draft goes to, as its post says now: the addresses on its To and Cc lines. */
export function recipients(lines: string[]): string {
  return lines
    .filter((line) => /^(To|Cc):/.test(line))
    .map((line) => line.replace(/^(To|Cc):/, "").trim())
    .filter(Boolean)
    .join(", ");
}

/** What Send asks before a mail goes. */
export const sendQuestion = (to: string) => ({ title: t("Send this mail?"), message: to ? t("It goes to {to} from your Gmail, as the draft says now. A sent mail can't be taken back.", { to }) : t("It goes to no one yet from your Gmail, as the draft says now. A sent mail can't be taken back."), ok: t("Send"), cancel: t("Not yet") });

class DraftRow extends WidgetType {
  constructor(
    readonly marker: number,
    readonly state: State,
    readonly pressed: boolean,
    readonly strangers: string,
    readonly at: string | null,
    readonly to: string,
  ) {
    super();
  }

  eq(other: DraftRow) {
    return other.marker === this.marker && other.state === this.state && other.pressed === this.pressed && other.strangers === this.strangers && other.at === this.at && other.to === this.to;
  }

  toDOM(view: EditorView) {
    const row = document.createElement("div");
    row.className = "cm-plan-row cm-mail-row";
    const say = (text: string, cls = "cm-mail-note") => {
      const note = row.appendChild(document.createElement("span"));
      note.className = cls;
      note.textContent = text;
    };
    if (this.state === "sent") say(this.at ? t("Sent at {at}", { at: this.at }) : t("Sent"));
    else if (this.state === "dropped") say(t("Discarded: not sent"));
    else if (this.state === "sending" || (this.pressed && this.state !== "failed")) say(t("Sending…"));
    else {
      const button = (label: string, cls: string, title: string, press: () => void) => {
        const b = row.appendChild(document.createElement("button"));
        b.className = cls;
        b.textContent = label;
        b.title = title;
        b.disabled = this.pressed;
        b.addEventListener("mousedown", (e) => e.preventDefault());
        b.addEventListener("click", press);
      };
      button(this.state === "failed" ? t("Send again") : t("Send"), "cm-plan-go", t("Send it from your Gmail as the draft says now"), () => void ask(sendQuestion(this.to)).then((yes) => yes && press(view, this.marker, SEND)));
      button(t("Discard"), "cm-plan-button", t("Drop the draft: nothing is sent"), () => press(view, this.marker, DROP));
      // An address that is neither in my words nor on the message answered.
      if (this.strangers) say(t("New address: {addresses}", { addresses: this.strangers }), "cm-mail-stranger");
      else if (this.state === "draft") say(t("Nothing is sent until you press Send."));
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
  const draft = marker && draftState(marker.rest);
  if (!marker || !draft || draft.pressed || (draft.state !== "draft" && draft.state !== "failed")) return false;
  view.dispatch({ changes: { from: line.from, to: line.to, insert: markerLine(marker.created, marker.edited, `${marker.rest} ${word}`, marker.kind) } });
  return true;
}

function decorate(state: EditorState): DecorationSet {
  const builder = new RangeSetBuilder<Decoration>();
  const doc = state.doc;
  for (let n = 1; n <= doc.lines; n++) {
    const line = doc.line(n);
    if (!line.text.startsWith("<!-- ") || !line.text.includes(" mail=")) continue;
    const marker = parseMarker(line.text);
    const draft = marker && draftState(marker.rest);
    if (!draft) continue;
    // Under the post's last line of text.
    let end = line.to;
    const lines: string[] = [];
    for (let m = n + 1; m <= doc.lines; m++) {
      const next = doc.line(m);
      if (next.text.startsWith("<!-- ")) break;
      if (next.text.trim()) end = next.to;
      lines.push(next.text);
    }
    builder.add(end, end, Decoration.widget({ widget: new DraftRow(line.from, draft.state, draft.pressed, draft.strangers.join(", "), draft.at, recipients(lines)), block: true, side: 1 }));
  }
  return builder.finish();
}

const drafts = StateField.define<DecorationSet>({
  create: decorate,
  update: (value, tr) => (tr.docChanged ? decorate(tr.state) : value),
  provide: (field) => EditorView.decorations.from(field),
});

/** Send and Discard under each mail the agent drafted. The row's look is the plan's (workflow.ts). */
export function mailDrafts(): Extension {
  return [
    drafts,
    EditorView.baseTheme({
      ".cm-mail-row": { alignItems: "baseline" },
      ".cm-mail-note": { fontSize: "0.8em", color: "var(--color-muted)" },
      ".cm-mail-stranger": { fontSize: "0.8em", color: "var(--color-danger)", fontWeight: "600" },
    }),
  ];
}
