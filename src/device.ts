// What differs on a phone beyond the window's width, which CSS breakpoints
// handle. An unfolded foldable phone is as wide as a small laptop window and still has
// no pointer or physical keyboard, so this follows the device, not the width.
export const isPhone = isTouchDevice(navigator.userAgent, navigator.maxTouchPoints);

/** An iPhone or iPad: no back button, and no `contextmenu` event from a long press. */
export const isIOS = isPhone && !/Android/.test(navigator.userAgent);

/** Whether a user agent is a phone's or a tablet's. An iPad says it is a Mac, which has no touch screen. */
export function isTouchDevice(userAgent: string, touchPoints = 0): boolean {
  return /Android|iPhone|iPad|iPod/.test(userAgent) || (/Macintosh/.test(userAgent) && touchPoints > 1);
}

/**
 * Keeps a phone's page at its own size: two fingers on a day or a note enlarged the whole app, on Android (2026-12-31),
 * and iOS zooms in on a field whose letters are under 16 px as it takes the focus, which pushes the page's left edge
 * and title off the screen, and doesn't zoom back. An image seen whole and the notes' graph pinch by their own code.
 */
export function holdScale(doc: Document) {
  const meta = doc.querySelector<HTMLMetaElement>('meta[name="viewport"]');
  if (meta && !meta.content.includes("maximum-scale")) meta.content += ", maximum-scale=1, user-scalable=no";
}

/**
 * Keeps the page itself where it is on an iPhone; what is long scrolls inside it. The page already ends at the
 * keyboard's top (`ios.rs`), and iOS slides it up besides, as if the keyboard lay over the line touched: the date
 * went off the top, and as much blank room stood between the row of buttons and the keyboard (2026-12-25). The
 * editor keeps the line being typed in sight by itself (`followWindow`, Editor.tsx).
 */
export function holdPlace(win: Window) {
  const back = () => {
    if (win.scrollX || win.scrollY || win.visualViewport?.offsetTop) win.scrollTo(0, 0);
  };
  win.addEventListener("scroll", back);
  win.visualViewport?.addEventListener("scroll", back);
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

/** How near the screen's left edge a swipe back starts, in CSS pixels. */
const EDGE = 24;

/** A finger moved from the left edge to the right, as iOS goes back. */
export function swipedBack(from: Point, to: Point): boolean {
  return from.clientX <= EDGE && swipedLeft(to, from);
}

/**
 * The room at a page's foot that the desktop's floating bar (EditBar.tsx) and the corner's buttons stand over, in
 * pixels: the cursor's line, and an answer under way or failed with its "Stop" or "Ask again", are kept above it.
 * A phone's bar isn't over the text.
 */
export const FOOT_COVERED = isPhone ? 0 : 96;
