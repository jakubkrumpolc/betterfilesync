import { expect, test } from "vitest";
import type { ItemRowView } from "../bindings/ItemRowView";
import type { Mode } from "../bindings/Mode";
import type { ReviewView } from "../bindings/ReviewView";
import type { WarningView } from "../bindings/WarningView";
import { fixtureCompare } from "../demo/fixtures";
import type { PanelState } from "../state";
import {
  actionLabel,
  bottomBarText,
  confirmText,
  infoLines,
  isUncPath,
  modeLabel,
  modeSentence,
  panelStatusText,
  rowDescription,
  scanLine,
  settingsErrorText,
  totalsLabels,
  warningText,
} from "./text";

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

const NAMES = { left: "Samsung T7", right: "HOMENAS" };
const FIRST = ["docs\\old-brief.pdf", "docs\\draft-v1.docx", "assets\\logo-old.svg"];

test("totalsLabels: one-way and two-way", () => {
  expect(totalsLabels("mirror")).toEqual({
    new: "New files to copy",
    changed: "Changed files to replace",
    remove: "Files to remove",
    same: "Already the same",
    conflicts: null,
  });
  expect(totalsLabels("update")).toEqual(totalsLabels("mirror"));
  expect(totalsLabels("twoWay")).toEqual({
    new: "New files to copy across",
    changed: "Changed files to copy across",
    remove: "Files to remove",
    same: "Already the same",
    conflicts: "Conflicts to choose",
  });
});

test("warningText: removes in Mirror and Update names the source", () => {
  const w: WarningView = { type: "removes", side: "right", count: 6, first: FIRST };
  const expected = {
    strong: "6 files will be removed from HOMENAS",
    rest: " because they're no longer on Samsung T7. You can restore them for 30 days.",
    files: "docs\\old-brief.pdf, docs\\draft-v1.docx, assets\\logo-old.svg and 3 more",
  };
  expect(warningText(w, NAMES, "mirror")).toEqual(expected);
  expect(warningText(w, NAMES, "update")).toEqual(expected);
});

test("warningText: removes in Two-way, on either side", () => {
  const w: WarningView = { type: "removes", side: "left", count: 1, first: ["a.txt"] };
  expect(warningText(w, NAMES, "twoWay")).toEqual({
    strong: "1 file will be removed from Samsung T7",
    rest: " because they were removed from HOMENAS since the last sync. You can restore them for 30 days.",
    files: "a.txt",
  });
});

test("warningText: newer files and conflicts", () => {
  const newer: WarningView = { type: "replacesNewer", count: 6, first: FIRST };
  expect(warningText(newer, NAMES, "mirror")).toMatchObject({
    strong: "6 files on HOMENAS are newer",
    rest: " and will be replaced. You can restore the old versions for 30 days.",
  });
  expect(warningText({ ...newer, count: 1, first: ["a"] }, NAMES, "mirror").strong).toBe(
    "1 file on HOMENAS is newer",
  );
  const conflicts: WarningView = { type: "conflicts", count: 1200, first: FIRST };
  expect(warningText(conflicts, NAMES, "twoWay")).toEqual({
    strong: "1,200 conflicts",
    rest: ": changed on both sides. They're left alone unless you choose what to keep.",
    files: "docs\\old-brief.pdf, docs\\draft-v1.docx, assets\\logo-old.svg and 1,197 more",
  });
  expect(warningText({ ...conflicts, count: 1, first: ["a"] }, NAMES, "twoWay").strong).toBe(
    "1 conflict",
  );
});

test("infoLines: deleted on the right and skipped items", () => {
  expect(infoLines(fixtureCompare.review, NAMES)).toEqual([]);
  const review = {
    ...fixtureCompare.review,
    deletedOnRight: 8,
    skipped: [{ path: "x", reason: { type: "link" as const } }],
  };
  expect(infoLines(review, NAMES)).toEqual([
    {
      text: "8 files deleted on HOMENAS since last time won't be copied again.",
      categories: ["deletedOnRight"],
      title: "Deleted on HOMENAS",
    },
    {
      text: "1 item can't be synced and will be skipped.",
      categories: ["skipped"],
      title: "Skipped items",
    },
  ]);
});

