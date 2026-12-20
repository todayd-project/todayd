// @vitest-environment jsdom
//
// A note shared on the web (NoteShare.tsx; docs/epics/share-note.md,
// SHARE-3): nothing shows without a hosted pod; the menu's line opens the
// box; once shared a mark says so, with the link, the description and Stop.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { ShareState } from "./api";

const LINK = "https://share.example.org/n/AbCdEfGhIjKlMnOpQrStUv";
let pod: ShareState;
let calls: string[];
let refuse: { kind: string; message: string } | null;
let sharedNames: string[];

vi.mock("./api", () => ({
  isApiError: (e: unknown) => typeof e === "object" && e !== null && "kind" in e,
  api: {
    notesShared: async () => sharedNames,
    noteShareState: async () => pod,
    noteShare: async (name: string, description: string) => {
      calls.push(`share ${name}: ${description}`);
      if (refuse) throw refuse;
      sharedNames = [name];
      return (pod = { offered: true, shared: { link: LINK, description: description.trim() } });
    },
    noteShareDescribe: async (name: string, description: string) => {
      calls.push(`describe ${name}: ${description}`);
      return (pod = { offered: true, shared: { link: LINK, description: description.trim() } });
    },
    noteShareStop: async (name: string) => {
      calls.push(`stop ${name}`);
      sharedNames = [];
      return (pod = { offered: true });
    },
  },
}));
const { NoteShare, NoteDot, setSharedNotes } = await import("./NoteShare");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let can: boolean[];
beforeEach(() => {
  root = createRoot(document.body.appendChild(document.createElement("div")));
  pod = { offered: true };
  calls = [];
  can = [];
  refuse = null;
  sharedNames = [];
  setSharedNotes([]);
});
afterEach(() => act(() => root.unmount()));

const show = (ask = 0) =>
  act(async () =>
    root.render(
      <>
        <NoteShare name="Kyoto trip" ask={ask} save={async () => void calls.push("saved")} onCanShare={(c) => can.push(c)} />
        <NoteDot name="Kyoto trip" color="teal" />
      </>,
    ),
  );
const $ = (q: string) => document.querySelector<HTMLElement>(q);
const press = (words: string) =>
  act(async () => {
    const b = [...document.querySelectorAll("button")].find((b) => b.textContent?.trim() === words);
    if (!b) throw new Error(`no button "${words}" in: ${document.body.textContent}`);
    b.click();
  });
const type = (text: string) =>
  act(async () => {
    const box = $("textarea") as HTMLTextAreaElement;
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(box, text);
    box.dispatchEvent(new Event("input", { bubbles: true }));
  });

it("shows nothing for a journal whose pod doesn't share", async () => {
  pod = { offered: false };
  await show();
  await show(1);
  expect(can.at(-1)).toBe(false);
  expect(document.body.textContent).toBe("");
});

it("shares from the menu's line, saving first, then says so plainly", async () => {
  await show();
  expect(can.at(-1)).toBe(true);
  expect($("[data-note-shared]")).toBeNull();
  expect($("[data-share-box]")).toBeNull();

  await show(1);
  expect($("[data-share-box]")!.textContent).toContain("Anyone with the link can read this note");
  await type("  Our week in Kyoto, for the grandparents. ");
  await press("Share");
  expect(calls).toEqual(["saved", "share Kyoto trip:   Our week in Kyoto, for the grandparents. "]);
  // The mark by the title, the link in the box, and the row's mark in the list.
  expect($("[data-note-shared]")!.textContent).toContain("shared");
  expect($("[data-share-link]")!.textContent).toBe(LINK);
  expect($("[data-shared]")).not.toBeNull();
  expect(can.at(-1)).toBe(false);
});

it("says why a share was refused and shares nothing", async () => {
  refuse = { kind: "share", message: "An index isn't shared: share the notes it lists" };
  await show();
  await show(1);
  await press("Share");
  expect($("[data-share-failed]")!.textContent).toBe("An index isn't shared: share the notes it lists");
  expect($("[data-note-shared]")).toBeNull();
  refuse = { kind: "offline", message: "The pod can't be reached" };
  await press("Share");
  expect($("[data-share-failed]")!.textContent).toContain("Offline");
});

it("changes the description of a shared note, and holds one that is too long", async () => {
  pod = { offered: true, shared: { link: LINK, description: "Our week." } };
  await show();
  await act(async () => $("[data-note-shared]")!.click());
  expect(($("textarea") as HTMLTextAreaElement).value).toBe("Our week.");
  // Unchanged, there is nothing to save.
  expect(document.body.textContent).not.toContain("Save description");
  await type("x".repeat(501));
  expect(document.body.textContent).toContain("501 characters: 500 at most.");
  expect([...document.querySelectorAll("button")].find((b) => b.textContent === "Save description")!.disabled).toBe(true);
  await type("Our week in Kyoto.");
  await press("Save description");
  expect(calls).toEqual(["describe Kyoto trip: Our week in Kyoto."]);
  expect(document.body.textContent).not.toContain("Save description");
});

