import { useEffect, useState } from "react";
import { api, type Prefs } from "./api";
import { setTwelveHour } from "./clock";
import { isIOS, isPhone } from "./device";

// This computer's preferences (text size, theme, colour set; prefs.rs)
// applied to the page: the theme as `data-theme` and the colour set as
// `data-palette` on <html>, which pick the colour tokens' values in
// colors.css, and the text size as the `--text-size` CSS variable, which the
// editor's font size reads, and as the page's own font size, which the rest
// of the app is sized from. Changing either restyles the open note in place.

// What is shown until the saved preferences are read. The pane's pin is off
// here though a new install has it on (prefs.rs): on, the pane would open
// before an unpinned pane's preference is read, and stay.
const DEFAULTS: Prefs = { text_size: 17, theme: "system", palette: "paper", language: "en", language_chosen: true, section_view: { hidden_by_default: false, except: [] }, wake_closed: true, clock_12: false, pane_pinned: false, days_folded: true, days_shown: 14, recent_folded: false, day_emoji: [0, 0, 0, 0, 0, 0, 0], city: "" };

/** Matches when the desktop asks for a dark look (GTK's dark preference on Linux). */
const systemDark = window.matchMedia("(prefers-color-scheme: dark)");

/** A colour of the page as Android reads one, `#rrggbb`; `null` for anything else, and the bands are left as they are. Exported for checks. */
export function barColor(css: string): string | null {
  const value = css.trim().toLowerCase();
  if (/^#[0-9a-f]{6}$/.test(value)) return value;
  const short = /^#([0-9a-f])([0-9a-f])([0-9a-f])$/.exec(value);
  return short ? `#${short[1]}${short[1]}${short[2]}${short[2]}${short[3]}${short[3]}` : null;
}

/**
 * A React hook: loads the preferences, keeps the page styled to match, and
 * returns them with a setter that saves one and applies it at once. `dark`
 * is the theme in effect, with "system" resolved.
 */
export function usePrefs(onError: (e: unknown) => void) {
  const [prefs, setPrefs] = useState<Prefs>(DEFAULTS);
  const [desktopDark, setDesktopDark] = useState(systemDark.matches);

  useEffect(() => {
    api.getPrefs().then(setPrefs).catch(onError);
    // Follow the desktop switching between light and dark while running.
    const onChange = () => setDesktopDark(systemDark.matches);
    systemDark.addEventListener("change", onChange);
    return () => systemDark.removeEventListener("change", onChange);
  }, []);

  const dark = prefs.theme === "system" ? desktopDark : prefs.theme === "dark";
  // Set while rendering, so what this render draws already uses it (clock.ts).
  setTwelveHour(prefs.clock_12);
  useEffect(() => {
    const root = document.documentElement;
    root.dataset.theme = dark ? "dark" : "light";
    root.dataset.palette = prefs.palette;
    root.style.setProperty("--text-size", `${prefs.text_size}px`);
    // The app's own text follows: the page's size is the note's, and all else is sized from it in
    // rem (the developer on the Mac, 2026-12-07: the menus didn't change). A phone's too, since
    // its web view no longer takes the phone's font scale (MainActivity.kt; the developer,
    // 2026-12-22: the note grew with the setting and the pane's lists of days and notes stayed small).
    root.style.fontSize = `${prefs.text_size}px`;
    // On a phone the room around the text stays as it is at any size: Tailwind's padding, gaps
    // and widths are multiples of `--spacing`, a quarter rem, so held at 4px they don't grow with
    // the letters (the developer, 2026-12-23: the pane's rows stood further apart since the page's
    // size followed the setting). A computer's grow with its text, as since 2026-12-07.
    // And a list's row there is 32px, a finger's (`--row`, index.css).
    if (isPhone) {
      root.style.setProperty("--spacing", "4px");
      root.style.setProperty("--row", "32px");
      // And the search field, with Today's row, 40px (`--field`, index.css).
      root.style.setProperty("--field", "40px");
      // The bands behind the phone's own bars take the page's colour (`MainActivity.kt`, `Bars`).
      const bars = (window as { TodaydBars?: { set(color: string, dark: boolean): void } }).TodaydBars;
      const color = barColor(getComputedStyle(root).getPropertyValue("--color-bg"));
      if (bars && color) bars.set(color, dark);
      if (isIOS && color) void api.setBars(color, prefs.theme).catch(() => {});
    }
  }, [dark, prefs.theme, prefs.palette, prefs.text_size]);

  async function setPref<K extends keyof Prefs>(key: K, value: Prefs[K]) {
    // Shown at once; the saved values come back from Rust.
    setPrefs((p) => ({ ...p, [key]: value }));
    try {
      setPrefs(await api.setPref(key, value));
    } catch (e) {
      onError(e);
      api.getPrefs().then(setPrefs).catch(() => {});
    }
  }

  /** Sets the weather's city, looked up by its name; rejects, with nothing changed, when none is found (the field says so). */
  async function setCity(city: string) {
    setPrefs(await api.setCity(city));
  }

  return { prefs, dark, setPref, setCity };
}
