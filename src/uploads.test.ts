// @vitest-environment jsdom
//
// A file for the agent in the note (uploads.ts): its line drawn as a chip,
// never its address, and the trash deleting the file on the pod before the
// line goes.

import { afterEach, describe, expect, it, vi } from "vitest";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { api } from "./api";
import { hideMarkup } from "./markup";
import { removeUploadLink, uploadLinks, uploads } from "./uploads";
import { entries } from "./entries";
import { ask } from "./dialog";

vi.mock("./dialog", () => ({ ask: vi.fn() }));
/** Lets an answer (the dialog's, the pod's) arrive. */
const answered = () => new Promise((resolve) => setTimeout(resolve));

// api.ts listens for Tauri events as it loads; there is no Tauri here.
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => {}) }));
vi.mock("@tauri-apps/api/core", () => ({ convertFileSrc: (p: string) => `journal://${p}`, invoke: vi.fn() }));
const kept = vi.spyOn(api, "uploadIds").mockResolvedValue(["7f3a9c21"]);
const removeOnPod = vi.spyOn(api, "removeUpload").mockResolvedValue();

const views: EditorView[] = [];
afterEach(() => {
  views.splice(0).forEach((v) => v.destroy());
  vi.mocked(ask).mockReset();
  removeOnPod.mockClear();
  kept.mockResolvedValue(["7f3a9c21"]);
});

function setup(doc: string, cursor = 0, readOnly = false) {
  const view = new EditorView({
    state: EditorState.create({
      doc,
      selection: { anchor: cursor },
      extensions: [markdown({ base: markdownLanguage }), hideMarkup, uploads, EditorState.readOnly.of(readOnly)],
    }),
    parent: document.body,
  });
  views.push(view);
  return view;
}

const LINK = "[keep-takeout.zip](upload:7f3a9c21) <!-- 48 MB -->";
const press = (el: Element) => el.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true, button: 0 }));

describe("a file for the agent", () => {
  it("is found with its id, name and size", () => {
    const view = setup(`see ${LINK} and [web](https://x.org)\n[b.csv](upload:00ff00ff)\n[bad](upload:../x)`);
    expect(uploadLinks(view.state.doc).map((l) => [l.id, l.name, l.size])).toEqual([
      ["7f3a9c21", "keep-takeout.zip", "48 MB"],
      ["00ff00ff", "b.csv", ""],
    ]);
  });

  it("is drawn as a chip with its name and size, also on the cursor's line, and never its address", () => {
    const view = setup(LINK, 0);
    const chip = view.contentDOM.querySelector(".cm-upload")!;
    expect(chip.querySelector(".cm-upload-name")!.textContent).toBe("keep-takeout.zip");
    expect(chip.querySelector(".cm-upload-size")!.textContent).toBe("48 MB");
    const text = view.contentDOM.textContent!;
    expect(text).not.toContain("upload:");
    expect(text).not.toContain("<!--");
    // Nothing to open: the chip is no link.
    expect(chip.querySelector("a")).toBeNull();
  });

  it("has a trash, and none on a read-only day", () => {
    expect(setup(LINK).contentDOM.querySelector(".cm-upload-remove")).not.toBeNull();
    expect(setup(LINK, 0, true).contentDOM.querySelector(".cm-upload-remove")).toBeNull();
  });

  it("says it is gone once the pod no longer keeps it, and not while the pod can't be asked", async () => {
    kept.mockResolvedValue([]);
    const view = setup(LINK);
    await answered();
    await answered();
    const chip = view.contentDOM.querySelector(".cm-upload")!;
    expect(chip.classList.contains("cm-upload-gone")).toBe(true);
    expect(chip.querySelector(".cm-upload-size")!.textContent).toBe("gone");

    kept.mockRejectedValue({ kind: "not_connected", message: "no pod" });
    const offline = setup(LINK);
    await answered();
    await answered();
    expect(offline.contentDOM.querySelector(".cm-upload-gone")).toBeNull();
  });
});

