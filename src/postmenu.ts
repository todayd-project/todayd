// A post's menu on a phone: a long press on its header (the time, →N and
// the trash's row) opens Copy link and, on a thread, Fold (the
// developer, 2026-11-21: a log's link to copy, with no more buttons on a
// crowded header). Android sends a long press as a `contextmenu` event; on
// a header, which holds no text to select, it is ours. The desktop has the
// same items in its right-click menu (menu.rs).
//
// Plain DOM over the page, as the image viewer is (viewer.ts): the header
// is a CodeMirror widget, outside React.

import { ViewPlugin, type EditorView } from "@codemirror/view";
import { copyLinkAt } from "./copylink";
import { isPhone } from "./device";
import { postOfHeader, toggleFold } from "./entries";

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
  menu.setAttribute("aria-label", "This post");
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
  item("Copy link", () => void copyLinkAt(view, post.from, onError));
  if (!view.state.readOnly && post.folded !== null) item(post.folded ? "Unfold the thread" : "Fold the thread", () => toggleFold(view, post.from));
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

/** On a phone, a long press on a post's header opens its menu. */
export function postMenu(onError: (message: string) => void) {
  return ViewPlugin.define((view) => {
    // Whether the note had the focus when the press began: Android focuses it
    // during a long press, which brings the keyboard up under a menu.
    let hadFocus = false;
    const onDown = () => {
      hadFocus = view.hasFocus;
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
    view.contentDOM.addEventListener("contextmenu", onContext, true);
    return {
      destroy() {
        view.contentDOM.removeEventListener("pointerdown", onDown, true);
        view.contentDOM.removeEventListener("contextmenu", onContext, true);
        closePostMenu();
      },
    };
  });
}
