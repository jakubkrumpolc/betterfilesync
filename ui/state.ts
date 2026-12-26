import type { Category } from "./bindings/Category";
import type { CompareOutcome } from "./bindings/CompareOutcome";
import type { CompareView } from "./bindings/CompareView";
import type { DeviceView } from "./bindings/DeviceView";
import type { FolderRowView } from "./bindings/FolderRowView";
import type { FolderStatus } from "./bindings/FolderStatus";
import type { GuardView } from "./bindings/GuardView";
import type { Mode } from "./bindings/Mode";
import type { ProgressView } from "./bindings/ProgressView";
import type { QueueView } from "./bindings/QueueView";
import type { RecentView } from "./bindings/RecentView";
import type { ReportView } from "./bindings/ReportView";
import type { ReviewView } from "./bindings/ReviewView";
import type { ScheduleView } from "./bindings/ScheduleView";
import type { SettingsProblem } from "./bindings/SettingsProblem";
import type { SelectionResult } from "./bindings/SelectionResult";
import type { Side } from "./bindings/Side";
import type { Sides } from "./bindings/Sides";
import type { SideView } from "./bindings/SideView";
import type { SyncOutcome } from "./bindings/SyncOutcome";
import type { TransferOptions } from "./bindings/TransferOptions";
import type { QueueResult } from "./lib/jobs";

export type View =
  | { name: "start" }
  | { name: "history" }
  | { name: "drives" }
  | { name: "schedules" }
  /** `left` is how many are still in the queue, `stopped` that it was told to end. */
  | { name: "queueDone"; results: QueueResult[]; left: number; stopped: boolean }
  | { name: "comparing" }
  | { name: "compare" }
  | { name: "files"; categories: Category[]; title: string }
  | { name: "syncing" }
  | { name: "done" };

export type PanelState = {
  path: string | null;
  status: { type: "empty" } | { type: "checking" } | FolderStatus;
  /** Which folder on which drive was last seen at `path`; another drive can get its letter. */
  place?: string;
  memo: DeviceView | null;
  recentId: string | null;
  /** Which side of the Recent entry this panel came from; a swap takes it along. */
  recentSide: Side | null;
};

/** What the user didn't press Sync for just now. */
export type Job = { kind: "queue"; at: number; total: number } | { kind: "schedule" };

export interface AppState {
  view: View;
  panels: Sides<PanelState>;
  mode: Mode;
  /** For the next compare; `compare.options` are those of the one on screen. */
  options: TransferOptions;
  /** "Compare again" in Recent: compare as soon as both folders are ready. */
  compareWhenReady: boolean;
  compare: CompareView | null;
  /** The latest compare asked for; only its outcome counts. */
  comparing: { run: number; sides: Sides<SideView> } | null;
  /**
   * A sync broke off, or found another drive, so `compare` no longer says
   * what is on the drives. Sync stays off until the next compare.
   */
  outOfDate: boolean;
  /** The removal dialog is open, for the guards in `compare.review`. */
  confirming: boolean;
  /** What is asked there: to sync, or to put it in the queue. */
  confirmingFor: "sync" | "queue";
  /** A speed test for the estimate is running. */
  measuring: boolean;
  rowsByParent: Record<string, FolderRowView[]>;
  /** Display paths of the open folders; "" is the top. */
  expanded: string[];
  /** Selection changes the backend hasn't answered; Sync waits for them. */
  changing: number;
  /** Keys of rows whose name went into Settings during this compare. */
  alwaysLeftOut: string[];
  /**
   * Keys of the deleted folders ticked to be copied back during this compare.
   * Whatever is under one is copied with it.
   */
  optedInFolders: string[];
  /** What the running sync, or the one just done, is part of. */
  job: Job | null;
  /** The running sync's latest progress. */
  progress: ProgressView | null;
  /** A cancel is on its way; the sync hasn't ended yet. */
  stopping: boolean;
  /** The window was asked to close during a sync, and the question is open. */
  closeAsk: boolean;
  /** "Stop and close": the window closes as soon as the sync has ended. */
  closeAfterSync: boolean;
  report: ReportView | null;
  banner: string | null;
  settingsOpen: boolean;
  chooser: Side | null;
  scan: Partial<Record<Side, number>>;
  recent: RecentView[];
  queue: QueueView[];
  schedules: ScheduleView[];
  /** Why schedules are missing. */
  schedulesProblem: SettingsProblem | null;
  /** The compare was opened from the queue, where "Back" puts it again. */
  fromQueue: boolean;
  /** How often each side was given a folder or swapped; a pending drop watches it. */
  picks: Sides<number>;
}

