// Starting a compare or a sync, and changing what a sync will do. All of them
// outlive the screen that asked, so the answers only dispatch; the reducer at
// the root decides what they still mean.
import type { Dispatch } from "react";
import type { Api } from "./api";
import type { Mode } from "./bindings/Mode";
import type { SelectionResult } from "./bindings/SelectionResult";
import type { Sides } from "./bindings/Sides";
import type { SideView } from "./bindings/SideView";
import type { TransferOptions } from "./bindings/TransferOptions";
import type { CompareView } from "./bindings/CompareView";
import type { QueueView } from "./bindings/QueueView";
import type { RecentSideView } from "./bindings/RecentSideView";
import type { SyncOutcome } from "./bindings/SyncOutcome";
import {
  endText,
  outdatedResult,
  pairText,
  queueDoneText,
  queueProblem,
  queueResult,
  type QueueResult,
} from "./lib/jobs";
import { wasNotified } from "./lib/notified";
import { doneLine } from "./lib/text";
import { type Action, type AppState, type Job, sideNames, type View } from "./state";

const START: View = { name: "start" };
/** How long nobody must have touched a compare for a schedule to replace it. */
export const UNTOUCHED_MS = 10 * 60_000;
/** On the other screens, just not under the user's hands. */
export const HANDS_OFF_MS = 10_000;

let lastRun = 0;
/** The run each Api is waiting for; a cancel moves it on. */
const wanted = new WeakMap<Api, number>();
/** How many compares have not answered yet. */
const unanswered = new WeakMap<Api, number>();
const syncing = new WeakSet<Api>();
/** While the app is being updated, which closes it. */
const updating = new WeakSet<Api>();
/** Lets go of the lock of a schedule that is still comparing. */
const letGo = new WeakMap<Api, () => void>();
/** The queue was told to end, also between two of its transfers. */
const ending = new WeakSet<Api>();
/** Selection changes not yet answered. */
const changing = new WeakMap<Api, number>();
/** The end of each Api's queue of selection changes and row loads. */
const queues = new WeakMap<Api, Promise<void>>();

/** Returns whether it ended with a compare to look at. */
export function runCompare(
  api: Api,
  dispatch: Dispatch<Action>,
  sides: Sides<SideView>,
  mode: Mode,
  options: TransferOptions,
): Promise<boolean> {
  const run = ++lastRun;
  wanted.set(api, run);
  dispatch({ type: "compareStarted", run, sides, pair: { mode, options } });

  const start = () =>
    wanted.get(api) === run
      ? api.startCompare(sides.left.path, sides.right.path, mode, options, {
          left: sides.left.place,
          right: sides.right.place,
        })
      : Promise.resolve({ type: "cancelled" as const });
  return afterEarlier(api, start).then(
    (result) => {
      dispatch({ type: "compared", run, outcome: result });
      const shown = result.type === "compared" && wanted.get(api) === run;
      if (shown && result.view.measure) measure(api, dispatch, run);
      return shown;
    },
    (error) => {
      console.error("FastFileSync: could not compare", error);
      dispatch({ type: "compareFailed", run });
      return false;
    },
  );
}

/**
 * Starts a compare. The backend can miss a Cancel that comes very early, so
 * one that has still not answered is told again first.
 */
function afterEarlier<T>(api: Api, start: () => Promise<T>): Promise<T> {
  const earlier = unanswered.get(api) ?? 0;
  unanswered.set(api, earlier + 1);
  const outcome = earlier > 0 ? api.cancelCompare().catch(() => {}).then(start) : start();
  return outcome.finally(() => unanswered.set(api, (unanswered.get(api) ?? 1) - 1));
}

/** Tests the speed for an estimate, while the compare is looked at. */
function measure(api: Api, dispatch: Dispatch<Action>, run: number) {
  dispatch({ type: "measuring", run });
  api.measureSpeed().then(
    (review) => dispatch({ type: "measured", run, review }),
    (error) => {
      console.error("FastFileSync: could not test the speed", error);
      dispatch({ type: "measured", run, review: null });
    },
  );
}

/** Back to Start at once; the compare's answer no longer counts. */
export function cancelCompare(api: Api, dispatch: Dispatch<Action>) {
  wanted.set(api, ++lastRun);
  // Its answer can take a while, and the user goes on now.
  letGo.get(api)?.();
  api.cancelCompare().catch((error) => console.error("FastFileSync: could not cancel", error));
  dispatch({ type: "goTo", view: { name: "start" } });
}

