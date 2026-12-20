// @vitest-environment jsdom
//
// Delete on an entry's or a reply's header: it asks first, then takes the
// reply, or the entry with its whole thread.

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { entries, postRange } from "./entries";

const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((v) => v.destroy()));

const doc = "<!-- entry 09:00 -->\nFirst.\n<!-- reply 09:05 -->\nA reply.\n<!-- reply 09:06 by a1 -->\nIts answer.\n\n<!-- entry 10:00 -->\nSecond.\n";

function open(text = doc): EditorView {
  const view = new EditorView({ state: EditorState.create({ doc: text, extensions: [entries] }), parent: document.body });
  views.push(view);
  return view;
}

const headers = (view: EditorView) => [...view.dom.querySelectorAll<HTMLElement>(".cm-entry-header")];
const click = (el: Element | null | undefined) => (el as HTMLElement).dispatchEvent(new MouseEvent("click", { bubbles: true }));

describe("deleting a post", () => {
  it("takes a reply, or an entry with its thread", () => {
    const view = open();
    const state = view.state;
    expect(postRange(state, doc.indexOf("<!-- reply 09:05"))).toMatchObject({ kind: "reply", to: doc.indexOf("<!-- reply 09:06") });
    expect(postRange(state, 0)).toMatchObject({ kind: "entry", to: doc.indexOf("<!-- entry 10:00"), replies: 2 });
    expect(postRange(state, 3)).toBeNull();
  });

  it("asks first, and Cancel keeps it", () => {
    const view = open();
    const reply = headers(view)[1];
    click(reply.querySelector(".cm-post-trash"));
    expect(reply.querySelector(".cm-post-delete")?.textContent).toBe("Delete this reply?DeleteCancel");
    click(reply.querySelector(".cm-post-cancel"));
    expect(view.state.doc.toString()).toBe(doc);
    expect(reply.querySelector(".cm-post-trash")).not.toBeNull();
  });

  it("deletes a reply once confirmed", () => {
    const view = open();
    const reply = headers(view)[1];
    click(reply.querySelector(".cm-post-trash"));
    click(reply.querySelector(".cm-post-confirm"));
    expect(view.state.doc.toString()).toBe(doc.replace("<!-- reply 09:05 -->\nA reply.\n", ""));
  });

  it("leaves no question on another header, replies of the same minute too (the developer, 2026-11-16)", () => {
    // Headers that read alike are drawn from one another's: the question
    // stayed on the header reused for the reply after the deleted one.
    const same = "<!-- entry 09:00 -->\nFirst.\n<!-- reply 09:05 -->\nOne.\n<!-- reply 09:05 -->\nTwo.\n<!-- reply 09:05 -->\nThree.\n";
    for (const n of [1, 2, 3]) {
      const view = open(same);
      const reply = headers(view)[n];
      click(reply.querySelector(".cm-post-trash"));
      click(reply.querySelector(".cm-post-confirm"));
      expect(view.state.doc.toString().match(/<!-- reply/g)!.length).toBe(2);
      expect(view.dom.querySelector(".cm-post-asking, .cm-post-confirm, .cm-post-cancel")).toBeNull();
      expect(view.dom.querySelectorAll(".cm-post-trash").length).toBe(headers(view).length);
    }
  });

  it("names the replies an entry takes along", () => {
    const view = open();
    const entry = headers(view)[0];
    click(entry.querySelector(".cm-post-trash"));
    expect(entry.querySelector(".cm-post-delete")?.textContent).toContain("Delete this entry and its 2 replies?");
    click(entry.querySelector(".cm-post-confirm"));
    expect(view.state.doc.toString()).toBe("<!-- entry 10:00 -->\nSecond.\n");
  });
});