export type Action =
  | { type: "goTo"; view: View }
  | { type: "setBanner"; text: string | null }
  | { type: "openSettings" }
  | { type: "closeSettings" }
  | { type: "openChooser"; side: Side }
  | { type: "closeChooser" }
  | { type: "setPanel"; side: Side; panel: PanelState }
  /** The answer to `inspectFolder(path)`; `path` is the path that was asked about. */
  | { type: "folderChecked"; path: string; status: FolderStatus }
  /** Recent found the drive a panel was waiting for. Not a pick. */
  | { type: "locatePanel"; side: Side; path: string }
  | { type: "swapPanels" }
  | { type: "setMode"; mode: Mode }
  /** `checkCopies` is how the last new pair was checked. */
  | { type: "settingsLoaded"; checkCopies: boolean }
  | { type: "setOptions"; options: Partial<TransferOptions> }
  /** Fills in a Recent entry's folders and how it was synced last time. */
  | { type: "openRecent"; entry: RecentView; compare: boolean }
  | { type: "loadRecent"; recent: RecentView[] }
  /** Without a `pair` it is a schedule's, and the start screen stays as it is. */
  | { type: "compareStarted"; run: number; sides: Sides<SideView>; pair?: Choices }
  | { type: "scanProgress"; side: Side; entries: number }
  | { type: "compared"; run: number; outcome: CompareOutcome }
  | { type: "compareFailed"; run: number }
  // The answers below carry the compare they were asked about.
  | { type: "reviewUpdated"; run: number; result: SelectionResult }
  | { type: "rowsLoaded"; run: number; parent: string; rows: FolderRowView[] }
  | { type: "rowsFailed"; run: number; parent: string }
  | { type: "alwaysLeftOut"; run: number; key: string }
  | { type: "folderOptedIn"; run: number; key: string; optedIn: boolean }
  | { type: "selectionStarted" }
  | { type: "selectionSettled"; run: number; failed: boolean }
  | { type: "expandFolder"; path: string }
  | { type: "collapseFolder"; path: string }
  | { type: "measuring"; run: number }
  | { type: "measured"; run: number; review: ReviewView | null }
  | { type: "loadQueue"; queue: QueueView[] }
  | { type: "loadSchedules"; schedules: ScheduleView[]; problem?: SettingsProblem | null }
  /** The compare on screen is in the queue now. */
  | { type: "queued"; queue: QueueView[] }
  /** Not in the queue, for these `guards`, or for a reason of its own. */
  | { type: "notQueued"; guards: GuardView[] | null; ask: boolean; banner: string | null }
  /** A compare that was made before: to run it, or `toRead` it again. */
  | { type: "opened"; run: number; view: CompareView; toRead: boolean }
  /** The runner has left a compare or a sync behind. */
  | { type: "jobLeft"; view: View; banner: string | null }
  | { type: "askConfirmation"; for: "sync" | "queue" }
  | { type: "closeConfirmation" }
  | { type: "syncStarted"; job?: Job }
  | { type: "syncProgress"; progress: ProgressView }
  | { type: "stopSync" }
  | { type: "stopFailed" }
  | { type: "askClose" }
  | { type: "keepSyncing" }
  | { type: "stopAndClose" }
  | { type: "closeFailed" }
  | { type: "newTransfer" }
  | { type: "syncOutcome"; outcome: SyncOutcome }
  | { type: "syncFailed" };
// Later tasks add their own variants to this union.

/** How two folders are compared and synced. */
type Choices = { mode: Mode; options: TransferOptions };

const emptyPanel: PanelState = {
  path: null,
  status: { type: "empty" },
  memo: null,
  recentId: null,
  recentSide: null,
};

export const initialState: AppState = {
  view: { name: "start" },
  panels: { left: emptyPanel, right: emptyPanel },
  mode: "update",
  options: { keepOld: true, checkCopies: false },
  compareWhenReady: false,
  compare: null,
  comparing: null,
  outOfDate: false,
  confirming: false,
  confirmingFor: "sync",
  measuring: false,
  rowsByParent: {},
  expanded: [""],
  changing: 0,
  alwaysLeftOut: [],
  optedInFolders: [],
  job: null,
  progress: null,
  stopping: false,
  closeAsk: false,
  closeAfterSync: false,
  report: null,
  banner: null,
  settingsOpen: false,
  chooser: null,
  scan: {},
  recent: [],
  queue: [],
  schedules: [],
  schedulesProblem: null,
  fromQueue: false,
  picks: { left: 0, right: 0 },
};

