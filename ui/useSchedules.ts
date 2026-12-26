import { type Dispatch, useCallback, useEffect, useRef, useState } from "react";
import type { Api } from "./api";
import { watchTouch } from "./lib/idle";
import { subscription } from "./lib/subscribe";
import { isRunning, loadSchedules, mayStartSchedule, runSchedule } from "./runs";
import type { Action, AppState, View } from "./state";

/** How often to look whether a schedule may start by now. */
const LOOK_MS = 5000;

/** Where to go when a schedule had nothing to do. */
function backTo({ view }: AppState): View {
  switch (view.name) {
    case "history":
    case "drives":
    case "schedules":
    case "queueDone":
      return view;
    default:
      return { name: "start" };
  }
}

/**
 * Runs the schedules whose time has come, once nobody would mind. Returns
 * whether there are any that haven't ended yet.
 */
export function useSchedules(api: Api, state: AppState, dispatch: Dispatch<Action>): boolean {
  const latest = useRef(state);
  latest.current = state;
  /** Those that have come, until they run. */
  const due = useRef<string[]>([]);
  const [waiting, setWaiting] = useState(false);
  const [running, setRunning] = useState(false);

  /** Does nothing in an app that someone opened or looked at. */
  const leave = useCallback(() => {
    if (isRunning(api) || due.current.length > 0) return;
    api.closeIfUnseen().catch((error) => console.error("FastFileSync: could not close", error));
  }, [api]);

  useEffect(() => {
    void loadSchedules(api, dispatch);
    const take = () =>
      api.takeDue().then(
        (ids) => {
          due.current.push(...ids.filter((id) => !due.current.includes(id)));
          if (due.current.length > 0) setWaiting(true);
          else leave();
        },
        (error) => console.error("FastFileSync: could not ask for due schedules", error),
      );
    void take();
    return subscription(api.onScheduleDue(() => void take()));
  }, [api, dispatch, leave]);

  const touch = useRef<ReturnType<typeof watchTouch> | null>(null);
  useEffect(() => {
    const watch = watchTouch(window);
    touch.current = watch;
    return () => watch.stop();
  }, []);

  useEffect(() => {
    if (!waiting) return;
    const look = () => {
      if (isRunning(api)) return;
      const now = latest.current;
      const dialog = document.querySelector('[role="dialog"]') !== null;
      if (!mayStartSchedule(now, touch.current!.idleMs(), dialog)) return;
      const id = due.current.shift();
      if (due.current.length === 0) setWaiting(false);
      if (id === undefined) return;
      setRunning(true);
      void runSchedule(api, dispatch, id, backTo(now), true).then(() => {
        setRunning(false);
        leave();
      });
    };
    look();
    const timer = setInterval(look, LOOK_MS);
    return () => clearInterval(timer);
  }, [api, dispatch, leave, waiting]);

  return waiting || running;
}
