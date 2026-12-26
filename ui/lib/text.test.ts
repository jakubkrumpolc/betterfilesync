import { describe, expect, test } from "vitest";
import type { CompareView } from "../bindings/CompareView";
import type { FolderRowView } from "../bindings/FolderRowView";
import type { HistoryView } from "../bindings/HistoryView";
import type { ItemRowView } from "../bindings/ItemRowView";
import type { Mode } from "../bindings/Mode";
import type { ProblemKind } from "../bindings/ProblemKind";
import type { ProblemView } from "../bindings/ProblemView";
import type { ReportView } from "../bindings/ReportView";
import type { RunStateView } from "../bindings/RunStateView";
import type { ReviewView } from "../bindings/ReviewView";
import type { WarningView } from "../bindings/WarningView";
import { fixtureCompare, fixtureHistory, fixtureReport } from "../demo/fixtures";
import type { PanelState } from "../state";
import {
  actionLabel,
  bottomBarText,
  confirmText,
  doneLine,
  ejectProblem,
  goneText,
  keptAnywayText,
  historySummary,
  logText,
  infoLines,
  isUncPath,
  modeLabel,
  modeSentence,
  panelStatusText,
  problemLines,
  rowDescription,
  scanLine,
  settingsErrorText,
  syncHeading,
  totalsLabels,
  transferSize,
  warningText,
} from "./text";

test("mode sentences", () => {
  expect(modeSentence("mirror")).toBe("The right side becomes an exact copy of the left.");
  expect(modeSentence("update")).toBe(
    "New and newer files are copied to the right. No files are removed.",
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
  [
    "not connected, a drive of this PC",
    panel({ status: gone({ type: "notConnected" }), memo: { kind: "internal", name: "This PC" } }),
    { title: "This drive isn't connected.", hint: null },
  ],
  ["not found", panel({ status: gone({ type: "notFound" }) }), { title: "This folder can't be found.", hint: null }],
  ["not a folder", panel({ status: gone({ type: "notAFolder" }) }), { title: "That's a file, not a folder.", hint: null }],
  [
    "no access, local",
    panel({ status: gone({ type: "noAccess" }) }),
    { title: "FastFileSync isn't allowed to open this folder.", hint: null },
  ],
  [
    "no access, UNC",
    panel({ path: "\\\\NAS\\x", status: gone({ type: "noAccess" }, "\\\\NAS\\x") }),
    { title: "FastFileSync isn't allowed to open this folder.", hint: UNC_HINT },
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
    moved: "Files to move or rename",
    changed: "Changed files to replace",
    remove: "Files to remove",
    same: "Already the same",
    conflicts: null,
  });
  expect(totalsLabels("update")).toEqual(totalsLabels("mirror"));
  expect(totalsLabels("twoWay")).toEqual({
    new: "New files to copy across",
    moved: "Files to move or rename",
    changed: "Changed files to copy across",
    remove: "Files to remove",
    same: "Already the same",
    conflicts: "Conflicts to choose",
  });
});

test("warningText: removes in Mirror and Update names the source", () => {
  const w: WarningView = { type: "removes", side: "right", count: 6, folders: 0, first: FIRST };
  const expected = {
    strong: "6 files will be removed from HOMENAS",
    rest: " because they're no longer on Samsung T7. You can restore them for 30 days.",
    files: "docs\\old-brief.pdf, docs\\draft-v1.docx, assets\\logo-old.svg and 3 more",
  };
  expect(warningText(w, NAMES, "mirror")).toEqual(expected);
  expect(warningText(w, NAMES, "update")).toEqual(expected);
});

test("warningText: removes in Two-way, on either side", () => {
  const w: WarningView = { type: "removes", side: "left", count: 1, folders: 0, first: ["a.txt"] };
  expect(warningText(w, NAMES, "twoWay")).toEqual({
    strong: "1 file will be removed from Samsung T7",
    rest: " because it was removed from HOMENAS since the last sync. You can restore it for 30 days.",
    files: "a.txt",
  });
});

