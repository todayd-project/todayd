// @vitest-environment jsdom
//
// The desktop's pop-up for a reminder just due (ReminderPopup.tsx): shown
// once per reminder, opened by a click, dismissed by its X or by itself
// after a while, held while the pointer is on it.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { JustDue } from "./api";
import { POPUP_MS, ReminderPopups, takeNew, withNew } from "./ReminderPopup";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const due = (text: string, when = "2026-11-06 19:00"): JustDue => ({ list: "Default Reminders", when, label: "Today 19:00", text });

describe("which reminders pop up", () => {
  it("shows each reminder once per journal, a new time again", () => {
    const shown = new Set<string>();
    expect(takeNew("/j", [due("Call mom")], shown)).toEqual([due("Call mom")]);
    expect(takeNew("/j", [due("Call mom")], shown)).toEqual([]);
    expect(takeNew("/other", [due("Call mom")], shown)).toEqual([due("Call mom")]);
    expect(takeNew("/j", [due("Call mom", "2026-11-06 19:30")], shown)).toHaveLength(1);
  });

  it("keeps at most three, the newest", () => {
    const four = ["a", "b", "c", "d"].map((t) => due(t));
    expect(withNew(four.slice(0, 2), four.slice(2)).map((r) => r.text)).toEqual(["b", "c", "d"]);
  });
});

describe("the pop-up", () => {
  let root: Root;
  let popups: JustDue[];
  const opened: JustDue[] = [];
  const render = () =>
    act(() =>
      root.render(
        <ReminderPopups
          popups={popups}
          onOpen={(r) => opened.push(r)}
          onDismiss={(r) => {
            popups = popups.filter((p) => p !== r);
            render();
          }}
        />,
      ),
    );
  const box = () => document.querySelector("[role=status] > div") as HTMLElement | null;

  beforeEach(() => {
    vi.useFakeTimers();
    const host = document.createElement("div");
    document.body.append(host);
    root = createRoot(host);
    popups = [due("Call mom")];
    opened.length = 0;
    render();
  });

  afterEach(() => {
    act(() => root.unmount());
    document.body.innerHTML = "";
    vi.useRealTimers();
  });

  it("shows the words and the time, and a click opens it", () => {
    expect(box()?.textContent).toContain("Call mom");
    expect(box()?.textContent).toContain("Today 19:00");
    act(() => (document.querySelector("button[title^=Open]") as HTMLElement).click());
    expect(opened.map((r) => r.text)).toEqual(["Call mom"]);
  });

  it("goes with its X", () => {
    act(() => (document.querySelector("button[title=Dismiss]") as HTMLElement).click());
    expect(box()).toBeNull();
  });

  it("goes by itself when ignored, but not while the pointer is on it", () => {
    act(() => box()!.dispatchEvent(new MouseEvent("mouseover", { bubbles: true })));
    act(() => vi.advanceTimersByTime(POPUP_MS + 1000));
    expect(box()).not.toBeNull();
    act(() => box()!.dispatchEvent(new MouseEvent("mouseout", { bubbles: true })));
    act(() => vi.advanceTimersByTime(POPUP_MS + 1000));
    expect(box()).toBeNull();
    expect(opened).toEqual([]);
  });
});
