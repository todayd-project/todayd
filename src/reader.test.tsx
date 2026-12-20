// @vitest-environment jsdom
//
// The reader (docs/epics/reader.md, Reader.tsx): an article's page, the
// list of articles, and a page fetched at my asking. What an article is and
// which pages are kept are Rust's and the pod's; here the reader is given
// what the commands would answer.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Article, ArticlePage } from "./api";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const article = (name: string, more: Partial<Article> = {}): Article => ({ name, url: `https://essays.example/p/${name.toLowerCase().replace(/ /g, "-")}`, title: name, site: "Example Review", author: "A. Writer", published: "2026-12-04", kept: "2026-12-05", read: null, words: 2500, from: null, paid: false, also: [], lost: 0, web: false, minutes: 11, ...more });

let all: Article[];
let calls: string[];
let keep: () => Promise<{ name?: string; why?: string }>;

vi.mock("./api", () => ({
  isApiError: (e: unknown) => typeof e === "object" && e !== null && "kind" in e,
  api: {
    articles: () => Promise.resolve(all.map((a) => ({ ...a }))),
    keptArticles: () => Promise.resolve(Object.fromEntries(all.map((a) => [a.url.replace(/^https:\/\//, ""), a.name]))),
    readablePages: () => Promise.resolve([]),
    webArticles: () => Promise.resolve(all.filter((a) => a.web).map((a) => a.name)),
    readArticle: (name: string) => {
      const found = all.find((a) => a.name === name);
      if (!found) return Promise.reject({ kind: "not_found", message: "No such article" });
      const { name: _, minutes, ...meta } = found;
      return Promise.resolve({ name, file: { content: `The words of ${name}.\n`, line_ending: "lf", mtime: 1 }, meta, minutes } satisfies ArticlePage);
    },
    articleLinks: (name: string) => Promise.resolve(name === "An Essay" ? [{ path: "notes/Essays.md", title: "Essays", index: false, archived: false, color: null }, { path: "2026-12-04.md", title: "Friday, December 4", index: false, archived: false, color: null }] : []),
    setArticleRead: (name: string, read: boolean) => {
      calls.push(`read ${name} ${read}`);
      all = all.map((a) => (a.name === name ? { ...a, read: read ? "2026-12-06" : null } : a));
      return Promise.resolve();
    },
    deleteArticle: (name: string) => {
      calls.push(`delete ${name}`);
      all = all.filter((a) => a.name !== name);
      return Promise.resolve();
    },
    keepArticle: (url: string) => {
      calls.push(`keep ${url}`);
      return keep();
    },
    openLink: (link: string) => {
      calls.push(`browser ${link}`);
      return Promise.resolve();
    },
  },
}));
// The article's text is the editor's to draw (Editor.tsx, in its article mode): here, its words.
vi.mock("./Editor", () => ({ Editor: ({ file, article }: { file: { content: string }; article?: string }) => <div data-editor={article}>{file.content}</div> }));
vi.mock("./dialog", () => ({ ask: () => Promise.resolve(true) }));

const { ReaderLayer } = await import("./Reader");
type Reading = import("./Reader").Reading;

let root: Root;
let host: HTMLDivElement;
let stack: Reading[];

/** Draws the reader for `stack`, or the page under it once the stack is empty. A press that changes the stack draws again, inside the press's own `act`. */
const draw = () =>
  root.render(
    stack.length ? (
      <ReaderLayer
        stack={stack}
        onBack={() => ((stack = stack.slice(0, -1)), draw())}
        onOpen={(next) => ((stack = [...stack, next]), draw())}
        onReplace={(next) => ((stack = [...stack.slice(0, -1), next]), draw())}
        dark={false}
        sectionView={{} as never}
        onSectionView={() => {}}
        onDayLink={() => {}}
        onFileLink={() => {}}
        onOpenFrom={(path) => calls.push(`from ${path}`)}
        onQuote={(text) => calls.push(`quote ${text}`)}
        onSearch={() => calls.push("search")}
        onError={(message) => calls.push(`error ${message}`)}
      />
    ) : (
      <p>the page</p>
    ),
  );
const render = () => act(async () => draw());
const settle = () => act(async () => new Promise((r) => setTimeout(r, 0)));
/** Each match's words, a space between its parts (a row's title and its line are blocks: no space is written between them). */
const words = (e: Element): string => (e.children.length ? [...e.childNodes].map((n) => (n instanceof Element ? words(n) : (n.textContent ?? ""))).join(" ") : (e.textContent ?? ""));
const text = (selector: string) => [...host.querySelectorAll(selector)].map((e) => words(e).replace(/\s+/g, " ").trim());
const press = async (selector: string, n = 0) => {
  await act(async () => host.querySelectorAll<HTMLElement>(selector)[n].click());
  await settle();
};

beforeEach(() => {
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  calls = [];
  all = [article("An Essay", { from: "2026-12-04.md#23:27" }), article("Second Essay", { minutes: 9 }), article("Old Essay", { read: "2026-12-01" })];
  keep = () => Promise.resolve({ name: "Second Essay" });
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
});

describe("an article in the reader", () => {
  it("has its title, where it is from, its text, what links it and what to read next", async () => {
    stack = [{ article: "An Essay" }];
    await render();
    await settle();
    expect(text("[data-article-title]")).toEqual(["An Essay"]);
    expect(text("[data-editor]")).toEqual(["The words of An Essay."]);
    expect(host.querySelector("[data-source-page]")?.textContent).toContain("Example Review");
    expect(host.textContent).toContain("A. Writer");
    expect(host.textContent).toContain("11 min");
    expect(host.querySelector("[data-may-be-cut]")).toBeNull();
    expect(text("[data-linked-from] li")).toEqual(["Essays", "Friday, December 4"]);
    expect(text("[data-next]")).toEqual(["Next Second Essay · 9 min"]);
    // One other waits: "Next" says it, with no count beside it.
    expect(host.querySelector("[data-more]")).toBeNull();
    // Its page in the browser is the source line; a row of Linked from opens what links it.
    await press("[data-source-page]");
    await press("[data-linked-from] button", 1);
    expect(calls).toEqual(["browser https://essays.example/p/an-essay", "from 2026-12-04.md"]);
  });

  it("is read once its end has been in sight a while, and goes on to the next", async () => {
    vi.useFakeTimers();
    stack = [{ article: "An Essay" }];
    await render();
    await act(async () => vi.advanceTimersByTimeAsync(500));
    // Opened a moment ago: not read yet (one opened by mistake isn't).
    expect(calls).toEqual([]);
    await act(async () => vi.advanceTimersByTimeAsync(5000));
    expect(calls).toEqual(["read An Essay true"]);
    vi.useRealTimers();
    await settle();
    await press("[data-next]");
    expect(text("[data-article-title]")).toEqual(["Second Essay"]);
    // Back is to the article under it, then out of the reader.
    expect(text("[data-reader-back]")).toEqual(["Back"]);
    await press("[data-reader-back]");
    expect(text("[data-article-title]")).toEqual(["An Essay"]);
    expect(text("[data-reader-back]")).toEqual(["Close"]);
    await press("[data-reader-back]");
    expect(host.textContent).toBe("the page");
  });

  it("says when its page isn't free to read, and when it isn't in the journal", async () => {
    all = [article("Paid Essay", { paid: true })];
    stack = [{ article: "Paid Essay" }];
    await render();
    await settle();
    expect(text("[data-may-be-cut]")).toEqual(["· may be cut short"]);
    // The last one waiting: nothing is next, the list is one press away.
    expect(host.querySelector("[data-next]")).toBeNull();
    expect(text("[data-all]")).toEqual(["All articles"]);
  });
});

describe("the list of articles", () => {
  it("has the search field in its corner, as a day has (ASK-2); an article has none", async () => {
    stack = [{ list: true }];
    await render();
    await settle();
    await press("[data-search-field]");
    expect(calls).toContain("search");
    await press("[data-article='Second Essay'] button");
    expect(host.querySelector("[data-search-field]")).toBeNull();
  });

  it("has what waits to be read, then what is read, and opens one", async () => {
    stack = [{ list: true }];
    await render();
    await settle();
    expect(text("[data-to-read] li button:first-child")).toEqual(["An Essay Example Review · 11 min · kept 2026-12-05", "Second Essay Example Review · 9 min · kept 2026-12-05"]);
    expect(text("[data-read] li button:first-child")).toEqual(["Old Essay Example Review · 11 min · read 2026-12-01"]);
    await press("[data-article='Second Essay'] button");
    expect(text("[data-article-title]")).toEqual(["Second Essay"]);
    // From the list, the way up isn't offered again: Back is it.
    expect(host.querySelector("[data-reader-up]")).toBeNull();
    await press("[data-reader-back]");
    expect(host.querySelector("[data-article-list]")).not.toBeNull();
  });

  it("opens one whose figures couldn't be kept on the web, its saved text a press beside it", async () => {
    // The developer, 2026-12-09: a report kept with its 44 charts missing reads better on its page; the copy
    // stays for the day the page is gone.
    all = [article("A Report", { web: true, lost: 44 }), article("An Essay")];
    stack = [{ list: true }];
    await render();
    await settle();
    expect(host.querySelectorAll("[data-saved-text]").length).toBe(1);
    await press("[data-article='A Report'] button");
    expect(calls).toEqual(["browser https://essays.example/p/a-report"]);
    expect(host.querySelector("[data-article-list]")).not.toBeNull();
    await press("[data-article='A Report'] [data-saved-text]");
    expect(text("[data-article-title]")).toEqual(["A Report"]);
    expect(text("[data-figures-lost]")).toEqual(["· 44 figures not kept"]);
    await press("[data-reader-back]");
    // Any other opens here, as it did, and says nothing of figures.
    await press("[data-article='An Essay'] button");
    expect(text("[data-article-title]")).toEqual(["An Essay"]);
    expect(host.querySelector("[data-figures-lost]")).toBeNull();
  });

  it("marks one read or to read again, opens the post it came from, and deletes one after asking", async () => {
    stack = [{ list: true }];
    await render();
    await settle();
    await press("[data-article='An Essay'] button[title='Mark as read']");
    expect(text("[data-to-read] li button:first-child").length).toBe(1);
    await press("[data-article='Old Essay'] button[title='Put back to read']");
    expect(text("[data-to-read] li").length).toBe(2);
    await press("[data-article='An Essay'] button[title='The post it came from']");
    await press("[data-article='Second Essay'] button[title='Delete this article']");
    await settle();
    expect(calls).toEqual(["read An Essay true", "read Old Essay false", "from 2026-12-04.md#23:27", "delete Second Essay"]);
    expect(host.querySelector("[data-article='Second Essay']")).toBeNull();
  });

  it("says what it is for when nothing is kept", async () => {
    all = [];
    stack = [{ list: true }];
    await render();
    await settle();
    expect(host.textContent).toContain("No articles yet");
    expect(host.querySelector("[data-to-read]")).toBeNull();
  });
});

describe("an article's link", () => {
  it("is copied from its page, as its web address under its title, and says so", async () => {
    const copied: string[] = [];
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: (t: string) => (copied.push(t), Promise.resolve()) } });
    stack = [{ article: "An Essay" }];
    await render();
    await settle();
    expect(text("[data-copy-link]")).toEqual(["Copy link"]);
    await press("[data-copy-link]");
    expect(copied).toEqual(["[An Essay](https://essays.example/p/an-essay)"]);
    expect(text("[data-copy-link]")).toEqual(["Link copied"]);
  });
});

describe("an article not worth keeping", () => {
  it("is deleted from its own page, after asking, and the reader goes back a step", async () => {
    stack = [{ list: true }, { article: "Second Essay" }];
    await render();
    await settle();
    await press("[data-delete-article]");
    await settle();
    expect(calls).toEqual(["delete Second Essay"]);
    expect(stack).toEqual([{ list: true }]);
    expect(text("[data-to-read] [data-article] button:first-child")).toHaveLength(1);
  });
});

describe("a page read here at my asking", () => {
  it("is fetched by the pod, then opens as its article in the same place", async () => {
    let done: (kept: { name?: string }) => void = () => {};
    keep = () => new Promise((resolve) => (done = resolve));
    stack = [{ fetching: "https://www.essays.example/p/second-essay" }];
    await render();
    // Said to be under way, with what is being done: a line alone read as an error.
    expect(text("[data-fetching] p")).toEqual(["Fetching the page from essays.example…", "Its text and pictures are being kept in your journal as an article. It opens here in a few seconds."]);
    expect(host.querySelector("[data-fetching] .animate-spin")).not.toBeNull();
    await act(async () => done({ name: "Second Essay" }));
    await settle();
    expect(calls).toEqual(["keep https://www.essays.example/p/second-essay"]);
    expect(text("[data-article-title]")).toEqual(["Second Essay"]);
    expect(stack).toEqual([{ article: "Second Essay" }]);
  });

  it("says why a page can't be read here, with the browser one press away", async () => {
    keep = () => Promise.resolve({ why: "The page has no text to read here" });
    stack = [{ fetching: "https://shop.example/item/1" }];
    await render();
    await settle();
    await settle();
    expect(text("[data-refused]")).toEqual(["The page has no text to read here."]);
    await press("[data-reader] button:not([data-reader-back])");
    expect(calls).toEqual(["keep https://shop.example/item/1", "browser https://shop.example/item/1"]);
    expect(host.textContent).toBe("the page");
  });
});
