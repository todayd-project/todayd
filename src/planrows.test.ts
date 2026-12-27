// @vitest-environment jsdom
//
// Every row of the week's plan is a box (planrows.ts): what an edit leaves
// that is not one is made one, and a card is never left without a row.

import { EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { fixRows, planRows } from "./planrows";
import { sectionDay, sections } from "./sections";

const WEEK = "<!-- section week color=blue -->\n## This week\n";
const SUNDAY = "<!-- section 2026-10-18 color=green -->\n## Sunday, Oct 18\n";
const MONDAY = "<!-- section 2026-10-19 color=green -->\n## Monday, Oct 19\n";
const PLAN = `${WEEK}- [ ] Book the dentist\n${SUNDAY}- [x] Tidy the shed\n- [ ] Call the plumber\n${MONDAY}- [ ] \n`;

const open = (doc = PLAN) => EditorState.create({ doc, extensions: [sections, planRows, sectionDay.of({ today: false, noRefresh: [], refresh: () => {}, plan: { today: "2026-10-18" } })] });
const fixed = (doc: string) => {
  const state = EditorState.create({ doc });
  return state.update({ changes: fixRows(state.doc) }).state.doc.toString();
};
/** The plan after `text` is typed over `from..to`, and where the cursor then is. */
const typed = (state: EditorState, from: number, to: number, text: string, userEvent = "input.type") => {
  const next = state.update({ changes: { from, to, insert: text }, selection: { anchor: from + text.length }, userEvent }).state;
  return { doc: next.doc.toString(), head: next.selection.main.head, state: next };
};

describe("a list of the plan, made a list of boxes", () => {
  it("is left alone when it is one, sub-rows included", () => {
    expect(fixRows(EditorState.create({ doc: PLAN }).doc)).toEqual([]);
    expect(fixRows(EditorState.create({ doc: `${WEEK}- [ ] Trip\n  - [x] Tickets\n` }).doc)).toEqual([]);
  });

  it("gives plain lines, bullets and a bare box their box, and drops blank lines", () => {
    expect(fixed(`${WEEK}Book the dentist\n\n- Renew the passport\n* [see](a.md)\n  1 more\n- [x]\n${SUNDAY}- [ ] Tidy\n`)).toBe(
      `${WEEK}- [ ] Book the dentist\n- [ ] Renew the passport\n- [ ] [see](a.md)\n  - [ ] 1 more\n- [x] \n${SUNDAY}- [ ] Tidy\n`,
    );
  });

  it("puts one empty box in a card with nothing planned", () => {
    expect(fixed(`${WEEK}${SUNDAY}\n\n${MONDAY}`)).toBe(`${WEEK}- [ ] \n${SUNDAY}- [ ] \n${MONDAY}- [ ] \n`);
    expect(fixed(`${WEEK}- [ ] a\n${MONDAY}\n`)).toBe(`${WEEK}- [ ] a\n${MONDAY}- [ ] \n`);
  });
});

describe("editing the plan", () => {
  it("makes what is typed or pasted a row, the cursor after it", () => {
    const at = PLAN.indexOf(SUNDAY) - 1;
    const pasted = typed(open(), at, at, "\nPay the rent\n- Water the ferns", "input.paste");
    expect(pasted.doc).toContain("- [ ] Book the dentist\n- [ ] Pay the rent\n- [ ] Water the ferns\n<!-- section 2026-10-18");
    expect(pasted.doc.slice(0, pasted.head)).toMatch(/Water the ferns$/);
    // A new line under a row starts as a box.
    const entered = typed(open(), at, at, "\n");
    expect(entered.doc).toContain("- [ ] Book the dentist\n- [ ] \n<!-- section 2026-10-18");
    expect(entered.doc.slice(0, entered.head)).toMatch(/dentist\n- \[ \] $/);
  });

  it("keeps a row's box when a delete reaches into it, and takes only the words selected with it", () => {
    const words = PLAN.indexOf("Call the plumber");
    // Backspace at the start of the words.
    expect(typed(open(), words - 1, words, "", "delete.backward").doc).toBe(PLAN);
    // The box and half the words selected.
    const cut = typed(open(), words - 4, words + 5, "", "delete.selection");
    expect(cut.doc).toContain("- [ ] the plumber\n");
    expect(cut.doc.slice(0, cut.head)).toMatch(/- \[ \] $/);
  });

  it("takes an empty row away whole, but never a card's last", () => {
    const two = PLAN.replace("- [ ] Call the plumber\n", "- [ ] \n");
    const box = two.indexOf("- [ ] \n<!-- section 2026-10-19") + 6;
    const gone = typed(open(two), box - 1, box, "", "delete.backward");
    expect(gone.doc).toContain("- [x] Tidy the shed\n<!-- section 2026-10-19");
    expect(gone.doc.slice(0, gone.head)).toMatch(/Tidy the shed$/);
    // Monday's only row stays.
    const only = PLAN.length - 1;
    expect(typed(open(), only - 1, only, "", "delete.backward").doc).toBe(PLAN);
  });

  it("leaves an empty box where a card's rows were all deleted", () => {
    const from = PLAN.indexOf("- [x] Tidy");
    const to = PLAN.indexOf(MONDAY) - 1;
    expect(typed(open(), from, to, "", "delete.selection").doc).toContain(`${SUNDAY}- [ ] \n${MONDAY}`);
  });

  it("does nothing on a day's page", () => {
    const day = EditorState.create({ doc: "<!-- section notes -->\n## Notes\nplain\n", extensions: [sections, planRows, sectionDay.of({ today: true, noRefresh: [], refresh: () => {} })] });
    expect(typed(day, day.doc.length - 1, day.doc.length - 1, " text").doc).toBe("<!-- section notes -->\n## Notes\nplain text\n");
  });
});
