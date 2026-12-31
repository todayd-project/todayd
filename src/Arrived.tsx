/**
 * On a phone, a journal being brought from the pod: how far it is, then that it is ready, with a way to open it
 * (the developer, 2026-12-25: it was downloaded and the page still showed the local one, with no word). It never
 * switches by itself: I may be writing. After the first, how to switch journals, once. Rust keeps what is on its
 * way (arrivals.rs), so it is still said after the app was closed. Settings' Journals opens it itself while looked at.
 */
import { useEffect, useRef, useState } from "react";
import { api, onArrivals, onPodWork, type Arrivals } from "./api";
import { onJournalsWorked } from "./Pairing";
import { t, tr } from "./i18n";

export function Arrived({ root, onOpen, onError }: { /** The open journal's folder: asked again when it changes. */ root: string; onOpen: (path: string) => void; onError: (e: unknown) => void }) {
  const [now, setNow] = useState<Arrivals>({ journals: [], hint: false });
  const [work, setWork] = useState<Record<string, string>>({});
  const load = () => void api.arrivals().then(setNow, () => {});
  useEffect(load, [root]);
  useEffect(() => {
    api.podWork().then(setWork, () => {});
    const stops = [onPodWork(setWork), onArrivals(load)];
    const worked = onJournalsWorked(load);
    return () => {
      worked();
      stops.forEach((stop) => void stop.then((unlisten) => unlisten()));
    };
  }, []);
  const busy = useRef(false);
  const letBe = async (ids: string[]) => {
    if (busy.current) return;
    busy.current = true;
    try {
      for (const id of ids) setNow(await api.arrivalLetBe(id));
    } catch (e) {
      onError(e);
    } finally {
      busy.current = false;
    }
  };

  const ready = now.journals.filter((j) => j.ready && j.path !== root);
  const coming = now.journals.filter((j) => !j.ready);
  const counted = coming.length === 1 ? work[coming[0].id]?.match(/(\d+) of (\d+) files/) : undefined;
  const count = counted ? t("{n} of {total} files", { n: counted[1], total: counted[2] }) : undefined;
  if (ready.length === 0 && coming.length === 0 && !now.hint) return null;
  const quiet = "rounded px-2 py-1.5 text-muted";
  return (
    <div className="shrink-0 border-y border-line bg-panel px-4 text-sm" role="status" data-arrived>
      {ready.map((j) => (
        <div key={j.id} className="flex items-center gap-2 py-2">
          <span className="min-w-0 flex-1">
            {tr("{name} from your pod is ready", { name: <span className="font-semibold">{j.name}</span> })}
          </span>
          <button className="shrink-0 rounded bg-accent px-3 py-1.5 text-bg" onClick={() => onOpen(j.path)}>
            {t("Open it")}
          </button>
          <button className={`shrink-0 ${quiet}`} onClick={() => void letBe([j.id])}>
            {t("Not now")}
          </button>
        </div>
      ))}
      {coming.length > 0 && (
        <p className="truncate py-1.5 text-xs text-muted">
          {coming.length === 1 ? t("Adding {name}…", { name: coming[0].name }) : t("Adding {n} journals…", { n: coming.length })} {count}
        </p>
      )}
      {now.hint && ready.length === 0 && (
        <div className="flex items-center gap-2 py-2">
          <span className="min-w-0 flex-1">{t("To switch journals, open the day list and tap the journal's name.")}</span>
          <button
            className={`shrink-0 ${quiet}`}
            onClick={() => {
              setNow({ ...now, hint: false });
              void api.switchHintSaid().catch(onError);
            }}
          >
            {t("Got it")}
          </button>
        </div>
      )}
    </div>
  );
}
