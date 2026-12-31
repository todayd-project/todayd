// @vitest-environment jsdom
//
// An image seen whole (viewer.ts), and the right-click menu of an image.

import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/app", () => ({ onBackButtonPress: vi.fn() }));
// Made before the mocks, which run first (`vi.mock` is hoisted).
const listeners = vi.hoisted(() => new Map<string, (event: { payload: string }) => void>());
vi.mock("@tauri-apps/api/event", () => ({
  listen: (name: string, handler: (event: { payload: string }) => void) => {
    listeners.set(name, handler);
    return Promise.resolve(() => listeners.delete(name));
  },
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => Promise.resolve()) }));

import { invoke } from "@tauri-apps/api/core";
import { fitWidth, installImageMenu, journalPath, pinchWidth, viewImage } from "./viewer";

const SRC = "journal://localhost/attachments/2026-11-04/my%20photo.jpg";
const viewer = () => document.querySelector(".image-viewer");

afterEach(() => {
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
  document.body.innerHTML = "";
  vi.mocked(invoke).mockClear();
});

describe("journalPath", () => {
  it("gives the journal's path of an image loaded through its protocol", () => {
    expect(journalPath(SRC)).toBe("attachments/2026-11-04/my photo.jpg");
    expect(journalPath("http://journal.localhost/attachments/a.png")).toBe("attachments/a.png");
  });

  it("gives none for any other image", () => {
    expect(journalPath("https://example.com/a.png")).toBeNull();
    expect(journalPath("data:image/png;base64,AAAA")).toBeNull();
    expect(journalPath("")).toBeNull();
  });
});

describe("the viewer", () => {
  it("draws the image over the window, one at a time", () => {
    viewImage(SRC);
    viewImage(SRC);
    expect(document.querySelectorAll(".image-viewer")).toHaveLength(1);
    expect(viewer()!.querySelector("img")!.getAttribute("src")).toBe(SRC);
  });

  it("closes on Esc, which goes no further", () => {
    viewImage(SRC);
    const seen = vi.fn();
    document.body.addEventListener("keydown", seen);
    document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    expect(viewer()).toBeNull();
    expect(seen).not.toHaveBeenCalled();
    // Closed: the next Esc is the app's again.
    document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    expect(seen).toHaveBeenCalledTimes(1);
    document.body.removeEventListener("keydown", seen);
  });

  it("closes on a click beside the image or on its ×, not on the image", () => {
    viewImage(SRC);
    viewer()!.querySelector("img")!.click();
    expect(viewer()).not.toBeNull();
    viewer()!.querySelector("button")!.click();
    expect(viewer()).toBeNull();
    viewImage(SRC);
    (viewer() as HTMLElement).click();
    expect(viewer()).toBeNull();
  });

  it("shows an image larger than its room at its own size on a click, and fits it again on the next", () => {
    viewImage(SRC);
    const img = viewer()!.querySelector("img")!;
    Object.defineProperty(img, "naturalWidth", { value: 2048 });
    Object.defineProperty(img, "naturalHeight", { value: 1536 });
    img.click();
    expect(img.className).toContain("max-w-none");
    img.click();
    expect(img.className).toContain("max-w-full");
  });

  it("is dragged around at its own size, and a drag is not a click", () => {
    viewImage(SRC);
    const overlay = viewer() as HTMLElement;
    const img = overlay.querySelector("img")!;
    Object.defineProperty(img, "naturalWidth", { value: 2048 });
    Object.defineProperty(img, "naturalHeight", { value: 1536 });
    img.click();
    overlay.scrollLeft = 500;
    overlay.scrollTop = 300;
    img.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true, clientX: 200, clientY: 200 }));
    window.dispatchEvent(new MouseEvent("mousemove", { clientX: 150, clientY: 180 }));
    expect([overlay.scrollLeft, overlay.scrollTop]).toEqual([550, 320]);
    window.dispatchEvent(new MouseEvent("mouseup"));
    // The click that ends the drag neither fits the image nor closes the viewer.
    img.click();
    expect(img.className).toContain("max-w-none");
    overlay.click();
    expect(viewer()).not.toBeNull();
    // A plain click fits it again.
    img.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true, clientX: 150, clientY: 180 }));
    window.dispatchEvent(new MouseEvent("mouseup"));
    img.click();
    expect(img.className).toContain("max-w-full");
  });
});

