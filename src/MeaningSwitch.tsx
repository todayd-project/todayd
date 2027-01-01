import { useEffect, useState } from "react";
import { api, onMeaningStatus, type MeaningSettings } from "./api";
import { t } from "./i18n";

/**
 * Settings' Tools for this computer: the switch for search by meaning in a journal that isn't on a pod. On, the app
 * downloads an embedding model and runs it on this computer, only while a local journal is open (meaning.rs). The line
 * under it is Rust's: how far the download is, that it waits for a local journal, or what went wrong. Not shown on a
 * computer the model can't run on. What the switch and its line show comes from Rust's events alone, which arrive in
 * order: the answer to setting the switch is made before "Ready." is told and can arrive after it.
 */
export function MeaningSwitch() {
  const [said, setSaid] = useState<MeaningSettings | null>(null);
  useEffect(() => {
    api.meaningSettings().then(setSaid, () => setSaid(null));
    // The download moves on by itself; each step comes as an event.
    const stop = onMeaningStatus(setSaid);
    return () => void stop.then((unlisten) => unlisten());
  }, []);
  if (!said?.offered) return null;

  return (
    <section data-meaning>
      {/* A row as the pod's switches are (Tools.tsx): the name, then the box at the right. */}
      <div className="mt-2 flex items-center gap-3">
        <span className="flex-1">{t("Search by meaning")}</span>
        <label className="-m-2 flex shrink-0 p-2" data-box><input type="checkbox" aria-label={t("Search by meaning")} checked={said.on} onChange={(e) => void api.meaningSet(e.target.checked).catch(() => {})} /></label>
      </div>
      <p className="mt-1 pl-4 text-xs text-muted">{t("Finds what you wrote in other words. Downloads a model (about 360 MB) and runs it on this computer.")}</p>
      {said.line && (
        <p className={`mt-1 pl-4 text-xs select-text ${said.failed ? "text-danger" : "text-muted"}`} data-meaning-line>
          {said.line}
        </p>
      )}
    </section>
  );
}