/** What can happen while "Compare again" waits. Anything else is the user's, and ends the wait. */
const WAITS_THROUGH: Action["type"][] = [
  "openRecent",
  "loadRecent",
  "locatePanel",
  "folderChecked",
  "settingsLoaded",
  "setBanner",
  "loadQueue",
  "loadSchedules",
];

export function reducer(s: AppState, a: Action): AppState {
  const next = step(s, a);
  if (!next.compareWhenReady) return next;
  const { left, right } = next.panels;
  const possible = [left, right].every(
    ({ path, status }) => path !== null && (status.type === "checking" || status.type === "ready"),
  );
  return possible && WAITS_THROUGH.includes(a.type) ? next : { ...next, compareWhenReady: false };
}

function step(s: AppState, a: Action): AppState {
  switch (a.type) {
    case "goTo":
      // Whatever asked for this did so before the sync began.
      if (s.view.name === "syncing") return s;
      return { ...s, view: a.view, confirming: false };
    case "setBanner":
      return { ...s, banner: a.text };
    case "openSettings":
      return { ...s, settingsOpen: true };
    case "closeSettings":
      return { ...s, settingsOpen: false };
    case "openChooser":
      return { ...s, chooser: a.side };
    case "closeChooser":
      return { ...s, chooser: null };
    case "setPanel": {
      const before = s.panels[a.side];
      const picks = { ...s.picks, [a.side]: s.picks[a.side] + 1 };
      if (a.panel.path !== before.path) {
        return { ...forNewPair(s), panels: { ...s.panels, [a.side]: seen(a.panel) }, picks };
      }
      const same = { ...a.panel, place: before.place };
      const next = { ...s, panels: { ...s.panels, [a.side]: same }, picks };
      return a.panel.status.type === "ready" ? look(next, a.side, a.panel.status) : next;
    }
    case "folderChecked":
      return applyFolderChecked(s, a.path, a.status);
    case "swapPanels":
      return {
        ...forNewPair(s),
        panels: { left: s.panels.right, right: s.panels.left },
        picks: { left: s.picks.left + 1, right: s.picks.right + 1 },
      };
    case "locatePanel": {
      const panel: PanelState = {
        ...s.panels[a.side],
        path: a.path,
        status: { type: "checking" },
      };
      return { ...s, panels: { ...s.panels, [a.side]: panel } };
    }
    case "setMode":
      return { ...s, mode: a.mode };
    case "settingsLoaded":
      // Whatever was chosen meanwhile stays.
      if (s.options !== initialState.options) return s;
      return { ...s, options: { ...s.options, checkCopies: a.checkCopies } };
    case "setOptions":
      return { ...s, options: { ...s.options, ...a.options } };
    case "openRecent":
      return applyRecent(s, a.entry, a.compare);
    case "loadRecent":
      return { ...s, recent: a.recent };
    case "compareStarted":
      return {
        ...(a.pair ? withPair(s, a.sides, a.pair) : s),
        view: { name: "comparing" },
        comparing: { run: a.run, sides: a.sides },
        outOfDate: false,
        confirming: false,
        measuring: false,
        banner: null,
        compare: null,
        scan: {},
        rowsByParent: {},
        expanded: [""],
        alwaysLeftOut: [],
        optedInFolders: [],
        fromQueue: false,
      };
    case "scanProgress":
      if (s.view.name !== "comparing") return s;
      return { ...s, scan: { ...s.scan, [a.side]: a.entries } };
    case "compared":
      return applyCompared(s, a.run, a.outcome);
    case "compareFailed":
      if (!isAwaited(s, a.run)) return s;
      return { ...s, view: { name: "start" }, banner: "Couldn't start the comparison." };
    case "reviewUpdated":
      return applySelection(s, a.run, a.result);
    case "rowsLoaded":
      // Closed again meanwhile: keeping the rows would only let them go stale.
      if (a.run !== compareRun(s) || !s.expanded.includes(a.parent)) return s;
      return { ...s, rowsByParent: { ...s.rowsByParent, [a.parent]: a.rows } };
    case "rowsFailed":
      if (a.run !== compareRun(s)) return s;
      return { ...collapse(s, a.parent), banner: "Couldn't open that folder." };
    case "alwaysLeftOut":
      if (a.run !== compareRun(s)) return s;
      return { ...s, alwaysLeftOut: [...s.alwaysLeftOut, a.key] };
    case "folderOptedIn": {
      if (a.run !== compareRun(s)) return s;
      const others = s.optedInFolders.filter((key) => key !== a.key);
      return { ...s, optedInFolders: a.optedIn ? [...others, a.key] : others };
    }
    case "selectionStarted":
      return { ...s, changing: s.changing + 1 };
    case "selectionSettled": {
      const next = { ...s, changing: s.changing - 1 };
      if (!a.failed || a.run !== compareRun(s)) return next;
      return { ...next, banner: "Couldn't change the selection." };
    }
    case "expandFolder":
      if (s.expanded.includes(a.path)) return s;
      return { ...s, expanded: [...s.expanded, a.path] };
    case "collapseFolder":
      return collapse(s, a.path);
    case "measuring":
      return a.run === compareRun(s) ? { ...s, measuring: true } : s;
    case "measured": {
      if (a.run !== compareRun(s) || !s.measuring) return s;
      const next = { ...s, measuring: false };
      if (a.review === null || s.compare === null) return next;
      // It was for another selection; the answer to that change has its own.
      const { writeBytes, estimate } = a.review;
      const now = s.compare.review;
      const same =
        writeBytes.left === now.writeBytes.left && writeBytes.right === now.writeBytes.right;
      return same ? { ...next, compare: { ...s.compare, review: { ...now, estimate } } } : next;
    }
    case "loadQueue":
      return { ...s, queue: a.queue };
    case "loadSchedules":
      return {
        ...s,
        schedules: a.schedules,
        schedulesProblem: a.problem === undefined ? s.schedulesProblem : a.problem,
      };
    case "queued":
      return {
        ...s,
        view: { name: "start" },
        compare: null,
        confirming: false,
        measuring: false,
        fromQueue: false,
        banner: null,
        queue: a.queue,
        // Free for the next pair. These folders are taken until it has run.
        panels: { left: emptyPanel, right: emptyPanel },
        options: { ...s.options, keepOld: true },
      };
    case "notQueued": {
      if (s.compare === null) return s;
      const review = { ...s.compare.review, guards: a.guards ?? s.compare.review.guards };
      return {
        ...s,
        compare: { ...s.compare, review },
        confirming: a.ask,
        confirmingFor: "queue",
        banner: a.banner,
      };
    }
    case "opened":
      return {
        ...(a.toRead ? withPair(s, a.view.sides, a.view) : s),
        view: { name: "compare" },
        comparing: { run: a.run, sides: a.view.sides },
        compare: a.view,
        rowsByParent: { "": a.view.rows },
        expanded: [""],
        alwaysLeftOut: [],
        optedInFolders: a.view.optedInFolders,
        fromQueue: a.toRead,
        outOfDate: false,
        confirming: false,
        measuring: false,
        report: null,
        banner: null,
      };
    case "jobLeft":
      return {
        ...endSync(s),
        view: a.view,
        compare: null,
        progress: null,
        job: null,
        banner: a.banner,
        panels: { left: toCheck(s.panels.left), right: toCheck(s.panels.right) },
      };
    case "askConfirmation":
      return { ...s, confirming: true, confirmingFor: a.for };
    case "closeConfirmation":
      return { ...s, confirming: false };
    case "syncStarted":
      return {
        ...s,
        view: { name: "syncing" },
        job: a.job ?? null,
        confirming: false,
        measuring: false,
        banner: null,
        progress: null,
        stopping: false,
        // The question may have been asked during the one before in the queue.
        closeAsk: a.job !== undefined && s.closeAsk,
        closeAfterSync: a.job !== undefined && s.closeAfterSync,
        report: null,
      };
    case "syncProgress":
      // A late event of a sync that has ended is not this screen's.
      if (s.view.name !== "syncing") return s;
      return { ...s, progress: a.progress };
    case "stopSync":
      return { ...s, stopping: true };
    case "stopFailed":
      // The sync goes on, so the window stays too.
      return { ...s, stopping: false, closeAfterSync: false };
    case "askClose":
      return { ...s, closeAsk: true };
    case "keepSyncing":
      return { ...s, closeAsk: false };
    case "stopAndClose":
      return { ...s, closeAsk: false, closeAfterSync: true };
    case "closeFailed":
      return { ...s, closeAfterSync: false };
    case "newTransfer":
      return {
        ...s,
        view: { name: "start" },
        compare: null,
        report: null,
        banner: null,
        panels: { left: toCheck(s.panels.left), right: toCheck(s.panels.right) },
      };
    case "syncOutcome":
      return applySyncOutcome(s, a.outcome);
    case "syncFailed":
      if (s.view.name !== "syncing") return s;
      return {
        ...backToCompare(
          endSync(s),
          "The sync didn't finish. Compare again to see where things stand.",
        ),
        outOfDate: true,
      };
  }
}

