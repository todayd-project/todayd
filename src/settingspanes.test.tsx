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
vi.mock("./device", () => ({
  get isPhone() {
    return phone;
  },
}));
vi.mock("./dialog", () => ({
  ask: () => Promise.resolve(false),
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
  onPodWork: () => Promise.resolve(() => {}),
  onMeaningStatus: () => Promise.resolve(() => {}),
}));
const { Settings } = await import("./Settings");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
const prefs: Prefs = { text_size: 16, theme: "system" } as Prefs;
const none = () => {};

async function open(over: { settings?: unknown; onEditTemplate?: (name: string) => void; update?: boolean } = {}) {
  await act(async () =>
    root.render(
      <Settings
        journal={{ root: "/j/My Journal", name: "My Journal", days: [] } as never}
        settings={(over.settings ?? null) as never}
        dayStart={0}
        section="general"
        onDayStart={none}
        onTemplate={none}
        onEditTemplate={over.onEditTemplate ?? none}
        onOpenMemory={none}
        onWeekStart={none}
        onName={none}
        onTriggers={none}
        onKeepPrompts={none}
        prefs={prefs}
        onPref={none}
        onImportFolder={none}
        onSwitchJournal={none}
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

  it("are in two groups with both, one open at a time, Appearance outside them", async () => {
    phone = false;
    has = { known: [local("Garden log", true), podded("My Journal")], device: aPod };
    await open();
    expect(headings()).toEqual(["This computer", "The pod"]);
    // The group of the section shown is open; the other is its name alone.
    expect(tabs()).toEqual(["Journals", "Day", "Agent", "Tools", "Appearance"]);
    const heading = (name: string) => [...document.querySelectorAll<HTMLElement>("[data-pane-group]")].find((b) => b.textContent === name)!;
    await act(async () => heading("The pod").click());
    expect(tabs()).toEqual(["Pod", "Journals", "Day", "Agent", "Tools", "Appearance"]);
    expect(shown()).toEqual(["pod"]);
    // Appearance leaves the group that was open as it is.
    await pick("Appearance");
    expect(tabs()).toEqual(["Pod", "Journals", "Day", "Agent", "Tools", "Appearance"]);
    expect(heading("The pod").getAttribute("aria-expanded")).toBe("true");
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
    // The pod's group is the open one now, this computer's its name alone.
    expect(tabs()).toEqual(["Pod", "Appearance"]);
    expect(headings()).toEqual(["This computer", "The pod"]);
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
    expect(pages()).toEqual(["My Journal", "Day", "Appearance", "Connect to a pod"]);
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
    await pick("Day");
    await act(async () => (document.querySelector('button[aria-label="Back"]') as HTMLElement).click());
    expect(pages()).toHaveLength(4);
  });

  it.each([true, false])("have the open journal first, the others and a new one under it (a phone: %s)", async (on) => {
    phone = on;
    has = { known: [local("Garden log"), local("My Journal", true)], device: null };
    await open();
    await pick("Journals");
    const said = document.querySelector('[data-pane="journals"]')!.textContent!;
    const order = ["My Journal", "Rename…", "Other journals", "Garden log", "New journal…"].map((words) => said.indexOf(words));
    expect(order).toEqual([...order].sort((a, b) => a - b));
    expect(order).not.toContain(-1);
    // On a phone the way to a pod is a row of the list; on a computer it is last here.
    expect(said.indexOf("Connect to a pod")).toBeGreaterThan(on ? -2 : order.at(-1)!);
    expect(said.includes("Connect to a pod")).toBe(!on);
  });

  it("have the pod's pages under the pod's own on a phone", async () => {
    phone = true;
    has = { known: [local("Garden log", true), local("Notebook"), podded("My Journal")], device: aPod };
    await open();
    expect(pages()).toEqual(["Journals", "Day", "Appearance", "pod.example"]);
    await pick("pod.example");
    expect([title(), shown()]).toEqual(["pod.example", ["pod"]]);
    expect(pages()).toEqual(["Journals", "Day", "Agent", "Tools"]);
    await act(async () => (document.querySelector('[data-page="pod-day"]') as HTMLElement).click());
    expect([title(), shown()]).toEqual(["Day", ["pod-day"]]);
    await back();
    expect(title()).toBe("pod.example");
    await back();
    expect(title()).toBe("Settings");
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
      await pick("Day");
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
    expect([...select("Journal").options].map((o) => o.textContent)).toEqual(["My Journal (open)", "Garden log"]);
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
  const buttons = () => [...document.querySelectorAll('[data-pane="day"] button')].map((b) => b.textContent?.trim());
  const day = () => document.querySelector('[data-pane="day"]')?.textContent ?? "";

  it("is viewed on a phone, any of them by picking it, and edited on a computer", async () => {
    phone = true;
    const viewed: string[] = [];
    await open({ settings, onEditTemplate: (name) => viewed.push(name) });
    await pick("Day");
    expect(buttons()).toContain("View template");
    expect(buttons()).not.toContain("Edit template");
    expect(buttons()).not.toContain("New template…");
    expect(day()).toContain("To edit a template, use the desktop app.");
    expect([...document.querySelectorAll('[data-pane="day"] option')].map((o) => o.textContent)).toEqual(expect.arrayContaining(["No template", "default", "work"]));
    const view = [...document.querySelectorAll('[data-pane="day"] button')].find((b) => b.textContent?.trim() === "View template") as HTMLElement;
    await act(async () => view.click());
    expect(viewed).toEqual(["default"]);
  });

  it("has nothing to view with no template picked", async () => {
    phone = true;
    await open({ settings: { ...settings, template: null } });
    await pick("Day");
    expect(buttons()).not.toContain("View template");
  });

  it("keeps its files' buttons on a computer", async () => {
    phone = false;
    await open({ settings });
    await pick("Day");
    expect(buttons()).toEqual(expect.arrayContaining(["Edit template", "New template…", "Open templates folder"]));
    expect(buttons()).not.toContain("View template");
    expect(day()).not.toContain("use the desktop app");
  });
});

