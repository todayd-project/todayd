import { expect, it } from "vitest";
import { shortTitle } from "./daytitle";

it("shortens the month, and keeps another year's year over its weekday", () => {
  expect(shortTitle("Tuesday, November 3")).toBe("Tuesday, Nov 3");
  expect(shortTitle("Friday, May 1")).toBe("Friday, May 1");
  expect(shortTitle("Monday, Nov 3, 2025")).toBe("Nov 3, 2025");
});
