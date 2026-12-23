import { vi } from "vitest";

/** jsdom has no `matchMedia`, which App's theme watcher asks for. */
export function stubMatchMedia() {
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
}
