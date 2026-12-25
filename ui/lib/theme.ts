import type { Api } from "../api";
import type { WindowLook } from "../bindings/WindowLook";
import { subscription } from "./subscribe";

export function applyTheme(root: HTMLElement, look: WindowLook, dark: boolean): void {
  root.dataset.theme = dark ? "dark" : "light";
  root.style.setProperty("--accent", dark ? look.accentDark : look.accentLight);
  root.style.setProperty("--accent-fg", dark ? "#000000" : "#ffffff");
  root.classList.toggle("mica", look.mica);
}

/** Used until `windowLook` answers, and when it fails. */
const FALLBACK_LOOK: WindowLook = { mica: false, accentLight: "#005fb8", accentDark: "#60cdff" };

/**
 * Keeps `root` in step with the window: light or dark from the media query,
 * which follows Windows or the theme chosen in Settings (or `override`), accent and Mica from `windowLook`, read at the start and
 * whenever the window regains focus. A failing `windowLook` leaves the
 * fallback look; it never throws. Returns the cleanup.
 */
export function watchTheme(root: HTMLElement, api: Api, override?: "light" | "dark"): () => void {
  const query = window.matchMedia?.("(prefers-color-scheme: dark)");
  let look = FALLBACK_LOOK;
  const apply = () => applyTheme(root, look, override ? override === "dark" : !!query?.matches);
  const refresh = () => {
    api.windowLook().then(
      (fresh) => {
        look = fresh;
        apply();
      },
      (error) => console.error("FastFileSync: could not read the window look", error),
    );
  };
  apply();
  refresh();
  query?.addEventListener("change", apply);
  const stopFocus = subscription(api.onFocus(refresh));
  return () => {
    query?.removeEventListener("change", apply);
    stopFocus();
  };
}