test("warningText: folder removals are named", () => {
  const w: WarningView = { type: "removes", side: "right", count: 6, folders: 2, first: FIRST };
  expect(warningText(w, NAMES, "mirror")).toEqual({
    strong: "6 files and 2 empty folders will be removed from HOMENAS",
    rest: " because they're no longer on Samsung T7. You can restore them for 30 days.",
    files: "docs\\old-brief.pdf, docs\\draft-v1.docx, assets\\logo-old.svg and 5 more",
  });
  expect(warningText({ ...w, count: 0, first: ["a", "a\\b"] }, NAMES, "mirror")).toEqual({
    strong: "2 empty folders will be removed from HOMENAS",
    rest: " because they're no longer on Samsung T7. You can restore them for 30 days.",
    files: "a, a\\b",
  });
  expect(warningText({ ...w, count: 0, folders: 1, first: ["a"] }, NAMES, "mirror").strong).toBe(
    "1 empty folder will be removed from HOMENAS",
  );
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
const none = { left: 0, right: 0 };
/** A review of two folders where nothing will run. */
const IDLE: Partial<ReviewView> = {
  writeBytes: none,
  writeFiles: none,
  removeFiles: none,
  newFolders: none,
  removeFolders: none,
  renameFiles: 0,
  renameFolders: 0,
};
const NOTHING = {
  new: count(0),
  moved: count(0),
  changed: count(0),
  remove: count(0),
  same: count(10),
  conflicts: 0,
};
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
  expect(bar({ ...IDLE, totals: NOTHING, differs: false })).toEqual(same);
  expect(bar({ ...IDLE, totals: NOTHING, differs: false }, "twoWay")).toEqual(same);
});

test("bottomBarText: differences that won't run", () => {
  const nothing = { text: "Nothing to sync.", canSync: false };
  expect(bar({ ...IDLE, totals: NOTHING })).toEqual(nothing);
  expect(bar({ ...IDLE, totals: NOTHING, deletedOnRight: 2 }, "update")).toEqual(nothing);
  expect(bar({ ...IDLE, totals: { ...NOTHING, conflicts: 1 } }, "twoWay")).toEqual(nothing);
});

test("bottomBarText: folder-only changes", () => {
  const folders = (add: number, remove: number, mode?: Mode) =>
    bar(
      {
        ...IDLE,
        totals: NOTHING,
        newFolders: { left: 0, right: add },
        removeFolders: { left: 0, right: remove },
      },
      mode,
    );
  expect(folders(1, 1)).toEqual({
    text: "Will add 1 folder and remove 1 empty folder.",
    canSync: true,
  });
  expect(folders(2, 0).text).toBe("Will add 2 folders.");
  expect(folders(0, 3).text).toBe("Will remove 3 empty folders.");
  expect(folders(1, 2, "twoWay").text).toBe("Will add 1 folder and remove 2 empty folders.");
  expect(
    bar({ ...IDLE, newFolders: { left: 1, right: 2 }, removeFolders: { left: 1, right: 0 } }, "twoWay")
      .text,
  ).toBe("Will add 3 folders and remove 1 empty folder.");
});

test("bottomBarText: case-only renames", () => {
  expect(bar({ ...IDLE, renameFiles: 2 })).toEqual({ text: "Will rename 2 files.", canSync: true });
  expect(bar({ ...IDLE, renameFiles: 1, renameFolders: 1 }).text).toBe(
    "Will rename 1 file and 1 folder.",
  );
  expect(bar({ ...IDLE, renameFolders: 1 }, "twoWay").text).toBe("Will rename 1 folder.");
});

test("bottomBarText: several small things in one sentence", () => {
  expect(
    bar({
      ...IDLE,
      writeFiles: { left: 0, right: 1 },
      newFolders: { left: 0, right: 1 },
      renameFiles: 1,
      removeFiles: { left: 0, right: 3 },
      removeFolders: { left: 0, right: 1 },
    }).text,
  ).toBe(
    "Will copy 1 file to HOMENAS, add 1 folder, rename 1 file and remove 3 files and 1 empty folder from HOMENAS.",
  );
});

const size = (review: Partial<ReviewView> = {}, mode: Mode = "mirror") =>
  transferSize({ ...fixtureCompare, mode, review: { ...fixtureCompare.review, ...review } });

test("transferSize: the size, the files, and the room before and after", () => {
  expect(size({ freeBytes: { left: null, right: 100e9 } })).toEqual({
    heading: "18.3 GB to copy",
    lines: [{ text: "1,185 files to HOMENAS", room: "100 GB free, about 81.7 GB after" }],
  });
  // The copy is too small to show in the free space.
  expect(size().lines[0].room).toBe("2.1 TB free");
});

