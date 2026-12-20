// @vitest-environment jsdom
//
// The agent's posts are read-only to typing (the developer, 2026-11-06):
// its words stay its own. Sync, its answers, deleting the whole post and
// undo still change them.

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { dayLog, deletePost, entries, showThreadAt } from "./entries";

const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((v) => v.destroy()));

const doc = "<!-- entry 09:00 -->\nFirst.\n<!-- reply 09:06 by a1 \"Iris\" -->\nIts answer.\n\n<!-- reply 09:10 -->\nMine.\n<!-- entry 10:00 -->\nLater.\n";

function open(): EditorView {
  const view = new EditorView({ state: EditorState.create({ doc, extensions: [entries] }), parent: document.body });
  views.push(view);
  return view;
}

const at = (s: string) => doc.indexOf(s);

describe("an agent's post", () => {
  it("takes a line break at its very end, where a new post starts", () => {
    const posted = "<!-- entry 09:00 by a1 \"Iris\" -->\nPosted.\n\n<!-- entry 10:00 -->\nMine.\n";
    const view = new EditorView({ state: EditorState.create({ doc: posted, extensions: [entries] }), parent: document.body });
    views.push(view);
    view.dispatch({ changes: { from: posted.indexOf("Posted.") + 7, insert: "\n" }, userEvent: "input.type" });
    expect(view.state.doc.toString()).toContain("Posted.\n\n\n");
    view.dispatch({ changes: { from: posted.indexOf("Posted"), insert: "Re" }, userEvent: "input.type" });
    expect(view.state.doc.toString()).not.toContain("RePosted");
  });

  it("can't be typed in, pasted into or deleted from", () => {
    const view = open();
    view.dispatch({ changes: { from: at("answer"), insert: "x" }, userEvent: "input.type" });
    view.dispatch({ changes: { from: at("Its"), to: at("Its") + 3 }, userEvent: "delete.backward" });
    view.dispatch({ changes: { from: at("answer."), insert: "pasted" }, userEvent: "input.paste" });
    // At its very end, typing still joins its text.
    view.dispatch({ changes: { from: at("answer.") + 7, insert: "!" }, userEvent: "input.type" });
    expect(view.state.doc.toString()).toBe(doc);
  });

  it("lets my unanswered post, sync and its trash through", () => {
    const view = open();
    view.dispatch({ changes: { from: at("Later"), insert: "Much " }, userEvent: "input.type" });
    expect(view.state.doc.toString()).toContain("Much Later.");
    view.dispatch({ changes: { from: view.state.doc.toString().indexOf("Its"), insert: "Synced: " } });
    expect(view.state.doc.toString()).toContain("Synced: Its answer.");
    // The header's trash.
    expect(deletePost(view, view.state.doc.toString().indexOf("<!-- reply 09:06"))).toBe(true);
    expect(view.state.doc.toString()).not.toContain("Its answer");
  });
});

describe("my post the agent answered (the developer, 2026-11-07)", () => {
  it("can't be typed in or deleted from; my unanswered entry can", () => {
    const view = open();
    view.dispatch({ changes: { from: at("First"), insert: "The " }, userEvent: "input.type" });
    view.dispatch({ changes: { from: at("First"), to: at("First") + 5 }, userEvent: "delete.backward" });
    expect(view.state.doc.toString()).toBe(doc);
    view.dispatch({ changes: { from: at("Later"), insert: "Much " }, userEvent: "input.type" });
    expect(view.state.doc.toString()).toContain("Much Later.");
  });

  it("goes whole with a selection across it, or its trash", () => {
    const view = open();
    expect(deletePost(view, 0)).toBe(true);
    expect(view.state.doc.toString()).not.toContain("First.");
  });
});

describe("my reply being written when the agent's post lands after it (the developer, 2026-11-12)", () => {
  const before = "<!-- entry 09:40 sent -->\nhttps://example.com/a\n<!-- reply 09:40 -->\nneed to check the pr\n";
  const summary = "\n<!-- reply 09:40 by a1 \"Iris\" -->\nA summary.";

  function typing(text = before): EditorView {
    const view = new EditorView({ state: EditorState.create({ doc: text, extensions: [entries] }), parent: document.body });
    views.push(view);
    // In its thread's view: replies are written there.
    view.dispatch({ selection: { anchor: text.indexOf(" pr") + 3 }, effects: showThreadAt(view.state, text.indexOf(" pr")) });
    return view;
  }
  const type = (view: EditorView, text: string) => view.dispatch({ changes: { from: view.state.selection.main.head, insert: text }, selection: { anchor: view.state.selection.main.head + text.length }, userEvent: "input.type" });
  /** The agent's reply, as sync brings it: at the thread's end. */
  const land = (view: EditorView) => view.dispatch({ changes: { from: view.state.doc.toString().trimEnd().length, insert: summary } });

  it("stays mine to finish, until the cursor leaves it", () => {
    const view = typing();
    land(view);
    type(view, "ice");
    type(view, " later");
    expect(view.state.doc.toString()).toContain("need to check the price later\n<!-- reply 09:40 by a1");
    // Left: answered, as any post before the agent's.
    view.dispatch({ selection: { anchor: view.state.doc.length } });
    view.dispatch({ selection: { anchor: view.state.doc.toString().indexOf(" later") } });
    type(view, "XX");
    expect(view.state.doc.toString()).not.toContain("XX");
  });

  it("doesn't hold for a post I sent, or one the cursor isn't in", () => {
    const sent = typing(before.replace("<!-- reply 09:40 -->", "<!-- reply 09:40 sent -->"));
    land(sent);
    type(sent, "ice");
    expect(sent.state.doc.toString()).not.toContain("price");
    const away = typing();
    away.dispatch({ selection: { anchor: 0 } });
    land(away);
    away.dispatch({ changes: { from: before.indexOf(" pr") + 3, insert: "ice" }, userEvent: "input.type" });
    expect(away.state.doc.toString()).not.toContain("price");
  });
});

describe("a folded thread", () => {
  const folded = "<!-- entry 09:00 folded -->\n// a question?\n<!-- reply 09:01 by a1 \"Iris\" -->\nAn answer.\n\n<!-- entry 09:30 -->\nNext.\n";

  it("keeps its hidden replies from a Delete or Backspace beside them", () => {
    const view = new EditorView({ state: EditorState.create({ doc: folded, extensions: [entries, dayLog({ date: "2026-01-01", today: false, dayStart: () => 0 })] }), parent: document.body });
    views.push(view);
    const reply = folded.indexOf("<!-- reply");
    const end = folded.indexOf("An answer.") + "An answer.".length;
    // The key's deletion as CodeMirror widens it over the hidden range.
    view.dispatch({ selection: { anchor: reply - 1 } });
    view.dispatch({ changes: { from: reply - 1, to: end }, userEvent: "delete.forward" });
    view.dispatch({ selection: { anchor: end + 2 } });
    view.dispatch({ changes: { from: reply, to: end + 2 }, userEvent: "delete.backward" });
    expect(view.state.doc.toString()).toBe(folded);
  });
});