describe("removing it", () => {
  it("takes the link out, and its line when nothing else is on it", () => {
    const alone = setup(`before\n${LINK}\nafter`);
    removeUploadLink(alone, 8);
    expect(alone.state.doc.toString()).toBe("before\nafter");
    const inText = setup(`the export: ${LINK} from Friday`);
    removeUploadLink(inText, 14);
    expect(inText.state.doc.toString()).toBe("the export: from Friday");
  });

  it("asks, deletes the file on the pod, then takes the line out", async () => {
    vi.mocked(ask).mockResolvedValue(true);
    const view = setup(`note\n${LINK}`);
    press(view.contentDOM.querySelector(".cm-upload-remove")!);
    await answered();
    await answered();
    expect(vi.mocked(ask).mock.calls[0][0].message).toContain("deleted from the pod");
    expect(removeOnPod).toHaveBeenCalledWith("7f3a9c21");
    expect(view.state.doc.toString()).toBe("note");
  });

  it("keeps the file and the line on a no, and the line when the pod can't be reached", async () => {
    vi.mocked(ask).mockResolvedValue(false);
    const view = setup(LINK);
    press(view.contentDOM.querySelector(".cm-upload-remove")!);
    await answered();
    expect(removeOnPod).not.toHaveBeenCalled();
    expect(view.state.doc.toString()).toBe(LINK);

    vi.mocked(ask).mockResolvedValueOnce(true).mockResolvedValueOnce(false);
    removeOnPod.mockRejectedValueOnce({ kind: "offline", message: "The pod can't be reached." });
    press(view.contentDOM.querySelector(".cm-upload-remove")!);
    await answered();
    await answered();
    expect(view.state.doc.toString()).toBe(LINK);
    expect(vi.mocked(ask).mock.calls.at(-1)![0].message).toContain("The pod can't be reached. Without its line");
  });

  it("deletes the file and keeps its line, marked gone at once, in a post the agent answered", async () => {
    // The developer, 2026-11-14: the trash went through and the chip stayed as it was.
    const doc = `<!-- entry 09:00 done -->\n${LINK}\n<!-- reply 09:01 by a1 "Iris" -->\nIt holds 60 notes.\n`;
    const view = new EditorView({ state: EditorState.create({ doc, extensions: [markdown({ base: markdownLanguage }), hideMarkup, entries, uploads] }), parent: document.body });
    views.push(view);
    vi.mocked(ask).mockResolvedValue(true);
    // Once deleted, the pod no longer lists it.
    removeOnPod.mockImplementationOnce(async () => void kept.mockResolvedValue([]));
    await answered(); // the first look at the pod, as the day opens
    press(view.contentDOM.querySelector(".cm-upload-remove")!);
    await answered();
    await answered();
    expect(vi.mocked(ask).mock.calls[0][0].message).toContain("Its line stays in the thread, marked gone");
    expect(removeOnPod).toHaveBeenCalledWith("7f3a9c21");
    expect(view.state.doc.toString()).toBe(doc);
    const chip = view.contentDOM.querySelector(".cm-upload")!;
    expect(chip.classList.contains("cm-upload-gone")).toBe(true);
    // Nothing more to remove there.
    expect(chip.querySelector(".cm-upload-remove")).toBeNull();
  });

  it("takes the line out though the chip was drawn anew while the pod was asked", async () => {
    vi.mocked(ask).mockResolvedValue(true);
    const view = setup(`note\n${LINK}`);
    const button = view.contentDOM.querySelector(".cm-upload-remove")!;
    // The line moves, and its chip is another element by the time the pod answers.
    removeOnPod.mockImplementationOnce(async () => {
      view.dispatch({ changes: { from: 0, insert: "more\n" } });
      view.dispatch({ changes: { from: view.state.doc.length, insert: " after" } });
    });
    press(button);
    await answered();
    await answered();
    expect(view.state.doc.toString()).toBe("more\nnote\nafter");
  });

  it("does nothing for a press on the chip itself", async () => {
    const view = setup(LINK);
    press(view.contentDOM.querySelector(".cm-upload-name")!);
    await answered();
    expect(ask).not.toHaveBeenCalled();
  });
});
