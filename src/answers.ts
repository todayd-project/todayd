import { type EditorState, Facet, type Range, StateEffect, StateField } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, WidgetType } from "@codemirror/view";
import type { ThreadAnswer } from "./api";
import { FOOT_COVERED } from "./device";
import { agentName, answering, type Asked, asked, setAuthors, threadEnd } from "./entries";
import { t } from "./i18n";

// The agent's answers as it writes them (AGT-3, docs/epics/done/agent.md), drawn
// at the end of their thread like its replies, but not in the day: the pod
// streams them over its live updates (api.ts, `onAgentAnswers`) and writes
// the answer into the day once, when it ends, which a sync then brings. A
// failed answer shows in its thread with "Ask again" instead. An answer to
// a request of mine has "Stop" beside what it is doing (the developer,
// 2026-11-28: a research takes more than ten seconds, and I changed my
// mind): the pod drops the run and takes back the request's `sent`, so its
// post offers Ask again as before.
//
// An answer written stays drawn until its reply has come in by sync (the
// agent has more replies in the thread than when the answer started), or
// for `LANDING_MS` at most, so it doesn't blink out in between. Counted
// from its start, not from when it was written: the pod writes the reply
// into the day before it says the answer is written, and the sync that
// brings it often comes first (the developer, 2026-11-28: the answer
// showed twice, raw and as the reply, for seconds).

const LANDING_MS = 15_000;

// At the press of Ask the row is there, "sending…": the post is saved, synced and found by the pod before the pod
// has a word to say, a second or more on a slow connection with nothing to see (the developer, 2026-12-26). What the
// pod says then takes its place. Offline there is none: Ask said it goes once back online.

/** How long "sending…" stays with no word from the pod. */
const SENDING_MS = 30_000;

type Shown = {
  /** Being written, or failed. */
  answer: ThreadAnswer;
  /** The agent's replies in the thread when the answer was first seen. */
  before: number;
  /** Written: `before`, until more replies than that come in. */
  landing: number | null;
  /** Asked here, and no word of it from the pod yet. */
  sending?: Asked;
};

const key = (a: ThreadAnswer) => `${a.entry} ${a.created}`;

/** Changes to the answers shown (`all`: they replace those shown, but answers coming in). */
const answerEvents = StateEffect.define<{ answers: ThreadAnswer[]; all: boolean }>();
const dropLanding = StateEffect.define<string>();
const dropSending = StateEffect.define<Asked>();

/**
 * "Ask again" on a failed answer: the owner asks the pod. `instead`: from
 * "Use Todayd's instead" (CRED-5), the provider to move to Todayd's key first.
 */
type OnAgain = (answer: ThreadAnswer, instead?: string) => void;

const askAgain = Facet.define<OnAgain, OnAgain>({ combine: (values) => values[0] ?? (() => {}) });

/** "Stop" on an answer under way: the owner asks the pod. */
type OnStop = (answer: ThreadAnswer) => void;

const stopAnswer = Facet.define<OnStop, OnStop>({ combine: (values) => values[0] ?? (() => {}) });

/** Whether the pod can be reached now. */
const podReached = Facet.define<() => boolean, () => boolean>({ combine: (values) => values[0] ?? (() => true) });

function update(state: EditorState, shown: Map<string, Shown>, answers: ThreadAnswer[], all: boolean): Map<string, Shown> {
  const next = new Map(all ? [...shown].filter(([, s]) => s.landing !== null || s.sending) : shown);
  for (const answer of answers) {
    const k = key(answer);
    const was = next.get(k);
    if (answer.state === "writing" || answer.state === "failed") {
      next.set(k, { answer, before: was?.before ?? threadEnd(state, answer.entry, answer.created)?.agentReplies ?? 0, landing: null });
    } else if (answer.state === "written" && was?.answer.state === "writing" && was.answer.replies.length > 0) {
      next.set(k, { answer: was.answer, before: was.before, landing: was.before });
    } else {
      next.delete(k);
    }
  }
  return next;
}

/** The row of a post just asked with, unless one from the pod is there already. */
function sent(state: EditorState, shown: Map<string, Shown>, ask: Asked): Map<string, Shown> {
  const answer: ThreadAnswer = { date: "", entry: ask.entry, created: ask.created, state: "writing", replies: [], post: ask.post };
  const was = shown.get(key(answer));
  if (!state.facet(podReached)() || (was && was.answer.state === "writing" && was.landing === null)) return shown;
  return new Map(shown).set(key(answer), { answer, before: threadEnd(state, ask.entry, ask.created)?.agentReplies ?? 0, landing: null, sending: ask });
}

