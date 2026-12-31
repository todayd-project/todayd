// What the app shows while it starts: a small drawing in characters of the
// pod spinning up, with a line under it, not too serious. Five of them, one
// picked by chance each start. Seen for real on the first start of a new
// day, when the pod is asked to make today before anything else is drawn
// (docs/areas/sync.md, "Today and the plugins"): seconds, every morning, so
// more than a turning wheel, and in characters as the rest of the app is
// text (the developer, 2026-12-17: "kinda jokingly", "build 5 variations
// and pick up randomly").
import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { rowAction } from "./SettingsRow";
import { t } from "./i18n";

const STEP_MS = 160;
const WIDTH = 19;
const BLANK = "";
/** Steps asleep before waking, in the drawings that start asleep: 0.8 s. A usual wait is about 3 s (the developer, 2026-12-17), so each drawing's turn comes within 2.5 s; what follows is for a longer one. */
const ASLEEP = 5;
const SNORES = ["            z", "           z Z", "          z Z z"];

/** One drawing: its five lines and the line under it at step `n`, and the step shown still to someone who asked for less motion. */
export type Variation = { name: string; frame: (n: number) => string[]; caption: (n: number) => string; still: number };

/** The caption at step `n` from `[until, words]` pairs in order; the last one stays. */
function said(n: number, lines: [number, string][]): string {
  return (lines.find(([until]) => n < until) ?? lines[lines.length - 1])[1];
}

/** A server asleep, then its fan turning and its lights blinking. */
const server: Variation = {
  name: "server",
  still: ASLEEP + 3,
  frame(n) {
    const box = (over: string, lights: string, blade: string) => [over, "  .-------------.", `  | ${lights}     (${blade}) |`, "  | =========== |", "  '-------------'"];
    if (n < ASLEEP) return box(SNORES[Math.floor(n / 2) % SNORES.length], ". .", "-");
    if (n < ASLEEP + 3) return box("          !", "o .", "-");
    const spin = n - ASLEEP - 3;
    return box(BLANK, ["o *", "* o"][Math.floor(spin / 4) % 2], ["|", "/", "-", "\\"][spin % 4]);
  },
  caption: (n) => said(n, [[ASLEEP, t("the pod is asleep")], [10, t("waking it up")], [32, t("it asked for five more minutes")], [60, t("spinning up")], [Infinity, t("any moment now")]]),
};

/** A cup filling drop by drop, then steaming. */
const coffee: Variation = {
  name: "coffee",
  still: 8,
  frame(n) {
    const over = n < 6 ? (n % 2 ? "         ." : "         :") : Math.floor(n / 3) % 2 ? "       ) ) )" : "      ( ( (";
    const level = (from: number) => (n >= from ? "~~~~~~~" : "       ");
    return [over, "     .-------.", `     |${level(6)}|]`, `     |${level(3)}|]`, "     '-------'"];
  },
  caption: (n) => said(n, [[6, t("the pod is making coffee")], [30, t("it won't start without one")], [58, t("one more sip")], [Infinity, t("any moment now")]]),
};

/** A bar that gets to 99 and stays there. */
const bar: Variation = {
  name: "bar",
  still: 8,
  frame(n) {
    const pct = Math.min(99, n * 7);
    const filled = Math.floor((pct * 13) / 100);
    const label = n >= 40 ? "99.9%" : `${pct}%`;
    return [BLANK, "  starting the pod", `  [${"#".repeat(filled).padEnd(13, ".")}]`, " ".repeat(Math.floor((WIDTH - label.length) / 2)) + label, BLANK];
  },
  caption: (n) => said(n, [[15, t("this bar is an estimate")], [40, t("99 is a big number")], [70, t("the last one takes longest")], [Infinity, t("any moment now")]]),
};

/** A rocket counted down, lit, and shaking where it stands. */
const rocket: Variation = {
  name: "rocket",
  still: 12,
  frame(n) {
    const lit = n >= 12;
    const at = 8 + (lit ? [0, 1, 0, -1][Math.floor(n / 2) % 4] : 0);
    const pad = (by: number) => " ".repeat(at + by);
    const flame = lit ? pad(0) + ["'\"'", "\"'\"", "':'"][n % 3] : BLANK;
    return [pad(1) + "^", pad(0) + "/ \\", pad(0) + "|o|", pad(-1) + "/|_|\\", flame];
  },
  caption: (n) => said(n, [[4, t("T minus 3")], [8, t("T minus 2")], [12, t("T minus 1")], [20, t("ignition")], [60, t("lifting off, in theory")], [Infinity, t("any moment now")]]),
};