/**
 * One call at a time, in the order asked: the backend may run two at once in
 * either order. A call still waiting when another compare is asked for is
 * never sent, as it would act on the new one.
 */
function inOrder(api: Api, call: () => Promise<void>) {
  const asked = wanted.get(api);
  const next = (queues.get(api) ?? Promise.resolve()).then(() =>
    wanted.get(api) === asked ? call() : undefined,
  );
  queues.set(api, next);
  return next;
}

/**
 * For something that puts another compare in the place of the one there is.
 * Changes to that one that haven't been sent never are, and one on its way
 * has its answer when this returns.
 */
async function takeOver(api: Api): Promise<number> {
  const run = ++lastRun;
  wanted.set(api, run);
  await queues.get(api);
  return run;
}

/** Sends a change to the selection of compare `run`. Sync waits for it. */
export function changeSelection(
  api: Api,
  dispatch: Dispatch<Action>,
  run: number,
  send: () => Promise<SelectionResult>,
) {
  changing.set(api, (changing.get(api) ?? 0) + 1);
  dispatch({ type: "selectionStarted" });
  let failed = false;
  inOrder(api, async () => {
    try {
      dispatch({ type: "reviewUpdated", run, result: await send() });
    } catch (error) {
      failed = true;
      console.error("FastFileSync: could not change the selection", error);
    }
  }).finally(() => {
    changing.set(api, (changing.get(api) ?? 1) - 1);
    dispatch({ type: "selectionSettled", run, failed });
  });
}

/** Loads the rows of a folder, after any change that is on its way. */
export function loadRows(api: Api, dispatch: Dispatch<Action>, run: number, parent: string) {
  inOrder(api, async () => {
    try {
      dispatch({ type: "rowsLoaded", run, parent, rows: await api.folderRows(parent) });
    } catch (error) {
      console.error("FastFileSync: could not read a folder", error);
      dispatch({ type: "rowsFailed", run, parent });
    }
  });
}

/**
 * `confirmed` is true only from "Remove and sync". One sync at a time, and
 * none while the selection is changing: the screen still shows the old numbers.
 */
export function runSync(api: Api, dispatch: Dispatch<Action>, confirmed: boolean) {
  if (syncing.has(api) || changing.get(api)) return;
  syncing.add(api);
  dispatch({ type: "syncStarted" });
  api.startSync(confirmed).then(
    (outcome) => {
      syncing.delete(api);
      dispatch({ type: "syncOutcome", outcome });
      // It may have changed folders that something in the queue uses.
      void loadQueue(api, dispatch);
    },
    (error) => {
      syncing.delete(api);
      console.error("FastFileSync: could not sync", error);
      dispatch({ type: "syncFailed" });
    },
  );
}

/**
 * Whether a sync, or a queue or schedule with its next one, is running, or an
 * update is.
 */
export const isRunning = (api: Api): boolean => syncing.has(api) || updating.has(api);

/** No schedule starts until `done` is called: the update would end it. */
export function holdSchedules(api: Api): () => void {
  updating.add(api);
  return () => void updating.delete(api);
}

/** Puts the compare on screen in the queue. `confirmed` as for `runSync`. */
export function addToQueue(
  api: Api,
  dispatch: Dispatch<Action>,
  view: CompareView,
  confirmed: boolean,
) {
  if (syncing.has(api) || changing.get(api)) return;
  // Nothing else may use the compare until it is in the queue.
  syncing.add(api);
  const not = (banner: string) =>
    dispatch({ type: "notQueued", guards: null, ask: false, banner });
  api
    .queueAdd(confirmed)
    .then(
      (outcome) => {
        if (outcome.type === "added") {
          wanted.set(api, ++lastRun);
          dispatch({ type: "queued", queue: outcome.queue });
        } else if (outcome.type === "blocked" || outcome.type === "needsConfirmation") {
          const ask = outcome.type === "needsConfirmation";
          dispatch({ type: "notQueued", guards: outcome.guards, ask, banner: null });
        } else {
          not(queueProblem(outcome, sideNames(view))!);
        }
      },
      (error) => {
        console.error("FastFileSync: could not add to the queue", error);
        not("Couldn't add this to the queue. Compare again, then try once more.");
      },
    )
    .finally(() => syncing.delete(api));
}

/**
 * Opens a transfer of the queue on the compare screen, out of the queue. One
 * that is out of date is compared again, and leaves the queue after that.
 */
