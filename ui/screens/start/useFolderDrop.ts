import { type Dispatch, useCallback, useEffect, useRef, useState } from "react";
import { type DropEvent, useApi } from "../../api";
import type { Side } from "../../bindings/Side";
import { subscription } from "../../lib/subscribe";
import type { Action, AppState } from "../../state";
import { inspect } from "./useFolderChecks";

const DROP_NOTE_MS = 4000;

/** A drop being inspected, and the side's pick count when it landed. */
type Pending = { path: string; pick: number };

/** The panel side under a point. */
function sideAt(x: number, y: number): Side | null {
  const panel = document.elementFromPoint(x, y)?.closest("[data-drop-side]");
  return (panel?.getAttribute("data-drop-side") as Side | undefined) ?? null;
}

/**
 * Drag and drop onto the panels. The panel itself is only changed once the
 * dropped path has turned out not to be a file. The drop is given up when the
 * screen goes away, or the side gets another drop, a picked folder or a swap.
 */
export function useFolderDrop(state: AppState, dispatch: Dispatch<Action>) {
  const api = useApi();
  const latest = useRef(state);
  latest.current = state;

  const [dropSide, setDropSide] = useState<Side | null>(null);
  // A new object for every refused drop, so the 4 s start again.
  const [fileNote, setFileNote] = useState<{ side: Side } | null>(null);
  const [pending, setPending] = useState<Partial<Record<Side, Pending>>>({});
  const drops = useRef({ left: 0, right: 0 });
  const mounted = useRef(true);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  useEffect(() => {
    if (!fileNote) return;
    const timer = setTimeout(() => setFileNote(null), DROP_NOTE_MS);
    return () => clearTimeout(timer);
  }, [fileNote]);

  const dropFolder = useCallback(
    (side: Side, path: string) => {
      const drop = ++drops.current[side];
      const pick = latest.current.picks[side];
      setPending((p) => ({ ...p, [side]: { path, pick } }));
      void inspect(api, path).then((status) => {
        if (!mounted.current || drop !== drops.current[side]) return;
        if (pick !== latest.current.picks[side]) return;
        setPending((p) => ({ ...p, [side]: undefined }));
        if (status.type === "unreachable" && status.reason.type === "notAFolder") {
          setFileNote({ side });
          return;
        }
        setFileNote(null);
        const memo = status.type === "ready" ? status.device : null;
        dispatch({
          type: "setPanel",
          side,
          panel: { path, status, memo, recentId: null, recentSide: null },
        });
      });
    },
    [api, dispatch],
  );

  useEffect(
    () =>
      subscription(
        api.onDragDrop((e: DropEvent) => {
          if (e.type === "over") {
            setDropSide(sideAt(e.x, e.y));
            return;
          }
          setDropSide(null);
          if (e.type !== "drop") return;
          const side = sideAt(e.x, e.y);
          if (side && e.paths.length > 0) dropFolder(side, e.paths[0]);
        }),
      ),
    [api, dropFolder],
  );

  const pendingPath = (side: Side): string | null => {
    const drop = pending[side];
    return drop && drop.pick === state.picks[side] ? drop.path : null;
  };

  return { dropSide, fileNote, pendingPath };
}
