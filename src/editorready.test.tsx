// @vitest-environment jsdom
//
// The editor says it is ready (`onReady`, Editor.tsx) once, with the view
// that stays: in development React's StrictMode mounts it, unmounts it and
// mounts it again, and a link's entry waiting to be shown went to the
// first view, already gone (the developer, 2026-11-13).

import { StrictMode, act } from "react";
import { createRoot } from "react-dom/client";
import type { EditorView } from "@codemirror/view";
import { expect, it, vi } from "vitest";

// Tauri itself is stood in for: every command answers with nothing, and no event comes.
// Every image a text links is there (`images_exist`), so a shown one is drawn.
vi.mock("@tauri-apps/api/core", () => ({ invoke: (command: string, args?: { paths?: string[] }) => Promise.resolve(command === "images_exist" ? (args?.paths ?? []).map(() => true) : []), convertFileSrc: (path: string) => path, Channel: class {} }));
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => {}), emit: () => Promise.resolve() }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: () => ({ onDragDropEvent: () => Promise.resolve(() => {}) }) }));
const { Editor } = await import("./Editor");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// jsdom lays nothing out: the editor's measuring gets empty rectangles (as in pastday.test.ts).
for (const proto of [Range.prototype, Element.prototype] as unknown as { getClientRects?: () => unknown; getBoundingClientRect?: () => unknown }[]) {
  proto.getClientRects ??= () => ({ length: 0, item: () => null, [Symbol.iterator]: [][Symbol.iterator] });
  proto.getBoundingClientRect ??= () => ({ top: 0, bottom: 0, left: 0, right: 0, width: 0, height: 0 });
}

it("is ready once, with the view that stays, when mounted twice", async () => {
  const ready: EditorView[] = [];
  const viewRef = { current: null as EditorView | null };
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  await act(async () =>
    root.render(
      <StrictMode>
        <Editor
          date="2026-11-13"
          file={{ content: "<!-- entry 09:12 -->\nThe dentist.\n", line_ending: "lf", mtime: 1 }}
          noRefresh={[]}
          dayStart={() => 0}
          cursorAtEnd
          autoFocus={false}
          sectionView={{} as never}
          onSectionView={() => {}}
          dark={false}
          viewRef={viewRef}
          onChange={() => {}}
          onError={() => {}}
          onReady={(view) => void ready.push(view)}
        />
      </StrictMode>,
    ),
  );
  expect(ready).toHaveLength(1);
  expect(ready[0]).toBe(viewRef.current);
  expect(ready[0].dom.isConnected).toBe(true);
  root.unmount();
});

it("draws a note's table as a grid", async () => {
  // The developer's finding, 2026-11-19: a table merged into a note showed as its pipes.
  const viewRef = { current: null as EditorView | null };
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  await act(async () =>
    root.render(
      <Editor
        date="2026-11-19"
        note="LLM landscape"
        file={{ content: "## Prices\n\n| Model | Input |\n| --- | --- |\n| Neon | $3 |\n\nAfter.\n", line_ending: "lf", mtime: 1 }}
        noRefresh={[]}
        dayStart={() => 0}
        cursorAtEnd
        autoFocus={false}
        sectionView={{} as never}
        onSectionView={() => {}}
        dark={false}
        viewRef={viewRef}
        onChange={() => {}}
        onError={() => {}}
      />,
    ),
  );
  expect([...host.querySelectorAll(".cm-table th")].map((th) => th.textContent)).toEqual(["Model", "Input"]);
  root.unmount();
});

it("shows an article read only, with its table as a grid and its picture from the journal", async () => {
  // docs/epics/reader.md, READ-4: the reader's text is the editor in its article mode.
  const viewRef = { current: null as EditorView | null };
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  await act(async () =>
    root.render(
      <Editor
        date=""
        article="An Essay on Answers"
        flow
        frozen
        file={{ content: "Its *opening* words, with [a link](https://other.example/p).\n\n![Votes by decade](../attachments/2026-12-05/chart.png) <!-- shown -->\n\n| Year | Votes |\n| --- | --- |\n| 2026 | 30 |\n\nAfter.\n", line_ending: "lf", mtime: 1 }}
        noRefresh={[]}
        dayStart={() => 0}
        cursorAtEnd={false}
        autoFocus={false}
        sectionView={{} as never}
        onSectionView={() => {}}
        dark={false}
        viewRef={viewRef}
        onChange={() => {}}
        onError={() => {}}
      />,
    ),
  );
  const view = viewRef.current!;
  expect(view.state.readOnly).toBe(true);
  expect([...host.querySelectorAll(".cm-table th")].map((th) => th.textContent)).toEqual(["Year", "Votes"]);
  // The picture is the journal's file, linked from `articles/`: nothing is loaded from the web.
  expect([...host.querySelectorAll<HTMLImageElement>(".cm-image img")].map((img) => img.getAttribute("src"))).toEqual(["attachments/2026-12-05/chart.png"]);
  // Its text can't be changed by typing.
  const before = view.state.doc.toString();
  view.contentDOM.dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText", data: "x", bubbles: true, cancelable: true }));
  expect(view.state.doc.toString()).toBe(before);
  root.unmount();
});
