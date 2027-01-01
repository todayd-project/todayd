// @vitest-environment jsdom
//
// The journal switcher at the top of the day list (DayList.tsx): only the
// name with one journal; with several, a menu of them, each marked local
// only or with its pod, that opens another. The pane's tabs: Days, Notes
// and Reminders, and the Notes tab's list and its box for a new note.

import { act, type ComponentProps } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { JournalInfo, KnownJournal } from "./api";

const known: KnownJournal[] = [];
let readDate: { from: string; to: string } | null = null;
// The agent's name for a note started from a log (TC-4), or a failure (no agent).
let noteCheck: (words: string) => Promise<{ title: string }> = () => Promise.reject(new Error("no pod"));
let created: string[] = [];
const filed: string[] = [];
vi.mock("./api", () => ({
  api: {
    knownJournals: () => Promise.resolve(known),
    readDate: () => Promise.resolve(readDate),
    noteCheck: (words: string) => noteCheck(words),
    createNote: (title: string) => {
      if (title.includes("/")) return Promise.reject(new Error("A note's title can't have /"));
      created.push(title);
      return Promise.resolve(title);
    },
    // A note made in the pane is filed in the index shown (note indexes).
    fileInIndex: (index: string, name: string) => {
      filed.push(`${name} in ${index}`);
      return Promise.resolve(true);
    },
  },
  isApiError: () => false,
  onPodWork: () => Promise.resolve(() => {}),
  listTitle: (name: string, agent?: string) => (name === "@jobs" ? `${agent ?? "The agent"}'s jobs` : name),
}));
const { DayList, weekOf, dayWords } = await import("./DayList");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const journal: JournalInfo = { root: "/home/me/Journals/Home", name: "Home", days: [] };
const home: KnownJournal = { path: journal.root, name: "Home", open: true, found: true, pod: "http://10.0.0.2:7531", sync: "in_step", reached: "2026-10-26 08:00" };
const work: KnownJournal = { path: "/home/me/Work", name: "Work", open: false, found: true, pod: null, sync: null, reached: null };
const gone: KnownJournal = { path: "/mnt/old", name: "Old", open: false, found: false, pod: null, sync: null, reached: null };
const cut: KnownJournal = { path: "/home/me/Cut", name: "Cut", open: false, found: true, pod: "http://10.0.0.2:7531", sync: "refused", reached: "2026-10-20 18:05" };
const away: KnownJournal = { path: "/home/me/Away", name: "Away", open: false, found: true, pod: "http://10.0.0.2:7531", sync: "offline", reached: "2026-10-20 18:05" };

let root: Root;
let switched: string[];
let forgotten: string[];
let opened: string[];
let tabs: string[];
let openedLists: string[];
let openedNotes: string[];

async function render(open = journal, more: Partial<ComponentProps<typeof DayList>> = {}) {
  await act(async () =>
    root.render(
      <DayList
        journal={open}
        today="2026-10-26"
        weekStart="sunday"
        activeDate={null}
        onOpen={(date) => opened.push(date)}
        onOpenSettings={() => {}}
        onSwitch={(path) => switched.push(path)}
        onForget={async (path) => {
          forgotten.push(path);
          known.splice(known.findIndex((k) => k.path === path), 1);
        }}
        focusOnOpen={false}
        shown
        tab="days"
        onTab={(tab) => tabs.push(tab)}
        lists={[]}
        activeList={null}
        onOpenList={(name) => openedLists.push(name)}
        notes={[]}
        // The top index holds the notes given, in their order.
        notesPane={{ indexes: [{ name: "index", title: "index", rows: (more.notes ?? []).map((t) => t.name), waiting: 0, unread: 0, review: false }], unsorted: [] }}
        noteTrail={[]}
        onNoteTrail={() => {}}
        onNotesChanged={() => {}}
        activeNote={null}
        onOpenNote={(name) => openedNotes.push(name)}
        onNoteCreated={(name, from) => openedNotes.push(`made ${name}${from ? ` from ${from.target}` : ""}`)}
        onError={(e) => {
          throw e;
        }}
        {...more}
      />,
    ),
  );
}

const switcher = () => document.querySelector<HTMLButtonElement>('button[aria-label="Switch journal"]');
const items = () => [...document.querySelectorAll<HTMLButtonElement>("[data-journal]")];

beforeEach(() => {
  const host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  switched = [];
  forgotten = [];
  opened = [];
  tabs = [];
  openedLists = [];
  openedNotes = [];
  created = [];
  noteCheck = () => Promise.reject(new Error("no pod"));
  readDate = null;
  known.length = 0;
});

afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

