// @vitest-environment jsdom
//
// The Reminders view (ReminderView.tsx, REM-6): reminders as rows in
// groups, the box that adds one with a time from its chip, and edits from
// a row, each one command to Rust.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ReminderRow } from "./api";
import { saysYear } from "./daytitle";

const row = (text: string, group: ReminderRow["group"], label: string, more: Partial<ReminderRow> = {}): ReminderRow => ({
  line: `- [${group === "done" ? "x" : " "}] 2026-11-07 09:00 ${text}`,
  done: group === "done",
  when: "2026-11-07 09:00",
  label,
  text,
  context: null,
  repeat: null,
  group,
  ...more,
});

let rows: ReminderRow[] = [];
const calls: unknown[][] = [];
let asked = true;
vi.mock("./api", () => ({
  JOBS: "@jobs",
  REPEATS: ["every day", "every weekday", "every week", "every month"],
  isApiError: (e: unknown) => typeof e === "object" && e !== null && "kind" in e,
  api: {
    reminderRows: async () => rows,
    reminderTimes: async () => [
      { label: "Tomorrow · Tomorrow 9:00", when: "2026-11-07 09:00" },
      { label: "Next week · Mon 9 Nov 9:00", when: "2026-11-09 09:00" },
    ],
    reminderLabel: async (when: string) => `words of ${when}`,
    reminderAdd: async (...args: unknown[]) => (calls.push(["add", ...args]), rows),
    reminderEdit: async (...args: unknown[]) => (calls.push(["edit", ...args]), rows),
    reminderClearCompleted: async (...args: unknown[]) => (calls.push(["clear", ...args]), rows),
    linkPreview: async () => ({ title: "Friday, November 6", text: "// remind me to call mom" }),
  },
}));
vi.mock("./dialog", () => ({ ask: async () => asked }));
let phone = false;
vi.mock("./device", () => ({
  get isPhone() {
    return phone;
  },
  isNarrow: () => phone,
}));
const { ReminderView } = await import("./ReminderView");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let host: HTMLDivElement;
let opened: string[];

async function render(name = "Default Reminders") {
  await act(async () => root.render(<ReminderView name={name} agentName="Iris" version={0} onChanged={() => {}} onError={(m) => calls.push(["error", m])} onOpenContext={(t) => opened.push(t)} />));
}

const button = (text: string) => [...host.querySelectorAll("button")].find((b) => b.textContent === text)!;
const input = () => host.querySelector<HTMLInputElement>('input[aria-label="Add a reminder"]')!;

function type(el: HTMLInputElement | HTMLTextAreaElement, value: string) {
  const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  const set = Object.getOwnPropertyDescriptor(proto, "value")!.set!;
  set.call(el, value);
  el.dispatchEvent(new Event("input", { bubbles: true }));
}

