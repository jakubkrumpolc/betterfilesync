import { expect, test } from "vitest";
import tauri from "../../crates/app/tauri.conf.json";
import pkg from "../../package.json";
import { RELEASES } from "./releases";

test("the newest entry is this version, so none is forgotten", () => {
  expect(RELEASES[0].version).toBe(pkg.version);
  expect(tauri.version).toBe(pkg.version);
});

test("newest first, each once, and each with something to say", () => {
  const parts = RELEASES.map((r) => r.version.split(".").map(Number));
  const order = (a: number[], b: number[]) => b[0] - a[0] || b[1] - a[1] || b[2] - a[2];
  expect([...parts].sort(order)).toEqual(parts);
  expect(new Set(RELEASES.map((r) => r.version)).size).toBe(RELEASES.length);
  expect(RELEASES.every((r) => r.added.length + r.fixed.length > 0)).toBe(true);
});
