// @vitest-environment jsdom
//
// A shortcut's words on a Mac and elsewhere (keys.ts).

import { describe, expect, it } from "vitest";
import { keysHere } from "./keys";

describe("a shortcut's words", () => {
  it("are as written anywhere but a Mac", () => {
    expect(keysHere("Ctrl+Shift+Enter", false)).toBe("Ctrl+Shift+Enter");
  });

  it("are a Mac's own on a Mac, in a sentence too", () => {
    expect(keysHere("Ctrl+B", true)).toBe("⌘B");
    expect(keysHere("Ctrl+Shift+Enter", true)).toBe("⇧⌘Enter");
    expect(keysHere("Alt+Enter", true)).toBe("⌥Enter");
    expect(keysHere("Ctrl+Z / Ctrl+Shift+Z", true)).toBe("⌘Z / ⇧⌘Z");
    expect(keysHere("Ctrl+click", true)).toBe("⌘click");
    expect(keysHere("Write a reply (Ctrl+Enter)", true)).toBe("Write a reply (⌘Enter)");
    expect(keysHere("Tab / Shift+Tab", true)).toBe("Tab / Shift+Tab");
  });
});
