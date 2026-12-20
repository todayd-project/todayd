// What needs the pod while it can't be reached (online.ts): it waits, and
// goes once the pod is back (the developer, 2026-11-10).

import { afterEach, describe, expect, it, vi } from "vitest";
import { isOnline, setOnline, whenOnline } from "./online";

const offline = () => Object.assign(new Error("Could not reach the pod"), { kind: "offline", message: "Could not reach the pod" });

vi.mock("./api", () => ({ isApiError: (e: unknown) => typeof e === "object" && e !== null && "kind" in e }));

afterEach(() => {
  setOnline(true);
  vi.useRealTimers();
});

describe("a call that needs the pod", () => {
  it("runs at once when the pod is reached", async () => {
    expect(await whenOnline(async () => 7)).toBe(7);
  });

  it("waits while offline and goes once the pod is back", async () => {
    setOnline(false);
    const call = vi.fn(async () => "merged");
    const done = whenOnline(call);
    await Promise.resolve();
    expect(call).not.toHaveBeenCalled();
    setOnline(true);
    expect(await done).toBe("merged");
    expect(call).toHaveBeenCalledTimes(1);
  });

  it("finding the pod out of reach, marks it so and tries again once it is back", async () => {
    let tries = 0;
    const done = whenOnline(async () => {
      if (++tries === 1) throw offline();
      return "routed";
    });
    await vi.waitFor(() => expect(isOnline()).toBe(false));
    setOnline(true);
    expect(await done).toBe("routed");
    expect(tries).toBe(2);
  });

  it("tries again by itself after a while, should no news of the pod come", async () => {
    vi.useFakeTimers();
    setOnline(false);
    const call = vi.fn(async () => "ok");
    const done = whenOnline(call);
    await vi.advanceTimersByTimeAsync(30_000);
    expect(await done).toBe("ok");
  });

  it("passes on any other failure", async () => {
    await expect(whenOnline(async () => Promise.reject(Object.assign(new Error("x"), { kind: "invalid" })))).rejects.toThrow("x");
  });
});
