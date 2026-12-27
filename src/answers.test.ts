// @vitest-environment jsdom
//
// The agent's answers as it writes them (AGT-3): drawn at the end of their
// thread, kept until the reply comes in by sync, failures with "Ask again".

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import { answers, applyAnswers, shownAnswers } from "./answers";
import type { ThreadAnswer } from "./api";
import { asked, entries, setAuthors } from "./entries";

const views: EditorView[] = [];
afterEach(() => {
  views.splice(0).forEach((v) => v.destroy());
  vi.useRealTimers();
});

const date = "2026-11-05";
const doc = `<!-- entry 09:00 -->\n// a name for a cat?\n\n<!-- entry 09:30 -->\nLunch.\n`;

function open(onAgain = (_: ThreadAnswer, _instead?: string) => {}): EditorView {
  const state = EditorState.create({ doc, extensions: [entries, answers(onAgain)] });
  const view = new EditorView({ state, parent: document.body });
  view.dispatch({ effects: setAuthors.of({ a1: "Otis" }) });
  views.push(view);
  return view;
}

const thread = { date, entry: 0, created: "09:00" };
const writing = (...replies: string[]): ThreadAnswer & { state: "writing" } => ({ ...thread, state: "writing", replies });
const drawn = (view: EditorView) => view.dom.querySelector(".cm-answer");

