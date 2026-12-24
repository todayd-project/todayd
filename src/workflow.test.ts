// @vitest-environment jsdom
//
// A workflow's plan in its thread (workflow.ts, WF-4 to WF-6 in
// epics/done/agent-workflows.md): the buttons for its state under the agent's
// post, each putting its word on the post's marker for the pod.

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ask } from "./dialog";
import { entries, sending, setAuthors } from "./entries";
import { planState, workflowPlans } from "./workflow";

// Start asks before a large plan (dialog.tsx); each test answers.
vi.mock("./dialog", () => ({ ask: vi.fn() }));

const views: EditorView[] = [];
afterEach(() => {
  views.splice(0).forEach((v) => v.destroy());
});

const plan = (state: string) =>
  `<!-- entry 09:00 done -->\n// split product issues\n<!-- reply 09:01 by a1 "Otis" workflow ${state} -->\n**Plan: Split Product issues**\n- [ ] 1. Retitle it\n- [ ] 2. Move the ideas ⟵ will wait for you\n\nStart it, or say go ahead; nothing changes before.\n\n<!-- entry 10:00 -->\nLunch.\n`;

function open(text: string): EditorView {
  const view = new EditorView({ state: EditorState.create({ doc: text, extensions: [entries, workflowPlans()] }), parent: document.body });
  view.dispatch({ effects: setAuthors.of({ a1: "Otis" }) });
  views.push(view);
  return view;
}

const labels = (view: EditorView) => [...view.dom.querySelectorAll(".cm-plan-row button")].map((b) => b.textContent);

describe("a workflow's plan", () => {
  it("shows the buttons for its state, and none once finished", () => {
    expect(labels(open(plan("planned")))).toEqual(["Start", "Cancel"]);
    expect(labels(open(plan("running")))).toEqual(["Undo all"]);
    expect(labels(open(plan("waiting")))).toEqual(["Check now", "Undo all"]);
    expect(labels(open(plan("paused")))).toEqual(["Resume", "End here", "Undo all"]);
    expect(labels(open(plan("finished")))).toEqual([]);
    // A program's plan with all of it made: keep it or undo it, nothing to resume.
    const made = open(plan("paused").replace(" workflow paused", " workflow large paused made"));
    expect(labels(made)).toEqual(["End here", "Undo all"]);
    // End here keeps it: the step forward, so it stands out; in a plan only paused, Resume does.
    expect(made.dom.querySelector(".cm-plan-go")?.textContent).toBe("End here");
    expect(open(plan("paused")).dom.querySelector(".cm-plan-go")?.textContent).toBe("Resume");
    // Not a plan: an ordinary reply of the agent's.
    expect(labels(open(plan("planned").replace(" workflow planned", "")))).toEqual([]);
  });

  it("is saved at once when a button is pressed, as a post sent is", () => {
    // What the app saves and syncs at once, and tells a local journal's runner of (`sending`, App.tsx).
    const sent: boolean[] = [];
    const heard = EditorView.updateListener.of((update) => {
      if (update.docChanged) sent.push(update.transactions.some((tr) => tr.annotation(sending) === true));
    });
    const view = new EditorView({ state: EditorState.create({ doc: plan("planned"), extensions: [entries, workflowPlans(), heard] }), parent: document.body });
    views.push(view);
    view.dom.querySelector<HTMLButtonElement>(".cm-plan-go")!.click();
    expect(sent).toEqual([true]);
  });

  it("puts its button's word on the post's marker, and waits for the pod", () => {
    const view = open(plan("planned"));
    view.dom.querySelector<HTMLButtonElement>(".cm-plan-go")!.click();
    const text = view.state.doc.toString();
    expect(text).toContain('<!-- reply 09:01 by a1 "Otis" workflow planned wf-start -->');
    // Pressed: shown but off, until the pod takes the word in.
    expect([...view.dom.querySelectorAll<HTMLButtonElement>(".cm-plan-row button")].every((b) => b.disabled)).toBe(true);
    // The header doesn't show the plan's words.
    expect(view.dom.querySelector(".cm-entry-meta")?.textContent ?? "").not.toMatch(/workflow|planned|wf-/);
  });

  it("asks once more before a large plan starts, and not before a small one", async () => {
    const large = () => open(plan("planned").replace(" workflow planned", " workflow large planned"));
    vi.mocked(ask).mockResolvedValueOnce(false);
    let view = large();
    view.dom.querySelector<HTMLButtonElement>(".cm-plan-go")!.click();
    await new Promise((resolve) => setTimeout(resolve));
    expect(ask).toHaveBeenCalledTimes(1);
    expect(view.state.doc.toString()).not.toContain("wf-start");
    vi.mocked(ask).mockResolvedValueOnce(true);
    view = large();
    view.dom.querySelector<HTMLButtonElement>(".cm-plan-go")!.click();
    await new Promise((resolve) => setTimeout(resolve));
    expect(view.state.doc.toString()).toContain("workflow large planned wf-start -->");
    // The header leaves the word out, as the plan's others.
    expect(view.dom.querySelector(".cm-entry-meta")?.textContent ?? "").not.toMatch(/large/);
    // Cancel on it, and Start on a small plan, don't ask.
    vi.mocked(ask).mockClear();
    open(plan("planned")).dom.querySelector<HTMLButtonElement>(".cm-plan-go")!.click();
    expect(ask).not.toHaveBeenCalled();
    expect(planState("by a1 workflow large planned")).toEqual({ state: "planned", pressed: false, large: true, made: false });
  });

  it("shows what a step waits on me for in the accent", () => {
    const view = open(plan("waiting").replace("- [ ] 2. Move the ideas ⟵ will wait for you", "○ 2. Move the ideas ⟵ waits for you: 5 changes to approve or reject on [Issues and bugs](notes/Product%20issues.md)"));
    const marked = [...view.dom.querySelectorAll(".cm-plan-waits")].map((e) => e.textContent).join("");
    expect(marked).toContain("waits for you: 5 changes to approve or reject on");
    expect(marked).not.toContain("Move the ideas");
  });

  it("reads a marker's state", () => {
    expect(planState('by a1 "Otis" workflow waiting')).toEqual({ state: "waiting", pressed: false, large: false, made: false });
    expect(planState("by a1 workflow paused wf-resume")).toEqual({ state: "paused", pressed: true, large: false, made: false });
    expect(planState("by a1 sent")).toBeNull();
  });
});
