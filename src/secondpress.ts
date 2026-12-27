// The second press of an impatient double press (2026-12-26). A link opens its page at the press, and on a slow
// moment I press again: the page came up under the finger, and the press meant for the link went to what stood
// there. In a table it put the cursor in a cell, and the table showed its markdown; anywhere it brought a phone's
// keyboard up. A press where the last one was, on a page only just drawn, is that one's, and does nothing.

import { ViewPlugin, type EditorView } from "@codemirror/view";

/** How long after a page is drawn a press can't be meant for what is on it. */
const JUST_DRAWN = 500;
/** The longest a press can have waited for its page. */
const OPENED_WITHIN = 5000;
/** How far apart two presses at one place are, in CSS pixels. */
const SAME_PLACE = 30;

type Press = { x: number; y: number; at: number };
let last: Press | null = null;
if (typeof window !== "undefined") {
  window.addEventListener("mousedown", (e) => (last = { x: e.clientX, y: e.clientY, at: Date.now() }), true);
}

export const secondPress = ViewPlugin.define((view: EditorView) => {
  const drawn = Date.now();
  const opener = last && drawn - last.at < OPENED_WITHIN ? last : null;
  const onPress = (e: MouseEvent | TouchEvent) => {
    if (!opener || Date.now() - drawn > JUST_DRAWN || !e.cancelable) return;
    const at = "changedTouches" in e ? e.changedTouches[0] : e;
    if (!at || Math.hypot(at.clientX - opener.x, at.clientY - opener.y) > SAME_PLACE) return;
    e.preventDefault();
    e.stopPropagation();
  };
  const events = ["mousedown", "touchend", "click"] as const;
  // Ahead of the text's own widgets, which take their presses themselves.
  for (const type of events) view.dom.addEventListener(type, onPress, { capture: true, passive: false });
  return {
    destroy() {
      for (const type of events) view.dom.removeEventListener(type, onPress, true);
    },
  };
});
