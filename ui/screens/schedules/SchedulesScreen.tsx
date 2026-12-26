import { type Dispatch, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { ScheduleResult } from "../../bindings/ScheduleResult";
import type { ScheduleView } from "../../bindings/ScheduleView";
import BackHead from "../../components/BackHead";
import { Banner, Button, Dialog, Switch } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { plural } from "../../lib/format";
import { dayAndTime, endText, pairText, scheduleErrorText, schedulesProblemText, whenText } from "../../lib/jobs";
import { modeLabel } from "../../lib/text";
import { useRemovalFocus } from "../../lib/useRemovalFocus";
import { loadSchedules, runSchedule } from "../../runs";
import type { Action, AppState } from "../../state";
import "../compare/compare.css";
import "../history/history.css";
import { End } from "../start/RecentList";
import "../start/start.css";
import "./schedules.css";
import WhenDialog from "./WhenDialog";

function Row(p: {
  schedule: ScheduleView;
  now: number;
  onSwitch(on: boolean): void;
  onRun(): void;
  onChange(): void;
  onRemove(): void;
}) {
  const { schedule: s, now } = p;
  const names = { left: s.left.device.name, right: s.right.device.name };
  const about = pairText(s);
  const last = s.last && endText(s.last.end, names);
  const upper = (text: string) => text[0].toUpperCase() + text.slice(1);
  const how = [
    modeLabel(s.mode),
    ...(s.checkCopies ? ["check every file"] : []),
    ...(s.leftOut > 0 ? [`${plural(s.leftOut, "item", "items")} left out`] : []),
  ];
  return (
    <li className="sched" aria-label={about}>
      <div className="sched-pair">
        <End side={s.left} />
        <span className="recent-arrow">
          <Icon name={s.mode === "twoWay" ? "arrowBoth" : "arrowRight"} />
        </span>
        <End side={s.right} />
        <Switch label={`Run ${about} on schedule`} on={s.on} onChange={p.onSwitch} />
      </div>
      <div className="sched-more">
        <div>
          <p className="sched-when">
            <b>{whenText(s.when)}</b>
            <span>
              {s.due
                ? "Due, and starts when you leave FastFileSync alone for a while"
                : s.nextMs === null
                  ? "Off"
                  : `Next: ${dayAndTime(s.nextMs, now)}`}
            </span>
          </p>
          <p className="sched-how">{how.join(", ")}</p>
          {s.last && last && (
            <p className={last.problem ? "sched-last bad" : "sched-last"}>
              {upper(dayAndTime(s.last.atMs, now))}: {last.text}
            </p>
          )}
        </div>
        <div className="sched-actions">
          <Button variant="secondary" onClick={p.onRun}>
            Run now
          </Button>
          <Button variant="secondary" onClick={p.onChange}>
            Change time
          </Button>
          <button
            type="button"
            className="recent-remove"
            aria-label={`Remove ${about}`}
            title="Remove"
            onClick={p.onRemove}
          >
            <Icon name="close" />
          </button>
        </div>
      </div>
    </li>
  );
}

/** The transfers that run by themselves, and how each last one went. */
export default function SchedulesScreen(p: { state: AppState; dispatch: Dispatch<Action> }) {
  const { state, dispatch } = p;
  const api = useApi();
  const [changing, setChanging] = useState<ScheduleView | null>(null);
  const [removing, setRemoving] = useState<ScheduleView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const list = useRef<HTMLUListElement>(null);
  const removed = useRemovalFocus(list, state.schedules.length);

  // Whoever is here reads how each ended; the start screen need not say it.
  useEffect(() => {
    const seen = loadSchedules(api, dispatch)
      .then(() => api.schedulesSeen())
      .catch((reason) => console.error("FastFileSync: could not mark as read", reason));
    return () => void seen.then(() => loadSchedules(api, dispatch));
  }, [api, dispatch]);

  const change = (sent: Promise<ScheduleResult>) => {
    setError(null);
    sent.then(
      (result) => {
        if (result.type === "saved") dispatch({ type: "loadSchedules", schedules: result.list });
        else setError(scheduleErrorText(result.error));
      },
      (reason) => {
        console.error("FastFileSync: could not change a schedule", reason);
        setError("Couldn't change the schedule.");
      },
    );
  };
  const now = Date.now();
  return (
    <div className="start">
      <BackHead
        title="Schedules"
        onBack={() => dispatch({ type: "goTo", view: { name: "start" } })}
      />
      {error !== null && <Banner text={error} onClose={() => setError(null)} />}
      {state.schedulesProblem !== null && (
        <p className="sched-notice" role="alert">
          <Icon name="warning" />
          <span>{schedulesProblemText(state.schedulesProblem)}</span>
        </p>
      )}
      {state.schedules.length === 0 ? (
        <p className="recent-empty">
          Nothing is scheduled. Choose two folders on the start screen, then press Schedule.
        </p>
      ) : (
        <ul ref={list} className="recent" aria-label="Scheduled transfers">
          {state.schedules.map((s) => (
            <Row
              key={s.id}
              schedule={s}
              now={now}
              onSwitch={(on) => change(api.scheduleSetOn(s.id, on))}
              onRun={() => void runSchedule(api, dispatch, s.id, { name: "schedules" })}
              onChange={() => setChanging(s)}
              onRemove={() => setRemoving(s)}
            />
          ))}
        </ul>
      )}
      {changing !== null && (
        <WhenDialog
          title="Change time"
          about={pairText(changing)}
          when={changing.when}
          save={(when) => api.scheduleSetWhen(changing.id, when)}
          onSaved={(schedules) => {
            dispatch({ type: "loadSchedules", schedules });
            setChanging(null);
          }}
          onClose={() => setChanging(null)}
        />
      )}
      {removing !== null && (
        <Dialog title="Remove this schedule?" onClose={() => setRemoving(null)}>
          <p className="sched-ask">
            {pairText(removing)} no longer runs by itself. The folders and their files stay as they
            are.
          </p>
          <div className="when-actions">
            <Button variant="secondary" onClick={() => setRemoving(null)}>
              Cancel
            </Button>
            <Button
              variant="primary"
              onClick={() => {
                removed(state.schedules.findIndex((s) => s.id === removing.id));
                change(api.scheduleRemove(removing.id));
                setRemoving(null);
              }}
            >
              Remove
            </Button>
          </div>
        </Dialog>
      )}
    </div>
  );
}
