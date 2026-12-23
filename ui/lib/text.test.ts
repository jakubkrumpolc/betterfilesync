import { expect, test } from "vitest";
import type { PanelState } from "../state";
import { isUncPath, modeLabel, modeSentence, panelStatusText } from "./text";

test("mode sentences", () => {
  expect(modeSentence("mirror")).toBe("The right side becomes an exact copy of the left.");
  expect(modeSentence("update")).toBe(
    "New and newer files are copied to the right. Nothing is removed.",
  );
  expect(modeSentence("twoWay")).toBe("Changes on either side are copied to the other.");
});

test("mode labels", () => {
  expect(modeLabel("mirror")).toBe("Mirror");
  expect(modeLabel("twoWay")).toBe("Two-way");
  expect(modeLabel("update")).toBe("Update");
});

const UNC_HINT =
  "If it needs a password, open it in File Explorer once, then click Check again.";
const panel = (over: Partial<PanelState>): PanelState => ({
  path: "E:\\Projects",
  status: { type: "empty" },
  memo: null,
  recentId: null,
  recentSide: null,
  ...over,
});
const gone = (reason: object, path = "E:\\Projects", server: string | null = null) =>
  ({ type: "unreachable", path, reason, server }) as PanelState["status"];

test.each<[string, PanelState, { title: string; hint: string | null }]>([
  ["empty", panel({ path: null }), { title: "Choose a folder", hint: null }],
  ["checking", panel({ status: { type: "checking" } }), { title: "Checking\u2026", hint: null }],
  [
    "checking a network path",
    panel({ path: "\\\\HOMENAS\\Backup", status: { type: "checking" } }),
    { title: "Waking HOMENAS\u2026", hint: null },
  ],
  [
    "checking a remembered drive",
    panel({ status: { type: "checking" }, memo: { kind: "external", name: "Samsung T7" } }),
    { title: "Waking Samsung T7\u2026", hint: null },
  ],
  [
    "not connected, with memo",
    panel({ path: null, status: gone({ type: "notConnected" }, ""), memo: { kind: "external", name: "Samsung T7" } }),
    { title: "Samsung T7 isn't connected.", hint: null },
  ],
  [
    "not connected, without memo",
    panel({ status: gone({ type: "notConnected" }) }),
    { title: "This drive isn't connected.", hint: null },
  ],
  ["not found", panel({ status: gone({ type: "notFound" }) }), { title: "This folder can't be found.", hint: null }],
  ["not a folder", panel({ status: gone({ type: "notAFolder" }) }), { title: "That's a file, not a folder.", hint: null }],
  [
    "no access, local",
    panel({ status: gone({ type: "noAccess" }) }),
    { title: "FileSync isn't allowed to open this folder.", hint: null },
  ],
  [
    "no access, UNC",
    panel({ path: "\\\\NAS\\x", status: gone({ type: "noAccess" }, "\\\\NAS\\x") }),
    { title: "FileSync isn't allowed to open this folder.", hint: UNC_HINT },
  ],
  [
    "can't reach",
    panel({ path: "\\\\NAS\\x", status: gone({ type: "cantReach" }, "\\\\NAS\\x", "NAS") }),
    { title: "Can't reach NAS.", hint: UNC_HINT },
  ],
  [
    "timed out with a server",
    panel({ status: gone({ type: "timedOut" }, "\\\\NAS\\x", "NAS") }),
    { title: "NAS didn't answer within 60 seconds.", hint: null },
  ],
  [
    "timed out without a server",
    panel({ status: gone({ type: "timedOut" }) }),
    { title: "E:\\Projects didn't answer within 60 seconds.", hint: null },
  ],
  [
    "other",
    panel({ status: gone({ type: "other", detail: "disk on fire" }) }),
    { title: "Can't open this folder: disk on fire", hint: null },
  ],
])("panelStatusText: %s", (_name, p, expected) => {
  expect(panelStatusText(p)).toEqual(expected);
});

test.each<[string, boolean]>([
  ["\\\\a\\b", true],
  ["\\\\a\\b\\c", true],
  ["\\\\a", false],
  ["C:\\x", false],
  ["\\\\\\b", false],
])("isUncPath %s", (path, expected) => {
  expect(isUncPath(path)).toBe(expected);
});
