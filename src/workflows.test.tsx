// @vitest-environment jsdom
//
// The workflows' view (docs/epics/done/agent-workflows.md, WF-8): opened by the
// agent's link, it shows each workflow not finished (what I asked, its
// checklist, what waits for me, where it came from or that its thread is
// gone) with the buttons for its state; Cancel says first what it will undo.

import { act } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, it, vi } from "vitest";
import type { WorkflowSummary, Workflows as All } from "./api";

const pressed: [string, string][] = [];
const questions: { title: string; message?: string }[] = [];
let answer = false;

const waiting: WorkflowSummary = {
  id: "w1",
  title: "Kotor and Nikko",
  asked: "retitle kotor, start ostia",
  status: "waiting",
  orphaned: false,
  gone: "",
  from: { label: "the 12:28 thread on 2026-11-09", target: "2026-11-09.md#12:28" },
  steps: [
    { says: "Retitle Kotor trip", state: "done", result: "", waits: [] },
    { says: "Start Ostia", state: "done", result: "", waits: [] },
    { says: "Say where the resort is", state: "waits_for_me", result: "", waits: [{ title: "Kotor and Nikko", target: "notes/Kotor%20trip.md", left: 2 }] },
  ],
  note: "",
  made: "",
  ended: null,
  actions: ["wf-check", "wf-cancel"],
  undoes: ["withdraws 2 suggestions waiting on Kotor and Nikko", "deletes the note Ostia", "puts back Kotor and Nikko's title"],
};
const orphan: WorkflowSummary = { ...waiting, id: "w2", title: "Budget limits", status: "paused", orphaned: true, gone: "Thread deleted", from: null, steps: [{ says: "Add Limits", state: "to_do", result: "", waits: [] }], actions: ["wf-resume", "wf-keep", "wf-cancel"], undoes: [], note: "" };
const finished: WorkflowSummary = { ...waiting, id: "w0", title: "Blue Kotor", status: "finished", actions: [], undoes: [], steps: [{ says: "Make Kotor blue", state: "done", result: "", waits: [] }] };
const all: All = { active: [waiting, orphan], done: [finished] };

vi.mock("./api", () => ({ api: { workflows: () => Promise.resolve(all), workflowAct: (id: string, word: string) => (pressed.push([id, word]), Promise.resolve("ok")) } }));
vi.mock("./Pairing", () => ({ errorText: String }));
vi.mock("./dialog", () => ({
  ask: (q: { title: string; message?: string }) => (questions.push(q), Promise.resolve(answer)),
  Modal: ({ children }: { children: React.ReactNode }) => <div>{children}</div>,
}));
const { Workflows, cancelQuestion, indicator } = await import("./Workflows");
const { journalFileOf } = await import("./memory");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const button = (host: HTMLElement, id: string, label: string) => [...host.querySelectorAll(`[data-workflow="${id}"] button`)].find((b) => b.textContent === label) as HTMLButtonElement;

