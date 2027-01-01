// @vitest-environment jsdom
//
// Settings shows one section at a time (areas/settings.md, The order of the page): on a computer picked from a
// list at the panel's left, on a phone from a list of pages. The sections are grouped by where the
// journals are, this computer's and the pod's, a group showing only while it has a journal
// (docs/epics/local-agent.md, LOCAL-3). Every call to the pod is left pending but the two that say which
// journals and which pod this device has: only which section shows is looked at here.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Prefs } from "./api";

let phone = false;
/** Who hears of the pod's work with a journal. */
const listeners: ((work: Record<string, string>) => void)[] = [];
/** What a question is answered. */
let said = false;
vi.mock("./device", () => ({
  get isPhone() {
    return phone;
  },
}));
vi.mock("./dialog", () => ({
  ask: () => Promise.resolve(said),
  useUnsaved: () => {},
  Modal: ({ children }: { children: React.ReactNode }) => children,
}));
const pending = () => new Promise(() => {});
type Known = { path: string; name: string; open: boolean; found: boolean; pod: string | null; sync: null };
const local = (name: string, open = false): Known => ({ path: `/j/${name}`, name, open, found: true, pod: null, sync: null });
const podded = (name: string, open = false): Known => ({ ...local(name, open), pod: "https://pod.example" });
/** What this device has: its journals, and its pod if any. */
let has: { known: Known[]; device: object | null } = { known: [local("My Journal", true)], device: null };
/** Another journal's settings, by its folder, and what was set there. */
const others: Record<string, object> = {};
const setAt: unknown[][] = [];
const answers: Record<string, (...args: never[]) => unknown> = {
  knownJournals: () => Promise.resolve(has.known),
  podDevice: () => Promise.resolve(has.device),
  settingsAt: (path: string) => Promise.resolve(others[path]),
  setSettingAt: (path: string, key: string, value: unknown) => {
    setAt.push([path, key, value]);
    others[path] = { ...others[path], [key]: value };
    return Promise.resolve(others[path]);
  },
};
vi.mock("./api", () => ({
  api: new Proxy({}, { get: (_, name: string) => answers[name] ?? pending }),
  isApiError: () => false,
  onPodSynced: () => Promise.resolve(() => {}),
  onPodWork: (heard: (work: Record<string, string>) => void) => (listeners.push(heard), Promise.resolve(() => {})),
  onMeaningStatus: () => Promise.resolve(() => {}),
}));
const { Settings } = await import("./Settings");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
const prefs: Prefs = { text_size: 16, theme: "system", city: "" } as Prefs;
const none = () => {};

async function open(over: { root?: string; settings?: unknown; onEditTemplate?: (name: string) => void; onDaySummaries?: (on: boolean) => void; onSwitchJournal?: (...args: unknown[]) => void; update?: boolean } = {}) {
  await act(async () =>
    root.render(
      <Settings
        journal={{ root: over.root ?? "/j/My Journal", name: "My Journal", days: [] } as never}
        settings={(over.settings ?? null) as never}
        dayStart={0}
        section="general"
        onDayStart={none}
        onTemplate={none}
        onEditTemplate={over.onEditTemplate ?? none}
        onOpenMemory={none}
        onWeekStart={none}
        onDaySummaries={over.onDaySummaries ?? none}
        onName={none}
        onTriggers={none}
        onKeepPrompts={none}
        prefs={prefs}
        onPref={none}
        onCity={async () => {}}
        onImportFolder={none}
        onSwitchJournal={over.onSwitchJournal ?? none}
        onRemoveJournal={async () => {}}
        onJournalClosed={none}
        onSync={pending as never}
        onClose={none}
        {...(over.update ? { update: { current: "0.3.0", step: "idle", version: null } as never, updateActions: { check: none, install: none, notes: none, restart: none } as never } : {})}
      />,
    ),
  );
}
const tabs = () => [...document.querySelectorAll('nav[aria-label="Sections"] button:not([data-pane-group])')].map((b) => b.textContent);
const shown = () => [...document.querySelectorAll("[data-pane]")].filter((p) => !p.classList.contains("hidden")).map((p) => p.getAttribute("data-pane"));
async function pick(title: string) {
  const tab = [...document.querySelectorAll('nav[aria-label="Sections"] button')].find((b) => b.textContent === title) as HTMLElement;
  await act(async () => tab.click());
}

