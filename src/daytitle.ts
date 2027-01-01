/** A day's title where there is little room: `Tuesday, Nov 3`; another year's (`day_title` in the core) leaves out its weekday, `Nov 3, 2025`.
 * In Korean `1월 3일 (일)` and `2025년 11월 3일`. */
export const shortTitle = (title: string): string => {
  if (/요일$/.test(title)) return /^\d{4}년/.test(title) ? title.replace(/ .요일$/, "") : title.replace(/ (.)요일$/, " ($1)");
  return /, \d{4}$/.test(title) ? title.replace(/^\w+, /, "") : title.replace(/, (\w{3})\w*/, ", $1");
};

/** A day more than this far from today, in another year, says its year. */
const YEAR_SAID_AFTER_DAYS = 183;

/**
 * Whether `day` is said with its year, seen at `now`: only where the date alone could be another year's, in a year that isn't this
 * one and more than half a year away, so the days around New Year go without (the developer, 2027-01-01). The rule of every date the
 * page words; `says_year` in the core is the same rule for what Rust words (a day's title, a reminder's time).
 */
export function saysYear(day: Date, now: Date): boolean {
  if (day.getFullYear() === now.getFullYear()) return false;
  const day0 = (d: Date) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate());
  return Math.abs(day0(day) - day0(now)) / 86_400_000 > YEAR_SAID_AFTER_DAYS;
}
