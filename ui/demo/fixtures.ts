// Data matching the mockups. Only the demo mode and the tests import this.
import type { CompareView } from "../bindings/CompareView";
import type { DeviceTile } from "../bindings/DeviceTile";
import type { DeviceView } from "../bindings/DeviceView";
import type { FolderRowView } from "../bindings/FolderRowView";
import type { FolderStatus } from "../bindings/FolderStatus";
import type { RecentView } from "../bindings/RecentView";
import type { SettingsView } from "../bindings/SettingsView";
import type { WindowLook } from "../bindings/WindowLook";

const GB = 1024 ** 3;
const TB = 1024 ** 4;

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
  device: samsung,
  space: { free: 412 * GB, total: 1 * TB },
};
export const fixtureRightStatus: FolderStatus = {
  type: "ready",
  path: "\\\\HOMENAS\\Backup\\Website",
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
    changed: 0,
    remove: 0,
    conflicts: 0,
    transferBytes: 0,
    hasSubfolders: false,
    leftOut: false,
    ...counts,
  };
}

export const fixtureRows: FolderRowView[] = [
  row("assets", { new: 1102, changed: 12, remove: 2, transferBytes: 31 * GB, hasSubfolders: true }),
  row("src", { new: 30, changed: 18, remove: 1, transferBytes: 40 * 1024 ** 2 }),
  row("docs", { new: 16, changed: 5, remove: 3, transferBytes: 120 * 1024 ** 2 }),
  row("node_modules", { leftOut: true, hasSubfolders: true }),
  row("", { looseFiles: true, changed: 2, transferBytes: 2 * 1024 ** 2 }),
];

export const fixtureCompare: CompareView = {
  mode: "mirror",
  sides: {
    left: { path: "E:\\Projects\\Website", device: samsung },
    right: { path: "\\\\HOMENAS\\Backup\\Website", device: homenas },
  },
  review: {
    totals: {
      new: { files: 1148, bytes: 31.2 * GB },
      changed: { files: 37, bytes: 410 * 1024 ** 2 },
      remove: { files: 6, bytes: 85 * 1024 ** 2 },
      same: { files: 8912, bytes: 96 * GB },
      conflicts: 0,
    },
    writeBytes: { left: 0, right: 31.6 * GB },
    removeFiles: { left: 0, right: 6 },
    freeBytes: { left: 412 * GB, right: 2.1 * TB },
    warnings: [],
    deletedOnRight: 0,
    skipped: [],
    guards: [],
  },
  rows: fixtureRows,
};

export const fixtureRecent: RecentView[] = [
  {
    id: "r1",
    left: { device: samsung, path: "E:\\Projects", shortPath: "Projects" },
    right: { device: thisPc, path: "D:\\Projects", shortPath: "Projects" },
    mode: "twoWay",
    usedAtMs: Date.UTC(2026, 11, 8, 10, 0),
  },
  {
    id: "r2",
    left: { device: studioLaptop, path: "C:\\Exports", shortPath: "Exports" },
    right: { device: samsung, path: "E:\\Exports", shortPath: "Exports" },
    mode: "update",
    usedAtMs: Date.UTC(2026, 11, 9, 10, 0),
  },
  {
    id: "r3",
    left: { device: samsung, path: "E:\\Projects\\Website", shortPath: "Website" },
    right: { device: homenas, path: "\\\\HOMENAS\\Backup\\Website", shortPath: "Website" },
    mode: "mirror",
    usedAtMs: Date.UTC(2026, 11, 2, 10, 0),
  },
];

export const fixtureSettings: SettingsView = {
  alwaysLeaveOut: ["node_modules"],
  builtIn: ["Thumbs.db", "desktop.ini", "$RECYCLE.BIN"],
};
