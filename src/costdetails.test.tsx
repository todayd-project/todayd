// @vitest-environment jsdom
//
// The agent's cost in detail (settings, opened by Details): by feature in
// words, by journal when there are several, the costliest items, and a
// period to pick.

import { act } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, it, vi } from "vitest";
import type { UsageReport } from "./api";

const asked: number[] = [];
const row = (name: string, usd: number, stopped = 0) => ({ name, calls: 2, input: 1000, output: 10, cache_read: 0, cache_write: 0, usd, stopped });
const report: UsageReport = {
  days: 1,
  from: "2026-11-08",
  calls: 6,
  usd: 1.5,
  stopped_usd: 0.25,
  features: [row("merge", 1), row("link", 0.25, 1), row("section", 0.25)],
  journals: [row("My Journal", 1.25), row("(none)", 0.25)],
  items: [row("My Journal · notes/Issues", 1)],
};
vi.mock("./api", () => ({ api: { agentUsage: (days: number) => (asked.push(days), Promise.resolve(report)) } }));
vi.mock("./Pairing", () => ({ errorText: String }));
const { CostDetails, itemName } = await import("./CostDetails");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe("the agent's cost in detail", () => {
  it("shows today's by feature, journal and item, and another period when picked", async () => {
    const host = document.body.appendChild(document.createElement("div"));
    const root = createRoot(host);
    await act(async () => root.render(<CostDetails />));
    expect(asked).toEqual([1]);
    const text = host.textContent!;
    expect(text).toContain("$1.50 in 6 calls, $0.25 of it in calls stopped midway");
    expect(text).toContain("Note merges");
    expect(text).toContain("Link summaries · 1 stopped");
    expect(text).toContain("Agent sections");
    expect(text).toContain("The pod (checks)");
    // The item by its note's title: one journal on the pod, so its name isn't said.
    expect(text).toContain("Issues");
    expect(text).not.toContain("notes/Issues");
    const week = [...host.querySelectorAll("button")].find((b) => b.textContent === "7 days")!;
    await act(async () => week.click());
    expect(asked).toEqual([1, 7]);
    root.unmount();
  });

  it("names a costly item in words: a day by its date and the entry's time, a note by its title", () => {
    expect(itemName("Garden log · 2026-03-02.md#09:15", 1)).toBe("Mar 2, 09:15");
    expect(itemName("Garden log · 2026-03-02.md", 1)).toBe("Mar 2");
    expect(itemName("Garden log · notes/Seed orders", 1)).toBe("Seed orders");
    expect(itemName("Garden log · notes/Seed orders/threads.md", 1)).toBe("Seed orders");
    // With several journals on the pod, whose it is.
    expect(itemName("Garden log · notes/Seed orders.md", 2)).toBe("Garden log · Seed orders");
    // Another shape is left as the pod named it.
    expect(itemName("a check", 1)).toBe("a check");
  });
});