describe("an answer being written", () => {
  it("shows under the thread's last line, with the agent's name, as it grows", () => {
    const view = open();
    applyAnswers(view, [writing()], false);
    expect(drawn(view)?.textContent).toBe("Otiswriting…");
    applyAnswers(view, [writing("Miso is a good", "Or")], false);
    const texts = [...view.dom.querySelectorAll(".cm-answer-text")].map((e) => e.textContent);
    expect(texts).toEqual(["Miso is a good", "Or"]);
    // After the request's line, before the blank line and the next entry.
    const lines = [...view.contentDOM.children].map((e) => (e.classList.contains("cm-answer") ? "ANSWER" : e.textContent));
    expect(lines.indexOf("ANSWER")).toBe(lines.indexOf("// a name for a cat?") + 1);
  });

  it("says it is thinking, with its thinking's latest line, until its text starts", () => {
    const view = open();
    applyAnswers(view, [{ ...writing(), thinking: "" }], false);
    expect(drawn(view)?.textContent).toBe("Otisthinking…");
    const tools = ["searched the web for “cat names”"];
    applyAnswers(view, [{ ...writing(), tools, thinking: "Weighing short names" }], false);
    const parts = [...drawn(view)!.children].map((e) => ["cm-agent-header", "cm-answer-tools", "cm-answer-thinking"].find((c) => e.classList.contains(c)));
    expect(parts).toEqual(["cm-agent-header", "cm-answer-tools", "cm-answer-thinking"]);
    expect(view.dom.querySelector(".cm-answer-thinking")?.textContent).toBe("Weighing short names");
    applyAnswers(view, [writing("Miso")], false);
    expect(drawn(view)?.textContent).toBe("Otiswriting…Miso");
    expect(view.dom.querySelector(".cm-answer-thinking")).toBeNull();
  });

  it("shows what its tools did, quietly, under its header", () => {
    const view = open();
    const tools = ["read how to search my notes", "searched “dentist”"];
    applyAnswers(view, [{ ...writing(), tools }], false);
    expect(view.dom.querySelector(".cm-answer-tools")?.textContent).toBe("read how to search my notes · searched “dentist”");
    applyAnswers(view, [{ ...writing("You saw the dentist"), tools }], false);
    const parts = [...drawn(view)!.children].map((e) => ["cm-agent-header", "cm-answer-tools", "cm-answer-text"].find((c) => e.classList.contains(c)));
    expect(parts).toEqual(["cm-agent-header", "cm-answer-tools", "cm-answer-text"]);
  });

  it("stays once written until its reply comes in by sync", () => {
    vi.useFakeTimers();
    const view = open();
    applyAnswers(view, [writing("Miso.")], false);
    applyAnswers(view, [{ ...thread, state: "written" }], false);
    expect(drawn(view)?.textContent).not.toContain("writing…");
    expect(drawn(view)?.textContent).toContain("Miso.");
    // Another change to the day leaves it.
    view.dispatch({ changes: { from: view.state.doc.length, insert: "More.\n" } });
    expect(drawn(view)).not.toBeNull();
    // The reply arrives.
    const at = doc.indexOf("\n\n") + 1;
    view.dispatch({ changes: { from: at, insert: "<!-- reply 09:01 by a1 -->\nMiso.\n" } });
    expect(drawn(view)).toBeNull();
  });

  it("goes as it is written when its reply came in by sync first", () => {
    vi.useFakeTimers();
    const view = open();
    applyAnswers(view, [writing("Miso.")], false);
    const at = doc.indexOf("\n\n") + 1;
    view.dispatch({ changes: { from: at, insert: "<!-- reply 09:01 by a1 -->\nMiso.\n" } });
    // Still being written as far as the pod has said: the reply is in, the answer stays.
    expect(drawn(view)).not.toBeNull();
    applyAnswers(view, [{ ...thread, state: "written" }], false);
    expect(drawn(view)).toBeNull();
  });

  it("waits for a reply of its own, not an earlier one of the agent's", () => {
    const view = open();
    const at = doc.indexOf("\n\n") + 1;
    view.dispatch({ changes: { from: at, insert: "<!-- reply 08:59 by a1 -->\nEarlier.\n" } });
    applyAnswers(view, [writing("Miso.")], false);
    applyAnswers(view, [{ ...thread, state: "written" }], false);
    expect(drawn(view)).not.toBeNull();
    const end = view.state.doc.toString().indexOf("Earlier.\n") + "Earlier.\n".length;
    view.dispatch({ changes: { from: end, insert: "<!-- reply 09:01 by a1 -->\nMiso.\n" } });
    expect(drawn(view)).toBeNull();
  });

  it("goes after a while if its reply never comes", () => {
    vi.useFakeTimers();
    const view = open();
    applyAnswers(view, [writing("Miso.")], false);
    applyAnswers(view, [{ ...thread, state: "written" }], false);
    vi.advanceTimersByTime(15_000);
    expect(drawn(view)).toBeNull();
  });

  it("goes at once when it ended with nothing to show, and when all are replaced", () => {
    const view = open();
    applyAnswers(view, [writing("Mi")], false);
    applyAnswers(view, [{ ...thread, state: "ended" }], false);
    expect(drawn(view)).toBeNull();
    applyAnswers(view, [writing("Mi")], false);
    applyAnswers(view, [], true);
    expect(shownAnswers(view.state)).toEqual([]);
  });

  it("shows after its request, above a follow-up typed meanwhile", () => {
    const state = EditorState.create({
      doc: `<!-- entry 09:00 -->\n// a name for a cat?\n\n<!-- reply 09:01 -->\n// and a dog?\n`,
      extensions: [entries, answers(() => {})],
    });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    applyAnswers(view, [{ ...thread, state: "writing", replies: ["Miso."], post: 0 }], false);
    const lines = [...view.contentDOM.children].map((e) => (e.classList.contains("cm-answer") ? "ANSWER" : e.textContent));
    expect(lines.indexOf("ANSWER")).toBe(lines.indexOf("// a name for a cat?") + 1);
  });

  it("finds its thread by creation time when the entry's place moved", () => {
    const view = open();
    applyAnswers(view, [{ date, entry: 5, created: "09:30", state: "writing", replies: ["Enjoy."] }], false);
    const lines = [...view.contentDOM.children].map((e) => (e.classList.contains("cm-answer") ? "ANSWER" : e.textContent));
    expect(lines.indexOf("ANSWER")).toBe(lines.indexOf("Lunch.") + 1);
  });
});