test("transferSize: free space unknown, or not enough", () => {
  expect(size({ freeBytes: { left: null, right: null } }).lines[0].room).toBeNull();
  expect(size({ freeBytes: { left: null, right: 5e9 } }).lines[0].room).toBe("only 5 GB free");
});

test("transferSize: two-way adds both ways up and gives each its own line", () => {
  const both = {
    writeBytes: { left: 2e9, right: 18e9 },
    writeFiles: { left: 1, right: 1185 },
    freeBytes: { left: 412e9, right: 100e9 },
  };
  // No "after": both folders may be on one drive.
  expect(size(both, "twoWay")).toEqual({
    heading: "20 GB to copy",
    lines: [
      { text: "2 GB to Samsung T7, 1 file", room: "412 GB free" },
      { text: "18 GB to HOMENAS, 1,185 files", room: "100 GB free" },
    ],
  });
});

test("transferSize: nothing to copy, and only empty files", () => {
  const none = { writeBytes: { left: 0, right: 0 }, writeFiles: { left: 0, right: 0 } };
  expect(size(none)).toEqual({ heading: "Nothing to copy", lines: [] });
  expect(size({ ...none, writeFiles: { left: 0, right: 3 } })).toEqual({
    heading: "0 B to copy",
    lines: [{ text: "3 files to HOMENAS", room: "2.1 TB free" }],
  });
});

test("bottomBarText: Compare again comes first when the numbers are out of date", () => {
  expect(bottomBarText(fixtureCompare, true)).toEqual({
    text: "Compare again to see what is left to sync.",
    canSync: false,
  });
});

test("bottomBarText: two-way copies both ways", () => {
  expect(bar({ writeBytes: { left: 2e6, right: 18.3e9 } }, "twoWay")).toEqual({
    text: "Will copy 2 MB to Samsung T7 and 18.3 GB to HOMENAS.",
    canSync: true,
  });
});

test("bottomBarText: a two-way run with nothing to copy only removes", () => {
  expect(bar({ ...IDLE, removeFiles: { left: 2, right: 1 } }, "twoWay")).toEqual({
    text: "Will remove 3 files.",
    canSync: true,
  });
  expect(bar({ ...IDLE, removeFiles: { left: 0, right: 1 } }, "twoWay").text).toBe(
    "Will remove 1 file.",
  );
  // Something to copy as well: the copy sentence.
  expect(
    bar({ writeBytes: { left: 5, right: 0 }, removeFiles: { left: 0, right: 1 } }, "twoWay").text,
  ).toBe("Will copy 5 B to Samsung T7.");
  expect(bar({ writeBytes: { left: 0, right: 5 } }, "twoWay").text).toBe("Will copy 5 B to HOMENAS.");
});

test("bottomBarText: one-way copy, with and without known free space", () => {
  expect(bar()).toEqual({
    text: "Will copy 18.3 GB to HOMENAS, which has 2.1 TB free.",
    canSync: true,
  });
  expect(bar({ freeBytes: { left: null, right: null } }).text).toBe("Will copy 18.3 GB to HOMENAS.");
});

test("bottomBarText: removals only", () => {
  expect(bar({ ...IDLE, removeFiles: { left: 0, right: 1 } })).toEqual({
    text: "Will remove 1 file from HOMENAS.",
    canSync: true,
  });
});

test("bottomBarText: empty files are counted, never as 0 B", () => {
  expect(bar({ ...IDLE, writeFiles: { left: 0, right: 3 } })).toEqual({
    text: "Will copy 3 files to HOMENAS.",
    canSync: true,
  });
  expect(bar({ ...IDLE, writeFiles: { left: 1, right: 0 } }, "twoWay").text).toBe(
    "Will copy 1 file to Samsung T7.",
  );
  expect(bar({ ...IDLE, writeFiles: { left: 1, right: 2 } }, "twoWay").text).toBe(
    "Will copy 1 file to Samsung T7 and 2 files to HOMENAS.",
  );
});

test("confirmText", () => {
  expect(confirmText({ type: "largeRemoval", side: "right", count: 1500, of: 4000 }, NAMES)).toEqual({
    title: "Remove 1,500 files from HOMENAS?",
    body: "That's 38% of the files there. They go to the restore folder and can be restored for 30 days.",
  });
});

