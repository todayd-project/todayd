// The drawings of the pod spinning up, shown while the app starts (Starting.tsx).
import { expect, test } from "vitest";
import { VARIATIONS, linesAt, pick } from "./Starting";

const named = (name: string) => VARIATIONS.find((v) => v.name === name)!;

test("there are five, and chance picks any of them", () => {
  expect(VARIATIONS.map((v) => v.name)).toEqual(["server", "coffee", "bar", "rocket", "daemon"]);
  expect([0, 0.2, 0.4, 0.6, 0.8, 0.9999].map((r) => pick(() => r).name)).toEqual(["server", "coffee", "bar", "rocket", "daemon", "daemon"]);
});

test("every drawing is five lines of nineteen characters at every step, so nothing jumps", () => {
  for (const v of VARIATIONS) {
    for (let n = 0; n < 200; n++) expect(linesAt(v, n).map((l) => l.length), `${v.name}, step ${n}`).toEqual([19, 19, 19, 19, 19]);
  }
});

test("each has a line under it at every step, and its last one stays", () => {
  for (const v of VARIATIONS) {
    for (let n = 0; n < 200; n++) expect(v.caption(n), `${v.name}, step ${n}`).not.toBe("");
    expect(v.caption(200), v.name).toBe(v.caption(5000));
    expect(v.caption(v.still), v.name).not.toBe("");
  }
});

test("the server sleeps, wakes, then its fan turns and never stops", () => {
  const v = named("server");
  expect(linesAt(v, 0)[0]).toContain("z");
  expect(linesAt(v, 6)[0]).toContain("!");
  expect([8, 9, 10, 11, 12].map((n) => linesAt(v, n)[2].match(/\((.)\)/)?.[1])).toEqual(["|", "/", "-", "\\", "|"]);
});

test("the bar gets to 99 and never to 100", () => {
  const v = named("bar");
  expect(linesAt(v, 10)[3].trim()).toBe("70%");
  for (let n = 0; n < 200; n++) expect(linesAt(v, n)[2], `step ${n}`).toContain(".]");
  expect(linesAt(v, 199)[3].trim()).toBe("99.9%");
});

test("each drawing's turn comes within a usual wait of three seconds", () => {
  // 15 steps of 160 ms: 2.4 s.
  expect(named("server").frame(15)[2]).toMatch(/\([|/\\-]\)/);
  expect(named("server").caption(15)).toBe("it asked for five more minutes");
  expect(named("coffee").frame(15)[0]).toMatch(/[()]/);
  expect(linesAt(named("bar"), 15)[3].trim()).toBe("99%");
  expect(named("rocket").caption(15)).toBe("ignition");
  expect(named("daemon").caption(15)).toBe("it is up. grumpy, but up");
});
