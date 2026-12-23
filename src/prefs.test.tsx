// @vitest-environment jsdom
//
// This computer's preferences applied to the page (prefs.ts): the text size
// is the note's, and on a computer the size all of the app's own text is
// worked out from.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";

let phone = false;
vi.mock("./device", () => ({
  get isPhone() {
    return phone;
  },
}));
let saved = { text_size: 16, theme: "dark", palette: "sunrise", clock_12: false };
vi.mock("./api", () => ({
  api: {
    getPrefs: () => Promise.resolve(saved),
    setPref: (key: string, value: unknown) => Promise.resolve((saved = { ...saved, [key]: value })),
  },
}));
window.matchMedia ??= (() => ({ matches: false, addEventListener: () => {}, removeEventListener: () => {} })) as unknown as typeof window.matchMedia;
const { usePrefs } = await import("./prefs");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let setPref: ReturnType<typeof usePrefs>["setPref"];
function Page() {
  setPref = usePrefs(() => {}).setPref;
  return null;
}

let root: Root;
async function open() {
  root = createRoot(document.body.appendChild(document.createElement("div")));
  await act(async () => root.render(<Page />));
}
afterEach(() => {
  act(() => root.unmount());
  document.documentElement.removeAttribute("style");
  saved = { ...saved, text_size: 16 };
});

const page = () => document.documentElement.style;

describe("the text size", () => {
  it("is the note's and, on a computer, the app's own: its menus and panes follow", async () => {
    phone = false;
    await open();
    expect([page().getPropertyValue("--text-size"), page().fontSize]).toEqual(["16px", "16px"]);
    await act(async () => setPref("text_size", 20));
    expect([page().getPropertyValue("--text-size"), page().fontSize]).toEqual(["20px", "20px"]);
  });

  it("is the app's own on a phone too: its panes, bars and settings follow the note", async () => {
    phone = true;
    await open();
    await act(async () => setPref("text_size", 20));
    expect([page().getPropertyValue("--text-size"), page().fontSize]).toEqual(["20px", "20px"]);
  });

  it("leaves the room around a phone's text as it is, and a computer's growing with it", async () => {
    phone = false;
    await open();
    expect([page().getPropertyValue("--spacing"), page().getPropertyValue("--row")]).toEqual(["", ""]);
    phone = true;
    await act(async () => setPref("text_size", 20));
    expect([page().getPropertyValue("--spacing"), page().getPropertyValue("--row")]).toEqual(["4px", "32px"]);
    page().removeProperty("--spacing");
    page().removeProperty("--row");
  });
});
