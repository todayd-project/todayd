// @vitest-environment jsdom
//
// The Undo for a merge this device didn't press, offered once (mergeseen.ts).

import { beforeEach, describe, expect, it } from "vitest";
import { mergeSeen, offersUndo, OFFERED_FOR } from "./mergeseen";

beforeEach(() => localStorage.clear());

describe("a merge this device didn't press", () => {
  it("is offered its Undo once: not after its line went, but a later merge is", () => {
    const now = 1_800_000_000;
    expect(offersUndo("Kotor trip", now - 60, now)).toBe(true);
    mergeSeen("Kotor trip", now - 60);
    expect(offersUndo("Kotor trip", now - 60, now)).toBe(false);
    expect(offersUndo("Kotor trip", now - 10, now)).toBe(true);
    // Another note's is its own.
    expect(offersUndo("Bread bake history", now - 60, now)).toBe(true);
  });

  it("isn't offered when it is old", () => {
    const now = 1_800_000_000;
    expect(offersUndo("Kotor trip", now - OFFERED_FOR - 1, now)).toBe(false);
    // A day: one of last night is offered in the morning, one of the morning before isn't.
    expect(offersUndo("Kotor trip", now - 12 * 3600, now)).toBe(true);
    expect(offersUndo("Kotor trip", now - 25 * 3600, now)).toBe(false);
  });

  it("is offered when what is kept can't be read", () => {
    localStorage.setItem("todayd.mergeSeen", "not json");
    expect(offersUndo("Kotor trip", 1_800_000_000 - 5, 1_800_000_000)).toBe(true);
  });
});
