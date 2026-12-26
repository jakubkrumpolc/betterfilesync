// DEV only: main.tsx loads this by dynamic import behind import.meta.env.DEV,
// so none of it (nor the fixtures) reaches the production bundle.
import type { Api } from "../api";
import type { HealthView } from "../bindings/HealthView";
import type { AppState } from "../state";
import { RELEASES } from "../lib/releases";
import { initialState } from "../state";
import { demoItems } from "./demoItems";
import { demoFolders, demoLog, demoSpeed, setThrough } from "./demoTransfer";
import {
  fixtureAssetRows,
  fixtureCompare,
  fixtureDevices,
  fixtureHealth,
  fixtureHistory,
  fixtureLeftStatus,
  fixtureLook,
  fixtureMixedAssetRows,
  fixtureMixedRows,
  fixtureProgress,
  fixtureQueue,
  fixtureRecent,
  fixtureReport,
  fixtureRightStatus,
  fixtureRows,
  fixtureSchedules,
  fixtureSettings,
  homenas,
  samsung,
} from "./fixtures";

const none = async () => () => {};
const selection = { review: fixtureCompare.review, rows: [], recentProblem: null };
/** So that ticks in the demo's file list are seen to work. */
const leftOut = new Set<string>();

const unknownHealth: HealthView = {
  level: "unknown",
  model: null,
  celsius: null,
  usedPercent: null,
  sparePercent: null,
  bytesWritten: null,
  hoursOn: null,
  mediaErrors: null,
};
const startsWith = (...names: string[]) =>
  names.some((n) => new URLSearchParams(window.location.search).get("demo")?.startsWith(n));

