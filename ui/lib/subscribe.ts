/**
 * Turns an unlisten function that arrives through a promise into a plain
 * cleanup. If the cleanup runs first, the unlisten is called as soon as it
 * arrives, so a quick unmount (or React StrictMode's second effect run)
 * never leaves a listener behind. A rejected promise is logged, not thrown.
 */
export function subscription(pending: Promise<() => void>): () => void {
  let stopped = false;
  let unlisten: (() => void) | null = null;
  Promise.resolve(pending).then(
    (un) => {
      if (stopped) un();
      else unlisten = un;
    },
    (error) => console.error("FastFileSync: could not subscribe", error),
  );
  return () => {
    stopped = true;
    unlisten?.();
    unlisten = null;
  };
}