/** The today daemon itself: asleep, poked, awake and looking about. */
const daemon: Variation = {
  name: "daemon",
  still: ASLEEP + 3,
  frame(n) {
    const face = (over: string, eyes: string) => [over, "      /\\___/\\", `      ( ${eyes} )`, "      (\")_(\")", BLANK];
    if (n < ASLEEP) return face(SNORES[Math.floor(n / 2) % SNORES.length], "-.-");
    if (n < ASLEEP + 3) return face("          !", "o.-");
    return face(BLANK, ["o.o", "o.o", "o.o", "-.-", "o.o", "<.<", "o.o", ">.>"][Math.floor((n - ASLEEP - 3) / 3) % 8]);
  },
  caption: (n) => said(n, [[ASLEEP, t("shh, still asleep")], [10, t("poking it gently")], [45, t("it is up. grumpy, but up")], [Infinity, t("any moment now")]]),
};

export const VARIATIONS: Variation[] = [server, coffee, bar, rocket, daemon];

/** The drawing's lines at step `n`, each the full width, so nothing jumps between two steps. */
export function linesAt(v: Variation, n: number): string[] {
  return v.frame(n).map((line) => line.padEnd(WIDTH));
}

/** One of the five by chance; `random` is `Math.random` or a test's stand-in. */
export function pick(random: () => number): Variation {
  return VARIATIONS[Math.min(VARIATIONS.length - 1, Math.floor(random() * VARIATIONS.length))];
}

/** The drawing of a start: one by chance, or `show` when settings shows them one by one. */
export function Starting({ show }: { show?: Variation }) {
  // Picked once for this start. Still for someone who asked their system for less motion.
  const [picked] = useState(() => pick(Math.random));
  const variation = show ?? picked;
  const still = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
  const [step, setStep] = useState(0);
  useEffect(() => {
    if (still) return;
    const timer = window.setInterval(() => setStep((n) => n + 1), STEP_MS);
    return () => window.clearInterval(timer);
  }, [still]);
  const at = still ? variation.still : step;
  return (
    <div className="starting flex h-full flex-col items-center justify-center gap-3" role="status" aria-label={t("Starting today")}>
      <pre className="m-0 font-mono text-sm leading-[1.25] text-accent" aria-hidden>
        {linesAt(variation, at).join("\n")}
      </pre>
      <div className="h-5 font-serif text-[0.9375rem] italic text-muted">{variation.caption(at)}</div>
    </div>
  );
}

/**
 * Settings' way to see the drawings (the developer, 2026-12-17: a start
 * shows one for three seconds a day, and only one of the five): a button
 * that puts them over the whole window, one after the other. A click or a
 * key moves to the next and the last one's closes it; Esc closes it with
 * settings (the dialog's own key).
 */
export function StartingPreview() {
  const [at, setAt] = useState<number | null>(null);
  useEffect(() => {
    if (at === null) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") return;
      // Not for what is under the drawing: a Tab or a Space would act on settings.
      e.preventDefault();
      e.stopPropagation();
      setAt((n) => (n === null || n + 1 >= VARIATIONS.length ? null : n + 1));
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [at === null]);
  return (
    <>
      <button type="button" className={rowAction} onClick={() => setAt(0)}>
        {t("Show")}
      </button>
      {at !== null &&
        createPortal(
          <div
            className="fixed inset-0 z-[1000] flex cursor-pointer flex-col bg-bg"
            // A portal's events still go up to settings' dialog in React, which closes on a press outside its box.
            onMouseDown={(e) => e.stopPropagation()}
            onClick={() => setAt(at + 1 >= VARIATIONS.length ? null : at + 1)}>
            <div className="min-h-0 flex-1">
              {/* A new one each time, so each starts from its first step. */}
              <Starting key={at} show={VARIATIONS[at]} />
            </div>
            <div className="pb-6 text-center text-xs text-muted">
              {t("{n} of {total}", { n: at + 1, total: VARIATIONS.length })}
            </div>
          </div>,
          document.body,
        )}
    </>
  );
}
