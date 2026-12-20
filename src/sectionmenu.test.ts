// @vitest-environment jsdom
//
// A phone's section bars: one button that opens Refresh and Hide in a column.

import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import { fileDate } from "./entries";
import { sectionDay, sections } from "./sections";

vi.mock("./device", () => ({ isPhone: true, isNarrow: () => true }));

const views: EditorView[] = [];
afterEach(() => views.splice(0).forEach((v) => v.destroy()));

const doc = "<!-- section markets plugin=stocks filled 07:00 -->\n## Markets\ntext\n";

function open(refresh = () => {}) {
  const view = new EditorView({
    state: EditorState.create({
      doc,
      extensions: [sections, sectionDay.of({ today: true, noRefresh: [], refresh }), fileDate.of("2026-01-01")],
    }),
    parent: document.body,
  });
  views.push(view);
  return view;
}

const q = (view: EditorView, selector: string) => view.dom.querySelector<HTMLElement>(selector);
const items = (view: EditorView) => [...view.dom.querySelectorAll<HTMLElement>(".cm-section-menu-item")];

describe("a phone's section menu", () => {
  it("shows one button, with the choices behind it", () => {
    const view = open();
    expect(view.dom.querySelector(".cm-section-button")).toBeNull();
    expect(items(view)).toHaveLength(0);
    q(view, ".cm-section-more")!.click();
    expect(items(view).map((b) => b.textContent)).toEqual(["Refresh", "Hide"]);
  });

  it("runs a choice and closes", () => {
    const refresh = vi.fn();
    const view = open(refresh);
    q(view, ".cm-section-more")!.click();
    items(view)[0].click();
    expect(refresh).toHaveBeenCalledOnce();
    expect(items(view)).toHaveLength(0);
  });

  it("hides the section", () => {
    const view = open();
    q(view, ".cm-section-more")!.click();
    items(view)[1].click();
    expect(view.dom.querySelector(".cm-section-chip")?.textContent).toBe("Markets");
    expect(view.state.doc.toString()).toBe(doc);
  });

  it("closes on the button again, and on a touch elsewhere without passing the touch on", () => {
    const view = open();
    const more = q(view, ".cm-section-more")!;
    more.click();
    more.click();
    expect(items(view)).toHaveLength(0);
    more.click();
    const touch = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    document.body.dispatchEvent(touch);
    expect(items(view)).toHaveLength(0);
    expect(touch.defaultPrevented).toBe(true);
  });
});
