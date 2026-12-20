// @vitest-environment jsdom
//
// A note's Sources and Linked from, parts of its one foot line with its
// comments (docs/epics/links.md, LINK-6; the line on the thread is in
// notethreads.test.ts). What a link is, and which files link the note, are
// Rust's (core/src/links.rs): here the page is given what `note_links` would answer.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { LinkFrom, NoteLink, NoteLinks as Links } from "./api";
import { NoteFootLine, NoteLinkList, deleteMessage, footParts, type FootList } from "./NoteLinks";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const LINKS: Links = {
  sources: [
    { kind: "log", target: "2026-12-03.md#01:01", words: "the ryokan's price" },
    { kind: "note", target: "notes/Packing.md#Coats", words: "Packing" },
    { kind: "web", target: "https://kadensho.example", words: "its site" },
  ],
  linked_from: [
    { path: "notes/Osaka.md", title: "Osaka", index: false, archived: false, color: "teal" },
    { path: "2026-12-02.md", title: "Wednesday, December 2", index: false, archived: false, color: null },
  ],
  said: "Linked from 1 note and 1 day",
};

let root: Root;
let host: HTMLDivElement;
let opened: string[];
let takenOut: string[];

beforeEach(() => {
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  opened = [];
  takenOut = [];
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

function list(which: FootList, archived = false) {
  act(() =>
    root.render(
      <NoteLinkList
        which={which}
        links={LINKS}
        onOpenLink={(l: NoteLink) => opened.push(`${l.kind} ${l.target}`)}
        onOpenFrom={(f: LinkFrom) => opened.push(`from ${f.path}`)}
        onTakeOut={archived ? undefined : (t) => takenOut.push(t)}
      />,
    ),
  );
}

const click = (el: Element | null) => act(() => (el as HTMLElement).click());

describe("a note's foot line", () => {
  it("has a part for each list that has something, saying how many, the open one marked", () => {
    expect(footParts(LINKS, null)).toEqual([
      { key: "sources", label: "3 sources", open: false },
      { key: "linked_from", label: "linked from 2", open: false },
    ]);
    expect(footParts(LINKS, "linked_from").map((p) => p.open)).toEqual([false, true]);
    expect(footParts({ ...LINKS, sources: [LINKS.sources[0]], linked_from: [] }, null)).toEqual([{ key: "sources", label: "1 source", open: false }]);
    expect(footParts({ sources: [], linked_from: [], said: null }, null)).toEqual([]);
    expect(footParts(null, null)).toEqual([]);
  });

  it("drawn by the page for a note with no comments: one row of parts, each pressed by its key; nothing with none", () => {
    const pressed: string[] = [];
    act(() => root.render(<NoteFootLine parts={footParts(LINKS, "sources")} onPress={(k) => pressed.push(k)} />));
    const buttons = [...host.querySelectorAll("[data-note-foot] button")];
    expect(buttons.map((b) => b.textContent)).toEqual(["3 sources", "linked from 2"]);
    for (const b of buttons) click(b);
    expect(pressed).toEqual(["sources", "linked_from"]);
    act(() => root.render(<NoteFootLine parts={[]} onPress={() => {}} />));
    expect(host.querySelector("[data-note-foot]")).toBeNull();
  });
});

describe("a foot part's list", () => {
  it("lists each link by its words with its kind, and opens each by a click", () => {
    list("sources");
    const sources = [...host.querySelectorAll("[data-sources] li")];
    expect(sources.map((li) => li.textContent)).toEqual(["the ryokan's price", "Packing", "its site"]);
    expect(sources.map((li) => li.querySelector("[aria-label]")?.getAttribute("aria-label"))).toEqual(["A log", "A note", "A web page"]);
    for (const li of sources) click(li.querySelector("button"));
    list("linked_from");
    const from = [...host.querySelectorAll("[data-linked-from] li")];
    expect(from.map((li) => li.textContent)).toEqual(["Osaka", "Wednesday, December 2"]);
    for (const li of from) click(li.querySelector("button"));
    expect(opened).toEqual(["log 2026-12-03.md#01:01", "note notes/Packing.md#Coats", "web https://kadensho.example", "from notes/Osaka.md", "from 2026-12-02.md"]);
  });

  it("has an X on a log's row alone, which takes the log out; none on an archived note", () => {
    list("sources");
    const xs = [...host.querySelectorAll("[data-take-out]")];
    expect(xs.length).toBe(1);
    click(xs[0]);
    expect(takenOut).toEqual(["2026-12-03.md#01:01"]);
    list("sources", true);
    expect(host.querySelectorAll("[data-take-out]").length).toBe(0);
  });
});

describe("the delete box (LINK-9)", () => {
  it("says what links the note first, and nothing of links when none do", () => {
    expect(deleteMessage("Linked from 3 notes")).toMatch(/^Linked from 3 notes: those links will lead nowhere\. Its document and comments go/);
    expect(deleteMessage(null)).toMatch(/^Its document and comments go/);
  });
});
