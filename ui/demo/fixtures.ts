// Data matching the mockups. Only the demo mode and the tests import this.
import type { CompareView } from "../bindings/CompareView";
import type { DeviceTile } from "../bindings/DeviceTile";
import type { DeviceView } from "../bindings/DeviceView";
import type { FolderRowView } from "../bindings/FolderRowView";
import type { FolderStatus } from "../bindings/FolderStatus";
import type { HistoryView } from "../bindings/HistoryView";
import type { HealthView } from "../bindings/HealthView";
import type { ProgressView } from "../bindings/ProgressView";
import type { QueueView } from "../bindings/QueueView";
import type { RecentView } from "../bindings/RecentView";
import type { ReportView } from "../bindings/ReportView";
import type { ScheduleView } from "../bindings/ScheduleView";
import type { SettingsView } from "../bindings/SettingsView";
import type { WindowLook } from "../bindings/WindowLook";

// Decimal, like fmtBytes, so the screens show the mockups' numbers.
const MB = 1e6;
const GB = 1e9;
const TB = 1e12;
const DAY_MS = 86_400_000;

export const fixtureLook: WindowLook = { mica: true, accentLight: "#005fb8", accentDark: "#60cdff" };

export const samsung: DeviceView = { kind: "external", name: "Samsung T7" };
export const homenas: DeviceView = { kind: "network", name: "HOMENAS" };
export const thisPc: DeviceView = { kind: "internal", name: "This PC" };
export const studioLaptop: DeviceView = { kind: "internal", name: "STUDIO-LAPTOP" };

export const fixtureDevices: DeviceTile[] = [
  { device: thisPc, root: "C:\\", space: { free: 210 * GB, total: 476 * GB }, usedBefore: true },
  { device: samsung, root: "E:\\", space: { free: 412 * GB, total: 1 * TB }, usedBefore: true },
  { device: homenas, root: "\\\\HOMENAS\\Backup", space: null, usedBefore: true },
];

export const fixtureLeftStatus: FolderStatus = {
  type: "ready",
  path: "E:\\Projects\\Website",
  place: "samsung/Website",
  device: samsung,
  space: { free: 412 * GB, total: 1 * TB },
};
export const fixtureRightStatus: FolderStatus = {
  type: "ready",
  path: "\\\\HOMENAS\\Backup\\Website",
  place: "homenas/Website",
  device: homenas,
  space: { free: 2.1 * TB, total: 4 * TB },
};

// Display paths use `\`; keys use `/` (see api.ts).
function row(path: string, counts: Partial<FolderRowView> = {}): FolderRowView {
  return {
    path,
    key: path.replaceAll("\\", "/"),
    looseFiles: false,
    new: 0,
    moved: 0,
    changed: 0,
    remove: 0,
    conflicts: 0,
    newFolders: 0,
    removeFolders: 0,
    transferBytes: 0,
    hasSubfolders: false,
    leftOut: false,
    partlyLeftOut: false,
    ...counts,
  };
}

export const fixtureRows: FolderRowView[] = [
  row("assets", { new: 1102, changed: 12, remove: 2, transferBytes: 16.9 * GB, hasSubfolders: true }),
  row("src", { new: 31, changed: 20, transferBytes: 1.2 * GB, hasSubfolders: true }),
  row("docs", { new: 15, changed: 3, remove: 4, transferBytes: 210 * MB, hasSubfolders: true }),
  row("node_modules", { leftOut: true, transferBytes: 2.3 * GB, hasSubfolders: true }),
  row("", { looseFiles: true, changed: 2, transferBytes: 4 * MB }),
];

/** What "assets" holds, for the demo. */
export const fixtureAssetRows: FolderRowView[] = [
  row("assets\\video", { new: 640, changed: 3, transferBytes: 14.2 * GB }),
  row("assets\\img", { new: 462, changed: 9, remove: 2, transferBytes: 2.7 * GB }),
];

/** The same folder with "img" unticked, and the row it leaves behind. */
export const fixtureMixedAssetRows: FolderRowView[] = [
  fixtureAssetRows[0],
  { ...fixtureAssetRows[1], leftOut: true },
];
export const fixtureMixedRows: FolderRowView[] = [
  row("assets", {
    new: 640,
    changed: 3,
    transferBytes: 14.2 * GB,
    hasSubfolders: true,
    partlyLeftOut: true,
  }),
  ...fixtureRows.slice(1),
];

