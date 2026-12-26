import { vi } from "vitest";
import type { Api, DropEvent } from "../api";
import type { ProgressView } from "../bindings/ProgressView";
import type { ScanProgressView } from "../bindings/ScanProgressView";
import type { UpdateProgress } from "../bindings/UpdateProgress";
import {
  fixtureCompare,
  fixtureDevices,
  fixtureHealth,
  fixtureHistory,
  fixtureLeftStatus,
  fixtureLook,
  fixtureQueue,
  fixtureRecent,
  fixtureRows,
  fixtureSchedules,
  fixtureSettings,
} from "../demo/fixtures";

type Emitters = {
  compareProgress(p: ScanProgressView): void;
  syncProgress(p: ProgressView): void;
  updateProgress(p: UpdateProgress): void;
  drivesChanged(): void;
  scheduleDue(): void;
  focus(): void;
  dragDrop(e: DropEvent): void;
  /** Runs the close handlers; true when the window may close. */
  closeRequested(): boolean;
};

/** A listener list behind one `onX` method. */
function channel<T>() {
  const listeners = new Set<(v: T) => void>();
  return {
    on: vi.fn(async (cb: (v: T) => void) => {
      listeners.add(cb);
      return () => void listeners.delete(cb);
    }),
    send: (v: T) => listeners.forEach((cb) => cb(v)),
  };
}

const selection = { review: fixtureCompare.review, rows: [], recentProblem: null };
const report = {
  end: { type: "completed" as const },
  counts: {
    copied: 1148,
    replaced: 37,
    removed: 6,
    removedFolders: 0,
    renamed: 0,
    moved: 0,
    createdFolders: 0,
    skipped: 0,
  },
  problems: [],
  bytesCopied: 31_600_000_000,
  seconds: 754,
  activeSeconds: 754,
  hasLog: true,
  restoreSides: [],
  checked: 0,
  keptAnyway: 0,
  externalSides: [],
  stateError: null,
};

