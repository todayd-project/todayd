import { expect, it } from "vitest";
import { shortTitle } from "./daytitle";

it("shortens the month, and keeps another year's year over its weekday", () => {
  expect(shortTitle("Tuesday, November 3")).toBe("Tuesday, Nov 3");
  expect(shortTitle("Friday, May 1")).toBe("Friday, May 1");
  expect(shortTitle("Monday, Nov 3, 2025")).toBe("Nov 3, 2025");
});

it("shortens a Korean title to its weekday's letter, and keeps another year's year over its weekday", () => {
  expect(shortTitle("11월 3일 화요일")).toBe("11월 3일 (화)");
  expect(shortTitle("2025년 11월 3일 월요일")).toBe("2025년 11월 3일");
});
