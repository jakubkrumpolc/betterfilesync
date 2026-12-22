const BLOCKED_WITH_CTRL = new Set(["r", "f", "p", "u", "s", "g", "+", "-", "=", "0"]);

/** Removes browser behaviour that makes the window feel like a web page. */
export function installNativeBehavior(win: Window): () => void {
  const onContextMenu = (e: Event) => e.preventDefault();
  const onKeyDown = (e: KeyboardEvent) => {
    const ctrl = e.ctrlKey || e.metaKey;
    if (e.key === "F5" || e.key === "F3" || e.key === "F7" || e.key === "F12") {
      e.preventDefault();
    } else if (ctrl && BLOCKED_WITH_CTRL.has(e.key.toLowerCase())) {
      e.preventDefault();
    }
  };
  const onWheel = (e: WheelEvent) => {
    if (e.ctrlKey) e.preventDefault();
  };
  win.addEventListener("contextmenu", onContextMenu, true);
  win.addEventListener("keydown", onKeyDown, true);
  win.addEventListener("wheel", onWheel, { capture: true, passive: false });
  return () => {
    win.removeEventListener("contextmenu", onContextMenu, true);
    win.removeEventListener("keydown", onKeyDown, true);
    win.removeEventListener("wheel", onWheel, true);
  };
}
