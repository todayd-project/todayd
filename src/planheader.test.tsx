// @vitest-environment jsdom
//
// The head of a week's plan (PlanHeader.tsx): the weeks beside it, a week
// picked from a month, and the way back to this week.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { PlanWeek } from "./api";
import { planFile, planOfFile } from "./plan";
import { PlanHeader, PlanJump, weekWord } from "./PlanHeader";
import { fileKey, takesSuggestions } from "./memory";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let host: HTMLElement;
let weeks: (string | undefined)[];
let backs: number;

beforeEach(() => {
  host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
  weeks = [];
  backs = 0;
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const thisWeek: PlanWeek = { week: "2026-10-18", title: "Oct 18 – 24", before: "2026-10-11", after: "2026-10-25", this_week: "2026-10-18", today: "2026-10-20" };
const nextWeek: PlanWeek = { ...thisWeek, week: "2026-10-25", title: "Oct 25 – 31", before: "2026-10-18", after: "2026-11-01" };

const render = (plan: PlanWeek) => act(async () => root.render(<PlanHeader plan={plan} onWeek={(date) => weeks.push(date)} onToday={() => backs++} />));
const click = (el: Element | null | undefined) => act(async () => (el as HTMLElement).click());

describe("a plan's head", () => {
  it("has a way to today's card in this week only, while the card is out of sight", async () => {
    let jumps = 0;
    const jump = (plan: PlanWeek, away: "up" | "down" | null) => act(async () => root.render(<PlanJump plan={plan} away={away} onJump={() => jumps++} />));
    await jump(thisWeek, null);
    expect(document.querySelector("[data-plan-jump]")).toBeNull();
    await jump(thisWeek, "down");
    expect(document.querySelector("[data-plan-jump]")!.textContent?.trim()).toBe("Tuesday");
    await click(document.querySelector("[data-plan-jump]"));
    expect(jumps).toBe(1);
    await jump(nextWeek, "down");
    expect(document.querySelector("[data-plan-jump]")).toBeNull();
  });

  it("names a week in a word", () => {
    expect(weekWord(thisWeek)).toBe("This week");
    expect(weekWord(nextWeek)).toBe("Next week");
    expect(weekWord({ ...thisWeek, week: "2026-10-11" })).toBe("Last week");
    expect(weekWord({ ...thisWeek, week: "2026-11-08" })).toBe("Week of Nov 8");
  });

  it("names the week and steps to the weeks beside it", async () => {
    await render(thisWeek);
    expect(document.querySelector("[data-plan-week]")!.textContent).toBe("This week");
    await click(document.querySelector("button[title='The week after']"));
    await click(document.querySelector("button[title='The week before']"));
    expect(weeks).toEqual(["2026-10-25", "2026-10-11"]);
  });

  it("offers the way back to this week from another week, in the month it opens", async () => {
    await render(thisWeek);
    await click(document.querySelector("[data-plan-pick]"));
    expect(document.querySelector("[data-plan-this-week]")).toBeNull();
    await render(nextWeek);
    await click(document.querySelector("[data-plan-pick]"));
    await click(document.querySelector("[data-plan-this-week]"));
    expect(weeks).toEqual([undefined]);
  });

  it("opens a month to pick a week from, and puts it away on Esc", async () => {
    await render(thisWeek);
    expect(document.querySelector("[data-plan-picker]")).toBeNull();
    await click(document.querySelector("[data-plan-pick]"));
    expect(document.querySelector("[data-plan-picker]")).not.toBeNull();
    await act(async () => void window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" })));
    expect(document.querySelector("[data-plan-picker]")).toBeNull();
  });

  it("goes back to today", async () => {
    await render(thisWeek);
    await click([...document.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Today"));
    expect(backs).toBe(1);
  });
});

describe("a plan as a page's file", () => {
  it("is named by its week, and kept in plans/", () => {
    expect(planFile("2026-10-18")).toBe("plan:2026-10-18");
    expect(planOfFile("plan:2026-10-18")).toBe("2026-10-18");
    expect(planOfFile("Facts")).toBeNull();
    expect(fileKey("plan:2026-10-18")).toBe("plans/2026-10-18");
    // Lines changed here and on another device at once are shown to settle, as a day's are.
    expect(takesSuggestions("plan:2026-10-18")).toBe(true);
  });
});
