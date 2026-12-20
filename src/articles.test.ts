import { afterEach, describe, expect, it } from "vitest";
import { addressKey, articleFor, articleLink, articleSectionLink, asksForArticles, copyLink, opensOnWeb, plain, readableAt, readHere, sectionOf, setKept, setOnWeb, setReadable } from "./articles";
import { journalFileOf, linkKind, memoryAsked } from "./memory";
import { sectionLine } from "./passage";

afterEach(() => (setKept({}), setReadable([]), setOnWeb([])));

describe("a search for the Articles page", () => {
  it("is one by any of its names, or the start of one", () => {
    for (const query of ["Articles", "article", "artic", " reading  list ", "reading", "my reading list", "read later", "to read", "essays", "읽을거리", "아티"]) expect(asksForArticles(query), query).toBe(true);
    for (const query of ["", "art", "rea", "articles about kyoto", "riemann", "list", "읽"]) expect(asksForArticles(query), query).toBe(false);
  });
});

describe("a search for a memory file", () => {
  it("is one by any of its names, or the start of one; \"memory\" is all three", () => {
    for (const query of ["About me", "abou", "aboutme", "my profile", "내 소개"]) expect(memoryAsked(query), query).toEqual(["About me"]);
    for (const query of ["Memories", "memorie", "기억"]) expect(memoryAsked(query), query).toEqual(["Memories"]);
    for (const query of ["Facts", "fact", "my facts", "사실"]) expect(memoryAsked(query), query).toEqual(["Facts"]);
    for (const query of ["memory", "memo", "my memory"]) expect(memoryAsked(query), query).toEqual(["About me", "Memories", "Facts"]);
    for (const query of ["", "me", "mem", "fac", "facts about kyoto", "riemann"]) expect(memoryAsked(query), query).toEqual([]);
  });
});

describe("an article's link", () => {
  it("is its page's address under its title, with nothing that ends either early", () => {
    expect(articleLink("The Second Look [of] Getting Everything Right", "https://www.theessays.example/p/what-happens")).toBe("[The Second Look of Getting Everything Right](https://www.theessays.example/p/what-happens)");
    expect(articleLink("", "https://en.wikipedia.org/wiki/Rex_(terminal)")).toBe("[https://en.wikipedia.org/wiki/Rex_(terminal)](https://en.wikipedia.org/wiki/Rex_%28terminal%29)");
  });
});

describe("an address's key", () => {
  // The same cases as Rust's `articles::tests::two_addresses_of_one_page_have_one_key`.
  it("is one for every address of a page", () => {
    for (const address of [
      "https://www.theessays.example/p/what-happens",
      "http://theessays.example/p/what-happens/",
      "https://theessays.example/p/what-happens?utm_source=x&utm_medium=email",
      "https://www.theessays.example/p/what-happens#footnote-2",
      "https://m.theessays.example/p/what-happens?fbclid=abc",
    ]) {
      expect(addressKey(address), address).toBe("theessays.example/p/what-happens");
    }
    expect(addressKey("https://news.example/story?id=12&utm_campaign=a")).toBe("news.example/story?id=12");
    expect(addressKey("https://news.example/story?id=12")).not.toBe(addressKey("https://news.example/story?id=13"));
    expect(addressKey("mailto:a@example.com")).toBeNull();
    expect(addressKey("notes/A.md")).toBeNull();
  });
});

