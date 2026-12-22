import { expect, test } from "vitest";
import { applyTheme } from "./theme";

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