it("stops sharing only after asking once more", async () => {
  pod = { offered: true, shared: { link: LINK, description: "", failed: "A picture is over 10 MB" } };
  sharedNames = ["Kyoto trip"];
  setSharedNotes(sharedNames);
  await show();
  expect($("[data-shared]")).not.toBeNull();
  await act(async () => $("[data-note-shared]")!.click());
  expect($("[data-share-behind]")!.textContent).toContain("A picture is over 10 MB");
  await press("Stop sharing…");
  expect(calls).toEqual([]);
  expect($("[data-share-stop-words]")!.textContent).toBe("This link stops working for good. Sharing again makes a new link.");
  await press("Keep");
  await press("Stop sharing…");
  await press("Stop");
  expect(calls).toEqual(["stop Kyoto trip"]);
  expect($("[data-note-shared]")).toBeNull();
  expect($("[data-share-box]")).toBeNull();
  expect($("[data-shared]")).toBeNull();
  expect(can.at(-1)).toBe(true);
});

// A shared note archived (the developer, 2026-12-19): it asks first, since archived it would stay on the web out of sight.
const { beforeArchive } = await import("./NoteShare");
const { Dialogs } = await import("./dialog");

it("archives a note that isn't shared without a word", async () => {
  await act(async () => root.render(<Dialogs />));
  expect(await beforeArchive("Kyoto trip", "Kyoto trip")).toBe(true);
  expect(document.querySelector("[role=alertdialog]")).toBeNull();
  expect(calls).toEqual([]);
});

it("asks before a shared note is archived: stop sharing, keep sharing, or neither", async () => {
  await act(async () => root.render(<Dialogs />));
  const asked = async (answer: string) => {
    sharedNames = ["Kyoto trip"];
    setSharedNotes(sharedNames);
    calls = [];
    let go: Promise<boolean>;
    await act(async () => void (go = beforeArchive("Kyoto trip", "Kyoto")));
    const box = document.querySelector("[role=alertdialog]")!;
    expect(box.textContent).toContain('"Kyoto" is shared on the web');
    expect(box.textContent).toContain("Archived, it stays readable by its link.");
    await press(answer);
    return go!;
  };
  expect(await asked("Cancel")).toBe(false);
  expect(calls).toEqual([]);
  expect(await asked("Archive, keep sharing")).toBe(true);
  expect(calls).toEqual([]);
  expect(await asked("Stop sharing and archive")).toBe(true);
  expect(calls).toEqual(["stop Kyoto trip"]);
  // Stopped, its row has its dot again.
  await act(async () => root.render(<NoteDot name="Kyoto trip" color="teal" />));
  expect($("[data-shared]")).toBeNull();
});

// Everything the journal shares, in settings (the developer, 2026-12-20): one place to look over and stop.
const { SharedNotes } = await import("./NoteShare");

it("lists every shared note in settings, and stops one after asking once more", async () => {
  const all = [
    { name: "Kyoto trip", title: "Kyoto", link: LINK, description: "" },
    { name: "Foodies", title: "Foodies", link: "https://share.example.org/n/Yk3vP9aQ2mLr7TbY0cHd5w", description: "", failed: "A picture is over 10 MB" },
  ];
  let listed = { offered: true, shares: all };
  const { api } = await import("./api");
  (api as unknown as { notesShares: () => Promise<unknown> }).notesShares = async () => listed;
  (api as unknown as { noteShareStop: (name: string) => Promise<unknown> }).noteShareStop = async (name) => {
    calls.push(`stop ${name}`);
    listed = { offered: true, shares: listed.shares.filter((s) => s.name !== name) };
    return { offered: true };
  };
  const opened: string[] = [];
  await act(async () => root.render(<SharedNotes onOpen={(name) => opened.push(name)} />));
  const rows = () => [...document.querySelectorAll<HTMLElement>("[data-shared-note]")];
  expect(rows().map((r) => r.dataset.sharedNote)).toEqual(["Kyoto trip", "Foodies"]);
  expect(rows()[0].textContent).toContain(LINK);
  expect(rows()[1].textContent).toContain("A picture is over 10 MB");
  await press("Kyoto");
  expect(opened).toEqual(["Kyoto trip"]);

  const inRow = (row: HTMLElement, words: string) => act(async () => [...row.querySelectorAll("button")].find((b) => b.textContent?.trim() === words)!.click());
  await inRow(rows()[1], "Stop sharing…");
  expect(calls).toEqual([]);
  expect(rows()[1].textContent).toContain("The link stops working for good.");
  await inRow(rows()[1], "Keep");
  await inRow(rows()[1], "Stop sharing…");
  await inRow(rows()[1], "Stop");
  expect(calls).toEqual(["stop Foodies"]);
  expect(rows().map((r) => r.dataset.sharedNote)).toEqual(["Kyoto trip"]);

  // None shared: said in a line. A pod that doesn't share: nothing at all.
  listed = { offered: true, shares: [] };
  await act(async () => root.render(<div key="a"><SharedNotes /></div>));
  expect(document.body.textContent).toContain("No note of this journal is shared.");
  listed = { offered: false, shares: [] };
  await act(async () => root.render(<div key="b"><SharedNotes /></div>));
  expect(document.body.textContent).toBe("");
});