/**
 * Not keeping old versions is a choice about two folders. With others, it has
 * to be made again.
 */
function forNewPair(s: AppState): AppState {
  const chosen = [s.panels.left, s.panels.right].every(
    ({ path, recentId }) => path !== null || recentId !== null,
  );
  return chosen ? { ...s, options: { ...s.options, keepOld: true } } : s;
}

/**
 * The start screen holds the folders that are compared, however they came
 * there. So "Back" is about the same pair, and one that can't be reached is
 * never joined with a folder of another.
 */
function withPair(s: AppState, sides: Sides<SideView>, { mode, options }: Choices): AppState {
  if (s.panels.left.path === sides.left.path && s.panels.right.path === sides.right.path) return s;
  const panel = ({ path, place, device }: SideView): PanelState => ({
    ...emptyPanel,
    path,
    place,
    status: { type: "checking" },
    memo: device,
  });
  return {
    ...s,
    panels: { left: panel(sides.left), right: panel(sides.right) },
    picks: { left: s.picks.left + 1, right: s.picks.right + 1 },
    mode,
    options,
  };
}

function applyRecent(s: AppState, entry: RecentView, compare: boolean): AppState {
  const panel = (side: Side): PanelState => {
    const { path, place, device } = entry[side];
    const status: PanelState["status"] =
      path === null
        ? { type: "unreachable", path: "", reason: { type: "notConnected" }, server: null }
        : { type: "checking" };
    return { path, status, place, memo: device, recentId: entry.id, recentSide: side };
  };
  return {
    ...s,
    panels: { left: panel("left"), right: panel("right") },
    picks: { left: s.picks.left + 1, right: s.picks.right + 1 },
    mode: entry.mode,
    options: entry.options ?? { ...s.options, keepOld: true },
    compareWhenReady: compare,
  };
}

