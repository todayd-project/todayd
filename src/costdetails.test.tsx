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
const { CostDetails } = await import("./CostDetails");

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
    expect(text).toContain("My Journal · notes/Issues");
    const week = [...host.querySelectorAll("button")].find((b) => b.textContent === "7 days")!;
    await act(async () => week.click());
    expect(asked).toEqual([1, 7]);
    root.unmount();
  });
});