export const fixtureCompare: CompareView = {
  mode: "mirror",
  options: { keepOld: true, checkCopies: false },
  sides: {
    left: { path: "E:\\Projects\\Website", place: "samsung/Website", device: samsung },
    right: { path: "\\\\HOMENAS\\Backup\\Website", place: "homenas/Website", device: homenas },
  },
  review: {
    totals: {
      new: { files: 1148, bytes: 17.9 * GB },
      moved: { files: 0, bytes: 0 },
      changed: { files: 37, bytes: 410 * MB },
      remove: { files: 6, bytes: 85 * MB },
      same: { files: 8912, bytes: 96 * GB },
      conflicts: 0,
    },
    writeBytes: { left: 0, right: 18.3 * GB },
    writeFiles: { left: 0, right: 1185 },
    old: { left: { files: 0, bytes: 0 }, right: { files: 43, bytes: 480 * MB } },
    needBytes: { left: 0, right: 18.3 * GB },
    removeFiles: { left: 0, right: 6 },
    newFolders: { left: 0, right: 0 },
    removeFolders: { left: 0, right: 0 },
    renameFiles: 0,
    renameFolders: 0,
    differs: true,
    freeBytes: { left: 412 * GB, right: 2.1 * TB },
    warnings: [
      {
        type: "removes",
        side: "right",
        count: 6,
        folders: 0,
        first: ["docs\\old-brief.pdf", "docs\\draft-v1.docx", "assets\\logo-old.svg"],
      },
    ],
    deletedOnRight: 0,
    skipped: [],
    guards: [],
    estimate: { seconds: 171, tested: false },
  },
  measure: false,
  rows: fixtureRows,
  settingsProblem: null,
  recentProblem: null,
  optedInFolders: [],
};

export const fixtureRecent: RecentView[] = [
  {
    id: "r1",
    left: { device: thisPc, place: "thisPc/2026", path: "D:\\Photos\\2026", shortPath: "D:\\Photos\\2026" },
    right: { device: homenas, place: "homenas/Photos", path: "\\\\HOMENAS\\Media\\Photos", shortPath: "Media\\Photos" },
    mode: "mirror",
    options: { keepOld: true, checkCopies: true },
    usedAtMs: Date.now() - 2 * DAY_MS,
  },
  {
    id: "r2",
    left: { device: samsung, place: "samsung/Projects", path: "E:\\Projects", shortPath: "Projects" },
    right: { device: thisPc, place: "thisPc/Projects", path: "C:\\Users\\jan\\Projects", shortPath: "C:\\Users\\\u2026\\Projects" },
    mode: "twoWay",
    options: { keepOld: true, checkCopies: false },
    usedAtMs: Date.now() - 9 * DAY_MS,
  },
  {
    id: "r3",
    left: { device: studioLaptop, place: "studioLaptop/Exports", path: "C:\\Exports", shortPath: "Exports" },
    right: { device: samsung, place: "samsung/Exports", path: "E:\\Exports", shortPath: "Exports" },
    mode: "update",
    options: { keepOld: false, checkCopies: false },
    usedAtMs: Date.now() - 14 * DAY_MS,
  },
];

export const fixtureSettings: SettingsView = {
  alwaysLeaveOut: ["node_modules", "*.bak"],
  // The engine's DEFAULT_EXCLUDES.
  builtIn: [
    "$RECYCLE.BIN",
    "System Volume Information",
    "Thumbs.db",
    ".filesync-restore",
    "*.filesync-tmp",
    "*.ffs_db",
    "*.ffs_tmp",
    "*.ffs_lock",
    "@eaDir",
    "#recycle",
    "#snapshot",
    "@Recycle",
    ".@__thumb",
    ".DS_Store",
    "._*",
  ],
  problem: null,
  theme: "auto",
  checkCopies: false,
  checkUpdates: true,
  keepScreenOn: false,
  findMoves: true,
  measureSpeed: false,
};

/** The mockup's sync, under way. */
export const fixtureProgress: ProgressView = {
  state: { type: "running" },
  bytesDone: 8.8 * GB,
  bytesTotal: 18.3 * GB,
  bytesLeft: 9.5 * GB,
  checkTotal: 0,
  checkDone: 0,
  checkLeft: 0,
  opsDone: 574,
  opsTotal: 1191,
  filesDone: 574,
  filesTotal: 1191,
  problems: 0,
  seconds: 80,
  active: [
    { slot: 0, path: "assets\\video\\intro-4k.mp4", action: "copy", done: 3.1 * GB, size: 4.8 * GB, checking: false },
    { slot: 1, path: "assets\\img\\hero-banner.png", action: "copy", done: 14 * MB, size: 24 * MB, checking: true },
    { slot: 2, path: "assets\\video\\outro.mp4", action: "replace", done: 210 * MB, size: 820 * MB, checking: false },
    { slot: 3, path: "src\\lib\\format.ts", action: "copy", done: 0, size: 6_200, checking: false },
  ],
};