describe("journal switcher", () => {
  it("shows only the name with one journal", async () => {
    known.push(home);
    await render();
    expect(switcher()).toBeNull();
    expect(document.body.textContent).toContain("Home");
  });

  it("has the read-it-later list's icon in its top row, with how many wait unread", async () => {
    let opened = 0;
    await render(journal, { onArticles: () => opened++, toRead: 3 });
    const button = document.querySelector<HTMLButtonElement>("[data-pane-articles]")!;
    expect([button.textContent, button.getAttribute("aria-label")]).toEqual(["3", "Articles, 3 to read"]);
    await act(async () => button.click());
    expect(opened).toBe(1);
    // Nothing to read: the icon alone, no number.
    await render(journal, { onArticles: () => opened++ });
    expect(document.querySelector("[data-pane-articles]")!.textContent).toBe("");
    // And none where the page gives no way to the list.
    await render();
    expect(document.querySelector("[data-pane-articles]")).toBeNull();
  });

  it("lists every journal with where it lives, and opens another", async () => {
    known.push(home, work, gone, away, cut);
    await render();
    await act(async () => switcher()!.click());
    expect(items().map((b) => b.textContent)).toEqual([
      "HomeOn the pod · in step",
      "WorkThis computer only",
      "Remove",
      "AwayOn the pod · offline, last synced 2026-10-20 18:05",
      "CutOn the pod · access removed",
    ]);
    expect(items()[2].parentElement!.textContent).toBe("OldFolder not foundRemove");
    expect(document.activeElement).toBe(items()[0]);

    // The open one only closes the menu.
    act(() => items()[0].click());
    expect(items()).toEqual([]);
    expect(switched).toEqual([]);

    await act(async () => switcher()!.click());
    act(() => items()[1].click());
    expect(switched).toEqual([work.path]);
  });

  it("removes a journal whose folder is gone", async () => {
    known.push(home, work, gone);
    await render();
    await act(async () => switcher()!.click());
    await act(async () => items()[2].click());
    expect(forgotten).toEqual([gone.path]);
    expect(switched).toEqual([]);
    await act(async () => switcher()!.click());
    expect(items().map((b) => b.textContent)).toEqual(["HomeOn the pod · in step", "WorkThis computer only"]);
  });

  it("closes on Escape without it reaching the app", async () => {
    known.push(home, work);
    await render();
    await act(async () => switcher()!.click());
    const escape = new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true });
    act(() => void items()[0].dispatchEvent(escape));
    expect(escape.defaultPrevented).toBe(true);
    expect(items()).toEqual([]);
  });
});

