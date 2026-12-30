/** A day's title where there is little room: `Tuesday, Nov 3`; another year's (`day_title` in the core) leaves out its weekday, `Nov 3, 2025`. */
export const shortTitle = (title: string): string => (/, \d{4}$/.test(title) ? title.replace(/^\w+, /, "") : title.replace(/, (\w{3})\w*/, ", $1"));
