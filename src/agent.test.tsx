// @vitest-environment jsdom
//
// The pod's agent (Agent.tsx, AGT-1): the banner asking for its name until
// it has one, a name offered or one of my own, and settings' Agent section:
// one muted line for a journal with no pod, the key sent once and checked,
// the check's answer and the cost; its skills, each a link to its file (AGT-6).

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AgentChange, AgentInfo } from "./api";

/** What the pod says now; `null`: the journal has no pod. */
let pod: AgentInfo | null;
const calls: string[] = [];

const unnamed: AgentInfo = {
  named: false,
  id: "a1",
  name: "Iris",
  provider: "anthropic",
  model: "claude-opus-5-5",
  chat_model: "claude-opus-5-5",
  models: [
    { id: "claude-opus-5-5", label: "Claude Opus 5.5 ($4 / $20)" },
    { id: "claude-haiku-5-5", label: "Claude Haiku 5.5 ($0.1 / $0.5)" },
  ],
  has_key: false,
  cost: { today: 0, month: 0 },
  skills: [
    { name: "web", title: "Search the web", description: "Search the web and read public pages.", on: true, tool: true },
    { name: "python", title: "Run Python", description: "Write and run a short Python program.", on: true, tool: true },
    { name: "research", title: "Research a question", description: "Dig into a question on the web.", on: true },
    { name: "yesterday", title: "Summary of yesterday", description: "Catch me up on my last day.", on: true },
  ],
};

vi.mock("./api", () => ({
  api: {
    agentStatus: () => (pod ? Promise.resolve(pod) : Promise.reject({ kind: "not_connected", message: "no pod" })),
    agentUsage: (days: number) => Promise.resolve({ days, from: "2026-03-02", calls: 2, usd: 0.2, credits: 2, stopped_usd: 0, features: [], journals: [], items: [] }),
    journalSkills: () =>
      Promise.resolve([
        { name: "research", title: "Research a question", mine: false },
        { name: "yesterday", title: "Summary of yesterday", mine: false },
        { name: "weekly-review", title: "Review my week", mine: true },
      ]),
    agentChange: (change: AgentChange) => {
      calls.push(`change ${JSON.stringify(change)}`);
      const { key, search_key, skills, ...rest } = change;
      const turned = pod!.skills.map((s) => ({ ...s, on: skills?.[s.name] ?? s.on }));
      pod = { ...pod!, ...rest, skills: turned, named: true, has_key: key === undefined ? pod!.has_key : key !== "" };
      if (search_key !== undefined) pod.has_search_key = search_key !== "";
      if (change.x_key !== undefined) pod.has_x_key = change.x_key !== "";
      const sources = change.key_sources;
      if (sources) {
        pod.keys = pod.keys?.map((k) => ({ ...k, todayds: (sources[k.provider] ?? (k.todayds ? "todayd" : "own")) === "todayd" }));
        if (sources.brave) pod.search_todayds = sources.brave === "todayd";
        if (sources.x) pod.x_todayds = sources.x === "todayd";
        if (sources.anthropic === "todayd" && pod.model === "claude-fable-5-1") pod = { ...pod, model: "recommended", to_recommended: ["Claude Fable 5.1"] };
      }
      return Promise.resolve(pod);
    },
    agentCheck: () => {
      calls.push("check");
      pod = { ...pod!, check: { time: "2001-01-01 10:00", said: "Hello, friend!" }, cost: { today: 0.004, month: 0.25 } };
      return Promise.resolve(pod);
    },
  },
  isApiError: (e: unknown) => typeof e === "object" && e !== null && "message" in e,
}));
const { AgentNameBanner, AgentSettings, lowCredits } = await import("./Agent");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;

async function render(node: React.ReactNode) {
  await act(async () => root.render(node));
}

const text = () => document.body.textContent ?? "";
const button = (label: string) => [...document.querySelectorAll("button")].find((b) => b.textContent === label);

async function click(label: string) {
  const found = button(label);
  if (!found) throw new Error(`No button ${label} in: ${text()}`);
  await act(async () => found.click());
}