/** The question about closing is over once the sync is. */
function endSync(s: AppState): AppState {
  return { ...s, stopping: false, closeAsk: false };
}

/** A panel to look at again: what was in its folder may have changed. */
function toCheck(p: PanelState): PanelState {
  return p.path === null ? p : { ...p, status: { type: "checking" } };
}

/**
 * An inspection can take a minute, so by the time it answers the panel may
 * hold another path, or sit on the other side after a swap. The answer goes
 * to whichever panel still has the path it was asked about, and is dropped
 * when there is none.
 */
function applyFolderChecked(s: AppState, path: string, status: FolderStatus): AppState {
  return (["left", "right"] as const)
    .filter((side) => s.panels[side].path === path)
    .reduce((s, side) => look(s, side, status), s);
}

/** A panel with the place its status tells. */
function seen(p: PanelState): PanelState {
  return p.status.type === "ready" ? { ...p, place: p.status.place } : p;
}

/** Gives a panel the status of its folder. */
function look(s: AppState, side: Side, status: FolderStatus): AppState {
  const before = s.panels[side];
  const memo = status.type === "ready" ? status.device : before.memo;
  const panel = seen({ ...before, status, memo });
  const next = { ...s, panels: { ...s.panels, [side]: panel } };
  if (before.place === undefined || before.place === panel.place) return next;
  // Nothing was chosen that another drive could change.
  if (s.options.keepOld && !s.compareWhenReady) return next;
  return otherDrive(next, side);
}

/**
 * The folder is on another drive than the one the choices were made for. So
 * old versions are kept, and nothing starts, until the user says otherwise.
 */
function otherDrive(s: AppState, side: Side): AppState {
  const overwrote = !s.options.keepOld;
  return {
    ...s,
    options: { ...s.options, keepOld: true },
    compareWhenReady: false,
    banner:
      `The ${side === "left" ? "From" : "To"} folder is on a different drive now.` +
      (overwrote ? " Old versions will be kept unless you choose Overwrite again." : ""),
  };
}

/** Which compare the one on screen is; answers about an earlier one are dropped. */
export function compareRun(s: AppState): number {
  return s.comparing?.run ?? 0;
}

