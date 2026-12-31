/** A day's title where there is little room: `Tuesday, Nov 3`; another year's (`day_title` in the core) leaves out its weekday, `Nov 3, 2025`.
 * In Korean `1월 3일 (일)` and `2025년 11월 3일`. */
export const shortTitle = (title: string): string => {
  if (/요일$/.test(title)) return /^\d{4}년/.test(title) ? title.replace(/ .요일$/, "") : title.replace(/ (.)요일$/, " ($1)");
  return /, \d{4}$/.test(title) ? title.replace(/^\w+, /, "") : title.replace(/, (\w{3})\w*/, ", $1");
};
