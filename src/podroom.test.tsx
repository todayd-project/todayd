// @vitest-environment jsdom
//
// A pod's room in settings and in the footer: a quiet row while there is
// room, a warning from 90%, and at 100% what stops and what goes on.

import { act } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, it, vi } from "vitest";
import type { PodRoom } from "./api";

let said: PodRoom | null = null;
let asked = 0;
vi.mock("./api", () => ({ api: { podRoom: () => (asked++, Promise.resolve(said)) } }));
const { StorageRow, roomWord, usePodRoom } = await import("./PodRoom");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const GB = 1 << 30;
const fine: PodRoom = { used: 535 << 20, room: 5 * GB, percent: 10, words: "535 MB of 5 GB", level: "fine" };
const nearly: PodRoom = { used: 4.6 * GB, room: 5 * GB, percent: 92, words: "4.6 GB of 5 GB", level: "nearly" };
const full: PodRoom = { used: 5 * GB, room: 5 * GB, percent: 100, words: "5 GB of 5 GB", level: "full" };

async function shown(room: PodRoom | null) {
  const host = document.createElement("div");
  const root = createRoot(host);
  await act(async () => root.render(<StorageRow room={room} />));
  return host;
}

describe("a pod's room", () => {
  it("is a quiet row with what is taken while there is room", async () => {
    const host = await shown(fine);
    // No percent and no bar until they mean something.
    expect(host.textContent).toBe("Storage535 MB of 5 GB");
    expect(host.querySelector("[role=progressbar]")).toBeNull();
    expect(host.querySelector(".text-danger")).toBeNull();
    expect(roomWord(fine)).toBeNull();
  });

  it("warns from 90% and says what happens when it is full", async () => {
    const host = await shown(nearly);
    expect(host.querySelector("[data-pod-room]")?.getAttribute("data-pod-room")).toBe("nearly");
    expect(host.textContent).toContain("Nearly full. When it is, new photos and files stay on this device only.");
    expect(host.querySelector(".text-danger")?.textContent).toBe("4.6 GB of 5 GB · 92%");
    expect(host.querySelector("[role=progressbar]")?.getAttribute("aria-valuenow")).toBe("92");
    expect(roomWord(nearly)).toBe("Storage 92% full");
  });

  it("says at 100% what stops and what still syncs", async () => {
    const host = await shown(full);
    expect(host.textContent).toContain("Full: new photos and files stay on this device only. Your writing still syncs. Delete photos or files to make room.");
    expect(roomWord(full)).toBe("Storage full");
  });

  it("shows nothing for a pod with no limit or not yet counted", async () => {
    expect((await shown(null)).innerHTML).toBe("");
    expect(roomWord(null)).toBeNull();
  });

  it("asks the pod only while one is connected and in reach", async () => {
    const seen: (PodRoom | null)[] = [];
    function Probe({ active }: { active: boolean }) {
      seen.push(usePodRoom(active));
      return null;
    }
    const root = createRoot(document.createElement("div"));
    said = nearly;
    asked = 0;
    await act(async () => root.render(<Probe active={false} />));
    expect(asked).toBe(0);
    await act(async () => root.render(<Probe active={true} />));
    expect(asked).toBe(1);
    expect(seen.at(-1)).toEqual(nearly);
    // Out of reach: its last word isn't kept as if it were now.
    await act(async () => root.render(<Probe active={false} />));
    expect(seen.at(-1)).toBeNull();
  });
});