beforeEach(() => {
  const host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

const aPod = { address: "https://pod.example", name: "pod.example", device: "desk", private: false, insecure: false, journals: 1 };
const headings = () => [...document.querySelectorAll("[data-pane-group]")].map((p) => p.textContent);
/** The half of the groups' switch that is chosen. */
const chosen = () => [...document.querySelectorAll("[data-pane-group][aria-pressed=true]")].map((p) => p.textContent);

describe("settings' sections", () => {
  // First: no section has been picked yet in this window (`lastPane`).
  it("open in the open journal's group, with both", async () => {
    phone = false;
    has = { known: [local("Garden log"), podded("My Journal", true)], device: aPod };
    await open();
    expect(shown()).toEqual(["pod"]);
    expect(tabs()).toEqual(["Pod", "Journals", "Day", "Agent", "Tools", "Appearance"]);
  });

  it("are a flat list with local journals only", async () => {
    phone = false;
    has = { known: [local("My Journal", true)], device: null };
    await open();
    expect(tabs()).toEqual(["Journals", "Day", "Agent", "Tools", "Appearance"]);
    expect(headings()).toEqual([]);
    expect(shown()).toEqual(["journals"]);
  });

  it("are a flat list with the pod's journals only, Pod first", async () => {
    phone = false;
    has = { known: [podded("My Journal", true)], device: aPod };
    await open();
    expect(tabs()).toEqual(["Pod", "Journals", "Day", "Agent", "Tools", "Appearance"]);
    expect(headings()).toEqual([]);
  });

  it("show one group's with both, flat, under a switch of two halves that says which and leads to the other", async () => {
    phone = false;
    has = { known: [local("Garden log", true), podded("My Journal")], device: aPod };
    await open();
    // The open journal's group; the switch is first in the list, over the sections.
    expect(tabs()).toEqual(["Journals", "Day", "Agent", "Tools", "Appearance"]);
    expect(headings()).toEqual(["This computer", "The pod"]);
    expect(chosen()).toEqual(["This computer"]);
    expect(document.querySelector('nav[aria-label="Sections"]')!.firstElementChild!.hasAttribute("data-pane-groups")).toBe(true);
    expect(document.querySelector('nav[aria-label="Sections"]')!.lastElementChild!.textContent).toBe("Appearance");
    const heading = (name: string) => [...document.querySelectorAll<HTMLElement>("[data-pane-group]")].find((b) => b.textContent === name)!;
    await act(async () => heading("The pod").click());
    expect(tabs()).toEqual(["Pod", "Journals", "Day", "Agent", "Tools", "Appearance"]);
    expect(shown()).toEqual(["pod"]);
    expect(chosen()).toEqual(["The pod"]);
    // The chosen half again leaves the section as it is.
    await pick("Agent");
    await act(async () => heading("The pod").click());
    expect(shown()).toEqual(["pod-agent"]);
    // Appearance leaves the group that was shown as it is.
    await pick("Appearance");
    expect(tabs()).toEqual(["Pod", "Journals", "Day", "Agent", "Tools", "Appearance"]);
    expect(chosen()).toEqual(["The pod"]);
  });

  it("comes back to the section last shown for the same journal, and with another open starts in that one's group", async () => {
    phone = false;
    has = { known: [local("Garden log"), podded("My Journal", true)], device: aPod };
    await open();
    await pick("Agent");
    expect(shown()).toEqual(["pod-agent"]);
    await act(async () => root.unmount());
    document.body.innerHTML = "";
    root = createRoot(document.body.appendChild(document.createElement("div")));
    await open();
    expect(shown()).toEqual(["pod-agent"]);
    // The local journal opened since: its own group, not the pod's Agent under "The pod".
    await act(async () => root.unmount());
    document.body.innerHTML = "";
    root = createRoot(document.body.appendChild(document.createElement("div")));
    has = { known: [local("Garden log", true), podded("My Journal")], device: aPod };
    await open({ root: "/j/Garden log" });
    expect(shown()).toEqual(["journals"]);
    expect(chosen()).toEqual(["This computer"]);
  });

  it("shows the app's version and its update on a computer, not on a phone: a phone's app isn't updated from here", async () => {
    phone = false;
    has = { known: [local("My Journal", true)], device: null };
    await open({ update: true });
    expect(document.querySelector("[data-update-row]")?.textContent).toContain("Check for updates");
    await act(async () => root.unmount());
    document.body.innerHTML = "";
    const host = document.createElement("div");
    document.body.append(host);
    root = createRoot(host);
    phone = true;
    await open({ update: true });
    expect(document.querySelector("[data-update-row]")).toBeNull();
  });

  it("offers the theme, the colours and the clock as choices in view, each applied at a click", async () => {
    phone = false;
    has = { known: [local("My Journal", true)], device: null };
    await open();
    await pick("Appearance");
    const group = (name: string) => [...document.querySelectorAll(`[data-pane="appearance"] [role="radiogroup"][aria-label="${name}"] [role="radio"]`)] as HTMLElement[];
    expect(group("Theme").map((b) => b.textContent)).toEqual(["Light", "Dark", "Same as the desktop"]);
    expect(group("Colours").map((b) => b.textContent)).toEqual(["Paper", "Sunrise", "Dusk", "Slate", "Sky"]);
    // Each colour set is drawn in its own colours.
    expect(group("Colours").map((b) => b.getAttribute("data-palette"))).toEqual(["paper", "sunrise", "dusk", "slate", "sky"]);
    expect(group("Clock").map((b) => b.textContent)).toEqual(["17:00", "5:00 pm"]);
    expect(document.querySelector('[data-pane="appearance"] select[class]')?.closest("label")?.textContent).toContain("Text size");
  });

  it("show the pod's group, Pod alone, once I ask to connect to one", async () => {
    phone = false;
    has = { known: [local("My Journal", true)], device: null };
    await open();
    const connect = [...document.querySelectorAll('[data-pane="journals"] button')].find((b) => b.textContent === "Connect to a pod…") as HTMLElement;
    await act(async () => connect.click());
    // The pod's group is the open one now.
    expect(tabs()).toEqual(["Pod", "Appearance"]);
    expect(chosen()).toEqual(["The pod"]);
    expect(shown()).toContain("pod");
  });

  it("list this computer's journals, the open one first and another to open or remove", async () => {
    phone = false;
    has = { known: [local("My Journal", true), local("Garden log"), podded("Work")], device: aPod };
    await open();
    const rows = [...document.querySelectorAll('[data-pane="journals"] [data-journal-row]')].map((r) => r.textContent);
    expect(rows).toEqual(["Garden logOpenRemove…"]);
    expect(document.querySelector('[data-pane="journals"] [data-open-journal]')?.textContent).toContain("My Journal");
  });

  // On a phone (the developer, 2026-12-25): a list, a row for each page, in place of tabs.
  const pages = () => [...document.querySelectorAll("nav [data-page]")].map((b) => b.textContent);
  const title = () => document.querySelector('[role="dialog"] h2')?.textContent;
  const back = () => act(async () => void document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true })));

  it("are a list on a phone, a row opening its page and the way back leading to the list", async () => {
    phone = true;
    has = { known: [local("My Journal", true)], device: null };
    await open();
    expect(pages()).toEqual(["Journals", "Appearance", "Connect to a pod"]);
    expect(shown()).toEqual([]);
    await pick("Appearance");
    expect([title(), shown(), pages()]).toEqual(["Appearance", ["appearance"], []]);
    // The way back is the page's while one shows, and settings' own at the list (App.tsx closes it).
    const seen: boolean[] = [];
    const app = (e: KeyboardEvent) => void seen.push(e.defaultPrevented);
    window.addEventListener("keydown", app);
    await back();
    expect(title()).toBe("Settings");
    await back();
    window.removeEventListener("keydown", app);
    expect(seen).toEqual([true, false]);
    await pick("Journals");
    await act(async () => (document.querySelector('button[aria-label="Back"]') as HTMLElement).click());
    expect(pages()).toHaveLength(3);
  });

  it("have the open journal first, the others and a new one under it, on a computer", async () => {
    phone = false;
    has = { known: [local("Garden log"), local("My Journal", true)], device: null };
    await open();
    await pick("Journals");
    const said = document.querySelector('[data-pane="journals"]')!.textContent!;
    const order = ["My Journal", "Rename…", "Other journals", "Garden log", "New journal…"].map((words) => said.indexOf(words));
    expect(order).toEqual([...order].sort((a, b) => a - b));
    expect(order).not.toContain(-1);
    expect(said.indexOf("Connect to a pod")).toBeGreaterThan(order.at(-1)!);
  });

  const line = (name: string) => [...document.querySelectorAll<HTMLElement>("[data-journal-line]")].filter((l) => !l.closest(".hidden") && l.textContent!.startsWith(name));
  const press = (box: Element, label: string) => act(async () => ([...box.querySelectorAll("button")].find((b) => b.textContent === label) as HTMLElement).click());

  it("say what the pod's row is, with its name beside it, and have only what is the pod's on its page, on a phone", async () => {
    phone = true;
    has = { known: [local("Garden log", true), podded("My Journal")], device: aPod };
    await open();
    expect(pages()).toEqual(["Journals", "Appearance", "Podpod.example"]);
    await act(async () => (document.querySelector('[data-page="pod"]') as HTMLElement).click());
    expect([title(), shown()]).toEqual(["Pod", ["pod"]]);
    expect(pages()).toEqual(["Agent", "Tools"]);
    await act(async () => (document.querySelector('[data-page="pod-tools"]') as HTMLElement).click());
    expect([title(), shown()]).toEqual(["Tools", ["pod-tools"]]);
    await back();
    expect(title()).toBe("Pod");
    await back();
    expect(title()).toBe("Settings");
  });

  it("have every journal on one page on a phone, by where it is kept, two of one name told apart", async () => {
    phone = true;
    has = { known: [local("My Journal", true), { ...podded("My Journal"), path: "/j/pod/My Journal" }], device: aPod };
    answers.podJournals = () => Promise.resolve([
      { id: "j_1", name: "My Journal", here: true, local: true, ticked: true, path: "/j/pod/My Journal" },
      { id: "j_2", name: "Work", here: false, local: false, ticked: false, path: null },
    ]);
    try {
      const switched: unknown[][] = [];
      await open({ onSwitchJournal: (...args) => void switched.push(args) });
      await pick("Journals");
      const said = document.querySelector('[role="dialog"]')!.textContent!;
      const order = ["On this phone only", "On your pod", "New journal…"].map((words) => said.indexOf(words));
      expect(order).toEqual([...order].sort((a, b) => a - b));
      expect(order).not.toContain(-1);
      expect(line("").map((l) => l.textContent)).toEqual(["My JournalIn use", "My JournalOpen", "WorkAdd to phone"]);
      // Open goes to the journal, settings closed (no `stay`).
      await press(line("My Journal")[1], "Open");
      expect(switched).toHaveLength(1);
      expect(switched[0][1]).toBeUndefined();
      // A name leads to that journal's own page: where it is, what can be done with it, its Day.
      await press(line("My Journal")[1], "My Journal");
      const page = () => document.querySelector('[data-pane="journal"]')!;
      expect(title()).toBe("My Journal");
      expect(page().querySelector("[data-journal-kind]")?.textContent).toContain("On your pod");
      expect(document.querySelector("[data-pod-journal-remove]")?.textContent).toBe("Remove from this phone…");
      await back();
      expect(title()).toBe("Journals");
      await press(line("My Journal")[0], "My Journal");
      expect(page().querySelector("[data-journal-kind]")?.textContent).toBe("This phone only");
      expect(document.querySelector("[data-pod-journal-remove]")).toBeNull();
    } finally {
      delete answers.podJournals;
    }
  });

  it("say how far a journal being added is on a phone, and that I needn't wait", async () => {
    phone = true;
    has = { known: [local("My Journal", true)], device: aPod };
    const work = { id: "j_2", name: "Work", here: false, local: false, ticked: false, path: null as string | null };
    answers.podJournals = () => Promise.resolve([work]);
    answers.podWork = () => Promise.resolve({ j_2: "bringing it here…" });
    try {
      await open();
      await pick("Journals");
      const coming = () => document.querySelector("[data-coming]")?.textContent;
      expect(coming()).toContain("You don't have to wait");
      await act(async () => listeners.forEach((heard) => heard({ j_2: "bringing it here… 40 of 442 files" })));
      expect(coming()).toContain("40 of 442 files");
      // Its photos follow: it can be opened already.
      Object.assign(work, { ticked: true, local: true, path: "/j/Work" });
      act(() => root.unmount());
      root = createRoot(document.body.appendChild(document.createElement("div")));
      answers.podWork = () => Promise.resolve({ j_2: "photos: 3 of 40" });
      await open();
      await pick("Journals");
      expect(coming()).toBeUndefined();
      expect(line("Work")[0].textContent).toBe("WorkOpen");
    } finally {
      delete answers.podJournals;
      delete answers.podWork;
    }
  });

  it("lead from a pod just connected to its journals on a phone, one added there opening once it is here", async () => {
    phone = true;
    has = { known: [local("My Journal", true)], device: null };
    const work = { id: "j_2", name: "Work", here: false, local: false, ticked: false, path: null as string | null };
    answers.podJournals = () => Promise.resolve([{ ...work }]);
    answers.podJournalSize = () => Promise.resolve({ files: 3, bytes: 900 });
    answers.privatePodEnter = () => Promise.resolve((has = { ...has, device: aPod }));
    answers.podTick = () => Promise.resolve(void Object.assign(work, { ticked: true, local: true, path: "/j/Work" }));
    said = true;
    try {
      const switched: unknown[][] = [];
      await open({ onSwitchJournal: (...args) => void switched.push(args) });
      await pick("Connect to a pod");
      await press(document.querySelector("[data-connect]")!, "I already have a pod");
      for (const [name, value] of [["pod", "maple-harbor"], ["current-password", "4kTpXvRbNqWsYdH"]]) {
        const field = document.querySelector<HTMLInputElement>(`[data-connect] [name="${name}"]`)!;
        await act(async () => {
          Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(field, value);
          field.dispatchEvent(new Event("input", { bubbles: true }));
        });
      }
      await press(document.querySelector("[data-connect]")!, "Open");
      expect(title()).toBe("Journals");
      expect(document.querySelector('[data-pane="journals"]')?.textContent).toContain("Connected. Which journals do you want on this phone?");
      await press(line("Work")[0], "Add to phone");
      expect(switched).toHaveLength(1);
    } finally {
      said = false;
      for (const name of ["podJournals", "podJournalSize", "privatePodEnter", "podTick"]) delete answers[name];
    }
  });

  it("have a page for connecting to a pod on a phone, one way in at a time", async () => {
    phone = true;
    has = { known: [local("My Journal", true)], device: null };
    await open();
    await pick("Connect to a pod");
    const page = () => document.querySelector("[data-connect]")!;
    const press = (label: string) => act(async () => ([...page().querySelectorAll("button")].find((b) => b.textContent === label) as HTMLElement).click());
    expect(title()).toBe("Connect to a pod");
    expect(page().querySelector('[name="invitation"]')).not.toBeNull();
    await press("I already have a pod");
    expect(page().querySelector('[name="invitation"]')).toBeNull();
    expect(page().querySelector('[name="pod"]')).not.toBeNull();
    await press("A pod at its own address");
    expect(page().querySelector('[name="pod"]')).toBeNull();
    expect(page().querySelector('input[placeholder="K7QM-4TXP"]')).not.toBeNull();
    await press("Join with an invitation");
    expect(page().querySelector('[name="invitation"]')).not.toBeNull();
  });

  it("open again at the one last shown on a computer, at the list on a phone", async () => {
    for (const on of [false, true]) {
      phone = on;
      has = { known: [local("My Journal", true)], device: null };
      await open();
      await pick(on ? "Journals" : "Day");
      act(() => root.unmount());
      root = createRoot(document.body.appendChild(document.createElement("div")));
      await open();
      expect(shown()).toEqual(on ? [] : ["day"]);
      act(() => root.unmount());
      root = createRoot(document.body.appendChild(document.createElement("div")));
    }
  });
});