describe("a link to a kept article", () => {
  it("opens the article, however its address is written; any other web link is the web's", () => {
    setKept({ "theessays.example/p/what-happens": "What happens" });
    expect(articleFor("https://www.theessays.example/p/what-happens?utm_source=x")).toBe("What happens");
    expect(journalFileOf("http://theessays.example/p/what-happens/")).toEqual({ kind: "article", name: "What happens" });
    expect(linkKind("https://www.theessays.example/p/what-happens#notes")).toBe("article");
    expect(linkKind("https://www.theessays.example/p/another")).toBe("web");
    expect(journalFileOf("https://www.theessays.example/p/another")).toBeNull();
    expect(linkKind("mailto:a@example.com")).toBe("web");
  });

  it("is an article's too once the pod judged its page readable, and opening it keeps it", () => {
    // A page the agent read for an answer: nothing is kept until I open it.
    setReadable(["an-example-blog.substack.com/p/on-running-a-meeting", "substack.com/home/post/p-100000001"]);
    for (const address of ["https://an-example-blog.substack.com/p/on-running-a-meeting", "https://substack.com/home/post/p-100000001?utm_source=x"]) {
      expect(linkKind(address), address).toBe("article");
      expect(journalFileOf(address), address).toEqual({ kind: "page", name: address });
      expect(readableAt(address)).toBe(true);
    }
    expect(linkKind("https://substack.com/home/post/p-1")).toBe("web");
    // Kept: the article itself, by any of its addresses.
    setKept({ "an-example-blog.substack.com/p/on-running-a-meeting": "On Running a Meeting", "substack.com/home/post/p-100000001": "On Running a Meeting" });
    expect(journalFileOf("https://substack.com/home/post/p-100000001")).toEqual({ kind: "article", name: "On Running a Meeting" });
    expect(readableAt("https://an-example-blog.substack.com/p/on-running-a-meeting")).toBe(false);
  });

  it("is one by its file too, and their folder is the list", () => {
    expect(journalFileOf("articles/The%20Second%20Look.md")).toEqual({ kind: "article", name: "The Second Look" });
    expect(journalFileOf("../articles/The%20Second%20Look.md")).toEqual({ kind: "article", name: "The Second Look" });
    expect(journalFileOf("articles/")).toEqual({ kind: "articles", name: "" });
    expect(linkKind("articles/")).toBe("article");
    expect(linkKind("articles/The%20Second%20Look.md")).toBe("article");
  });
});

describe("a kept article that reads better on the web", () => {
  it("has a link that is the web's, and a copy found by its own link", () => {
    setKept({ "report.example/2026": "State of things", "essays.example/p/an-essay": "An essay" });
    setOnWeb(["State of things"]);
    const report = "https://www.report.example/2026/?utm_source=x";
    expect(articleFor(report)).toBe("State of things");
    expect(opensOnWeb(report)).toBe(true);
    expect(readHere(report)).toBeNull();
    // Drawn and opened as any web link: no book after it, the browser on a click.
    expect(linkKind(report)).toBe("web");
    expect(journalFileOf(report)).toBeNull();
    // Its copy, by the copy's own link.
    expect(copyLink("State of things")).toBe("articles/State%20of%20things.md");
    expect(journalFileOf(copyLink("State of things"))).toEqual({ kind: "article", name: "State of things" });
    // Any other kept article is read here, as it was.
    const essay = "https://essays.example/p/an-essay";
    expect([opensOnWeb(essay), readHere(essay), linkKind(essay)]).toEqual([false, "An essay", "article"]);
    expect(journalFileOf(essay)).toEqual({ kind: "article", name: "An essay" });
    // A page not kept is neither.
    expect([opensOnWeb("https://other.example/a"), readHere("https://other.example/a")]).toEqual([false, null]);
  });
});

describe("a link to an article's section", () => {
  it("is the page's web address with the heading's anchor, its words the title and the heading", () => {
    expect(articleSectionLink("The Cost of Looking", "https://example.com/looking", "Why now")).toBe("[The Cost of Looking › Why now](https://example.com/looking#why-now)");
    // The anchor a note's section has (copylink.ts's `slug`): marks left out, Korean kept.
    expect(articleSectionLink("An [essay]", "https://example.com/a_(b)#top", "What's next? 다음은")).toBe("[An essay › What's next? 다음은](https://example.com/a_%28b%29#whats-next-다음은)");
  });

  it("still finds the kept copy, and says which section", () => {
    setKept({ "example.com/looking": "The Cost of Looking" });
    expect(journalFileOf("https://example.com/looking#why-now")).toEqual({ kind: "article", name: "The Cost of Looking", anchor: "why-now" });
    expect(journalFileOf("https://example.com/looking")).toEqual({ kind: "article", name: "The Cost of Looking" });
    expect(journalFileOf("articles/The%20Cost%20of%20Looking.md#why-now")).toEqual({ kind: "article", name: "The Cost of Looking", anchor: "why-now" });
    expect(linkKind("https://example.com/looking#why-now")).toBe("article");
    expect(sectionOf("https://example.com/looking#whats-next-%EB%8B%A4%EC%9D%8C%EC%9D%80")).toBe("whats-next-다음은");
    expect(sectionOf("https://example.com/looking#")).toBeNull();
  });

  it("names a heading's line in the copy, and none for a site's own anchor", () => {
    const text = "Opening words.\n\n## Why *now*\n\nMore.\n\n### [What's next?](https://example.com/next)\n\nThe end.\n";
    expect(sectionLine(text, "why-now")).toBe(3);
    expect(sectionLine(text, "whats-next")).toBe(7);
    expect(sectionLine(text, "comments")).toBeNull();
    expect(plain("[What's next?](https://example.com/next) in `code`")).toBe("What's next? in code");
  });
});