describe("weeks in the day list", () => {
  it("finds the Sunday a week starts on", () => {
    expect(weekOf("2026-10-25")).toBe("2026-10-25"); // a Sunday
    expect(weekOf("2026-10-31")).toBe("2026-10-25"); // the Saturday after
    expect(weekOf("2026-11-01")).toBe("2026-11-01");
    expect(weekOf("2027-01-01")).toBe("2026-12-27"); // across a year
  });

  it("finds the week's first day for another week start", () => {
    expect(weekOf("2026-10-25", "monday")).toBe("2026-10-19"); // a Sunday ends the week from Monday
    expect(weekOf("2026-10-26", "monday")).toBe("2026-10-26");
    expect(weekOf("2026-10-27", "wednesday")).toBe("2026-10-21");
    expect(weekOf("2026-10-25", "saturday")).toBe("2026-10-24");
  });

  it("draws a line between weeks, but not where a month's name already divides", async () => {
    const day = (date: string, month: string) => ({ date, label: date.slice(8), month, preview: "", subtitle: "", has_log: true });
    await render({
      ...journal,
      days: [
        day("2026-11-02", "November 2026"),
        day("2026-11-01", "November 2026"),
        day("2026-10-31", "October 2026"),
        day("2026-10-25", "October 2026"),
        day("2026-10-24", "October 2026"),
        day("2026-10-22", "October 2026"),
      ],
    });
    // Each row's text, with "|" for a week's line.
    const list = [...document.querySelectorAll("[data-row], [data-week]")].map((el) => (el.hasAttribute("data-week") ? "|" : el.textContent));
    expect(list).toEqual(["Today", "02", "01", "31", "25", "|", "24", "22"]);
  });

  // Today is 2026-10-26: the months shown in full go back to July 2026.
  const dated = (date: string, month = "October 2026") => ({ date, label: date.slice(8), month, preview: "", subtitle: "", has_log: true });
  const many = [dated("2026-10-25"), dated("2026-10-24"), dated("2026-10-23"), dated("2026-10-22"), dated("2026-09-30", "September 2026"), dated("2026-06-10", "June 2026"), dated("2026-06-09", "June 2026")];
  const shownRows = () => [...document.querySelectorAll("[data-row], [data-fold], [data-month]")].map((el) => el.textContent);

  it("folds to its latest days, the rest under Earlier, and keeps a row for an earlier day that is open", async () => {
    let folds = 0;
    const onFold = () => folds++;
    // Folded: the latest two, then the fold's row with how many it holds.
    await render({ ...journal, days: many }, { daysFolded: true, daysShown: 2, onFold });
    expect(shownRows()).toEqual(["Today", "October 2026", "25", "24", "Earlier · 5 days"]);
    await act(async () => document.querySelector<HTMLButtonElement>("[data-fold]")!.click());
    expect(folds).toBe(1);
    // An earlier day open: its own row above the fold's, under its month's name when that is another.
    await render({ ...journal, days: many }, { daysFolded: true, daysShown: 2, onFold, activeDate: "2026-10-22" });
    expect(shownRows()).toEqual(["Today", "October 2026", "25", "24", "22", "Earlier · 5 days"]);
    await render({ ...journal, days: many }, { daysFolded: true, daysShown: 2, onFold, activeDate: "2026-06-09" });
    expect(shownRows()).toEqual(["Today", "October 2026", "25", "24", "June 2026", "09", "Earlier · 5 days"]);
    // No more days than it shows: nothing to fold.
    await render({ ...journal, days: many }, { daysFolded: true, daysShown: 7, onFold });
    expect(shownRows()).toEqual(["Today", "October 2026", "25", "24", "23", "22", "September 2026", "30", "June 2026", "10", "09"]);
  });

  it("unfolded, lists the recent months in full and each earlier month folded, a month's name folding it", async () => {
    const toggled: string[] = [];
    const more = { daysFolded: false, daysShown: 2, onFold: () => {}, onToggleMonth: (month: string) => toggled.push(month) };
    // The recent months' days, then the earlier months by name and count; the fold's row last, under the list.
    await render({ ...journal, days: many }, more);
    expect(shownRows()).toEqual(["Today", "October 2026", "25", "24", "23", "22", "September 2026", "30", "June 2026· 2", "Fewer days"]);
    const month = (name: string) => [...document.querySelectorAll<HTMLElement>("[data-month]")].find((el) => el.textContent!.startsWith(name))!;
    expect([month("June").getAttribute("aria-expanded"), month("October").getAttribute("aria-expanded")]).toEqual(["false", "true"]);
    await act(async () => month("June").click());
    await act(async () => month("October").click());
    expect(toggled).toEqual(["2026-06", "2026-10"]);
    // An earlier month opened by hand, and a recent one folded.
    await render({ ...journal, days: many }, { ...more, monthsToggled: new Set(["2026-06", "2026-10"]) });
    expect(shownRows()).toEqual(["Today", "October 2026· 4", "September 2026", "30", "June 2026", "10", "09", "Fewer days"]);
    // The way back is under the list, not in it: it stays while the days scroll.
    expect(document.querySelector("[data-fold]")!.closest(".overflow-y-auto")).toBeNull();
    // A day of a folded month opened: its month is asked to unfold.
    toggled.length = 0;
    await render({ ...journal, days: many }, { ...more, activeDate: "2026-06-09" });
    expect(toggled).toEqual(["2026-06"]);
    // A day not read yet (its month just unfolded) has no words until the next refresh.
    await render({ ...journal, days: [{ ...dated("2026-06-10", "June 2026"), detailed: false }] }, { ...more, monthsToggled: new Set(["2026-06"]) });
    expect(document.querySelectorAll("[data-row]")[1].textContent).toBe("10…");
  });

  it("draws the lines where the journal's week starts, and the date picker's columns from that day", async () => {
    const day = (date: string) => ({ date, label: date.slice(8), month: "October 2026", preview: "", subtitle: "", has_log: true });
    await render({ ...journal, days: [day("2026-10-25"), day("2026-10-24"), day("2026-10-19"), day("2026-10-18")] }, { weekStart: "monday" });
    const list = [...document.querySelectorAll("[data-row], [data-week]")].map((el) => (el.hasAttribute("data-week") ? "|" : el.textContent));
    // Sunday the 25th ends the week of Monday the 19th.
    expect(list).toEqual(["Today", "25", "24", "19", "|", "18"]);
    await act(async () => (document.querySelector("[data-go-to-date]") as HTMLElement).click());
    await act(async () => ([...document.querySelectorAll("[data-month-cell]")].find((b) => b.textContent === "Oct") as HTMLElement).click());
    expect([...document.querySelectorAll("[data-weekday]")].map((el) => el.textContent).join("")).toBe("MTWTFSS");
    // October 2026 starts on a Thursday: three blank cells before it from Monday.
    const cells = [...document.querySelector("[data-weekday]")!.parentElement!.children].slice(7);
    expect(cells.findIndex((el) => el.textContent === "1")).toBe(3);
  });

});

