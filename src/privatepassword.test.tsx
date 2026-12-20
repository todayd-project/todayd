// @vitest-environment jsdom
//
// My password for the private pod (PrivatePassword.tsx, PP-C4): made or my
// own, copied for my password manager, the clipboard cleared, and set only
// once it is filled back from the manager; typed on a new computer; quiet
// once set, with a small Replace… that warns of the other devices; a code
// for another device, shown at once, and scanned on the phone.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { PrivatePodStatus } from "./api";

const MADE = "4kTpXvRbNqWsYdH";
const CURRENT = "Gw7sPdY3nJfT6xM";
const calls: string[] = [];
let status: PrivatePodStatus | null;
let problems: string[];
let useAnswer: string | null;
/** The pod reached before a change over a key or a password; a string: not, with why. */
let reach: string | null;
/** What the next set is refused with, if anything: its kind and words. */
let setRefusal: { kind: string; message: string } | null;
/** What the phone's camera scans next; null: I backed out. */
let scan: string | null;
/** Why the next scanned code can't be taken here, said before anything changes. */
let checkRefusal: string | null;
/** Whether the pod says it has a password already, or why it couldn't say. */
let hasPassword: boolean;
let hasPasswordRefusal: string | null;
let phone: boolean;

vi.mock("./device", () => ({
  get isPhone() {
    return phone;
  },
}));

vi.mock("./api", () => ({
  api: {
    privatePodStatus: () => Promise.resolve(status),
    privatePodNewPassword: () => Promise.resolve(MADE),
    privatePodCheckPassword: (password: string) => {
      calls.push(`check ${password}`);
      return Promise.resolve(problems);
    },
    privatePodIsCurrent: (password: string) => Promise.resolve(password === CURRENT),
    privatePodReach: () => {
      calls.push("reach");
      return reach ? Promise.reject({ kind: "offline", message: reach }) : Promise.resolve();
    },
    privatePodSetPassword: (password: string, current?: string) => {
      calls.push(current ? `set ${password} over ${current}` : `set ${password}`);
      if (setRefusal) return Promise.reject(setRefusal);
      status = { ...status!, password: true, key: false };
      return Promise.resolve(2);
    },
    podDeviceCode: () => {
      calls.push("code");
      return Promise.resolve({ svg: "<svg>the code</svg>", private: true, address: "https://test.pods.todayd.example", code: null, minutes: null });
    },
    privatePodHasPassword: () => {
      if (hasPasswordRefusal) return Promise.reject({ kind: "offline", message: hasPasswordRefusal });
      return Promise.resolve(hasPassword);
    },
    podCheckCode: (code: string) => {
      calls.push(`check ${code}`);
      return checkRefusal ? Promise.reject({ kind: "invalid", message: checkRefusal }) : Promise.resolve({ name: "test", private: true, same: false, trusts: false });
    },
    privatePodScan: () => {
      calls.push("scan");
      return Promise.resolve(scan);
    },
    podTakeCode: (code: string) => {
      calls.push(`take ${code}`);
      if (useAnswer) return Promise.reject({ kind: "private_pod_password", message: useAnswer });
      status = { pod: "test", address: "https://test.pods.todayd.example", password: true, key: false, generation: 1, refused: false };
      return Promise.resolve();
    },
    privatePodUsePassword: (password: string) => {
      calls.push(`use ${password}`);
      if (useAnswer) return Promise.reject({ kind: "private_pod_password", message: useAnswer });
      status = { ...status!, password: true };
      return Promise.resolve();
    },
  },
  isApiError: (e: unknown) => typeof e === "object" && e !== null && "message" in e,
}));
const { ScanButton, DeviceCode, PrivatePassword } = await import("./PrivatePassword");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let clipboard: string;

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

const field = (autocomplete: string) => document.querySelector<HTMLInputElement>(`input[autocomplete="${autocomplete}"]`)!;

async function render() {
  await act(async () => root.render(<PrivatePassword />));
}

beforeEach(() => {
  calls.length = 0;
  status = { pod: "test", address: "https://test.pods.todayd.example", password: false, key: false, generation: 0, refused: false };
  problems = [];
  useAnswer = null;
  reach = null;
  setRefusal = null;
  scan = null;
  checkRefusal = null;
  hasPassword = false;
  hasPasswordRefusal = null;
  phone = false;
  clipboard = "";
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText: (value: string) => Promise.resolve(void (clipboard = value)) },
  });
  document.body.innerHTML = "<div id=root></div>";
  root = createRoot(document.getElementById("root")!);
});

