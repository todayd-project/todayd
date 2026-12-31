/**
 * How full this device's pod is: a hosted pod has room for so many bytes,
 * everything of mine it keeps counted (the text, photos and files, and
 * their history). Settings has the row; the footer says a word from 90%,
 * since at 100% new photos and files stay on this device.
 *
 * The numbers and the words come from Rust (`pod_room`): nothing is said for
 * a pod with no limit, or one that hasn't counted yet.
 */
import { useEffect, useState } from "react";
import { api, type PodRoom } from "./api";
import { t } from "./i18n";

/** How often the pod is asked again while the app stays open. */
const ASK_EVERY_MS = 15 * 60_000;

/** The pod's room, asked while `active` (a pod connected and in reach) and now and then after. */
export function usePodRoom(active: boolean): PodRoom | null {
  const [room, setRoom] = useState<PodRoom | null>(null);
  useEffect(() => {
    if (!active) {
      setRoom(null);
      return;
    }
    let gone = false;
    // A pod that doesn't answer says nothing of its room: the last answer stays.
    const ask = () => void api.podRoom().then((said) => !gone && setRoom(said), () => {});
    ask();
    const timer = window.setInterval(ask, ASK_EVERY_MS);
    return () => {
      gone = true;
      window.clearInterval(timer);
    };
  }, [active]);
  return room;
}

/** The footer's word: nothing until the pod is nearly full. */
export function roomWord(room: PodRoom | null): string | null {
  if (!room || room.level === "fine") return null;
  return room.level === "full" ? t("Storage full") : t("Storage {percent}% full", { percent: room.percent });
}

/**
 * Settings' row under Manage pod, shaped as that row is: the word, then what is taken of what there is, small and
 * muted, with the percent. The bar and a line of words come only once it is nearly full.
 */
export function StorageRow({ room }: { room: PodRoom | null }) {
  if (!room) return null;
  const warn = room.level !== "fine";
  const percent = Math.min(room.percent, 100);
  return (
    <div className="mt-2" data-pod-room={room.level}>
      <div className="flex items-center gap-3 py-0.5">
        <span className="shrink-0">{t("Storage")}</span>
        <span className={`min-w-0 flex-1 truncate text-xs ${warn ? "font-medium text-danger" : "text-muted"}`}>
          {room.words} · {room.percent}%
        </span>
      </div>
      {warn && (
        <div className="mt-1 h-1 overflow-hidden rounded bg-hover" role="progressbar" aria-label={t("Storage used")} aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}>
          <div className="h-full bg-danger" style={{ width: `${percent}%` }} />
        </div>
      )}
      {room.level === "nearly" && <p className="mt-1.5 text-xs text-muted">{t("Nearly full. When it is, new photos and files stay on this device only.")}</p>}
      {room.level === "full" && <p className="mt-1.5 text-xs text-danger">{t("Full: new photos and files stay on this device only. Your writing still syncs. Delete photos or files to make room.")}</p>}
    </div>
  );
}
