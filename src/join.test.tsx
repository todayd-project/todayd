// @vitest-environment jsdom
//
// Join with an invitation… (PrivatePassword.tsx, `JoinForm`, `JoinedNote`;
// docs/epics/beta-accounts.md, ACCT-2, ACCT-3): the code, then a password
// made and saved in my manager under a name of its own and filled back from
// there, then the account is made. A code refused says why and keeps the
// password, so another code goes straight back to "Make my pod". What was
// made names the pod, to rename the manager's entry to; one that didn't open
// yet says why, and that it opens by itself.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Joined } from "./api";

const MADE = "4kTpXvRbNqWsYdH";
const calls: string[] = [];
/** What the next join is refused with, if anything. */
let refusal: { kind: string; message: string } | null;
/** What the next code's check answers: true good, false not checked, or refused. */
let check: boolean | { kind: string; message: string };

vi.mock("./device", () => ({ isPhone: false }));
vi.mock("./api", () => ({
  api: {
    privatePodNewPassword: () => Promise.resolve(MADE),
    privatePodCheckPassword: () => Promise.resolve([]),
    openLink: (url: string) => {
      calls.push(`link ${url}`);
      return Promise.resolve();
    },
    privatePodCheckCode: (code: string) => {
      calls.push(`check ${code}`);
      return typeof check === "boolean" ? Promise.resolve(check) : Promise.reject(check);
    },
    privatePodJoin: (code: string, password: string) => {
      calls.push(`join ${code} ${password}`);
      if (refusal) return Promise.reject(refusal);
      return Promise.resolve({ pod: "amber-otter", address: "https://amber-otter.todayd.app", opened: true, why: null });
    },
  },
  isApiError: (e: unknown) => typeof e === "object" && e !== null && "message" in e,
}));
const { JoinForm, JoinedNote, invitationShape } = await import("./PrivatePassword");
/** What the last Copy wrote. */
let clipboard = "";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let joined: Joined | null;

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

const input = (selector: string) => document.querySelector<HTMLInputElement>(selector)!;

beforeEach(() => {
  calls.length = 0;
  refusal = null;
  check = true;
  joined = null;
  clipboard = "";
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: (t: string) => Promise.resolve(void (clipboard = t)) } });
  document.body.innerHTML = "<div id=root></div>";
  root = createRoot(document.getElementById("root")!);
});

afterEach(() => act(async () => root.unmount()));

async function upToMake(code: string) {
  await act(async () => root.render(<JoinForm onCancel={() => {}} onJoined={(made) => void (joined = made)} />));
  expect(button("Next")!.disabled).toBe(true);
  await type(input('input[name="invitation"]'), code);
  await click("Next");
  // What the promise covers, once, before any password: two short points, the details folded under them.
  if (!text().includes("Make my pod")) {
    expect(text()).toContain("Before you make your pod");
    expect(document.querySelectorAll("li").length).toBe(2);
    expect(text()).toContain("can't reset it");
    expect(text()).not.toContain(MADE);
    expect(document.querySelector('[data-promise="details"]')).toBeNull();
    await click("The details");
    // In place, not a page: nothing opens, and the link goes once used.
    expect(calls.filter((c) => c.startsWith("link"))).toEqual([]);
    expect(document.querySelector('[data-promise="details"]')!.textContent).toContain("never leaves your devices");
    expect(button("The details")).toBeUndefined();
    await click("Continue");
  }
  // Past the code: the code as taken, then the password's steps under a heading of their own.
  expect(text()).toContain(`Invitation ${code}: ${check === true ? "good for one pod" : "checked when your pod is made"}`);
  expect(text()).toContain("Your pod's password");
  expect(text()).toContain(MADE);
  await click("Use it");
  // Filed under a name of its own: the pod has none yet.
  expect(input('input[autocomplete="username"]').value).toBe("todayd: new pod");
  expect(text()).toContain("There is no reset");
  await click("I saved it");
  expect(button("Make my pod")!.disabled).toBe(true);
  await type(input('input[autocomplete="current-password"]'), MADE);
}

describe("the invitation code as typed", () => {
  it("is shaped as it was sent: upper case, the dash coming with each fourth character, however typed or pasted", () => {
    // Typed a character at a time: the dash is there as the fourth and the eighth land, with nothing to type for it.
    let field = "";
    const seen: string[] = [];
    for (const key of "3ktpxvrb9qws") seen.push((field = invitationShape(field + key, field)));
    expect(seen).toEqual(["3", "3K", "3KT", "3KTP-", "3KTP-X", "3KTP-XV", "3KTP-XVR", "3KTP-XVRB-", "3KTP-XVRB-9", "3KTP-XVRB-9Q", "3KTP-XVRB-9QW", "3KTP-XVRB-9QWS"]);
    // Deleting takes the dash out, and the next key puts it back before itself.
    expect(invitationShape("3KTP", "3KTP-")).toBe("3KTP");
    expect(invitationShape("3KT", "3KTP")).toBe("3KT");
    expect(invitationShape("3KTPX", "3KTP")).toBe("3KTP-X");
    // Typed with its dashes, or pasted whole, any way.
    expect(invitationShape("3KTP-", "3KTP-")).toBe("3KTP");
    expect(invitationShape("3KTP-XVRB-9QWS")).toBe("3KTP-XVRB-9QWS");
    expect(invitationShape(" 3ktp xvrb–9qws ")).toBe("3KTP-XVRB-9QWS");
    // Too long is kept as typed, for the service to refuse.
    expect(invitationShape("3KTP-XVRB-9QWSX")).toBe("3KTPXVRB9QWSX");
  });
});

