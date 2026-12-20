// A page that scrolls as one (docs/epics/note-threads.md): a note's
// document and its thread are two editors, one under the other, each as tall
// as its text, and the page around them does the scrolling. An editor
// elsewhere scrolls itself. What needs "the thing that scrolls" asks here,
// so it works in both.

import type { EditorView } from "@codemirror/view";

/** Marks the element that scrolls a page of editors laid out in flow. */
export const FLOW = "data-flow";

/** What scrolls `view`'s text: the page it flows in, or the editor's own scroller. */
export function scrollerOf(view: EditorView): HTMLElement {
  return (view.dom.closest(`[${FLOW}]`) as HTMLElement | null) ?? view.scrollDOM;
}

/**
 * The position of the first line at the top of what is seen of `view`: where
 * I am reading. By position, not pixels: CodeMirror only estimates the
 * heights of lines off screen.
 */
export function topLine(view: EditorView): number {
  return view.lineBlockAtHeight(scrollerOf(view).getBoundingClientRect().top - view.documentTop).from;
}

/**
 * Calls `handler` whenever `view`'s text is scrolled, by its own scroller or
 * by the page it flows in; what it returns stops it. Heard at the document,
 * as it is captured there: a plugin is made before its editor is in the page,
 * so it can't yet look for the page that scrolls it.
 */
export function onScrolled(view: EditorView, handler: () => void): () => void {
  const heard = (e: Event) => {
    const at = e.target;
    if (at === view.scrollDOM || (at instanceof HTMLElement && at.hasAttribute(FLOW) && at.contains(view.dom))) handler();
  };
  const doc = view.dom.ownerDocument;
  doc.addEventListener("scroll", heard, { capture: true, passive: true });
  return () => doc.removeEventListener("scroll", heard, { capture: true });
}
