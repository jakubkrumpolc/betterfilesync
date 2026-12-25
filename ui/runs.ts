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
import type { Action } from "./state";

let lastRun = 0;
/** The run each Api is waiting for; a cancel moves it on. */
const wanted = new WeakMap<Api, number>();
/** How many compares have not answered yet. */
const unanswered = new WeakMap<Api, number>();
const syncing = new WeakSet<Api>();
/** Selection changes not yet answered. */
const changing = new WeakMap<Api, number>();
/** The end of each Api's queue of selection changes and row loads. */
const queues = new WeakMap<Api, Promise<void>>();

export function runCompare(
  api: Api,
  dispatch: Dispatch<Action>,
  sides: Sides<SideView>,
  mode: Mode,
  options: TransferOptions,
) {
  const run = ++lastRun;
  wanted.set(api, run);
  dispatch({ type: "compareStarted", run, sides });

  const start = () =>
    wanted.get(api) === run
      ? api.startCompare(sides.left.path, sides.right.path, mode, options, {
          left: sides.left.place,
          right: sides.right.place,
        })
      : Promise.resolve({ type: "cancelled" as const });
  const earlier = unanswered.get(api) ?? 0;
  unanswered.set(api, earlier + 1);
  // The backend can miss a Cancel that comes very early. A compare that has
  // still not answered is told again before the next one starts.
  const outcome = earlier > 0 ? api.cancelCompare().catch(() => {}).then(start) : start();

  outcome
    .then(
      (result) => dispatch({ type: "compared", run, outcome: result }),
      (error) => {
        console.error("FastFileSync: could not compare", error);
        dispatch({ type: "compareFailed", run });
      },
    )
    .finally(() => unanswered.set(api, (unanswered.get(api) ?? 1) - 1));
}

/** Back to Start at once; the compare's answer no longer counts. */
export function cancelCompare(api: Api, dispatch: Dispatch<Action>) {
  wanted.set(api, ++lastRun);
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
    },
    (error) => {
      syncing.delete(api);
      console.error("FastFileSync: could not sync", error);
      dispatch({ type: "syncFailed" });
    },
  );
}
