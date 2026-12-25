/**
 * The menu of this device's journals: in the day list's header (the
 * switcher) and in settings' Journal heading. One component, so the two
 * can't drift apart. Each journal with where it is (`journalWhere`), the
 * open one ticked; a press opens another; a journal whose folder is gone
 * can only be removed. Settings adds its actions under a line (New journal,
 * Get a journal from a pod…, Import a folder…).
 *
 * It reads the list itself (`api.knownJournals`), again each time it opens,
 * so a journal made or removed elsewhere shows; and when the pod's work with one
 * ends: the first brought from the pod made two, and the name stayed a plain
 * label with no way to it (the developer, 2026-12-25).
 */
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Check, ChevronDown } from "lucide-react";
import { api, onPodWork, type KnownJournal } from "./api";
import { isPhone } from "./device";
import { journalWhere } from "./Pairing";

export function JournalMenu({
  root,
  label,
  onSwitch,
  onRemove,
  actions = [],
  always = false,
  kind = false,
  buttonClassName = "",
  menuClassName,
}: {
  /** The open journal's folder: the list is read again when it changes. */
  root: string;
  /** What the button shows: the open journal's name. */
  label: ReactNode;
  onSwitch: (path: string) => void;
  onRemove: (path: string) => Promise<void>;
  /** Under a line, after the journals. */
  actions?: { label: string; onClick: () => void }[];
  /** A menu even with one journal (settings, for its actions); else just the label. */
  always?: boolean;
  /** Under the name, whether the open journal is this device's only or the pod's, while there are both kinds. */
  kind?: boolean;
  buttonClassName?: string;
  /** Where the menu sits, against the closest positioned box (the day list's header); without it, under its own button. */
  menuClassName?: string;
}) {
  const [known, setKnown] = useState<KnownJournal[]>([]);
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);

  const load = () =>
    api
      .knownJournals()
      .then(setKnown)
      .catch(() => setKnown([]));
  useEffect(() => void load(), [root]);
  useEffect(() => {
    const stop = onPodWork(() => void load());
    return () => void stop.then((unlisten) => unlisten());
  }, []);

  // A click anywhere outside closes the menu.
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => {
      if (!box.current?.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener("mousedown", close);
    box.current?.querySelector<HTMLElement>("[data-journal]:not(:disabled)")?.focus();
    return () => window.removeEventListener("mousedown", close);
  }, [open]);

  if (known.length < 2 && !always) return <>{label}</>;

  function onKeyDown(e: KeyboardEvent) {
    if (e.key === "Escape" && open) {
      // Kept from the app's own Escape (closing the day list or settings).
      e.preventDefault();
      setOpen(false);
    } else if (open && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      const all = [...box.current!.querySelectorAll<HTMLElement>("[data-journal]:not(:disabled), [data-journal-action]")];
      const i = all.indexOf(document.activeElement as HTMLElement);
      all[(i + (e.key === "ArrowDown" ? 1 : all.length - 1)) % all.length]?.focus();
    }
  }

  const here = known.find((k) => k.open);
  const row = "flex w-full items-start gap-2 rounded px-2 py-1 text-left outline-none hover:bg-hover focus:bg-hover";
  return (
    // Without a place of its own, the menu hangs from this box: in settings the closest positioned box is the
    // whole-window overlay, and the menu fell below the window's bottom (the developer's screenshot, 12:07).
    <div ref={box} className={`flex min-w-0 ${menuClassName ? "" : "relative"}`} onKeyDown={onKeyDown}>
      <button
        className={`flex min-w-0 items-center gap-1 rounded-full px-1 py-0.5 hover:bg-accent/12 ${buttonClassName}`}
        // Not while its menu is open: the tip lay over the menu's first row (2026-12-25). A journal's path is each row's.
        title={open ? undefined : "Switch journal"}
        aria-label="Switch journal"
        aria-expanded={open}
        onClick={() => {
          if (!open) void load();
          setOpen(!open);
        }}
      >
        {kind && here && known.some((k) => !k.pod) && known.some((k) => k.pod) ? (
          <span className="flex min-w-0 flex-col items-start leading-tight">
            {label}
            <span className="text-xs font-normal text-muted" data-open-kind>
              {here.pod ? "On your pod" : "This phone only"}
            </span>
          </span>
        ) : (
          label
        )}
        <ChevronDown size={isPhone ? 18 : 14} className="shrink-0" />
      </button>
      {open && (
        <div
          className={`z-20 rounded border border-line bg-panel p-1 font-normal tracking-normal normal-case shadow-lg ${
            menuClassName ?? "absolute top-full left-0 mt-1 w-max max-w-[min(32rem,90vw)] min-w-72"
          }`}
        >
          {known.map((k) =>
            k.found ? (
              <button
                key={k.path}
                data-journal
                // No tip with its path: it stayed over the pane after the row was chosen and the menu gone (2026-12-25).
                className={row}
                onClick={() => {
                  setOpen(false);
                  if (!k.open) onSwitch(k.path);
                }}
              >
                <span className="mt-0.5 w-3.5 shrink-0">{k.open && <Check size={14} className="text-accent" />}</span>
                <span className="min-w-0">
                  <span className="block truncate text-sm text-fg">{k.name}</span>
                  <span className="block truncate text-xs text-muted">{journalWhere(k)}</span>
                </span>
              </button>
            ) : (
              <div key={k.path} title={k.path} className="flex w-full items-start gap-2 rounded px-2 py-1">
                <span className="w-3.5 shrink-0" />
                <span className="min-w-0 flex-1 opacity-60">
                  <span className="block truncate text-sm text-fg">{k.name}</span>
                  <span className="block truncate text-xs text-muted">{journalWhere(k)}</span>
                </span>
                <button
                  data-journal
                  className="shrink-0 self-center rounded px-1.5 py-0.5 text-xs text-muted outline-none hover:bg-hover hover:text-fg focus:bg-hover"
                  onClick={() => {
                    setOpen(false);
                    void onRemove(k.path).then(load);
                  }}
                >
                  Remove
                </button>
              </div>
            ),
          )}
          {actions.length > 0 && (
            <>
              <div className="my-1 border-t border-line" />
              {actions.map((action) => (
                <button
                  key={action.label}
                  data-journal-action
                  className={`${row} text-sm text-muted hover:text-fg focus:text-fg`}
                  onClick={() => {
                    setOpen(false);
                    action.onClick();
                  }}
                >
                  <span className="w-3.5 shrink-0" />
                  {action.label}
                </button>
              ))}
            </>
          )}
        </div>
      )}
    </div>
  );
}
