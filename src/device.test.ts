// @vitest-environment jsdom

import { describe, expect, it } from "vitest";
import { swipedLeft } from "./device";

const at = (clientX: number, clientY: number) => ({ clientX, clientY });

describe("swipedLeft", () => {
  it("takes a move far enough to the left", () => {
    expect(swipedLeft(at(200, 300), at(150, 310))).toBe(true);
  });

  it("leaves short moves, moves to the right and scrolling alone", () => {
    expect(swipedLeft(at(200, 300), at(170, 300))).toBe(false);
    expect(swipedLeft(at(100, 300), at(200, 300))).toBe(false);
    expect(swipedLeft(at(200, 300), at(150, 500))).toBe(false);
  });
});
