// @vitest-environment jsdom
//
// Settings' agent of this computer (LocalAgent.tsx; docs/epics/local-agent.md, LOCAL-4): the programs Todayd
// knows with whether each is here, the pick kept, and the name asked for only once a program is picked; then the
// picked program's model, with a line asking for one where none is picked, and its effort where it takes one.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { LocalAgentSettings as Info } from "./api";

let kept: Info;
const calls: string[] = [];

vi.mock("./api", () => ({
  api: {
    localAgentSettings: () => Promise.resolve(kept),
    localAgentSet: (program: string | null, name: string, more?: { model?: string; effort?: string }) => {
      calls.push(`set ${program} ${name}${more ? ` ${JSON.stringify(more)}` : ""}`);
      kept = { ...kept, picked: program, name: name.trim() || "Iris", model: more?.model ?? kept.model, effort: more?.effort ?? kept.effort };
      return Promise.resolve(kept);
    },
  },
}));

import { LocalAgentSettings } from "./LocalAgent";

let root: Root;
const text = () => document.body.textContent ?? "";
const select = () => document.querySelector("select")!;
const nameField = () => document.querySelector<HTMLInputElement>('input[aria-label="The agent\'s name"]');

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  calls.length = 0;
  kept = {
    programs: [
      { id: "claude", title: "Claude Code", provider: "Anthropic", found: true, sign_in: "claude, then /login" },
      { id: "devin", title: "Devin", provider: "Cognition", found: false, sign_in: "devin auth login" },
    ],
    picked: null,
    name: "Iris",
    model: "sonnet",
    models: ["sonnet", "opus"],
    effort: "medium",
    efforts: ["low", "medium", "high"],
  };
  const host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

async function pick(value: string) {
  await act(async () => {
    select().value = value;
    select().dispatchEvent(new Event("change", { bubbles: true }));
  });
}

describe("the agent of this computer in settings", () => {
  it("is off until a program is picked, and one that isn't here can't be", async () => {
    await act(async () => root.render(<LocalAgentSettings />));
    expect(select().value).toBe("");
    expect([...select().options].map((o) => `${o.textContent}${o.disabled ? " -" : ""}`)).toEqual(["Off", "Claude Code", "Devin (not found on this computer) -"]);
    // Nothing to name, and nothing said of a provider, while it is off.
    expect(nameField()).toBeNull();
    expect(text()).not.toContain("goes to");
  });

  it("keeps the pick, then says whose service it is and how to sign in", async () => {
    const changed = vi.fn();
    await act(async () => root.render(<LocalAgentSettings onChange={changed} />));
    await pick("claude");
    expect(calls).toEqual(["set claude Iris"]);
    expect(changed).toHaveBeenCalledTimes(1);
    expect(select().value).toBe("claude");
    expect(text()).toContain("What it reads from a journal goes to Anthropic. If Claude Code isn't signed in, run claude, then /login in a terminal.");
    expect(nameField()!.value).toBe("Iris");
    await pick("");
    expect(calls).toEqual(["set claude Iris", "set null Iris"]);
    expect(nameField()).toBeNull();
  });

  it("shows what starts a log that asks it, the open journal's, and saves a change; not for a journal on a pod", async () => {
    kept.picked = "claude";
    const saved: string[][] = [];
    await act(async () => root.render(<LocalAgentSettings triggers={["//", "{name}", "Hey"]} onTriggers={(list) => saved.push(list)} />));
    const words = () => [...document.querySelectorAll<HTMLInputElement>("input[aria-label^='Trigger']")];
    // Its name as it is now, kept as `{name}` so a rename carries it.
    expect(words().map((w) => w.value)).toEqual(["//", "Iris", "Hey"]);
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(words()[2], "Yo");
      words()[2].dispatchEvent(new Event("input", { bubbles: true }));
    });
    await act(async () => [...document.querySelectorAll("button")].find((b) => b.textContent === "Save")!.click());
    expect(saved).toEqual([["//", "{name}", "Yo"]]);
    // The open journal is a pod's: its ask words are by the pod's agent, not here.
    await act(async () => root.render(<LocalAgentSettings onTriggers={() => {}} />));
    expect(words()).toEqual([]);
  });

  it("saves a new name when its field is left, and not one unchanged", async () => {
    kept.picked = "claude";
    await act(async () => root.render(<LocalAgentSettings />));
    const field = nameField()!;
    await act(async () => field.dispatchEvent(new FocusEvent("focusout", { bubbles: true })));
    expect(calls).toEqual([]);
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(field, "Otis");
      field.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await act(async () => field.dispatchEvent(new FocusEvent("focusout", { bubbles: true })));
    expect(calls).toEqual(["set claude Otis"]);
    expect(nameField()!.value).toBe("Otis");
  });

  const modelField = () => document.querySelector<HTMLInputElement>('input[aria-label="The agent\'s model"]');
  const effort = () => document.querySelector<HTMLSelectElement>('select[aria-label="The agent\'s effort"]');
  const type = async (field: HTMLInputElement, value: string) => {
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(field, value);
      field.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await act(async () => field.dispatchEvent(new FocusEvent("focusout", { bubbles: true })));
  };

  it("shows the picked program's model with those it offers, and its effort, and keeps a change of either", async () => {
    kept.picked = "claude";
    await act(async () => root.render(<LocalAgentSettings />));
    expect(modelField()!.value).toBe("sonnet");
    expect([...document.querySelectorAll("datalist option")].map((o) => (o as HTMLOptionElement).value)).toEqual(["sonnet", "opus"]);
    expect(text()).not.toContain("Pick a model");
    expect([effort()!.value, ...[...effort()!.options].map((o) => o.textContent)]).toEqual(["medium", "Low", "Medium", "High"]);
    await type(modelField()!, " opus ");
    await act(async () => {
      effort()!.value = "high";
      effort()!.dispatchEvent(new Event("change", { bubbles: true }));
    });
    expect(calls).toEqual(['set claude Iris {"model":"opus"}', 'set claude Iris {"effort":"high"}']);
    expect([modelField()!.value, effort()!.value]).toEqual(["opus", "high"]);
  });

  it("asks me to pick a model where none is, and shows no effort for a program without one", async () => {
    kept = { ...kept, picked: "devin", model: "", models: ["swe-1-6-fast"], effort: null, efforts: [] };
    await act(async () => root.render(<LocalAgentSettings />));
    expect(modelField()!.value).toBe("");
    expect(text()).toContain("Pick a model: a mid-tier reasoning model is recommended. Until then Devin answers with its own choice.");
    expect(effort()).toBeNull();
    await type(modelField()!, "swe-1-6-fast");
    expect(calls).toEqual(['set devin Iris {"model":"swe-1-6-fast"}']);
    expect(text()).not.toContain("Pick a model");
  });
});
