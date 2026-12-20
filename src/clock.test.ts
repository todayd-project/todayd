// Times as this device shows them (clock.ts): the 24-hour clock, or the
// 12-hour one with the preference; files keep HH:MM.
import { afterEach, describe, expect, it } from "vitest";
import { clockStamp, clockTime, setTwelveHour } from "./clock";

afterEach(() => setTwelveHour(false));

describe("the clock", () => {
  it("shows 24-hour times by default", () => {
    expect([clockTime("09:00"), clockTime("17:05"), clockStamp("2026-11-22 17:05")]).toEqual(["09:00", "17:05", "2026-11-22 17:05"]);
  });

  it("shows 12-hour times with the preference, midnight and noon as 12", () => {
    setTwelveHour(true);
    expect(["17:00", "09:30", "00:05", "12:00", "23:59"].map(clockTime)).toEqual(["5:00 pm", "9:30 am", "12:05 am", "12:00 pm", "11:59 pm"]);
    expect(clockStamp("2026-11-22 17:05")).toBe("2026-11-22 5:05 pm");
  });

  it("leaves what isn't a time as it is", () => {
    setTwelveHour(true);
    expect([clockTime("soon"), clockStamp("someday")]).toEqual(["soon", "someday"]);
  });
});