async function type(input: HTMLInputElement, value: string) {
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

beforeEach(() => {
  const host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  pod = unnamed;
  calls.length = 0;
});

afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

describe("naming the agent", () => {
  /** Next, `n` times. */
  const next = async (n: number) => {
    for (let i = 0; i < n; i++) await click("Next");
  };
  it("names it with one tap, then shows the basics, who it is and what it is for in a dialog of six pages", async () => {
    await render(<AgentNameBanner />);
    // One name offered, and any of my own (Iris and Salai were offered with it until 2026-12-25).
    expect(text()).toContain("AdaOther…");
    expect(button("Iris")).toBeUndefined();
    expect(button("Salai")).toBeUndefined();
    await click("Ada");
    expect(calls).toEqual([`change {"name":"Ada"}`]);
    const dialog = () => document.querySelector('[role="dialog"][aria-label="Meet Ada"]');
    const shown = () => dialog()!.querySelector('[aria-hidden="false"]')!.textContent!;
    expect(dialog()).toBeTruthy();
    // Writing first, with the log's few marks; then a thread; then the agent; then how to start.
    expect(shown()).toContain("Write as you go");
    expect(shown()).toContain("**bold**");
    // Two marks only: a to-do's made it complex (the developer).
    expect(shown()).not.toContain("[ ]");
    await next(1);
    expect(shown()).toContain("Add to it later");
    expect(shown()).toContain("Reply…");
    await next(1);
    expect(shown()).toContain("Meet Ada");
    expect(shown()).toContain("Exact and imaginative");
    // How to ask, once, as it becomes mine.
    expect(document.querySelector("[data-agent=how]")?.textContent).toBe("Start a post with ada or // to ask Ada.");
    await next(1);
    // What the app is for: quick thoughts become notes.
    expect(shown()).toContain("Quick thoughts become what you know");
    expect(document.querySelector("[data-agent=idea]")?.textContent).toBe("Ada turns bursts like these into notes: a knowledge base of your own, that grows as you write.");
    await next(1);
    // Then what is left to do: the week's plan.
    expect(shown()).toContain("Plan the week");
    await next(1);
    // No credits on keys of one's own.
    expect(document.querySelector("[data-agent=start]")?.textContent).toBe('Try now: "ada, what can this app do for me?" Copy');
    expect(document.querySelector("[data-agent=how]")!.closest("[aria-hidden]")!.getAttribute("aria-hidden")).toBe("true");
    await click("Back");
    expect(shown()).toContain("Plan the week");
    // A click beside the dialog doesn't lose the tutorial: it is left by Done, or by Skip before the end.
    await act(async () => void document.querySelector("[data-modal]")!.dispatchEvent(new MouseEvent("mousedown", { bubbles: true })));
    expect(dialog()).toBeTruthy();
    expect(button("Skip")).toBeTruthy();
    await next(1);
    expect(button("Skip")).toBeUndefined();
    await click("Done");
    expect(dialog()).toBeNull();
    expect(text()).toBe("");
  });

  it("plays one story through the pages' demos: a post typed out, a reply in its thread, a question and the agent's answer", async () => {
    vi.useFakeTimers();
    try {
      await render(<AgentNameBanner />);
      await click("Ada");
      const demos = () => [...document.querySelectorAll("[data-agent=demo]")];
      // Each step of the typing is set by the one before, after a render: many short turns.
      const play = async () => {
        for (let i = 0; i < 150; i++) await act(async () => void vi.advanceTimersByTime(100));
      };
      expect(demos().length).toBe(5);
      // The first post isn't there at once: it is typed.
      expect(demos()[0].textContent).not.toContain("Kyoto");
      await play();
      expect(demos()[0].textContent).toContain("Thinking about **Kyoto** this spring- see the cherry blossoms- stay near the old town- a day trip to Nara");
      // A page's demo waits for its page: the reply isn't typed before Next.
      expect(demos()[1].textContent).not.toContain("forecast");
      await click("Next");
      await play();
      expect(demos()[1].textContent).toContain("14:40Checked the forecast: the blossoms peak around March 28.");
      await click("Next");
      await play();
      // Its own name in the question and over the answer, in the same thread.
      // The thread goes on from the pages before: the post and the reply whole, then the question.
      expect(demos()[2].textContent).toContain("- a day trip to Nara14:40Checked the forecast");
      expect(demos()[2].textContent).toContain("ada, what shouldn't we miss in 4 days?");
      expect(demos()[2].textContent).toContain("Ada14:41The Philosopher's Path for the blossoms");
      expect(demos()[2].getAttribute("aria-label")).toContain("Ada answers");
      // The story's end: asked to keep it, the agent makes the thread a note, each line from a post above.
      await click("Next");
      expect(demos()[3].querySelector("[data-demo=note]")).toBeNull();
      await play();
      expect(demos()[3].textContent).toContain("Yes. And keep all of this in a note.");
      expect(demos()[3].querySelector("[data-demo=note]")!.textContent).toBe("Kyoto tripa noteWhen the week of March 28, 4 nightsStay near the old townSee the Philosopher's Path, Fushimi Inari, Nishiki marketDay trip Nara");
      // What is left to do goes on the week's plan: asked for in the thread, then the plan as its page lists it.
      await click("Next");
      expect(document.querySelector("[data-agent=plan]")?.textContent).toBe("What's left to do goes on the week's plan: a list for each day, and today's shows on today.");
      expect(demos()[4].querySelector("[data-demo=plan]")).toBeNull();
      await play();
      expect(demos()[4].textContent).toContain("ada, put booking the flights on Thursday");
      expect(demos()[4].textContent).toContain("Ada14:45On Thursday's list: book the flights.");
      expect(demos()[4].querySelector("[data-demo=plan]")!.textContent).toBe("This weekthe planAny dayRenew the passportsThursdayBook the flights");
    } finally {
      vi.useRealTimers();
    }
    let copied = "";
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: (t: string) => Promise.resolve(void (copied = t)) } });
    await next(1);
    await click("Copy");
    expect(copied).toBe("ada, what can this app do for me?");
  });

  it("says a hosted pod's agent starts with free credits, by number once known", async () => {
    pod = { ...unnamed!, offers_todayds: true, cost: { today: 0, month: 0, credits: { left: 100, granted: 100 } } };
    await render(<AgentNameBanner />);
    await click("Ada");
    await next(5);
    expect(document.querySelector("[data-agent=start]")?.textContent).toContain('You start with 100 Todayd credits, free.Try now: "ada, what can this app do for me?" Copy');
    act(() => root.unmount());
    root = createRoot(document.body.appendChild(document.createElement("div")));
    pod = { ...unnamed!, offers_todayds: true };
    await render(<AgentNameBanner />);
    await click("Ada");
    await next(5);
    expect(document.querySelector("[data-agent=start]")?.textContent).toContain("You start with free Todayd credits.Try now");
  });

  it("says the lessons are coming when the pod added them as it was named", async () => {
    // The pod answers the naming with `lessons` (a new pod's first journal).
    pod = { ...unnamed!, offers_todayds: true, lessons: true, cost: { today: 0, month: 0, credits: { left: 100, granted: 100 } } };
    await render(<AgentNameBanner />);
    await click("Ada");
    await next(5);
    expect([...document.querySelectorAll("[data-agent=start] p")].map((p) => p.textContent)).toEqual([
      "You start with 100 Todayd credits, free.",
      "Each morning this week at 8, Ada shows you one thing Todayd can do.",
      'Try now: "ada, what can this app do for me?" Copy',
    ]);
  });

  it("tells the app the name it set, for the replies' headers", async () => {
    const heard: string[] = [];
    await render(<AgentNameBanner onInfo={(info) => heard.push(info.name)} />);
    await click("Ada");
    expect(heard).toEqual(["Ada"]);
  });

  it("takes a name of my own under Other…", async () => {
    await render(<AgentNameBanner />);
    expect(document.querySelector("input")).toBeNull();
    await click("Other…");
    await type(document.querySelector("input")!, "  Juno ");
    await click("Name it");
    expect(calls).toEqual([`change {"name":"Juno"}`]);
    expect(text()).toContain("Meet JunoWarm and plain-spoken");
  });

  it("shows nothing for an agent named, or a journal with no pod", async () => {
    pod = { ...unnamed, named: true };
    await render(<AgentNameBanner />);
    expect(text()).toBe("");
    pod = null;
    await render(<AgentNameBanner key="other" />);
    expect(text()).toBe("");
  });
});

