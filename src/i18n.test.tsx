// @vitest-environment jsdom
//
// The app's words in another language (i18n.tsx): the language chosen, a text
// and its Korean line, the particle after a value, and the catalog held to
// the source.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it } from "vitest";
import ko from "../core/locales/ko.json";
import { currentLanguage, locale, msg, particle, resolveLanguage, setLanguage, t, tc, tr } from "./i18n";

afterEach(() => setLanguage("en"));

/** The `{placeholders}` of a line, without the particle asked after one, sorted. */
const placeholders = (line: string) => [...new Set([...line.matchAll(/\{(\w+)(?::[^}]+)?\}/g)].map((found) => found[1]))].sort();

describe("the language", () => {
  it("follows the device only when asked to: Korean on one set to Korean, English on any other", () => {
    expect(resolveLanguage("system", "ko-KR")).toBe("ko");
    expect(resolveLanguage("system", "ko")).toBe("ko");
    expect(resolveLanguage("system", "en-US")).toBe("en");
    expect(resolveLanguage("system", "ja-JP")).toBe("en");
    expect(resolveLanguage("en", "ko-KR")).toBe("en");
    expect(resolveLanguage("ko", "en-US")).toBe("ko");
  });

  it("is said on the page, and picks the dates' locale", () => {
    setLanguage("ko");
    expect([currentLanguage(), document.documentElement.lang, locale(), locale("en-GB")]).toEqual(["ko", "ko", "ko-KR", "ko-KR"]);
    setLanguage("en");
    expect([currentLanguage(), document.documentElement.lang, locale(), locale("en-GB")]).toEqual(["en", "en", "en-US", "en-GB"]);
  });
});

describe("t", () => {
  it("gives the English itself in English, placeholders filled", () => {
    expect(t("Language")).toBe("Language");
    expect(t("{n} of {limit} made up", { n: 3, limit: "9" })).toBe("3 of 9 made up");
    expect(msg("Language")).toBe("Language");
  });

  it("gives the catalog's line in Korean, and the English where it has none", () => {
    setLanguage("ko");
    expect(t("Language")).toBe("언어");
    expect(t("A text no catalog will ever hold, {n}", { n: 2 })).toBe("A text no catalog will ever hold, 2");
  });

  it("words one text two ways by its context, and in English shows the text alone", () => {
    expect(tc("Open", "the journal that is open")).toBe("Open");
    setLanguage("ko");
    expect([t("Open"), tc("Open", "the journal that is open")]).toEqual(["열기", "열린 저널"]);
  });

  it("leaves a placeholder it has no value for as it is", () => {
    expect(t("{a} and {b}", { a: "x" })).toBe("x and {b}");
  });
});

describe("a particle after a value", () => {
  it("follows the word's last sound", () => {
    expect([particle("노트", "을/를"), particle("계획", "을/를")]).toEqual(["를", "을"]);
    expect([particle("오늘", "이/가"), particle("저널", "은/는"), particle("메모", "과/와")]).toEqual(["이", "은", "와"]);
    // 으로 after a consonant other than ㄹ.
    expect([particle("부산", "으로/로"), particle("서울", "으로/로"), particle("제주", "으로/로")]).toEqual(["으로", "로", "로"]);
    // Digits by their Korean reading, Latin letters by their sound, a closing quote or bracket skipped.
    expect([particle("3", "이/가"), particle("2", "이/가"), particle("Plan", "을/를"), particle("Idea", "을/를"), particle("“계획”", "을/를")]).toEqual(["이", "가", "을", "를", "을"]);
  });

  it("is written in a line as {name:을/를}", () => {
    setLanguage("ko");
    // No such key: the text itself is the line, which is enough to see the filling.
    expect(t("{name:을/를} 지울까요?", { name: "노트" })).toBe("노트를 지울까요?");
    expect(t("{name:을/를} 지울까요?", { name: "계획" })).toBe("계획을 지울까요?");
  });
});

describe("tr", () => {
  it("puts each element where the sentence names it", () => {
    expect(renderToStaticMarkup(<p>{tr("See {link} for {n} more.", { link: <a href="#x">the guide</a>, n: 2 })}</p>)).toBe('<p>See <a href="#x">the guide</a> for 2 more.</p>');
  });
});

describe("the catalog", () => {
  const src = join(__dirname);
  const sources = readdirSync(src)
    .filter((name) => /\.tsx?$/.test(name) && !name.includes(".test."))
    .map((name) => readFileSync(join(src, name), "utf8"));
  // What Rust words from the same catalog: an image's native menu, and a day's row in counts.
  const rust = readFileSync(join(src, "../src-tauri/src/menu.rs"), "utf8") + readFileSync(join(src, "../core/src/daystats.rs"), "utf8");

  /** Every text the source hands to `t`, `tr` or `msg` as a literal. */
  const named = new Set<string>();
  for (const source of sources) {
    for (const found of source.matchAll(/\b(?:t|tr|msg)\(\s*("(?:[^"\\\n]|\\.)*"|`[^`$]*`)/g)) {
      const literal = found[1];
      named.add(literal.startsWith("`") ? literal.slice(1, -1) : (JSON.parse(literal) as string));
    }
    // A word with its context (`tc`): the key is `text|context`.
    for (const found of source.matchAll(/\btc\(\s*("(?:[^"\\\n]|\\.)*")\s*,\s*("(?:[^"\\\n]|\\.)*")/g)) named.add(`${JSON.parse(found[1]) as string}|${JSON.parse(found[2]) as string}`);
  }
  for (const found of rust.matchAll(/"((?:[^"\\\n]|\\.)*)"/g)) named.add(found[1]);

  // A line with the text it is for: a key's context, after `|`, is not part of the text.
  const lines = Object.entries(ko as Record<string, string>).map(([key, line]) => [key.split("|")[0], line, key] as const);

  it("has a line only for a text the source still names", () => {
    expect(lines.map(([, , key]) => key).filter((key) => !named.has(key))).toEqual([]);
  });

  it("keeps each text's placeholders, and says something else than the English", () => {
    const wrong = lines.filter(([text, line]) => line.trim() === "" || line === text || placeholders(text).join() !== placeholders(line).join());
    expect(wrong.map(([text]) => text)).toEqual([]);
  });

  it("keeps a text's edges: a line starts and ends with a space, or with …, where its text does", () => {
    const wrong = lines.filter(([text, line]) => /^\s/.test(text) !== /^\s/.test(line) || /\s$/.test(text) !== /\s$/.test(line) || text.endsWith("…") !== line.endsWith("…"));
    expect(wrong.map(([text]) => text)).toEqual([]);
  });
});
