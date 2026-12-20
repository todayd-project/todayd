// @vitest-environment jsdom
//
// Settings shows one section at a time (areas/settings.md, The order of the page): on a computer picked from a
// list at the panel's left, on a phone from tabs in two rows under the header, which has no keyboard shortcuts.
// Every call to the pod is left pending: only which section shows is looked at here.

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
vi.mock("./api", () => ({
  api: new Proxy({}, { get: () => pending }),
  isApiError: () => false,
  onPodSynced: () => Promise.resolve(() => {}),
  onPodWork: () => Promise.resolve(() => {}),
}));
const { Settings } = await import("./Settings");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
const prefs: Prefs = { text_size: 16, theme: "system" } as Prefs;
const none = () => {};

async function open(over: { settings?: unknown; onEditTemplate?: (name: string) => void } = {}) {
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
      />,
    ),
  );
}
const tabs = () => [...document.querySelectorAll('nav[aria-label="Sections"] button')].map((b) => b.textContent);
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

describe("settings' sections", () => {
  it("are tabs on a phone, all but the keyboard shortcuts, one section shown at a time", async () => {
    phone = true;
    await open();
    expect(tabs()).toEqual(["Journal", "Day", "Pod", "Agent", "Tools", "Appearance"]);
    await pick("Journal");
    expect(shown()).toEqual(["journal"]);
    // Whose the section is, in one small line: the tabs don't group them as the computer's list does.
    const group = () => document.querySelector("[data-pane-group]")?.textContent;
    expect(group()).toBe("This journal");
    await pick("Agent");
    expect(group()).toBe("The pod");
    await pick("Appearance");
    expect(group()).toBe("This phone");
    expect(shown()).toEqual(["appearance"]);
    expect(document.querySelector('[aria-current="true"]')?.textContent).toBe("Appearance");
  });

  it("are a list on a computer", async () => {
    phone = false;
    await open();
    expect(tabs()).toEqual(["Journal", "Day", "Pod", "Agent", "Tools", "Appearance"]);
  });

  it("open again at the one last shown", async () => {
    phone = true;
    await open();
    await pick("Day");
    act(() => root.unmount());
    root = createRoot(document.body.appendChild(document.createElement("div")));
    await open();
    expect(shown()).toEqual(["day"]);
  });
});

// A phone reads a template and doesn't edit it (the developer, 2026-12-09): the one picked opens to view, the
// page says where it is edited, and the computer's Edit, New and Open folder stay off it.
describe("the daily template in settings", () => {
  const settings = { template: "default", templates: ["default", "work"], warnings: [] };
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

