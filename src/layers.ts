// What lies over what, in one place. Each is a Tailwind class, written out
// whole here so the build finds it. From the bottom:
//
// 1. The page (a day, a note, a list), and what floats on it (`z-10`: its
//    buttons, the pane's edge).
// 2. A page over the page, in the main column: the graph of notes and the
//    reader, then search. Only one of them shows. What is opened from the
//    left pane while one shows takes its place (`endSearch` in App.tsx): the
//    developer, 2026-12-21, pressed the graph's button with results showing
//    and the graph opened under them.
// 3. A box over the window (`Modal`: a new note, settings, a note's history)
//    and the sheet under a menu that a click anywhere closes. Over every
//    page: a box opened from the pane while search showed lay under the
//    results (the same day).
// 4. What is opened last and for a moment: menus, a row's hover card,
//    reminders that ring, and a question (`ask`), which can be asked from a
//    box and so lies over it.
//
// A thing drawn inside another (a menu in a box) is ordered within it, so
// these only order what is drawn side by side.

export const LAYER = {
  /** The graph of notes, the reader. */
  page: "z-20",
  /** Search: over the page and over a page under it (an article it was opened from). */
  search: "z-30",
  /** A box over the window, and a menu's sheet that closes it. */
  box: "z-40",
  /** Menus, hover cards, ringing reminders, questions. */
  top: "z-50",
} as const;
