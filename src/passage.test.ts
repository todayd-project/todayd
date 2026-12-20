// @vitest-environment jsdom
//
// A link to a passage (passage.ts): a quote's link names the passage by its
// first and last words after the section's anchor, the same for a note and
// an article, and the page opens at those words while they stand.

import { afterEach, describe, expect, it } from "vitest";
import { articleLink, articleSectionLink, setKept } from "./articles";
import { noteLink } from "./copylink";
import { journalFileOf, linkKind } from "./memory";
import { findPassage, landingLine, passageMark, plainOf, splitPassage, withPassage } from "./passage";

afterEach(() => setKept({}));

const ESSAY =
  "When a club picks whether to buy a boat, there are two outputs: a decision, and practice in deciding itself. If a coin can settle such matters, we might get [better outcomes](https://example.com/outcomes), but will we get **better people**?\n\nA second paragraph, with nothing to do with it.\n";

describe("a text as its words are drawn", () => {
  it("leaves out a link's address, emphasis, a line's marks and comments", () => {
    expect(plainOf("## A *fine* `day`\n\n- [x] Read [the report](https://example.com/a_(b)) twice\n> quoted ~~not~~\n![a chart](../attachments/c.png) <!-- shown -->\n").text).toBe("A fine day Read the report twice quoted not a chart");
    expect(plainOf("1\\. Not a list, 2 \\* 3").text).toBe("1. Not a list, 2 * 3");
  });

  it("knows where each character is in the file", () => {
    const { text, at } = plainOf("Read [the report](https://x.example) now");
    expect(text).toBe("Read the report now");
    expect(at[text.indexOf("the")]).toBe(6);
    expect(at[text.indexOf("now")]).toBe(37);
  });
});

describe("the passage a link names", () => {
  it("is its first and last words, or the whole of a short one", () => {
    expect(passageMark(ESSAY.split("\n")[0])).toBe(":~:text=When%20a%20club%20picks%20whether,will%20we%20get%20better%20people%3F");
    expect(passageMark("Ramen near the station.")).toBe(":~:text=Ramen%20near%20the%20station.");
    expect(passageMark("  \n")).toBe("");
  });

  it("keeps Korean readable, and writes as codes what would end a link or part the words", () => {
    expect(passageMark("라멘은 역 근처, 이치란(본점) - 줄이 길다")).toBe(":~:text=라멘은%20역%20근처%2C%20이치란%28본점%29%20%2D%20줄이%20길다");
  });

  it("goes after the section's anchor, in a note's link and an article's alike", () => {
    expect(withPassage(noteLink("Kyoto trip", "Kyoto trip", "Where to eat"), "Ramen near the station.")).toBe("[Kyoto trip › Where to eat](notes/Kyoto%20trip.md#where-to-eat:~:text=Ramen%20near%20the%20station.)");
    expect(withPassage(noteLink("Kyoto trip", "Kyoto trip"), "Ramen near the station.")).toBe("[Kyoto trip](notes/Kyoto%20trip.md#:~:text=Ramen%20near%20the%20station.)");
    expect(withPassage(articleSectionLink("The Cost of Looking", "https://example.com/looking", "Why now"), "A second look.")).toBe("[The Cost of Looking › Why now](https://example.com/looking#why-now:~:text=A%20second%20look.)");
    expect(withPassage(articleLink("On Running a Meeting", "https://example.com/democracy"), "A second look.")).toBe("[On Running a Meeting](https://example.com/democracy#:~:text=A%20second%20look.)");
  });

  it("is read back from the link, the rest of it as it was", () => {
    expect(splitPassage("notes/Kyoto%20trip.md#where-to-eat:~:text=Ramen%20near,the%20station.")).toEqual({ rest: "notes/Kyoto%20trip.md#where-to-eat", passage: { start: "Ramen near", end: "the station." } });
    expect(splitPassage("https://example.com/democracy#:~:text=a%2C%20b")).toEqual({ rest: "https://example.com/democracy", passage: { start: "a, b", end: null } });
    expect(splitPassage("notes/Kyoto%20trip.md#where-to-eat")).toEqual({ rest: "notes/Kyoto%20trip.md#where-to-eat", passage: null });
    // The web's fuller form: the words around it aren't needed.
    expect(splitPassage("https://example.com/a#:~:text=before-,start,end,-after")).toEqual({ rest: "https://example.com/a", passage: { start: "start", end: "end" } });
  });

  it("opens the note or the article all the same, with the passage to go to", () => {
    setKept({ "example.com/democracy": "On Running a Meeting" });
    const article = "https://example.com/democracy#:~:text=When%20a%20club,better%20people%3F";
    expect(journalFileOf(article)).toEqual({ kind: "article", name: "On Running a Meeting", passage: { start: "When a club", end: "better people?" } });
    expect(linkKind(article)).toBe("article");
    expect(journalFileOf("https://example.com/democracy#part-two:~:text=When")).toEqual({ kind: "article", name: "On Running a Meeting", anchor: "part-two", passage: { start: "When", end: null } });
    expect(journalFileOf("notes/Kyoto%20trip.md#where-to-eat:~:text=Ramen%20near,the%20station.")).toEqual({ kind: "note", name: "Kyoto trip", anchor: "where-to-eat", passage: { start: "Ramen near", end: "the station." } });
    expect(journalFileOf("notes/Kyoto%20trip.md#:~:text=Ramen")).toEqual({ kind: "note", name: "Kyoto trip", passage: { start: "Ramen", end: null } });
    expect(linkKind("notes/Kyoto%20trip.md#:~:text=Ramen")).toBe("note");
  });
});