export async function openQueued(api: Api, dispatch: Dispatch<Action>, queued: QueueView) {
  if (syncing.has(api)) return;
  const { id, left, right, mode, options } = queued;
  if (queued.outdated) {
    if (await runCompare(api, dispatch, { left, right }, mode, options)) {
      await api.queueRemove(id).catch((error) => {
        console.error("FastFileSync: could not remove from the queue", error);
      });
    }
    return loadQueue(api, dispatch);
  }
  // A second press would take the next one, and lose this one.
  syncing.add(api);
  try {
    const run = await takeOver(api);
    const view = await api.queueTake(id, false);
    dispatch({ type: "opened", run, view, toRead: true });
  } catch (error) {
    console.error("FastFileSync: could not open a transfer of the queue", error);
    dispatch({ type: "setBanner", text: "Couldn't open that transfer." });
  } finally {
    syncing.delete(api);
  }
  await loadQueue(api, dispatch);
}

/** Leaves a compare that was opened from the queue, and puts it back there. */
export async function backToQueue(api: Api, dispatch: Dispatch<Action>, view: CompareView) {
  if (syncing.has(api)) return;
  syncing.add(api);
  try {
    await takeOver(api);
    const outcome = await api.queueAdd(false);
    if (outcome.type === "added") {
      dispatch({ type: "queued", queue: outcome.queue });
      return;
    }
  } catch (error) {
    console.error("FastFileSync: could not put a transfer back", error);
  } finally {
    syncing.delete(api);
  }
  dispatch({ type: "goTo", view: START });
  dispatch({
    type: "setBanner",
    text: `${pairText(view.sides)} is no longer in the queue. To add it again, compare the folders first.`,
  });
}

export async function loadQueue(api: Api, dispatch: Dispatch<Action>) {
  try {
    dispatch({ type: "loadQueue", queue: await api.queueList() });
  } catch (error) {
    console.error("FastFileSync: could not read the queue", error);
  }
}

export async function loadSchedules(api: Api, dispatch: Dispatch<Action>) {
  try {
    const [schedules, problem] = await Promise.all([api.scheduleList(), api.schedulesProblem()]);
    dispatch({ type: "loadSchedules", schedules, problem });
  } catch (error) {
    console.error("FastFileSync: could not read the schedules", error);
  }
}

function notify(api: Api, text: string) {
  if (document.hasFocus()) return Promise.resolve();
  return api
    .notify(text)
    .catch((error) => console.error("FastFileSync: could not notify", error));
}

/** Shows a compare made before, and syncs it. Null for one that broke off. */
async function syncNow(
  api: Api,
  dispatch: Dispatch<Action>,
  view: CompareView,
  job: Job,
): Promise<SyncOutcome | null> {
  const run = ++lastRun;
  wanted.set(api, run);
  dispatch({ type: "opened", run, view, toRead: false });
  dispatch({ type: "syncStarted", job });
  try {
    return await api.startSync(false);
  } catch (error) {
    console.error("FastFileSync: could not sync", error);
    return null;
  }
}

/** No other transfer of the queue starts. The running one is cancelled apart. */
export const stopQueue = (api: Api): unknown => ending.add(api);

/**
 * Runs the queue from its front. One that doesn't start goes back into it,
 * and the next one runs. "Cancel" ends the whole queue; what hasn't run stays.
 */
export async function runQueue(api: Api, dispatch: Dispatch<Action>) {
  if (syncing.has(api)) return;
  syncing.add(api);
  ending.delete(api);
  const results: QueueResult[] = [];
  /** Those that went back. */
  const tried = new Set<string>();
  let left: View | null = null;
  let banner: string | null = null;
  let queue: QueueView[] = [];
  const waits = (q: QueueView) => !tried.has(q.id);
  try {
    await takeOver(api);
    queue = await api.queueList();
    const total = queue.length;
    for (;;) {
      const next = queue.find(waits);
      if (next === undefined) break;
      if (next.outdated) {
        results.push(outdatedResult(next));
        tried.add(next.id);
        continue;
      }
      const view = ending.has(api) ? null : await api.queueTake(next.id, true);
      if (view === null) break;
      if (ending.has(api)) {
        queue = await api.queuePutBack();
        break;
      }
      const job: Job = { kind: "queue", at: results.length + 1, total };
      const outcome = await syncNow(api, dispatch, view, job);
      const result = queueResult(view, outcome);
      if (result.kept) {
        queue = await api.queuePutBack();
        tried.add(queue[0].id);
      } else {
        queue = await api.queueList();
      }
      results.push(result);
      const cancelled = outcome?.type === "done" && outcome.report.end.type === "cancelled";
      const over = cancelled || !queue.some(waits);
      if (outcome?.type === "cancelledBeforeStart") {
        ending.add(api);
        if (results.length === 1) left = START;
        break;
      }
      if (outcome?.type === "done" && over && results.length === 1) {
        // Its own summary says it all.
        dispatch({ type: "loadQueue", queue });
        dispatch({ type: "syncOutcome", outcome });
        return;
      }
      dispatch({ type: "loadQueue", queue });
      if (cancelled) {
        ending.add(api);
        break;
      }
    }
  } catch (error) {
    console.error("FastFileSync: could not run the queue", error);
    banner = "The queue stopped because of a problem.";
    left = START;
  } finally {
    syncing.delete(api);
  }
  const done = left === null && results.length > 0;
  const stopped = ending.has(api) && queue.some(waits);
  if (done) void notify(api, queueDoneText(results, stopped));
  const summary: View = { name: "queueDone", results, left: queue.length, stopped };
  dispatch({ type: "jobLeft", view: done ? summary : START, banner });
  await loadQueue(api, dispatch);
}

