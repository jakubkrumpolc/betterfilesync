import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, expect, test } from "vitest";
import { dropEventOf, realApi } from "./api";

afterEach(() => clearMocks());

function record() {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    return null;
  });
  return calls;
}

test("setLeftOut sends the row key, flag and expanded folders", async () => {
  const calls = record();
  await realApi.setLeftOut("a", true, [""]);
  expect(calls).toEqual([{ cmd: "set_left_out", args: { key: "a", leftOut: true, expanded: [""] } }]);
});

test("inspectFolder sends the path as typed", async () => {
  const calls = record();
  await realApi.inspectFolder("C:\\x");
  expect(calls).toEqual([{ cmd: "inspect_folder", args: { path: "C:\\x" } }]);
});

test("startSync sends the confirmation", async () => {
  const calls = record();
  await realApi.startSync(true);
  expect(calls).toEqual([{ cmd: "start_sync", args: { confirmed: true } }]);
});

test("a drop position is divided by the device pixel ratio", () => {
  expect(dropEventOf({ type: "over", position: { x: 300, y: 150 } }, 1.5)).toEqual({
    type: "over",
    x: 200,
    y: 100,
  });
  expect(
    dropEventOf({ type: "drop", paths: ["E:\\a"], position: { x: 30, y: 15 } }, 1.5),
  ).toEqual({ type: "drop", x: 20, y: 10, paths: ["E:\\a"] });
  expect(dropEventOf({ type: "enter", paths: [], position: { x: 3, y: 3 } }, 1)).toEqual({
    type: "over",
    x: 3,
    y: 3,
  });
  expect(dropEventOf({ type: "leave" }, 1)).toEqual({ type: "leave" });
});
