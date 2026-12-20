// @vitest-environment jsdom
//
// The round buttons in a page's corner (PaneButtons): the other places a
// tap away, never the page I'm on (the developer, 2026-11-09: a note's
// page showed Notes, and no way to today).

import { act } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, it } from "vitest";
import { PaneButtons, type Corner } from "./PaneButtons";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe("the corner's buttons", () => {
  const did: string[] = [];
  const corner = (here: Corner["here"], workflows?: Corner["workflows"]): Corner => ({ here, openPane: (tab) => did.push(tab), openToday: () => did.push("today"), workflows });
  const show = async (c: Corner) => {
    const host = document.body.appendChild(document.createElement("div"));
    const root = createRoot(host);
    await act(async () => root.render(<PaneButtons corner={c} />));
    const labels = [...host.querySelectorAll("button")].map((b) => b.getAttribute("aria-label"));
    const click = (label: string) => act(async () => host.querySelector<HTMLButtonElement>(`button[aria-label="${label}"]`)!.click());
    return { host, root, labels, click };
  };

  it("leaves out the page it is on, and each opens the place it names", async () => {
    did.length = 0;
    const day = await show(corner("day"));
    expect(day.labels).toEqual(["Notes", "Reminders"]);
    const note = await show(corner("note"));
    expect(note.labels).toEqual(["Today", "Reminders"]);
    await note.click("Today");
    await note.click("Reminders");
    const list = await show(corner("reminders"));
    expect(list.labels).toEqual(["Today", "Notes"]);
    await list.click("Notes");
    expect(did).toEqual(["today", "reminders", "notes"]);
    for (const s of [day, note, list]) s.root.unmount();
  });

  it("has the workflows' sign when some are open", async () => {
    did.length = 0;
    const { host, root, labels, click } = await show(corner("note", { count: 2, needsYou: true, label: "2 workflows open", open: () => did.push("workflows") }));
    expect(labels).toEqual(["Today", "Reminders", "2 workflows open"]);
    await click("2 workflows open");
    expect(did).toEqual(["workflows"]);
    expect(host.querySelector("[data-workflows-indicator]")!.textContent).toBe("2");
    root.unmount();
  });
});
