// @vitest-environment jsdom
//
// Search all days (SRCH-1): the pane searches once typing pauses, shows only
// the newest search's answer, and its keys show, open and close results;
// the opened day has the matches highlighted and is scrolled to them.

import { act, createElement, Fragment } from "react";
import { createRoot, type Root } from "react-dom/client";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { PlanFound, ReminderFound, SearchResult, SearchResults, SearchShown, NoteFound } from "./api";

/** The searches asked for, each answered when the test says. */
const asked: {
  query: string;
  dates: boolean;
  only?: string | null;
  answer: (results: SearchResults) => void;
}[] = [];
/**
 * The searches by meaning asked for, answered when the test says; without
 * `meaningOn` they answer at once that there is no meaning (no pod).
 */
/** The answers asked for (ASK-4), each given when the test says: markdown, or `null` for none. */
const answers: { query: string; shown: SearchShown[]; say: (answer: string | null) => void; fail: (why?: string, kind?: string) => void }[] = [];
const meant: { query: string; answer: (results: SearchResults & { meaning: boolean }) => void }[] = [];
let meaningOn = false;
/** Whether the index is built, and the app's `search-ready` event. */
const index = { built: true, ready: () => {}, words: [] as string[], next: [] as string[] };
/** This computer's recent searches, as the app keeps them (search/recent.rs, simplified). */
let recent: string[] = [];
/** What Rust says of search by meaning in a local journal (`meaning_nudge`), and the page's ear for its changes. */
let nudge: { text: string; action: string } | null = null;
let meaningMoved: () => void = () => {};
vi.mock("./api", () => ({
  api: {
    meaningNudge: () => Promise.resolve(nudge),
    search: (query: string, dates: boolean, _limit: number, only: string | null = null) => new Promise<SearchResults>((answer) => asked.push({ query, dates, only, answer })),
    searchMeaning: (query: string) =>
      meaningOn
        ? new Promise((answer) => meant.push({ query, answer }))
        : Promise.resolve({ ready: true, found: [], when: null, words: query, meaning: false }),
    searchAnswer: (query: string, shown: SearchShown[]) => new Promise<string | null>((say, fail) => answers.push({ query, shown, say, fail: (why = "Could not reach the pod", kind = "offline") => fail({ kind, message: why }) })),
    // The core's hints, simplified: the words that start as the last one typed (two letters or more); after a space, `next`.
    searchHints: (typed: string) => {
      const start = /(\S*)$/.exec(typed)![1].toLowerCase();
      if (!start) return Promise.resolve(index.next);
      return Promise.resolve(start.length < 2 ? [] : index.words.filter((w) => w.startsWith(start) && w !== start));
    },
    searchReady: () => Promise.resolve(index.built),
    recentSearches: () => Promise.resolve(recent),
    recordSearch: (query: string) => Promise.resolve((recent = [query, ...recent.filter((r) => r !== query)])),
    forgetSearch: (query: string) => Promise.resolve((recent = recent.filter((r) => r !== query))),
    clearSearches: () => Promise.resolve(void (recent = [])),
  },
  onMeaningStatus: (onStatus: () => void) => {
    meaningMoved = onStatus;
    return Promise.resolve(() => {});
  },
  onSearchReady: (onReady: () => void) => {
    index.ready = onReady;
    return Promise.resolve(() => {});
  },
  isApiError: (e: unknown) => typeof e === "object" && e !== null && "kind" in e && "message" in e,
}));
vi.mock("@tauri-apps/api/core", () => ({ convertFileSrc: (path: string) => `journal://${path}` }));
const { Search, SearchField, askText, ANSWER_MEANING_WAIT_MS, MEANING_WAIT_MS, MEANING_SIGN_MS } = await import("./Search");
const { reveal, searchMarks, spanRanges, clearSearchMarks } = await import("./searchmarks");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const result = (date: string, text: string): SearchResult => ({
  date,
  day: date,
  kind: "entry",
  title: "09:00",
  snippet: [
    { text: "the ", hit: false },
    { text, hit: true },
  ],
  line: 1,
  ordinal: 0,
  partial: false,
});

let root: Root;
let shown: [string, string, boolean][];
/** Notes and reminders shown (TOP-7). */
let opened: string[];
let closed: number;

async function render() {
  await act(async () =>
    root.render(
      <Search
        focus={0}
        onShow={(r, query, go) => shown.push([r.date, query, go])}
        onShowNote={(t, words, go) => opened.push(`note ${t.note} ${t.line} ${words} ${go}`)}
        onShowReminder={(r, go) => opened.push(`reminder ${r.list} ${r.line} ${go}`)}
        onShowPlan={(p, go) => opened.push(`plan ${p.week} ${p.day} ${go}`)}
        onShowFact={(f, go) => opened.push(`fact ${f.bullet} ${go}`)}
        onShowArticle={(a, go) => opened.push(`article ${a.article} ${go}`)}
        onArticles={() => opened.push("all articles")}
        onShowMemory={(file, go) => opened.push(`memory ${file} ${go}`)}
        agent="Ada"
        onOpenLink={(target) => opened.push(`link ${target}`)}
        onAskToday={(question, answer) => opened.push(`today ${question} | ${answer}`)}
        onMeaningSettings={() => opened.push("meaning settings")}
        onClose={() => closed++}
        onError={(m) => {
          throw new Error(m);
        }}
      />,
    ),
  );
}

const box = () => document.querySelector("input")!;

async function type(text: string) {
  await act(async () => {
    // React listens for `input` events and reads the value through the
    // native setter it watches, so the value is set that way.
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(box(), text);
    box().dispatchEvent(new Event("input", { bubbles: true }));
  });
}

async function press(key: string) {
  await act(async () => box().dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true })));
}

async function answer(i: number, found: SearchResult[], ready = true, when: SearchResults["when"] = null, words = asked[i].query, more: Partial<Pick<SearchResults, "notes" | "reminders" | "plans" | "facts" | "articles" | "asks">> = {}) {
  // `asks`: core's verdict on the words (`Query::asks`), here that they ask unless the test says not.
  await act(async () => asked[i].answer({ ready, found, when, words, notes: [], reminders: [], facts: [], asks: true, ...more }));
}

const snippets = () => [...document.querySelectorAll("[data-result]")].map((row) => row.querySelector("mark")?.textContent);

beforeEach(async () => {
  vi.useFakeTimers();
  index.built = true;
  index.words = [];
  index.next = [];
  asked.length = 0;
  answers.length = 0;
  meant.length = 0;
  meaningOn = false;
  nudge = null;
  recent = [];
  shown = [];
  opened = [];
  closed = 0;
  root = createRoot(document.body.appendChild(document.createElement("div")));
  await render();
});

afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
  vi.useRealTimers();
});

