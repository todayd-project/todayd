// @vitest-environment jsdom
//
// A mail the agent drafted, in its thread (maildraft.ts; docs/epics/gmail.md,
// MAIL-7): Send and Discard under the agent's post, each putting its word
// on the post's marker for the pod. Send asks first, naming who it goes to.

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ask } from "./dialog";
import { entries, setAuthors } from "./entries";
import { draftState, mailDrafts } from "./maildraft";

vi.mock("./dialog", () => ({ ask: vi.fn() }));

const views: EditorView[] = [];
afterEach(() => {
  views.splice(0).forEach((v) => v.destroy());
  vi.mocked(ask).mockReset();
});

const draft = (words: string, note = "") =>
  `<!-- entry 09:00 done -->\n// answer Pat: Thursday works\n<!-- reply 09:01 by a1 "Otis" ${words} -->\nTo: pat@example.org, lee@example.org\nCc: kim@example.org\nSubject: Re: The papers\n\nHi Pat,\n\nThursday works.${note}\n\n<!-- entry 10:00 -->\nLunch.\n`;

function open(text: string): EditorView {
  const view = new EditorView({ state: EditorState.create({ doc: text, extensions: [entries, mailDrafts()] }), parent: document.body });
  view.dispatch({ effects: setAuthors.of({ a1: "Otis" }) });
  views.push(view);
  return view;
}

const row = (view: EditorView) => view.dom.querySelector(".cm-mail-row")!;
const labels = (view: EditorView) => [...row(view).querySelectorAll("button")].map((b) => b.textContent);
const button = (view: EditorView, label: string) => [...row(view).querySelectorAll("button")].find((b) => b.textContent === label)!;
const settle = () => new Promise((r) => setTimeout(r));

describe("a mail the agent drafted", () => {
  it("has Send and Discard under it, and says nothing is sent until I press", () => {
    const view = open(draft("mail-draft mail=19a"));
    expect(labels(view)).toEqual(["Send", "Discard"]);
    expect(row(view).textContent).toContain("Nothing is sent until you press Send.");
    // Its words are the row's to say, not the header's.
    expect(view.dom.querySelector(".cm-entry-meta")?.textContent ?? "").not.toContain("mail");
    // No row on a post that isn't a mail's.
    expect(open("<!-- entry 09:00 -->\nmail=1 mail-draft in my own words\n").dom.querySelector(".cm-mail-row")).toBeNull();
  });

  it("asks before sending, naming who it goes to as the post says now, and only then puts its word on the marker", async () => {
    const view = open(draft("mail-draft mail=19a"));
    vi.mocked(ask).mockResolvedValueOnce(false);
    button(view, "Send").click();
    await settle();
    expect(vi.mocked(ask).mock.calls[0][0].message).toBe("It goes to pat@example.org, lee@example.org, kim@example.org from your Gmail, as the draft says now. A sent mail can't be taken back.");
    expect(view.state.doc.toString()).toBe(draft("mail-draft mail=19a"));
    vi.mocked(ask).mockResolvedValueOnce(true);
    button(view, "Send").click();
    await settle();
    expect(view.state.doc.toString()).toBe(draft("mail-draft mail=19a mail-send"));
    // Pressed: it says so and can't be pressed again while the pod takes it in.
    expect(labels(view)).toEqual([]);
    expect(row(view).textContent).toBe("Sending…");
  });

  it("discards without asking, and shows what became of a draft", () => {
    const view = open(draft("mail-draft mail=19a"));
    button(view, "Discard").click();
    expect(view.state.doc.toString()).toBe(draft("mail-draft mail=19a mail-drop"));
    expect(vi.mocked(ask)).not.toHaveBeenCalled();
    expect(row(open(draft("mail-sent mail=19a mail-at=09:07"))).textContent).toBe("Sent at 09:07");
    expect(row(open(draft("mail-dropped mail=19a"))).textContent).toBe("Discarded: not sent");
    expect(row(open(draft("mail-sending mail=19a"))).textContent).toBe("Sending…");
    // One Gmail refused can be put right and sent again.
    const failed = open(draft("mail-failed mail=19a", "\n\n⟵ Not sent: Gmail refused the address"));
    expect(labels(failed)).toEqual(["Send again", "Discard"]);
  });

  it("points out an address that came from neither my words nor the message answered", () => {
    const view = open(draft("mail-draft mail=19a strangers=stranger@evil.example,x@y.example"));
    expect(row(view).querySelector(".cm-mail-stranger")!.textContent).toBe("New address: stranger@evil.example, x@y.example");
    expect(draftState("by a1 mail-draft mail=19a strangers=a@b.example")).toEqual({ state: "draft", pressed: false, strangers: ["a@b.example"], at: null });
    expect(draftState("by a1 workflow planned")).toBeNull();
  });
});
