import { Fragment, type ReactNode } from "react";
import ko from "../core/locales/ko.json";

// The app's words in another language. The English text is the key, as in
// gettext: `t("Keep my version")` gives the catalog's line for it in the
// language in use, and the English itself where the catalog has none. So a
// word that reads better in English (Pod, Markdown) is simply not in the
// catalog, and English needs no catalog at all.
//
// The one catalog, `core/locales/ko.json`, is shared with Rust
// (`todayd_core::locale`), which words the few things the page doesn't draw
// (an image's native menu). `i18n.test.ts` holds the catalog to the source:
// every key is a text some `t`, `tr` or `msg` still names, with the same
// `{placeholders}`.
//
// The language is this device's preference (`language` in prefs.rs): English
// (until one is chosen), Korean, or the system's. It is set once, before the first render (main.tsx),
// and a change reloads the page, so nothing drawn has to follow it: a
// CodeMirror widget and a constant can call `t` like a component does.

export type Language = "en" | "ko";
/** What the preference holds: a language, or `system` for the device's. */
export type LanguageChoice = Language | "system";

const CATALOGS: Record<Language, Record<string, string>> = { en: {}, ko };

let language: Language = "en";

/** The language for a choice: `system` is Korean on a device set to Korean, English on any other. */
export function resolveLanguage(choice: LanguageChoice, system: string = navigator.language): Language {
  if (choice !== "system") return choice;
  return system.toLowerCase().startsWith("ko") ? "ko" : "en";
}

/** Sets the language everything after is worded in. Called before the first render; tests call it too. */
export function setLanguage(choice: LanguageChoice) {
  language = resolveLanguage(choice);
  document.documentElement.lang = language;
}

/** The language in use. */
export function currentLanguage(): Language {
  return language;
}

/**
 * The locale for dates and numbers (`toLocaleDateString(locale(), …)`): Korean's
 * in Korean, and in English the one the call was written with (`en-US` unless given).
 */
export function locale(english: string = "en-US"): string {
  return language === "ko" ? "ko-KR" : english;
}

type Values = Record<string, string | number>;

/** Whether a word ends in a consonant as Korean reads it (받침), which picks the particle after it; `rieul` tells ㄹ apart, for 으로/로. */
function finalConsonant(word: string): { has: boolean; rieul: boolean } {
  const last = word.trim().replace(/[)"'”’\]]+$/, "").slice(-1);
  const code = last.charCodeAt(0);
  if (code >= 0xac00 && code <= 0xd7a3) {
    const jong = (code - 0xac00) % 28;
    return { has: jong !== 0, rieul: jong === 8 };
  }
  // A digit, by its Korean reading: 영, 일, 삼, 육, 칠, 팔 end in a consonant, and 일, 칠, 팔 in ㄹ.
  if (/[0-9]/.test(last)) return { has: "013678".includes(last), rieul: "178".includes(last) };
  // Latin letters, by how the letter's sound is usually written: l, m, n, r… close the syllable.
  if (/[a-z]/i.test(last)) return { has: "lmnr".includes(last.toLowerCase()), rieul: "lr".includes(last.toLowerCase()) };
  return { has: false, rieul: false };
}

/** The form of a particle pair (`을/를`, `이/가`, `은/는`, `과/와`, `으로/로`, `이에요/예요`…) that follows `word`: the first after a final consonant, the second after a vowel. */
export function particle(word: string, pair: string): string {
  const [closed, open] = pair.split("/");
  if (open === undefined) return pair;
  const { has, rieul } = finalConsonant(word);
  // 으로 only after a consonant other than ㄹ: 서울로, 부산으로.
  if (closed === "으로") return has && !rieul ? closed : open;
  return has ? closed : open;
}

/** Fills `{name}` and `{name:을/를}` (the value, then the particle that follows it) in `text`. */
function fill(text: string, values: Values | undefined): string {
  if (!values) return text;
  return text.replace(/\{(\w+)(?::([^}]+))?\}/g, (whole, name: string, pair?: string) => {
    if (!(name in values)) return whole;
    const value = String(values[name]);
    return pair ? value + particle(value, pair) : value;
  });
}

/**
 * `text` in the language in use, its `{placeholders}` filled from `values`.
 * The English text is the key and what shows where the catalog has no line.
 * A Korean line may ask for the particle after a value: `{name:을/를}`.
 */
export function t(text: string, values?: Values): string {
  return fill(CATALOGS[language][text] ?? text, values);
}

/**
 * As `t`, for a word that means two things in two places, which Korean says
 * differently ("Open" on a button, and over the journal that is open): the
 * `context` says which, and the catalog's key is `text|context`. English
 * shows the text alone.
 */
export function tc(text: string, context: string, values?: Values): string {
  return fill(CATALOGS[language][`${text}|${context}`] ?? text, values);
}

/**
 * Marks a text for the catalog without wording it yet, and returns it as it
 * is: for a constant made before the language is known, or a table of
 * labels, whose user then calls `t(label)` as it draws.
 */
export function msg(text: string): string {
  return text;
}

/**
 * As `t`, for a sentence with elements inside: each `{name}` is replaced by
 * the node of that name, so a link or a bold word lands where the language
 * puts it. `tr("See {link} for more.", { link: <a …>{t("the guide")}</a> })`.
 */
export function tr(text: string, nodes: Record<string, ReactNode>): ReactNode {
  const line = CATALOGS[language][text] ?? text;
  const parts = line.split(/(\{\w+(?::[^}]+)?\})/);
  return (
    <>
      {parts.map((part, i) => {
        const found = /^\{(\w+)(?::([^}]+))?\}$/.exec(part);
        if (!found || !(found[1] in nodes)) return <Fragment key={i}>{part}</Fragment>;
        const node = nodes[found[1]];
        // A particle can only be picked for text; after an element it is left out.
        const after = found[2] && (typeof node === "string" || typeof node === "number") ? particle(String(node), found[2]) : "";
        return (
          <Fragment key={i}>
            {node}
            {after}
          </Fragment>
        );
      })}
    </>
  );
}