describe("the field that opens search", () => {
  it("takes a line above it, in its corner (the app's update)", async () => {
    await act(async () => root.render(<SearchField onOpen={() => {}} above={<p data-above>Update to 0.3.0</p>} />));
    const field = document.querySelector("[data-search-field]")!;
    expect(field.previousElementSibling?.matches("[data-above]")).toBe(true);
    // Its corner is the pair's: the field alone no longer pushes itself right.
    expect(field.parentElement!.className).toContain("ml-auto");
    expect(field.className).not.toContain("ml-auto");
    // As tall as Today's row in the day list: both take the one height.
    expect(field.className).toContain("field-h");
  });

  it("says under the results, found or not, that search by meaning is off, with the way to turn it on", async () => {
    const line = () => document.querySelector("[data-meaning-nudge]");
    // Nothing to say (a pod's journal, or all ready): no line.
    await type("cat");
    await press("Enter");
    await answer(asked.length - 1, [result("2026-11-08", "cat")]);
    expect(line()).toBeNull();
    // Off in a local journal: the line shows with results...
    nudge = { text: "Searched by words only.", action: "Turn on search by meaning" };
    await act(async () => meaningMoved());
    expect(line()?.textContent).toBe("Searched by words only.Turn on search by meaning");
    await act(async () => line()!.querySelector("button")!.click());
    expect(opened).toContain("meaning settings");
    // ...and with none.
    await type("heron");
    await press("Enter");
    await answer(asked.length - 1, []);
    expect(document.body.textContent).toContain("Nothing found.");
    expect(line()?.textContent).toContain("Searched by words only.");
    // Getting ready: said, with nothing to click.
    nudge = { text: "Searched by words only: search by meaning is getting ready.", action: "" };
    await act(async () => meaningMoved());
    expect(line()?.querySelector("button")).toBeNull();
  });

  it("opens it at a press, as a field or as its icon alone", async () => {
    let opens = 0;
    await act(async () => root.render(<SearchField onOpen={() => opens++} />));
    const field = document.querySelector<HTMLButtonElement>("[data-search-field]")!;
    expect(field.textContent).toBe("Search");
    await act(async () => field.click());
    await act(async () => root.render(<SearchField small onOpen={() => opens++} />));
    const icon = document.querySelector<HTMLButtonElement>("[data-search-field]")!;
    expect(icon.textContent).toBe("");
    expect(icon.getAttribute("aria-label")).toBe("Search");
    await act(async () => icon.click());
    expect(opens).toBe(2);
  });
});