describe("the agent in settings", () => {
  it("is one muted line for a journal with no pod", async () => {
    pod = null;
    await render(<AgentSettings />);
    expect(text()).toContain("The agent lives on a pod");
    expect(document.querySelector("input")).toBeNull();
  });

  it("asks for a second key when the two models are of different providers", async () => {
    pod = {
      ...unnamed,
      named: true,
      provider: "google",
      model: "gemini-helium",
      models: [...unnamed.models, { id: "gemini-helium", label: "Gemini Helium ($1.5 / $7.5)" }],
      keys: [
        { provider: "google", name: "Google", has_key: false },
        { provider: "anthropic", name: "Anthropic", has_key: true },
      ],
    };
    await render(<AgentSettings />);
    expect(text()).toContain("Google key");
    expect(text()).toContain("Needed for the Google model");
    expect(text()).toContain("Anthropic key");
    // The key without one is the one to add; it is sent as Google's.
    await click("Add…");
    expect(text()).toContain("aistudio.google.com");
    await type(document.querySelector<HTMLInputElement>("input[type=password]")!, "AIza-secret");
    await click("Save");
    expect(calls[0]).toBe(`change {"key":"AIza-secret","key_provider":"google"}`);
  });

  it("says what Recommended stands for in each picker, and costs in credits on Todayd's keys", async () => {
    pod = {
      ...unnamed,
      named: true,
      model: "recommended",
      chat_model: "recommended",
      decision_model: "recommended",
      models: [{ id: "recommended", label: "Recommended" }, { id: "gemini-helium", label: "Gemini Helium (about 0.6 credits an answer)" }],
      decision_models: [{ id: "recommended", label: "Recommended" }, { id: "gemini-decision-2", label: "Gemini Decision 2 (under 0.1 credit a decision)" }],
      recommended: { model: "Gemini Helium", chat_model: "Claude Haiku 5.5", decision_model: "Gemini Decision 2" },
      in_credits: true,
      has_key: true,
    };
    await render(<AgentSettings />);
    const picked = (label: string) => {
      const select = document.querySelector<HTMLSelectElement>(`select[aria-label="${label}"]`)!;
      return select.selectedOptions[0].textContent;
    };
    expect(picked("Reasoning model")).toBe("Recommended: Gemini Helium");
    expect(picked("Conversation model")).toBe("Recommended: Claude Haiku 5.5");
    expect(picked("Decision model")).toBe("Recommended: Gemini Decision 2");
    expect(text()).toContain("in credits for an answer that uses tools");
  });

  it("lists each picker's own models, Recommended once with its cost, and one choice as text (2026-12-01)", async () => {
    pod = {
      ...unnamed,
      named: true,
      model: "recommended",
      chat_model: "recommended",
      decision_model: "recommended",
      models: [
        { id: "recommended", label: "Recommended: Gemini Helium (about 0.6 credits an answer)" },
        { id: "claude-haiku-5-5", label: "Claude Haiku 5.5 (under 0.1 credit an answer)" },
      ],
      chat_models: [{ id: "recommended", label: "Recommended: Claude Haiku 5.5 (under 0.1 credit an answer)" }],
      decision_models: [{ id: "recommended", label: "Recommended: Gemini Decision 2 (under 0.1 credit a decision)" }],
      recommended: { model: "Gemini Helium", chat_model: "Claude Haiku 5.5", decision_model: "Gemini Decision 2" },
      in_credits: true,
      has_key: true,
    };
    await render(<AgentSettings />);
    const options = (label: string) => [...document.querySelectorAll(`select[aria-label="${label}"] option`)].map((o) => o.textContent);
    expect(options("Reasoning model")).toEqual(["Recommended: Gemini Helium (about 0.6 credits an answer)", "Claude Haiku 5.5 (under 0.1 credit an answer)"]);
    expect(document.querySelector('select[aria-label="Conversation model"]')).toBeNull();
    expect(document.querySelector('[data-agent-model="chat_model"]')!.textContent).toBe("Recommended: Claude Haiku 5.5 (under 0.1 credit an answer)");
    // Off Todayd's keys, the decision model keeps its None beside the one model.
    expect(options("Decision model")).toEqual(["None", "Recommended: Gemini Decision 2 (under 0.1 credit a decision)"]);
  });

  it("offers no None for the decision model on Todayd's keys, where one is a must (2026-12-01)", async () => {
    pod = {
      ...unnamed,
      named: true,
      decision_model: "recommended",
      decision_required: true,
      decision_models: [{ id: "recommended", label: "Recommended: Gemini Decision 2 (under 0.1 credit a decision)" }],
      recommended: { model: "Gemini Helium", chat_model: "Claude Haiku 5.5", decision_model: "Gemini Decision 2" },
      has_key: true,
    };
    await render(<AgentSettings />);
    expect(document.querySelector('select[aria-label="Decision model"]')).toBeNull();
    expect(document.querySelector('[data-agent-model="decision_model"]')!.textContent).toBe("Recommended: Gemini Decision 2 (under 0.1 credit a decision)");
    expect(text()).not.toContain("None");
  });

  it("puts each key Todayd's or my own on a hosted pod: no field on Todayd's, my own asked for at once (CRED-5)", async () => {
    pod = {
      ...unnamed,
      named: true,
      has_key: true,
      offers_todayds: true,
      keys: [{ provider: "anthropic", name: "Anthropic", has_key: false, todayds: true }],
      search_todayds: true,
      x_todayds: true,
    };
    await render(<AgentSettings />);
    // On Todayd's keys they work as they come: the keys, the models and the check are behind one fold.
    const fold = document.querySelector<HTMLButtonElement>('[data-fold="agent-advanced"] > button')!;
    expect(fold.textContent).toBe("AdvancedKeys · Models");
    expect(fold.getAttribute("aria-expanded")).toBe("false");
    // In it, all of them Todayd's, the keys are one row: Change… shows a row for each.
    expect(fold.parentElement!.querySelector("[data-key]")).toBeNull();
    expect(fold.parentElement!.querySelector("[data-agent=keys]")!.textContent).toBe("KeysTodayd'sChange…");
    await act(async () => fold.click());
    expect(fold.getAttribute("aria-expanded")).toBe("true");
    await act(async () => fold.parentElement!.querySelector<HTMLButtonElement>("[data-agent=keys] button")!.click());
    expect(document.querySelector("[data-agent=keys]")).toBeNull();
    // A row for Anthropic and one for Brave, the web's search, both Todayd's.
    const checked = (provider: string) => document.querySelector(`[data-key=${provider}] [aria-checked=true]`)?.textContent;
    expect([checked("anthropic"), checked("brave"), checked("x")]).toEqual(["Todayd's", "Todayd's", "Todayd's"]);
    expect(document.querySelector("input[type=password]")).toBeNull();
    expect(button("Add…")).toBeUndefined();
    // My own Anthropic key: chosen, then its field opens; saved, it is checked.
    await act(async () => [...document.querySelectorAll<HTMLButtonElement>("[data-key=anthropic] [role=radio]")].find((b) => b.textContent === "My own key")!.click());
    expect(checked("anthropic")).toBe("My own key");
    expect(text()).toContain("console.anthropic.com");
    await type(document.querySelector<HTMLInputElement>("input[type=password]")!, "sk-ant-secret");
    await click("Save");
    // Brave's stays Todayd's; my own Brave key goes as the search key.
    await act(async () => [...document.querySelectorAll<HTMLButtonElement>("[data-key=brave] [role=radio]")].find((b) => b.textContent === "My own key")!.click());
    await type(document.querySelector<HTMLInputElement>("[aria-label='Brave key']")!, "BSA-secret");
    await click("Save");
    expect(calls).toEqual([
      `change {"key_sources":{"anthropic":"own"}}`,
      `change {"key":"sk-ant-secret","key_provider":"anthropic"}`,
      "check",
      `change {"key_sources":{"brave":"own"}}`,
      `change {"search_key":"BSA-secret"}`,
    ]);
    expect(document.body.innerHTML).not.toContain("BSA-secret");
    // X's key is Todayd's too, as Brave's is. My own: its field opens with no check after, and
    // nothing needs it, so none saved is a quiet word, not an error.
    expect(checked("x")).toBe("Todayd's");
    await act(async () => [...document.querySelectorAll<HTMLButtonElement>("[data-key=x] [role=radio]")].find((b) => b.textContent === "My own key")!.click());
    expect(text()).toContain("at $0.005 a post");
    await click("Cancel");
    const x = document.querySelector("[data-key=x]")!;
    expect(x.textContent).toContain("Optional: reads long posts whole");
    expect(x.querySelector(".text-danger")).toBeNull();
    await act(async () => x.querySelector<HTMLButtonElement>("button:not([role=radio])")!.click());
    await type(document.querySelector<HTMLInputElement>("[aria-label='X key']")!, "x-bearer-secret");
    await click("Save");
    expect(calls.slice(-2)).toEqual([`change {"key_sources":{"x":"own"}}`, `change {"x_key":"x-bearer-secret"}`]);
    expect(document.querySelector("[data-key=x]")!.textContent).toContain("Saved on the pod");
    expect(document.body.innerHTML).not.toContain("x-bearer-secret");
  });

  it("says the models in one row while all are Recommended on Todayd's keys, and shows the pickers on Change…", async () => {
    pod = {
      ...unnamed,
      named: true,
      has_key: true,
      offers_todayds: true,
      in_credits: true,
      keys: [{ provider: "google", name: "Google", has_key: false, todayds: true }],
      model: "recommended",
      chat_model: "recommended",
      decision_model: "recommended",
      models: [{ id: "recommended", label: "Recommended: Gemini Helium (about 0.6 credits an answer)" }, { id: "claude-haiku-5-5", label: "Claude Haiku 5.5 (under 0.1 credit an answer)" }],
      chat_models: [{ id: "recommended", label: "Recommended: Claude Haiku 5.5 (under 0.1 credit an answer)" }],
      decision_models: [{ id: "recommended", label: "Recommended: Gemini Decision 2 (under 0.1 credit a decision)" }],
      decision_required: true,
    };
    await render(<AgentSettings />);
    const row = () => document.querySelector("[data-agent=models]");
    expect(row()!.textContent).toBe("ModelsRecommendedChange…");
    expect(document.querySelector("[aria-label='Reasoning model']")).toBeNull();
    expect(text()).not.toContain("Judges whether what you ask needs a tool");
    await act(async () => row()!.querySelector("button")!.click());
    expect(row()).toBeNull();
    expect(document.querySelector("select[aria-label='Reasoning model']")).not.toBeNull();
    expect(document.querySelector("[aria-label='Decision model']")!.textContent).toContain("Gemini Decision 2");
    // A model I picked myself keeps the pickers in view from the start.
    act(() => root.unmount());
    root = createRoot(document.body.appendChild(document.createElement("div")));
    pod = { ...pod, model: "claude-haiku-5-5" };
    await render(<AgentSettings />);
    expect(row()).toBeNull();
    expect(document.querySelector("select[aria-label='Reasoning model']")).not.toBeNull();
  });

  it("shows the balance in a row of its own above the keys and the models, warning when few are left and at none", async () => {
    const on = (left: number) => ({
      ...unnamed,
      named: true,
      has_key: true,
      offers_todayds: true,
      in_credits: true,
      keys: [{ provider: "anthropic", name: "Anthropic", has_key: false, todayds: true }],
      cost: { today: 0.1, month: 0.1, credits: { left, granted: 100 } },
    });
    pod = on(99.96);
    await render(<AgentSettings />);
    const left = () => document.querySelector("[data-agent=credits-left]")!;
    expect(left().textContent).toBe("99.9 Todayd credits left");
    expect(left().className).toContain("text-fg");
    expect(document.querySelector("[data-agent=credits-low]")).toBeNull();
    // The balance, then whose keys, then the models they price.
    const before = (a: string, b: string) => !!(document.querySelector(a)!.compareDocumentPosition(document.querySelector(b)!) & Node.DOCUMENT_POSITION_FOLLOWING);
    expect(before("[data-agent=credits]", "[data-key=anthropic]") && before("[data-key=anthropic]", "select[aria-label='Reasoning model']")).toBe(true);
    // No sums and no dollars beside it, and the selected side filled.
    // What used them sits beside the balance, in the accent.
    expect(document.querySelector("[data-agent=credits] [data-agent=cost]")!.textContent).toBe("Details");
    // They open a page of their own in the section's place, the balance over it, and the way back.
    await act(async () => document.querySelector<HTMLButtonElement>("[data-agent=credits] [data-agent=cost]")!.click());
    const page = () => document.querySelector("[data-agent=cost-page]");
    expect(page()!.textContent).toContain("99.9 Todayd credits left");
    expect(page()!.textContent).toContain("2 credits in 2 calls.");
    expect(document.querySelector("[data-agent=credits]")!.closest(".hidden")).not.toBeNull();
    await act(async () => document.querySelector<HTMLButtonElement>("[data-agent=cost-back]")!.click());
    expect(page()).toBeNull();
    expect(document.querySelector("[data-agent=credits]")!.closest(".hidden")).toBeNull();
    expect(document.querySelector("[data-key=anthropic] [aria-checked=true]")!.className).toContain("bg-accent/15");
    // Few by their number alone, whatever was granted: 53 of 600 is no warning, 19 of 20 is one.
    expect(lowCredits({ left: 53 })).toBe(false);
    expect(lowCredits({ left: 19.9 })).toBe(true);
    pod = on(9);
    await render(<AgentSettings key="low" />);
    expect(left().className).toContain("text-warning");
    expect(document.querySelector("[data-agent=credits-low]")!.textContent).toContain("Few credits are left: more come from the person who invited you.");
  });

  it("offers Todayd's when my own key failed, and says a model Todayd lacks went back to Recommended", async () => {
    pod = {
      ...unnamed,
      named: true,
      has_key: true,
      offers_todayds: true,
      model: "claude-fable-5-1",
      keys: [{ provider: "anthropic", name: "Anthropic", has_key: true, todayds: false }],
      check: { time: "2001-01-01 10:00", error: "Anthropic refused the key: invalid x-api-key", instead: "anthropic" },
    };
    await render(<AgentSettings />);
    expect(text()).toContain("No answer 2001-01-01 10:00: Anthropic refused the key");
    await click("Use Todayd's instead");
    expect(calls).toEqual([`change {"key_sources":{"anthropic":"todayd"}}`, "check"]);
    expect(text()).toContain("Claude Fable 5.1 isn't on Todayd's credits: Recommended answers in its place.");
    expect(button("Use Todayd's instead")).toBeUndefined();
  });

  it("shows no choice of keys on a pod not offered Todayd's", async () => {
    pod = { ...unnamed, named: true };
    await render(<AgentSettings />);
    // Its keys and models are what must be set: in view, with no fold.
    expect(document.querySelector('[data-fold="agent-advanced"]')).toBeNull();
    expect(document.querySelector("[role=radiogroup]")).toBeNull();
  });

  it("sends the key once, checks it, and shows the answer and the cost", async () => {
    pod = { ...unnamed, named: true };
    await render(<AgentSettings />);
    expect(text()).toContain("Iris needs a key to answer.");
    expect(button("Check")!.disabled).toBe(true);
    await click("Add…");
    const key = document.querySelector<HTMLInputElement>("input[type=password]")!;
    await type(key, "sk-ant-secret");
    await click("Save");
    expect(calls).toEqual([`change {"key":"sk-ant-secret"}`, "check"]);
    // The field is gone, and the key isn't shown anywhere.
    expect(document.querySelector("input[type=password]")).toBeNull();
    expect(document.body.innerHTML).not.toContain("sk-ant-secret");
    expect(text()).toContain("Saved on the pod");
    expect(text()).toContain("Iris answered 2001-01-01 10:00: “Hello, friend!”");
    expect(text()).toContain("Cost today under a cent, this month $0.25.");
  });

  it("renames it: the name offered, or one of my own kept in its field, and tells the app", async () => {
    pod = { ...unnamed, named: true, name: "Ada" };
    const heard: string[] = [];
    await render(<AgentSettings onInfo={(info) => heard.push(info.name)} />);
    expect(button("Ada")!.getAttribute("aria-pressed")).toBe("true");
    const character = () => document.querySelector<HTMLInputElement>("[aria-label='Its character']")!;
    expect(character().placeholder).toContain("names the pattern");
    await click("Other…");
    await type(document.querySelector<HTMLInputElement>("[aria-label='A name of my own']")!, "Juno");
    await click("Name it");
    expect(calls).toEqual([`change {"name":"Juno"}`]);
    // My own name stays in its field, and the name offered is not on.
    expect(document.querySelector<HTMLInputElement>("[aria-label='A name of my own']")!.value).toBe("Juno");
    expect(document.querySelector("[aria-pressed=true]")).toBeNull();
    expect(character().placeholder).toContain("Warm and plain-spoken");
    expect(button("Name it")).toBeUndefined();
    // Back to the one offered.
    await click("Ada");
    expect(button("Ada")!.getAttribute("aria-pressed")).toBe("true");
    // As shown first, then each rename.
    expect(heard).toEqual(["Ada", "Juno", "Ada"]);
  });

  it("keeps a name that was once offered as a name of my own", async () => {
    pod = { ...unnamed, named: true, name: "Iris" };
    await render(<AgentSettings onInfo={() => {}} />);
    expect(button("Iris")).toBeUndefined();
    expect(document.querySelector<HTMLInputElement>("[aria-label='A name of my own']")!.value).toBe("Iris");
    expect(document.querySelector<HTMLInputElement>("[aria-label='Its character']")!.placeholder).toContain("Warm and plain-spoken");
  });

  it("takes a character in my words, and Reset brings its name's back", async () => {
    pod = { ...unnamed, named: true };
    await render(<AgentSettings />);
    const field = () => document.querySelector<HTMLInputElement>("[aria-label='Its character']")!;
    expect(field().value).toBe("");
    expect(button("Reset")).toBeUndefined();
    await type(field(), "Dry, a bit grumpy ");
    await click("Save");
    expect(field().value).toBe("Dry, a bit grumpy");
    await click("Reset");
    expect(calls).toEqual([`change {"character":"Dry, a bit grumpy"}`, `change {"character":""}`]);
    expect(field().value).toBe("");
  });

  it("changes the reasoning and the conversation model", async () => {
    pod = { ...unnamed, named: true };
    await render(<AgentSettings />);
    const pick = async (label: string, id: string) => {
      const select = document.querySelector<HTMLSelectElement>(`select[aria-label='${label}']`)!;
      await act(async () => {
        select.value = id;
        select.dispatchEvent(new Event("change", { bubbles: true }));
      });
    };
    // A pod from before decision models: no row for one.
    expect(document.querySelector("select[aria-label='Decision model']")).toBeNull();
    await pick("Reasoning model", "claude-haiku-5-5");
    await pick("Conversation model", "claude-haiku-5-5");
    expect(calls).toEqual([`change {"model":"claude-haiku-5-5"}`, `change {"chat_model":"claude-haiku-5-5"}`]);
  });

  it("offers a decision model in a list of its own, when the pod has one", async () => {
    pod = { ...unnamed, named: true, decision_models: [{ id: "gemini-decision-2", label: "Gemini Decision 2 ($0.1 / $0)" }] };
    await render(<AgentSettings />);
    const select = () => document.querySelector<HTMLSelectElement>("select[aria-label='Decision model']")!;
    // None until picked, and it is not among the models that answer.
    expect([...select().options].map((o) => o.textContent)).toEqual(["None", "Gemini Decision 2 ($0.1 / $0)"]);
    expect(select().value).toBe("");
    expect(document.querySelector("select[aria-label='Reasoning model']")!.textContent).not.toContain("Decision");
    expect(text()).not.toContain("Judges whether");
    await act(async () => {
      select().value = "gemini-decision-2";
      select().dispatchEvent(new Event("change", { bubbles: true }));
    });
    expect(calls).toEqual([`change {"decision_model":"gemini-decision-2"}`]);
    expect(select().value).toBe("gemini-decision-2");
    expect(text()).toContain("Judges whether what you ask needs a tool");
    // Back to none: sent as empty.
    await act(async () => {
      select().value = "";
      select().dispatchEvent(new Event("change", { bubbles: true }));
    });
    expect(calls[1]).toBe(`change {"decision_model":""}`);
  });

  it("lists the skills as links that open each one's file, with how to change or add one; its tools are elsewhere", async () => {
    pod = { ...unnamed, named: true, name: "Iris" };
    const opened: string[] = [];
    await render(<AgentSettings onOpenMemory={(name) => opened.push(name)} />);
    // Built in and my own alike, by title.
    expect(document.querySelector("[data-skills]")!.textContent).toBe("Research a question · Summary of yesterday · Review my week");
    expect(document.querySelector("[data-skills-how]")!.textContent).toContain("ask Iris to change it or write a new one");
    await act(async () => [...document.querySelectorAll<HTMLButtonElement>("[data-skills] button")].find((b) => b.textContent === "Review my week")!.click());
    expect(opened).toEqual(["skill:weekly-review"]);
    // The tools and their switches are in settings' Tools section (tools.test.tsx).
    expect(document.querySelector("[data-skill], [data-search-key]")).toBeNull();
  });
});

