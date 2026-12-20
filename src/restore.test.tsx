// @vitest-environment jsdom
//
// Restoring a journal from its GitHub repo onto an empty pod (Pairing.tsx,
// STOR-4), at first start: a small link under "this pod has no journals",
// the repo's address, the pod's key to add with Check, and the journal
// opened once the pod has made it. The pod asked is this device's one
// (PJ-8).

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { PodJournal, PodRestore } from "./api";

const key = "ssh-ed25519 AAAAkey todayd-pod";
const keyPage = "https://github.com/me/journal/settings/keys/new";
const calls: string[] = [];
/** What the pod answers the next restore with; a string: refused with it. */
let restoreAnswer: PodRestore | string;
let opened: PodJournal[];

vi.mock("./api", () => ({
  api: {
    podDevice: () => Promise.resolve({ address: "http://pod.lan:7531", name: "pod.lan", device: "desk", private: false, insecure: true, journals: 0 }),
    podJournals: () => {
      calls.push("journals");
      return Promise.resolve([]);
    },
    podRestore: (url: string) => {
      calls.push(`restore ${url}`);
      return typeof restoreAnswer === "string" ? Promise.reject({ kind: "storage", message: restoreAnswer }) : Promise.resolve(restoreAnswer);
    },
    openLink: (link: string) => {
      calls.push(`open ${link}`);
      return Promise.resolve();
    },
  },
  isApiError: (e: unknown) => typeof e === "object" && e !== null && "message" in e,
  onPodWork: () => Promise.resolve(() => {}),
}));
const { GetJournal } = await import("./Pairing");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;

async function render() {
  const onOpen = async (journal: PodJournal) => void opened.push(journal);
  await act(async () => root.render(<GetJournal onOpen={onOpen} onBack={() => {}} />));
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

const waiting: PodRestore = { place: "github.com/me/journal", public_key: key, key_page: keyPage, waiting: "The repo refused the pod's key" };

beforeEach(() => {
  const host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  calls.length = 0;
  opened = [];
  restoreAnswer = waiting;
});

afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

describe("restoring a journal on an empty pod", () => {
  it("goes from a small link to the key and Check, then opens the journal", async () => {
    await render();
    expect(text()).toContain("This pod has no journals yet. Start writing");
    expect(calls).toEqual(["journals"]);
    await click("Restore from a GitHub repo…");
    expect(text()).toContain("Restore one from the GitHub repo");
    expect(button("Make")).toBeUndefined();
    expect(button("Next")!.disabled).toBe(true);
    await type("github.com/me/journal");
    await click("Next");
    // The first answer is the key; why the pod can't read the repo yet isn't news.
    expect(text()).toContain(key);
    expect(text()).toContain("Remove the old pod's key");
    expect(text()).not.toContain("refused");

    await click("Open the repo's keys page");
    expect(calls).toContain(`open ${keyPage}`);

    // Checked before the key is added: the reason, and the key stays.
    await click("Check");
    expect(text()).toContain("The repo refused the pod's key");
    expect(text()).toContain(key);

    restoreAnswer = { place: "github.com/me/journal", journal: { id: "j_0123456789abcdef", name: "My Journal" } };
    await click("Check");
    expect(calls.filter((c) => c.startsWith("restore"))).toEqual(Array(3).fill("restore github.com/me/journal"));
    expect(opened).toEqual([{ id: "j_0123456789abcdef", name: "My Journal", here: false, local: false }]);
  });

  it("says why when the repo holds no journal, and goes back on Cancel", async () => {
    await render();
    await click("Restore from a GitHub repo…");
    await type("github.com/me/notes");
    restoreAnswer = "There is no Todayd journal there: it has no .todayd.json with a journal id";
    await click("Next");
    expect(text()).toContain("There is no Todayd journal there");
    expect(document.querySelector("input")!.value).toBe("github.com/me/notes");
    await click("Cancel");
    expect(text()).toContain("This pod has no journals yet. Start writing");
    expect(opened).toEqual([]);
  });
});