describe("the search page", () => {
  it("searches one type at a time, and lists the latest images with nothing typed", async () => {
    const chip = (label: string) => [...document.querySelectorAll<HTMLButtonElement>("[aria-pressed]")].find((b) => b.textContent === label)!;
    expect(chip("All").getAttribute("aria-pressed")).toBe("true");
    await act(async () => chip("Images").click());
    expect(chip("Images").getAttribute("aria-pressed")).toBe("true");
    expect(asked.map((a) => [a.query, a.only])).toEqual([["", "images"]]);
    await act(async () => asked[0].answer({ ready: true, found: [{ ...result("2026-11-08", "cat"), image: "attachments/2026-11-08/cat.jpg" }], when: null, words: "", notes: [], reminders: [], facts: [] }));
    expect(document.querySelector("[data-result] img")?.getAttribute("src")).toBe("journal://attachments/2026-11-08/cat.jpg");
    // Typed: that type's search; Notes then searches notes alone.
    await type("cat");
    await press("Enter");
    expect(asked[1]).toMatchObject({ query: "cat", only: "images" });
    await act(async () => chip("Notes").click());
    expect(asked[2]).toMatchObject({ query: "cat", only: "notes" });
    // A second tap on it: all again.
    await act(async () => chip("Notes").click());
    expect(asked[3]).toMatchObject({ query: "cat", only: null });
    expect(chip("All").getAttribute("aria-pressed")).toBe("true");
  });

  it("starts empty, with the focus in its box", () => {
    expect(document.activeElement).toBe(box());
    expect(document.querySelectorAll("[data-result]")).toHaveLength(0);
    expect(document.body.textContent).not.toContain("Nothing found");
  });

  it("searches once typing pauses, not at each key", async () => {
    await type("d");
    await type("de");
    await type("den");
    expect(asked).toHaveLength(0);
    await press("Enter");
    expect(asked.map((a) => a.query)).toEqual(["den"]);
    await answer(0, [result("2026-10-26", "dentist"), result("2026-10-20", "dental")]);
    expect(snippets()).toEqual(["dentist", "dental"]);
  });

  it("shows only the newest search's answer", async () => {
    await type("den");
    await press("Enter");
    await type("dentist");
    await press("Enter");
    await answer(1, [result("2026-10-26", "dentist")]);
    // The older search answers late: it is dropped.
    await answer(0, [result("2026-10-20", "dental")]);
    expect(snippets()).toEqual(["dentist"]);
  });

  it("clears at once when the box is emptied, and says when nothing is found", async () => {
    await type("zzz");
    await press("Enter");
    await answer(0, []);
    expect(document.body.textContent).toContain("Nothing found.");
    await type("");
    expect(document.body.textContent).not.toContain("Nothing found.");
    expect(asked).toHaveLength(1);
  });

  it("says when the index is still getting ready, from the start, until it is built", async () => {
    act(() => root.unmount());
    root = createRoot(document.body.appendChild(document.createElement("div")));
    index.built = false;
    await render();
    expect(document.body.textContent).toContain("still getting ready");
    await type("den");
    await press("Enter");
    await answer(0, [result("2026-10-26", "dentist")], false);
    expect(document.body.textContent).toContain("still getting ready");
    // Built: the note goes, and the search runs again for the days that were missing.
    index.built = true;
    await act(async () => index.ready());
    expect(document.body.textContent).not.toContain("still getting ready");
    expect(asked.map((a) => a.query)).toEqual(["den", "den"]);
    await answer(1, [result("2026-10-26", "dentist"), result("2019-01-02", "dentist")]);
    expect(snippets()).toEqual(["dentist", "dentist"]);
  });

  it("picks a result with the arrows and opens none, goes into one with Enter or a click, closes with Esc", async () => {
    await type("den");
    await press("Enter");
    await answer(0, [result("2026-10-26", "dentist"), result("2026-10-20", "dental")]);
    await press("ArrowDown");
    await press("ArrowDown");
    await press("ArrowDown");
    // ASK-1: the results are a page of their own, so a result is gone into, not shown beside them.
    expect(shown).toEqual([]);
    await press("ArrowUp");
    await press("Enter");
    expect(shown).toEqual([["2026-10-26", "den", true]]);
    await act(async () => document.querySelectorAll<HTMLButtonElement>("[data-result]")[1].click());
    expect(shown.at(-1)).toEqual(["2026-10-20", "den", true]);
    await press("Escape");
    expect(closed).toBe(1);
  });

  it("lies under a box opened while it shows, and a question over that box", async () => {
    // The developer, 2026-12-21: New note pressed in the left pane while the results showed; its box was under them.
    const { Modal, ask, Dialogs } = await import("./dialog");
    const over = createRoot(document.body.appendChild(document.createElement("div")));
    await act(async () => over.render(createElement(Fragment, null, createElement(Modal, { onCancel: () => {}, children: "New note" }), createElement(Dialogs))));
    void ask({ title: "Discard this new note?", ok: "Discard", cancel: "Keep editing" });
    await act(async () => {});
    const layer = (selector: string) => Number(/\bz-(\d+)\b/.exec(document.querySelector(selector)!.className)![1]);
    expect(layer("[data-modal]")).toBeGreaterThan(layer("[data-search-page]"));
    expect(layer("[data-ask]")).toBeGreaterThan(layer("[data-modal]"));
    act(() => over.unmount());
  });

  it("runs no search while I type: the words likely next and the searches made before are suggested, and Enter searches", async () => {
    // The developer, 2026-12-12: a search at every key was sluggish, and when the results would change was a guess.
    index.words = ["dentist", "dental", "dent", "denver"];
    recent = ["dentist friday", "plumber"];
    act(() => root.unmount());
    root = createRoot(document.body.appendChild(document.createElement("div")));
    await render();
    const suggested = () => [...document.querySelectorAll("[data-earlier], [data-word]")].map((el) => el.textContent);
    await type("de");
    await act(async () => vi.advanceTimersByTime(2000));
    expect(asked).toHaveLength(0);
    // A search made before that starts so, then the words, in the order the core gave them.
    expect(suggested()).toEqual(["dentist friday", "dentist", "dental", "dent", "denver"]);
    expect(document.querySelector("[data-enter-hint]")?.textContent).toBe("Enter to search");
    // A word picked ends the one being typed, and searches nothing: the next word is typed.
    index.next = ["floss", "plan"];
    await act(async () => document.querySelector<HTMLButtonElement>('[data-word="dental"]')!.click());
    expect(box().value).toBe("dental ");
    expect(asked).toHaveLength(0);
    // After the space, before any letter: the words that go with it, each added whole when picked.
    expect(suggested()).toEqual(["dental floss", "dental plan"]);
    await act(async () => document.querySelector<HTMLButtonElement>('[data-word="floss"]')!.click());
    expect(box().value).toBe("dental floss ");
    index.next = [];
    await type("dental floss at den");
    expect(suggested()).toEqual(["dental floss at dentist", "dental floss at dental", "dental floss at dent", "dental floss at denver"]);
    // The arrows pick one, Enter takes it; up from the first is back in what I typed.
    await press("ArrowDown");
    await press("ArrowDown");
    await press("ArrowUp");
    await press("Enter");
    expect(box().value).toBe("dental floss at dentist ");
    expect(asked).toHaveLength(0);
    // After a space, one letter the core has nothing for: no words.
    await type("dental floss at dentist f");
    expect(suggested()).toEqual([]);
    // Enter searches what is typed.
    await press("Enter");
    expect(asked.map((a) => a.query)).toEqual(["dental floss at dentist f"]);
    // A search made before, picked with the arrows and Enter: searched at once.
    await type("dentist f");
    await press("ArrowDown");
    await press("Enter");
    expect(box().value).toBe("dentist friday");
    expect(asked.at(-1)!.query).toBe("dentist friday");
  });

  it("shows the results for what was searched only while the box says it", async () => {
    await type("dentist");
    await press("Enter");
    await answer(0, [result("2026-10-26", "dentist")]);
    expect(snippets()).toEqual(["dentist"]);
    // Typed on: the results and the answer's block go until Enter, so what is listed is never for another search.
    await type("dentist fri");
    expect(snippets()).toEqual([]);
    expect(document.querySelector("[data-search-answer]")).toBeNull();
    // Back to what was searched: they are there again, nothing asked.
    await type("dentist");
    expect(snippets()).toEqual(["dentist"]);
    expect(document.querySelector("[data-search-answer]")).not.toBeNull();
    expect(asked).toHaveLength(1);
  });

  it("searches on Enter and goes into no result", async () => {
    await type("dentist");
    await press("Enter");
    expect(asked.map((a) => a.query)).toEqual(["dentist"]);
    await answer(0, [result("2026-10-26", "dentist")]);
    // ASK-4: Enter asks for the answer; until 2026-12-12 it went into the first result.
    expect(shown).toEqual([]);
    expect(answers.map((a) => a.query)).toEqual(["dentist"]);
    // Enter again searches and asks again.
    await press("Enter");
    expect(asked).toHaveLength(2);
    expect(answers).toHaveLength(1);
    await answer(1, [result("2026-10-26", "dentist")]);
    expect(answers).toHaveLength(2);
  });

  it("remembers a search made with Enter, and offers it again", async () => {
    await type("dentist");
    expect(recent).toEqual([]);
    await press("Enter");
    await answer(0, [result("2026-10-26", "dentist"), result("2026-10-20", "dentist")]);
    expect(recent).toEqual(["dentist"]);
    await press("ArrowDown");
    await press("ArrowDown");
    await press("Enter");
    expect(recent).toEqual(["dentist"]);

    // An empty box lists it; ↓ and Enter run it again.
    await type("");
    expect(document.body.textContent).toContain("Recent searches");
    await press("ArrowDown");
    await press("Enter");
    expect(box().value).toBe("dentist");
    expect(asked.at(-1)!.query).toBe("dentist");

    // Typing suggests it; Tab takes it.
    await type("den");
    expect([...document.querySelectorAll("[data-earlier]")].map((el) => el.textContent)).toEqual(["dentist"]);
    await press("Tab");
    expect(box().value).toBe("dentist");
    // Not suggested once typed out.
    expect(document.querySelectorAll("[data-earlier]")).toHaveLength(0);

    // Forgotten with its ×.
    await type("");
    await act(async () => document.querySelector<HTMLButtonElement>('[aria-label="Forget \\"dentist\\""]')!.click());
    expect(recent).toEqual([]);
    expect(document.body.textContent).not.toContain("Recent searches");
  });

  it("clears the search history", async () => {
    recent = ["dentist", "plumber"];
    act(() => root.unmount());
    root = createRoot(document.body.appendChild(document.createElement("div")));
    await render();
    expect(document.querySelectorAll("[data-earlier]")).toHaveLength(2);
    await act(async () => document.querySelector<HTMLButtonElement>('[title="Clear search history"]')!.click());
    expect(recent).toEqual([]);
    expect(document.querySelectorAll("[data-earlier]")).toHaveLength(0);
    expect(document.body.textContent).not.toContain("Recent searches");
  });

  it("remembers a search gone into with Enter before the pause", async () => {
    await type("plumber");
    await press("Enter");
    await answer(0, [result("2026-10-26", "plumber")]);
    expect(recent).toEqual(["plumber"]);
  });

  it("says how many days' results one row stands for", async () => {
    await type("plan");
    await press("Enter");
    await answer(0, [{ ...result("2026-11-01", "plan"), kind: "section", title: "Streaming demo", alike: 6 }, { ...result("2026-10-20", "plan"), alike: 1 }, result("2026-10-19", "plan")]);
    expect([...document.querySelectorAll("[data-result]")].map((row) => row.querySelector("[data-alike]")?.textContent)).toEqual(["and 6 more days like it", "and 1 more day like it", undefined]);
  });

  it("marks where the results with only some of the words begin", async () => {
    await type("meeting dentist");
    await press("Enter");
    await answer(0, [
      result("2026-10-26", "dentist"),
      { ...result("2026-10-20", "dentist"), partial: true },
      { ...result("2026-10-19", "dentist"), partial: true },
    ]);
    expect(document.body.textContent?.match(/Some of the words:/g)).toHaveLength(1);
    await type("meeting dentists");
    await press("Enter");
    await answer(1, [{ ...result("2026-10-20", "dentist"), partial: true }]);
    expect(document.body.textContent).toContain("Nothing has every word; some of them:");
  });

  it("shows a time said as a chip, and searches it as words once removed", async () => {
    await type("dentist last march");
    await press("Enter");
    expect(asked[0].dates).toBe(true);
    await answer(0, [result("2026-03-10", "dentist")], true, { phrase: "last march", days: "March 2026" }, "dentist ");
    expect(document.body.textContent).toContain("March 2026");
    // An opened result highlights the words, not the time.
    await press("ArrowDown");
    await press("Enter");
    expect(shown).toEqual([["2026-03-10", "dentist ", true]]);

    const remove = document.querySelector<HTMLButtonElement>('[aria-label="Search \\"last march\\" as words"]')!;
    await act(async () => remove.click());
    expect(asked.map((a) => [a.query, a.dates])).toEqual([
      ["dentist last march", true],
      ["dentist last march", false],
    ]);
    await answer(1, []);
    expect(document.body.textContent).not.toContain("March 2026");
    // Still words while the phrase is there; a time again once it is gone.
    await type("dentist last march x");
    await press("Enter");
    expect(asked[2].dates).toBe(false);
    await type("dentist last week");
    await press("Enter");
    expect(asked[3].dates).toBe(true);
  });
});

