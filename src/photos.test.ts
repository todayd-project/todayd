// @vitest-environment jsdom
//
// A phone's photos, up to Rust (attachments.rs): their size, and one that
// can't be kept not stopping the others. Redrawing itself needs a real
// webview's canvas, and was tried on the phone (docs/areas/attachments.md).

import { describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { addPhotos, photoSize } from "./images";

// api.ts listens for Tauri events as it loads; there is no Tauri here.
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => {}) }));

const file = (name: string) => new File(["bytes"], name, { type: "image/png" });

describe("photoSize", () => {
  it("fits the longest side and keeps the shape", () => {
    expect(photoSize(4080, 3072)).toEqual({ width: 2048, height: 1542 });
    expect(photoSize(3072, 4080)).toEqual({ width: 1542, height: 2048 });
  });

  it("doesn't enlarge", () => {
    expect(photoSize(800, 600)).toEqual({ width: 800, height: 600 });
  });
});

describe("addPhotos", () => {
  it("keeps what it can and names the rest", async () => {
    const kept = { path: "attachments/2026-11-03/a.png", markdown: "![a](attachments/2026-11-03/a.png)" };
    const add = vi.spyOn(api, "addImageData");
    add.mockResolvedValueOnce(kept);
    add.mockRejectedValueOnce({ kind: "not_image", message: "Only images" });
    add.mockRejectedValueOnce({ kind: "io", message: "Disk full" });
    const result = await addPhotos("2026-11-03", [file("a.png"), file("b.heic"), file("c.png")]);
    expect(result).toEqual({ added: [kept], refused: ["b.heic (only PNG, JPEG, GIF, WebP and SVG images can be added)", "c.png (Disk full)"] });
    expect(add.mock.calls[0]).toEqual(["2026-11-03", "a.png", btoa("bytes")]);
  });
});
