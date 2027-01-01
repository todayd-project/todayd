// @vitest-environment jsdom
//
// Settings' Tools section (Tools.tsx): the web on a row of its own with its
// search key, Python and workflows in rows under it, my calendar and
// the markets under Connections, and the app's own abilities named in five
// groups. What needs me shows on the folded row. With no pod, only
// Connections.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AgentChange, AgentInfo, MailInfo, ToolGroup } from "./api";

/** What the pod says now; `null`: the journal has no pod. */
let pod: AgentInfo | null;
let groups: ToolGroup[];
/** The journal's Gmail on the pod; the password the scripted Google takes is `abcdefghijklmnop`. */
let mail: MailInfo;
const calls: string[] = [];

const agent: AgentInfo = {
  named: true,
  id: "a1",
  name: "Iris",
  provider: "anthropic",
  model: "claude-opus-5-5",
  chat_model: "claude-opus-5-5",
  models: [],
  has_key: true,
  cost: { today: 0, month: 0 },
  skills: [
    { name: "web", title: "Search the web", description: "Search the web and read public pages.", on: true, tool: true },
    { name: "python", title: "Run Python", description: "Write and run a short Python program.", on: true, tool: true },
    { name: "workflows", title: "Run a task of several steps", description: "Plan and run several steps.", on: false, tool: true },
    { name: "research", title: "Research a question", description: "Dig into a question on the web.", on: true },
  ],
};

const lines = { kind: "lines" as const, default: null, problem: null };
const connections = (addresses: number): ToolGroup[] => [
  { tool: "calendar", title: "Calendar", sections: [], fields: [{ ...lines, key: "ics_urls", label: "Calendar addresses", help: "The secret address.", secret: true, value: null, saved: addresses }] },
  { tool: "stocks", title: "Markets", sections: ["Markets"], fields: [{ ...lines, key: "symbols", label: "Indices", help: "Symbols.", secret: false, value: ["^GSPC"], default: ["^GSPC"], saved: null }] },
];

vi.mock("./api", () => ({
  api: {
    agentStatus: () => (pod ? Promise.resolve(pod) : Promise.reject({ kind: "not_connected", message: "no pod" })),
    agentChange: (change: AgentChange) => {
      calls.push(`change ${JSON.stringify(change)}`);
      pod = { ...pod!, skills: pod!.skills.map((s) => ({ ...s, on: change.skills?.[s.name] ?? s.on })) };
      if (change.search_key !== undefined) pod.has_search_key = change.search_key !== "";
      return Promise.resolve(pod);
    },
    mailStatus: () => (pod ? Promise.resolve(mail) : Promise.reject({ kind: "not_connected", message: "no pod" })),
    mailConnect: (address: string, password: string | null, mailbox: string | null) => {
      calls.push(`mail ${address} ${password ? "a password" : "no password"} ${mailbox}`);
      if (password ? password !== "abcdefghijklmnop" : !mail.connected) return Promise.reject({ kind: "mail", message: "Google refused that address and app password" });
      mail = { connected: true, address, ...(mailbox ? { mailbox } : {}) };
      return Promise.resolve(mail);
    },
    mailDisconnect: () => {
      calls.push("mail removed");
      mail = { connected: false };
      return Promise.resolve(mail);
    },
    toolSettings: () => Promise.resolve(groups),
    setToolSetting: (tool: string, key: string, value: unknown) => {
      calls.push(`set ${tool}.${key}=${JSON.stringify(value)}`);
      groups = connections(String(value).split("\n").length);
      return Promise.resolve(groups);
    },
  },
  isApiError: (e: unknown) => typeof e === "object" && e !== null && "message" in e,

}));
const { ToolsSettings, BUILT_IN } = await import("./Tools");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
const render = () => act(async () => root.render(<ToolsSettings template={null} />));
const text = () => document.body.textContent ?? "";
const one = <T extends Element = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const click = (selector: string) => act(async () => one<HTMLElement>(selector).click());
const summary = (fold: string) => one(`[data-fold=${fold}] [data-summary]`).textContent;
/** Whether a fold's inside can be reached: shut, it is `inert`. */
const shut = (fold: string) => one(`[data-fold=${fold}] [inert]`) !== null;

