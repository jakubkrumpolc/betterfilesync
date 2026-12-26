/** How long a button that just took another's place ignores presses. */
export const SWAP_GUARD_MS = 400;

/** Tells how long ago the user last did something in this window. */
export function watchTouch(target: Window): { idleMs(): number; stop(): void } {
  // Nobody has touched an app that a schedule started.
  let last = -Infinity;
  const touched = () => {
    last = performance.now();
  };
  const events = ["pointerdown", "pointermove", "keydown", "wheel"] as const;
  for (const e of events) target.addEventListener(e, touched, { capture: true, passive: true });
  return {
    idleMs: () => performance.now() - last,
    stop: () => {
      for (const e of events) target.removeEventListener(e, touched, { capture: true });
    },
  };
}
