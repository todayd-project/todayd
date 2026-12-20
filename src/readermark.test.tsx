// @vitest-environment jsdom
//
// The reader's place mark on a phone (Reader.tsx): a thin scrollbar's thumb
// over the text's right edge, which a phone doesn't draw itself (the
// developer, 2026-12-10: "I want to know my reading progress, but there is
// nothing really shown").

import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const meta = { url: "https://essays.example/p/an-essay", title: "An Essay", site: "Example Review", author: "A. Writer", published: "2026-12-04", kept: "2026-12-05", read: null, words: 2500, from: null, paid: false, also: [], lost: 0, web: false };
vi.mock("./api", () => ({
  isApiError: () => false,
  api: {
    articles: () => Promise.resolve([]),
    readArticle: (name: string) => Promise.resolve({ name, file: { content: "The words.\n", line_ending: "lf", mtime: 1 }, meta, minutes: 10 }),
    articleLinks: () => Promise.resolve([]),
    setArticleRead: () => Promise.resolve(),
  },
}));
vi.mock("./Editor", () => ({ Editor: () => <div /> }));
vi.mock("./device", async (actual) => ({ ...(await actual<typeof import("./device")>()), isPhone: true }));
const { ReaderLayer, placeMark } = await import("./Reader");

it("is as long as the share of the text in sight, and as far down as I have read", () => {
  // A text ten windows long: a tenth of the window, at the top, the middle and the end.
  expect(placeMark(0, 600, 6000)).toEqual({ top: 0, height: 60 });
  expect(placeMark(2700, 600, 6000)).toEqual({ top: 270, height: 60 });
  expect(placeMark(5400, 600, 6000)).toEqual({ top: 540, height: 60 });
});

it("is never a speck, never past the window's ends, and not there for a text that fits", () => {
  expect(placeMark(0, 600, 120000)).toEqual({ top: 0, height: 28 });
  expect(placeMark(119400, 600, 120000)).toEqual({ top: 572, height: 28 });
  // Pulled past an end, as a phone's scroll bounces.
  expect(placeMark(-40, 600, 6000)!.top).toBe(0);
  expect(placeMark(5500, 600, 6000)!.top).toBe(540);
  expect(placeMark(0, 600, 600)).toBeNull();
  expect(placeMark(0, 600, 300)).toBeNull();
});

it("follows the article as it is scrolled, taking no touch", async () => {
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  await act(async () =>
    root.render(<ReaderLayer stack={[{ article: "An Essay" }]} onBack={() => {}} onOpen={() => {}} onReplace={() => {}} dark={false} sectionView={{} as never} onSectionView={() => {}} onDayLink={() => {}} onFileLink={() => {}} onOpenFrom={() => {}} onQuote={() => {}} onError={() => {}} />),
  );
  await act(async () => new Promise((r) => setTimeout(r, 0)));
  const box = host.querySelector<HTMLElement>("[data-reader-scroll]")!;
  const mark = host.querySelector<HTMLElement>("[data-place-mark]")!;
  // jsdom lays nothing out: the text fits, so no mark.
  expect(mark.style.display).toBe("none");
  expect(mark.className).toContain("pointer-events-none");
  let top = 0;
  Object.defineProperties(box, { clientHeight: { get: () => 600 }, scrollHeight: { get: () => 6000 }, scrollTop: { get: () => top } });
  top = 2700;
  await act(async () => void box.dispatchEvent(new Event("scroll", { bubbles: true })));
  expect(mark.style.display).toBe("");
  expect(mark.style.height).toBe("60px");
  expect(mark.style.transform).toBe("translateY(270px)");
  act(() => root.unmount());
  host.remove();
});
