import { type RefObject, useLayoutEffect, useRef } from "react";

/**
 * The focus goes away with a row whose button had it. This gives it to the
 * remove button of the row now in its place, else of the last one. Call the
 * answer with the row's index when it is removed.
 */
export function useRemovalFocus(list: RefObject<HTMLElement | null>, count: number) {
  const removedAt = useRef<number | null>(null);
  useLayoutEffect(() => {
    const at = removedAt.current;
    removedAt.current = null;
    if (at === null || document.activeElement !== document.body) return;
    const buttons = list.current?.querySelectorAll<HTMLElement>(".recent-remove") ?? [];
    buttons[Math.min(at, buttons.length - 1)]?.focus();
  }, [list, count]);
  return (index: number) => {
    removedAt.current = index;
  };
}
