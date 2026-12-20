// @vitest-environment jsdom
//
// Image links in the note (images.ts): drawn as their name with an ×, the
// path never shown, and the × taking the link out.

import { afterEach, describe, expect, it, vi } from "vitest";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { api } from "./api";
import { hideMarkup } from "./markup";
import { fromFolder, imageDir, images, insertImageLinks, removeImage } from "./images";
import { ask } from "./dialog";

// The × asks first (dialog.tsx); each test answers.
vi.mock("./dialog", () => ({ ask: vi.fn() }));
/** Lets the answer to `ask` arrive. */
const answered = () => new Promise((resolve) => setTimeout(resolve));

// api.ts listens for Tauri events as it loads; there is no Tauri here.
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => {}) }));
vi.mock("@tauri-apps/api/core", () => ({ convertFileSrc: (p: string) => `journal://${p}`, invoke: vi.fn() }));
vi.spyOn(api, "imagesExist").mockImplementation((paths) => Promise.resolve(paths.map(() => true)));

const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((v) => v.destroy()));

function setup(doc: string, cursor = 0, readOnly = false) {
  const view = new EditorView({
    state: EditorState.create({
      doc,
      selection: { anchor: cursor },
      extensions: [markdown({ base: markdownLanguage }), hideMarkup, images, EditorState.readOnly.of(readOnly)],
    }),
    parent: document.body,
  });
  views.push(view);
  return view;
}

const LINK = "![photo](attachments/2026-11-04/photo.jpg)";
const SHOWN = `${LINK} <!-- shown -->`;

describe("an agent's picture", () => {
  it("is marked to be drawn small, and inside the thread in a reply; mine isn't", async () => {
    const { entries } = await import("./entries");
    const doc = `<!-- entry 09:00 -->\n${SHOWN}\n<!-- reply 09:06 by a1 "Iris" -->\nPrices fell.\n\n![chart](attachments/2026-11-04/chart.png) <!-- shown -->\n\nMore.\n\n<!-- entry 09:10 by a1 "Iris" -->\n![meme](attachments/2026-11-04/meme.png) <!-- shown -->\n`;
    const view = new EditorView({ state: EditorState.create({ doc, extensions: [markdown({ base: markdownLanguage }), entries, hideMarkup, images] }), parent: document.body });
    views.push(view);
    const drawn = [...view.contentDOM.querySelectorAll(".cm-image")].map((el) => el.className);
    expect(drawn).toEqual(["cm-image", "cm-image cm-image-agent cm-image-reply", "cm-image cm-image-agent"]);
  });

  it("of mine in a reply is inside the thread too, at its full size", async () => {
    const { entries } = await import("./entries");
    const doc = `<!-- entry 09:00 -->\nA list.\n<!-- reply 09:06 -->\n${SHOWN}\n`;
    const view = new EditorView({ state: EditorState.create({ doc, extensions: [markdown({ base: markdownLanguage }), entries, hideMarkup, images] }), parent: document.body });
    views.push(view);
    expect([...view.contentDOM.querySelectorAll(".cm-image")].map((el) => el.className)).toEqual(["cm-image cm-image-reply"]);
  });
});

describe("a folded thread", () => {
  it("hides the picture under its last line, and unfolded shows it", async () => {
    const { entries } = await import("./entries");
    const rest = `\nA list.\n<!-- reply 09:06 -->\n${SHOWN}\n<!-- entry 09:10 -->\n${SHOWN}\n`;
    const make = (doc: string) => {
      const view = new EditorView({ state: EditorState.create({ doc, extensions: [markdown({ base: markdownLanguage }), entries, hideMarkup, images] }), parent: document.body });
      views.push(view);
      return view;
    };
    const folded = make(`<!-- entry 09:00 folded -->${rest}`);
    expect(folded.contentDOM.querySelector(".cm-folded")).not.toBeNull();
    // The next entry's picture stays.
    expect([...folded.contentDOM.querySelectorAll(".cm-image")].map((el) => el.className)).toEqual(["cm-image"]);
    // Unfolded by a change to the marker: the picture is back.
    folded.dispatch({ changes: { from: "<!-- entry 09:00".length, to: "<!-- entry 09:00 folded".length } });
    expect(folded.contentDOM.querySelectorAll(".cm-image").length).toBe(2);
  });
});

