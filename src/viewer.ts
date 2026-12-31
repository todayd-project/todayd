import { onBackButtonPress } from "@tauri-apps/api/app";
import { listen } from "@tauri-apps/api/event";
import { api, isApiError } from "./api";
import { isPhone } from "./device";
import { t } from "./i18n";

// An image of the journal seen whole, and its right-click menu.
//
// The viewer: a press on an image (a day's shown image, a chat's, a log
// card's) draws it over the window, as large as the window lets it. A click
// on it there shows it at its own size, at the point clicked, where the mouse
// drags it around (a finger or the wheel scrolls it), and again fits it; on a
// phone two fingers pinch it to any size between; a click
// beside it, the × in the corner, Esc or a phone's back button closes it.
// Plain DOM, not React: the editor's image is a CodeMirror widget, which is
// drawn outside React.
//
// The menu (desktop): WebKit's own menu on an image (Open Image in New
// Window, Save Image As…) does nothing in the app's webview, so a
// right-click on any image of the journal opens ours (menu.rs): Open, Save a
// Copy…, Copy Image. Rust does the saving and the copying.

/** The path in the journal of an image loaded through `journal://` (the reverse of `convertFileSrc`), or `null` for any other image. */
export function journalPath(src: string): string | null {
  let url: URL;
  try {
    url = new URL(src);
  } catch {
    return null;
  }
  // `journal://localhost/<path>`; on Android and Windows, `http://journal.localhost/<path>`.
  if (url.protocol !== "journal:" && url.hostname !== "journal.localhost") return null;
  try {
    return decodeURIComponent(url.pathname.replace(/^\//, ""));
  } catch {
    return null;
  }
}

/** How far past its own size a pinch may take an image. */
const PINCH_MAX = 3;

/** The width an image is drawn at when fitted in its room: whole, and never larger than it is. */
export function fitWidth(naturalWidth: number, naturalHeight: number, roomWidth: number, roomHeight: number): number {
  return naturalWidth * Math.min(1, roomWidth / naturalWidth, roomHeight / naturalHeight);
}

/** The width a pinch gives: the width it began at times how far the fingers went apart, from fitted to `PINCH_MAX` times the image's own. */
export function pinchWidth(startWidth: number, spread: number, fit: number, naturalWidth: number): number {
  return Math.min(Math.max(startWidth * spread, fit), Math.max(naturalWidth * PINCH_MAX, fit));
}

let closeOpen: (() => void) | null = null;

/** Draws the image at `src` over the window. */
export function viewImage(src: string) {
  closeOpen?.();
  const overlay = document.createElement("div");
  // One finger scrolls; the page itself is never pinched (`touch-pan-*`): two fingers are ours, below.
  overlay.className = "image-viewer fixed inset-0 z-50 flex touch-pan-x touch-pan-y overflow-auto bg-black/90";
  overlay.setAttribute("role", "dialog");
  overlay.setAttribute("aria-label", t("Image"));

  const img = overlay.appendChild(document.createElement("img"));
  img.src = src;
  img.draggable = false;
  // `m-auto` centres it, and unlike centring by the flex box keeps the top
  // left of an image larger than the window within reach of the scroll.
  const FIT = "m-auto block max-h-full max-w-full object-contain";
  const FULL = "m-auto block max-w-none cursor-grab";
  /** Drawn smaller than it is: a click can show more. */
  const larger = () => img.naturalWidth > img.clientWidth + 1 || img.naturalHeight > img.clientHeight + 1;
  let full = false;
  const draw = () => {
    img.className = full ? FULL : `${FIT} ${img.complete && larger() ? "cursor-zoom-in" : ""}`;
    // A pinch's width goes with the size it was pinched from.
    if (!full) img.style.width = "";
  };
  img.onload = draw;
  draw();
  // At its own size the mouse drags it around (a finger scrolls it, as does
  // the wheel). A press that moved is a drag, not a click.
  let drag: { x: number; y: number; left: number; top: number } | null = null;
  let dragged = false;
  const onMove = (e: MouseEvent) => {
    if (!drag) return;
    if (Math.hypot(e.clientX - drag.x, e.clientY - drag.y) > 4) dragged = true;
    if (!dragged) return;
    overlay.scrollLeft = drag.left - (e.clientX - drag.x);
    overlay.scrollTop = drag.top - (e.clientY - drag.y);
  };
  const onUp = () => {
    drag = null;
    img.style.cursor = "";
  };
  img.addEventListener("mousedown", (e) => {
    dragged = false;
    if (!full || e.button !== 0) return;
    e.preventDefault();
    drag = { x: e.clientX, y: e.clientY, left: overlay.scrollLeft, top: overlay.scrollTop };
    img.style.cursor = "grabbing";
  });
  window.addEventListener("mousemove", onMove);
  window.addEventListener("mouseup", onUp);
  img.addEventListener("click", (e) => {
    e.stopPropagation();
    if (dragged || (!full && !larger())) return;
    // The point clicked stays under the pointer as the image grows.
    const box = img.getBoundingClientRect();
    const at = { x: box.width ? (e.clientX - box.left) / box.width : 0.5, y: box.height ? (e.clientY - box.top) / box.height : 0.5 };
    full = !full;
    img.style.width = "";
    draw();
    if (full) {
      overlay.scrollLeft = at.x * img.naturalWidth - e.clientX;
      overlay.scrollTop = at.y * img.naturalHeight - e.clientY;
    }
  });

  // Two fingers size it (a phone), from fitted to three times its own size,
  // the point between them staying there. The width is set, not a
  // transform, so one finger goes on scrolling it as the webview does.
  let pinch: { distance: number; width: number; fit: number; x: number; y: number } | null = null;
  const apart = (t: TouchList) => Math.hypot(t[0].clientX - t[1].clientX, t[0].clientY - t[1].clientY);
  const middle = (t: TouchList) => ({ x: (t[0].clientX + t[1].clientX) / 2, y: (t[0].clientY + t[1].clientY) / 2 });
  overlay.addEventListener(
    "touchstart",
    (e) => {
      if (e.touches.length !== 2 || !img.naturalWidth) return;
      const box = img.getBoundingClientRect();
      const distance = apart(e.touches);
      if (!box.width || !box.height || !distance) return;
      const at = middle(e.touches);
      pinch = {
        distance,
        width: box.width,
        fit: fitWidth(img.naturalWidth, img.naturalHeight, overlay.clientWidth, overlay.clientHeight),
        // The point of the image between the fingers, as a share of its box.
        x: (at.x - box.left) / box.width,
        y: (at.y - box.top) / box.height,
      };
    },
    { passive: true },
  );
  overlay.addEventListener(
    "touchmove",
    (e) => {
      if (!pinch || e.touches.length !== 2) return;
      e.preventDefault();
      const width = pinchWidth(pinch.width, apart(e.touches) / pinch.distance, pinch.fit, img.naturalWidth);
      full = true;
      draw();
      img.style.width = `${width}px`;
      // That point, back between the fingers.
      const box = img.getBoundingClientRect();
      const at = middle(e.touches);
      overlay.scrollLeft += box.left + pinch.x * box.width - at.x;
      overlay.scrollTop += box.top + pinch.y * box.height - at.y;
    },
    { passive: false },
  );
  const endPinch = (e: TouchEvent) => {
    if (!pinch || e.touches.length >= 2) return;
    // Pinched back to its fitted size: fitted again, as it opened.
    if (full && img.getBoundingClientRect().width <= pinch.fit + 1) {
      full = false;
      draw();
    }
    pinch = null;
  };
  overlay.addEventListener("touchend", endPinch);
  overlay.addEventListener("touchcancel", endPinch);

  const close = overlay.appendChild(document.createElement("button"));
  close.className = "fixed top-3 right-3 flex size-9 items-center justify-center rounded-full bg-black/50 text-xl text-white hover:bg-black/80";
  close.setAttribute("aria-label", t("Close"));
  close.title = t("Close (Esc)");
  close.textContent = "×";

  // Esc closes it. On the window in the capture phase, as the dialog's
  // (dialog.tsx): the app's own Esc handling and the editor never see the key.
  const onKey = (e: KeyboardEvent) => {
    if (e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    done();
  };
  // A phone's back button: the app listens only while it has somewhere to
  // go back to (App.tsx), and on today it has not.
  const back = isPhone ? onBackButtonPress(() => done()) : null;
  function done() {
    if (closeOpen !== done) return;
    closeOpen = null;
    window.removeEventListener("keydown", onKey, true);
    window.removeEventListener("mousemove", onMove);
    window.removeEventListener("mouseup", onUp);
    void back?.then((l) => l.unregister());
    overlay.remove();
  }
  // A click beside the image, or on the ×.
  overlay.addEventListener("click", () => {
    if (!dragged) done();
  });
  // A press beside the image starts no drag: the click that follows closes.
  overlay.addEventListener("mousedown", (e) => {
    if (e.target !== img) dragged = false;
  });
  window.addEventListener("keydown", onKey, true);
  closeOpen = done;
  document.body.appendChild(overlay);
}

/** The image the open right-click menu is for. */
let menuImage: { path: string; src: string } | null = null;

/**
 * A right-click on an image of the journal, anywhere in the window, opens
 * the app's menu for it, and its items do their work. Mount once (App.tsx);
 * returns the way to take it down. A phone has no right-click, and its long
 * press is left alone.
 */
export function installImageMenu(onError: (message: string) => void): () => void {
  if (isPhone) return () => {};
  const fail = (what: string) => (e: unknown) => onError(`${what}: ${isApiError(e) ? e.message : e}`);
  const onMenu = (e: MouseEvent) => {
    if (!(e.target instanceof HTMLImageElement)) return;
    const src = e.target.currentSrc || e.target.src;
    const path = journalPath(src);
    if (path === null) return;
    // Ours, not WebKit's, and not the note's menu either.
    e.preventDefault();
    e.stopPropagation();
    menuImage = { path, src };
    api.showImageMenu(e.clientX, e.clientY).catch(fail(t("No menu")));
  };
  window.addEventListener("contextmenu", onMenu, true);
  const unlisten = listen<string>("image-menu", ({ payload }) => {
    const image = menuImage;
    if (!image) return;
    if (payload === "open") viewImage(image.src);
    else if (payload === "save") api.saveImageCopy(image.path).catch(fail(t("Not saved")));
    else if (payload === "copy") api.copyImage(image.path).catch(fail(t("Not copied")));
  });
  return () => {
    window.removeEventListener("contextmenu", onMenu, true);
    void unlisten.then((stop) => stop());
  };
}
