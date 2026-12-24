// @vitest-environment jsdom
//
// Settings' switch for search by meaning in a local journal: shown only where the model can run, set through Rust,
// and under it the line Rust gives (a download's progress comes as events).

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { MeaningSettings } from "./api";

let now: MeaningSettings = { offered: true, on: false, line: "", failed: false };
let heard: (said: MeaningSettings) => void = () => {};
// Rust tells the page of the change, then answers; `late` holds the answer back, as the real one can be.
let late: (() => void) | null = null;
let hold = false;
const set = vi.fn((on: boolean) => {
  now = { ...now, on, line: on ? "Downloads and runs when a local journal is open." : "" };
  const answer = now;
  heard(answer);
  return hold ? new Promise<MeaningSettings>((say) => (late = () => say(answer))) : Promise.resolve(answer);
});
vi.mock("./api", () => ({
  api: { meaningSettings: () => Promise.resolve(now), meaningSet: (on: boolean) => set(on) },
  onMeaningStatus: (onStatus: (said: MeaningSettings) => void) => {
    heard = onStatus;
    return Promise.resolve(() => {});
  },
}));
const { MeaningSwitch } = await import("./MeaningSwitch");
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
beforeEach(() => {
  root = createRoot(document.body.appendChild(document.createElement("div")));
});
afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

it("turns search by meaning on and says what Rust says of it", async () => {
  await act(async () => root.render(<MeaningSwitch />));
  const box = () => document.querySelector("[data-meaning] input") as HTMLInputElement;
  const line = () => document.querySelector("[data-meaning-line]");
  expect(box().checked).toBe(false);
  expect(line()).toBeNull();
  await act(async () => box().click());
  expect(set).toHaveBeenCalledWith(true);
  expect(box().checked).toBe(true);
  expect(line()?.textContent).toBe("Downloads and runs when a local journal is open.");
  // A download's progress, then a failure, as they come.
  await act(async () => heard({ ...now, line: "Downloading the model: 121 of 334 MB." }));
  expect(line()?.textContent).toBe("Downloading the model: 121 of 334 MB.");
  expect(line()?.className).not.toContain("text-danger");
  await act(async () => heard({ ...now, line: "The download couldn't be reached. It is tried again in a few minutes.", failed: true }));
  expect(line()?.className).toContain("text-danger");
});

it("keeps what it was told last when the switch's own answer comes after it", async () => {
  now = { offered: true, on: false, line: "", failed: false };
  hold = true;
  await act(async () => root.render(<MeaningSwitch />));
  const line = () => document.querySelector("[data-meaning-line]");
  await act(async () => (document.querySelector("[data-meaning] input") as HTMLInputElement).click());
  await act(async () => heard({ ...now, line: "Ready." }));
  await act(async () => late!());
  expect(line()?.textContent).toBe("Ready.");
  expect((document.querySelector("[data-meaning] input") as HTMLInputElement).checked).toBe(true);
  hold = false;
});

it("shows nothing on a computer the model can't run on", async () => {
  now = { offered: false, on: false, line: "", failed: false };
  await act(async () => root.render(<MeaningSwitch />));
  expect(document.querySelector("[data-meaning]")).toBeNull();
});