describe("an image link", () => {
  it("is drawn as its name, also on the cursor's line", () => {
    const view = setup(`${LINK} <!-- shown -->`, 0);
    const text = view.contentDOM.textContent;
    expect(text).toContain("photo");
    expect(text).not.toContain("attachments");
    expect(text).not.toContain("shown");
  });

  it("is drawn when its file's name has a space that isn't the plain one, as a Mac's screenshot has", () => {
    // U+202F, a narrow no-break space, before PM; written so by builds before 2026-12-11.
    const view = setup("![shot](attachments/2026-12-11/Screenshot%20at%205.46.27\u202fPM.png)");
    expect(view.contentDOM.querySelector(".cm-image-link")?.firstChild?.textContent).toBe("shot");
    expect(view.contentDOM.textContent).not.toContain("attachments");
  });

  it("is drawn as the file's name when it has no alt text", () => {
    const view = setup("![](attachments/2026-11-04/IMG_0001.jpg)");
    expect(view.contentDOM.querySelector(".cm-image-link")?.firstChild?.textContent).toBe("IMG_0001.jpg");
  });

  it("has its trash button on the shown image, not beside its name, and none on a read-only day", () => {
    expect(setup(LINK).contentDOM.querySelector(".cm-image-remove")).toBeNull();
    expect(setup(SHOWN).contentDOM.querySelector(".cm-image-item .cm-image-remove")).not.toBeNull();
    expect(setup(SHOWN, 0, true).contentDOM.querySelector(".cm-image-remove")).toBeNull();
  });

  it("shows and hides its image with a press on the name", () => {
    const view = setup(LINK);
    const press = () =>
      view.contentDOM.querySelector(".cm-image-link")!.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    press();
    expect(view.state.doc.toString()).toBe(`${LINK} <!-- shown -->`);
    press();
    expect(view.state.doc.toString()).toBe(LINK);
  });
});

describe("an image link in a note", () => {
  it("is read from notes/, and one written from the journal's root still works", () => {
    const shown = (doc: string) => {
      const view = new EditorView({
        state: EditorState.create({ doc, extensions: [markdown({ base: markdownLanguage }), hideMarkup, images, imageDir.of("notes/")] }),
        parent: document.body,
      });
      views.push(view);
      return view.contentDOM.querySelector<HTMLImageElement>(".cm-image img")?.getAttribute("src");
    };
    expect(shown("- Gap.\n  ![shot](../attachments/2026-11-18/a.jpg) <!-- shown -->\n")).toBe("journal://attachments/2026-11-18/a.jpg");
    // As merges copied it until 2026-11-19, from the day it came from.
    expect(shown("- Gap.\n  ![shot](attachments/2026-11-18/a.jpg) <!-- shown -->\n")).toBe("journal://attachments/2026-11-18/a.jpg");
  });

  it("added there, is written from notes/, so other markdown apps find it too", () => {
    const view = new EditorView({
      state: EditorState.create({ doc: "## Stay\n", selection: { anchor: 7 }, extensions: [markdown({ base: markdownLanguage }), images, imageDir.of("notes/")] }),
      parent: document.body,
    });
    views.push(view);
    expect(insertImageLinks(view, ["![a b](attachments/2026-11-21/a%20b.jpg)"])).toBe(true);
    expect(view.state.doc.toString()).toBe("## Stay\n![a b](../attachments/2026-11-21/a%20b.jpg)\n");
  });

  it("is left as it is anywhere else", () => {
    expect(fromFolder("![a](attachments/2026-11-21/a.jpg)", "")).toBe("![a](attachments/2026-11-21/a.jpg)");
    expect(fromFolder("![a](<attachments/2026-11-21/a b.jpg>)", "notes/")).toBe("![a](<../attachments/2026-11-21/a b.jpg>)");
    expect(fromFolder("[keep.zip](upload:7f3a9c21) <!-- 48 MB -->", "notes/")).toBe("[keep.zip](upload:7f3a9c21) <!-- 48 MB -->");
  });
});

