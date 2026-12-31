import { useEffect } from "react";
import type { Prefs } from "./api";

/**
 * The first thing a new install shows: which language the app's words are
 * in, asked once, before the welcome screen and the tutorial (the developer,
 * 2027-01-01). Shown while no language has been chosen on this device
 * (`language_chosen`, prefs.rs); main.tsx draws it in the app's place, saves
 * the answer and only then loads the app, already in that language.
 *
 * It is worded in both languages, each choice in its own, since which one
 * the reader has is what is being asked. The choice stays in settings
 * (Appearance, Language).
 */
export const LANGUAGE_CHOICES: [language: "en" | "ko", name: string][] = [
  ["en", "English"],
  ["ko", "한국어"],
];

export function LanguagePick({ prefs, onPick }: { prefs: Prefs; onPick: (language: "en" | "ko") => void }) {
  // The app isn't there yet to style the page (`usePrefs`): the saved look, so the screen after is the same.
  useEffect(() => {
    const root = document.documentElement;
    const dark = prefs.theme === "system" ? window.matchMedia("(prefers-color-scheme: dark)").matches : prefs.theme === "dark";
    root.dataset.theme = dark ? "dark" : "light";
    root.dataset.palette = prefs.palette;
    root.style.fontSize = `${prefs.text_size}px`;
  }, [prefs.theme, prefs.palette, prefs.text_size]);

  return (
    <div className="flex h-full flex-col items-center justify-center gap-4 bg-bg px-4 text-fg">
      <h1 className="text-2xl font-semibold">Todayd</h1>
      <p className="text-muted">
        <span lang="en">Choose your language</span> · <span lang="ko">언어를 선택하세요</span>
      </p>
      <div role="group" aria-label="Language · 언어" className="flex w-full max-w-xs flex-col gap-2">
        {LANGUAGE_CHOICES.map(([language, name]) => (
          <button key={language} type="button" lang={language} className="rounded border border-line px-4 py-2.5 text-lg hover:bg-hover" onClick={() => onPick(language)}>
            {name}
          </button>
        ))}
      </div>
    </div>
  );
}