describe("go to a date", () => {
  const day = (date: string, has_log = true) => ({ date, label: date.slice(8), month: "", preview: "", subtitle: "", has_log });
  const days = {
    ...journal,
    days: [day("2026-10-25"), day("2026-10-24", false), day("2026-09-03"), day("2025-12-24")].map((d) => ({
      ...d,
      month: new Date(`${d.date}T00:00:00Z`).toLocaleDateString("en-US", { timeZone: "UTC", month: "long", year: "numeric" }),
    })),
  };
  const click = (el: Element | null | undefined) => act(async () => (el as HTMLElement).click());
  const escape = () => act(async () => void window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", cancelable: true })));
  const months = () => [...document.querySelectorAll("[data-month-cell]")].map((b) => b.textContent);
  const title = () => document.querySelector("button[disabled].font-semibold, button.font-semibold.text-accent")?.textContent;

  it("opens from the calendar by Today at this year, then a month's days, then opens a day", async () => {
    await render(days);
    await click(document.querySelector("[data-go-to-date]")); // the calendar by Today
    // This year's months up to today's (October 2026).
    expect(months()).toEqual(["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct"]);
    await click([...document.querySelectorAll("[data-month-cell]")].find((b) => b.textContent === "Oct"));
    expect(title()).toBe("October 2026");
    // Days up to today; only days with a file (or today) can be opened.
    const cell = (date: string) => document.querySelector<HTMLButtonElement>(`[data-day="${date}"]`);
    expect(cell("2026-10-26")).not.toBeNull();
    expect(cell("2026-10-27")).toBeNull();
    expect(cell("2026-10-24")!.disabled).toBe(false);
    expect(cell("2026-10-23")!.disabled).toBe(true);
    await click(cell("2026-10-25"));
    expect(opened).toEqual(["2026-10-25"]);
    expect(document.querySelector("[data-day]")).toBeNull();
  });

  it("has the week's plan by Today, and the date picker at the list's end", async () => {
    let plans = 0;
    await render(days, { onPlan: () => plans++ });
    const today = [...document.querySelectorAll("[data-row]")].find((r) => r.textContent === "Today")!;
    // Today's row is as tall as the search field (search.test.tsx has the field's), and a day's is a list's row.
    expect([...document.querySelectorAll("[data-row]")].filter((r) => r.className.includes("field-h"))).toEqual([today]);
    // And the plan's button beside it is as tall.
    expect(document.querySelector("[data-plan]")!.className).toContain("field-h");
    // Its signpost is as large as Today's icon.
    const width = (el: Element) => el.querySelector("svg")?.getAttribute("width");
    expect(width(document.querySelector("[data-plan]")!)).toBe(width(today));
    expect(width(today)).toBeTruthy();
    // The plan is in Today's row; the date picker is not, and comes after the last day.
    expect(today.parentElement!.querySelector("[data-plan]")).not.toBeNull();
    expect(today.parentElement!.querySelector("[data-go-to-date]")).toBeNull();
    const rows = [...document.querySelectorAll("[data-row], [data-go-to-date]")];
    expect(rows[rows.length - 1].hasAttribute("data-go-to-date")).toBe(true);
    await click(document.querySelector("[data-plan]"));
    expect(plans).toBe(1);
    expect(document.querySelector("[data-plan]")!.getAttribute("aria-pressed")).toBe("false");
    await render(days, { onPlan: () => plans++, planOpen: true });
    expect(document.querySelector("[data-plan]")!.getAttribute("aria-pressed")).toBe("true");
  });

  it("goes back a level with Esc, then to the list", async () => {
    await render(days);
    await click(document.querySelector("[data-go-to-date]"));
    await click(document.querySelector("[data-month-cell]"));
    expect(title()).toBe("January 2026");
    await escape();
    expect(title()).toBe("2026");
    await escape();
    expect(document.querySelector("[data-month-cell]")).toBeNull();
    expect(document.querySelector("[data-row]")).not.toBeNull();
  });

  it("steps between years and months within the journal's days", async () => {
    await render(days);
    await click(document.querySelector("[data-go-to-date]"));
    const button = (label: string) => document.querySelector<HTMLButtonElement>(`button[title="${label}"]`)!;
    expect(button("Next year").disabled).toBe(true);
    await click(button("Previous year"));
    expect(title()).toBe("2025");
    expect(button("Previous year").disabled).toBe(true);
    expect(months()).toHaveLength(12);
  });

  it("takes a typed date in the picker's box: its day, or its month when the day has no file", async () => {
    await render(days, { activeDate: "2026-09-03" });
    await click(document.querySelector("[data-go-to-date]"));
    expect(title()).toBe("2026");
    expect(document.activeElement).toBe(document.querySelector("input"));
    const type = async (text: string) => {
      const box = document.querySelector("input")!;
      await act(async () => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(box, text);
        box.dispatchEvent(new Event("input", { bubbles: true }));
      });
      await act(async () => box.form!.requestSubmit());
    };
    readDate = { from: "2025-12-24", to: "2025-12-24" };
    await type("dec 24");
    expect(opened).toEqual(["2025-12-24"]);

    await render(days);
    await click(document.querySelector("[data-go-to-date]"));
    readDate = { from: "2025-12-25", to: "2025-12-25" };
    await type("dec 25");
    expect(opened).toEqual(["2025-12-24"]);
    expect(title()).toBe("December 2025");
    expect(document.body.textContent).toContain("No day kept for Thu, Dec 25, 2025.");

    readDate = null;
    await type("someday");
    expect(document.body.textContent).toContain("Not a date I know");
  });
});