function applySelection(s: AppState, run: number, result: SelectionResult): AppState {
  if (s.compare === null || run !== compareRun(s)) return s;
  const rowsByParent = { ...s.rowsByParent };
  for (const { parent, rows } of result.rows) {
    if (s.expanded.includes(parent)) rowsByParent[parent] = rows;
  }
  // New numbers: an open question was about the old ones.
  // Not every change is saved, so no news is not good news.
  const recentProblem = result.recentProblem ?? s.compare.recentProblem;
  const compare = { ...s.compare, review: result.review, recentProblem };
  return { ...s, compare, rowsByParent, confirming: false };
}

/**
 * Closes a folder and everything under it, and forgets their rows: replies
 * only refresh open folders, so kept rows would show old ticks.
 */
function collapse(s: AppState, path: string): AppState {
  const under = (p: string) => p === path || p.startsWith(`${path}\\`);
  return {
    ...s,
    expanded: s.expanded.filter((p) => !under(p)),
    rowsByParent: Object.fromEntries(Object.entries(s.rowsByParent).filter(([p]) => !under(p))),
  };
}

/** Whether compare number `run` is still the one on screen. */
function isAwaited(s: AppState, run: number): boolean {
  return s.view.name === "comparing" && s.comparing?.run === run;
}

function applyCompared(s: AppState, run: number, outcome: CompareOutcome): AppState {
  if (!isAwaited(s, run)) {
    // The backend keeps whichever compare finished last. An older one that
    // finishes after a newer one was shown has taken its place, so Sync would
    // not do what the screen says.
    const replaced =
      outcome.type === "compared" &&
      s.compare !== null &&
      s.comparing !== null &&
      run < s.comparing.run &&
      (s.view.name === "compare" || s.view.name === "files");
    if (!replaced) return s;
    return {
      ...s,
      view: { name: "start" },
      compare: null,
      confirming: false,
      banner: "An earlier comparison finished late. Compare again.",
    };
  }
  const toStart: AppState = { ...s, view: { name: "start" } };
  switch (outcome.type) {
    case "compared":
      return {
        ...s,
        view: { name: "compare" },
        compare: outcome.view,
        rowsByParent: { "": outcome.view.rows },
        expanded: [""],
      };
    case "cancelled":
      return toStart;
    case "overlap":
      return {
        ...toStart,
        banner:
          "These folders overlap: one is inside the other. Pick two separate folders.",
      };
    case "otherDrive": {
      const panels = { left: toCheck(s.panels.left), right: toCheck(s.panels.right) };
      return otherDrive({ ...toStart, panels }, outcome.side);
    }
    case "unreachable": {
      // The start screen looks at the folder again, and has the plain words
      // for what is wrong. `detail` is the system's.
      const { side } = outcome;
      const { path, device } = s.comparing!.sides[side];
      const panel: PanelState = {
        ...s.panels[side],
        path,
        memo: s.panels[side].memo ?? device,
        status: { type: "checking" },
      };
      return { ...toStart, panels: { ...s.panels, [side]: panel } };
    }
  }
}

/** The sync locks the view, so its outcome belongs to the Syncing screen. */
function applySyncOutcome(s: AppState, outcome: SyncOutcome): AppState {
  if (s.view.name !== "syncing" || s.compare === null) return s;
  s = endSync(s);
  const compare = s.compare!;
  const names = sideNames(compare);
  switch (outcome.type) {
    case "done":
      return { ...s, view: { name: "done" }, report: outcome.report, fromQueue: false };
    case "blocked":
    case "needsConfirmation": {
      const review = { ...compare.review, guards: outcome.guards };
      return {
        ...backToCompare(s, null),
        compare: { ...compare, review },
        confirming: outcome.type === "needsConfirmation",
        confirmingFor: "sync",
      };
    }
    case "folderGone":
      return backToCompare(
        s,
        `${names[outcome.side]} can't be found any more. Reconnect it, then compare again.`,
      );
    case "folderChanged": {
      const folder = outcome.side === "left" ? "From" : "To";
      return {
        ...backToCompare(
          s,
          `The ${folder} folder is now on a different drive. Reconnect the right drive, or go back and choose the folder again.`,
        ),
        outOfDate: true,
      };
    }
    case "cancelledBeforeStart":
      return backToCompare(s, null);
  }
}

function backToCompare(s: AppState, banner: string | null): AppState {
  return { ...s, view: { name: "compare" }, banner };
}

/** Device names, for every sentence that names a side. */
export function sideNames(c: CompareView): Sides<string> {
  return { left: c.sides.left.device.name, right: c.sides.right.device.name };
}
