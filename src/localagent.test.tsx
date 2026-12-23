// @vitest-environment jsdom
//
// Settings' agent of this computer (LocalAgent.tsx; docs/epics/local-agent.md, LOCAL-4): the programs Todayd
// knows with whether each is here, the pick kept, and the name asked for only once a program is picked.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { LocalAgentSettings as Info } from "./api";

let kept: Info;
const calls: string[] = [];

vi.mock("./api", () => ({
  api: {
    localAgentSettings: () => Promise.resolve(kept),
    localAgentSet: (program: string | null, name: string) => {
      calls.push(`set ${program} ${name}`);
      kept = { ...kept, picked: program, name: name.trim() || "Iris" };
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
});
