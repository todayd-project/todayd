// What differs on a phone beyond the window's width, which CSS breakpoints
// handle. An unfolded foldable phone is as wide as a small laptop window and still has
// no pointer or physical keyboard, so this follows the device, not the width.
export const isPhone = isTouchDevice(navigator.userAgent, navigator.maxTouchPoints);

/** Whether a user agent is a phone's or a tablet's. An iPad says it is a Mac, which has no touch screen. */
export function isTouchDevice(userAgent: string, touchPoints = 0): boolean {
  return /Android|iPhone|iPad|iPod/.test(userAgent) || (/Macintosh/.test(userAgent) && touchPoints > 1);
}

/** A window too narrow for two panes side by side (Tailwind's `max-sm`). */
export const isNarrow = () => window.matchMedia?.("(width < 40rem)").matches ?? false;

/** How far a finger has to move left to count as a swipe, in CSS pixels. */
const SWIPE_DISTANCE = 40;

export type Point = { clientX: number; clientY: number };

/** A finger moved from `from` to `to` far enough to the left, and more sideways than up or down (which scrolls). */
export function swipedLeft(from: Point, to: Point): boolean {
  const dx = from.clientX - to.clientX;
  return dx >= SWIPE_DISTANCE && dx > 2 * Math.abs(from.clientY - to.clientY);
}

/**
 * The room at a page's foot that the desktop's floating bar (EditBar.tsx) and the corner's buttons stand over, in
 * pixels: the cursor's line, and an answer under way or failed with its "Stop" or "Ask again", are kept above it.
 * A phone's bar isn't over the text.
 */
export const FOOT_COVERED = isPhone ? 0 : 96;
