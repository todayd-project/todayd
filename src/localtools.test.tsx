// @vitest-environment jsdom
//
// Settings' Tools for this computer (docs/epics/local-agent.md, LOCAL-4): laid out as the pod's Tools: Run Python's
// switch, the Built in row in the pod's groups, and one line for what needs a pod.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

/** How Python stands on this computer, as Rust would say it; a test changes it before rendering. */
let python: { on: boolean; unavailable: string | null } = { on: false, unavailable: null };
const said = () => ({
  works: [
    { name: "notes", title: "Know my notes", short: "Everything about my notes.", here: "A change waits on the note's page.", pod_only: "Merging notes needs a pod." },
    { name: "web", title: "Search the web", short: "Search the web and read pages.", here: "The program searches by itself.", pod_only: "" },
    { name: "python", title: "Run Python", short: "Write and run a short program.", here: "It runs in a sandbox.", pod_only: "" },
  ],
  pod: ["Keep my reminders", "Do jobs for me later"],
  python,
});
const localPythonSet = vi.fn((on: boolean) => {
  python = { ...python, on };
  return Promise.resolve(said());
});
vi.mock("./api", () => ({ api: { localAgentAbilities: () => Promise.resolve(said()), localPythonSet: (on: boolean) => localPythonSet(on) } }));
const { LocalTools } = await import("./LocalTools");
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
beforeEach(() => {
  python = { on: false, unavailable: null };
  localPythonSet.mockClear();
  root = createRoot(document.body.appendChild(document.createElement("div")));
});
afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

it("shows the pod's groups as its own Built in row does, and says in a line what needs a pod", async () => {
  await act(async () => root.render(<LocalTools switches={<p data-first>first</p>} connections={<p data-conn>connections</p>} />));
  const names = () => [...document.querySelectorAll("[data-built-in] button")] as HTMLElement[];
  expect(document.querySelector("[data-built-in]")?.previousElementSibling?.textContent).toBe("Built in");
  expect(names().map((b) => b.textContent)).toEqual(["Journal", "Template", "Notes", "Articles", "Memory and skills"]);
  expect(document.querySelector("[data-needs-pod]")?.textContent).toBe("Mail, reminders, jobs, files, workflows and research need a pod.");
  // In the pod pane's order: the switches, the connections, Built in.
  const order = [...document.querySelectorAll("[data-first], [data-python-switch], [data-conn], [data-built-in]")].map((e) => Object.keys((e as HTMLElement).dataset)[0]);
  expect(order).toEqual(["first", "pythonSwitch", "conn", "builtIn"]);
  expect(document.querySelector("[data-ability]")).toBeNull();
  await act(async () => names()[3].click());
  const open = document.querySelector("[data-ability=articles]")!.textContent!;
  expect(open).toContain("Reads");
  expect(open).toContain("Keeping a page as an article needs a pod.");
  expect(open).not.toContain("Writes at once");
});

it("has Run Python as a row with its switch, off until turned on", async () => {
  await act(async () => root.render(<LocalTools />));
  const box = () => document.querySelector("[data-python-switch] input") as HTMLInputElement;
  expect(document.querySelector("[data-python-switch]")?.textContent).toBe("Run Python");
  expect(document.querySelector("[data-python-line]")?.textContent).toBe("In a sandbox on this computer: no network, none of your files.");
  expect(box().checked).toBe(false);
  await act(async () => box().click());
  expect(localPythonSet).toHaveBeenCalledWith(true);
  expect(box().checked).toBe(true);
  expect(document.querySelectorAll("[data-local-tools] input").length).toBe(1);
});

it("says why Python can't run on this computer in the switch's place", async () => {
  python = { on: true, unavailable: "Running Python needs bubblewrap, which isn't installed on this computer." };
  await act(async () => root.render(<LocalTools />));
  expect(document.querySelector("[data-python-line]")?.textContent).toBe("Running Python needs bubblewrap, which isn't installed on this computer.");
  expect(document.querySelector("[data-local-tools] input")).toBeNull();
});