// Day is a journal's: a group's Day shows the rules of one of its journals, picked at its top with several.
describe("a group's Day", () => {
  const select = (label: string) => [...document.querySelectorAll('[data-pane="day"] label')].find((l) => l.textContent?.startsWith(label))?.querySelector("select") as HTMLSelectElement;

  it("shows the open journal's rules, and another's by its folder, set at once", async () => {
    phone = false;
    has = { known: [local("Garden log"), local("My Journal", true)], device: null };
    others["/j/Garden log"] = { day_start: 4, week_start: "monday", template: null, templates: [], warnings: [] };
    await open({ settings: { day_start: 0, week_start: "sunday", template: null, templates: [], warnings: [] } });
    await pick("Day");
    // The open journal first, whatever the list's order.
    expect([...select("Journal").options].map((o) => o.textContent)).toEqual(["My Journal (in use)", "Garden log"]);
    expect(select("The week starts on").value).toBe("sunday");
    await act(async () => {
      select("Journal").value = "/j/Garden log";
      select("Journal").dispatchEvent(new Event("change", { bubbles: true }));
    });
    expect(select("A new day starts at").value).toBe("4");
    expect(select("The week starts on").value).toBe("monday");
    expect(document.querySelector('[data-pane="day"]')?.textContent).toContain("To edit its templates, open Garden log.");
    await act(async () => {
      select("A new day starts at").value = "5";
      select("A new day starts at").dispatchEvent(new Event("change", { bubbles: true }));
    });
    expect(setAt).toEqual([["/j/Garden log", "day_start", 5]]);
    expect(select("A new day starts at").value).toBe("5");
  });

  it("turns day summaries off: the open journal's through the app, another's at once", async () => {
    phone = false;
    setAt.length = 0;
    has = { known: [local("Garden log"), local("My Journal", true)], device: null };
    others["/j/Garden log"] = { day_start: 0, week_start: "sunday", template: null, templates: [], warnings: [], day_summaries: false };
    const heard: boolean[] = [];
    await open({ settings: { day_start: 0, week_start: "sunday", template: null, templates: [], warnings: [], day_summaries: true }, onDaySummaries: (on) => heard.push(on) });
    await pick("Day");
    const box = () => document.querySelector<HTMLInputElement>('[data-pane="day"] [data-day="summaries"]')!;
    expect(box().checked).toBe(true);
    await act(async () => box().click());
    expect([heard, setAt]).toEqual([[false], []]);
    await act(async () => {
      select("Journal").value = "/j/Garden log";
      select("Journal").dispatchEvent(new Event("change", { bubbles: true }));
    });
    expect(box().checked).toBe(false);
    await act(async () => box().click());
    expect(setAt).toEqual([["/j/Garden log", "day_summaries", true]]);
    expect(box().checked).toBe(true);
  });

  it("has no pick with one journal in the group", async () => {
    phone = false;
    has = { known: [local("My Journal", true), podded("Work")], device: aPod };
    await open();
    await pick("Day");
    expect(select("Journal")).toBeUndefined();
  });
});