describe("the workflows' view", () => {
  it("is opened by the agent's link", () => {
    expect(journalFileOf("todayd:workflows")).toEqual({ kind: "workflows", name: "" });
    expect(journalFileOf("todayd:template")).toEqual({ kind: "template", name: "" });
    // A skill, by the agent's link or its file in the journal.
    expect(journalFileOf("todayd:skill/weekly-review")).toEqual({ kind: "skill", name: "weekly-review" });
    expect(journalFileOf("skills/research.md")).toEqual({ kind: "skill", name: "research" });
    expect(journalFileOf("todayd:skill/../x")).toBeNull();
    expect(journalFileOf("notes/Kotor%20trip.md")).toEqual({ kind: "note", name: "Kotor trip" });
    // In a file of `notes/` (a note's document, an index), a bare link is the file beside it (note indexes); a date stays a day.
    expect(journalFileOf("Kotor%20trip.md")).toBeNull();
    expect(journalFileOf("Kotor%20trip.md", true)).toEqual({ kind: "note", name: "Kotor trip" });
    // Its section kept (Copy link opens a note at it).
    expect(journalFileOf("./Trips.md#top", true)).toEqual({ kind: "note", name: "Trips", anchor: "top" });
    expect(journalFileOf("../notes/Kotor%20trip.md", true)).toEqual({ kind: "note", name: "Kotor trip" });
    expect(journalFileOf("2026-11-08.md", true)).toBeNull();
    expect(journalFileOf("https://example.com/a.md", true)).toBeNull();
    expect(journalFileOf("Kotor%20trip/chat.md", true)).toBeNull();
  });

  it("shows each workflow with what waits for me, where it came from, and its buttons", async () => {
    const links: (string | undefined)[][] = [];
    let closed = 0;
    const host = document.body.appendChild(document.createElement("div"));
    const root = createRoot(host);
    await act(async () => root.render(<Workflows onLink={(t, from) => links.push([t, from])} onClose={() => closed++} />));
    const one = host.querySelector('[data-workflow="w1"]')!.textContent!;
    expect(one).toContain("You asked: “retitle kotor, start ostia”");
    expect(one).toContain("waiting for you");
    expect(one).toContain("✓1. Retitle Kotor trip");
    expect(one).toContain("3. Say where the resort is · 2 changes to approve on Kotor and Nikko");
    // Gone, said under the title, not at the end of what I asked.
    expect(host.querySelector('[data-workflow="w2"] div + p')!.textContent).toBe("Thread deleted");
    expect(host.querySelector('[data-workflow="w2"]')!.textContent).toContain("You asked: “retitle kotor, start ostia”○1.");
    expect([...host.querySelectorAll('[data-workflow="w2"] button')].map((b) => b.textContent)).toEqual(["Resume", "End here", "Undo all"]);
    // Finished ones, folded, without buttons.
    expect(host.querySelector("details summary")!.textContent).toBe("Finished in the last 30 days (1)");
    expect(host.querySelectorAll('[data-workflow="w0"] button')).toHaveLength(0);

    // A link closes the view and opens its target.
    const thread = [...host.querySelectorAll('[data-workflow="w1"] a')].find((a) => a.textContent === "the 12:28 thread on 2026-11-09") as HTMLAnchorElement;
    await act(async () => thread.click());
    expect(links).toEqual([["2026-11-09.md#12:28", undefined]]);
    expect(closed).toBe(1);
    // A note it waits on: opened with where the plan was asked for, the way back from its page. The whole
    // phrase is the link, not the note's name alone: both are drawn alike, and a click on "2 changes to
    // approve" did nothing (found driving the app, 2026-12-24).
    const waits = [...host.querySelectorAll('[data-workflow="w1"] a')].find((a) => a.textContent === "2 changes to approve on Kotor and Nikko") as HTMLAnchorElement;
    await act(async () => waits.click());
    expect(links[1]).toEqual(["notes/Kotor%20trip.md", "2026-11-09.md#12:28"]);

    // Resume goes to the pod at once.
    await act(async () => button(host, "w2", "Resume").click());
    expect(pressed).toEqual([["w2", "wf-resume"]]);

    // Undo all asks first, saying what it will undo; kept, nothing is sent.
    answer = false;
    await act(async () => button(host, "w1", "Undo all").click());
    expect(questions[0].title).toBe("Undo all of “Kotor and Nikko”?");
    expect(questions[0].message).toBe("This will:\n• Withdraws 2 suggestions waiting on Kotor and Nikko\n• Deletes the note Ostia\n• Puts back Kotor and Nikko's title");
    expect(pressed).toHaveLength(1);
    answer = true;
    await act(async () => button(host, "w1", "Undo all").click());
    expect(pressed).toEqual([["w2", "wf-resume"], ["w1", "wf-cancel"]]);
    root.unmount();
  });

  it("says a plan not started has nothing to undo", () => {
    expect(cancelQuestion({ ...waiting, undoes: [] }).message).toBe("Nothing has changed yet: the plan is dropped.");
  });

  it("signals every workflow not finished beside Notes and Reminders, planned ones too", () => {
    // Off only once each is finished or cancelled.
    expect(indicator(null)).toBeNull();
    expect(indicator({ active: [], done: [finished] })).toBeNull();
    expect(indicator({ active: [{ ...waiting, status: "planned" }], done: [finished] })).toEqual({ count: 1, needsYou: false, label: "1 unfinished workflow: 1 not started" });
    expect(indicator({ active: [{ ...waiting, status: "running" }], done: [] })).toEqual({ count: 1, needsYou: false, label: "1 unfinished workflow: 1 running" });
    expect(indicator(all)).toEqual({ count: 2, needsYou: true, label: "2 unfinished workflows: 2 need you" });
    expect(indicator({ active: [waiting, { ...waiting, id: "w3", status: "running" }, { ...waiting, id: "w4", status: "planned" }], done: [] })).toEqual({ count: 3, needsYou: true, label: "3 unfinished workflows: 1 needs you, 1 not started, 1 running" });
  });
});
