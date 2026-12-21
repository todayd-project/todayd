// @vitest-environment jsdom
//
// The logs proposed in a note's New, at the top of its page (NoteList.tsx,
// TOP-2, TOP-3; rows since 2026-12-02, a card from 2026-11-12 until then):
// a row a log with the agent's line, Merge and an X; a click unfolds its thread.

import { act } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, it, vi } from "vitest";

vi.mock("./api", () => ({ api: {}, isApiError: () => false }));
const { NoteNew, NoteMerged, daysOld } = await import("./NoteList");
import type { MergeHow } from "./api";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe("a note's New", () => {
  const log = (label: string, target: string, more: Partial<{ updated: boolean; left_out: boolean; forced: boolean }> = {}) => ({ label, target, updated: false, left_out: false, forced: false, ...more });
  const message = (mine: boolean, text: string) => ({ mine, at: "12:40", text, html: `<p>${text}</p>` });
  const button = (host: ParentNode, text: string) => [...host.querySelectorAll("button")].find((b) => b.textContent === text)!;
  const type = (box: HTMLTextAreaElement, text: string) =>
    act(async () => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(box, text);
      box.dispatchEvent(new Event("input", { bubbles: true }));
    });

  it("shows a row a log, which unfolds its thread with how to merge it and Merge", async () => {
    // The developer, 2026-12-02, on the card this replaced (shown for every log): "it's just complex UI";
    // then, on a Merge on the row beside the chevron: "why do we need 2 buttons".
    const host = document.body.appendChild(document.createElement("div"));
    const root = createRoot(host);
    const opened: string[] = [];
    const dismissed: string[] = [];
    const read: string[] = [];
    const merged: MergeHow[] = [];
    const items = [log("Resort near Perast", "2026-11-08.md#12:40"), { ...log("Bus pass", "2026-11-09.md#08:00"), line: "adds which Bus pass covers Kotor" }];
    const readLog = async (target: string) => {
      read.push(target);
      return target.includes("#08:00") ? [message(true, "Bus pass: 7 days or 14?"), message(false, "Seven covers Kotor and Nikko.")] : [message(true, "Resort near Perast, two nights")];
    };
    const plans = { plans: { "2026-11-08.md#12:40": "add the resort under Stay" } };
    const show = (merging = false) =>
      act(async () => root.render(<NoteNew items={items} plans={plans} readLog={readLog} agentName="Juno" today="2026-11-09" merging={merging} onOpen={(t) => opened.push(t)} onDismiss={(t) => dismissed.push(t)} onMerge={(how) => merged.push(how)} />));
    await show();
    expect(host.textContent).toContain("New · 2");
    const rows = () => [...host.querySelectorAll<HTMLButtonElement>("[data-log-row]")];
    // Rows alone: no thread read, no field, and no Merge but "Merge all".
    expect(rows().length).toBe(2);
    expect(read).toEqual([]);
    expect(host.querySelector("input")).toBeNull();
    expect([...host.querySelectorAll("button")].filter((b) => b.textContent!.startsWith("Merge")).map((b) => b.textContent)).toEqual(["Merge all"]);
    // Its day in one word, then the agent's line where it gave one (the log's words in its tooltip), else the log's words.
    expect(rows()[0].textContent).toBe("yesterdayResort near Perast");
    expect(rows()[1].textContent).toBe("todayadds which Bus pass covers Kotor");
    expect(rows()[1].querySelector("span.truncate")!.getAttribute("title")).toBe("Bus pass");
    // A click unfolds it: its thread, who said what once the agent has a say, then a line for how and Merge.
    await act(async () => rows()[1].click());
    const opened_ = () => host.querySelector<HTMLElement>("[data-log-open]");
    const how = () => host.querySelector<HTMLInputElement>("[data-log-how]");
    expect(read).toEqual(["2026-11-09.md#08:00"]);
    expect(opened_()!.textContent).toContain("MeBus pass: 7 days or 14?");
    expect(opened_()!.textContent).toContain("JunoSeven covers Kotor and Nikko.");
    expect(how()!.placeholder).toBe("How should it go in? (optional)");
    await act(async () => button(opened_()!, "Open in its day").click());
    expect(opened).toEqual(["2026-11-09.md#08:00"]);
    // Merge with nothing written: as the agent would.
    await act(async () => button(opened_()!, "Merge").click());
    expect(merged).toEqual([{ only: ["2026-11-09.md#08:00"], notes: {} }]);
    // While it runs, its Merge button says so, spinning, where the eye already is; nothing there to press.
    await show(true);
    const pressed = host.querySelector<HTMLButtonElement>("[data-log-decide] button")!;
    expect([pressed.textContent, pressed.disabled, pressed.getAttribute("aria-busy"), !!pressed.querySelector(".animate-spin")]).toEqual(["Merging…", true, "true", true]);
    expect(how()!.disabled).toBe(true);
    expect(host.querySelector('[data-log="2026-11-09.md#08:00"] [role=status]')).toBeNull();
    // Folded meanwhile, its row says it.
    await act(async () => rows()[1].click());
    expect(host.querySelector('[data-log="2026-11-09.md#08:00"] [role=status]')!.textContent).toBe("Merging…");
    await act(async () => rows()[1].click());
    await show();
    // One open at a time. With a pod's plan, what the agent would do is said over the line; my words go with the log, by Enter.
    await act(async () => rows()[0].click());
    expect(host.querySelectorAll("[data-log-open]").length).toBe(1);
    // The plan is the merge's, said apart from the thread: "Juno would …" under Juno's own posts read as one more of them.
    expect(host.querySelector("[data-log-plan]")!.textContent).toBe("Merge planAdd the resort under Stay.");
    expect(how()!.placeholder).toBe("Or say how it should go in instead (optional)");
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(how()!, " one line, under Hotels ");
      how()!.dispatchEvent(new Event("input", { bubbles: true }));
    });
    // Folded and unfolded again, what I wrote is still there.
    await act(async () => rows()[0].click());
    expect(opened_()).toBeNull();
    await act(async () => rows()[0].click());
    expect(how()!.value).toBe(" one line, under Hotels ");
    await act(async () => void how()!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })));
    expect(merged[1]).toEqual({ only: ["2026-11-08.md#12:40"], notes: { "2026-11-08.md#12:40": "one line, under Hotels" } });
    // All at once, beside the heading, asking nothing.
    await act(async () => button(host, "Merge all").click());
    expect(merged[2]).toEqual({ only: ["2026-11-08.md#12:40", "2026-11-09.md#08:00"], notes: {} });
    // The X takes a log out.
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label="Take Bus pass out of the note"]')!.click());
    expect(dismissed).toEqual(["2026-11-09.md#08:00"]);
    // Off a pod a row unfolds to its thread alone; nothing with nothing kept.
    await act(async () => root.render(<NoteNew items={items} onOpen={() => {}} onDismiss={() => {}} />));
    expect(host.textContent).not.toContain("Merge");
    expect(how()).toBeNull();
    await act(async () => root.render(<NoteNew items={[]} onOpen={() => {}} onDismiss={() => {}} />));
    expect(host.textContent).toBe("");
    root.unmount();
  });

  it("says how old a log is, muted, and folds the earlier rows: a log in New is no debt", async () => {
    expect([daysOld("2026-11-12", "2026-11-12"), daysOld("2026-11-10.md#09:00", "2026-11-12"), daysOld("2026-10-31", "2026-11-02"), daysOld("nonsense", "2026-11-12"), daysOld("2026-11-13", "2026-11-12")]).toEqual([0, 2, 2, 0, 0]);
    const host = document.body.appendChild(document.createElement("div"));
    const root = createRoot(host);
    const items = [1, 2, 3, 4, 5, 6, 7, 8].map((d) => log(`Log ${d}`, `2026-11-0${d}.md#09:00`));
    await act(async () => root.render(<NoteNew items={items} today="2026-11-09" onOpen={() => {}} onDismiss={() => {}} />));
    // New holds as many as I keep (epic proposals); the last four rows show, the earlier ones behind a word.
    expect(host.textContent).toContain("New · 8");
    const rows = () => [...host.querySelectorAll<HTMLButtonElement>("[data-log-row]")];
    expect(rows().map((r) => r.querySelector("span.truncate")!.textContent)).toEqual(["Log 5", "Log 6", "Log 7", "Log 8"]);
    expect(rows()[0].textContent).toBe("Nov 5Log 5");
    // Until epic proposals: the warning colour after two days, and "merge or drop it while you remember".
    expect(host.querySelector(".text-warning")).toBeNull();
    expect(host.textContent).not.toContain("merge or drop it");
    await act(async () => button(host, "4 earlier").click());
    expect(rows().length).toBe(8);
    root.unmount();
  });

  it("lists the logs the agent proposed with those kept, the same rows", async () => {
    // The developer, 2026-12-02: kept from the pane's Recent first, a log then had to be found in its note and
    // merged or taken out, "what is this 2 step achieving?". And 2026-12-03, on a "suggested" mark and a "Keep,
    // don't merge" for the agent's: "it's another complexity. keep them consistent".
    const host = document.body.appendChild(document.createElement("div"));
    const root = createRoot(host);
    const did: string[] = [];
    const merged: MergeHow[] = [];
    const items = [log("Bus pass", "2026-11-09.md#08:00")];
    const proposed = [
      { thread: "2026-11-10.md#21:08", note: "Kotor trip", words: "when is the signup due?", line: "adds the registration dates", proposed: "2026-11-11 00:05" },
      // Kept meanwhile: shown once, as kept.
      { thread: "2026-11-09.md#08:00", note: "Kotor trip", words: "Bus pass", line: "adds the pass", proposed: "2026-11-11 00:05" },
    ];
    const show = (pod = true) =>
      act(async () => root.render(<NoteNew items={items} proposed={proposed} agentName="Juno" today="2026-11-11" onOpen={() => {}} onDismiss={(t) => did.push(`dismiss ${t}`)} onMerge={pod ? (how) => merged.push(how) : undefined} onDrop={pod ? (t) => did.push(`drop ${t}`) : undefined} />));
    await show();
    expect(host.textContent).toContain("New · 2");
    const rows = () => [...host.querySelectorAll<HTMLButtonElement>("[data-log-row]")];
    // No mark on the agent's: a row as mine is.
    expect(rows().map((r) => r.textContent)).toEqual(["Nov 9Bus pass", "yesterdayadds the registration dates"]);
    // "Merge all" takes both; opened, the agent's has Merge and nothing else.
    await act(async () => button(host, "Merge all").click());
    expect(merged).toEqual([{ only: ["2026-11-09.md#08:00", "2026-11-10.md#21:08"], notes: {} }]);
    await act(async () => rows()[1].click());
    const open = host.querySelector<HTMLElement>("[data-log-decide]")!;
    expect([...open.querySelectorAll("button")].map((b) => b.textContent)).toEqual(["Merge"]);
    await act(async () => button(open, "Merge").click());
    expect(merged[1]).toEqual({ only: ["2026-11-10.md#21:08"], notes: {} });
    // The same X on both: the agent's is dropped as a wrong match, mine taken out of the note.
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label="Take when is the signup due? out of the note"]')!.click());
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label="Take Bus pass out of the note"]')!.click());
    expect(did).toEqual(["drop 2026-11-10.md#21:08", "dismiss 2026-11-09.md#08:00"]);
    // Off a pod, which alone answers the agent's: shown, with nothing to press.
    await show(false);
    expect(rows().length).toBe(2);
    expect(host.querySelector('button[aria-label="Take when is the signup due? out of the note"]')).toBeNull();
    // Only the agent's: the list is there for them.
    await act(async () => root.render(<NoteNew items={[]} proposed={proposed.slice(0, 1)} onOpen={() => {}} onDismiss={() => {}} />));
    expect(host.textContent).toContain("New · 1");
    root.unmount();
  });

  it("keeps a note's rare things in one menu by its title", async () => {
    // The developer, 2026-11-23: unfolded under the title they were a row of words.
    const { NoteMore } = await import("./NoteList");
    const host = document.body.appendChild(document.createElement("div"));
    const root = createRoot(host);
    const did: string[] = [];
    await act(async () =>
      root.render(
        <NoteMore
          path="notes/Trip.md"
          items={[
            { label: "Copy link", keep: true, run: () => did.push("copy") },
            { label: "Archive", run: () => did.push("archive") },
          ]}
        />,
      ),
    );
    const more = host.querySelector<HTMLButtonElement>("[data-note-more]")!;
    const items = () => [...host.querySelectorAll("[role=menuitem]")].map((b) => b.textContent);
    // Closed: nothing of it on the page.
    expect(items()).toEqual([]);
    expect(host.textContent).not.toContain("notes/Trip.md");
    await act(async () => more.click());
    expect(items()).toEqual(["Copy link", "Archive"]);
    expect(host.textContent).toContain("notes/Trip.md");
    // Copy link keeps it open, to say it was copied; another closes it.
    await act(async () => host.querySelector<HTMLButtonElement>("[role=menuitem]")!.click());
    expect(items()).toEqual(["Copy link", "Archive"]);
    await act(async () => host.querySelectorAll<HTMLButtonElement>("[role=menuitem]")[1].click());
    expect(items()).toEqual([]);
    expect(did).toEqual(["copy", "archive"]);
    root.unmount();
  });

  it("tells an update to a merged log from a new one: what is new since, Refresh and its X skips", async () => {
    const host = document.body.appendChild(document.createElement("div"));
    const root = createRoot(host);
    const skipped: string[] = [];
    const dismissed: string[] = [];
    const merged: MergeHow[] = [];
    const items = [log("Bus pass", "2026-11-09.md#08:00"), log("Resort booking", "2026-11-07.md#13:45", { updated: true })];
    const readLog = async () => [message(true, "Resort booking"), message(true, "Booked for the 27th")];
    const plans = { plans: {}, merged: { "2026-11-07.md#13:45": 1 } };
    await act(async () => root.render(<NoteNew items={items} plans={plans} readLog={readLog} onOpen={() => {}} onDismiss={(t) => dismissed.push(t)} onSkip={(t) => skipped.push(t)} onMerge={(how) => merged.push(how)} />));
    expect(host.textContent).toContain("1 new · 1 update");
    const update = host.querySelector<HTMLElement>('[data-log="2026-11-07.md#13:45"]')!;
    expect(update.querySelector("[data-log-row]")!.textContent).toContain("Resort bookingupdate");
    // Unfolded: only the posts since it was merged.
    await act(async () => update.querySelector<HTMLButtonElement>("[data-log-row]")!.click());
    expect(update.textContent).toContain("New since it was merged:");
    expect(update.querySelector("[data-log-thread]")!.textContent).toBe("Booked for the 27th");
    await act(async () => button(update, "Refresh").click());
    expect(merged).toEqual([{ only: ["2026-11-07.md#13:45"], notes: {} }]);
    await act(async () => update.querySelector<HTMLButtonElement>('button[aria-label="Skip the update to Resort booking"]')!.click());
    expect([skipped, dismissed]).toEqual([["2026-11-07.md#13:45"], []]);
    root.unmount();
  });

  it("keeps a log a merge left out for me: merge it anyway, or take it out", async () => {
    const host = document.body.appendChild(document.createElement("div"));
    const root = createRoot(host);
    const forced: string[] = [];
    const dismissed: string[] = [];
    const items = [log("Lunch was good", "2026-11-08.md#13:00", { left_out: true })];
    await act(async () => root.render(<NoteNew items={items} onOpen={() => {}} onDismiss={(t) => dismissed.push(t)} onForce={(t) => forced.push(t)} onMerge={() => {}} />));
    expect(host.textContent).toContain("1 left out");
    expect(host.textContent).toContain("its X takes only that log out of the note");
    // Nothing for Merge until one is merged anyway.
    expect(host.querySelector('button[title="Fold this log into the document"]')).toBeNull();
    expect(host.textContent).not.toContain("Merge all");
    // Unfolded, it has its thread and no Merge of its own.
    await act(async () => host.querySelector<HTMLButtonElement>("[data-log-row]")!.click());
    expect(host.querySelector("[data-log-decide]")).toBeNull();
    await act(async () => button(host, "Merge anyway").click());
    expect(forced).toEqual(["2026-11-08.md#13:00"]);
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label="Take Lunch was good out of the note"]')!.click());
    expect(dismissed).toEqual(["2026-11-08.md#13:00"]);
    root.unmount();
  });

  it("merges again as I say, from the merge's line", async () => {
    const host = document.body.appendChild(document.createElement("div"));
    const root = createRoot(host);
    const redone: string[] = [];
    await act(async () => root.render(<NoteMerged merged={1} log={{ label: "Katsuya", target: "2026-11-08.md#09:10" }} onUndo={() => {}} onRedo={(note) => redone.push(note)} />));
    expect(host.querySelector("textarea")).toBeNull();
    await act(async () => host.querySelector<HTMLButtonElement>("[data-redo]")!.click());
    const box = host.querySelector<HTMLTextAreaElement>("textarea[aria-label='How should the merge have gone?']")!;
    // Nothing to redo with until I say how.
    expect(button(host, "Merge again").disabled).toBe(true);
    await type(box, "shorter: one line");
    await act(async () => button(host, "Merge again").click());
    expect(redone).toEqual(["shorter: one line"]);
    expect(host.querySelector("textarea")).toBeNull();
    // Not offered for a take-out, or where the page can't redo it.
    await act(async () => root.render(<NoteMerged merged={1} onUndo={() => {}} />));
    expect(host.querySelector("[data-redo]")).toBeNull();
    await act(async () => root.render(<NoteMerged merged={0} tookOut onUndo={() => {}} onRedo={() => {}} />));
    expect(host.querySelector("[data-redo]")).toBeNull();
    root.unmount();
  });
});
