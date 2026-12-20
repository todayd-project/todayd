// "I am here", for a private pod (docs/areas/private-pod.md, "A session's
// end"): the pod, not the app, decides whether its session is in use, and
// an app left open and untouched must not keep it. So the app says so only
// on real input (a key, a click or tap, a scroll, the window taking focus),
// at most once a minute, and never on a timer. Rust does the rest
// (`pod_present`): nothing for a computer with no private pod.

const EVERY_MS = 60_000;
const INPUT = ["keydown", "pointerdown", "wheel", "touchstart", "focus"] as const;

/**
 * Calls `say` on real input in `target`, at most once every minute; `now`
 * for tests. Returns a function that stops watching.
 */
export function watchPresence(say: () => void, target: Window = window, now: () => number = Date.now): () => void {
  let last = -Infinity;
  const onInput = () => {
    const at = now();
    if (at - last < EVERY_MS) return;
    last = at;
    say();
  };
  // Capture, so input an editor stops from bubbling still counts; passive,
  // so a scroll is never held up by this.
  INPUT.forEach((type) => target.addEventListener(type, onInput, { capture: true, passive: true }));
  return () => INPUT.forEach((type) => target.removeEventListener(type, onInput, { capture: true }));
}