describe("removeImage", () => {
  it("takes out the link, its comment and its line", () => {
    const view = setup(`before\n${LINK} <!-- shown -->\nafter`);
    removeImage(view, 8);
    expect(view.state.doc.toString()).toBe("before\nafter");
  });

  it("keeps the rest of a line with text on it", () => {
    const view = setup(`see ${LINK} here`);
    removeImage(view, 4);
    expect(view.state.doc.toString()).toBe("see here");
  });

  it("takes out the first line with its line break", () => {
    const view = setup(`${LINK}\nafter`);
    removeImage(view, 0);
    expect(view.state.doc.toString()).toBe("after");
  });

  it("is what a tap on the × does, once asked, cancelled so the phone doesn't select the name", async () => {
    vi.mocked(ask).mockResolvedValue(true);
    const view = setup(`a\n${SHOWN}`);
    const remove = view.contentDOM.querySelector(".cm-image-remove")!;
    const touch = (type: string, x: number) => {
      const e = new Event(type, { bubbles: true, cancelable: true });
      const list = [{ clientX: x, clientY: 0 }];
      Object.assign(e, { touches: type === "touchend" ? [] : list, changedTouches: list });
      remove.dispatchEvent(e);
      return e;
    };
    touch("touchstart", 5);
    expect(touch("touchend", 6).defaultPrevented).toBe(true);
    await answered();
    expect(view.state.doc.toString()).toBe("a");
  });

  it("isn't done by a touch that scrolls", () => {
    const view = setup(`a\n${SHOWN}`);
    const remove = view.contentDOM.querySelector(".cm-image-remove")!;
    const start = Object.assign(new Event("touchstart", { bubbles: true }), { touches: [{ clientX: 0, clientY: 0 }] });
    const end = Object.assign(new Event("touchend", { bubbles: true, cancelable: true }), { touches: [], changedTouches: [{ clientX: 0, clientY: 80 }] });
    remove.dispatchEvent(start);
    remove.dispatchEvent(end);
    expect(end.defaultPrevented).toBe(false);
    expect(view.state.doc.toString()).toBe(`a\n${SHOWN}`);
  });

  it("is what the × does, once asked, and a no keeps the image", async () => {
    const press = (view: EditorView) =>
      view.contentDOM.querySelector(".cm-image-remove")!.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    vi.mocked(ask).mockResolvedValue(false);
    const kept = setup(`a\n${SHOWN}`);
    press(kept);
    await answered();
    expect(kept.state.doc.toString()).toBe(`a\n${SHOWN}`);
    expect(vi.mocked(ask).mock.calls[0][0].title).toBe("Remove this image?");

    vi.mocked(ask).mockResolvedValue(true);
    const view = setup(`a\n${SHOWN}`);
    press(view);
    await answered();
    expect(view.state.doc.toString()).toBe("a");
  });

  it("takes out the link of the image whose × it is, of several on a line", async () => {
    vi.mocked(ask).mockResolvedValue(true);
    const other = "![other](attachments/2026-11-04/other.jpg) <!-- shown -->";
    const view = setup(`a\n${SHOWN} ${other} ${SHOWN}`);
    const removes = view.contentDOM.querySelectorAll(".cm-image-remove");
    expect(removes.length).toBe(3);
    removes[2].dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    await answered();
    expect(view.state.doc.toString()).toBe(`a\n${SHOWN} ${other} `);
    view.contentDOM.querySelectorAll(".cm-image-remove")[1].dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    await answered();
    expect(view.state.doc.toString()).toBe(`a\n${SHOWN} `);
  });
});

describe("a shown image", () => {
  it("is drawn over the window on a click, on a read-only day too", () => {
    for (const readOnly of [false, true]) {
      const view = setup(SHOWN, 0, readOnly);
      view.contentDOM.querySelector(".cm-image img")!.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
      const shown = document.querySelector(".image-viewer img");
      expect(shown?.getAttribute("src")).toBe("journal://attachments/2026-11-04/photo.jpg");
      expect(view.state.doc.toString()).toBe(SHOWN);
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
      expect(document.querySelector(".image-viewer")).toBeNull();
    }
  });
});

describe("a missing image", () => {
  it("is not found, or still coming from the pod while its journal's photos come (PJ-9)", async () => {
    vi.useFakeTimers();
    try {
      vi.spyOn(api, "imagesExist").mockImplementation((paths) => Promise.resolve(paths.map(() => false)));
      const busy = vi.spyOn(api, "podBusy").mockResolvedValue(true);
      const view = setup(`${LINK}\n`);
      await vi.advanceTimersByTimeAsync(10);
      expect(view.dom.querySelector(".cm-image-coming")?.textContent).toBe("Still coming from the pod");
      expect(view.dom.querySelector(".cm-image-warning")).toBeNull();
      // Looked for again shortly: here now.
      busy.mockResolvedValue(false);
      vi.spyOn(api, "imagesExist").mockImplementation((paths) => Promise.resolve(paths.map(() => true)));
      await vi.advanceTimersByTimeAsync(5100);
      expect(view.dom.querySelector(".cm-image-coming")).toBeNull();
      expect(view.dom.querySelector(".cm-image-warning")).toBeNull();
      // Not found once nothing is coming.
      vi.spyOn(api, "imagesExist").mockImplementation((paths) => Promise.resolve(paths.map(() => false)));
      window.dispatchEvent(new Event("focus"));
      await vi.advanceTimersByTimeAsync(10);
      expect(view.dom.querySelector(".cm-image-warning")?.textContent).toBe("⚠ Image not found");
    } finally {
      vi.useRealTimers();
      vi.spyOn(api, "imagesExist").mockImplementation((paths) => Promise.resolve(paths.map(() => true)));
    }
  });
});