// With the journal's day summaries off, Rust sends each day's counts as `stats`, and no two words or summary.
describe("a day's row with day summaries off", () => {
  const day = { date: "2026-10-25", label: "Sun 25", month: "October 2026", preview: "rain", subtitle: "", has_log: true };
  const row = (label: string) => [...document.querySelectorAll<HTMLButtonElement>("[data-row]")].find((r) => r.textContent?.includes(label))!;

  it("says a day's words: its counts first, then its two words, then its first line", () => {
    expect(dayWords({ ...day, subtitle: "Drowsy Rain" })).toBe("Drowsy Rain");
    expect(dayWords(day)).toBe("rain");
    expect(dayWords({ ...day, stats: "6 posts · 1 note" })).toBe("6 posts · 1 note");
    expect(dayWords({ ...day, has_log: false })).toBe("no log");
    expect(dayWords({ ...day, has_log: false, stats: "Gone fishing" })).toBe("Gone fishing");
    expect(dayWords({ ...day, detailed: false, stats: "" })).toBe("…");
  });

  it("shows the counts in the row, and no card on hover", async () => {
    vi.useFakeTimers();
    try {
      await render({ ...journal, days: [{ ...day, stats: "6 posts · 1 note" }, { ...day, date: "2026-10-24", label: "Sat 24", has_log: false, stats: "Gone fishing" }] });
      expect(row("Sun 25").textContent).toContain("6 posts · 1 note");
      expect(row("Sat 24").textContent).toContain("Gone fishing");
      await act(async () => {
        row("Sun 25").dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
        vi.advanceTimersByTime(1000);
      });
      expect(document.querySelector("[data-summary]")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("a day's summary", () => {
  const days: JournalInfo["days"] = [
    { date: "2026-10-25", label: "Sun 25", month: "October 2026", preview: "rain", subtitle: "Drowsy Rain", summary: "Rain all day, and a long nap.", has_log: true },
    { date: "2026-10-24", label: "Sat 24", month: "October 2026", preview: "x", subtitle: "Old Day", has_log: true },
  ];
  const row = (label: string) => [...document.querySelectorAll<HTMLButtonElement>("[data-row]")].find((r) => r.textContent?.includes(label))!;
  const press = (el: Element, type: string) => {
    const e = new MouseEvent(type, { bubbles: true, clientX: 5, clientY: 5 });
    Object.defineProperty(e, "pointerType", { value: "touch" });
    el.dispatchEvent(e);
  };

  it("floats beside its row as a card on hover, after a pause", async () => {
    vi.useFakeTimers();
    try {
      await render({ ...journal, days });
      const card = () => document.querySelector("[data-summary]");
      await act(async () => {
        row("Sun 25").dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
        vi.advanceTimersByTime(100);
      });
      // Not while the pointer passes by.
      expect(card()).toBeNull();
      await act(async () => vi.advanceTimersByTime(400));
      expect(card()?.textContent).toBe("Sunday, October 25Drowsy RainRain all day, and a long nap.");
      await act(async () => {
        row("Sun 25").dispatchEvent(new MouseEvent("mouseout", { bubbles: true }));
      });
      expect(card()).toBeNull();
      // A day without one has none.
      await act(async () => {
        row("Sat 24").dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
        vi.advanceTimersByTime(600);
      });
      expect(card()).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("is put away when the list closes, and not back when it opens again", async () => {
    vi.useFakeTimers();
    try {
      await render({ ...journal, days });
      // Hovered, then the list closed (by keyboard, say) before the pointer left.
      await act(async () => {
        row("Sun 25").dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
        vi.advanceTimersByTime(400);
      });
      expect(document.querySelector("[data-summary]")).not.toBeNull();
      await render({ ...journal, days }, { shown: false });
      await render({ ...journal, days }, { shown: true });
      expect(document.querySelector("[data-summary]")).toBeNull();
      // Held on a phone, the same.
      await act(async () => {
        press(row("Sun 25"), "pointerdown");
        vi.advanceTimersByTime(600);
        press(row("Sun 25"), "pointerup");
      });
      expect(document.querySelector("[data-summary]")).not.toBeNull();
      await render({ ...journal, days }, { shown: false });
      await render({ ...journal, days }, { shown: true });
      expect(document.querySelector("[data-summary]")).toBeNull();
      // A hover still waiting when the list closes shows nothing later.
      await act(async () => {
        row("Sun 25").dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
        vi.advanceTimersByTime(100);
      });
      await render({ ...journal, days }, { shown: false });
      await act(async () => vi.advanceTimersByTime(600));
      expect(document.querySelector("[data-summary]")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows under its row when held, without opening it", async () => {
    vi.useFakeTimers();
    try {
      await render({ ...journal, days });
      await act(async () => {
        press(row("Sun 25"), "pointerdown");
        vi.advanceTimersByTime(600);
      });
      expect(document.querySelector("[data-summary-text]")?.textContent).toBe("Rain all day, and a long nap.");
      await act(async () => {
        press(row("Sun 25"), "pointerup");
        row("Sun 25").click();
      });
      expect(opened).toEqual([]);
      // A tap on the card leaves it; its × puts it away.
      await act(async () => (document.querySelector("[data-summary]") as HTMLElement).click());
      expect(document.querySelector("[data-summary]")).not.toBeNull();
      await act(async () => document.querySelector<HTMLButtonElement>('[aria-label="Close the summary"]')!.click());
      expect(document.querySelector("[data-summary]")).toBeNull();
      // A tap opens it.
      await act(async () => {
        press(row("Sun 25"), "pointerdown");
        press(row("Sun 25"), "pointerup");
        row("Sun 25").click();
      });
      expect(opened).toEqual(["2026-10-25"]);
      // A day without one isn't held.
      await act(async () => {
        press(row("Sat 24"), "pointerdown");
        vi.advanceTimersByTime(600);
      });
      expect(document.querySelector("[data-summary]")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("the Days, Notes and Reminders tabs (REM-1, TOP-9)", () => {
  const tab = (name: string) => [...document.querySelectorAll<HTMLButtonElement>('[role="tab"]')].find((b) => b.textContent?.replace(/\d+$/, "") === name)!;
  const lists = [
    { name: "Reminders", open: 3, due: 1, today: 2, soon: 2, late: 1 },
    { name: "Work", open: 1, due: 0, today: 0, soon: 0, late: 0 },
  ];

  it("counts today's reminders due within the hour or past on the tab, none when there are none", async () => {
    await render(journal, { lists });
    expect(tab("Reminders").textContent).toBe("Reminders2");
    expect(tab("Days").getAttribute("aria-selected")).toBe("true");
    await render(journal, { lists: [{ name: "Reminders", open: 3, due: 2, today: 2, soon: 0, late: 0 }] });
    expect(tab("Reminders").textContent).toBe("Reminders");
  });

  it("has three tabs at the pane's top on the desktop, each an icon beside its word", async () => {
    await render(journal, { lists });
    const all = [...document.querySelectorAll<HTMLButtonElement>('[role="tab"]')];
    expect(all.map((t) => t.textContent)).toEqual(["Days", "Notes", "Reminders2"]);
    expect(all.some((t) => t.className.includes("flex-col"))).toBe(false);
    // Above what they list: the tabs come before the first row.
    const list = document.querySelector('[role="tablist"]')!;
    const row = document.querySelector("[data-row]")!;
    expect(list.compareDocumentPosition(row) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    await act(async () => tab("Notes").click());
    expect(tabs).toEqual(["notes"]);
  });

  it("switches the pane, and opens a list", async () => {
    await render(journal, { lists });
    await act(async () => tab("Reminders").click());
    expect(tabs).toEqual(["reminders"]);
    await render(journal, { lists, tab: "reminders", activeList: "Work" });
    const rows = [...document.querySelectorAll<HTMLButtonElement>("[data-row]")];
    expect(rows.map((r) => r.textContent)).toEqual(["Reminders2 today", "Work1"]);
    expect(rows[1].dataset.active).toBe("true");
    await act(async () => rows[0].click());
    expect(openedLists).toEqual(["Reminders"]);
  });

  it("shows the agent's jobs after my lists, by its name (JOB-1)", async () => {
    await render(journal, { lists: [...lists, { name: "@jobs", open: 2, due: 0, today: 0, soon: 0, late: 0 }], tab: "reminders", agentName: "Iris" });
    const rows = [...document.querySelectorAll<HTMLButtonElement>("[data-row]")];
    expect(rows.map((r) => r.textContent)).toEqual(["Reminders2 today", "Work1", "Iris's jobs2"]);
    // Not counted on the tab.
    expect(tab("Reminders").textContent).toBe("Reminders2");
    await act(async () => rows[2].click());
    expect(openedLists).toEqual(["@jobs"]);
  });
});

describe("the Notes tab (TOP-9, TOP-1)", () => {
  const notes = [
    { name: "Kotor and Nikko trip", title: "Kotor and Nikko trip", summary: "A week away in the spring", status: "active" as const, color: "teal", new: 2, full: false },
    { name: "Origami 4.5", title: "Origami 4.5", summary: "What's in Origami 4.5", status: "active" as const, color: "blue", new: 0, full: false },
    { name: "Garden", title: "Garden", summary: "The spring garden", status: "archived" as const, color: null, new: 0, full: false },
  ];
  const rows = () => [...document.querySelectorAll<HTMLButtonElement>("[data-row]")];
  const button = (text: string) => [...document.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === text)!;
  const box = () => document.querySelector<HTMLInputElement>("[role=dialog] input")!;
  // The pane's "+" beside the filter.
  const newNote = () => document.querySelector<HTMLButtonElement>('button[aria-label="Make a note"]')!;
  const type = async (text: string) => {
    await act(async () => {
      const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
      set.call(box(), text);
      box().dispatchEvent(new Event("input", { bubbles: true }));
    });
  };

  it("lists the active notes with their counts of New, the archived folded", async () => {
    await render(journal, { tab: "notes", notes, activeNote: "Origami 4.5" });
    expect(rows().map((r) => r.textContent)).toEqual(["Kotor and Nikko trip2", "Origami 4.5"]);
    expect(rows()[1].dataset.active).toBe("true");
    await act(async () => rows()[0].click());
    expect(openedNotes).toEqual(["Kotor and Nikko trip"]);
    await act(async () => button("Archived · 1").click());
    expect(rows().map((r) => r.textContent)).toContain("Garden");
  });

  it("deletes an archived note from its row in the list, with a bin; not an active one (2026-12-01)", async () => {
    const deleted: string[] = [];
    await render(journal, { tab: "notes", notes, onDeleteNote: (name, title) => void deleted.push(`${name}|${title}`) });
    expect(document.querySelector('[aria-label^="Delete "]')).toBeNull();
    await act(async () => button("Archived · 1").click());
    const bins = [...document.querySelectorAll<HTMLButtonElement>('[aria-label^="Delete "]')];
    expect(bins.map((b) => b.getAttribute("aria-label"))).toEqual(["Delete Garden"]);
    await act(async () => bins[0].click());
    // The app asks before it deletes; the note isn't opened by the press.
    expect(deleted).toEqual(["Garden|Garden"]);
    expect(openedNotes).toEqual([]);
  });

  it("draws a note written by hand as any other: its dot, and no switch of kind in the box (one note)", async () => {
    const note = { name: "Reading list", title: "Reading list", summary: "", status: "active" as const, color: "mauve", new: 0, full: false };
    await render(journal, { tab: "notes", notes: [...notes, note] });
    const row = (name: string) => rows().find((r) => r.textContent!.startsWith(name))!;
    expect(row("Reading list").textContent).toBe("Reading list");
    expect(row("Reading list").title).toBe("");
    expect(row("Reading list").querySelector<HTMLElement>("span span")!.style.backgroundColor).not.toBe("");
    expect(row("Reading list").querySelector("svg")).toBeNull();
    await act(async () => newNote().click());
    expect(document.querySelector("[role=dialog] [role=radiogroup]")).toBeNull();
  });

  it("makes a note by its name alone, no agent asked (TC-4)", async () => {
    created = [];
    let asked = 0;
    noteCheck = () => {
      asked++;
      return Promise.resolve({ title: "x" });
    };
    await render(journal, { tab: "notes" });
    await act(async () => newNote().click());
    // No description or format to fill in.
    expect(document.querySelectorAll("[role=dialog] textarea").length).toBe(0);
    expect(button("Create").disabled).toBe(true);
    await type("  Kotor   trip ");
    await act(async () => button("Create").click());
    expect([created, asked]).toEqual([["Kotor trip"], 0]);
    expect(openedNotes).toEqual(["made Kotor trip"]);
  });

  it("says in the box why a note wasn't made, until I change its name", async () => {
    created = [];
    await render(journal, { tab: "notes" });
    await act(async () => newNote().click());
    await type("Kotor/Ostia");
    await act(async () => button("Create").click());
    expect(created).toEqual([]);
    expect(document.querySelector("[role=dialog] [role=alert]")?.textContent).toContain("A note's title can't have /");
    await type("Kotor and Nikko");
    expect(document.querySelector("[role=dialog] [role=alert]")).toBeNull();
    await act(async () => button("Create").click());
    expect(created).toEqual(["Kotor and Nikko"]);
  });

  it("opens the box from a log, the agent's name filled in, the log going in once it is made", async () => {
    created = [];
    const asked: string[] = [];
    noteCheck = (words) => {
      asked.push(words);
      return Promise.resolve({ title: "Origami plugins" });
    };
    await render(journal, { tab: "notes", noteStart: { label: "what's the plugin in origami?", target: "2026-11-07.md#11:02", n: 1 } });
    expect(asked).toEqual(["what's the plugin in origami?"]);
    expect(document.querySelector("[role=dialog] p")?.textContent).toBe("what's the plugin in origami?");
    expect(box().value).toBe("Origami plugins");
    await act(async () => button("Create").click());
    expect(created).toEqual(["Origami plugins"]);
    expect(openedNotes).toEqual(["made Origami plugins from 2026-11-07.md#11:02"]);
  });

  it("keeps my own name over the agent's, and takes mine without an agent", async () => {
    created = [];
    let answer: (v: { title: string }) => void = () => {};
    noteCheck = () => new Promise((resolve) => (answer = resolve));
    await render(journal, { tab: "notes", noteStart: { label: "the resort is booked", target: "2026-11-07.md#11:02", n: 1 } });
    expect(box().placeholder).toBe("Naming it…");
    await type("Kotor");
    await act(async () => answer({ title: "Kotor and Nikko trip" }));
    expect(box().value).toBe("Kotor");
    await act(async () => button("Create").click());
    expect(created).toEqual(["Kotor"]);
    // No agent: the box waits for my name.
    created = [];
    noteCheck = () => Promise.reject(new Error("no pod"));
    await render(journal, { tab: "notes", noteStart: { label: "a log", target: "2026-11-07.md#11:03", n: 2 } });
    expect(box().value).toBe("");
    await type("Notes");
    await act(async () => button("Create").click());
    expect(created).toEqual(["Notes"]);
  });

  it("asks before a click outside drops a box started from a log, and spends the start once it closes", async () => {
    created = [];
    let spent = 0;
    noteCheck = () => Promise.resolve({ title: "Origami plugins" });
    const start = { label: "what's the plugin in origami?", target: "2026-11-07.md#11:02", n: 1 };
    await render(journal, { tab: "notes", noteStart: start, onNoteStartDone: () => spent++ });
    const backdrop = () => document.querySelector('[role="dialog"][aria-label="New note"]')!.parentElement!;
    // No answer to the question here (no Dialogs): it stays, as for Keep editing.
    await act(async () => void backdrop().dispatchEvent(new MouseEvent("mousedown", { bubbles: true })));
    expect(box().value).toBe("Origami plugins");
    expect(spent).toBe(0);
    await act(async () => button("Cancel").click());
    expect(document.querySelector('[aria-label="New note"]')).toBeNull();
    expect(spent).toBe(1);
    expect(created).toEqual([]);
  });
});

describe("the Notes tab", () => {
  it("counts the notes of Recent with logs in their New, the agent's and mine alike", async () => {
    // The developer's screenshot, 2026-12-02: the tab said 3 over a list where five notes said "N new".
    const recent = (name: string, kept: number, threads: string[]) => ({ name, title: name, color: null, at: "2026-10-26 00:05", why: "check" as const, new: kept, proposals: threads.map((thread) => ({ thread, note: name, words: "w", line: "adds x", proposed: "2026-10-26 00:05" })) });
    await render(journal, { recentNotes: [recent("Kotor", 0, ["2026-10-25.md#09:00", "2026-10-25.md#10:00"]), recent("X posts", 1, []), recent("Feature ideas", 2, ["2026-10-25.md#09:00"]), recent("Done", 0, [])] });
    expect(document.querySelector('[aria-label="3 notes with new logs"]')?.textContent).toBe("3");
    await render(journal, { recentNotes: [recent("Done", 0, [])] });
    expect(document.querySelector('[aria-label$="with new logs"]')).toBeNull();
  });
});
