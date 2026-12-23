import { waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { makeFakeApi } from "../test/fakeApi";
import { applyTheme, watchTheme } from "./theme";

afterEach(() => vi.unstubAllGlobals());

test("dark mode with Mica", () => {
  const root = document.createElement("html");
  applyTheme(root, { mica: true, accentLight: "#005fb8", accentDark: "#60cdff" }, true);
  expect(root.dataset.theme).toBe("dark");
  expect(root.style.getPropertyValue("--accent")).toBe("#60cdff");
  expect(root.style.getPropertyValue("--accent-fg")).toBe("#000000");
  expect(root.classList.contains("mica")).toBe(true);
});

test("light mode without Mica", () => {
  const root = document.createElement("html");
  root.classList.add("mica");
  applyTheme(root, { mica: false, accentLight: "#005fb8", accentDark: "#60cdff" }, false);
  expect(root.dataset.theme).toBe("light");
  expect(root.classList.contains("mica")).toBe(false);
  expect(root.style.getPropertyValue("--accent")).toBe("#005fb8");
  expect(root.style.getPropertyValue("--accent-fg")).toBe("#ffffff");
});

test("watchTheme follows the media query, the override and focus", async () => {
  vi.stubGlobal("matchMedia", () => ({
    matches: true,
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
  const api = makeFakeApi();
  const root = document.createElement("html");
  const stop = watchTheme(root, api);
  expect(root.dataset.theme).toBe("dark");
  await waitFor(() => expect(root.style.getPropertyValue("--accent")).toBe("#60cdff"));
  expect(api.windowLook).toHaveBeenCalledTimes(1);

  api.emit.focus();
  expect(api.windowLook).toHaveBeenCalledTimes(2);
  stop();
  api.emit.focus();
  expect(api.windowLook).toHaveBeenCalledTimes(2);

  const forced = document.createElement("html");
  watchTheme(forced, makeFakeApi(), "light")();
  expect(forced.dataset.theme).toBe("light");
});
