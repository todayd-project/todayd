// @vitest-environment jsdom
//
// My journals (pods-and-journals PJ-3, PJ-5 and PJ-8): one menu of them
// (JournalMenu), in the day list's header from the second journal on and
// in settings' Journal heading always, for its actions: each journal with
// where it is (on the pod or this computer only, no pod's name), the open
// one ticked, another opened with a press. Getting a journal from the pod
// asks nothing: the device has one pod; a device with none pairs first.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DevicePod, KnownJournal, PodJournal } from "./api";

const calls: string[] = [];
let known: KnownJournal[];
let device: DevicePod | null;
let podJournals: PodJournal[];
let answer: boolean;
let asked: { title: string; message: string }[];

let phone = false;
vi.mock("./device", () => ({
  get isPhone() {
    return phone;
  },
}));
vi.mock("./dialog", () => ({
  ask: (question: { title: string; message: string }) => {
    asked.push(question);
    return Promise.resolve(answer);
  },
  useUnsaved: () => {},
  Modal: ({ children }: { children: React.ReactNode }) => children,
}));
let heardWork: ((work: Record<string, string>) => void) | null = null;
vi.mock("./api", () => ({
  api: {
    knownJournals: () => Promise.resolve(known),
    openKnownJournal: (path: string) => {
      calls.push(`open ${path}`);
      return Promise.resolve({ root: path, name: "", days: [] });
    },
    podDevice: () => Promise.resolve(device),
    deviceName: () => Promise.resolve("desk"),
    podPair: (address: string, code: string) => {
      calls.push(`pair ${address} ${code}`);
      device = { ...pod, address };
      return Promise.resolve(device);
    },
    privatePodEnter: (name: string, password: string) => {
      calls.push(`enter ${name} ${password}`);
      if (password !== "4kTpXvRbNqWsYdH") return Promise.reject({ kind: "private_pod", message: "That isn't the pod's password" });
      device = pod;
      return Promise.resolve();
    },
    privatePodScan: () => {
      calls.push("scan");
      return Promise.resolve("todayd-code:…");
    },
    podCheckCode: () => Promise.resolve({ name: "test", private: true, same: false, trusts: false }),
    podTakeCode: (code: string) => {
      calls.push(`take ${code}`);
      device = pod;
      return Promise.resolve();
    },
    podJournals: () => {
      calls.push("journals");
      return Promise.resolve(podJournals);
    },
  },
  isApiError: (e: unknown) => typeof e === "object" && e !== null && "message" in e,
  onPodWork: (listener: (work: Record<string, string>) => void) => {
    heardWork = listener;
    return Promise.resolve(() => {});
  },
  onPodSynced: () => Promise.resolve(() => {}),
}));
const { JournalMenu } = await import("./JournalMenu");
const { GetJournal } = await import("./Pairing");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const mine: KnownJournal = { path: "/j/My Journal", name: "My Journal", open: true, found: true, pod: "https://home.example.net", sync: "in_step", reached: null };
const scratch: KnownJournal = { path: "/j/Scratch", name: "Scratch", open: false, found: true, pod: null, sync: null, reached: null };

const pod: DevicePod = { address: "https://test.pods.todayd.example", name: "test", device: "desk", private: true, insecure: false, journals: 1 };

let root: Root;
const text = () => document.body.textContent ?? "";
const button = (label: string) => [...document.querySelectorAll("button")].find((b) => b.textContent === label);
async function click(label: string) {
  const found = button(label);
  if (!found) throw new Error(`No button ${label} in: ${text()}`);
  await act(async () => found.click());
}

beforeEach(() => {
  const host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  calls.length = 0;
  asked = [];
  answer = true;
  known = [mine];
  device = pod;
  podJournals = [];
  phone = false;
});

afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

describe("the journal menu", () => {
  const menu = (props: { always?: boolean; onSwitch?: (path: string) => void; actions?: { label: string; onClick: () => void }[] }) => (
    <JournalMenu root="/j/My Journal" label={<span>My Journal</span>} onSwitch={props.onSwitch ?? (() => {})} onRemove={async () => {}} always={props.always} actions={props.actions} />
  );

  it("becomes a menu when a second journal comes from the pod, with the open one unchanged", async () => {
    known = [{ ...scratch, path: "/j/My Journal", name: "My Journal", open: true }];
    const switched: string[] = [];
    await act(async () => root.render(menu({ onSwitch: (path) => void switched.push(path) })));
    expect(button("My Journal")).toBeUndefined();
    known = [...known, { ...mine, path: "/j/pod/My Journal", open: false }];
    await act(async () => heardWork!({}));
    await act(async () => document.querySelector<HTMLButtonElement>('button[aria-label="Switch journal"]')!.click());
    expect(text()).toContain("This computer only");
    expect(text()).toContain("On the pod · in step");
    await act(async () => document.querySelectorAll<HTMLButtonElement>("button[data-journal]")[1].click());
    expect(switched).toEqual(["/j/pod/My Journal"]);
  });

  it("says under the name where the open journal is, asked to, while there are both kinds", async () => {
    const kind = () => document.querySelector("[data-open-kind]")?.textContent;
    const named = (key: string) => <JournalMenu key={key} root="/j/My Journal" label={<span>My Journal</span>} onSwitch={() => {}} onRemove={async () => {}} kind />;
    known = [mine, scratch];
    await act(async () => root.render(named("a")));
    expect(kind()).toBe("On your pod");
    known = [{ ...mine, open: false }, { ...scratch, open: true }];
    await act(async () => root.render(named("b")));
    expect(kind()).toBe("This phone only");
    known = [mine, { ...mine, path: "/j/Work", name: "Work", open: false }];
    await act(async () => root.render(named("c")));
    expect(kind()).toBeUndefined();
  });

  it("is only the name with one journal, unless asked for (settings), and then holds the actions", async () => {
    await act(async () => root.render(menu({})));
    expect(button("My Journal")).toBeUndefined();
    expect(text()).toBe("My Journal");

    const done: string[] = [];
    const actions = ["+ New journal", "Get a journal from a pod…", "Import a folder…"].map((label) => ({ label, onClick: () => void done.push(label) }));
    await act(async () => root.render(menu({ always: true, actions })));
    await act(async () => document.querySelector<HTMLButtonElement>('button[aria-label="Switch journal"]')!.click());
    expect(text()).toContain("On the pod · in step");
    await click("Get a journal from a pod…");
    expect(done).toEqual(["Get a journal from a pod…"]);
    // It closed.
    expect(button("+ New journal")).toBeUndefined();
  });

  it("lists every journal with where it is, the open one ticked, and opens another", async () => {
    known = [mine, scratch];
    const switched: string[] = [];
    await act(async () => root.render(menu({ onSwitch: (path) => void switched.push(path) })));
    await act(async () => document.querySelector<HTMLButtonElement>('button[aria-label="Switch journal"]')!.click());
    const rows = [...document.querySelectorAll<HTMLButtonElement>("[data-journal]")];
    expect(rows.map((r) => r.textContent)).toEqual(["My JournalOn the pod · in step", "ScratchThis computer only"]);
    expect(rows[0].querySelector("svg")).not.toBeNull();
    await act(async () => rows[1].click());
    expect(switched).toEqual(["/j/Scratch"]);
  });
});

