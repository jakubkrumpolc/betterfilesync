import type { WindowLook } from "../bindings/WindowLook";

export function applyTheme(root: HTMLElement, look: WindowLook, dark: boolean): void {
  root.dataset.theme = dark ? "dark" : "light";
  root.style.setProperty("--accent", dark ? look.accentDark : look.accentLight);
  root.style.setProperty("--accent-fg", dark ? "#000000" : "#ffffff");
  root.classList.toggle("mica", look.mica);
}