afterEach(() => act(async () => root.unmount()));

describe("my password for the private pod", () => {
  it("is nothing without a private pod", async () => {
    status = null;
    await render();
    expect(text()).toBe("");
  });

  it("is set only once filled back from the password manager, the copy cleared first", async () => {
    await render();
    // A new pod: the one way in is to make its password.
    expect(text()).toContain("A new pod: make its password to join");
    expect(button("Enter its password…")).toBeUndefined();
    await click("Make a password…");
    expect(text()).toContain(MADE);
    // Filed under the pod's name, for the manager.
    expect(field("username").value).toBe("todayd: test");
    await click("Use it");
    expect(text()).toContain("Save it as todayd: test, best in a password manager");
    // What is copied is on the screen, beside Copy.
    expect(text()).toContain(MADE);
    await click("Copy");
    expect(clipboard).toBe(MADE);
    expect(button("Copied")).toBeDefined();
    await click("I saved it");
    expect(clipboard).toBe("");
    expect(button("Set it")!.disabled).toBe(true);
    await type(field("current-password"), "7wJnZmEPiQESyqx");
    expect(text()).toContain("That isn't the password");
    expect(button("Set it")!.disabled).toBe(true);
    await type(field("current-password"), MADE);
    await click("Set it");
    expect(calls).toEqual([`set ${MADE}`]);
    expect(text()).toContain("opens with your password now");
  });

  it("takes one of my own only when it passes the checks, and says why not", async () => {
    await render();
    await click("Make a password…");
    await click("Use one of my own");
    problems = ["It has 8 characters: at least 15 are needed"];
    await type(field("new-password"), "Short123");
    await click("Use it");
    expect(text()).toContain("It has 8 characters: at least 15 are needed.");
    expect(text()).not.toContain("Save it as");
    problems = [];
    await type(field("new-password"), "Gw7sPdY3nJfT6xM");
    await click("Use it");
    expect(calls).toEqual(["check Short123", "check Gw7sPdY3nJfT6xM"]);
    expect(text()).toContain("Save it as");
    // One of my own is dots until asked.
    expect(text()).not.toContain("Gw7sPdY3nJfT6xM");
    await click("Show");
    expect(text()).toContain("Gw7sPdY3nJfT6xM");
  });

  it("offers no Replace… for a hosted pod's password", async () => {
    status = { ...status!, password: true, generation: 1, hosted: true };
    await render();
    expect(text()).toBe("Passwordsaved as todayd: test");
    expect(button("Replace…")).toBeUndefined();
  });

  it("is quiet once set, and a replacement warns of the other devices", async () => {
    status = { ...status!, password: true, generation: 1 };
    await render();
    expect(text()).toBe("Passwordsaved as todayd: testReplace…");
    await click("Replace…");
    // The current password first, before the new one is saved over it.
    expect(text()).toContain("First, the current password");
    await type(field("current-password"), "not-it");
    await click("Next");
    expect(text()).toContain("That isn't the current password");
    await type(field("current-password"), CURRENT);
    await click("Next");
    // Not the current one again.
    await click("Use one of my own");
    await type(field("new-password"), CURRENT);
    await click("Use it");
    expect(text()).toContain("That's the current password: choose another.");
    expect(calls).toEqual(["reach"]);
    await click("Make one for me");
    await click("Use it");
    // Saved beside the old one, kept until it is done.
    expect(text()).toContain("Save it as a new entry, todayd: test (new), and keep the old one until this is done");
    expect(field("username").value).toBe("todayd: test (new)");
    await click("I saved it");
    expect(text()).toContain("Every other device will need the new password");
    await type(field("current-password"), MADE);
    await click("Replace");
    expect(calls).toEqual(["reach", `set ${MADE} over ${CURRENT}`]);
    expect(text()).toContain("The password is replaced (the pod's keyring 2)");
    expect(text()).toContain("Now delete the old entry todayd: test, and rename todayd: test (new) to it.");
  });

  it("offers to make one that keeps the key of before passwords", async () => {
    status = { ...status!, key: true };
    await render();
    expect(text()).toContain("Its journals stay as they are");
    expect(button("Enter its password…")).toBeUndefined();
  });

  it("asks the pod whether it has a password, and offers the one way that fits", async () => {
    hasPassword = true;
    await render();
    expect(text()).toContain("This pod has a password: enter it to join");
    expect(button("Enter its password…")).toBeDefined();
    expect(button("Make a password…")).toBeUndefined();

    // The pod can't say: why, and a way to ask again; neither way in is guessed.
    hasPasswordRefusal = "Could not reach the private pod's host";
    await act(async () => root.unmount());
    root = createRoot(document.getElementById("root")!);
    await render();
    expect(text()).toContain("couldn't be asked whether it has a password: Could not reach the private pod's host");
    expect(button("Enter its password…")).toBeUndefined();
    expect(button("Make a password…")).toBeUndefined();
    hasPasswordRefusal = null;
    await click("Try again");
    expect(button("Enter its password…")).toBeDefined();
  });

  it("shows what is typed only when asked", async () => {
    await render();
    await click("Make a password…");
    await click("Use one of my own");
    expect(field("new-password").type).toBe("password");
    await click("Show");
    expect(field("new-password").type).toBe("text");
    await click("Hide");
    expect(field("new-password").type).toBe("password");
  });

  it("is one button in a line of buttons once set, and its form takes the line under them", async () => {
    status = { ...status!, password: true, generation: 1 };
    await act(async () => root.render(<PrivatePassword compact />));
    expect(text()).toBe("Replace password…");
    await click("Replace password…");
    expect(text()).toContain("First, the current password");
    expect(text()).toContain("Saved as todayd: test.");
  });

  it("isn't begun when the pod can't be reached, and says nothing changed when it is refused", async () => {
    status = { ...status!, password: true, generation: 1 };
    reach = "The private pod is asleep";
    await render();
    await click("Replace…");
    expect(text()).toContain("The pod can't be reached now: try again when it can. (The private pod is asleep)");
    expect(field("current-password")).toBeNull();
    await click("Cancel");

    reach = null;
    setRefusal = { kind: "private_pod", message: "The password wasn't set: the pod is busy" };
    await click("Replace…");
    await type(field("current-password"), CURRENT);
    await click("Next");
    await click("Use it");
    await click("I saved it");
    await type(field("current-password"), MADE);
    await click("Replace");
    expect(text()).toContain("Nothing changed: the old password still opens the pod. Delete the new entry todayd: test (new), or try again.");
    // Not answered: it may have been taken, said as the core says it.
    setRefusal = { kind: "private_pod_unanswered", message: "The pod didn't answer: the new password may or may not be taken" };
    await click("Replace");
    expect(text()).toContain("may or may not be taken");
    expect(text()).not.toContain("Nothing changed");
  });

  it("asks for the new password when it was replaced on another device", async () => {
    status = { ...status!, password: true, generation: 1, refused: true };
    await render();
    expect(text()).toContain("no longer opens the private pod: it was replaced on another device");
    expect(button("Replace…")).toBeUndefined();
    await click("Enter the new password");
    await type(field("current-password"), MADE);
    status = { ...status!, refused: false };
    await click("Open");
    expect(calls).toEqual([`use ${MADE}`]);
    expect(text()).toContain("The password opened the private pod");
  });

  it("is quiet once set, and says nothing at all where only a need is shown", async () => {
    status = { ...status!, password: true, generation: 1 };
    await render();
    expect(text()).toContain("saved as todayd: test");
    expect(button("Code for a device…")).toBeUndefined();
    await act(async () => root.render(<PrivatePassword needed />));
    expect(text()).toBe("");
    // Replaced elsewhere: needed, so shown even there.
    status = { ...status!, refused: true };
    await act(async () => root.unmount());
    root = createRoot(document.getElementById("root")!);
    await act(async () => root.render(<PrivatePassword needed />));
    expect(text()).toContain("no longer opens the private pod");
  });

  it("shows a code for another device, gone once closed", async () => {
    let closed = false;
    await act(async () => root.render(<DeviceCode onClose={() => (closed = true)} />));
    expect(document.querySelector("svg")?.textContent).toBe("the code");
    expect(text()).toContain("The code holds the password");
    await click("Done");
    expect(closed).toBe(true);
    expect(calls).toEqual(["code"]);
  });

  it("hides a private pod's code after a minute, shown again only by asking again", async () => {
    vi.useFakeTimers();
    try {
      await act(async () => root.render(<DeviceCode onClose={() => {}} />));
      expect(text()).toContain("Hides in 1:00");
      await act(async () => vi.advanceTimersByTime(15_000));
      expect(text()).toContain("Hides in 0:45");
      await act(async () => vi.advanceTimersByTime(45_000));
      expect(document.querySelector("[data-device-code]")).toBeNull();
      expect(text()).toContain("Hidden, as it holds the password");
      await click("Show again");
      expect(calls).toEqual(["code", "code"]);
      expect(document.querySelector("svg")?.textContent).toBe("the code");
      expect(text()).toContain("Hides in 1:00");
    } finally {
      vi.useRealTimers();
    }
  });

  it("is had on the phone by scanning a code, from nothing or after a replacement", async () => {
    phone = true;
    status = null;
    await render();
    // Backed out of the scanner: nothing taken.
    await click("Scan a pod's code");
    expect(calls).toEqual(["scan"]);
    scan = "todayd-code:{…}";
    await click("Scan a pod's code");
    expect(calls).toEqual(["scan", "scan", "check todayd-code:{…}", "take todayd-code:{…}"]);
    expect(text()).toContain("this phone is in");

    // Replaced on another device: the new code is a way back, beside typing it.
    calls.length = 0;
    status = { ...status!, refused: true };
    await act(async () => root.unmount());
    root = createRoot(document.getElementById("root")!);
    await render();
    useAnswer = "The password doesn't open it";
    await click("Scan the new code");
    expect(text()).toContain("The password doesn't open it");
    expect(button("Enter the new password")).toBeDefined();
  });

  it("checks a scanned code before anything is done for it, and takes it only if what comes first went", async () => {
    scan = "todayd-pod:{…}";
    const said: (string | null)[] = [];
    let went = false;
    let done = 0;
    await act(async () => root.render(<ScanButton label="Scan a code" before={async () => went} onDone={() => void done++} onError={(why) => void said.push(why)} />));
    // A code this phone can't take: said, and nothing asked or taken.
    checkRefusal = "This device has another private pod, test: its code can't be taken here";
    await click("Scan a code");
    expect(calls).toEqual(["scan", "check todayd-pod:{…}"]);
    expect(said.at(-1)).toContain("another private pod");
    // What comes first stopped (the old pod's journals didn't leave): not taken.
    checkRefusal = null;
    calls.length = 0;
    await click("Scan a code");
    expect(calls).toEqual(["scan", "check todayd-pod:{…}"]);
    went = true;
    await click("Scan a code");
    expect(calls.at(-1)).toBe("take todayd-pod:{…}");
    expect(done).toBe(1);
  });

  it("asks what comes before the camera first, and scans nothing if that is declined", async () => {
    scan = "todayd-pod:{…}";
    let agreed = false;
    const order: string[] = [];
    await act(async () =>
      root.render(
        <ScanButton
          label="Scan a code"
          first={async () => {
            order.push("asked");
            return agreed;
          }}
          before={async () => true}
          onDone={() => void order.push("done")}
        />,
      ),
    );
    checkRefusal = null;
    calls.length = 0;
    await click("Scan a code");
    expect(order).toEqual(["asked"]);
    expect(calls).toEqual([]);
    agreed = true;
    await click("Scan a code");
    expect(order).toEqual(["asked", "asked", "done"]);
    expect(calls).toEqual(["scan", "check todayd-pod:{…}", "take todayd-pod:{…}"]);
  });

  it("offers no scan off the phone, and no scan line without a private pod there", async () => {
    hasPassword = true;
    await render();
    expect(button("Scan its code")).toBeUndefined();
    phone = true;
    await act(async () => root.unmount());
    root = createRoot(document.getElementById("root")!);
    await render();
    expect(button("Scan its code")).toBeDefined();
  });

  it("is typed on a new computer, and a wrong one says so", async () => {
    hasPassword = true;
    await render();
    await click("Enter its password…");
    useAnswer = "The password doesn't open it";
    await type(field("current-password"), "wrong-one");
    await click("Open");
    expect(text()).toContain("The password doesn't open it");
    useAnswer = null;
    await type(field("current-password"), MADE);
    await click("Open");
    expect(calls).toEqual(["use wrong-one", `use ${MADE}`]);
    expect(text()).toContain("The password opened the private pod");
  });
});
