// @vitest-environment jsdom
//
// A journal brought from the pod to a phone (Arrived.tsx): on its way with its count, then ready to open or be let
// be, and how to switch journals after, once.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { Arrivals } from "./api";

let now: Arrivals;
let calls: string[];
let here: () => void = () => {};
const heard: ((work: Record<string, string>) => void)[] = [];
vi.mock("./api", () => ({
  api: {
    arrivals: () => Promise.resolve(now),
    podWork: () => Promise.resolve({ j_1: "bringing it here… 40 of 442 files" }),
    arrivalLetBe: (id: string) => {
      calls.push(`let be ${id}`);
      now = { journals: now.journals.filter((j) => j.id !== id), hint: true };
      return Promise.resolve(now);
    },
    switchHintSaid: () => (calls.push("said"), Promise.resolve()),
  },
  isApiError: () => false,
  onPodWork: (on: (work: Record<string, string>) => void) => (heard.push(on), Promise.resolve(() => {})),
  onArrivals: (on: () => void) => ((here = on), Promise.resolve(() => {})),
}));
const { Arrived } = await import("./Arrived");
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
const text = () => document.body.textContent ?? "";
const click = (label: string) => act(async () => [...document.querySelectorAll("button")].find((b) => b.textContent === label)!.click());
const show = (at = "/j/Mine") => act(async () => root.render(<Arrived root={at} onOpen={(path) => void calls.push(`open ${path}`)} onError={(e) => { throw e; }} />));

beforeEach(() => {
  root = createRoot(document.body.appendChild(document.createElement("div")));
  calls = [];
  now = { journals: [{ id: "j_1", name: "Garden", path: "/j/pod/Garden", ready: false }], hint: false };
});
afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

it("says how far it is, then that it is ready, and opens it only when asked", async () => {
  await show();
  expect(text()).toBe("Adding Garden… 40 of 442 files");
  now = { journals: [{ ...now.journals[0], ready: true }], hint: false };
  await act(async () => here());
  expect(text()).toBe("Garden from your pod is readyOpen itNot now");
  expect(calls).toEqual([]);
  await click("Open it");
  expect(calls).toEqual(["open /j/pod/Garden"]);
});

it("lets it be, then says how to switch, until that is put away", async () => {
  now.journals[0].ready = true;
  await show();
  await click("Not now");
  expect(text()).toContain("open the day list and tap the journal's name");
  await click("Got it");
  expect(calls).toEqual(["let be j_1", "said"]);
  expect(text()).toBe("");
});

it("says one is on its way from when it is asked for, with the page already there", async () => {
  const journals = now.journals;
  now = { journals: [], hint: false };
  await show();
  expect(text()).toBe("");
  now = { journals, hint: false };
  await act(async () => here());
  expect(text()).toContain("Adding Garden…");
});

it("is nothing with none on its way", async () => {
  now = { journals: [], hint: false };
  await show();
  expect(document.body.querySelector("[data-arrived]")).toBeNull();
});
