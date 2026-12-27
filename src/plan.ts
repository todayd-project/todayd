// The week's plan (docs/areas/plan.md): one page per calendar week, the
// week's list and a card for each of its days, kept in
// `plans/<the week's first day>.md` and written as the top of a day is
// (`core/src/plans.rs`). The page is the editor with a day's section cards
// (`sections.ts`, its `plan` mode) over that file.

/**
 * A week's plan, as the file open where a memory file would be:
 * `plan:2026-10-18` (`PLAN_FILE` in Rust, whose memory commands read and
 * write `plans/`). It opens the way a memory file or a skill does, markdown
 * in place of the day, so it rides in the same slot.
 */
export const planFile = (week: string) => `plan:${week}`;

/** The week's first day, if `file` (an open memory file's name) is a plan's. */
export const planOfFile = (file: string | null | undefined): string | null => (file?.startsWith("plan:") ? file.slice("plan:".length) : null);