describe("getting a journal from the pod", () => {
  it("lists this device's pod's journals and opens one without asking, here or not", async () => {
    podJournals = [
      { id: "j_1", name: "My Journal", here: true, local: true },
      { id: "j_2", name: "Work", here: false, local: false },
    ];
    const opened: PodJournal[] = [];
    await act(async () => root.render(<GetJournal onOpen={async (j) => void opened.push(j)} />));
    expect(calls).toEqual(["journals"]);
    expect(text()).not.toContain("Which pod");
    const opens = [...document.querySelectorAll("button")].filter((b) => b.textContent === "Open");
    await act(async () => opens[0].click());
    await act(async () => opens[1].click());
    expect(asked).toEqual([]);
    expect(opened).toEqual(podJournals);
  });

  it("shows the count under a journal while it is brought here", async () => {
    podJournals = [{ id: "j_2", name: "Work", here: false, local: false }];
    let finish = () => {};
    await act(async () => root.render(<GetJournal onOpen={() => new Promise<void>((done) => (finish = done))} />));
    await click("Open");
    await act(async () => heardWork!({ j_2: "bringing it here… 120 of 435 files" }));
    expect(text()).toContain("bringing it here… 120 of 435 files");
    await act(async () => finish());
  });

  it("offers no pod at its own address on the welcome: that is settings' (2026-12-01)", async () => {
    device = null;
    await act(async () => root.render(<GetJournal onOpen={async () => {}} />));
    expect(button("A pod at its own address…")).toBeUndefined();
    expect(document.querySelector('input[placeholder="https://pod.example.ts.net"]')).toBeNull();
    expect(text()).toContain("Your pod's name and its password:");
  });

  it("takes a pod in use on another device by its name and password, typed, and says why when it doesn't open", async () => {
    device = null;
    podJournals = [{ id: "j_2", name: "Work", here: false, local: false }];
    await act(async () => root.render(<GetJournal onOpen={async () => {}} />));
    const set = async (selector: string, value: string) => {
      const field = document.querySelector<HTMLInputElement>(selector)!;
      await act(async () => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(field, value);
        field.dispatchEvent(new Event("input", { bubbles: true }));
      });
    };
    expect(button("Open")!.disabled).toBe(true);
    await set('input[name="pod"]', "Maple-Harbor");
    // Filed as the join said to save it, so a password manager offers it.
    expect(document.querySelector<HTMLInputElement>('input[autocomplete="username"]')!.value).toBe("todayd: maple-harbor");
    await set('input[autocomplete="current-password"]', "wrong");
    await click("Open");
    expect(text()).toContain("That isn't the pod's password");
    expect(text()).not.toContain("Work");
    await set('input[autocomplete="current-password"]', "4kTpXvRbNqWsYdH");
    await click("Open");
    expect(calls).toEqual(["enter Maple-Harbor wrong", "enter Maple-Harbor 4kTpXvRbNqWsYdH", "journals"]);
    expect(text()).toContain("Work");
  });

  it("takes a private pod on the phone by scanning its code, then lists its journals; not off the phone", async () => {
    device = null;
    podJournals = [{ id: "j_2", name: "Work", here: false, local: false }];
    await act(async () => root.render(<GetJournal onOpen={async () => {}} />));
    expect(button("Scan your pod's code")).toBeUndefined();

    act(() => root.unmount());
    root = createRoot(document.body.appendChild(document.createElement("div")));
    phone = true;
    await act(async () => root.render(<GetJournal onOpen={async () => {}} />));
    // On a phone the scan comes first, as a button, the typed name and password after it.
    const scan = button("Scan your pod's code")!;
    expect(scan.className).toContain("bg-");
    expect(text().indexOf("Scan your pod's code")).toBeLessThan(text().indexOf("Or type your pod's name and its password:"));
    await click("Scan your pod's code");
    expect(calls).toEqual(["scan", "take todayd-code:…", "journals"]);
    expect(text()).toContain("Work");
  });
});