/**
 * Compares and syncs for a schedule, without a question. Shows `back` when
 * there was nothing to sync, or it must not run. With `onlyIfDue` it does
 * nothing when the schedule was switched off or changed since it was due.
 */
export async function runSchedule(
  api: Api,
  dispatch: Dispatch<Action>,
  id: string,
  back: View = START,
  onlyIfDue = false,
) {
  if (syncing.has(api)) return;
  syncing.add(api);
  let holds = true;
  const release = () => {
    if (holds) syncing.delete(api);
    holds = false;
  };
  try {
    const schedule = (await api.scheduleList()).find((s) => s.id === id);
    if (schedule === undefined || (onlyIfDue && !schedule.due)) return;
    const names = { left: schedule.left.device.name, right: schedule.right.device.name };
    const about = `${names.left} to ${names.right}`;
    const side = ({ device, path, place, shortPath }: RecentSideView) => ({
      device,
      place,
      path: path ?? shortPath,
    });
    const run = await takeOver(api);
    const sides = { left: side(schedule.left), right: side(schedule.right) };
    dispatch({ type: "compareStarted", run, sides });
    letGo.set(api, release);
    const start = await afterEarlier(api, () => {
      const started = api.scheduleStart(id);
      // Cancelled just before: it still has to say how it ended.
      if (wanted.get(api) !== run) api.cancelCompare().catch(() => {});
      return started;
    });
    letGo.delete(api);
    const report = (text: string) => notify(api, `Scheduled transfer, ${about}: ${text}`);
    // "Cancel" went back to the start screen by itself.
    const cancelled = wanted.get(api) !== run;
    if (start.type === "ended" || cancelled) {
      if (!cancelled) dispatch({ type: "jobLeft", view: back, banner: null });
      // Nobody has to hear that there was nothing to do.
      if (start.type === "ended" && start.end.type !== "nothingToDo" && !cancelled) {
        await report(endText(start.end, names).text);
      }
      return;
    }
    const outcome = await syncNow(api, dispatch, start.view, { kind: "schedule" });
    if (outcome?.type === "done") {
      wasNotified(outcome.report);
      dispatch({ type: "syncOutcome", outcome });
      await report(doneLine(outcome.report, names, { keepOld: true }));
    } else {
      dispatch({ type: "jobLeft", view: back, banner: null });
      if (outcome?.type !== "cancelledBeforeStart") {
        await report(queueResult(start.view, outcome).text);
      }
    }
  } catch (error) {
    console.error("FastFileSync: could not run a schedule", error);
    // Not over what the user has gone on to after a cancel.
    if (holds) {
      dispatch({ type: "jobLeft", view: back, banner: "The scheduled transfer couldn't start." });
    }
  } finally {
    if (holds) letGo.delete(api);
    release();
    await Promise.all([loadSchedules(api, dispatch), loadQueue(api, dispatch)]);
  }
}

/**
 * Whether a schedule may start now: not over a sync, a question or a compare
 * someone may still be reading. `idleMs` is how long nobody touched the app.
 */
export function mayStartSchedule(s: AppState, idleMs: number, dialogOpen: boolean): boolean {
  switch (s.view.name) {
    case "syncing":
    case "comparing":
      return false;
    case "compare":
    case "files":
      // It would be gone from the queue as well.
      return !s.fromQueue && idleMs >= UNTOUCHED_MS;
    case "done":
    case "queueDone":
      return idleMs >= UNTOUCHED_MS;
    default:
      return idleMs >= (dialogOpen || s.compareWhenReady ? UNTOUCHED_MS : HANDS_OFF_MS);
  }
}
