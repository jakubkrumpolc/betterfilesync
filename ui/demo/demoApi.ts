// DEV only: main.tsx loads this by dynamic import behind import.meta.env.DEV,
// so none of it (nor the fixtures) reaches the production bundle.
import type { Api } from "../api";
import type { AppState } from "../state";
import { initialState } from "../state";
import { demoItems } from "./demoItems";
import { demoFolders, demoLog, demoSpeed, setThrough } from "./demoTransfer";
import {
  fixtureAssetRows,
  fixtureCompare,
  fixtureDevices,
  fixtureLeftStatus,
  fixtureLook,
  fixtureMixedAssetRows,
  fixtureMixedRows,
  fixtureProgress,
  fixtureRecent,
  fixtureReport,
  fixtureRightStatus,
  fixtureRows,
  fixtureSettings,
  homenas,
  samsung,
} from "./fixtures";

const none = async () => () => {};
const selection = { review: fixtureCompare.review, rows: [] };
/** So that ticks in the demo's file list are seen to work. */
const leftOut = new Set<string>();

/** A fake Api that answers from the fixtures. Events never fire. */
export const demoApi: Api = {
  appVersion: async () => "0.2.0",
  // A browser has no Mica, so screenshots need the opaque background.
  windowLook: async () => ({ ...fixtureLook, mica: false }),
  listDevices: async () => fixtureDevices,
  inspectFolder: async (path) => (path.startsWith("\\\\") ? fixtureRightStatus : fixtureLeftStatus),
  startCompare: async () => ({ type: "compared", view: fixtureCompare }),
  cancelCompare: async () => {},
  folderRows: async (parent) => (parent === "assets" ? fixtureAssetRows : []),
  setLeftOut: async (key, out) => {
    if (out) leftOut.add(key);
    else leftOut.delete(key);
    return selection;
  },
  setLooseFiles: async () => selection,
  setOptedIn: async () => selection,
  setResolution: async () => selection,
  queryItems: async (query) => demoItems(query, leftOut),
  startSync: async () => ({ type: "cancelledBeforeStart" }),
  pauseSync: async () => {},
  resumeSync: async () => {},
  cancelSync: async () => {},
  retrySyncNow: async () => {},
  syncFolders: async (expanded, offset, limit) => demoFolders(expanded, offset, limit),
  syncLog: async (query) => demoLog(query),
  syncSpeed: async () => demoSpeed(),
  openLog: async () => {},
  openRestoreFolder: async () => {},
  recentList: async () => fixtureRecent,
  recentRemove: async (id) => fixtureRecent.filter((r) => r.id !== id),
  settingsGet: async () => fixtureSettings,
  settingsAdd: async () => ({ type: "saved", settings: fixtureSettings }),
  settingsRemove: async () => ({ type: "saved", settings: fixtureSettings }),
  settingsSetTheme: async (theme) => ({
    type: "saved",
    settings: { ...fixtureSettings, theme },
  }),
  onCompareProgress: none,
  onSyncProgress: async (cb) => {
    // Three seconds of copying at 112 MB/s, up to the mockup's 8.8 GB.
    let step = 30;
    const timer = setInterval(() => {
      step -= 1;
      const missing = step * 11.2e6;
      const { bytesDone, bytesLeft, seconds, active } = fixtureProgress;
      cb({
        ...fixtureProgress,
        bytesDone: bytesDone - missing,
        bytesLeft: bytesLeft + missing,
        seconds: seconds - step / 10,
        active: active.map((f) => (f.slot === 0 ? { ...f, done: f.done - missing } : f)),
      });
      if (step === 0) clearInterval(timer);
    }, 100);
    return () => clearInterval(timer);
  },
  onDrivesChanged: none,
  onFocus: none,
  onDragDrop: none,
  onCloseRequested: none,
  pickFolder: async () => null,
  notify: async () => {},
  showWindow: async () => {},
  closeWindow: async () => {},
};

/** The state a `?demo=<screen>` URL starts in. */
export function demoState(screen: string): AppState {
  const panels = {
    left: { path: fixtureLeftStatus.path, status: fixtureLeftStatus, memo: samsung, recentId: null, recentSide: null },
    right: { path: fixtureRightStatus.path, status: fixtureRightStatus, memo: homenas, recentId: null, recentSide: null },
  };
  switch (screen) {
    case "start":
      // Mockup A.
      return { ...initialState, panels, mode: "mirror" };
    case "chooser":
      return { ...demoState("start"), chooser: "left" };
    case "settings":
      return { ...demoState("start"), settingsOpen: true };
    case "comparing":
      return {
        ...initialState,
        panels,
        view: { name: "comparing" },
        comparing: { run: 0, sides: fixtureCompare.sides },
        scan: { left: 48210, right: 31995 },
      };
    case "compare":
      return {
        ...initialState,
        panels,
        mode: fixtureCompare.mode,
        view: { name: "compare" },
        compare: fixtureCompare,
        rowsByParent: { "": fixtureRows },
      };
    case "mixed":
      // The compare with a subfolder unticked, and a name saved in Settings.
      return {
        ...demoState("compare"),
        rowsByParent: { "": fixtureMixedRows, assets: fixtureMixedAssetRows },
        expanded: ["", "assets"],
        alwaysLeftOut: ["node_modules"],
      };
    case "files":
      return {
        ...demoState("compare"),
        view: { name: "files", categories: ["new"], title: "New files" },
      };
    case "syncing":
      return { ...demoState("compare"), view: { name: "syncing" } };
    case "done":
      setThrough(1);
      return {
        ...demoState("compare"),
        view: { name: "done" },
        report: {
          ...fixtureReport,
          problems: Array.from({ length: 7 }, (_, i) => ({
            path: `assets\\video\\clip-00${i + 1}.mp4`,
            kind: "inUse" as const,
            detail: "The process cannot access the file.",
          })),
        },
      };
    default:
      return initialState;
  }
}
