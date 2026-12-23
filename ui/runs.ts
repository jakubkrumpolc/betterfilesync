// Starting a compare or a sync. Both outlive the screen that asked, so the
// answers only dispatch; the reducer at the root decides what they still mean.
import type { Dispatch } from "react";
import type { Api } from "./api";
import type { Mode } from "./bindings/Mode";
import type { Sides } from "./bindings/Sides";
import type { SideView } from "./bindings/SideView";
import type { Action } from "./state";

let lastRun = 0;
/** The run each Api is waiting for; a cancel moves it on. */
const wanted = new WeakMap<Api, number>();
/** How many compares have not answered yet. */
const unanswered = new WeakMap<Api, number>();
const syncing = new WeakSet<Api>();

export function runCompare(
  api: Api,
  dispatch: Dispatch<Action>,
  sides: Sides<SideView>,
  mode: Mode,
) {
  const run = ++lastRun;
  wanted.set(api, run);
  dispatch({ type: "compareStarted", run, sides });

  const start = () =>
    wanted.get(api) === run
      ? api.startCompare(sides.left.path, sides.right.path, mode)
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
        console.error("FileSync: could not compare", error);
        dispatch({ type: "compareFailed", run });
      },
    )
    .finally(() => unanswered.set(api, (unanswered.get(api) ?? 1) - 1));
}

/** Back to Start at once; the compare's answer no longer counts. */
export function cancelCompare(api: Api, dispatch: Dispatch<Action>) {
  wanted.set(api, ++lastRun);
  api.cancelCompare().catch((error) => console.error("FileSync: could not cancel", error));
  dispatch({ type: "goTo", view: { name: "start" } });
}

/** `confirmed` is true only from "Remove and sync". One sync at a time. */
export function runSync(api: Api, dispatch: Dispatch<Action>, confirmed: boolean) {
  if (syncing.has(api)) return;
  syncing.add(api);
  dispatch({ type: "syncStarted" });
  api.startSync(confirmed).then(
    (outcome) => {
      syncing.delete(api);
      dispatch({ type: "syncOutcome", outcome });
    },
    (error) => {
      syncing.delete(api);
      console.error("FileSync: could not sync", error);
      dispatch({ type: "syncFailed" });
    },
  );
}