/** Drops the answers written whose reply is in the day now, and what was being sent once it is answered. */
function landed(state: EditorState, shown: Map<string, Shown>): Map<string, Shown> {
  const next = new Map(shown);
  for (const [k, s] of shown) {
    if (s.landing === null && !s.sending) continue;
    const thread = threadEnd(state, s.answer.entry, s.answer.created);
    if (!thread || thread.agentReplies > (s.landing ?? s.before)) next.delete(k);
  }
  return next.size === shown.size ? shown : next;
}

class AnswerWidget extends WidgetType {
  constructor(
    readonly answer: ThreadAnswer,
    readonly name: string,
    /** Still being written; `false` once written, until its reply comes in. */
    readonly writing: boolean,
    /** Not heard of from the pod yet. */
    readonly sending = false,
  ) {
    super();
  }

  eq(other: AnswerWidget) {
    return this.name === other.name && this.writing === other.writing && this.sending === other.sending && JSON.stringify(this.answer) === JSON.stringify(other.answer);
  }

  toDOM(view: EditorView) {
    const wrap = document.createElement("div");
    wrap.className = "cm-answer";
    // A header as a reply's, with what is happening where the time would be.
    const header = (note: string) => {
      const el = wrap.appendChild(document.createElement("div"));
      el.className = "cm-entry-header cm-reply-header cm-agent-header";
      el.appendChild(document.createElement("span")).className = "cm-entry-author";
      el.lastElementChild!.textContent = this.name;
      const what = el.appendChild(document.createElement("span"));
      what.className = "cm-answer-note";
      what.textContent = note;
      return el;
    };
    // Beside what it is doing, where the eye is while waiting; pressed, it waits for the pod.
    const stop = (header: HTMLElement) => {
      const button = header.appendChild(document.createElement("button"));
      button.className = "cm-answer-again cm-answer-stop";
      button.textContent = t("Stop");
      button.title = t("Stop {name}: nothing is written, and you can ask again", { name: this.name });
      button.addEventListener("mousedown", (e) => e.preventDefault());
      button.addEventListener("click", () => {
        button.disabled = true;
        button.textContent = t("Stopping…");
        view.state.facet(stopAnswer)(answer);
      });
    };
    const body = (text: string, className = "") => {
      const el = wrap.appendChild(document.createElement("div"));
      el.className = `cm-reply-line cm-agent-line cm-answer-text ${className}`;
      el.textContent = text;
      return el;
    };
    const answer = this.answer;
    if (answer.state === "failed") {
      header(t("couldn't answer"));
      const el = body(answer.message, "cm-answer-failed");
      const again = el.appendChild(document.createElement("button"));
      again.className = "cm-answer-again";
      again.textContent = t("Ask again");
      again.addEventListener("mousedown", (e) => e.preventDefault());
      again.addEventListener("click", () => view.state.facet(askAgain)(answer));
      // My own key failed: Todayd's offered beside it, never taken by itself.
      if (answer.instead) {
        const instead = el.appendChild(document.createElement("button"));
        instead.className = "cm-answer-again";
        instead.textContent = t("Use Todayd's instead");
        instead.addEventListener("mousedown", (e) => e.preventDefault());
        instead.addEventListener("click", () => view.state.facet(askAgain)(answer, answer.instead));
      }
    } else if (answer.state === "writing") {
      // Thinking (the pod sends its summary's latest line, or "" before one
      // comes) until the reply's text starts.
      const thinking = answer.thinking !== undefined;
      const stops = this.writing && answer.stop === true;
      if (answer.replies.length === 0) {
        const el = header(this.sending ? t("sending…") : thinking ? t("thinking…") : t("writing…"));
        if (stops) stop(el);
      }
      answer.replies.forEach((reply, i) => {
        const last = this.writing && i === answer.replies.length - 1;
        const el = header(last ? t("writing…") : "");
        if (last && stops) stop(el);
        body(reply);
      });
      // What its tools did, quietly, under the first header.
      if (answer.tools?.length) {
        const el = wrap.insertBefore(document.createElement("div"), wrap.children[1] ?? null);
        el.className = "cm-reply-line cm-agent-line cm-answer-tools";
        el.textContent = answer.tools.join(" · ");
      }
      // What it is thinking about, as quietly, after what its tools did.
      if (answer.thinking) {
        const el = wrap.appendChild(document.createElement("div"));
        el.className = "cm-reply-line cm-agent-line cm-answer-thinking";
        el.textContent = answer.thinking;
      }
    }
    // Where I am looking, at the page's foot, it comes up clear of what floats there: "Stop", a failure and its
    // "Ask again" were drawn under the desktop's bar, and no key scrolled them out (found 2026-12-24). Only when part
    // of it shows already: an answer elsewhere on the day doesn't move the page.
    view.requestMeasure({
      read: () => {
        if (!wrap.isConnected || typeof wrap.scrollIntoView !== "function") return false;
        const at = wrap.getBoundingClientRect();
        const page = view.scrollDOM.getBoundingClientRect();
        return at.top < page.bottom && at.bottom > page.bottom - FOOT_COVERED;
      },
      write: (hidden) => {
        if (!hidden) return;
        wrap.style.scrollMarginBottom = `${FOOT_COVERED + 16}px`;
        wrap.scrollIntoView({ block: "nearest" });
      },
    });
    return wrap;
  }

