// @vitest-environment jsdom

import { describe, expect, it } from "vitest";
import { holdScale, isTouchDevice, swipedBack, swipedLeft } from "./device";

const at = (clientX: number, clientY: number) => ({ clientX, clientY });

describe("isTouchDevice", () => {
  it("knows phones and tablets", () => {
    expect(isTouchDevice("Mozilla/5.0 (Linux; Android 16; Pixel 9) AppleWebKit/537.36", 5)).toBe(true);
    expect(isTouchDevice("Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15", 5)).toBe(true);
    expect(isTouchDevice("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15", 5)).toBe(true);
  });

  it("leaves computers alone", () => {
    expect(isTouchDevice("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15", 0)).toBe(false);
    expect(isTouchDevice("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15", 10)).toBe(false);
  });
});

describe("swipedBack", () => {
  it("takes a move to the right from the edge, and no other", () => {
    expect(swipedBack(at(5, 300), at(90, 310))).toBe(true);
    expect(swipedBack(at(60, 300), at(200, 300))).toBe(false);
    expect(swipedBack(at(5, 300), at(30, 300))).toBe(false);
    expect(swipedBack(at(5, 300), at(60, 500))).toBe(false);
  });
});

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

describe("holdScale", () => {
  it("keeps the page at its own size, said once", () => {
    const doc = new DOMParser().parseFromString('<meta name="viewport" content="width=device-width, initial-scale=1.0" />', "text/html");
    holdScale(doc);
    holdScale(doc);
    expect(doc.querySelector("meta")?.content).toBe("width=device-width, initial-scale=1.0, maximum-scale=1");
  });
});
