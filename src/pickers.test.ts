// The desktop's calendar and clock (Calendar.tsx, ClockFace.tsx): a month's grid, the clock's rings, days and times in the app's words.
import { describe, expect, it } from "vitest";
import { dayWords, monthGrid } from "./Calendar";

describe("the calendar", () => {
  it("lays a month out in weeks from Sunday", () => {
    // November 2026 starts on a Sunday and has 30 days.
    const weeks = monthGrid(2026, 10);
    expect(weeks[0][0]).toBe("2026-11-01");
    expect(weeks.at(-1)).toEqual(["2026-11-29", "2026-11-30", null, null, null, null, null]);
    // February 2027 starts on a Monday.
    expect(monthGrid(2027, 1)[0].slice(0, 2)).toEqual([null, "2027-02-01"]);
  });

  it("words a day as the list does, with a year only where the date alone could be another year's", () => {
    const now = new Date(2026, 10, 21);
    expect(dayWords("2026-11-22", now)).toBe("Sun 22 Nov");
    // Another year's, but near: no year. More than half a year away: its year.
    expect(dayWords("2027-04-01", now)).toBe("Thu 1 Apr");
    expect(dayWords("2027-07-01", now)).toBe("Thu 1 Jul 2027");
  });
});

describe("the clock", async () => {
  const { fromTwelve, twelve, timeWords } = await import("./ClockFace");
  it("shows a 24-hour time on a 12-hour face, as the phone's, and back", () => {
    expect([twelve(0), twelve(9), twelve(12), twelve(15)]).toEqual([
      { hour: 12, pm: false },
      { hour: 9, pm: false },
      { hour: 12, pm: true },
      { hour: 3, pm: true },
    ]);
    expect([fromTwelve(12, false), fromTwelve(9, false), fromTwelve(12, true), fromTwelve(3, true)]).toEqual([0, 9, 12, 15]);
  });

  it("words a time as the list does", () => {
    expect([timeWords("09:00"), timeWords("14:30")]).toEqual(["9:00", "14:30"]);
  });
});