const bar = (review: Partial<ReviewView> = {}, mode: Mode = "mirror") =>
  bottomBarText({
    ...fixtureCompare,
    mode,
    review: { ...fixtureCompare.review, ...review },
  });
const count = (files: number) => ({ files, bytes: 0 });
const NOTHING = { new: count(0), changed: count(0), remove: count(0), same: count(10), conflicts: 0 };
const EMPTY = "Samsung T7's folder is empty, so mirroring it would remove every file from HOMENAS. Check you picked the right folder.";

test("bottomBarText: an empty source mirror comes first", () => {
  expect(
    bar({
      totals: NOTHING,
      guards: [
        { type: "notEnoughSpace", side: "right", need: 2e9, free: 1e9 },
        { type: "emptySourceMirror" },
      ],
    }),
  ).toEqual({ text: EMPTY, canSync: false });
});

test("bottomBarText: not enough space", () => {
  expect(
    bar({ guards: [{ type: "notEnoughSpace", side: "right", need: 18.3e9, free: 2e9 }] }),
  ).toEqual({
    text: "Needs 18.3 GB on HOMENAS, which has only 2 GB free. Free up space or leave some folders out.",
    canSync: false,
  });
});

test("bottomBarText: nothing to do", () => {
  const same = { text: "Everything is already the same.", canSync: false };
  expect(bar({ totals: NOTHING, writeBytes: { left: 0, right: 0 } })).toEqual(same);
  expect(bar({ totals: NOTHING }, "twoWay")).toEqual(same);
  expect(bar({ totals: { ...NOTHING, conflicts: 1 } }, "twoWay").canSync).toBe(true);
});

test("bottomBarText: two-way copies both ways", () => {
  expect(bar({ writeBytes: { left: 2e6, right: 18.3e9 } }, "twoWay")).toEqual({
    text: "Will copy 2 MB to Samsung T7 and 18.3 GB to HOMENAS.",
    canSync: true,
  });
});

test("bottomBarText: a two-way run with nothing to copy only removes", () => {
  const nothing = { left: 0, right: 0 };
  expect(bar({ writeBytes: nothing, removeFiles: { left: 2, right: 1 } }, "twoWay")).toEqual({
    text: "Will remove 3 files.",
    canSync: true,
  });
  expect(bar({ writeBytes: nothing, removeFiles: { left: 0, right: 1 } }, "twoWay").text).toBe(
    "Will remove 1 file.",
  );
  // Something to copy as well: the copy sentence.
  expect(
    bar({ writeBytes: { left: 5, right: 0 }, removeFiles: { left: 0, right: 1 } }, "twoWay").text,
  ).toBe("Will copy 5 B to Samsung T7 and 0 B to HOMENAS.");
});

test("bottomBarText: one-way copy, with and without known free space", () => {
  expect(bar()).toEqual({
    text: "Will copy 18.3 GB to HOMENAS, which has 2.1 TB free.",
    canSync: true,
  });
  expect(bar({ freeBytes: { left: null, right: null } }).text).toBe("Will copy 18.3 GB to HOMENAS.");
});

test("bottomBarText: removals only", () => {
  expect(
    bar({ writeBytes: { left: 0, right: 0 }, removeFiles: { left: 0, right: 1 } }),
  ).toEqual({ text: "Will remove 1 file from HOMENAS.", canSync: true });
});

test("bottomBarText: empty files to copy are not called a removal", () => {
  expect(
    bar({ writeBytes: { left: 0, right: 0 }, removeFiles: { left: 0, right: 0 } }).text,
  ).toBe("Will copy 0 B to HOMENAS, which has 2.1 TB free.");
});

test("confirmText", () => {
  expect(confirmText({ type: "largeRemoval", side: "right", count: 1500, of: 4000 }, NAMES)).toEqual({
    title: "Remove 1,500 files from HOMENAS?",
    body: "That's 38% of the files there. They go to the restore folder and can be restored for 30 days.",
  });
});

test("scanLine", () => {
  expect(scanLine("HOMENAS", undefined, true)).toBe("Waking HOMENAS…");
  expect(scanLine("Samsung T7", undefined, false)).toBe("Starting…");
  expect(scanLine("HOMENAS", 41200, true)).toBe("Scanning HOMENAS… 41,200 items");
  expect(scanLine("Samsung T7", 0, false)).toBe("Scanning Samsung T7… 0 items");
});

