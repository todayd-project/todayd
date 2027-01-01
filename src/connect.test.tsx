// @vitest-environment jsdom
//
// One pod per device, its journals ticked (Settings.tsx; pods-and-journals
// PJ-1, PJ-8 and PJ-9). The Pod section shows this device's pod once:
// "none" with A pod at its own address… (an address and a code), or its name.
// Under it the pod's journals, in view, ticked when kept here and the open
// one marked: a tick brings one here, an untick deletes its folder once the
// pod has all of it, with a spinner and words while it works and why in red
// when it can't. Then Manage pod, a fold: Add a device… (a private pod's QR
// code) and Switch pod…, which unticks every journal of the old pod
// first, asked once (Disconnect… the same, with none after), one panel open at
// a time. The journal says nothing of a sync that is fine (whether it is on
// the pod or this computer only is said at the Journal heading's end, in Settings): a
// Sync row shows only its trouble (a press syncs now), under it only what
// went wrong; the journal's actions are a line of buttons after its rows
// (Rename…, Put on the pod or Make a local copy…, Remove…).

import { act, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DevicePod, KnownJournal, PodJournal, PodStatus, PrivatePodStatus } from "./api";

const calls: string[] = [];
let refusal: { kind: string; message: string } | null;
let asked: string[];
let answer: boolean;
let podJournals: PodJournal[];
/** This device's journals, for a ticked one's trouble with its sync. */
let known: KnownJournal[];
/** Whether the code Add a device… shows is a private pod's. */
let privatePod: boolean;
/** This device's private pod as settings' password row is told: null with none described. */
let privateStatus: PrivatePodStatus | null;
let work: Record<string, string>;
/** Paths whose untick the pod refuses, with why. */
let untickRefused: Record<string, string>;
let neverSync: string[];
let movedTo: string | null;
let leftover: { folders: string[]; bytes: number };