test("scanLine", () => {
  expect(scanLine("HOMENAS", undefined, "network")).toBe("Waking HOMENAS…");
  expect(scanLine("Samsung T7", undefined, "external")).toBe("Waiting for Samsung T7…");
  expect(scanLine("This PC", undefined, "internal")).toBe("Starting…");
  expect(scanLine("HOMENAS", 41200, "network")).toBe("Scanning HOMENAS… 41,200 items");
  expect(scanLine("Samsung T7", 0, "external")).toBe("Scanning Samsung T7… 0 items");
});

test("rowDescription", () => {
  const row = (n: number, changed: number, remove: number, conflicts: number, leftOut = false) =>
    rowDescription({ ...fixtureCompare.rows[0], new: n, changed, remove, conflicts, leftOut }, false);
  expect(row(1102, 12, 2, 0)).toBe("1,102 new, 12 changed, 2 to remove");
  expect(rowDescription({ ...fixtureCompare.rows[0], new: 3, moved: 240, changed: 1, remove: 0 }, false)).toBe(
    "3 new, 240 moved, 1 changed",
  );
  expect(row(0, 0, 0, 0)).toBe("No changes");
  expect(row(1, 0, 0, 0, true)).toBe("Left out this time");
  expect(row(0, 0, 0, 1)).toBe("1 conflict");
  expect(row(0, 0, 0, 1200)).toBe("1,200 conflicts");
  expect(rowDescription({ ...fixtureCompare.rows[0], leftOut: true }, true)).toBe("Always left out");
  expect(rowDescription({ ...fixtureCompare.rows[0], leftOut: false }, true)).not.toBe(
    "Always left out",
  );
});

test("rowDescription: partly left out, and folders when no files change", () => {
  const none = { new: 0, changed: 0, remove: 0, conflicts: 0 };
  const row = (more: Partial<FolderRowView>) =>
    rowDescription({ ...fixtureCompare.rows[0], ...none, ...more }, false);
  expect(row({ new: 3, partlyLeftOut: true })).toBe("3 new, some left out");
  expect(row({ partlyLeftOut: true })).toBe("Some left out");
  expect(row({ newFolders: 1 })).toBe("1 new folder");
  expect(row({ newFolders: 2, removeFolders: 1 })).toBe("2 new folders, 1 empty folder to remove");
  expect(row({ changed: 1, newFolders: 2, removeFolders: 1 })).toBe("1 changed");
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
  movedFrom: null,
  category: "same",
  action: { type: "nothing" },
  note: null,
  resolution: null,
  included: true,
  left: null,
  right: null,
  folderLeftOut: false,
  depth: 0,
  parent: null,
  folder: null,
  ...more,
});

test.each([
  ["left out", item({ included: false, action: { type: "copy", to: "right" }, category: "new" }), "Left out"],
  ["copy", item({ action: { type: "copy", to: "right" }, category: "new" }), "Copy to HOMENAS"],
  ["replace", item({ action: { type: "replace", on: "left" }, category: "changed" }), "Replace on Samsung T7"],
  ["remove", item({ action: { type: "remove", from: "right" }, category: "remove" }), "Remove from HOMENAS"],
  ["move", item({ action: { type: "move", on: "right" }, category: "moved", movedFrom: "Old\\a.txt" }), "Move on HOMENAS, from Old\\a.txt"],
  ["the old place of a move", item({ action: { type: "moveAway", on: "right" }, category: "movedAway" }), "Moves to its new place on HOMENAS"],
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
  [
    "a file that makes way for a folder",
    item({ category: "remove", kind: "dir", action: { type: "replace", on: "right" } }),
    `Replace with a folder on ${sides.right}`,
  ],
])("actionLabel: %s", (_, row, label) => {
  expect(actionLabel(row, sides)).toBe(label);
});

const names = { left: "Samsung T7", right: "HOMENAS" };

const report = (
  counts: Partial<ReportView["counts"]> = {},
  end: ReportView["end"] = { type: "completed" },
  problems: ProblemView[] = [],
): ReportView => ({
  end,
  counts: {
    copied: 0,
    replaced: 0,
    removed: 0,
    removedFolders: 0,
    renamed: 0,
    moved: 0,
    createdFolders: 0,
    skipped: 0,
    ...counts,
  },
  problems,
  bytesCopied: 0,
  seconds: 1,
  activeSeconds: 1,
  hasLog: true,
  restoreSides: [],
  checked: 0,
  keptAnyway: 0,
  externalSides: [],
  stateError: null,
});