describe("matches in the opened day", () => {
  const DAY = "<!-- entry 09:00 -->\nThe dentist moved.\n<!-- entry 10:00 -->\n😀 dentist again\n";

  function open() {
    const view = new EditorView({
      state: EditorState.create({ doc: DAY, extensions: [searchMarks] }),
      parent: document.body,
    });
    return view;
  }

  const marked = (view: EditorView) => [...view.contentDOM.querySelectorAll(".cm-search-hit")].map((el) => el.textContent);

  it("are placed by line and UTF-16 column, and wrong spans are left out", () => {
    const view = open();
    const doc = view.state.doc;
    expect(spanRanges(doc, [{ line: 4, from: 3, to: 10 }])).toEqual([{ from: DAY.indexOf("dentist again"), to: DAY.indexOf(" again") }]);
    expect(
      spanRanges(doc, [
        { line: 9, from: 0, to: 1 },
        { line: 2, from: 4, to: 99 },
        { line: 2, from: 3, to: 3 },
      ]),
    ).toEqual([]);
    view.destroy();
  });

  it("are highlighted, with the cursor at the first, and cleared", () => {
    const view = open();
    reveal(view, 3, [{ line: 4, from: 3, to: 10 }]);
    expect(marked(view)).toEqual(["dentist"]);
    expect(view.state.selection.main.head).toBe(DAY.indexOf("dentist again"));
    // They follow edits before them.
    view.dispatch({ changes: { from: 0, insert: "x\n" } });
    expect(view.state.sliceDoc(view.state.selection.main.head, view.state.selection.main.head + 7)).toBe("dentist");
    expect(marked(view)).toEqual(["dentist"]);
    clearSearchMarks(view);
    expect(marked(view)).toEqual([]);
    view.destroy();
  });

  it("open the thread of a match in a reply, and close it for one outside", async () => {
    const { entries, threadOpen } = await import("./entries");
    const day = "<!-- entry 09:12 -->\nA week or a month?\n<!-- reply 09:40 -->\nA month, for the dentist.\n<!-- entry 10:30 -->\nLunch.\n";
    const view = new EditorView({ state: EditorState.create({ doc: day, extensions: [entries, searchMarks] }), parent: document.body });
    reveal(view, 1, [{ line: 4, from: 17, to: 24 }]);
    expect(threadOpen(view.state)).toBe(true);
    expect(view.state.selection.main.head).toBe(day.indexOf("dentist"));
    reveal(view, 5, [{ line: 6, from: 0, to: 5 }]);
    expect(threadOpen(view.state)).toBe(false);
    expect(view.state.selection.main.head).toBe(day.indexOf("Lunch"));
    view.destroy();
  });

  describe("by meaning too (search by meaning, Q3)", () => {
    const related = (date: string, text: string): SearchResult => ({ ...result(date, ""), snippet: [{ text, hit: false }], related: true });
    const labels = () => [...document.querySelectorAll("[data-result]")].map((row) => row.textContent);
    const mix = async (i: number, found: SearchResult[]) => act(async () => meant[i].answer({ ready: true, found, notes: [], reminders: [], facts: [], when: null, words: meant[i].query, meaning: true }));

    beforeEach(() => {
      meaningOn = true;
    });

    it("shows the mixed results when they come within the wait, the words alone never", async () => {
      await type("dog at the vet");
      await press("Enter");
      expect(meant.map((m) => m.query)).toEqual(["dog at the vet"]);
      await answer(0, [result("2026-10-26", "vet")]);
      expect(labels()).toEqual([]);
      await mix(0, [result("2026-10-26", "vet"), related("2026-11-03", "Otis stayed one more night")]);
      expect(labels()).toEqual(["2026-10-2609:00the vet", "2026-11-0309:00relatedOtis stayed one more night"]);
    });

    it("shows the words first, and adds what the meaning found when it comes, seconds later, after what is shown", async () => {
      await type("dog at the vet");
      await press("Enter");
      await answer(0, [result("2026-10-26", "vet"), result("2026-10-20", "vets")]);
      await act(async () => vi.advanceTimersByTime(MEANING_WAIT_MS));
      expect(snippets()).toEqual(["vet", "vets"]);
      // PM-18: the pod busy with a journal's own embedding answers late.
      await act(async () => vi.advanceTimersByTime(5000));
      await mix(0, [related("2026-11-03", "Otis"), result("2026-10-20", "vets"), result("2026-10-26", "vet")]);
      // Ranked first by meaning, the related day still comes after the words, which keep their place.
      expect(labels()).toEqual(["2026-10-2609:00the vet", "2026-10-2009:00the vets", "2026-11-0309:00relatedOtis"]);
      // The arrows go through it too.
      await press("ArrowDown");
      await press("ArrowDown");
      await press("ArrowDown");
      await press("Enter");
      expect(shown.map(([date]) => date)).toEqual(["2026-11-03"]);
    });

    it("adds a late note and day under a heading of their own when the results are grouped, leaving a group unfolded", async () => {
      const note = (name: string, line: number, isRelated = false): NoteFound => ({ note: name, title: name, color: "teal", archived: false, heading: "", line, snippet: [{ text: "vet", hit: !isRelated }], related: isRelated });
      await type("vet");
      await press("Enter");
      await answer(0, [1, 2, 3, 4, 5, 6].map((d) => result(`2026-10-0${d}`, "vet")), true, null, "vet", { notes: [note("Otis", 1)] });
      await act(async () => vi.advanceTimersByTime(MEANING_WAIT_MS));
      await act(async () => [...document.querySelectorAll("button")].find((b) => b.textContent === "1 more")!.click());
      const before = labels();
      expect(before).toHaveLength(7);
      await act(async () =>
        meant[0].answer({ ready: true, found: [related("2026-11-03", "Otis stayed"), result("2026-10-01", "vet")], notes: [note("Otis", 1), note("Pets", 0, true)], reminders: [], facts: [], when: null, words: "vet", meaning: true }),
      );
      expect(labels().slice(0, 7)).toEqual(before);
      expect(labels().slice(7)).toEqual(["TPetsrelatedvet", "2026-11-0309:00relatedOtis stayed"]);
      expect([...document.querySelectorAll("p")].map((p) => p.textContent)).toContain("Related");
    });

    it("drops a late answer for an earlier search", async () => {
      await type("vet");
      await press("Enter");
      await answer(0, [result("2026-10-26", "vet")]);
      await act(async () => vi.advanceTimersByTime(MEANING_WAIT_MS));
      await type("vets");
      await press("Enter");
      await answer(1, [result("2026-10-20", "vets")]);
      await act(async () => vi.advanceTimersByTime(MEANING_WAIT_MS));
      await mix(0, [related("2026-11-03", "Otis")]);
      expect(labels()).toEqual(["2026-10-2009:00the vets"]);
    });

    it("says more may come only past a second of waiting, until the meaning comes", async () => {
      const sign = () => [...document.querySelectorAll("p")].some((p) => p.textContent === "Looking for related results…");
      await type("vet");
      await press("Enter");
      await answer(0, [result("2026-10-26", "vet")]);
      await act(async () => vi.advanceTimersByTime(MEANING_WAIT_MS));
      expect(sign()).toBe(false);
      await act(async () => vi.advanceTimersByTime(MEANING_SIGN_MS - MEANING_WAIT_MS));
      expect(sign()).toBe(true);
      await mix(0, [result("2026-10-26", "vet")]);
      expect(sign()).toBe(false);
    });

    it("says nothing of more when the answer gives up, or when meaning comes within the wait", async () => {
      const sign = () => [...document.querySelectorAll("p")].some((p) => p.textContent === "Looking for related results…");
      await type("vet");
      await press("Enter");
      await answer(0, [result("2026-10-26", "vet")]);
      await act(async () => vi.advanceTimersByTime(MEANING_SIGN_MS));
      expect(sign()).toBe(true);
      // The app's wait ran out: words only, nothing added.
      await act(async () => meant[0].answer({ ready: true, found: [result("2026-10-26", "vet")], notes: [], reminders: [], facts: [], when: null, words: "vet", meaning: false }));
      expect(sign()).toBe(false);
      expect(labels()).toEqual(["2026-10-2609:00the vet"]);
      await type("vets");
      await press("Enter");
      await answer(1, [result("2026-10-20", "vets")]);
      await mix(1, [result("2026-10-20", "vets")]);
      await act(async () => vi.advanceTimersByTime(MEANING_SIGN_MS));
      expect(sign()).toBe(false);
    });

    it("hides the sign once a result is picked", async () => {
      const sign = () => [...document.querySelectorAll("p")].some((p) => p.textContent === "Looking for related results…");
      await type("vet");
      await press("Enter");
      await answer(0, [result("2026-10-26", "vet")]);
      await act(async () => vi.advanceTimersByTime(MEANING_SIGN_MS));
      expect(sign()).toBe(true);
      await press("ArrowDown");
      expect(sign()).toBe(false);
    });

    it("leaves the results alone when the mixed ones come after one was picked", async () => {
      await type("dog at the vet");
      await press("Enter");
      await answer(0, [result("2026-10-26", "vet"), result("2026-10-20", "vets")]);
      await act(async () => vi.advanceTimersByTime(MEANING_WAIT_MS));
      await press("ArrowDown");
      await mix(0, [related("2026-11-03", "Otis"), result("2026-10-26", "vet")]);
      expect(snippets()).toEqual(["vet", "vets"]);
    });

    it("shows the words at once without meaning, and asks again at the next search", async () => {
      meaningOn = false;
      await type("vet");
      await press("Enter");
      await answer(0, [result("2026-10-26", "vet")]);
      expect(snippets()).toEqual(["vet"]);
      meaningOn = true;
      await type("vets");
      await press("Enter");
      expect(meant.map((m) => m.query)).toEqual(["vets"]);
    });
  });
});