describe("an answer to a request of mine", () => {
  it("has Stop beside what it is doing, which asks the pod once", () => {
    const stopped: ThreadAnswer[] = [];
    const state = EditorState.create({ doc, extensions: [entries, answers(() => {}, (a) => stopped.push(a))] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    const button = () => drawn(view)?.querySelector<HTMLButtonElement>(".cm-answer-stop");
    // Not on what the agent does by itself (a link's summary).
    applyAnswers(view, [writing()], false);
    expect(button()).toBeNull();
    applyAnswers(view, [{ ...writing(), stop: true, thinking: "" }], false);
    expect(button()?.parentElement?.textContent).toContain("thinking…");
    // As it writes, on the reply being written only; gone once written.
    applyAnswers(view, [{ ...writing("One.", "Two"), stop: true }], false);
    expect(drawn(view)!.querySelectorAll(".cm-answer-stop")).toHaveLength(1);
    button()!.click();
    expect(stopped).toEqual([{ ...writing("One.", "Two"), stop: true }]);
    expect([button()!.disabled, button()!.textContent]).toEqual([true, "Stopping…"]);
    applyAnswers(view, [{ ...thread, state: "ended" }], false);
    expect(drawn(view)).toBeNull();
  });
});

describe("a failed answer", () => {
  it("says why, with Ask again", () => {
    const asked: ThreadAnswer[] = [];
    const view = open((a) => asked.push(a));
    const failed: ThreadAnswer = { ...thread, state: "failed", message: "Anthropic had a problem: Overloaded" };
    applyAnswers(view, [failed], false);
    expect(drawn(view)?.textContent).toBe("Otiscouldn't answerAnthropic had a problem: OverloadedAsk again");
    (drawn(view)?.querySelector(".cm-answer-again") as HTMLButtonElement).click();
    expect(asked).toEqual([failed]);
  });

  it("offers Todayd's key beside Ask again when my own key failed (CRED-5)", () => {
    const asked: [ThreadAnswer, string | undefined][] = [];
    const view = open((a, instead) => asked.push([a, instead]));
    const failed: ThreadAnswer = { ...thread, state: "failed", message: "Anthropic refused the key: invalid x-api-key", instead: "anthropic" };
    applyAnswers(view, [failed], false);
    expect(drawn(view)?.textContent).toBe("Otiscouldn't answerAnthropic refused the key: invalid x-api-keyAsk againUse Todayd's instead");
    const [again, instead] = [...(drawn(view)?.querySelectorAll<HTMLButtonElement>(".cm-answer-again") ?? [])];
    instead.click();
    again.click();
    expect(asked).toEqual([
      [failed, "anthropic"],
      [failed, undefined],
    ]);
  });
});

describe("the row at the press of Ask (2026-12-26)", () => {
  const press = (view: EditorView) => view.dispatch({ effects: asked.of({ entry: 0, created: "09:00", post: 0 }) });

  it("says it is sending at once, then what the pod says", () => {
    const view = open();
    press(view);
    expect(drawn(view)?.textContent).toBe("Otissending…");
    // The pod's list of what it is on, without this yet, leaves it.
    applyAnswers(view, [], true);
    expect(drawn(view)?.textContent).toBe("Otissending…");
    applyAnswers(view, [writing()], false);
    expect(drawn(view)?.textContent).toBe("Otiswriting…");
    expect(view.dom.querySelectorAll(".cm-answer")).toHaveLength(1);
  });

  it("goes when the reply comes in first, when the pod has nothing to say, and after a while with no word", () => {
    vi.useFakeTimers();
    const view = open();
    press(view);
    view.dispatch({ changes: { from: doc.indexOf("\n\n") + 1, insert: "<!-- reply 09:01 by a1 -->\nMiso.\n" } });
    expect(drawn(view)).toBeNull();
    press(view);
    applyAnswers(view, [{ ...thread, state: "ended" }], false);
    expect(drawn(view)).toBeNull();
    press(view);
    vi.advanceTimersByTime(29_000);
    expect(drawn(view)).not.toBeNull();
    vi.advanceTimersByTime(2_000);
    expect(drawn(view)).toBeNull();
  });

  it("isn't taken for an answer under way by the timer of an earlier press", () => {
    vi.useFakeTimers();
    const view = open();
    press(view);
    applyAnswers(view, [writing("Miso")], false);
    vi.advanceTimersByTime(31_000);
    expect(drawn(view)?.textContent).toContain("Miso");
  });

  it("isn't there offline: Ask said it goes once back online", () => {
    const state = EditorState.create({ doc, extensions: [entries, answers(() => {}, () => {}, () => false)] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    press(view);
    expect(drawn(view)).toBeNull();
  });
});