/** Every method is a `vi.fn` with a fixture-based default. */
export function makeFakeApi(overrides: Partial<Api> = {}): Api & { emit: Emitters } {
  const compareProgress = channel<ScanProgressView>();
  const syncProgress = channel<ProgressView>();
  const updateProgress = channel<UpdateProgress>();
  const drivesChanged = channel<void>();
  const focus = channel<void>();
  const scheduleDue = channel<void>();
  const dragDrop = channel<DropEvent>();
  const closeHandlers = new Set<() => boolean>();
  const done = () => Promise.resolve();
  const saved = { type: "saved" as const, list: fixtureSchedules };

  const api: Api = {
    appVersion: vi.fn(async () => "0.5.0"),
    windowLook: vi.fn(async () => fixtureLook),
    listDevices: vi.fn(async () => fixtureDevices),
    inspectFolder: vi.fn(async () => fixtureLeftStatus),
    startCompare: vi.fn(async () => ({ type: "compared" as const, view: fixtureCompare })),
    cancelCompare: vi.fn(done),
    folderRows: vi.fn(async () => fixtureRows),
    setLeftOut: vi.fn(async () => selection),
    setLooseFiles: vi.fn(async () => selection),
    setOptedIn: vi.fn(async () => selection),
    setResolution: vi.fn(async () => selection),
    queryItems: vi.fn(async () => ({ rows: [], total: 0, found: 0 })),
    startSync: vi.fn(async () => ({ type: "done" as const, report })),
    pauseSync: vi.fn(done),
    resumeSync: vi.fn(done),
    cancelSync: vi.fn(done),
    retrySyncNow: vi.fn(done),
    syncFolders: vi.fn(async () => ({ rows: [], total: 0 })),
    syncLog: vi.fn(async () => ({ offset: 0, rows: [], total: 0, problems: 0, notDone: 0 })),
    syncSpeed: vi.fn(async () => ({ bucketSeconds: 1, bytes: [] })),
    openLog: vi.fn(done),
    openRestoreFolder: vi.fn(done),
    ejectDrive: vi.fn(async () => ({ type: "removed" as const })),
    driveHealth: vi.fn(async () => fixtureHealth),
    testSpeed: vi.fn(async () => ({
      type: "done" as const,
      write: 480e6,
      read: 520e6,
      smallFiles: 1240,
    })),
    stopSpeedTest: vi.fn(done),
    measureSpeed: vi.fn(async () => null),
    queueList: vi.fn(async () => []),
    queueAdd: vi.fn(async () => ({ type: "added" as const, queue: fixtureQueue })),
    queueRemove: vi.fn(async (id: string) => fixtureQueue.filter((q) => q.id !== id)),
    queueTake: vi.fn(async () => fixtureCompare),
    queuePutBack: vi.fn(async () => fixtureQueue),
    scheduleList: vi.fn(async () => []),
    schedulesProblem: vi.fn(async () => null),
    scheduleAdd: vi.fn(async () => saved),
    scheduleSetWhen: vi.fn(async () => saved),
    scheduleSetOn: vi.fn(async () => saved),
    scheduleRemove: vi.fn(async () => saved),
    schedulesSeen: vi.fn(done),
    scheduleStart: vi.fn(async () => ({ type: "ready" as const, view: fixtureCompare })),
    takeDue: vi.fn(async () => []),
    closeIfUnseen: vi.fn(async () => false),
    onScheduleDue: vi.fn((cb) => scheduleDue.on(() => cb())),
    historyList: vi.fn(async () => fixtureHistory),
    historyFolders: vi.fn(async () => ({ left: "E:\\Left", right: "F:\\Right" })),
    historyLog: vi.fn(async () => ({ offset: 0, rows: [], total: 0, problems: 0, notDone: 0 })),
    openHistoryLog: vi.fn(done),
    openHistoryRestoreFolder: vi.fn(done),
    recentList: vi.fn(async () => fixtureRecent),
    recentRemove: vi.fn(async (id: string) => ({
      list: fixtureRecent.filter((r) => r.id !== id),
      problem: null,
    })),
    settingsGet: vi.fn(async () => fixtureSettings),
    settingsAdd: vi.fn(async () => ({ type: "saved" as const, settings: fixtureSettings })),
    settingsRemove: vi.fn(async () => ({ type: "saved" as const, settings: fixtureSettings })),
    settingsAcceptProblem: vi.fn(async () => ({
      type: "saved" as const,
      settings: fixtureSettings,
    })),
    settingsSetTheme: vi.fn(async (theme) => ({
      type: "saved" as const,
      settings: { ...fixtureSettings, theme },
    })),
    settingsSetCheckCopies: vi.fn(async (checkCopies) => ({
      type: "saved" as const,
      settings: { ...fixtureSettings, checkCopies },
    })),
    settingsSetKeepScreenOn: vi.fn(async (keepScreenOn) => ({
      type: "saved" as const,
      settings: { ...fixtureSettings, keepScreenOn },
    })),
    settingsSetMeasureSpeed: vi.fn(async (measureSpeed) => ({
      type: "saved" as const,
      settings: { ...fixtureSettings, measureSpeed },
    })),
    settingsSetFindMoves: vi.fn(async (findMoves) => ({
      type: "saved" as const,
      settings: { ...fixtureSettings, findMoves },
    })),
    settingsSetCheckUpdates: vi.fn(async (checkUpdates) => ({
      type: "saved" as const,
      settings: { ...fixtureSettings, checkUpdates },
    })),
    updateCheck: vi.fn(async () => ({ type: "notNow" as const })),
    updateInstall: vi.fn(async () => null),
    onUpdateProgress: updateProgress.on,
    onCompareProgress: compareProgress.on,
    onSyncProgress: syncProgress.on,
    onDrivesChanged: vi.fn((cb) => drivesChanged.on(() => cb())),
    onFocus: vi.fn((cb) => focus.on(() => cb())),
    onDragDrop: dragDrop.on,
    onCloseRequested: vi.fn(async (cb) => {
      closeHandlers.add(cb);
      return () => void closeHandlers.delete(cb);
    }),
    pickFolder: vi.fn(async () => null),
    notify: vi.fn(done),
    showWindow: vi.fn(done),
    closeWindow: vi.fn(done),
  };
  const emit: Emitters = {
    compareProgress: compareProgress.send,
    syncProgress: syncProgress.send,
    updateProgress: updateProgress.send,
    drivesChanged: () => drivesChanged.send(undefined),
    scheduleDue: () => scheduleDue.send(undefined),
    focus: () => focus.send(undefined),
    dragDrop: dragDrop.send,
    closeRequested: () => {
      let allowed = true;
      for (const cb of closeHandlers) allowed = cb() && allowed;
      return allowed;
    },
  };
  return Object.assign(api, overrides, { emit });
}