describe("a pinch", () => {
  it("sizes the image between fitted and three times its own size", () => {
    // A 2048×1536 photo in a 400×800 room is fitted at 400 wide; a small image is never made larger to fit.
    expect(fitWidth(2048, 1536, 400, 800)).toBe(400);
    expect(fitWidth(2048, 1536, 4000, 768)).toBe(1024);
    expect(fitWidth(300, 200, 400, 800)).toBe(300);
    expect(pinchWidth(400, 2, 400, 2048)).toBe(800);
    expect(pinchWidth(400, 0.5, 400, 2048)).toBe(400);
    expect(pinchWidth(4000, 2, 400, 2048)).toBe(6144);
  });

  /** A touch event with fingers at these points. */
  function touch(type: string, points: [number, number][]) {
    const event = new Event(type, { bubbles: true, cancelable: true });
    Object.defineProperty(event, "touches", { value: points.map(([clientX, clientY]) => ({ clientX, clientY })) });
    return event;
  }

  it("widens the image as two fingers part, keeps the point between them there, and fits it again when pinched back", () => {
    viewImage(SRC);
    const overlay = viewer() as HTMLElement;
    const img = overlay.querySelector("img")!;
    Object.defineProperty(img, "naturalWidth", { value: 2000 });
    Object.defineProperty(img, "naturalHeight", { value: 1000 });
    Object.defineProperty(overlay, "clientWidth", { value: 400 });
    Object.defineProperty(overlay, "clientHeight", { value: 800 });
    // jsdom lays nothing out: the image's box is its set width (fitted, 400), at the room's top left less the scroll.
    img.getBoundingClientRect = () => {
      const width = parseFloat(img.style.width) || 400;
      return { left: -overlay.scrollLeft, top: -overlay.scrollTop, width, height: width / 2 } as DOMRect;
    };

    // Fingers 100 apart around (200, 100), the image's middle, then 300 apart.
    overlay.dispatchEvent(touch("touchstart", [[150, 100], [250, 100]]));
    const move = touch("touchmove", [[50, 100], [350, 100]]);
    overlay.dispatchEvent(move);
    expect(move.defaultPrevented).toBe(true);
    expect(img.style.width).toBe("1200px");
    expect(img.className).toContain("max-w-none");
    // The image's middle (600, 300 of 1200×600) is still at (200, 100).
    expect([overlay.scrollLeft, overlay.scrollTop]).toEqual([400, 200]);
    overlay.dispatchEvent(touch("touchend", []));
    expect(img.style.width).toBe("1200px");

    // Pinched back past fitted: fitted, as it opened.
    overlay.dispatchEvent(touch("touchstart", [[50, 100], [350, 100]]));
    overlay.dispatchEvent(touch("touchmove", [[190, 100], [210, 100]]));
    expect(img.style.width).toBe("400px");
    overlay.dispatchEvent(touch("touchend", []));
    expect(img.style.width).toBe("");
    expect(img.className).toContain("max-w-full");
  });

  it("leaves one finger to the webview's scroll", () => {
    viewImage(SRC);
    const overlay = viewer() as HTMLElement;
    overlay.dispatchEvent(touch("touchstart", [[150, 100]]));
    const move = touch("touchmove", [[150, 50]]);
    overlay.dispatchEvent(move);
    expect(move.defaultPrevented).toBe(false);
  });
});

describe("an image's right-click menu", () => {
  function rightClick(src: string) {
    const img = document.body.appendChild(document.createElement("img"));
    img.src = src;
    const event = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 10, clientY: 20 });
    img.dispatchEvent(event);
    return event;
  }

  it("is the app's on an image of the journal, and its items act on that image", async () => {
    const onError = vi.fn();
    const stop = installImageMenu(onError);
    expect(rightClick(SRC).defaultPrevented).toBe(true);
    expect(invoke).toHaveBeenCalledWith("show_image_menu", { x: 10, y: 20, language: "en" });
    const chosen = listeners.get("image-menu")!;
    chosen({ payload: "copy" });
    expect(invoke).toHaveBeenCalledWith("copy_image", { path: "attachments/2026-11-04/my photo.jpg" });
    chosen({ payload: "save" });
    expect(invoke).toHaveBeenCalledWith("save_image_copy", { path: "attachments/2026-11-04/my photo.jpg" });
    chosen({ payload: "open" });
    expect(viewer()!.querySelector("img")!.getAttribute("src")).toBe(SRC);

    // What Rust couldn't do is said.
    vi.mocked(invoke).mockRejectedValueOnce({ kind: "invalid", message: "This image can't be copied" });
    chosen({ payload: "copy" });
    await new Promise((resolve) => setTimeout(resolve));
    expect(onError).toHaveBeenCalledWith("Not copied: This image can't be copied");
    stop();
  });

  it("leaves any other image, and everything else, alone", () => {
    const stop = installImageMenu(vi.fn());
    expect(rightClick("https://example.com/a.png").defaultPrevented).toBe(false);
    expect(invoke).not.toHaveBeenCalled();
    stop();
    expect(rightClick(SRC).defaultPrevented).toBe(false);
  });
});