/** The end of the mockup's sync, with a few files that could not be copied. */
export const fixtureReport: ReportView = {
  end: { type: "completed" },
  counts: {
    copied: 1185,
    replaced: 0,
    removed: 6,
    removedFolders: 0,
    renamed: 0,
    moved: 0,
    createdFolders: 0,
    skipped: 0,
  },
  problems: [],
  bytesCopied: 18.3 * GB,
  seconds: 164,
  activeSeconds: 164,
  hasLog: true,
  restoreSides: ["right"],
  checked: 0,
  keptAnyway: 0,
  externalSides: ["left"],
  stateError: null,
};

const past = (id: string, days: number, more: Partial<HistoryView>): HistoryView => ({
  id,
  left: { device: samsung, shortPath: "Projects\\Website" },
  right: { device: homenas, shortPath: "Backup\\Website" },
  mode: "mirror",
  startedMs: Date.now() - days * DAY_MS,
  seconds: 164,
  end: { type: "completed" },
  counts: fixtureReport.counts,
  bytesCopied: 18.3 * GB,
  checked: 0,
  scheduled: false,
  hasLog: true,
  restoreSides: ["right"],
  ...more,
});
const nothing = { ...fixtureReport.counts, copied: 0, removed: 0 };

/** Newest first; the last is from before 0.3.0. */
export const fixtureHistory: HistoryView[] = [
  past("h1", 0.01, { checked: 1185, scheduled: true }),
  past("h2", 1, {
    left: { device: thisPc, shortPath: "Photos\\2026" },
    right: { device: samsung, shortPath: "Photos" },
    mode: "twoWay",
    counts: { ...nothing, moved: 240 },
    bytesCopied: 0,
    restoreSides: [],
  }),
  past("h3", 9, {
    end: { type: "diskFull", side: "right" },
    counts: { ...nothing, copied: 410, skipped: 3 },
    bytesCopied: 6.1 * GB,
  }),
  past("h4", 40, {
    left: { device: { kind: "internal", name: "Drive D:" }, shortPath: "Exports" },
    mode: "update",
    seconds: null,
    bytesCopied: null,
    counts: { ...nothing, copied: 12, skipped: 1 },
    restoreSides: [],
  }),
];

/** An SSD that tells everything about itself. */
export const fixtureHealth: HealthView = {
  level: "healthy",
  model: "Samsung SSD 980 PRO",
  celsius: 41,
  usedPercent: 3,
  sparePercent: 100,
  bytesWritten: 28.4 * TB,
  hoursOn: 5210,
  mediaErrors: 0,
};

export const fixtureQueue: QueueView[] = [
  {
    id: "q1",
    ...fixtureCompare.sides,
    mode: "mirror",
    options: { keepOld: true, checkCopies: false },
    copy: { files: 1185, bytes: 18.3 * GB },
    removeFiles: 6,
    moved: 0,
    outdated: false,
  },
  {
    id: "q2",
    left: { path: "D:\\Photos\\2026", place: "thisPc/2026", device: thisPc },
    right: { path: "E:\\Photos", place: "samsung/Photos", device: samsung },
    mode: "update",
    options: { keepOld: false, checkCopies: true },
    copy: { files: 412, bytes: 6.4 * GB },
    removeFiles: 0,
    moved: 0,
    outdated: false,
  },
];

export const fixtureSchedules: ScheduleView[] = [
  {
    id: "s1",
    left: fixtureRecent[0].left,
    right: fixtureRecent[0].right,
    mode: "mirror",
    checkCopies: true,
    leftOut: 0,
    when: { days: [0, 1, 2, 3, 4, 5, 6], hour: 18, minute: 0 },
    on: true,
    nextMs: Date.now() + 0.2 * DAY_MS,
    due: false,
    last: {
      atMs: Date.now() - 0.8 * DAY_MS,
      end: { type: "done", copied: 48, moved: 0, removed: 2, problems: 0, conflicts: 0, unread: 0 },
      seen: true,
    },
  },
  {
    id: "s2",
    left: fixtureRecent[1].left,
    right: fixtureRecent[1].right,
    mode: "twoWay",
    checkCopies: false,
    leftOut: 2,
    when: { days: [4], hour: 21, minute: 30 },
    on: true,
    nextMs: Date.now() + 3 * DAY_MS,
    due: false,
    last: {
      atMs: Date.now() - 4 * DAY_MS,
      end: { type: "notRun", why: { type: "folderGone", side: "left" } },
      seen: false,
    },
  },
];