test("syncHeading for every state", () => {
  const heading = (state: RunStateView, mode: Mode = "mirror") => syncHeading(mode, state, names);
  expect(heading({ type: "connecting" })).toBe("Connecting to HOMENAS…");
  expect(heading({ type: "connecting" }, "twoWay")).toBe("Connecting…");
  expect(heading({ type: "running" })).toBe("Copying to HOMENAS");
  expect(heading({ type: "running" }, "update")).toBe("Copying to HOMENAS");
  expect(heading({ type: "running" }, "twoWay")).toBe("Syncing Samsung T7 and HOMENAS");
  expect(heading({ type: "paused" })).toBe("Paused");
  expect(heading({ type: "waiting", side: "left" })).toBe("Lost connection to Samsung T7");
  expect(heading({ type: "waiting", side: "right" }, "twoWay")).toBe("Lost connection to HOMENAS");
  expect(heading({ type: "finished" })).toBe("Finishing…");
});

test("doneLine", () => {
  const line = (...args: Parameters<typeof report>) => doneLine(report(...args), names);
  expect(line({ copied: 1185, removed: 6 })).toBe(
    "Done. 1,185 files copied, 6 removed (restorable for 30 days).",
  );
  expect(line({ copied: 2, replaced: 1 })).toBe(
    "Done. 2 files copied, 1 replaced (old versions restorable for 30 days).",
  );
  expect(line()).toBe("Done. Nothing needed copying.");
  expect(line({ copied: 410 }, { type: "cancelled" })).toBe(
    "Cancelled. 410 files copied before you stopped.",
  );
  expect(line({}, { type: "cancelled" })).toBe("Cancelled before anything was copied.");
  expect(line({ copied: 410 }, { type: "diskFull", side: "right" })).toBe(
    "Stopped: HOMENAS is full. 410 files copied.",
  );
  expect(line({}, { type: "diskFull", side: "left" })).toBe("Stopped: Samsung T7 is full.");
  expect(line({ copied: 1 })).toBe("Done. 1 file copied.");
});

test("doneLine: the first part carries the noun", () => {
  const line = (counts: Partial<ReportView["counts"]>) => doneLine(report(counts), names);
  expect(line({ removed: 6, removedFolders: 1 })).toBe(
    "Done. 6 files removed (restorable for 30 days), 1 empty folder removed.",
  );
  expect(line({ replaced: 1, renamed: 2 })).toBe(
    "Done. 1 file replaced (old versions restorable for 30 days), 2 items renamed.",
  );
  expect(line({ copied: 3, replaced: 2, renamed: 1, removed: 1 })).toBe(
    "Done. 3 files copied, 2 replaced, 1 removed (restorable for 30 days), 1 item renamed.",
  );
  expect(line({ removedFolders: 2 })).toBe("Done. 2 empty folders removed.");
});

test("doneLine does not say nothing needed copying when files were skipped", () => {
  const skipped = [{ path: "a.txt", kind: "inUse" as const, detail: "in use" }];
  expect(doneLine(report({ skipped: 1 }, { type: "completed" }, skipped), names)).toBe(
    "Done. Nothing was copied.",
  );
});

test("problemLines groups by kind, in plan order", () => {
  const problem = (path: string, kind: ProblemKind): ProblemView => ({
    path,
    kind,
    detail: `${path}: ${kind}`,
  });
  const inUse = [problem("a", "inUse"), problem("sub\\b", "inUse"), problem("c", "inUse")];
  expect(problemLines(inUse)).toEqual([
    {
      text: "3 files were skipped because another program is using them",
      paths: ["a", "sub\\b", "c"],
      details: ["a: inUse", "sub\\b: inUse", "c: inUse"],
    },
  ]);
  expect(problemLines([problem("x/y", "inUse")])[0]).toMatchObject({
    text: "1 file was skipped because another program is using it",
    paths: ["x\\y"],
  });
  const mixed = [problem("a", "notEmpty"), problem("b", "other"), problem("c", "notEmpty")];
  expect(problemLines(mixed).map((l) => l.paths)).toEqual([["a", "c"], ["b"]]);
});

