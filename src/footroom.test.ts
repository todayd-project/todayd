// @vitest-environment jsdom
import { EditorView } from "@codemirror/view";
import { afterEach, expect, it, vi } from "vitest";

afterEach(() => {
  vi.resetModules();
  vi.doUnmock("./device");
});

/** The room at the foot, being read and being written in. */
async function room(isPhone: boolean) {
  vi.doMock("./device", () => ({ isPhone, FOOT_COVERED: isPhone ? 0 : 96 }));
  const { EditorView: View } = await import("@codemirror/view");
  const { footRoom } = await import("./footroom");
  const view: EditorView = new View({ extensions: footRoom, parent: document.body });
  const bottom = () => view.state.facet(View.scrollMargins)[0](view)?.bottom;
  const focus = vi.spyOn(view, "hasFocus", "get").mockReturnValue(false);
  const read = bottom();
  focus.mockReturnValue(true);
  const written = bottom();
  view.destroy();
  return { read, written };
}

it("keeps a phone's last entry above the round buttons until it is typed in", async () => {
  expect(await room(true)).toEqual({ read: 112, written: 0 });
});

it("keeps the desktop's line above its bar", async () => {
  expect(await room(false)).toEqual({ read: 152, written: 152 });
});