describe("join with an invitation", () => {
  it("takes the code, then a password saved and filled back, then makes the account", async () => {
    await upToMake("ABCD-EFGH-JKLM");
    await click("Make my pod");
    expect(calls).toEqual(["check ABCD-EFGH-JKLM", `join ABCD-EFGH-JKLM ${MADE}`]);
    expect(joined?.pod).toBe("amber-otter");
  });

  it("says a code that makes no pod at Next, before any password, and stays on the code", async () => {
    check = { kind: "private_pod", message: "That invitation code was used already: each makes one account. Ask for a new one" };
    await act(async () => root.render(<JoinForm onCancel={() => {}} onJoined={() => {}} />));
    await type(input('input[name="invitation"]'), "ABCD-EFGH-JKLM");
    await click("Next");
    expect(text()).toContain("used already");
    expect(text()).not.toContain(MADE);
    expect(input('input[name="invitation"]')).toBeTruthy();
    // Typing another clears it.
    await type(input('input[name="invitation"]'), "NPQR-STUV-WXYZ");
    expect(text()).not.toContain("used already");
  });

  it("goes on unchecked when the service can't check a code yet, and says it is checked at the end", async () => {
    check = false;
    await upToMake("ABCD-EFGH-JKLM");
    await click("Make my pod");
    expect(joined?.pod).toBe("amber-otter");
  });

  it("says why a code is refused, and another code goes back to Make my pod with the password kept", async () => {
    refusal = { kind: "private_pod", message: "That invitation code was used already: each makes one account. Ask for a new one" };
    await upToMake("ABCD-EFGH-JKLM");
    await click("Make my pod");
    expect(text()).toContain("used already");
    expect(joined).toBeNull();
    await click("Change");
    await type(input('input[name="invitation"]'), "NPQR-STUV-WXYZ");
    refusal = null;
    await click("Next");
    await click("Make my pod");
    expect(calls).toEqual(["check ABCD-EFGH-JKLM", `join ABCD-EFGH-JKLM ${MADE}`, "check NPQR-STUV-WXYZ", `join NPQR-STUV-WXYZ ${MADE}`]);
    expect(joined?.pod).toBe("amber-otter");
  });
});

describe("what a join made", () => {
  it("names the pod and the entry to rename", async () => {
    await act(async () => root.render(<JoinedNote joined={{ pod: "amber-otter", address: "https://amber-otter.todayd.app", opened: true, why: null }} />));
    expect(text()).toContain("Your pod is amber-otter.");
    expect(text()).toContain("Rename the entry todayd: new pod in your password manager to todayd: amber-otter");
    expect(text()).not.toContain("didn't open");
  });

  it("copies the pod's name and the manager's entry with a Copy beside each (2026-12-01)", async () => {
    await act(async () => root.render(<JoinedNote joined={{ pod: "amber-otter", address: "https://amber-otter.todayd.app", opened: true, why: null }} />));
    const copies = [...document.querySelectorAll("button")].filter((b) => b.textContent === "Copy");
    expect(copies.length).toBe(2);
    await act(async () => copies[0].click());
    expect(clipboard).toBe("amber-otter");
    await act(async () => copies[1].click());
    expect(clipboard).toBe("todayd: amber-otter");
    expect(text()).toContain("Copied");
  });

  it("says why it didn't open yet, and that it opens by itself", async () => {
    const why = "The service is full just now: your pod starts when there is room. Your journal is on this device, and syncs then";
    await act(async () => root.render(<JoinedNote joined={{ pod: "amber-otter", address: "https://amber-otter.todayd.app", opened: false, why }} />));
    expect(text()).toContain(`It didn't open yet: ${why}.`);
    expect(text()).toContain("opens by itself");
  });
  it("offers the journal open on this device only to the new pod, one click, and says why it didn't go", async () => {
    const made = { pod: "amber-otter", address: "https://amber-otter.todayd.app", opened: true, why: null };
    let fails = true;
    const putUp = {
      name: "My Journal",
      run: () => {
        calls.push("put up");
        return fails ? Promise.reject({ kind: "offline", message: "Could not reach the pod" }) : Promise.resolve();
      },
    };
    await act(async () => root.render(<JoinedNote joined={made} putUp={putUp} />));
    expect(text()).not.toContain("Journal menu");
    await click("Put My Journal on it");
    expect(text()).toContain("Could not reach the pod");
    fails = false;
    await click("Put My Journal on it");
    expect(calls).toEqual(["put up", "put up"]);
    expect(text()).not.toContain("Could not reach the pod");
  });
});
