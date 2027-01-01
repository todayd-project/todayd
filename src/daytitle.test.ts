import { expect, it } from "vitest";
import { saysYear, shortTitle } from "./daytitle";

it("shortens the month, and keeps another year's year over its weekday", () => {
  expect(shortTitle("Tuesday, November 3")).toBe("Tuesday, Nov 3");
  expect(shortTitle("Friday, May 1")).toBe("Friday, May 1");
  expect(shortTitle("Monday, Nov 3, 2025")).toBe("Nov 3, 2025");
});

it("shortens a Korean title to its weekday's letter, and keeps another year's year over its weekday", () => {
  expect(shortTitle("11월 3일 화요일")).toBe("11월 3일 (화)");
  expect(shortTitle("2025년 11월 3일 월요일")).toBe("2025년 11월 3일");
});

// One rule for every date the page words (the developer, 2027-01-01: on New Year's Day, yesterday's title said 2026).
it("a day says its year only in another year and more than half a year away", () => {
  const newYear = new Date(2027, 0, 1, 9);
  expect(saysYear(new Date(2026, 11, 31), newYear)).toBe(false);
  expect(saysYear(new Date(2026, 7, 15), newYear)).toBe(false);
  expect(saysYear(new Date(2026, 5, 15), newYear)).toBe(true);
  expect(saysYear(new Date(2027, 0, 1), new Date(2026, 11, 31))).toBe(false);
  // This year's never does, however far.
  expect(saysYear(new Date(2027, 11, 30), newYear)).toBe(false);
});