  ignoreEvent() {
    return true;
  }
}

function decorate(state: EditorState, shown: Map<string, Shown>): DecorationSet {
  const name = agentName(state) ?? t("The agent");
  const marks: Range<Decoration>[] = [];
  for (const { answer, landing, sending } of shown.values()) {
    // Being written, after its request: a follow-up typed meanwhile stays under it.
    const thread = threadEnd(state, answer.entry, answer.created, answer.state === "writing" ? answer.post : undefined);
    if (!thread) continue;
    marks.push(Decoration.widget({ widget: new AnswerWidget(answer, name, landing === null, !!sending), block: true, side: 1 }).range(thread.end));
  }
  return Decoration.set(marks, true);
}

const answersField = StateField.define<{ shown: Map<string, Shown>; decorations: DecorationSet }>({
  create: () => ({ shown: new Map(), decorations: Decoration.none }),
  update(value, tr) {
    let shown = value.shown;
    for (const e of tr.effects) {
      // A reply already in by sync drops its answer as it is written.
      if (e.is(answerEvents)) shown = landed(tr.state, update(tr.state, shown, e.value.answers, e.value.all));
      if (e.is(asked)) shown = sent(tr.state, shown, e.value);
      if (e.is(dropSending) && [...shown.values()].some((s) => s.sending === e.value)) shown = new Map([...shown].filter(([, s]) => s.sending !== e.value));
      if (e.is(dropLanding) && shown.get(e.value)?.landing != null) {
        shown = new Map(shown);
        shown.delete(e.value);
      }
    }
    // The press undone: nothing was asked.
    if (tr.isUserEvent("undo") && [...shown.values()].some((s) => s.sending)) shown = new Map([...shown].filter(([, s]) => !s.sending));
    if (tr.docChanged) shown = landed(tr.state, shown);
    const named = tr.effects.some((e) => e.is(setAuthors));
    if (shown === value.shown && !tr.docChanged && !named) return value;
    return { shown, decorations: decorate(tr.state, shown) };
  },
  provide: (field) => EditorView.decorations.from(field, (value) => value.decorations),
});

/** The agent's answers drawn in their threads; `onAgain` asks a failed one again, `onStop` stops one under way. */
export function answers(onAgain: OnAgain, onStop: OnStop = () => {}, reached: () => boolean = () => true) {
  // Under way in this text: clearing a note's comments says the agent stops (entries.ts).
  const busy = answering.compute([answersField], (state) => [...state.field(answersField).shown.values()].some((s) => s.landing === null && s.answer.state === "writing"));
  const patience = EditorView.updateListener.of(({ view, transactions }) => {
    for (const e of transactions.flatMap((tr) => tr.effects)) {
      if (e.is(asked)) setTimeout(() => view.dom.isConnected && view.dispatch({ effects: dropSending.of(e.value) }), SENDING_MS);
    }
  });
  return [answersField, askAgain.of(onAgain), stopAnswer.of(onStop), podReached.of(reached), busy, patience];
}

/** Takes in changes to the answers (api.ts, `onAgentAnswers`). */
export function applyAnswers(view: EditorView, changes: ThreadAnswer[], all: boolean) {
  view.dispatch({ effects: answerEvents.of({ answers: changes, all }) });
  for (const answer of changes) {
    if (answer.state !== "written") continue;
    setTimeout(() => {
      if (view.dom.isConnected) view.dispatch({ effects: dropLanding.of(key(answer)) });
    }, LANDING_MS);
  }
}

/** The answers the editor draws now, by thread. */
export function shownAnswers(state: EditorState): ThreadAnswer[] {
  return [...(state.field(answersField, false)?.shown.values() ?? [])].map((s) => s.answer);
}