beforeEach(() => {
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  rows = [];
  calls.length = 0;
  opened = [];
  asked = true;
  phone = false;
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

describe("the Reminders view", () => {
  it("scrolls to a reminder opened from search and flashes it, a done one unfolding Completed", async () => {
    rows = [row("Call mom", "today", "Today 9:00"), row("Book the resort", "done", "Sat 7 Nov 9:00")];
    let flashed = 0;
    await act(async () =>
      root.render(
        <ReminderView name="Default Reminders" version={0} onChanged={() => {}} onError={() => {}} onOpenContext={() => {}} flash={{ line: rows[1].line, n: 1 }} onFlashed={() => flashed++} />,
      ),
    );
    await act(async () => new Promise<void>((done) => requestAnimationFrame(() => done())));
    const el = host.querySelector<HTMLElement>(`[data-line="${rows[1].line}"]`)!;
    expect(el.classList.contains("cm-link-flash")).toBe(true);
    expect(flashed).toBe(1);
  });

  it("says how to start when the list is empty", async () => {
    await render();
    expect(host.textContent).toContain("No reminders yet.");
    expect(input().placeholder).toBe("Add a reminder");
  });

  it("shows the reminders in groups, the completed folded", async () => {
    rows = [row("late", "overdue", "Today 9:00"), row("tonight", "today", "Today 18:00"), row("call mom", "tomorrow", "Tomorrow 9:00"), row("someday", "no_time", ""), row("old", "done", "Sun 1 Nov 9:00")];
    await render();
    const titles = [...host.querySelectorAll("h2")].map((h) => h.textContent);
    expect(titles).toEqual(["Overdue", "Today", "Tomorrow", "No time"]);
    expect(host.textContent).toContain("Set a time");
    expect(host.textContent).toContain("Completed · 1");
    expect(host.textContent).not.toContain("old");
    await act(async () => button("Completed · 1").click());
    expect(host.textContent).toContain("old");
  });

  it("adds what I typed at tomorrow 9:00, or at the time picked on the chip", async () => {
    await render();
    await act(async () => type(input(), "Call mom"));
    await act(async () => input().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })));
    expect(calls).toEqual([["add", "Default Reminders", "Call mom", null, null]]);
    expect(input().value).toBe("");

    await act(async () => type(input(), "Dentist"));
    await act(async () => button("Tomorrow 9:00").click());
    await act(async () => [...host.querySelectorAll("button")].find((b) => b.textContent?.startsWith("Next week"))!.click());
    expect(button("Mon 9 Nov 9:00")).toBeTruthy();
    await act(async () => button("Add").click());
    expect(calls[1]).toEqual(["add", "Default Reminders", "Dentist", "2026-11-09 09:00", null]);
  });

  it("opens the date and time to pick on the reminder's own, so a new time keeps its date", async () => {
    // On the phone, 2026-11-21: they opened on today 9:00, and a new time alone moved a reminder of the 25th to today.
    const r = row("call mom", "later", "Wed 25 Nov 15:00", { when: "2026-11-25 15:00" });
    rows = [r];
    await render();
    await act(async () => button("Wed 25 Nov 15:00").click());
    // The desktop: the day and the time in words, a calendar and a clock of the app's under them
    // (Calendar.tsx, ClockFace.tsx), not the webview's fields.
    const date = host.querySelector<HTMLButtonElement>('button[aria-label="Date"]')!;
    const time = () => host.querySelector<HTMLButtonElement>('button[aria-label="Time"]')!;
    // A day of another year than this one, more than half a year away, is said with its year (`saysYear`).
    const day = saysYear(new Date(2026, 10, 25), new Date()) ? "Wed 25 Nov 2026" : "Wed 25 Nov";
    expect([date.textContent, time().textContent]).toEqual([day, "15:00"]);
    // The clock, as the phone's: 3 lit with PM, an hour turning it to the minutes, a minute closing it.
    await act(async () => time().click());
    expect(host.querySelector('[aria-pressed="true"][aria-label="3"]')).not.toBeNull();
    expect(host.querySelector('[aria-pressed="true"][aria-label="PM"]')).not.toBeNull();
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label="4"]')!.click());
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label="30"]')!.click());
    expect(host.querySelector('[aria-label="Pick a time"]')).toBeNull();
    expect(time().textContent).toBe("16:30");
    // Nothing is set until Set.
    expect(calls).toEqual([]);
    await act(async () => button("Set").click());
    expect(calls.at(-1)).toEqual(["edit", "Default Reminders", r.line, { kind: "when", when: "2026-11-25 16:30" }]);
    // The calendar opens on the reminder's month, its day lit; a day picked closes it and waits for Set.
    await act(async () => button("Wed 25 Nov 15:00").click());
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label="Date"]')!.click());
    expect(host.querySelector('[aria-pressed="true"][aria-label^="Wed 25 Nov"]')).not.toBeNull();
    await act(async () => host.querySelector<HTMLButtonElement>('[aria-label^="Fri 27 Nov"]')!.click());
    expect(host.querySelector('[aria-label="Pick a day"]')).toBeNull();
    expect(host.querySelector('button[aria-label="Date"]')!.textContent).toBe(day.replace("Wed 25", "Fri 27"));
    await act(async () => button("Set").click());
    expect(calls.at(-1)).toEqual(["edit", "Default Reminders", r.line, { kind: "when", when: "2026-11-27 15:00" }]);
  });

  it("on a phone sets a picked date or time at once, with no Set of its own, and words it on the add box's chip", async () => {
    phone = true;
    const r = row("call mom", "later", "Wed 25 Nov 15:00", { when: "2026-11-25 15:00" });
    rows = [r];
    await render();
    const field = (name: string) => host.querySelector<HTMLInputElement>(`input[aria-label="${name}"]`)!;
    await act(async () => button("Wed 25 Nov 15:00").click());
    expect(button("Set")).toBeUndefined();
    await act(async () => type(field("Date"), "2026-11-27"));
    expect(calls.at(-1)).toEqual(["edit", "Default Reminders", r.line, { kind: "when", when: "2026-11-27 15:00" }]);
    // A new reminder: the fields start at tomorrow 9:00, and the menu stays for the time after the date.
    await act(async () => button("Wed 25 Nov 15:00").click());
    await act(async () => button("Tomorrow 9:00").click());
    expect(field("Time").value).toBe("09:00");
    await act(async () => type(field("Date"), "2026-11-28"));
    await act(async () => type(field("Time"), "14:00"));
    expect(button("words of 2026-11-28 14:00")).toBeTruthy();
    await act(async () => type(input(), "Dentist"));
    await act(async () => button("Add").click());
    expect(calls.at(-1)).toEqual(["add", "Default Reminders", "Dentist", "2026-11-28 14:00", null]);
  });

  it("ticks, snoozes, renames and deletes a row by its line", async () => {
    const r = row("call mom", "tomorrow", "Tomorrow 9:00");
    rows = [r];
    await render();
    await act(async () => host.querySelector<HTMLButtonElement>('[role="checkbox"]')!.click());
    expect(calls.at(-1)).toEqual(["edit", "Default Reminders", r.line, { kind: "done", done: true }]);
    // The row's chip: the add box has one with the same words.
    const chips = [...host.querySelectorAll("button")].filter((b) => b.textContent === "Tomorrow 9:00");
    await act(async () => chips.at(-1)!.click());
    await act(async () => [...host.querySelectorAll("button")].find((b) => b.textContent?.startsWith("Next week"))!.click());
    expect(calls.at(-1)).toEqual(["edit", "Default Reminders", r.line, { kind: "when", when: "2026-11-09 09:00" }]);
    await act(async () => button("call mom").click());
    const words = host.querySelector<HTMLTextAreaElement>("textarea")!;
    await act(async () => type(words, "call dad"));
    await act(async () => words.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })));
    expect(calls.at(-1)).toEqual(["edit", "Default Reminders", r.line, { kind: "text", text: "call dad" }]);
    // Deleting asks first: kept, nothing sent; confirmed, deleted.
    const before = calls.length;
    asked = false;
    await act(async () => host.querySelector<HTMLButtonElement>('[aria-label="Delete"]')!.click());
    expect(calls.length).toBe(before);
    asked = true;
    await act(async () => host.querySelector<HTMLButtonElement>('[aria-label="Delete"]')!.click());
    expect(calls.at(-1)).toEqual(["edit", "Default Reminders", r.line, { kind: "delete" }]);
  });

  it("shows where a reminder came from under it, and opens it", async () => {
    rows = [row("call mom", "tomorrow", "Tomorrow 9:00", { context: "2026-11-06.md#09:12" })];
    await render();
    await act(async () => host.querySelector<HTMLButtonElement>('[aria-label="Where it came from"]')!.click());
    expect(host.textContent).toContain("Friday, November 6 · 09:12");
    expect(host.textContent).toContain("// remind me to call mom");
    await act(async () => host.querySelector<HTMLButtonElement>('[aria-label="Open in the day"]')!.click());
    expect(opened).toEqual(["2026-11-06.md#09:12"]);
  });

  it("clears the completed after asking", async () => {
    rows = [row("old", "done", "Sun 1 Nov 9:00")];
    await render();
    asked = false;
    await act(async () => button("Clear completed").click());
    expect(calls).toEqual([]);
    asked = true;
    await act(async () => button("Clear completed").click());
    expect(calls).toEqual([["clear", "Default Reminders"]]);
  });

  it("sets a repeat from the chip, shows it, and adds one repeating", async () => {
    const r = row("stand-up", "tomorrow", "Tomorrow 9:00", { repeat: "every weekday" });
    rows = [r];
    await render();
    // The row's chip shows its repeat.
    const chip = [...host.querySelectorAll("button")].find((b) => b.title === "Change the time (repeats every weekday)")!;
    expect(chip.textContent).toBe("Tomorrow 9:00weekday");
    await act(async () => chip.click());
    // Folded to one row naming it; a tap opens the choices.
    expect(host.querySelector("[aria-pressed]")).toBeNull();
    const fold = () => [...host.querySelectorAll("button")].find((b) => b.hasAttribute("aria-expanded") && b.textContent!.startsWith("Repeat"))!;
    expect(fold().textContent).toBe("Repeat· weekday");
    await act(async () => fold().click());
    expect(button("weekday").getAttribute("aria-pressed")).toBe("true");
    await act(async () => button("never").click());
    expect(calls.at(-1)).toEqual(["edit", "Default Reminders", r.line, { kind: "repeat", repeat: null }]);
    // The menu stays open, the choices folded back.
    expect(fold().getAttribute("aria-expanded")).toBe("false");
    await act(async () => fold().click());
    await act(async () => button("month").click());
    expect(calls.at(-1)).toEqual(["edit", "Default Reminders", r.line, { kind: "repeat", repeat: "every month" }]);
    // A press elsewhere closes it.
    await act(async () => document.body.dispatchEvent(new MouseEvent("mousedown", { bubbles: true })));
    expect(host.querySelector("[aria-expanded]")).toBeNull();
    // The add box's chip: a new one repeating every day.
    await act(async () => type(input(), "Water the plants"));
    const addChip = [...host.querySelectorAll("button")].find((b) => b.textContent === "Tomorrow 9:00")!;
    await act(async () => addChip.click());
    await act(async () => fold().click());
    await act(async () => button("day").click());
    await act(async () => button("Add").click());
    expect(calls.at(-1)).toEqual(["add", "Default Reminders", "Water the plants", null, "every day"]);
  });

  it("words the agent's jobs list as jobs", async () => {
    await render("@jobs");
    expect(host.textContent).toContain("No jobs yet.");
    expect(host.textContent).toContain("Iris does it");
    const box = host.querySelector<HTMLInputElement>('input[aria-label="Add a job for Iris"]')!;
    await act(async () => type(box, "Check the S&P"));
    await act(async () => box.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })));
    expect(calls).toEqual([["add", "@jobs", "Check the S&P", null, null]]);
  });
});