describe("finding the passage", () => {
  const named = (quote: string) => splitPassage(`x#${passageMark(quote)}`).passage!;

  it("finds it by the link made for it, through a link and an emphasis in the file", () => {
    const quote = ESSAY.slice(ESSAY.indexOf("If a coin"), ESSAY.indexOf("\n"));
    const found = findPassage(ESSAY, named(quote))!;
    expect(ESSAY.slice(found.from, found.to)).toBe("If a coin can settle such matters, we might get [better outcomes](https://example.com/outcomes), but will we get **better people**?");
    expect(findPassage(ESSAY, { start: "BETTER   outcomes", end: null })).toEqual({ from: ESSAY.indexOf("better outcomes"), to: ESSAY.indexOf("better outcomes") + 15 });
  });

  it("looks from the section down first, and anywhere else after", () => {
    const text = "Ramen is good.\n\n## Where to eat\n\nRamen is good.\n";
    expect(findPassage(text, { start: "Ramen is good.", end: null }, text.indexOf("##"))!.from).toBe(text.lastIndexOf("Ramen"));
    expect(findPassage(text, { start: "Ramen is good.", end: null })!.from).toBe(0);
    expect(findPassage("## Where to eat\n\nNothing.\n\n## Before\n\nRamen is good.\n".replace("## Before", "Ramen first."), { start: "Ramen first.", end: null }, 40)!.from).toBe(27);
  });

  it("lands on the passage's line; on its section's heading once the words are rewritten; at the top with neither", () => {
    const note = "# Kyoto\n\nIntro.\n\n## Where to eat\n\nSomething else first.\n\nRamen near the station.\n\n## Stay\n\nA ryokan.\n";
    const passage = named("Ramen near the station.");
    expect(landingLine(note, "where-to-eat", passage)).toBe(9);
    expect(landingLine(note, "#where-to-eat", null)).toBe(5);
    expect(landingLine(note.replace("Ramen near the station.", "Udon by the river."), "where-to-eat", passage)).toBe(5);
    expect(landingLine(note.replace("Ramen near the station.", "Udon by the river."), null, passage)).toBeNull();
    // The section's heading renamed, the passage still there: found all the same.
    expect(landingLine(note.replace("## Where to eat", "## Food"), "where-to-eat", passage)).toBe(9);
    expect(landingLine(ESSAY, null, named("A second paragraph, with nothing to do with it."))).toBe(3);
  });
});
