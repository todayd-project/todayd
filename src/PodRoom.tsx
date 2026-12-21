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
  return room.level === "full" ? "Storage full" : `Storage ${room.percent}% full`;
}

/** Settings' row under the pod's journals: what is taken of what there is, a bar, and a line once it matters. */
export function StorageRow({ room }: { room: PodRoom | null }) {
  if (!room) return null;
  const warn = room.level !== "fine";
  return (
    <div className="mt-3" data-pod-room={room.level}>
      <div className="flex items-baseline gap-3">
        <span className="w-20 shrink-0 text-muted">Storage</span>
        <span className={`min-w-0 flex-1 ${warn ? "font-medium text-danger" : ""}`}>
          {room.words} <span className={warn ? "" : "text-muted"}>· {room.percent}%</span>
        </span>
      </div>
      <div className="mt-1.5 h-1 overflow-hidden rounded bg-hover" role="progressbar" aria-label="Storage used" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.min(room.percent, 100)}>
        <div className={`h-full ${warn ? "bg-danger" : "bg-muted"}`} style={{ width: `${Math.min(room.percent, 100)}%` }} />
      </div>
      {room.level === "nearly" && <p className="mt-1.5 text-xs text-muted">Nearly full. When it is, new photos and files stay on this device only.</p>}
      {room.level === "full" && <p className="mt-1.5 text-xs text-danger">Full: new photos and files stay on this device only. Your writing still syncs. Delete photos or files to make room.</p>}
    </div>
  );
}
