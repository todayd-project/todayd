// @vitest-environment jsdom
//
// This computer's preferences applied to the page (prefs.ts): the text size
// is the note's, and on a computer the size all of the app's own text is
// worked out from.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";

let phone = false;
let ios = false;
const bars: [string, string][] = [];
vi.mock("./device", () => ({
  get isPhone() {
    return phone;
  },
  get isIOS() {
    return ios;
  },
}));
let saved = { text_size: 16, theme: "dark", palette: "sunrise", clock_12: false };
vi.mock("./api", () => ({
  api: {
    setBars: (color: string, theme: string) => Promise.resolve(void bars.push([color, theme])),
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
    expect([page().getPropertyValue("--spacing"), page().getPropertyValue("--row"), page().getPropertyValue("--field")]).toEqual(["4px", "32px", "40px"]);
    page().removeProperty("--spacing");
    page().removeProperty("--row");
    page().removeProperty("--field");
  });
});

describe("the bands behind a phone's own bars", () => {
  it("take the page's colour and say whether it is dark, at the start and at a change of theme", async () => {
    const { barColor } = await import("./prefs");
    expect([barColor(" #FBFAF8 "), barColor("#fff"), barColor("rgb(1 2 3)"), barColor("")]).toEqual(["#fbfaf8", "#ffffff", null, null]);
    const told: [string, boolean][] = [];
    (window as { TodaydBars?: unknown }).TodaydBars = { set: (color: string, dark: boolean) => told.push([color, dark]) };
    try {
      phone = true;
      document.documentElement.style.setProperty("--color-bg", "#1f1e1d");
      await open();
      expect(told.at(-1)).toEqual(["#1f1e1d", true]);
      document.documentElement.style.setProperty("--color-bg", "#fbfaf8");
      await act(async () => setPref("theme", "light"));
      expect(told.at(-1)).toEqual(["#fbfaf8", false]);
    } finally {
      delete (window as { TodaydBars?: unknown }).TodaydBars;
      saved = { ...saved, theme: "dark" };
    }
  });

  it("are Rust's to paint on an iPhone, which hears the theme chosen, the phone's own too", async () => {
    phone = ios = true;
    try {
      document.documentElement.style.setProperty("--color-bg", "#1f1e1d");
      await open();
      expect(bars.at(-1)).toEqual(["#1f1e1d", "dark"]);
      // To "system" from the same look: nothing changes on the page, and the phone must still be told.
      await act(async () => setPref("theme", "light"));
      await act(async () => setPref("theme", "system"));
      expect(bars.at(-1)?.[1]).toBe("system");
    } finally {
      ios = false;
      saved = { ...saved, theme: "dark" };
    }
  });
});