test("problemLines has a sentence for every kind", () => {
  const texts = (n: number) =>
    (
      [
        "inUse",
        "accessDenied",
        "sourceChanged",
        "verifyFailed",
        "notEmpty",
        "inTheWay",
        "diskFull",
        "other",
      ] as ProblemKind[]
    ).map(
      (kind) =>
        problemLines(
          Array.from({ length: n }, (_, i) => ({ path: `${i}`, kind, detail: "" })),
        )[0].text,
    );
  expect(texts(2)).toEqual([
    "2 files were skipped because another program is using them",
    "2 files were skipped because access was denied",
    "2 files were skipped because they changed after the comparison. Compare again to include them.",
    "2 files were skipped because the copy didn't match the original",
    "2 folders weren't removed because they still hold files",
    "2 items were skipped because something with the same name is in the way",
    "2 files were skipped because the disk is full",
    "2 files were skipped because of an error",
  ]);
  expect(texts(1)).toEqual([
    "1 file was skipped because another program is using it",
    "1 file was skipped because access was denied",
    "1 file was skipped because it changed after the comparison. Compare again to include it.",
    "1 file was skipped because the copy didn't match the original",
    "1 folder wasn't removed because it still holds files",
    "1 item was skipped because something with the same name is in the way",
    "1 file was skipped because the disk is full",
    "1 file was skipped because of an error",
  ]);
});

test("a move is no copy, before, during and after", () => {
  const moved = { files: 240, bytes: 80e9 };
  const totals = { ...NOTHING, moved };
  expect(bar({ ...IDLE, totals })).toEqual({ text: "Will move 240 files.", canSync: true });
  const size = (review: Partial<ReviewView>) =>
    transferSize({ ...fixtureCompare, review: { ...fixtureCompare.review, ...review } });
  const line = { text: "240 files (80 GB) will only be moved", room: null };
  expect(size({ ...IDLE, totals })).toEqual({ heading: "Nothing to copy", lines: [line] });
  expect(size({ totals }).lines.at(-1)).toEqual(line);
  expect(syncHeading("mirror", { type: "running" }, names, false)).toBe("Updating HOMENAS");
  expect(doneLine(report({ moved: 240, createdFolders: 1, removed: 2 }), names)).toBe(
    "Done. 240 files moved, 2 removed (restorable for 30 days).",
  );
  const row = {
    path: "New\\a.jpg",
    movedFrom: "Old\\a.jpg",
    action: "move" as const,
    to: "right" as const,
    size: 9,
    result: { type: "done" as const },
  };
  expect(logText(row, names)).toBe("Moved on HOMENAS, from Old\\a.jpg");
  expect(logText({ ...row, result: { type: "notDone" } }, names)).toBe("Not moved");
});

test("doneLine: a sync of folders only says what it did", () => {
  const line = (counts: Partial<ReportView["counts"]>) => doneLine(report(counts), names);
  expect(line({ createdFolders: 2 })).toBe("Done. 2 new folders created.");
  expect(line({ createdFolders: 1, removedFolders: 1 })).toBe(
    "Done. 1 empty folder removed, 1 new folder created.",
  );
  // The folders of copied files go without saying.
  expect(line({ copied: 5, createdFolders: 2 })).toBe("Done. 5 files copied.");
});

test("doneLine of a past transfer promises no old versions", () => {
  const line = (...args: Parameters<typeof report>) => doneLine(report(...args), names, { past: true });
  expect(line({ copied: 1, replaced: 2 })).toBe("Done. 1 file copied, 2 replaced.");
  expect(line({ removed: 2 })).toBe("Done. 2 files removed.");
  expect(line({ copied: 3 }, { type: "cancelled" })).toBe("Cancelled. 3 files copied.");
});

test("historySummary", () => {
  const [first] = fixtureHistory;
  const sum = (counts: Partial<ReportView["counts"]>, more: Partial<HistoryView> = {}) => {
    const { did, problem } = historySummary({ ...first, counts: report(counts).counts, ...more });
    return [did, problem];
  };
  expect(sum({ copied: 1185, removed: 6 })).toEqual(["18.3 GB, 1,185 files", null]);
  expect(sum({ copied: 1, skipped: 1 }, { bytesCopied: null })).toEqual(["1 file", "1 problem"]);
  expect(sum({ copied: 3, moved: 1240 })).toEqual(["18.3 GB, 3 files, 1,240 moved", null]);
  expect(sum({ moved: 2, removed: 1 })).toEqual(["2 files moved", null]);
  expect(sum({ removed: 1 })).toEqual(["1 file removed", null]);
  expect(sum({ renamed: 1 })).toEqual(["1 item renamed", null]);
  expect(sum({ createdFolders: 1 })).toEqual(["Only folders", null]);
  expect(sum({}, { end: { type: "cancelled" } })).toEqual(["Nothing copied", "Cancelled"]);
  expect(sum({ copied: 1 }, { end: { type: "diskFull", side: "right" }, bytesCopied: 5 })).toEqual([
    "5 B, 1 file",
    "HOMENAS was full",
  ]);
});

