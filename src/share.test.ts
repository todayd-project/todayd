// @vitest-environment jsdom
//
// Sharing to todayd (share.ts): what a share's new entry says, and that
// each share is a new entry with a reply started under it.

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("./api", () => ({ api: {} }));
const { addSharedEntry, shareBody, todaysEditor } = await import("./share");
const { dayLog, entries, journalDate, threadOpen } = await import("./entries");

const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((v) => v.destroy()));

describe("a share's entry", () => {
  it("has the images, then the subject unless the text has it, then the text", () => {
    expect(shareBody({ text: "https://x.com/example/status/1", files: [] }, [])).toBe("https://x.com/example/status/1");
    expect(shareBody({ text: " https://example.com/a \n", subject: "A page", files: [] }, [])).toBe("A page\nhttps://example.com/a");
    expect(shareBody({ text: "A page https://example.com/a", subject: "A page", files: [] }, [])).toBe("A page https://example.com/a");
    expect(shareBody({ files: ["/c/shared/0-a.png"] }, ["![a](attachments/2026-11-06/a.png)"])).toBe("![a](attachments/2026-11-06/a.png)");
    expect(shareBody({ text: "look", files: ["x"] }, ["![a](a.png)", "![b](b.png)"])).toBe("![a](a.png)\n![b](b.png)\nlook");
    expect(shareBody({ text: "  ", subject: null, files: [] }, [])).toBe("");
  });

  it("is a new entry each time, even with the last share's thread open", () => {
    const today = journalDate(new Date(), 0);
    const state = EditorState.create({
      doc: "<!-- entry 08:00 -->\nMorning.\n",
      extensions: [entries, dayLog({ date: today, today: true, dayStart: () => 0 })],
    });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    expect(addSharedEntry(view, today, 0, "https://x.com/example/status/1")).toBe(true);
    expect(threadOpen(view.state)).toBe(true);
    // Sent: it came whole, for the pod to act on at once.
    expect(view.state.doc.toString()).toMatch(/<!-- entry \d\d:\d\d sent -->\nhttps:\/\/x\.com\/example\/status\/1\n/);
    expect(addSharedEntry(view, today, 0, "![a](attachments/a.png)")).toBe(true);
    const doc = view.state.doc.toString();
    const entryMarkers = doc.match(/<!-- entry /g)!.length;
    expect(entryMarkers, doc).toBe(3);
    // The photo is an entry of its own, not a reply in the tweet's thread.
    expect(doc.indexOf("![a]")).toBeGreaterThan(doc.lastIndexOf("<!-- entry "));
  });

  it("takes a verse with Windows line breaks, the cursor after it", () => {
    // The developer's finding, 2026-11-11: a reading app's share failed with
    // "RangeError: Selection points outside of document".
    const today = journalDate(new Date(), 0);
    const state = EditorState.create({ doc: "<!-- entry 08:00 -->\nMorning.\n", extensions: [entries, dayLog({ date: today, today: true, dayStart: () => 0 })] });
    const view = new EditorView({ state, parent: document.body });
    views.push(view);
    const verse = "To be, or not to be,\r\nthat is the question.\r\nHamlet 3.1";
    expect(shareBody({ text: verse, files: [] }, [])).toBe("To be, or not to be,\nthat is the question.\nHamlet 3.1");
    // Even given as it came.
    expect(addSharedEntry(view, today, 0, verse)).toBe(true);
    const doc = view.state.doc.toString();
    expect(doc).toContain("that is the question.\nHamlet 3.1\n");
    expect(view.state.doc.lineAt(view.state.selection.main.head).number).toBeGreaterThan(view.state.doc.lineAt(doc.indexOf("Hamlet 3.1")).number);
  });
});

describe("a share after the day changed", () => {
  // The page as App.tsx gives it: `night` is the app left on yesterday, which it still takes for today.
  function page(yesterdayWritten: boolean) {
    const old = { doc: "yesterday" } as unknown as EditorView;
    const fresh = { doc: "today" } as unknown as EditorView;
    const s = { today: "2026-11-26", date: "2026-11-26", opened: 1, view: old as EditorView | null, due: false, calls: [] as string[] };
    // The editor of a day opened comes a moment after it (React draws it).
    const open = (date: string) => {
      s.date = date;
      s.opened++;
      setTimeout(() => (s.view = fresh), 5);
    };
    return {
      s,
      old,
      fresh,
      checkToday: async () => {
        s.calls.push("check");
        s.today = "2026-11-27";
        // An empty day is left quietly, without the template; a written one stays open.
        if (!yesterdayWritten) {
          open(s.today);
          s.due = true;
        }
      },
      startToday: () => {
        if (!s.due) return null;
        s.due = false;
        s.calls.push("template");
        open(s.today);
        return Promise.resolve();
      },
      openToday: async () => {
        s.calls.push("open");
        open(s.today);
      },
      today: () => s.today,
      date: () => s.date,
      opened: () => s.opened,
      view: () => s.view,
    };
  }

  it("lands on the new day, not on yesterday's log left open with entries", async () => {
    const p = page(true);
    expect(await todaysEditor(p, 50, 2)).toBe(p.fresh);
    expect(p.s.date).toBe("2026-11-27");
    expect(p.s.calls).toEqual(["check", "open"]);
  });

  it("starts the new day with its template when yesterday was empty", async () => {
    const p = page(false);
    expect(await todaysEditor(p, 50, 2)).toBe(p.fresh);
    expect(p.s.calls).toEqual(["check", "template"]);
  });

  it("takes the editor already up when today is open", async () => {
    const p = page(true);
    p.checkToday = async () => {};
    expect(await todaysEditor(p, 50, 2)).toBe(p.old);
    expect(p.s.calls).toEqual([]);
  });

  it("gives none when today can't be opened", async () => {
    const p = page(true);
    p.openToday = async () => {};
    expect(await todaysEditor(p, 3, 1)).toBeNull();
  });
});
