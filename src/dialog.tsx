import { createContext, useContext, useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { t } from "./i18n";
import { LAYER } from "./layers";

// Questions asked in the app's own dialog, drawn over the window like the
// settings panel. The native GTK dialog was used before; it shows its title
// twice (as the window title and as the heading), and Tauri sets that title
// to the app's name.
//
// `ask` can be called from anywhere (App.tsx, the editor's refresh): it hands
// the question to the one mounted `<Dialogs />` and resolves with the
// answer. React state lives in components, so a module-level setter is how
// code outside React reaches it.

export type Question = {
  title: string;
  message?: string;
  /** The button that answers yes. */
  ok: string;
  /** The button that answers no; also Esc and a click outside. */
  cancel: string;
  /** A second way to go on, between the two (`choose`): drawn plain, as `cancel` is. */
  other?: string;
};

/** What a question was answered with: its `ok`, its `other`, or neither. */
export type Choice = "ok" | "other" | null;

type Pending = Question & { resolve: (choice: Choice) => void };

let showQuestion: ((pending: Pending) => void) | null = null;

/** Asks a yes-or-no question; resolves `true` for the `ok` button. */
export function ask(question: Question): Promise<boolean> {
  return new Promise((resolve) => {
    if (showQuestion) showQuestion({ ...question, other: undefined, resolve: (choice) => resolve(choice === "ok") });
    else resolve(false);
  });
}

/**
 * Asks a question with two ways to go on, `ok` (the main button) and
 * `other`, and a way out: which was pressed, or null. For the rare
 * question a yes or no doesn't answer (a shared note archived: stop
 * sharing it or keep it shared).
 */
export function choose(question: Question & { other: string }): Promise<Choice> {
  return new Promise((resolve) => {
    if (showQuestion) showQuestion({ ...question, resolve });
    else resolve(null);
  });
}

/** Draws the question `ask` was given, if any. Mount once, in App. */
export function Dialogs() {
  const [pending, setPending] = useState<Pending | null>(null);
  const cancelButton = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    showQuestion = (next) =>
      setPending((current) => {
        current?.resolve(null); // a newer question replaces an unanswered one
        return next;
      });
    return () => {
      showQuestion = null;
    };
  }, []);

  function answer(yes: boolean | "other") {
    pending?.resolve(yes === "other" ? "other" : yes ? "ok" : null);
    setPending(null);
  }

  useEffect(() => {
    if (!pending) return;
    // The safe answer has the focus, so Enter can't do harm by accident.
    cancelButton.current?.focus();
    // Esc answers no. Listening on the window in the capture phase runs
    // before the app's own Esc handling (and the editor), which then never
    // see the key.
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      answer(false);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [pending]);

  if (!pending) return null;
  const button = "rounded px-3 py-1";
  return (
    <div data-ask className={`fixed inset-0 ${LAYER.top} flex items-start justify-center bg-(--color-scrim) p-6 pt-32`} onMouseDown={() => answer(false)}>
      <div
        role="alertdialog"
        aria-label={pending.title}
        className="w-full max-w-md rounded-lg border border-line bg-panel p-5"
        onMouseDown={(e) => e.stopPropagation()}
      >
        <h2 className="font-semibold">{pending.title}</h2>
        {pending.message && <p className="mt-2 text-sm whitespace-pre-line text-muted">{pending.message}</p>}
        <div className="mt-5 flex justify-end gap-2">
          <button ref={cancelButton} className={`${button} bg-hover hover:bg-line`} onClick={() => answer(false)}>
            {pending.cancel}
          </button>
          {pending.other && (
            <button className={`${button} bg-hover hover:bg-line`} onClick={() => answer("other")}>
              {pending.other}
            </button>
          )}
          <button className={`${button} bg-accent text-bg hover:brightness-110`} onClick={() => answer(true)}>
            {pending.ok}
          </button>
        </div>
      </div>
    </div>
  );
}

// A box drawn over the window that must be finished: made, saved or
// cancelled (the developer, 2026-11-08: the new-note box went away at a
// click on the log and was still there, half done, when Notes was opened
// again). A click outside cancels it, but asks first when something typed
// would be lost; its own Cancel, X and Esc cancel without asking, as they
// are meant.
//
// The forms inside say whether they hold unsaved words with `useUnsaved`:
// a React context (a value handed down to every component inside, however
// deep) carries the modal's register to them.

type Register = (id: string, unsaved: boolean) => void;
const UnsavedContext = createContext<Register | null>(null);

/** Marks words typed in this form and not yet saved, so a click outside the modal around it asks first. */
export function useUnsaved(unsaved: boolean) {
  const register = useContext(UnsavedContext);
  const id = useId();
  useEffect(() => {
    register?.(id, unsaved);
    return () => register?.(id, false);
  }, [register, id, unsaved]);
}

export function Modal({
  unsaved: own = false,
  discard = t("Discard what you wrote?"),
  busy = false,
  onCancel,
  className = "items-start p-6 pt-24 max-sm:p-3",
  children,
}: {
  /** Unsaved words in the modal's own component, which can't use `useUnsaved` (it is outside the provider). */
  unsaved?: boolean;
  /** The question asked before a click outside throws away unsaved words. */
  discard?: string;
  /** While it works (a save under way): a click outside does nothing. */
  busy?: boolean;
  onCancel: () => void;
  /** The backdrop's layout and padding around the panel. */
  className?: string;
  children: React.ReactNode;
}) {
  const unsaved = useRef(new Set<string>());
  const [register] = useState<Register>(() => (id: string, dirty: boolean) => {
    if (dirty) unsaved.current.add(id);
    else unsaved.current.delete(id);
  });
  const asking = useRef(false);

  async function outside(e: React.MouseEvent) {
    // Only a press on the dimmed area itself, not one that started inside.
    if (e.target !== e.currentTarget || busy || asking.current) return;
    e.preventDefault();
    const focused = document.activeElement as HTMLElement | null;
    if (own || unsaved.current.size > 0) {
      asking.current = true;
      const yes = await ask({ title: discard, ok: t("Discard"), cancel: t("Keep editing") });
      asking.current = false;
      // Back where I was typing.
      if (!yes) return focused?.focus();
    }
    // A field that saves as it loses the focus saves now, before the panel goes.
    focused?.blur?.();
    onCancel();
  }

  return createPortal(
    <UnsavedContext.Provider value={register}>
      <div data-modal className={`fixed inset-0 ${LAYER.box} flex justify-center bg-(--color-scrim) ${className}`} onMouseDown={(e) => void outside(e)}>
        {children}
      </div>
    </UnsavedContext.Provider>,
    document.body,
  );
}
