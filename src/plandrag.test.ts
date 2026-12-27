// @vitest-environment jsdom
//
// Moving a row of the week's plan (plandrag.ts): which lines are a row,
// and the text after a row is dropped in another card or its own.

import { EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { moveRow, rowAt, rowsOf } from "./plandrag";
import { sectionDay, sections, sectionsOf } from "./sections";

const PLAN =
  "<!-- section week color=blue -->\n## This week\n- [ ] Book the dentist\n- [ ] Renew the passport\n  with new photos\n" +
  "<!-- section 2026-10-18 color=green -->\n## Sunday, Oct 18\n- [x] Tidy the shed\n- [ ] Call the plumber\n" +
  "<!-- section 2026-10-19 color=green -->\n## Monday, Oct 19\n- [ ] \n";

const open = (doc = PLAN) => EditorState.create({ doc, extensions: [sections, sectionDay.of({ today: false, noRefresh: [], refresh: () => {}, plan: { today: "2026-10-18" } })] });
const moved = (state: EditorState, from: [number, number], to: [number, number]) => {
  const changes = moveRow(state, { section: from[0], row: from[1] }, { section: to[0], row: to[1] });
  return changes ? state.update({ changes }).state.doc.toString() : null;
};

describe("a row of the plan", () => {
  it("is a line at the margin with the lines under it", () => {
    const state = open();
    const [week, sunday, monday] = sectionsOf(state);
    expect(rowsOf(state, week).map((r) => r.text)).toEqual(["- [ ] Book the dentist", "- [ ] Renew the passport\n  with new photos"]);
    expect(rowsOf(state, sunday)).toHaveLength(2);
    expect(rowsOf(state, monday).map((r) => r.text)).toEqual(["- [ ] "]);
  });

  it("is found under the pointer, but not a bar or an empty box", () => {
    const state = open();
    expect(rowAt(state, PLAN.indexOf("with new photos"))).toEqual({ section: 0, row: 1 });
    expect(rowAt(state, PLAN.indexOf("Call the plumber"))).toEqual({ section: 1, row: 1 });
    expect(rowAt(state, PLAN.indexOf("## Sunday"))).toBeNull();
    expect(rowAt(state, PLAN.length - 2)).toBeNull();
  });
});

describe("dropping a row", () => {
  it("moves it to another day, in the empty box's place", () => {
    expect(moved(open(), [1, 1], [2, 0])).toBe(PLAN.replace("- [ ] Call the plumber\n", "").replace("Oct 19\n- [ ] \n", "Oct 19\n- [ ] Call the plumber\n"));
    // Dropped under the empty box, it lands the same.
    expect(moved(open(), [1, 1], [2, 1])).toBe(moved(open(), [1, 1], [2, 0]));
  });

  it("moves the week's own lines to a day, with what is under them, between the rows there", () => {
    const after = moved(open(), [0, 1], [1, 1])!;
    expect(after).toContain("## This week\n- [ ] Book the dentist\n<!-- section 2026-10-18");
    expect(after).toContain("- [x] Tidy the shed\n- [ ] Renew the passport\n  with new photos\n- [ ] Call the plumber\n<!-- section 2026-10-19");
  });

  it("moves a day's line to the week's list", () => {
    expect(moved(open(), [1, 0], [0, 0])).toContain("## This week\n- [x] Tidy the shed\n- [ ] Book the dentist\n");
  });

  it("leaves a box to write by in a list it empties", () => {
    const one = PLAN.replace("- [x] Tidy the shed\n", "");
    expect(moved(open(one), [1, 0], [0, 2])).toContain("## Sunday, Oct 18\n- [ ] \n<!-- section 2026-10-19");
  });

  it("reorders within a day, and is no move where it already is", () => {
    expect(moved(open(), [1, 1], [1, 0])).toContain("## Sunday, Oct 18\n- [ ] Call the plumber\n- [x] Tidy the shed\n");
    expect(moved(open(), [0, 0], [0, 2])).toContain("## This week\n- [ ] Renew the passport\n  with new photos\n- [ ] Book the dentist\n");
    expect(moved(open(), [1, 1], [1, 1])).toBeNull();
    expect(moved(open(), [1, 1], [1, 2])).toBeNull();
    expect(moved(open(), [1, 5], [0, 0])).toBeNull();
  });
});
