// @vitest-environment jsdom
//
// Settings' Tools for this computer (docs/epics/local-agent.md, LOCAL-4): what a local journal's agent can do, each
// name opening its lines, and one line naming what needs a pod. The words are whatever Rust gives.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

vi.mock("./api", () => ({
  api: {
    localAgentAbilities: () =>
      Promise.resolve({
        works: [
          { title: "Know my notes", short: "Everything about my notes.", here: "A change waits on the note's page.", pod_only: "Merging notes needs a pod." },
          { title: "Search the web", short: "Search the web and read pages.", here: "The program searches by itself.", pod_only: "" },
        ],
        pod: ["Keep my reminders", "Do jobs for me later"],
      }),
  },
}));
const { LocalTools } = await import("./LocalTools");
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
beforeEach(() => {
  root = createRoot(document.body.appendChild(document.createElement("div")));
});
afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

it("names what works, opens one's lines, and says in a line what needs a pod", async () => {
  await act(async () => root.render(<LocalTools />));
  const names = () => [...document.querySelectorAll("[data-local-tools] button")] as HTMLElement[];
  expect(names().map((b) => b.textContent)).toEqual(["Know my notes", "Search the web"]);
  expect(document.querySelector("[data-needs-pod]")?.textContent).toBe("Needs a pod: Keep my reminders, Do jobs for me later.");
  expect(document.querySelector("[data-local-ability]")).toBeNull();
  await act(async () => names()[0].click());
  expect([...document.querySelectorAll("[data-local-ability] p")].map((p) => p.textContent)).toEqual(["Everything about my notes.", "A change waits on the note's page.", "Merging notes needs a pod."]);
  // Another takes its place; the same name again shuts it.
  await act(async () => names()[1].click());
  expect(document.querySelectorAll("[data-local-ability] p").length).toBe(2);
  await act(async () => names()[1].click());
  expect(document.querySelector("[data-local-ability]")).toBeNull();
  expect(document.querySelectorAll("[data-local-tools] input, [data-local-tools] select").length).toBe(0);
});