async function type(input: HTMLInputElement | HTMLTextAreaElement, value: string) {
  await act(async () => {
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(input), "value")!.set!.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

beforeEach(() => {
  const host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  pod = agent;
  groups = connections(1);
  mail = { connected: false };
  calls.length = 0;
});

afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

describe("settings' Tools section", () => {
  it("gives the web a row of its own, saying where its search key goes while it has none", async () => {
    await render();
    const web = () => one<HTMLInputElement>("[data-tool=web] [data-skill=web] input");
    expect(web().checked).toBe(true);
    // The key itself is with the models' keys, in the Agent section (CRED-5).
    expect(text()).toContain("Searching needs a Brave Search key: add it under Agent");
    expect(document.querySelector("[aria-label='Brave key']")).toBeNull();
    await act(async () => web().click());
    expect(text()).not.toContain("Searching needs");
    expect(calls).toEqual([`change {"skills":{"web":false}}`]);
  });

  it("has Python and workflows as rows of their own under the web's, with no fold to open", async () => {
    await render();
    expect(document.querySelector("[data-fold=advanced]")).toBeNull();
    expect([...document.querySelectorAll("[data-tools] [data-skill]")].map((e) => e.getAttribute("data-skill"))).toEqual(["web", "python", "workflows"]);
    expect(one("[data-python-note]").textContent).toContain("Only its instructions keep the code");
    await click("[data-skill=workflows] input");
    await click("[data-skill=python] input");
    expect(calls).toEqual([`change {"skills":{"workflows":true}}`, `change {"skills":{"python":false}}`]);
    expect(document.querySelector("[data-python-note]")).toBeNull();
  });

  it("folds my calendar and the markets under Connections, and says on the row what isn't set up", async () => {
    groups = connections(0);
    await render();
    expect(summary("connections")).toBe("Calendar isn't set up");
    expect(shut("connections")).toBe(true);
    await click("[data-fold=connections] > button");
    expect([...document.querySelectorAll("[data-connection]")].map((e) => e.getAttribute("data-connection"))).toEqual(["calendar", "stocks", "gmail"]);
    // Only a tool a section uses says so.
    expect(one("[data-connection=calendar]").textContent).not.toContain("in the template");
    expect(one("[data-connection=stocks]").textContent).toContain('Fills the section "Markets" in the template');
    // The markets say what they read, with nothing to set.
    expect(one("[data-markets]").textContent).toBe(
      "Reads each index's latest value and its change for your day's markets section: the ones the daily template names, or S&P 500 when it names none. The agent reads any index you name.",
    );
    expect(document.querySelector("[data-connection=stocks] textarea, [data-connection=stocks] button")).toBeNull();
    await act(async () => [...document.querySelectorAll<HTMLButtonElement>("[data-connection=calendar] button")].find((b) => b.textContent === "Add…")!.click());
    await type(one<HTMLTextAreaElement>("[data-connection=calendar] textarea"), "https://cal.test/a.ics");
    await act(async () => [...document.querySelectorAll<HTMLButtonElement>("[data-connection=calendar] button")].find((b) => b.textContent === "Save")!.click());
    expect(calls).toEqual([`set calendar.ics_urls="https://cal.test/a.ics"`]);
    expect(summary("connections")).toBe("Calendar · Markets");
  });

  it("names the app's own abilities in eight groups, each opening to what it reads, writes and asks", async () => {
    await render();
    expect(one("[data-built-in]").textContent).toBe("Journal · Template · Plan · Notes · Files · Articles · Reminders and jobs · Memory and skills");
    // A row like the folds: its title beside the names, in their type.
    expect(one("[data-built-in]").previousElementSibling!.textContent).toBe("Built in");
    expect(BUILT_IN.map((g) => g.name)).toEqual(["journal", "template", "plan", "notes", "files", "articles", "reminders", "memory"]);
    const name = (title: string) => [...document.querySelectorAll<HTMLButtonElement>("[data-built-in] button")].find((b) => b.textContent === title)!;
    expect(document.querySelector("[data-ability]")).toBeNull();
    await act(async () => name("Journal").click());
    const open = one("[data-ability=journal]").textContent!;
    expect(open).toContain("ReadsYour earlier days");
    expect(open).toContain("Writes at oncePosts on today in its own name");
    expect(open).toContain("Asks you firstEdits to your own text");
    // The template's own group, with no plain section of mine by name; the plan's says what it fills.
    await act(async () => name("Template").click());
    const template = one("[data-ability=template]").textContent!;
    expect(template).toContain("ReadsYour daily template");
    expect(template).toContain("Asks you firstChanges to your template");
    expect(template).not.toContain("ntentions");
    await act(async () => name("Plan").click());
    expect(one("[data-ability=plan]").textContent).toContain("FillsToday's list, from your week's plan");
    // Notes name notes and indexes; a file I add is read, and what a program makes of it waits as a plan.
    await act(async () => name("Notes").click());
    expect(one("[data-ability=notes]").textContent).toContain("files a note in an index");
    await act(async () => name("Files").click());
    const files = one("[data-ability=files]").textContent!;
    expect(files).toContain("ReadsA file you add to a log");
    expect(files).toContain("Asks you firstWhat a program would make in your journal");
    expect(files).not.toContain("Writes at once");
    // Articles (the reader): what the agent does with them, and what the app keeps by itself, with which switch.
    await act(async () => name("Articles").click());
    const articles = one("[data-ability=articles]").textContent!;
    expect(articles).toContain("ReadsThe articles you kept from the web");
    expect(articles).toContain("Writes at onceKeeps a page as an article when you say you want to read it");
    expect(articles).toContain("is kept by the app itself");
    expect(articles).toContain("needs Search the web on");
    expect(articles).not.toContain("Asks you first");
    // One at a time; the same name again shuts it.
    await act(async () => name("Reminders and jobs").click());
    expect(document.querySelector("[data-ability=journal]")).toBeNull();
    expect(one("[data-ability=reminders]").textContent).not.toContain("Asks you first");
    await act(async () => name("Reminders and jobs").click());
    expect(name("Reminders and jobs").getAttribute("aria-expanded")).toBe("false");
  });

  it("connects my Gmail on a journal with a pod, the password going to the pod and never shown again", async () => {
    await render();
    await click("[data-fold=connections] > button");
    const box = () => one("[data-connection=gmail]");
    const button = (name: string) => [...box().querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === name)!;
    const field = (n: number) => box().querySelectorAll<HTMLInputElement>("input")[n];
    expect(one("[data-gmail-status]").textContent).toBe("Not connected");
    // It isn't nagged for on the folded row: mail is for those who want it.
    expect(summary("connections")).toBe("Calendar · Markets");
    // What sharing the password with the pod risks is said where it is given.
    const risk = one("[data-gmail-risk]").textContent!;
    expect(risk).toContain("Kept on your pod only. The pod is built so that no one else can read what it holds, but that can't be guaranteed absolutely.");
    expect(risk).toContain("could read, send and delete your mail; revoke it in your Google Account at any time.");

    // A password Google refuses says so, and the form stays to correct.
    await act(async () => button("Connect…").click());
    await type(field(0), "me@gmail.com");
    await type(field(1), "wrong");
    expect(field(1).type).toBe("password");
    await act(async () => button("Connect").click());
    expect(box().textContent).toContain("Google refused that address and app password");
    await type(field(1), "abcdefghijklmnop");
    await act(async () => button("Connect").click());
    expect(one("[data-gmail-status]").textContent).toBe("me@gmail.com · all mail");
    expect(box().querySelector("input")).toBeNull();
    // Connected, the row is all there is: how to get a password is for giving one.
    expect(document.querySelector("[data-gmail-risk]")).toBeNull();
    expect(text()).not.toContain("abcdefghijklmnop");
    expect(summary("connections")).toBe("Calendar · Markets · Gmail");

    // The label alone is changed with the password that is saved.
    await act(async () => button("Change…").click());
    expect(one("[data-gmail-risk]").textContent).toContain("myaccount.google.com/apppasswords");
    expect([field(0).value, field(1).value, field(1).placeholder]).toEqual(["me@gmail.com", "", "Leave empty to keep the one saved"]);
    await type(field(2), "todayd");
    await act(async () => button("Connect").click());
    expect(one("[data-gmail-status]").textContent).toBe("me@gmail.com · the label todayd");
    await act(async () => button("Remove").click());
    expect(one("[data-gmail-status]").textContent).toBe("Not connected");
    expect(calls).toEqual(["mail me@gmail.com a password null", "mail me@gmail.com a password null", "mail me@gmail.com no password todayd", "mail removed"]);
  });

  it("says under the calendar's addresses where they are kept, before any is saved: on the pod too, with what that risks, or on this computer only", async () => {
    groups = connections(0);
    await render();
    const calendar = () => one("[data-connection=calendar]").textContent!;
    expect(calendar()).toContain("Shared with your pod, so the agent and your day can read it. The pod is built so that no one else can read what it holds, but that can't be guaranteed absolutely.");
    expect(calendar()).not.toContain("Kept on this computer only");
    act(() => root.unmount());
    root = createRoot(document.body.appendChild(document.createElement("div")));
    pod = null;
    groups = connections(0);
    await render();
    expect(calendar()).toContain("Kept on this computer only, never in the journal folder.");
    expect(calendar()).not.toContain("Shared with your pod");
    // No pod, no Gmail: its password would have nowhere to be kept.
    expect(document.querySelector("[data-connection=gmail]")).toBeNull();
  });

  it("says of a calendar that is set up only that it is, and how to get an address again while it is replaced", async () => {
    await render();
    const box = () => one("[data-connection=calendar]");
    expect(box().textContent).toContain("1 saved");
    expect(box().querySelector("[data-help]")).toBeNull();
    await act(async () => [...box().querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === "Replace…")!.click());
    expect(box().querySelector("[data-help]")!.textContent).toContain("Shared with your pod");
  });

  it("shows only Connections for a journal with no pod, with a line for the rest", async () => {
    pod = null;
    await render();
    expect(document.querySelector("[data-tool=web], [data-fold=advanced], [data-built-in]")).toBeNull();
    expect(summary("connections")).toBe("Calendar · Markets");
    expect(one("[data-no-pod]").textContent).toBe("The agent's other tools come with a pod.");
  });
});
