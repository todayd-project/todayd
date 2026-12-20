// @vitest-environment jsdom

import { describe, expect, it, vi } from "vitest";
import { watchPresence } from "./present";

describe("watchPresence", () => {
  it("says I am here on input, at most once a minute, and never by itself", () => {
    vi.useFakeTimers();
    try {
      let clock = 0;
      const say = vi.fn();
      const stop = watchPresence(say, window, () => clock);
      vi.advanceTimersByTime(10 * 60_000);
      expect(say).not.toHaveBeenCalled();
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "a" }));
      window.dispatchEvent(new Event("wheel"));
      expect(say).toHaveBeenCalledTimes(1);
      clock = 59_000;
      window.dispatchEvent(new Event("pointerdown"));
      expect(say).toHaveBeenCalledTimes(1);
      clock = 60_000;
      window.dispatchEvent(new Event("focus"));
      expect(say).toHaveBeenCalledTimes(2);
      stop();
      clock = 600_000;
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "b" }));
      expect(say).toHaveBeenCalledTimes(2);
    } finally {
      vi.useRealTimers();
    }
  });
});
