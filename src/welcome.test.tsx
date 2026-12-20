// @vitest-environment jsdom
//
// The welcome screen (Welcome.tsx; docs/epics/beta-first-start.md, "The
// plan"): two ways to start, the same size, each with a line on what it
// gives, and a step down the way in for a device whose pod is in use
// elsewhere. The first screen doesn't say "pod": the join's first step
// explains it. An invitation's steps run here, and what they made is shown
// with one button, which opens the first journal on the new pod.

import { act, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Joined, KnownJournal } from "./api";

const MADE = "4kTpXvRbNqWsYdH";

vi.mock("./device", () => ({ isPhone: false }));
vi.mock("./api", () => ({
  api: {
    privatePodNewPassword: () => Promise.resolve(MADE),
    privatePodCheckPassword: () => Promise.resolve([]),
    privatePodCheckCode: () => Promise.resolve(true),
    privatePodJoin: () => Promise.resolve({ pod: "amber-otter", address: "https://amber-otter.todayd.app", opened: true, why: null }),
    podDevice: () => Promise.resolve(null),
    deviceName: () => Promise.resolve("laptop"),
  },
  isApiError: (e: unknown) => typeof e === "object" && e !== null && "message" in e,
  onPodWork: () => Promise.resolve(() => {}),
}));
const { Welcome } = await import("./Welcome");
type Step = import("./Welcome").WelcomeStep;

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
const calls: string[] = [];

const text = () => document.body.textContent ?? "";
const button = (label: string) => [...document.querySelectorAll("button")].find((b) => b.textContent?.trim() === label);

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

const input = (selector: string) => document.querySelector<HTMLInputElement>(selector)!;

/** The screen as the app holds it: the step kept by the parent. */
function Held({ known = [], first = "choose" }: { known?: KnownJournal[]; first?: Step }) {
  const [step, setStep] = useState<Step>(first);
  return (
    <Welcome
      step={step}
      onStep={setStep}
      known={known}
      error={null}
      onStart={() => void calls.push("start")}
      onKnown={(k) => void calls.push(`known ${k.path}`)}
      onPodJournal={async (j) => void calls.push(`pod journal ${j.name}`)}
      onJoined={async (joined: Joined) => void calls.push(`first journal on ${joined.pod}`)}
    />
  );
}

beforeEach(() => {
  calls.length = 0;
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: () => Promise.resolve() } });
  document.body.innerHTML = "<div id=root></div>";
  root = createRoot(document.getElementById("root")!);
});

afterEach(() => act(async () => root.unmount()));

describe("the welcome screen", () => {
  it("offers writing here and an invitation alike, each with what it gives, and doesn't say pod", async () => {
    await act(async () => root.render(<Held />));
    const start = button("Start writing")!;
    const invited = button("I have an invitation")!;
    expect(start.parentElement!.textContent).toContain("Your journal, on this device.");
    expect(invited.parentElement!.textContent).toContain("Adds sync between your devices and an AI assistant.");
    // The same size: both fill the one column, and differ only in colour.
    expect(start.parentElement!.parentElement).toBe(invited.parentElement!.parentElement);
    const shape = (b: HTMLButtonElement) => b.className.replace(/\b(bg|text|hover:\S+)-?\S*/g, "").replace(/\s+/g, " ").trim();
    expect(shape(start)).toBe(shape(invited));
    expect(invited.className).toContain("bg-accent");
    expect(start.className).not.toContain("bg-accent");
    expect(button("I use Todayd on another device")).toBeTruthy();
    // Three choices and no more: a folder is imported from settings' Journal menu.
    expect(document.querySelectorAll("button").length).toBe(3);
    expect(text().toLowerCase()).not.toContain("pod");
    await click("Start writing");
    expect(calls).toEqual(["start"]);
  });

  it("explains the pod once, at the invitation's first step, and Cancel goes back", async () => {
    await act(async () => root.render(<Held />));
    await click("I have an invitation");
    expect(input('input[name="invitation"]')).toBeTruthy();
    expect(text()).toContain("It makes your pod: a private server for your journal. Only you can open it.");
    await click("Cancel");
    expect(button("Start writing")).toBeTruthy();
  });

  it("joins from here, names the pod made, and opens the first journal on it with one button", async () => {
    await act(async () => root.render(<Held />));
    await click("I have an invitation");
    await type(input('input[name="invitation"]'), "ABCD-EFGH-JKLM");
    await click("Next");
    await click("Continue");
    await click("Use it");
    await click("I saved it");
    await type(input('input[autocomplete="current-password"]'), MADE);
    await click("Make my pod");
    expect(text()).toContain("Your pod is amber-otter.");
    expect(text()).toContain("todayd: amber-otter");
    // Its journal is made by the button, not from a menu.
    expect(text()).not.toContain("Journal menu");
    expect(calls).toEqual([]);
    await click("Open My Journal");
    expect(calls).toEqual(["first journal on amber-otter"]);
  });

  it("leads a device whose pod is in use elsewhere to connecting, and back", async () => {
    await act(async () => root.render(<Held />));
    await click("I use Todayd on another device");
    expect(text()).toContain("Your pod's name and its password:");
    await click("Back");
    expect(button("I have an invitation")).toBeTruthy();
  });

  it("lists the journals this device knows first, with the ways in a click away", async () => {
    const known = [{ path: "/home/me/Journals/local/Work", name: "Work", found: true, open: false, pod: false }] as unknown as KnownJournal[];
    await act(async () => root.render(<Held known={known} first="known" />));
    expect(text()).toContain("Which journal do you want to open?");
    await click("Work" + "This computer only");
    expect(calls).toEqual(["known /home/me/Journals/local/Work"]);
    await click("Another journal…");
    expect(button("Start writing")).toBeTruthy();
    await click("Back to my journals");
    expect(text()).toContain("Which journal do you want to open?");
  });
});