const local: PodStatus = {
  connected: false,
  address: "",
  name: "",
  device: "",
  insecure: false,
  live: false,
  online: false,
  last: null,
  reached: null,
  secrets_replaced: [],
  refused: false,
};
const on = (address: string): PodStatus => ({
  ...local,
  connected: true,
  address,
  name: address.replace(/^https?:\/\//, ""),
  device: "desk",
  live: true,
  online: true,
  last: { time: "2026-11-20 10:00", sent: [], received: [], merged: [], removed: [], removed_on_pod: [], overwritten: [], held: [], backup: null, error: null } as never,
  reached: "2026-11-20 10:00",
});
const home: DevicePod = { address: "https://home.example.net", name: "home.example.net", device: "desk", private: false, insecure: false, journals: 1 };

let phone = false;
vi.mock("./device", () => ({
  get isPhone() {
    return phone;
  },
}));
vi.mock("./dialog", () => ({
  ask: (question: { title: string; message: string }) => {
    asked.push(`${question.title} ${question.message}`);
    return Promise.resolve(answer);
  },
  useUnsaved: () => {},
  Modal: ({ children }: { children: React.ReactNode }) => children,
}));
/** The preference that runs jobs with the app closed, as Rust keeps it. */
let wakeClosed = true;
/** How full the pod is, as Rust says it; none for a pod with no limit. */
let podRoom: import("./api").PodRoom | null = null;

vi.mock("./api", () => ({
  api: {
    getPrefs: () => Promise.resolve({ wake_closed: wakeClosed }),
    setPref: (key: string, value: boolean) => {
      calls.push(`pref ${key} ${value}`);
      wakeClosed = value;
      return Promise.resolve({ wake_closed: wakeClosed });
    },
    deviceName: () => Promise.resolve("desk"),
    // How full the pod is: nothing said unless a test sets it.
    podRoom: () => Promise.resolve(podRoom),
    podPair: (address: string, code: string, device: string) => {
      calls.push(`pair ${address} ${code} ${device}`);
      if (refusal) return Promise.reject(refusal);
      return Promise.resolve({ ...home, address, name: address.replace(/^https?:\/\//, ""), journals: 0 });
    },
    // The device's pod as Rust has it, asked again after a tick or an untick.
    podDevice: () => Promise.resolve(home),
    privatePodEnter: (name: string) => {
      calls.push(`enter ${name}`);
      return Promise.resolve();
    },
    report: () => Promise.resolve("Todayd 0.1.0 (linux x86_64)\nPod: amber-otter"),
    podJournals: () => Promise.resolve(podJournals.map((j) => ({ ...j }))),
    knownJournals: () => Promise.resolve(known),
    podWork: () => Promise.resolve(work),
    podJournalSize: () => Promise.resolve({ files: 435, bytes: 69_000_000 }),
    podTick: (id: string) => {
      calls.push(`tick ${id}`);
      podJournals = podJournals.map((j) => (j.id === id ? { ...j, ticked: true, local: true, path: `/j/${j.name}` } : j));
      return Promise.resolve();
    },
    podUntick: (path: string, leftovers?: string) => {
      calls.push(`untick ${path}${leftovers ? ` ${leftovers}` : ""}`);
      const refused = untickRefused[path];
      if (refused && !(leftovers && refused.startsWith("17 files"))) return Promise.reject({ kind: refused.startsWith("17 files") ? "not_on_pod" : "offline", message: refused });
      podJournals = podJournals.map((j) => (j.path === path ? { ...j, ticked: false, local: false, path: null } : j));
      return Promise.resolve({ open: path === "/j/My Journal", moved_to: leftovers === "move" ? "/j/test-journal (not on the pod)" : null });
    },
    podNeverSync: () => Promise.resolve(neverSync),
    podShowFolder: (path: string) => {
      calls.push(`show ${path}`);
      return Promise.resolve();
    },
    podLocalCopy: (path: string) => {
      calls.push(`copy ${path}`);
      return Promise.resolve({ path: `${path} - copy`, name: "My Journal - copy" });
    },
    podLoadFile: () => {
      calls.push("load from a file");
      return Promise.resolve(true);
    },
    privatePodNewPassword: () => Promise.resolve("4kTpXvRbNqWsYdH"),
    privatePodCheckCode: () => Promise.resolve(true),
    privatePodJoin: (code: string) => {
      calls.push(`join ${code}`);
      return Promise.resolve({ pod: "amber-otter", address: "https://amber-otter.todayd.app", opened: true, why: null });
    },
    leftoverFolders: () => Promise.resolve(leftover),
    deleteLeftoverFolders: () => {
      calls.push("delete leftovers");
      const n = leftover.folders.length;
      leftover = { folders: [], bytes: 0 };
      return Promise.resolve(n);
    },
    podLeave: () => {
      calls.push("leave");
      privateStatus = null;
      return Promise.resolve();
    },
    podConnect: (pair?: { address: string; code: string; device: string }) => {
      calls.push(`connect ${JSON.stringify(pair ?? null)}`);
      if (refusal) return Promise.reject(refusal);
      return Promise.resolve({ ...on(pair?.address ?? home.address), moved_to: movedTo });
    },
    podSync: () => {
      calls.push("sync");
      return Promise.resolve({ ...on("https://home.example.net"), last: { ...on("").last!, time: "2026-11-20 10:05" } });
    },
    privatePodStatus: () => Promise.resolve(privateStatus),
    privatePodHasPassword: () => Promise.resolve(false),
    podDeviceCode: () => {
      calls.push("code");
      const svg = "<svg><text>the code</text></svg>";
      return Promise.resolve(privatePod ? { svg, private: true, address: "https://test.pods.todayd.example", code: null, minutes: null } : { svg, private: false, address: home.address, code: "K7QM-4TXP", minutes: 10 });
    },
    storageStatus: () => Promise.reject({ kind: "offline", message: "away" }),
  },
  isApiError: (e: unknown) => typeof e === "object" && e !== null && "message" in e,
  onPodSynced: () => Promise.resolve(() => {}),
  onPodWork: () => Promise.resolve(() => {}),
}));
const { DevicePodSection, JournalSync, LeftoverFolders, RenameField, CopyReport } = await import("./Settings");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;

const onSync = <T,>(run: () => Promise<T>) => {
  calls.push("saved first");
  return run();
};

let closed: number;

/** The Pod section: it holds the device's pod and takes each change back. */
function PodHolder({ first, invite }: { first: DevicePod | null; invite?: number }) {
  const [held, setHeld] = useState(first);
  return <DevicePodSection device={held} open="/j/My Journal" onDevice={setHeld} onSync={onSync} onJournalClosed={() => void closed++} onOpen={(path) => void calls.push(`open ${path}`)} invite={invite} />;
}

/** The journal's Sync row: it holds the status; syncs pass through (`onSync`). */
function SyncHolder({ first, device }: { first: PodStatus; device: DevicePod | null }) {
  const [held, setHeld] = useState(first);
  return <JournalSync status={held} device={device} root="/j/My Journal" name="My Journal" onStatus={setHeld} onSync={onSync} onOpen={(path) => void calls.push(`open ${path}`)} />;
}

async function render(node: React.ReactNode) {
  await act(async () => root.render(node));
}

/** The page's text, a no-break space read as a space. */
const text = () => (document.body.textContent ?? "").replace(/ /g, " ");
const button = (label: string) => [...document.querySelectorAll("button")].find((b) => b.textContent === label);

async function click(label: string) {
  const found = button(label);
  if (!found) throw new Error(`No button ${label} in: ${text()}`);
  await act(async () => found.click());
}

async function type(placeholder: string, value: string) {
  const input = document.querySelector<HTMLInputElement>(`input[placeholder="${placeholder}"]`)!;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

beforeEach(() => {
  phone = false;
  const host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  calls.length = 0;
  asked = [];
  answer = true;
  refusal = null;
  closed = 0;
  work = {};
  untickRefused = {};
  neverSync = [];
  movedTo = null;
  leftover = { folders: [], bytes: 0 };
  podJournals = [];
  known = [];
  privatePod = false;
  privateStatus = null;
});

const mine: PodJournal = { id: "j_1", name: "My Journal", here: true, local: true, ticked: true, path: "/j/My Journal" };
const test: PodJournal = { id: "j_2", name: "test-journal", here: false, local: true, ticked: true, path: "/j/test-journal" };
const work_: PodJournal = { id: "j_3", name: "Work", here: false, local: false, ticked: false, path: null };
const box = (id: string) => document.querySelector<HTMLInputElement>(`[data-journal-id="${id}"] input[type=checkbox]`);
async function toggle(id: string) {
  await act(async () => box(id)!.click());
}
/** The private pod's QR code, when shown (the fold's arrow is an svg too). */
const code = () => document.querySelector(".bg-white svg");
/** Opens (or shuts) Manage pod, the fold a phone has Add a device… and Switch pod… in; on a computer they are in the open, and this does nothing. */
async function manage() {
  await act(async () => document.querySelector<HTMLButtonElement>('[data-fold="manage-pod"] > button')?.click());
}

afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

describe("the device's pod", () => {
  it("has no switch for a private pod's jobs running with the app closed: they always do", async () => {
    await render(<PodHolder first={{ ...home, address: "https://test.pods.todayd.example", name: "test", private: true }} />);
    await manage();
    expect(text()).not.toContain("with the app closed");
  });

  it("is none at first, and connects to one by its address and a code, showing a refusal in the form", async () => {
    await render(<PodHolder first={null} />);
    expect(text()).toContain("none");
    await click("A pod at its own address…");
    await type("https://pod.example.ts.net", "https://work.tail.ts.net");
    await type("K7QM-4TXP", "AAAA-BBBB");
    refusal = { kind: "bad_code", message: "That code is wrong or used" };
    await click("Connect");
    expect(text()).toContain("That code is wrong or used");
    refusal = null;
    await click("Connect");
    expect(calls.at(-1)).toBe("pair https://work.tail.ts.net AAAA-BBBB desk");
    expect(text()).toContain("work.tail.ts.net");
    expect(button("A pod at its own address…")).toBeUndefined();
    expect(button("Add a device…")).toBeDefined();
  });

  it("goes on to a private pod's password when one is taken and not joined yet, and gives it up on Cancel", async () => {
    privateStatus = { pod: "nitro-pod", address: "https://nitro-pod.pods.todayd.example", password: false, key: false, generation: 0, refused: false };
    await render(<PodHolder first={null} />);
    // The section is about that pod, not "none", and its password is what is left of joining it.
    expect(text()).toContain("nitro-podnot joined yet");
    expect(text()).not.toContain("none");
    expect(button("A pod at its own address…")).toBeUndefined();
    expect(button("Make a password…")).toBeDefined();
    await click("Cancel");
    expect(calls).toEqual(["leave"]);
    expect(text()).toContain("none");
    expect(button("A pod at its own address…")).toBeDefined();
    expect(button("Make a password…")).toBeUndefined();
  });

  it("joins with an invitation on a device with none, and keeps the pod's name in view once it is the device's", async () => {
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: () => Promise.resolve() } });
    await render(<PodHolder first={null} />);
    expect(button("A pod at its own address…")).toBeDefined();
    await click("Join with an invitation…");
    // One form at a time: the other ways in step aside.
    expect(button("A pod at its own address…")).toBeUndefined();
    await type("XXXX-XXXX-XXXX", "ABCD-EFGH-JKLM");
    await click("Next");
    await click("Continue");
    await click("Use it");
    await click("I saved it");
    await act(async () => {
      const field = document.querySelector<HTMLInputElement>('input[autocomplete="current-password"]')!;
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(field, "4kTpXvRbNqWsYdH");
      field.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await click("Make my pod");
    expect(calls).toEqual(["join ABCD-EFGH-JKLM"]);
    // The device's pod now (asked again), with what was made above its journals.
    expect(text()).toContain("home.example.net");
    expect(text()).toContain("Your pod is amber-otter.");
  });

  it("opens the join's form when asked from outside (the Journal menu's line), on a device with no pod only", async () => {
    await render(<PodHolder first={null} />);
    expect(document.querySelector('input[name="invitation"]')).toBeNull();
    await render(<PodHolder first={null} invite={1} />);
    expect(document.querySelector('input[name="invitation"]')).not.toBeNull();
    expect(button("A pod at its own address…")).toBeUndefined();
  });

  it("takes a pod in use on another device by its name and password, typed, from settings too", async () => {
    await render(<PodHolder first={null} />);
    await click("I have a pod…");
    expect(button("A pod at its own address…")).toBeUndefined();
    const set = async (selector: string, value: string) => {
      const field = document.querySelector<HTMLInputElement>(selector)!;
      await act(async () => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(field, value);
        field.dispatchEvent(new Event("input", { bubbles: true }));
      });
    };
    await set('input[name="pod"]', "amber-otter");
    await set('input[autocomplete="current-password"]', "4kTpXvRbNqWsYdH");
    await click("Open");
    expect(calls).toEqual(["enter amber-otter"]);
    // The device's pod now.
    expect(text()).toContain("home.example.net");
  });

  it("loads a pod from a file in Connect's form on a computer with none", async () => {
    await render(<PodHolder first={null} />);
    await click("A pod at its own address…");
    await click("Load from a file…");
    expect(calls).toEqual(["load from a file"]);
    expect(text()).toContain("home.example.net");
    expect(document.querySelector('input[placeholder="https://pod.example.ts.net"]')).toBeNull();
  });

  it("loads another pod from a file after unticking this one's journals", async () => {
    podJournals = [test];
    await render(<PodHolder first={home} />);
    await manage();
    await click("Switch pod…");
    await click("Load from a file…");
    expect(calls).toEqual(["saved first", "untick /j/test-journal", "leave", "load from a file"]);
  });

  it("lists the pod's journals, ticked when kept here, and ticks one to bring it here", async () => {
    podJournals = [mine, work_];
    await render(<PodHolder first={home} />);
    // In view at once, the open one marked.
    expect(document.querySelector('[data-journal-id="j_1"]')?.textContent).toBe("My Journalin use");
    expect(document.querySelector('[data-journal-id="j_3"]')?.textContent).toBe("Work");
    expect(box("j_1")!.checked).toBe(true);
    expect(box("j_3")!.checked).toBe(false);
    // Asked first, with how much it is; a No brings nothing.
    answer = false;
    await toggle("j_3");
    expect(asked).toEqual([expect.stringMatching(/^Bring Work to this computer\? 435 files, 69 MB\. Its text comes first/)]);
    expect(calls).toEqual([]);
    expect(box("j_3")!.checked).toBe(false);
    answer = true;
    await toggle("j_3");
    expect(calls).toEqual(["tick j_3"]);
    expect(box("j_3")!.checked).toBe(true);
  });

  it("opens a journal of the pod's that is here, from its row; not the open one, nor one not here", async () => {
    podJournals = [mine, test, work_];
    await render(<PodHolder first={home} />);
    const open = (id: string) => [...document.querySelectorAll<HTMLButtonElement>(`[data-journal-id="${id}"] button`)].find((b) => b.textContent === "Open");
    expect(open("j_1")).toBeUndefined();
    expect(open("j_3")).toBeUndefined();
    await act(async () => open("j_2")!.click());
    expect(calls).toEqual(["open /j/test-journal"]);
    // Opening isn't unticking.
    expect(box("j_2")!.checked).toBe(true);
  });

  it("says nothing of its room for a pod with no limit", async () => {
    podJournals = [mine];
    await render(<PodHolder first={home} />);
    expect(document.querySelector('[data-journal-id="j_1"]')).not.toBeNull();
    expect(document.querySelector("[data-pod-room]")).toBeNull();
  });

  it("says how full the pod is under its journals", async () => {
    podJournals = [mine];
    podRoom = { used: 4.6 * 2 ** 30, room: 5 * 2 ** 30, percent: 92, words: "4.6 GB of 5 GB", level: "nearly" };
    try {
      await render(<PodHolder first={home} />);
      const row = document.querySelector("[data-pod-room]")!;
      expect(row.getAttribute("data-pod-room")).toBe("nearly");
      expect(row.textContent).toContain("Storage4.6 GB of 5 GB · 92%");
      // Last on the page, after the pod's buttons.
      expect(document.querySelector("[data-manage-pod]")!.compareDocumentPosition(row) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    } finally {
      podRoom = null;
    }
  });

  it("unticks a journal through a save of the open day, and the app leaves it when it was the open one", async () => {
    podJournals = [mine, test];
    await render(<PodHolder first={home} />);
    answer = false;
    await toggle("j_2");
    expect(asked).toEqual([expect.stringContaining("Remove test-journal from this computer? Its folder here is deleted once the pod has all of it")]);
    expect(calls).toEqual([]);
    answer = true;
    await toggle("j_2");
    expect(calls).toEqual(["saved first", "untick /j/test-journal"]);
    expect(closed).toBe(0);
    await toggle("j_1");
    expect(calls.at(-1)).toBe("untick /j/My Journal");
    expect(closed).toBe(1);
  });

  it("keeps the tick when the pod hasn't all of it, and offers to move the files out, delete them, or show them", async () => {
    podJournals = [test];
    const said = "17 files here aren't on the pod: only days, notes, attachments and the app's own files sync";
    untickRefused["/j/test-journal"] = said;
    await render(<PodHolder first={home} />);
    await toggle("j_2");
    expect(box("j_2")!.checked).toBe(true);
    expect(document.querySelector("[data-leftovers]")?.textContent).toContain(said);
    // Cancel puts the question away and keeps the tick.
    await click("Cancel");
    expect(document.querySelector("[data-leftovers]")).toBeNull();
    expect(box("j_2")!.checked).toBe(true);
    await toggle("j_2");
    await click("Show them…");
    expect(calls.at(-1)).toBe("show /j/test-journal");

    // Deleting asks first; a No changes nothing.
    answer = false;
    await click("Delete them too");
    expect(asked.at(-1)).toEqual(expect.stringContaining("deleted with the folder, for good"));
    expect(calls.filter((c) => c.includes("delete"))).toEqual([]);

    await click("Move them out and remove");
    expect(calls.at(-1)).toBe("untick /j/test-journal move");
    expect(box("j_2")!.checked).toBe(false);
    expect(text()).toContain("The files the pod hadn't got are in /j/test-journal (not on the pod).");
  });

  it("deletes the files the pod hasn't got with the folder, once asked", async () => {
    podJournals = [test];
    untickRefused["/j/test-journal"] = "17 files here aren't on the pod: only days, notes, attachments and the app's own files sync";
    await render(<PodHolder first={home} />);
    await toggle("j_2");
    await click("Delete them too");
    expect(calls.at(-1)).toBe("untick /j/test-journal delete");
    expect(box("j_2")!.checked).toBe(false);
  });

  it("shows a spinner and its words in place of the tick while it works", async () => {
    podJournals = [mine, work_];
    work = { j_3: "bringing it here…" };
    await render(<PodHolder first={home} />);
    expect(box("j_3")).toBeNull();
    expect(document.querySelector('[data-journal-id="j_3"]')?.textContent).toContain("bringing it here…");
    expect(box("j_1")).not.toBeNull();
  });

  it("uses another pod after unticking every journal of this one, asked once, the open one last", async () => {
    podJournals = [mine, test];
    await render(<PodHolder first={home} />);
    await manage();
    await click("Switch pod…");
    await type("https://pod.example.ts.net", "https://new.tail.ts.net");
    await type("K7QM-4TXP", "CCCC-DDDD");
    answer = false;
    await click("Switch");
    expect(asked).toEqual([
      expect.stringContaining("My Journal and test-journal leave this computer and stay on the pod. To keep them here or move them to another pod, cancel and use Journal → Make a local copy… first."),
    ]);
    expect(calls).toEqual([]);
    answer = true;
    await click("Switch");
    expect(calls).toEqual(["saved first", "untick /j/test-journal", "saved first", "untick /j/My Journal", "pair https://new.tail.ts.net CCCC-DDDD desk"]);
    expect(closed).toBe(1);
    expect(text()).toContain("new.tail.ts.net");
  });

  it("doesn't switch when a journal can't leave, and says why on its row", async () => {
    podJournals = [test];
    untickRefused["/j/test-journal"] = "Its last changes couldn't be sent: offline. Nothing was deleted";
    await render(<PodHolder first={home} />);
    await manage();
    await click("Switch pod…");
    await type("https://pod.example.ts.net", "https://new.tail.ts.net");
    await type("K7QM-4TXP", "CCCC-DDDD");
    await click("Switch");
    expect(calls).not.toContain("pair https://new.tail.ts.net CCCC-DDDD desk");
    expect(text()).toContain("Its last changes couldn't be sent");
    expect(text()).toContain("home.example.net");
  });

  it("leaves the pod for none after unticking its journals", async () => {
    podJournals = [test];
    await render(<PodHolder first={home} />);
    await manage();
    await click("Switch pod…");
    await click("Disconnect…");
    expect(calls).toEqual(["saved first", "untick /j/test-journal", "leave"]);
    expect(text()).toContain("none");
    expect(button("A pod at its own address…")).toBeDefined();
  });

  it("tells the app its open journal is gone only once the pod is left, and says what it came to", async () => {
    podJournals = [mine];
    const said: unknown[] = [];
    const section = (key: string) => (
      <DevicePodSection key={key} device={home} open="/j/My Journal" onDevice={() => {}} onSync={onSync} onOpen={() => {}} onJournalClosed={() => void calls.push("closed")} onOutcome={(o) => void (o && said.push(o))} />
    );
    await render(section("a"));
    await manage();
    await click("Switch pod…");
    await click("Disconnect…");
    expect(calls).toEqual(["saved first", "untick /j/My Journal", "leave", "closed"]);
    expect(said).toEqual([{ text: "Disconnected from home.example.net. Its journals are still on the pod.", bad: false }]);

    calls.length = 0;
    said.length = 0;
    podJournals = [test];
    untickRefused["/j/test-journal"] = "Its last changes couldn't be sent: offline. Nothing was deleted";
    await render(section("b"));
    await manage();
    await click("Switch pod…");
    await click("Disconnect…");
    expect(calls).not.toContain("leave");
    expect(said).toEqual([{ text: expect.stringMatching(/^Not disconnected\. test-journal is still on this computer: Its last changes/), bad: true }]);
  });

  it("gives a code to scan for any pod: an ordinary pod's with its pairing code to type, a private pod's with its warning", async () => {
    await render(<PodHolder key="home" first={home} />);
    await manage();
    await click("Add a device…");
    expect(code()?.textContent).toBe("the code");
    expect(text()).toContain("K7QM-4TXP");
    expect(text()).toContain("https://home.example.net");
    expect(text()).toContain("Good for 10 minutes, once.");
    expect(text()).not.toContain("holds the password");

    privatePod = true;

    await render(<PodHolder key="private" first={{ ...home, address: "https://test.pods.todayd.example", name: "test", private: true }} />);
    expect(text()).toContain("test");
    await manage();
    await click("Add a device…");
    expect(calls).toEqual(["code", "code"]);
    expect(text()).toContain("The code holds the password");
    expect(code()?.textContent).toBe("the code");
    await click("Done");
    expect(code()).toBeNull();
  });

  it("offers a hosted pod's person no other pod by an address and a code: only to disconnect", async () => {
    await render(<PodHolder first={{ ...home, address: "https://amber-otter.todayd.app", name: "amber-otter", private: true, hosted: true }} />);
    // On a computer in the open, with no fold to open first.
    expect(document.querySelector('[data-fold="manage-pod"]')).toBeNull();
    expect(button("Switch pod…")).toBeUndefined();
    expect(button("Disconnect…")).toBeDefined();
    expect(button("Add a device…")).toBeDefined();
    // The camera is a phone's.
    expect(button("Scan a code")).toBeUndefined();
  });

  it("keeps a phone's camera for a hosted pod's code, scanned again when the pod has a new image", async () => {
    phone = true;
    await render(<PodHolder first={{ ...home, address: "https://amber-otter.todayd.app", name: "amber-otter", private: true, hosted: true }} />);
    // No password control is there for a hosted pod, so the folded row doesn't name one.
    expect(document.querySelector('[data-fold="manage-pod"] > button')!.textContent).toBe("Manage podAdd a device");
    await manage();
    expect(button("Scan a code")).toBeDefined();
    expect(button("Switch pod…")).toBeUndefined();
  });

  it("keeps Add a device… and Switch pod… in a fold on a phone, with one panel open at a time", async () => {
    phone = true;
    await render(<PodHolder first={{ ...home, address: "https://test.pods.todayd.example", name: "test", private: true }} />);
    const fold = () => document.querySelector('[data-fold="manage-pod"] > button')!;
    expect(fold().getAttribute("aria-expanded")).toBe("false");
    expect(fold().textContent).toBe("Manage podAdd a device · Password");
    await manage();
    expect(fold().getAttribute("aria-expanded")).toBe("true");
    // Open, the row's words go: the buttons under it say them.
    expect(fold().textContent).toBe("Manage pod");
    await click("Add a device…");
    expect(code()?.textContent).toBe("the code");
    // The form takes the code's place, and the code the form's.
    await click("Switch pod…");
    expect(code()).toBeNull();
    expect(document.querySelector('input[placeholder="K7QM-4TXP"]')).not.toBeNull();
    await click("Add a device…");
    expect(document.querySelector('input[placeholder="K7QM-4TXP"]')).toBeNull();
    expect(code()?.textContent).toBe("the code");
  });

  it("says a ticked journal's trouble with its sync, and nothing while it is in step", async () => {
    podJournals = [mine, test];
    const at = (path: string, sync: KnownJournal["sync"]): KnownJournal => ({ path, name: path.slice(3), open: false, found: true, pod: home.address, sync, reached: null });
    known = [at("/j/My Journal", "in_step"), at("/j/test-journal", "offline")];
    await render(<PodHolder first={home} />);
    expect(document.querySelector('[data-journal-id="j_1"]')?.textContent).toBe("My Journalin use");
    expect(document.querySelector('[data-journal-id="j_2"]')?.textContent).toBe("test-journalofflineOpen");
  });

  it("says when its address is plain HTTP", async () => {
    await render(<PodHolder first={{ ...home, insecure: true }} />);
    expect(text()).toContain("plain HTTP");
  });
});

describe("the journal's sync and its actions", () => {
  it("puts a journal on the device's pod with one press, and says nothing of a sync that is fine", async () => {
    await render(<SyncHolder first={local} device={home} />);
    expect(text()).toBe("Put on the pod");
    await click("Put on the pod");
    expect(calls).toEqual(["saved first", "connect null"]);
    // In step: no Sync row, no time, no pod's name.
    expect(text()).toBe("Make a local copy…");
    expect(button("Make a local copy…")).toBeDefined();
  });

  it("opens the journal where Put on the pod moved its folder", async () => {
    movedTo = "/home/me/Journals/todayd-pod/Work";
    await render(<SyncHolder first={local} device={home} />);
    await click("Put on the pod");
    expect(calls).toEqual(["saved first", "connect null", "open /home/me/Journals/todayd-pod/Work"]);
  });

  it("offers nothing to press while the device has no pod", async () => {
    await render(<SyncHolder first={local} device={null} />);
    expect(text()).toBe("");
    expect(document.querySelector("button")).toBeNull();
  });

  it("has the journal's actions as one line of buttons after its rows", async () => {
    const pressed: string[] = [];
    const sync = (first: PodStatus) => (
      <JournalSync status={first} device={home} root="/j/My Journal" name="My Journal" onStatus={() => {}} onSync={onSync} onOpen={() => {}} onRename={() => void pressed.push("rename")} onRemove={() => void pressed.push("remove")} />
    );
    const line = () => [...document.querySelectorAll("button")].map((b) => b.textContent).filter((label) => !label!.includes("synced"));
    await render(sync(local));
    expect(line()).toEqual(["Rename…", "Put on the pod", "Remove from this computer…"]);
    await click("Rename…");
    await click("Remove from this computer…");
    expect(pressed).toEqual(["rename", "remove"]);
    act(() => root.unmount());
    root = createRoot(document.body.appendChild(document.createElement("div")));
    await render(sync(on("https://home.example.net")));
    expect(line()).toEqual(["Rename…", "Make a local copy…"]);
  });

  it("holds the journal's other actions while it is put on the pod", async () => {
    let finish = () => {};
    const slow = <T,>(_run: () => Promise<T>) => new Promise<T>((_, reject) => (finish = () => reject({ kind: "offline", message: "stopped" })));
    await render(<JournalSync status={local} device={home} root="/j/My Journal" name="My Journal" onStatus={() => {}} onSync={slow} onOpen={() => {}} onRename={() => {}} onRemove={() => {}} />);
    await click("Put on the pod");
    expect(button("Putting it on the pod…")!.disabled).toBe(true);
    expect(button("Rename…")!.disabled).toBe(true);
    expect(button("Remove from this computer…")!.disabled).toBe(true);
    await act(async () => finish());
    expect(button("Remove from this computer…")!.disabled).toBe(false);
  });

  it("says quietly which files never sync on a journal on the pod, with a way to see them", async () => {
    neverSync = ["daily/2026-10-12.md", "welcome.md"];
    await render(<SyncHolder first={on("https://home.example.net")} device={home} />);
    expect(text()).toContain("2 files here don't sync");
    await click("Show them");
    expect(calls).toEqual(["show /j/My Journal"]);
  });

  it("makes a local copy of a journal on the pod once asked, says where, and opens it", async () => {
    await render(<SyncHolder first={on("https://home.example.net")} device={home} />);
    expect(button("Keep on this computer only…")).toBeUndefined();
    answer = false;
    await click("Make a local copy…");
    expect(asked).toEqual([expect.stringContaining('Make a local copy of My Journal? A new journal on this computer only, "My Journal - copy"')]);
    expect(calls).toEqual([]);
    answer = true;
    await click("Make a local copy…");
    expect(calls).toEqual(["saved first", "copy /j/My Journal"]);
    expect(document.querySelector("[data-copied]")?.textContent).toContain("Made a copy: My Journal - copy, on this computer only.");
    await click("Open it");
    expect(calls.at(-1)).toBe("open /j/My Journal - copy");
  });

  it("syncs when its trouble is pressed, and the row goes once the sync is fine", async () => {
    const away = { ...on("https://home.example.net"), live: false, last: { ...on("").last!, error: "offline" }, reached: "2026-11-19 22:10" };
    await render(<SyncHolder first={away} device={home} />);
    await click("can't be reached, last synced 2026-11-19 22:10");
    expect(calls).toEqual(["saved first", "sync"]);
    expect(text()).not.toContain("Sync");
    expect(text()).not.toContain("can't be reached");
  });

  it("says under the row only what went wrong", async () => {
    await render(<SyncHolder key="fine" first={on("https://home.example.net")} device={home} />);
    expect(document.querySelector("li")).toBeNull();
    const status = {
      ...on("https://home.example.net"),
      last: { ...on("").last!, overwritten: ["settings.json"], backup: "/tmp/b", held: [{ path: "big.zip", reason: "too large" }] },
    };
    await render(<SyncHolder key="wrong" first={status} device={home} />);
    const lines = [...document.querySelectorAll("li")].map((li) => li.textContent);
    expect(lines).toEqual([
      "Changed here and on the pod, so the pod's copy was taken: settings.json. The copies from here are in /tmp/b.",
      "Not synced: big.zip. too large.",
    ]);
  });

  it("says when the pod can't be reached, or refused this device, and pairs again with a code", async () => {
    const away = { ...on("https://home.example.net"), last: { ...on("").last!, error: "offline" }, reached: "2026-11-19 22:10" };
    await render(<SyncHolder key="away" first={away} device={home} />);
    expect(text()).toContain("Synccan't be reached, last synced 2026-11-19 22:10");
    await render(<SyncHolder key="refused" first={{ ...on("https://home.example.net"), refused: true }} device={home} />);
    expect(text()).toContain("Syncits access was removed");
    await click("Enter a code…");
    await type("K7QM-4TXP", "EEEE-FFFF");
    await click("Connect");
    expect(calls).toEqual(["saved first", 'connect {"address":"https://home.example.net","code":"EEEE-FFFF","device":"desk"}']);
  });
});

describe("renaming the journal", () => {
  it("saves only on Save; typing alone, Esc or Cancel change nothing", async () => {
    const named: string[] = [];
    let closed = 0;
    await render(<RenameField name="My Journal" onName={(n) => void named.push(n)} onClose={() => void closed++} />);
    const input = () => document.querySelector<HTMLInputElement>("input")!;
    const typeIn = async (value: string) =>
      act(async () => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input(), value);
        input().dispatchEvent(new Event("input", { bubbles: true }));
      });
    expect(button("Save")!.disabled).toBe(true);
    await typeIn("Diary");
    expect(named).toEqual([]);
    await act(async () => input().dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
    await click("Cancel");
    expect(closed).toBe(2);
    expect(named).toEqual([]);
    await click("Save");
    expect(named).toEqual(["Diary"]);
    expect(closed).toBe(3);
  });
});

describe("folders no journal uses (a phone)", () => {
  it("says nothing when there are none", async () => {
    await render(<LeftoverFolders />);
    expect(document.querySelector("[data-leftover-folders]")).toBeNull();
  });

  it("names them with their size, and deletes them once asked", async () => {
    leftover = { folders: ["local/Old notes", "My Journal (not on the pod)"], bytes: 12_000_000 };
    await render(<LeftoverFolders />);
    expect(text()).toContain("2 folders no journal uses, 12 MB");
    answer = false;
    await click("Delete…");
    expect(asked).toEqual([expect.stringContaining("Delete 2 folders no journal uses? local/Old notes, My Journal (not on the pod). They are on this phone only")]);
    expect(calls).toEqual([]);
    answer = true;
    await click("Delete…");
    expect(calls).toEqual(["delete leftovers"]);
    expect(document.querySelector("[data-leftover-folders]")).toBeNull();
  });
});

describe("a problem to tell of", () => {
  it("copies a report made in Rust, and says what it holds before and what to do with it after", async () => {
    let copied = "";
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: (text: string) => ((copied = text), Promise.resolve()) } });
    await render(<CopyReport />);
    expect(text()).toContain("Nothing of your journal.");
    await click("Copy a report");
    expect(copied).toBe("Todayd 0.1.0 (linux x86_64)\nPod: amber-otter");
    expect(text()).toContain("Copied: paste it in a message to the person who invited you.");
  });
});
