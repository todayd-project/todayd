// @vitest-environment jsdom
//
// The language asked at a new install's first start (LanguagePick.tsx):
// worded in both languages, each choice in its own, and the page in the
// saved look while the app isn't there to style it.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Prefs } from "./api";
import { LanguagePick } from "./LanguagePick";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const prefs = { text_size: 18, theme: "dark", palette: "slate", language: "en", language_chosen: false } as Prefs;
let root: Root;
let host: HTMLElement;

beforeEach(() => {
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

describe("the language asked at the first start", () => {
  it("offers English and Korean, each in itself, and asks in both", () => {
    act(() => root.render(<LanguagePick prefs={prefs} onPick={() => {}} />));
    expect([...host.querySelectorAll("button")].map((b) => [b.lang, b.textContent])).toEqual([
      ["en", "English"],
      ["ko", "한국어"],
    ]);
    expect(host.querySelector("p")?.textContent).toBe("Choose your language · 언어를 선택하세요");
  });

  it("answers with the language picked", () => {
    const onPick = vi.fn();
    act(() => root.render(<LanguagePick prefs={prefs} onPick={onPick} />));
    act(() => host.querySelectorAll("button")[1].click());
    expect(onPick).toHaveBeenCalledExactlyOnceWith("ko");
  });

  it("is drawn in the saved look", () => {
    act(() => root.render(<LanguagePick prefs={prefs} onPick={() => {}} />));
    const page = document.documentElement;
    expect([page.dataset.theme, page.dataset.palette, page.style.fontSize]).toEqual(["dark", "slate", "18px"]);
  });
});
