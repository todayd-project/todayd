// @vitest-environment jsdom
//
// Where the pod keeps the journal besides itself (Storage.tsx, STOR-3):
// a small link when it isn't kept anywhere, the form for a repo, the key
// to add with Check, the first save shown while the pod makes it, one
// quiet line once kept, and stopping.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { StorageInfo } from "./api";

/** What the pod says now, and what each call does; `null`: it can't be asked. */
let pod: StorageInfo | null;
const calls: string[] = [];
let refuse: string | null;
let answerAsk: boolean;
let exportDone: Promise<void> = Promise.resolve();

const key = "ssh-ed25519 AAAAkey todayd-pod";
const waiting: StorageInfo = {
  connected: true,
  place: "github.com/me/journal",
  public_key: key,
  key_page: "https://github.com/me/journal/settings/keys/new",
  checked: false,
  syncing: false,
};
const none: StorageInfo = { connected: false, place: "", checked: false, syncing: false };

function answer(call: string, after: () => StorageInfo) {
  calls.push(call);
  if (refuse) return Promise.reject({ kind: "storage", message: refuse });
  pod = after();
  return Promise.resolve(pod);
}

vi.mock("./api", () => ({
  api: {
    storageStatus: () => (pod ? Promise.resolve(pod) : Promise.reject({ kind: "offline", message: "away" })),
    storageConnect: (url: string) => answer(`connect ${url}`, () => waiting),
    // A check only checks: the pod's first save follows in the background.
    storageCheck: () => answer("check", () => (pod?.export_only ? { ...pod, checked: true } : { ...waiting, checked: true, syncing: true })),
    storageDisconnect: () => answer("disconnect", () => none),
    // An export answers once done (`exportDone`, when a test holds it back).
    storageExport: async () => {
      await exportDone;
      return answer("export", () => ({ ...pod!, reached: "2026-11-19 08:15", error: undefined }));
    },
    openLink: (link: string) => {
      calls.push(`open ${link}`);
      return Promise.resolve();
    },
  },
  onPodSynced: () => Promise.resolve(() => {}),
  isApiError: (e: unknown) => typeof e === "object" && e !== null && "message" in e,
}));
vi.mock("./dialog", () => ({ ask: () => Promise.resolve(answerAsk), useUnsaved: () => {} }));
const { StorageSettings } = await import("./Storage");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;

async function render(phone = false) {
  await act(async () => root.render(<StorageSettings phone={phone} />));
}

/** Mounts it afresh, so it asks the pod again. */
async function remount(phone = false) {
  act(() => root.unmount());
  root = createRoot(document.body.firstElementChild!);
  await render(phone);
}

const text = () => document.body.textContent ?? "";
const button = (label: string) => [...document.querySelectorAll("button")].find((b) => b.textContent === label);

async function click(label: string) {
  const found = button(label);
  if (!found) throw new Error(`No button ${label} in: ${text()}`);
  await act(async () => found.click());
}