test("ejectProblem has a sentence for every answer but the good one", () => {
  expect(ejectProblem({ type: "removed" }, "T7")).toBeNull();
  const texts = (["inUse", "notRemovable", "gone"] as const).map((type) =>
    ejectProblem({ type }, "T7"),
  );
  expect(texts).toEqual([
    "Another program is still using T7. Close what is open on it, then try again.",
    "Windows can't remove T7 safely from here. Try the icon in the taskbar.",
    "FastFileSync can't find the folder on T7 any more. It may be unplugged already.",
  ]);
  expect(ejectProblem({ type: "failed", detail: "Error 5" }, "T7")).toBe(
    "Couldn't remove T7: Error 5",
  );
});

describe("without old versions", () => {
  const view: CompareView = {
    ...fixtureCompare,
    options: { keepOld: false, checkCopies: false },
  };
  const none = { files: 0, bytes: 0 };

  test("says how many files are deleted for good", () => {
    expect(goneText(fixtureCompare)).toBeNull();
    expect(goneText(view)).toEqual({
      strong: "43 files on HOMENAS will be deleted for good",
      rest: ": 37 replaced and 6 removed. Old versions aren't kept, so you can't restore them.",
    });
    const review = {
      ...view.review,
      old: { left: { files: 1, bytes: 5 }, right: { files: 2, bytes: 5 } },
      removeFiles: { left: 0, right: 0 },
    };
    expect(goneText({ ...view, review })?.strong).toBe(
      "1 file on Samsung T7 and 2 files on HOMENAS will be deleted for good",
    );
    expect(goneText({ ...view, review: { ...review, old: { left: none, right: none } } })).toBeNull();
  });

  test("the space of old files is free afterwards", () => {
    const review = {
      ...view.review,
      writeBytes: { left: 0, right: 30e9 },
      needBytes: { left: 0, right: 10e9 },
      old: { left: none, right: { files: 9, bytes: 25e9 } },
      freeBytes: { left: 0, right: 20e9 },
    };
    const room = (options: CompareView["options"]) =>
      transferSize({ ...view, options, review }).lines[0].room;
    expect(room(view.options)).toBe("20 GB free, about 15 GB after");
    const tight = { ...review, freeBytes: { left: 0, right: 9e9 } };
    expect(transferSize({ ...view, review: tight }).lines[0].room).toBe("only 9 GB free");
  });

  test("nothing promises that files can be restored", () => {
    const names = { left: "Samsung T7", right: "HOMENAS" };
    const warnings: WarningView[] = [
      { type: "removes", side: "right", count: 6, folders: 0, first: [] },
      { type: "replacesNewer", count: 1, first: [] },
    ];
    const large = { type: "largeRemoval", side: "right", count: 60, of: 100 } as const;
    const report = {
      end: { type: "completed" as const },
      counts: {
        copied: 0,
        replaced: 2,
        moved: 0,
        renamed: 0,
        removed: 3,
        removedFolders: 0,
        createdFolders: 0,
        skipped: 0,
      },
    };
    expect(confirmText(large, names, false)).toEqual({
      title: "Delete 60 files from HOMENAS for good?",
      body: "That's 60% of the files there. You can't restore them afterwards.",
    });
    expect(doneLine(report, names, { keepOld: false })).toBe(
      "Done. 2 files replaced, 3 removed for good.",
    );
    for (const w of warnings) {
      expect(warningText(w, names, "mirror", false).rest).not.toMatch(/restore/);
      expect(warningText(w, names, "mirror").rest).toMatch(/You can restore/);
    }
  });
});

test("old files that were kept after all are not said to be gone", () => {
  const counts = { ...fixtureReport.counts, copied: 0, replaced: 2, removed: 3 };
  const line = doneLine({ ...fixtureReport, counts, keptAnyway: 1 }, NAMES, { keepOld: false });
  expect(line).toBe("Done. 2 files replaced, 3 removed.");
  expect(keptAnywayText(0)).toBeNull();
  expect(keptAnywayText(1)).toMatch(/^1 old file was kept in the restore folder, to be safe: it wasn't there/);
});
