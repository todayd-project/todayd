// A post's menu on a phone: a long press on its header (the time, →N and
// the trash's row) opens Copy link and, on a thread, Fold (the
// developer, 2026-11-21: a log's link to copy, with no more buttons on a
// crowded header). Android sends a long press as a `contextmenu` event; on
// a header, which holds no text to select, it is ours; iOS sends none, so
// there the touch is timed here. The desktop has the
// same items in its right-click menu (menu.rs).
//
// Plain DOM over the page, as the image viewer is (viewer.ts): the header
// is a CodeMirror widget, outside React.

import { ViewPlugin, type EditorView } from "@codemirror/view";
import { copyLinkAt } from "./copylink";
import { isIOS, isPhone } from "./device";
import { postOfHeader, toggleFold } from "./entries";
import { t } from "./i18n";

/** The open menu, if any: one at a time. */
let open: { el: HTMLElement; close: () => void } | null = null;

/** Closes the open menu. */
export function closePostMenu() {
  open?.close();
}

/** Opens the menu of the post whose header is `header`, at `x`, `y` in the window. */
export function openPostMenu(view: EditorView, header: HTMLElement, x: number, y: number, onError: (message: string) => void) {
  const post = postOfHeader(view, header);
  if (!post) return;
  closePostMenu();
  const menu = document.body.appendChild(document.createElement("div"));
  menu.className = "fixed z-50 min-w-44 rounded-lg border border-line bg-panel p-1 shadow-lg";
  menu.setAttribute("role", "menu");
  menu.setAttribute("aria-label", t("This post"));
  const item = (label: string, run: () => void) => {
    const button = menu.appendChild(document.createElement("button"));
    button.className = "flex w-full rounded px-3 py-2.5 text-left text-sm text-fg active:bg-hover";
    button.setAttribute("role", "menuitem");
    button.textContent = label;
    button.addEventListener("click", (e) => {
      e.preventDefault();
      close();
      run();
    });
  };
  item(t("Copy link"), () => void copyLinkAt(view, post.from, onError));
  if (!view.state.readOnly && post.folded !== null) item(post.folded ? t("Unfold the thread") : t("Fold the thread"), () => toggleFold(view, post.from));
  // Under the finger, kept on screen.
  const box = menu.getBoundingClientRect();
  menu.style.left = `${Math.max(8, Math.min(x, window.innerWidth - box.width - 8))}px`;
  menu.style.top = `${Math.max(8, Math.min(y, window.innerHeight - box.height - 8))}px`;
  // A touch elsewhere or Back closes it; the touch that opened it doesn't. Not a scroll: the
  // long press focuses the editor, and the keyboard coming up scrolls the cursor's line into
  // view, which closed the menu as it opened (the developer, 2026-11-21: "up and then
  // immediately gone").
  const outside = (e: Event) => {
    if (!menu.contains(e.target as Node)) close();
  };
  const back = (e: KeyboardEvent) => {
    if (e.key === "Escape" || e.key === "GoBack") {
      e.preventDefault();
      close();
    }
  };
  const later = window.setTimeout(() => {
    window.addEventListener("pointerdown", outside, true);
    window.addEventListener("keydown", back, true);
  }, 0);
  function close() {
    window.clearTimeout(later);
    window.removeEventListener("pointerdown", outside, true);
    window.removeEventListener("keydown", back, true);
    menu.remove();
    if (open?.el === menu) open = null;
  }
  open = { el: menu, close };
}

/** How long a touch is held on a header before its menu opens, where the system doesn't say (iOS). */
const HOLD_MS = 500;
/** How long after that touch's lift a press or a focus is still taken as its own. */
const LIFT_MS = 400;

/** On a phone, a long press on a post's header opens its menu. */
export function postMenu(onError: (message: string) => void) {
  return ViewPlugin.define((view) => {
    // Whether the note had the focus when the press began: Android focuses it
    // during a long press, which brings the keyboard up under a menu.
    let hadFocus = false;
    let timer = 0;
    let at = { x: 0, y: 0 };
    // The menu open, the lift of the finger that opened it is no tap on the header.
    let held = false;
    const onDown = (e: PointerEvent) => {
      hadFocus = view.hasFocus;
      held = false;
      window.clearTimeout(timer);
      if (!isIOS || e.pointerType !== "touch") return;
      at = { x: e.clientX, y: e.clientY };
      timer = window.setTimeout(() => {
        held = true;
        onContext(e);
      }, HOLD_MS);
    };
    const onMove = (e: PointerEvent) => {
      if (Math.hypot(e.clientX - at.x, e.clientY - at.y) > 10) window.clearTimeout(timer);
    };
    // Lifted after the menu opened: a moment more for what iOS makes of the touch, then `held` is over.
    const onEnd = () => {
      window.clearTimeout(timer);
      if (held) timer = window.setTimeout(() => (held = false), LIFT_MS);
    };
    // iOS follows the lift with a mouse press of its own, which focused the note and brought the keyboard up under
    // the menu (seen on an iPhone, 2026-12-25): the touch goes no further, and a focus that comes all the same goes again.
    const onLift = (e: TouchEvent) => {
      if (held) e.preventDefault();
    };
    const onFocus = () => {
      if (held && !hadFocus) view.contentDOM.blur();
    };
    const onClick = (e: MouseEvent) => {
      if (!held) return;
      held = false;
      e.preventDefault();
      e.stopPropagation();
    };
    const onContext = (e: MouseEvent) => {
      if (!isPhone) return;
      const header = (e.target as HTMLElement | null)?.closest?.(".cm-entry-header");
      if (!(header instanceof HTMLElement) || !view.contentDOM.contains(header)) return;
      e.preventDefault();
      e.stopPropagation();
      // Not being edited: the focus and any selection the press made (the time's digits) go
      // again, so no keyboard or handles come up under the menu. While editing, the cursor stays.
      if (!hadFocus) {
        view.contentDOM.blur();
        document.getSelection()?.removeAllRanges();
      }
      openPostMenu(view, header, e.clientX, e.clientY, onError);
    };
    view.contentDOM.addEventListener("pointerdown", onDown, true);
    view.contentDOM.addEventListener("pointermove", onMove, true);
    view.contentDOM.addEventListener("pointerup", onEnd, true);
    view.contentDOM.addEventListener("pointercancel", onEnd, true);
    view.contentDOM.addEventListener("touchend", onLift, { capture: true, passive: false });
    view.contentDOM.addEventListener("focus", onFocus);
    view.contentDOM.addEventListener("click", onClick, true);
    view.contentDOM.addEventListener("contextmenu", onContext, true);
    return {
      destroy() {
        view.contentDOM.removeEventListener("pointerdown", onDown, true);
        window.clearTimeout(timer);
        view.contentDOM.removeEventListener("pointermove", onMove, true);
        view.contentDOM.removeEventListener("pointerup", onEnd, true);
        view.contentDOM.removeEventListener("pointercancel", onEnd, true);
        view.contentDOM.removeEventListener("touchend", onLift, true);
        view.contentDOM.removeEventListener("focus", onFocus);
        view.contentDOM.removeEventListener("click", onClick, true);
        view.contentDOM.removeEventListener("contextmenu", onContext, true);
        closePostMenu();
      },
    };
  });
}