test("rowDescription", () => {
  const row = (n: number, changed: number, remove: number, conflicts: number, leftOut = false) =>
    rowDescription({ ...fixtureCompare.rows[0], new: n, changed, remove, conflicts, leftOut }, false);
  expect(row(1102, 12, 2, 0)).toBe("1,102 new, 12 changed, 2 to remove");
  expect(row(0, 0, 0, 0)).toBe("No changes");
  expect(row(1, 0, 0, 0, true)).toBe("Left out this time");
  expect(row(0, 0, 0, 1)).toBe("1 conflict");
  expect(row(0, 0, 0, 1200)).toBe("1,200 conflicts");
  expect(rowDescription({ ...fixtureCompare.rows[0], leftOut: true }, true)).toBe("Always left out");
  expect(rowDescription({ ...fixtureCompare.rows[0], leftOut: false }, true)).not.toBe(
    "Always left out",
  );
});

test.each([
  [{ type: "empty" }, "Type a name."],
  [{ type: "isPath" }, "Use a name, not a path, such as node_modules."],
  [{ type: "everythingWildcard" }, "That would leave out everything."],
  [{ type: "badCharacter" }, 'Names can\'t contain < > : " | ?'],
  [{ type: "tooLong" }, "That name is too long."],
  [{ type: "duplicate" }, "That name is already in the list."],
  [{ type: "couldNotSave", detail: "Disk full." }, "Couldn't save the setting: Disk full."],
] as const)("settingsErrorText %j", (error, text) => {
  expect(settingsErrorText(error)).toBe(text);
});

const sides = { left: "Samsung T7", right: "HOMENAS" };
const item = (more: Partial<ItemRowView> = {}): ItemRowView => ({
  path: "a.txt",
  key: "a.txt",
  kind: "file",
  category: "same",
  action: { type: "nothing" },
  note: null,
  resolution: null,
  included: true,
  left: null,
  right: null,
  ...more,
});

test.each([
  ["left out", item({ included: false, action: { type: "copy", to: "right" }, category: "new" }), "Left out"],
  ["copy", item({ action: { type: "copy", to: "right" }, category: "new" }), "Copy to HOMENAS"],
  ["replace", item({ action: { type: "replace", on: "left" }, category: "changed" }), "Replace on Samsung T7"],
  ["remove", item({ action: { type: "remove", from: "right" }, category: "remove" }), "Remove from HOMENAS"],
  ["rename", item({ action: { type: "renameCase", on: "right" }, category: "changed" }), "Rename on HOMENAS"],
  ["keep both", item({ action: { type: "keepBoth" }, category: "conflict" }), "Keep both"],
  ["resolved to the left", item({ category: "conflict", resolution: "keepLeft" }), "Conflict, keep Samsung T7's"],
  ["resolved to the right", item({ category: "conflict", resolution: "keepRight" }), "Conflict, keep HOMENAS's"],
  ["conflict", item({ category: "conflict" }), "Conflict"],
  // Keeping both of a changed-and-deleted conflict does nothing.
  ["keep both of one file", item({ category: "conflict", resolution: "keepBoth" }), "Conflict"],
  ["newer on right", item({ category: "leftAlone", note: { type: "newerOnRight" } }), "Newer on HOMENAS"],
  ["deleted on right", item({ included: false, category: "deletedOnRight", note: { type: "deletedOnRight" } }), "Deleted on HOMENAS"],
  ["link", item({ category: "skipped", note: { type: "blocked", reason: { type: "link" } } }), "Skipped: link"],
  ["name clash", item({ category: "skipped", note: { type: "blocked", reason: { type: "nameClash" } } }), "Skipped: name differs only in case"],
  ["unreadable", item({ category: "skipped", note: { type: "blocked", reason: { type: "unreadable", detail: "x" } } }), "Skipped: can't be read"],
  ["same", item(), "Same"],
  ["anything else", item({ category: "leftAlone" }), "Left alone"],
])("actionLabel: %s", (_, row, label) => {
  expect(actionLabel(row, sides)).toBe(label);
});