// A phone reads a template and doesn't edit it (the developer, 2026-12-09): the one picked opens to view, the
// page says where it is edited, and the computer's Edit, New and Open folder stay off it.
describe("the daily template in settings", () => {
  const settings = { template: "default", templates: ["default", "work"], warnings: [] };
  beforeEach(() => {
    has = { known: [local("My Journal", true)], device: null };
  });
  // On a phone the Day of a journal is on its own page.
  const rules = () => (phone ? '[role="dialog"]' : '[data-pane="day"]');
  const toDay = async () => {
    if (!phone) return pick("Day");
    await pick("Journals");
    await act(async () => document.querySelector<HTMLElement>("[data-journal-line] button")!.click());
  };
  const buttons = () => [...document.querySelectorAll(`${rules()} button`)].map((b) => b.textContent?.trim());
  const day = () => document.querySelector(rules())?.textContent ?? "";

  it("is viewed on a phone, any of them by picking it, and edited on a computer", async () => {
    phone = true;
    const viewed: string[] = [];
    await open({ settings, onEditTemplate: (name) => viewed.push(name) });
    await toDay();
    expect(buttons()).toContain("View template");
    expect(buttons()).not.toContain("Edit template");
    expect(buttons()).not.toContain("New template…");
    expect(day()).toContain("To edit a template, use the desktop app.");
    expect([...document.querySelectorAll(`${rules()} option`)].map((o) => o.textContent)).toEqual(expect.arrayContaining(["No template", "default", "work"]));
    const view = [...document.querySelectorAll(`${rules()} button`)].find((b) => b.textContent?.trim() === "View template") as HTMLElement;
    await act(async () => view.click());
    expect(viewed).toEqual(["default"]);
  });

  it("has nothing to view with no template picked", async () => {
    phone = true;
    await open({ settings: { ...settings, template: null } });
    await toDay();
    expect(buttons()).not.toContain("View template");
  });

  it("keeps its files' buttons on a computer", async () => {
    phone = false;
    await open({ settings });
    await toDay();
    expect(buttons()).toEqual(expect.arrayContaining(["Edit template", "New template…", "Open templates folder"]));
    expect(buttons()).not.toContain("View template");
    expect(day()).not.toContain("use the desktop app");
  });
});

