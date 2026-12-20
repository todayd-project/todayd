// What a memory file's page says of its size (`roomLine` in memory.ts):
// nothing until it is nearly full, and over its limit, what the agent misses.

import { describe, expect, it } from "vitest";
import { roomLine } from "./memory";

describe("a memory file's size on its page", () => {
  it("is said only when nearly full or over", () => {
    expect(roomLine(null, "Salai")).toBeNull();
    expect(roomLine({ size: 2618, limit: 3000, unseen: 0 }, "Salai")).toBeNull();
    expect(roomLine({ size: 2700, limit: 3000, unseen: 0 }, "Salai")).toEqual({ text: "2,700 of 3,000 characters.", over: false });
    expect(roomLine({ size: 3000, limit: 3000, unseen: 0 }, "Salai")).toEqual({ text: "3,000 of 3,000 characters.", over: false });
  });

  it("says what the agent misses once over", () => {
    const four = roomLine({ size: 3140, limit: 3000, unseen: 4 }, "Salai")!;
    expect(four.over).toBe(true);
    expect(four.text).toBe("3,140 of 3,000 characters: over its limit. Salai isn't given the last 4 lines, and can only shorten this file until it fits.");
    expect(roomLine({ size: 3010, limit: 3000, unseen: 1 }, "Salai")!.text).toContain("the last line,");
  });
});
