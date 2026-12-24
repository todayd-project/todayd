# Epic: UI refinement

Status: done (created and finished 2026-10-24, from the known gaps in `progress.md`). UI-1, UI-2, UI-3 and UI-5 are done, looked at by the developer in both themes; the first look asked for the top row, Show all / Hide all and the colours. UI-4 (the icon) moved to the backlog in `use-cases.md`, at the developer's wish. The last look also dropped the blank line the runner wrote after each section (see `areas/templates.md`, Decisions).

## Goal

The day page should feel calm, like a text editor. Right now the section bars and how the mouse behaves around them get in the way of the writing. Sections should sit quietly above the log. A hidden section should take almost no space. Selecting with the mouse should behave the way I expect around bars and entry headers.

Areas changed: `docs/areas/templates.md` ("Sections in the editor") and `docs/areas/editor.md`.

## Out of scope

- Editing a section's title on its bar.
- A form-based template editor.
- The look of anything besides the day page (settings, dialogs, the sidebar).

## Stories

Status values: done, partly done, to do.

### UI-1 Sections that sit quietly

Status: done (2026-10-24; the developer picked a colour stripe at the bar's left, no fill, muted title, buttons on hover; looked at in both themes).

The journey: I open today. My sections are easy to tell apart from the log and from each other, but they don't draw my eye away from what I'm writing, in either theme.

Done when:

- The header bars look simpler and quieter (colour, height, font size) in the light and dark themes.
- Section colours still tell sections apart.
- Refresh, hide/show, "writing…", errors and Retry still fit on the new bar.
- The developer has checked the look in the running app in both themes.

### UI-2 A hidden section stays out of the way

Status: done (2026-10-24). First built as chips in place, those next to each other on one line; after the first look, all chips are in one row above the sections, with "Show all" and "Hide all" (tests in `src/sections.test.ts`). Looked at in both themes.

The journey: I hide the market section after glancing at it. It shrinks to something small that takes little space, and I can still find it and show it again.

Done when:

- A hidden section takes much less room than a full bar (one idea from 2026-10-22: a small marker at the right edge, with little height).
- Showing it again is one click, and it is clear what was hidden.
- "Hidden" in `areas/templates.md` describes the new behaviour.

Do this with UI-1, since the hidden look follows from the bar's look.

### UI-5 Pick a section's colour

Status: done (2026-10-24, from the developer's first look; tests in `template.rs` and `src/sections.test.ts`). Looked at in both themes.

The journey: I click a section's colour stripe and pick one of ten colours. Today and the next days show it. A template section I left without a colour gets one nobody else uses.

Done when:

- Ten colours, hard-coded, in both themes; no colour picker.
- A pick changes the day and, on today, the template.
- A template section without a colour gets an unused one, saved in the template, without asking.

### UI-3 Selecting around bars and entry headers

Status: done (2026-10-24; decided with the developer: take headers and bars whole and show them selected, copy readable text; see `areas/editor.md`, Decisions; tests in `src/entries.test.ts` and `src/sections.test.ts`). The developer looked at it with the moved Merge button, in both themes: working fine.

The journey: I drag across part of the day to copy or delete it. The selection doesn't run across section bars and entry headers like ordinary text in a way that feels broken.

Done when:

- How a mouse selection treats bars and entry headers is decided (with the developer) and written in the editor area.
- The behaviour is built and covered by tests where the logic allows (Vitest; the click-position check from `progress.md` if needed).
- Copying and deleting a selection still keep the file safe: the bar and header guards (`protectHeaders`) still hold.

### UI-4 An app icon

Status: to do; moved to the backlog in `use-cases.md` (2026-10-24, the developer's wish)

Done when: the app has its own icon in place of the Tauri default, on the "good day" theme.

## Open questions

None.