async function type(value: string) {
  const input = document.querySelector("input")!;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

beforeEach(() => {
  const host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  pod = none;
  calls.length = 0;
  refuse = null;
  answerAsk = true;
  exportDone = Promise.resolve();
});

afterEach(() => {
  vi.useRealTimers();
  act(() => root.unmount());
  document.body.innerHTML = "";
});

describe("keeping the journal in a repo", () => {
  it("shows nothing when the pod can't be asked", async () => {
    pod = null;
    await render();
    expect(text()).toBe("");
  });

  it("goes from a small link to the key and Check, to the first save, to one quiet line", async () => {
    vi.useFakeTimers();
    await render();
    expect(text()).toBe("GitHubnot keptKeep in a repo…");
    await click("Keep in a repo…");
    expect(button("Next")!.disabled).toBe(true);
    await type("github.com/me/journal");
    await click("Next");
    expect(calls).toEqual(["connect github.com/me/journal"]);
    expect(text()).toContain(key);
    expect(text()).toContain("Allow write access");

    await click("Open the repo's keys page");
    expect(calls).toContain(`open ${waiting.key_page}`);

    // Not added yet: the reason, and the key stays.
    refuse = "The repo refused the pod's key: add it as a deploy key";
    await click("Check");
    expect(text()).toContain("The repo refused the pod's key");
    expect(text()).toContain(key);

    refuse = null;
    await click("Check");
    expect(text()).not.toContain(key);
    expect(text()).toContain("Saving the journal to github.com/me/journal for the first time…");
    // Asked again every few seconds until the pod has saved it.
    await act(async () => void (await vi.advanceTimersByTimeAsync(3000)));
    expect(text()).toContain("for the first time…");
    pod = { ...waiting, checked: true, reached: "2026-10-28 10:32" };
    await act(async () => void (await vi.advanceTimersByTimeAsync(3000)));
    // Today's date is left out.
    expect(text()).toMatch(/^GitHubgithub\.com\/me\/journal · saved (2026-10-28 )?10:32/);
  });

  it("shows the key again when the first save after a check fails", async () => {
    pod = { ...waiting, checked: true, error: "The deploy key is read-only" };
    await render();
    expect(text()).toContain(key);
    expect(text()).toContain("The first save failed: The deploy key is read-only");
  });

  it("says when a later save is running", async () => {
    pod = { ...waiting, checked: true, reached: "2026-10-27 09:00", syncing: true };
    await render();
    expect(text()).toMatch(/^GitHubgithub\.com\/me\/journal · saving…/);
  });

  it("keeps the form and says why when the pod refuses the address", async () => {
    await render();
    await click("Keep in a repo…");
    await type("journal");
    refuse = "Give the repo as github.com/you/journal";
    await click("Next");
    expect(text()).toContain("Give the repo as github.com/you/journal");
    expect(document.querySelector("input")!.value).toBe("journal");
  });

  it("says since when saving fails, and what waits", async () => {
    pod = { ...waiting, reached: "2026-10-27 09:00", error: "Can't reach the git host", failing_since: "2026-10-27 10:00", held: ["attachments/a.png: GitHub refused the images"] };
    await render();
    expect(text()).toContain("Not saved there since 2026-10-27 10:00: Can't reach the git host");
    expect(text()).toContain("Waiting: attachments/a.png: GitHub refused the images");
  });

  it("stops only when the question is answered yes", async () => {
    pod = { ...waiting, reached: "2026-10-27 09:00" };
    await render();
    answerAsk = false;
    await click("Disconnect…");
    expect(calls).toEqual([]);
    answerAsk = true;
    await click("Disconnect…");
    expect(calls).toEqual(["disconnect"]);
    expect(text()).toBe("GitHubnot keptKeep in a repo…");
  });
});
describe("a pod that only exports", () => {
  const exporting: StorageInfo = { ...waiting, export_only: true };

  it("says export, and that the repo's files are plain text", async () => {
    pod = { ...none, export_only: true };
    await render();
    expect(text()).toBe("GitHubnot exportedExport…");
    await click("Export…");
    expect(text()).toContain("when you press Export");
    expect(text()).toContain("plain text");
  });

  it("goes from the key and Check to a line with Export now, and sends only when it is pressed", async () => {
    pod = exporting;
    await render();
    expect(text()).toContain(key);
    // The check passes: no first save follows by itself.
    await click("Check");
    expect(calls).toEqual(["check"]);
    calls.length = 0;
    expect(text()).not.toContain(key);
    expect(text()).toContain("GitHubgithub.com/me/journal · not exported yet");
    expect(text()).toContain("plain text");
    expect(calls).toEqual([]);
    await click("Export now");
    expect(calls).toEqual(["export"]);
    expect(text()).toMatch(/GitHubgithub\.com\/me\/journal · exported (2026-11-19 )?08:15/);
  });

  it("says why an export failed, and what wasn't sent", async () => {
    pod = { ...exporting, checked: true, reached: "2026-11-18 09:00" };
    await render();
    refuse = "Can't reach the git host";
    await click("Export now");
    expect(text()).toContain("Can't reach the git host");
    expect(text()).toContain("exported 2026-11-18 09:00");
  });

  it("says how the last export went when it failed on another device", async () => {
    pod = { ...exporting, checked: true, reached: "2026-11-18 09:00", error: "The repo is public", failing_since: "2026-11-18 10:00", held: ["attachments/a.png: GitHub refused the images"] };
    await render();
    expect(text()).toContain("The last export failed (2026-11-18 10:00): The repo is public");
    expect(text()).toContain("Not sent: attachments/a.png: GitHub refused the images");
  });

  it("says what waits for the next export, and nothing when nothing does", async () => {
    pod = { ...exporting, checked: true, reached: "2026-11-18 09:00", pending: { days: 3, notes: 1, images: 12, other: 0 } };
    await render();
    expect(text()).toContain("To export: 3 days, 1 note, 12 images");
    pod = { ...pod, pending: { days: 0, notes: 0, images: 0, other: 0 } };
    await remount();
    expect(text()).not.toContain("To export");
  });

  it("shows how far a running export is, asking again until it is done", async () => {
    vi.useFakeTimers();
    pod = { ...exporting, checked: true, reached: "2026-11-18 09:00", pending: { days: 1, notes: 0, images: 140, other: 0 } };
    await render();
    let finish = () => {};
    exportDone = new Promise<void>((resolve) => (finish = resolve));
    await click("Export now");
    expect(text()).toContain("Exporting…");
    expect(document.querySelector("[data-storage=progress] .animate-spin")).not.toBeNull();
    pod = { ...pod!, syncing: true, progress: { step: "images", done: 12, total: 140 } };
    await act(async () => vi.advanceTimersByTime(3000));
    expect(text()).toContain("Sending images 12 / 140");
    expect(text()).not.toContain("To export");
    pod = { ...pod!, syncing: false, progress: undefined, pending: { days: 0, notes: 0, images: 0, other: 0 } };
    await act(async () => finish());
    expect(text()).not.toContain("Sending images");
    expect(text()).toMatch(/exported (2026-11-19 )?08:15/);
  });

  it("on a phone, shows only Export now, and only once the key is checked", async () => {
    for (const before of [none, { ...none, export_only: true }, exporting, { ...waiting, checked: true, reached: "2026-11-18 09:00" }]) {
      pod = before;
      await remount(true);
      expect(text()).toBe("");
    }
    pod = { ...exporting, checked: true };
    await remount(true);
    expect(text()).toContain("GitHubgithub.com/me/journal · not exported yet");
    expect(button("Disconnect…")).toBeUndefined();
    await click("Export now");
    expect(calls).toEqual(["export"]);
  });
});

