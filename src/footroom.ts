// The room kept under the cursor's line at a page's foot, for what floats there and the row drawn under the line
// ("Reply…", an answer's first line and its "Stop").

import { EditorView } from "@codemirror/view";
import { FOOT_COVERED, isPhone } from "./device";

/** A phone's round buttons: 16px from the edge, 56px high. */
const PHONE_BUTTONS = 72;

/**
 * On the desktop, clear of the floating bar, always. On a phone, clear of the round buttons, which are there only
 * while nothing is typed: today opened with its last entry behind them (2026-12-25).
 */
export const footRoom = EditorView.scrollMargins.of((view) => ({ bottom: !isPhone ? FOOT_COVERED + 56 : view.hasFocus ? 0 : PHONE_BUTTONS + 40 }));