/** A fake Api that answers from the fixtures. Events never fire. */
export const demoApi: Api = {
  appVersion: async () => "0.5.0",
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
  ejectDrive: async () => ({ type: "removed" }),
  // Only the PC's own drive tells much, as with real ones.
  driveHealth: async (root) =>
    root === "C:\\" ? fixtureHealth : { ...unknownHealth, level: "healthy" },
  testSpeed: (root) =>
    new Promise((resolve) => {
      const [write, read] = root === "C:\\" ? [3.1e9, 4.8e9] : [480e6, 520e6];
      setTimeout(() => resolve({ type: "done", write, read, smallFiles: 1240 }), 1500);
    }),
  stopSpeedTest: async () => {},
  measureSpeed: async () => null,
  queueList: async () =>
    startsWith("queueOld")
      ? fixtureQueue.map((q) => ({ ...q, outdated: q.id === "q2" }))
      : startsWith("queue")
        ? fixtureQueue
        : [],
  queueAdd: async () => ({ type: "added", queue: fixtureQueue }),
  queueRemove: async (id) => fixtureQueue.filter((q) => q.id !== id),
  queueTake: async () => fixtureCompare,
  queuePutBack: async () => fixtureQueue,
  scheduleList: async () =>
    startsWith("queue", "schedules") && !startsWith("schedulesDamaged") ? fixtureSchedules : [],
  schedulesProblem: async () => (startsWith("schedulesDamaged") ? "damaged" : null),
  scheduleAdd: async () => ({ type: "saved", list: fixtureSchedules }),
  scheduleSetWhen: async () => ({ type: "saved", list: fixtureSchedules }),
  scheduleSetOn: async (id, on) => ({
    type: "saved",
    list: fixtureSchedules.map((s) => (s.id === id ? { ...s, on, nextMs: on ? s.nextMs : null } : s)),
  }),
  scheduleRemove: async (id) => ({
    type: "saved",
    list: fixtureSchedules.filter((s) => s.id !== id),
  }),
  schedulesSeen: async () => {},
  scheduleStart: async () => ({ type: "ended", end: { type: "nothingToDo", conflicts: 0, unread: 0 } }),
  takeDue: async () => [],
  onScheduleDue: none,
  closeIfUnseen: async () => false,
  historyList: async () => fixtureHistory,
  historyFolders: async () => ({ left: "E:\\Projects\\Website", right: null }),
  historyLog: async (_, query) => {
    setThrough(1);
    return demoLog(query);
  },
  openHistoryLog: async () => {},
  openHistoryRestoreFolder: async () => {},
  recentList: async () => fixtureRecent,
  recentRemove: async (id) => ({ list: fixtureRecent.filter((r) => r.id !== id), problem: null }),
  settingsGet: async () =>
    startsWith("settingsDamaged")
      ? { ...fixtureSettings, alwaysLeaveOut: [], problem: "damaged" }
      : fixtureSettings,
  settingsAdd: async () => ({ type: "saved", settings: fixtureSettings }),
  settingsRemove: async () => ({ type: "saved", settings: fixtureSettings }),
  settingsAcceptProblem: async () => ({ type: "saved", settings: fixtureSettings }),
  settingsSetTheme: async (theme) => ({
    type: "saved",
    settings: { ...fixtureSettings, theme },
  }),
  settingsSetCheckCopies: async (checkCopies) => ({
    type: "saved",
    settings: { ...fixtureSettings, checkCopies },
  }),
  settingsSetKeepScreenOn: async (keepScreenOn) => ({
    type: "saved",
    settings: { ...fixtureSettings, keepScreenOn },
  }),
  settingsSetMeasureSpeed: async (measureSpeed) => ({
    type: "saved",
    settings: { ...fixtureSettings, measureSpeed },
  }),
  settingsSetFindMoves: async (findMoves) => ({
    type: "saved",
    settings: { ...fixtureSettings, findMoves },
  }),
  settingsSetCheckUpdates: async (checkUpdates) => ({
    type: "saved",
    settings: { ...fixtureSettings, checkUpdates },
  }),
  updateCheck: async (asked) =>
    asked || new URLSearchParams(window.location.search).has("update")
      ? { type: "available", update: { version: "0.6.0", notes: RELEASES[0].added } }
      : { type: "notNow" },
  updateInstall: () => new Promise(() => {}),
  onUpdateProgress: none,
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
    case "settingsDamaged":
      return { ...demoState("start"), settingsOpen: true };
    case "history":
      return { ...demoState("start"), view: { name: "history" } };
    case "drives":
    case "schedules":
      return { ...demoState("start"), view: { name: screen } };
    case "schedulesDamaged":
      return demoState("schedules");
    case "queue":
    case "queueOld":
      return demoState("start");
    case "queueDone":
      return {
        ...demoState("start"),
        view: {
          name: "queueDone",
          left: 1,
          stopped: false,
          results: [
            {
              sides: fixtureCompare.sides,
              mode: "mirror",
              text: "Done. 1,185 files copied, 6 removed (restorable for 30 days).",
              problem: false,
              kept: false,
            },
            {
              sides: { left: fixtureQueue[1].left, right: fixtureQueue[1].right },
              mode: "update",
              text: "Didn't run. The folder on Samsung T7 can't be reached.",
              problem: true,
              kept: true,
            },
          ],
        },
      };
    case "measuring": {
      const { review } = fixtureCompare;
      return {
        ...demoState("compare"),
        measuring: true,
        compare: { ...fixtureCompare, review: { ...review, estimate: null } },
      };
    }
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
    case "moved": {
      // The compare after a folder was renamed.
      const { review } = fixtureCompare;
      const totals = { ...review.totals, moved: { files: 240, bytes: 80e9 } };
      const [first, ...rest] = fixtureRows;
      return {
        ...demoState("compare"),
        compare: {
          ...fixtureCompare,
          review: { ...review, totals },
          recentProblem: "Access is denied. (os error 5)",
        },
        rowsByParent: { "": [{ ...first, moved: 240 }, ...rest] },
      };
    }
    case "overwrite": {
      // The compare without old versions.
      return {
        ...demoState("compare"),
        compare: { ...fixtureCompare, options: { keepOld: false, checkCopies: true } },
      };
    }
    case "files":
      return {
        ...demoState("compare"),
        view: { name: "files", categories: ["new"], title: "New files" },
      };
    case "syncingQueue":
      return { ...demoState("syncing"), job: { kind: "queue", at: 2, total: 3 } };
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
