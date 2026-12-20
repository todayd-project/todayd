// @vitest-environment jsdom
//
// An invitation's first journal that couldn't go on its pod yet
// (firstjournal.ts): it waits, by its folder, and each try either puts it
// there and stops the waiting, or leaves it waiting.

import { beforeEach, describe, expect, it } from "vitest";
import { firstWaits, putUpWaiting, waitForPod } from "./firstjournal";

beforeEach(() => localStorage.clear());

describe("a first journal waiting for its pod", () => {
  it("waits by its folder, and no other journal does", () => {
    expect(firstWaits("/j/local/My Journal")).toBe(false);
    waitForPod("/j/local/My Journal");
    expect(firstWaits("/j/local/My Journal")).toBe(true);
    expect(firstWaits("/j/local/Work")).toBe(false);
    expect(firstWaits(undefined)).toBe(false);
  });

  it("goes on waiting while the pod is out of reach, and goes up once it isn't, opened where it moved to", async () => {
    waitForPod("/j/local/My Journal");
    const opened: (string | null)[] = [];
    let reach = false;
    const connect = () => (reach ? Promise.resolve({ moved_to: "/j/amber-otter/My Journal" }) : Promise.reject({ kind: "offline", message: "The service is full" }));
    expect(await putUpWaiting("/j/local/My Journal", connect, (to) => void opened.push(to))).toBe(false);
    expect(firstWaits("/j/local/My Journal")).toBe(true);
    reach = true;
    expect(await putUpWaiting("/j/local/My Journal", connect, (to) => void opened.push(to))).toBe(true);
    expect(opened).toEqual(["/j/amber-otter/My Journal"]);
    expect(firstWaits("/j/local/My Journal")).toBe(false);
    // Nothing more is tried once it is there.
    expect(await putUpWaiting("/j/local/My Journal", connect, (to) => void opened.push(to))).toBe(false);
    expect(opened.length).toBe(1);
  });

  it("isn't tried for another journal, nor twice at once", async () => {
    waitForPod("/j/local/My Journal");
    let asks = 0;
    let finish = () => {};
    const slow = () => {
      asks++;
      return new Promise<{ moved_to: null }>((done) => (finish = () => done({ moved_to: null })));
    };
    expect(await putUpWaiting("/j/local/Work", slow, () => {})).toBe(false);
    const first = putUpWaiting("/j/local/My Journal", slow, () => {});
    expect(await putUpWaiting("/j/local/My Journal", slow, () => {})).toBe(false);
    finish();
    expect(await first).toBe(true);
    expect(asks).toBe(1);
  });
});