describe("Todayd's credits as shown (a credit is $0.10)", () => {
  it("shows the balance to a tenth, rounded down, and a row's cost to a hundredth", async () => {
    const { credits } = await import("./Agent");
    const { cost } = await import("./CostDetails");
    expect(credits(99.96)).toBe("99.9 Todayd credits");
    expect(credits(100)).toBe("100 Todayd credits");
    expect(credits(1)).toBe("1 Todayd credit");
    expect(credits(-0.25)).toBe("0 Todayd credits");
    const { spent } = await import("./Agent");
    // Dollars on a pod with no credits; with credits, nothing beside the credits left.
    expect(spent({ today: 0.004, month: 0.25 }, false)).toBe("Cost today under a cent, this month $0.25.");
    expect(spent({ today: 0.72, month: 5.44, credits: { left: 100, granted: 100 } }, true)).toBe("");
    expect(spent({ today: 0.72, month: 5.44 }, true)).toBe("");
    expect(cost({ usd: 0.004, credits: 0.04 })).toBe("0.04 credits");
    expect(cost({ usd: 0.0002, credits: 0.002 })).toBe("under 0.01 credits");
    expect(cost({ usd: 0.15, credits: 1.5 }, true)).toBe("1.5 credits");
    expect(cost({ usd: 0.15 }, true)).toBe("my own key");
    expect(cost({ usd: 0.15 })).toBe("$0.15");
  });
});