describe("notes and reminders over and under the days (TOP-7)", () => {
  const note = (name: string, heading: string, line: number): NoteFound => ({ note: name, title: name, color: "teal", archived: false, heading, line, snippet: [{ text: "resort", hit: true }], related: false });
  const reminder = (text: string): ReminderFound => ({ list: "Default Reminders", line: `- [ ] 2026-11-09 09:00 ${text}`, done: false, label: "Tomorrow 9:00", snippet: [{ text: "resort", hit: true }] });
  // The groups' headings: not the answer's block over them, nor the results' title.
  const headings = () => [...document.querySelectorAll("p")].filter((p) => !p.closest("[data-search-answer]") && !p.hasAttribute("data-results-title")).map((p) => p.textContent);
  const rows = () => [...document.querySelectorAll("[data-result]")].map((r) => r.textContent);

  it("groups them under headings, each cut to its first few with more: notes, open reminders, days, reminders done", async () => {
    await type("resort");
    await press("Enter");
    // As ranked: the best match is an older day.
    const days = ["2026-11-02", "2026-11-05", "2026-11-01", "2026-11-04", "2026-11-03", "2026-11-06"].map((d) => result(d, "resort"));
    const notes = [note("Kotor trip", "Resorts to try", 5), note("Kotor trip", "Where we stay", 1), note("Kotor trip", "", 0), note("Old trip", "Resort", 1)];
    const done: ReminderFound = { ...reminder("Ask Jane"), done: true, label: "Sun 1 Nov 9:00" };
    await answer(0, days, true, null, "resort", { notes, reminders: [reminder("Book the resort"), done] });
    await act(async () => vi.advanceTimersByTime(MEANING_WAIT_MS));
    expect(headings()).toEqual(["Notes", "Reminders", "Days", "Done reminders"]);
    expect(rows()).toHaveLength(3 + 1 + 5 + 1);
    expect(rows()[0]).toContain("Kotor trip");
    expect(rows()[0]).toContain("Resorts to try");
    // The open reminder over the days, the one done under them.
    expect(rows()[3]).toContain("Tomorrow 9:00");
    expect(rows()[9]).toContain("Sun 1 Nov 9:00");
    // The five best days, read newest first.
    expect(rows().slice(4, 9).map((r) => r?.slice(0, 10))).toEqual(["2026-11-05", "2026-11-04", "2026-11-03", "2026-11-02", "2026-11-01"]);
    // "more" shows the rest of its group only, after those shown.
    const more = () => [...document.querySelectorAll("button")].filter((b) => b.textContent?.endsWith(" more"));
    expect(more().map((b) => b.textContent)).toEqual(["1 more", "1 more"]);
    await act(async () => more()[1].click());
    expect(rows().slice(4, 10).map((r) => r?.slice(0, 10))).toEqual(["2026-11-05", "2026-11-04", "2026-11-03", "2026-11-02", "2026-11-01", "2026-11-06"]);
    await act(async () => more()[0].click());
    expect(rows()).toHaveLength(4 + 1 + 6 + 1);
    // The arrows go through them all, in the order shown.
    await press("ArrowDown");
    await press("Enter");
    expect(opened).toEqual(["note Kotor trip 5 resort true"]);
    for (let i = 0; i < 4; i++) await press("ArrowDown");
    await press("Enter");
    expect(opened.at(-1)).toBe("reminder Default Reminders - [ ] 2026-11-09 09:00 Book the resort true");
    await press("ArrowDown");
    await press("Enter");
    expect(shown.at(-1)).toEqual(["2026-11-05", "resort", true]);
    for (let i = 0; i < 6; i++) await press("ArrowDown");
    await press("Enter");
    expect(opened.at(-1)).toBe("reminder Default Reminders - [ ] 2026-11-09 09:00 Ask Jane true");
  });

  it("shows the rows of the weeks' plans under their own heading, after the reminders, and opens one on its week", async () => {
    await type("resort");
    await press("Enter");
    const plans: PlanFound[] = [
      { week: "2026-11-08", day: "2026-11-12", label: "Thu, Nov 12", line: "- [ ] Pay the resort", done: false, snippet: [{ text: "resort", hit: true }] },
      { week: "2026-11-08", day: null, label: "Nov 8 – 14", line: "- [x] Pick a resort", done: true, snippet: [{ text: "resort", hit: true }] },
    ];
    await answer(0, [result("2026-11-02", "resort")], true, null, "resort", { reminders: [reminder("Book the resort")], plans });
    await act(async () => vi.advanceTimersByTime(MEANING_WAIT_MS));
    expect(headings()).toEqual(["Reminders", "Plan", "Days"]);
    expect(rows()[1]).toContain("Thu, Nov 12");
    expect(rows()[2]).toContain("Nov 8 – 14");
    expect(rows()[2]).toContain("done");
    for (let i = 0; i < 2; i++) await press("ArrowDown");
    await press("Enter");
    expect(opened.at(-1)).toBe("plan 2026-11-08 2026-11-12 true");
    // Plan is a type of its own to pick.
    expect([...document.querySelectorAll("button")].some((b) => b.textContent === "Plan")).toBe(true);
  });

  it("shows the articles kept from the web after my own writing, one row each, and opens one in the reader", async () => {
    // docs/epics/reader.md, READ-6: a stranger's writing apart from mine, and below it.
    await type("riemann");
    await press("Enter");
    const articles = [
      { article: "The cost of answers", title: "The cost of answers", site: "Example Review", minutes: 11, read: false, snippet: [{ text: "Riemann", hit: true }] },
      { article: "Riemann for everyone", title: "Riemann for everyone", site: "Primers", minutes: 3, read: true, snippet: [{ text: "Riemann", hit: true }] },
    ];
    await answer(0, [result("2026-12-04", "Riemann")], true, null, "riemann", { notes: [note("Maths", "", 0)], articles });
    await act(async () => vi.advanceTimersByTime(MEANING_WAIT_MS));
    expect(headings()).toEqual(["Notes", "Days", "Articles"]);
    expect(rows().map((r) => r?.slice(0, 20))).toEqual(["TMathsresort", "2026-12-0409:00the R", "The cost of answersE", "Riemann for everyone"]);
    expect(rows()[2]).toContain("Example Review · 11 min");
    expect(rows()[3]).toContain("Primers · 3 min · read");
    // The arrows reach them after the note and the day.
    for (let i = 0; i < 3; i++) await press("ArrowDown");
    expect(opened).toEqual([]);
    await press("Enter");
    expect(opened.at(-1)).toBe("article The cost of answers true");
  });

  it("leads with the Articles page when its name is what I searched", async () => {
    // The developer, 2026-12-05: "Articles" found notes that say the word, and not the page.
    await type("Articles");
    await press("Enter");
    await answer(0, [result("2026-12-04", "article")], true, null, "articles", { notes: [note("Reading", "", 0)] });
    await act(async () => vi.advanceTimersByTime(MEANING_WAIT_MS));
    expect(rows()[0]).toBe("ArticlesYour reading list");
    expect(rows()).toHaveLength(3);
    // The first the arrows reach, and Enter opens the page.
    await press("ArrowDown");
    await press("Enter");
    expect(opened.at(-1)).toBe("all articles");
    await press("ArrowDown");
    await press("Enter");
    expect(opened.at(-1)).toContain("Reading");
  });

  it("leads with a memory file when its name is what I searched, and with the three for \"memory\"", async () => {
    // The developer, 2026-12-07: About me, Memories and Facts found as the Articles page is.
    await type("about me");
    await press("Enter");
    await answer(0, [result("2026-12-04", "about")], true, null, "about me", { facts: [{ line: 3, bullet: "- a fact about me", snippet: [{ text: "about", hit: true }] }] });
    await act(async () => vi.advanceTimersByTime(MEANING_WAIT_MS));
    expect(rows()[0]).toBe("About meWho you are and how you like things");
    expect(rows()).toHaveLength(3);
    await press("ArrowDown");
    expect(opened).toEqual([]);
    await press("Enter");
    expect(opened.at(-1)).toBe("memory About me true");
    // The fact found comes after the page, and the arrows reach it.
    await press("ArrowDown");
    await press("Enter");
    expect(opened.at(-1)).toContain("fact ");

    await type("memory");
    await press("Enter");
    await answer(1, [], true, null, "memory");
    await act(async () => vi.advanceTimersByTime(MEANING_WAIT_MS));
    expect([...document.querySelectorAll("[data-page]")].map((row) => row.getAttribute("data-page"))).toEqual(["About me", "Memories", "Facts"]);
    // The first the arrows reach.
    await press("ArrowDown");
    await press("Enter");
    expect(opened.at(-1)).toBe("memory About me true");
  });

  it("lists the articles alone under their type, the latest with nothing typed, with the way to their list", async () => {
    const chip = [...document.querySelectorAll("button")].find((b) => b.textContent === "Articles")!;
    await act(async () => chip.click());
    expect(asked.at(-1)).toMatchObject({ query: "", only: "articles" });
    const articles = [{ article: "The cost of answers", title: "The cost of answers", site: "Example Review", minutes: 11, read: false, snippet: [{ text: "An opening.", hit: false }] }];
    await act(async () => asked.at(-1)!.answer({ ready: true, found: [], when: null, words: "", notes: [], reminders: [], facts: [], articles }));
    // One list, no heading; and "All articles" over it.
    expect(headings()).toEqual([]);
    expect(rows()).toHaveLength(1);
    await act(async () => document.querySelector<HTMLElement>("[data-all-articles]")!.click());
    expect(opened).toEqual(["all articles"]);
    // Another type: no such way in.
    await act(async () => chip.click());
    expect(document.querySelector("[data-all-articles]")).toBeNull();
  });

  it("shows days alone as before, with no headings", async () => {
    await type("dentist");
    await press("Enter");
    await answer(0, ["2026-11-01", "2026-11-02", "2026-11-03", "2026-11-04", "2026-11-05", "2026-11-06"].map((d) => result(d, "dentist")));
    await act(async () => vi.advanceTimersByTime(MEANING_WAIT_MS));
    expect(headings()).toEqual([]);
    expect(rows()).toHaveLength(6);
  });

  it("marks a note found by meaning alone as related, and opens it with nothing to mark", async () => {
    await type("hotel");
    await press("Enter");
    const related = { ...note("Kotor trip", "Where we stay", 1), snippet: [{ text: "A resort in Kotor", hit: false }], related: true };
    await answer(0, [result("2026-11-01", "hotel")], true, null, "hotel", { notes: [related], reminders: [] });
    await act(async () => vi.advanceTimersByTime(MEANING_WAIT_MS));
    expect(rows()[0]).toContain("related");
    await press("ArrowDown");
    await press("Enter");
    expect(opened).toEqual(["note Kotor trip 1  true"]);
  });

  it("shows a fact I had memorized first, and Enter opens it in its file", async () => {
    const bullet = "- The resort's door code is 4411 ([from](../2026-11-07.md#13:45))";
    const fact = { line: 3, bullet, snippet: [{ text: "The ", hit: false }, { text: "resort", hit: true }, { text: "'s door code is 4411", hit: false }] };
    await type("resort");
    await press("Enter");
    await answer(0, [result("2026-11-01", "resort")], true, null, "resort", { facts: [fact], notes: [note("Kotor trip", "Where we stay", 1)] });
    const rows = [...document.querySelectorAll("[data-result]")].map((row) => row.textContent);
    expect(rows[0]).toBe("The resort's door code is 4411");
    expect(rows).toHaveLength(3);
    await press("ArrowDown");
    await press("Enter");
    expect(opened).toEqual([`fact ${bullet} true`]);
    // The rows after it keep their places: the second is the note.
    await press("ArrowDown");
    await press("Enter");
    expect(opened.at(-1)).toBe("note Kotor trip 1 resort true");
  });

  it("says the answer over the results on Enter, its links to press, and the way on to today under it", async () => {
    // docs/epics/search-answers.md, ASK-4 and ASK-5.
    const block = () => document.querySelector<HTMLElement>("[data-search-answer]");
    await type("when does josephine arrive");
    // Typing alone asks nothing of the model.
    expect(answers).toHaveLength(0);
    expect(block()).toBeNull();
    expect(document.querySelector("[data-results-title]")).toBeNull();
    // One Enter: the search, and the answer asked of its results.
    await press("Enter");
    await answer(0, [result("2026-12-11", "Josephine"), { ...result("2026-12-10", "arrive"), kind: "section", ordinal: 2 }], true, null, "when does josephine arrive", { notes: [note("Kotor trip", "Flights", 4)] });
    await act(async () => vi.advanceTimersByTime(MEANING_WAIT_MS));
    // Which results are shown, the notes first, by where each is: no text.
    expect(answers[0]).toMatchObject({
      query: "when does josephine arrive",
      shown: [
        { in: "note", note: "Kotor trip", line: 4 },
        { in: "day", date: "2026-12-11", kind: "entry", ordinal: 0 },
        { in: "day", date: "2026-12-10", kind: "section", ordinal: 2 },
      ],
    });
    expect(block()?.textContent).toBe("Ada is looking for an answer…");
    expect(block()?.querySelector("[role=status] .animate-spin")).not.toBeNull();
    // The results under an answer have their title; a search I only type has none.
    expect(document.querySelector("[data-results-title]")?.textContent).toBe("Search results");
    expect(rows()).toHaveLength(3);
    // Asked for: remembered as a search made.
    expect(recent).toEqual(["when does josephine arrive"]);
    await act(async () => answers[0].say("She lands **Friday, Mar 6 at 10:15** [Dec 11, 22:31](2026-12-11.md#22:31).\nIt is in the trip's note [Kotor trip](notes/Kotor%20trip.md)."));
    expect(block()?.getAttribute("data-search-answer")).toBe("answered");
    expect(block()?.textContent).toBe("AdaShe lands Friday, Mar 6 at 10:15 Dec 11, 22:31.It is in the trip's note Kotor trip.Go on with Ada on today →");
    expect(block()?.querySelector("strong")?.textContent).toBe("Friday, Mar 6 at 10:15");
    // The results stay under it.
    expect(rows()).toHaveLength(3);
    await act(async () => block()!.querySelectorAll<HTMLButtonElement>("[data-answer-link]")[0].click());
    await act(async () => block()!.querySelectorAll<HTMLButtonElement>("[data-answer-link]")[1].click());
    expect(opened).toEqual(["link 2026-12-11.md#22:31", "link notes/Kotor%20trip.md"]);
    await act(async () => document.querySelector<HTMLButtonElement>("[data-ask-today]")!.click());
    expect(opened.at(-1)).toBe("today when does josephine arrive | She lands **Friday, Mar 6 at 10:15** [Dec 11, 22:31](2026-12-11.md#22:31).\nIt is in the trip's note [Kotor trip](notes/Kotor%20trip.md).");
    // Enter again searches and asks again; with a result picked by the arrows it goes into that one.
    await press("Enter");
    await answer(1, [result("2026-12-11", "Josephine")], true, null, "when does josephine arrive", { notes: [note("Kotor trip", "Flights", 4)] });
    expect(answers).toHaveLength(2);
    await press("ArrowDown");
    await press("Enter");
    expect(answers).toHaveLength(2);
    expect(opened.at(-1)).toBe("note Kotor trip 4 when does josephine arrive true");
  });

  it("in a journal with no pod offers only the ask on today, with no word of a pod", async () => {
    const block = () => document.querySelector<HTMLElement>("[data-search-answer]");
    await type("who is ada lovelace");
    await press("Enter");
    await answer(0, [result("2026-12-11", "Paul")]);
    await act(async () => answers[0].fail("This journal has no pod", "no_pod"));
    expect(block()?.textContent).toBe("Ask Ada on today →");
    expect(document.querySelector("[data-answer-failed]")).toBeNull();
    await act(async () => document.querySelector<HTMLButtonElement>("[data-ask-today]")!.click());
    expect(opened.at(-1)).toBe("today who is ada lovelace | null");
  });

  it("always says what came of asking: no answer in the results, or why it couldn't be asked", async () => {
    const block = () => document.querySelector<HTMLElement>("[data-search-answer]");
    await type("who is ada lovelace");
    await press("Enter");
    // Not asked before the results are in.
    expect(answers).toHaveLength(0);
    await answer(0, [result("2026-12-11", "Paul")]);
    expect(answers).toHaveLength(1);
    await act(async () => answers[0].say(null));
    expect(block()?.textContent).toBe("No answer in these results.Ask Ada on today →");
    await act(async () => document.querySelector<HTMLButtonElement>("[data-ask-today]")!.click());
    expect(opened.at(-1)).toBe("today who is ada lovelace | null");
    // It couldn't be asked: why, in the pod's words (the developer, 2026-12-12: credits run out looked like no answer).
    await press("Enter");
    await answer(1, [result("2026-12-11", "Paul")]);
    await act(async () => answers[1].fail("Todayd's credits have run out; more come from the person who invited you"));
    expect(block()?.getAttribute("data-search-answer")).toBe("failed");
    expect(block()?.textContent).toBe("Ada couldn't be asked: Todayd's credits have run out; more come from the person who invited youAsk Ada on today →");
    // Nothing found: nothing to read, so no call, and only the way on.
    await type("zzz");
    await press("Enter");
    await answer(2, []);
    expect(answers).toHaveLength(2);
    expect(block()?.textContent).toBe("Ask Ada on today →");
    expect(document.body.textContent).toContain("Nothing found.");
  });

  it("drops an answer still awaited when another search is made, and asks once for a type picked", async () => {
    const block = () => document.querySelector<HTMLElement>("[data-search-answer]");
    await type("josephine flight");
    await press("Enter");
    await answer(0, [result("2026-12-11", "flight")]);
    expect(block()?.getAttribute("data-search-answer")).toBe("asking");
    await type("kotor");
    await press("Enter");
    await answer(1, [result("2026-12-05", "Kotor")]);
    // The answer to "josephine flight" comes now: not shown over the results for "kotor".
    await act(async () => answers[0].say("ZZ0092 [Dec 11, 22:40](2026-12-11.md#22:40)"));
    expect(block()?.getAttribute("data-search-answer")).toBe("asking");
    await act(async () => answers[1].say("May 12 [Dec 5, 16:39](2026-12-05.md#16:39)"));
    // A type picked searches again in it and leaves the answer be: the same search.
    await act(async () => [...document.querySelectorAll("button")].find((b) => b.textContent === "Days")!.click());
    expect(asked).toHaveLength(3);
    await answer(2, [result("2026-12-05", "Kotor")]);
    expect(answers).toHaveLength(2);
    expect(block()?.getAttribute("data-search-answer")).toBe("answered");
  });

  describe("what an answer is read from, whatever comes first", () => {
    // The developer, 2026-12-12: the same question was answered one time and not the next.
    // The ask went with whatever results were in after 300 ms, so with the pod quick or slow
    // it was read from other results; and a search run again dropped an ask still owed.
    beforeEach(() => void (meaningOn = true));
    afterEach(() => void (meaningOn = false));
    const block = () => document.querySelector<HTMLElement>("[data-search-answer]");
    const related = (date: string): SearchResult => ({ ...result(date, "x"), related: true, snippet: [{ text: "weekly rain", hit: false }] });
    const mix = (i: number, found: SearchResult[]) => act(async () => meant[i].answer({ ready: true, found, notes: [], reminders: [], facts: [], when: null, words: meant[i].query, meaning: true }));
    const days = (i: number) => answers[i].shown.map((s) => (s.in === "day" ? s.date : s.note));

    it("is the new search's page from Enter on: the last results gone, and nothing called not found meanwhile", async () => {
      meaningOn = false;
      await type("dentist");
      await press("Enter");
      await answer(0, [result("2026-10-26", "dentist")]);
      await act(async () => answers[0].say(null));
      await type("rain or sun");
      await press("Enter");
      // The last search's answer and results are gone at the key; the wait is said once the words are known to ask.
      expect(block()).toBeNull();
      expect(snippets()).toEqual([]);
      expect(document.body.textContent).not.toContain("Nothing found.");
      expect(document.querySelector("[data-enter-hint]")).toBeNull();
      // Remembered at Enter, not when the answer is asked for.
      expect(recent[0]).toBe("rain or sun");
      await answer(1, []);
      expect(document.body.textContent).toContain("Nothing found.");
      expect(block()?.textContent).toBe("Ask Ada on today →");
    });

    it("asks nothing for a word or two looked up, and offers the ask in the answer's place", async () => {
      // A word or two looked up cost a call and a wait each time.
      meaningOn = false;
      await type("Otis");
      await press("Enter");
      // Not said to be looking before the words' verdict is in.
      expect(block()).toBeNull();
      await answer(0, [result("2026-11-03", "Otis")], true, null, "Otis", { asks: false });
      expect(answers).toHaveLength(0);
      expect(block()?.getAttribute("data-search-answer")).toBe("skipped");
      expect(block()?.textContent).toBe("Ask Ada →");
      expect(document.querySelector("[data-results-title]")).toBeNull();
      expect(snippets()).toEqual(["Otis"]);
      // A type picked, the index built: still not asked.
      await act(async () => index.ready());
      await answer(1, [result("2026-11-03", "Otis")], true, null, "Otis", { asks: false });
      expect(answers).toHaveLength(0);
      // The press asks of the results, whatever the words.
      await act(async () => document.querySelector<HTMLButtonElement>("[data-ask-here]")!.click());
      expect(block()?.textContent).toBe("Ada is looking for an answer…");
      await answer(2, [result("2026-11-03", "Otis")], true, null, "Otis", { asks: false });
      expect(answers.map((a) => a.query)).toEqual(["Otis"]);
      await act(async () => answers[0].say("Otis is **the dog** [Nov 3, 09:00](2026-11-03.md#09:00)"));
      expect(block()?.getAttribute("data-search-answer")).toBe("answered");
    });

    it("waits for the results by meaning before asking, and reads what the page then shows", async () => {
      await type("rain or sun");
      await press("Enter");
      await answer(0, [result("2026-12-05", "Loss")]);
      // The words are shown after their short wait; the ask is not sent yet.
      await act(async () => vi.advanceTimersByTime(MEANING_WAIT_MS));
      expect(snippets()).toEqual(["Loss"]);
      expect(answers).toHaveLength(0);
      expect(block()?.textContent).toBe("Ada is looking for an answer…");
      // Meaning comes: its results go after the words', and the ask reads both, in the order shown.
      await mix(0, [related("2026-12-12"), result("2026-12-05", "Loss")]);
      expect(answers).toHaveLength(1);
      expect(days(0)).toEqual(["2026-12-05", "2026-12-12"]);
      expect(document.querySelectorAll("[data-result]")).toHaveLength(2);
    });

    it("reads the mixed results when meaning is quick: the same ones the page shows", async () => {
      await type("rain or sun");
      await press("Enter");
      await answer(0, [result("2026-12-05", "Loss")]);
      await mix(0, [related("2026-12-12"), result("2026-12-05", "Loss")]);
      expect(answers).toHaveLength(1);
      expect(days(0)).toEqual(["2026-12-12", "2026-12-05"]);
      expect(document.querySelectorAll("[data-result]")).toHaveLength(2);
    });

    it("asks without meaning once it has waited long enough, and adds its results when they come", async () => {
      await type("rain or sun");
      await press("Enter");
      await answer(0, [result("2026-12-05", "Loss")]);
      await act(async () => vi.advanceTimersByTime(MEANING_WAIT_MS));
      await act(async () => vi.advanceTimersByTime(ANSWER_MEANING_WAIT_MS - MEANING_WAIT_MS - 1));
      expect(answers).toHaveLength(0);
      await act(async () => vi.advanceTimersByTime(1));
      expect(answers).toHaveLength(1);
      expect(days(0)).toEqual(["2026-12-05"]);
      await mix(0, [related("2026-12-12")]);
      expect(document.querySelectorAll("[data-result]")).toHaveLength(2);
      // One ask: the late results start no other.
      expect(answers).toHaveLength(1);
    });

    it("still asks when the search is run again before its results are in: the index just built, a type picked", async () => {
      meaningOn = false;
      await type("rain or sun");
      await press("Enter");
      // The index says it is built: the search runs again, and the first one's results are dropped.
      await act(async () => index.ready());
      expect(asked).toHaveLength(2);
      await answer(0, [result("2026-12-05", "Loss")]);
      expect(answers).toHaveLength(0);
      // A type picked meanwhile: again.
      await act(async () => [...document.querySelectorAll("button")].find((b) => b.textContent === "Days")!.click());
      expect(asked).toHaveLength(3);
      await answer(1, [result("2026-12-05", "Loss")]);
      expect(answers).toHaveLength(0);
      await answer(2, [result("2026-12-12", "Loss")]);
      expect(block()?.textContent).toBe("Ada is looking for an answer…");
      // Asked once, of the results that stand.
      expect(answers).toHaveLength(1);
      expect(days(0)).toEqual(["2026-12-12"]);
      // Run again with its answer asked for: not asked twice.
      await act(async () => index.ready());
      await answer(3, [result("2026-12-12", "Loss")]);
      expect(answers).toHaveLength(1);
    });

    it("drops the ask owed to a search when another is made, and when the search fails", async () => {
      meaningOn = false;
      await type("rain or sun");
      await press("Enter");
      await type("dentist");
      await press("Enter");
      await answer(0, [result("2026-12-05", "Loss")]);
      await answer(1, [result("2026-10-26", "dentist")]);
      expect(answers.map((a) => a.query)).toEqual(["dentist"]);
    });

    it("asks again when a time's chip is removed: the results are others", async () => {
      meaningOn = false;
      await type("rain last week");
      await press("Enter");
      await answer(0, [result("2026-12-05", "Loss")], true, { phrase: "last week", days: "Nov 29 – Dec 5, 2026" }, "loss");
      await act(async () => answers[0].say("**12 mm** [Dec 5, 09:03](2026-12-05.md#09:03)"));
      await act(async () => document.querySelector<HTMLButtonElement>('[aria-label="Search \\"last week\\" as words"]')!.click());
      expect(asked.at(-1)).toMatchObject({ query: "rain last week", dates: false });
      expect(block()?.textContent).toBe("Ada is looking for an answer…");
      await answer(1, [result("2026-12-12", "Loss")]);
      expect(answers).toHaveLength(2);
    });
  });

  it("starts today's entry with the question as a request, or with the search and its answer quoted and the request left to type", () => {
    expect(askText("//", " when does josephine arrive ", null)).toBe("// when does josephine arrive");
    expect(askText("Ada", "when does josephine arrive", null)).toBe("Ada when does josephine arrive");
    expect(askText("//", "when does josephine arrive", "She lands Sunday [Dec 11, 22:31](2026-12-11.md#22:31).\n\nIt is in the note.\n")).toBe(
      "> Search: when does josephine arrive\n>\n> She lands Sunday [Dec 11, 22:31](2026-12-11.md#22:31).\n>\n> It is in the note.\n\n// ",
    );
    expect(askText("Ada", "kotor", "May 12 [Dec 5, 16:39](2026-12-05.md#16:39)")).toBe("> Search: kotor\n>\n> May 12 [Dec 5, 16:39](2026-12-05.md#16:39)\n\nAda ");
  });
});
