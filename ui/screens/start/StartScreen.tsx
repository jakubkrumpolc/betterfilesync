import { type Dispatch, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { Side } from "../../bindings/Side";
import { Banner, Button, Segmented } from "../../components/controls";
import { Icon, type IconName } from "../../components/Icon";
import { checkSentence, modeLabel, modeSentence, oldVersionsSentence } from "../../lib/text";
import { openQueued, runCompare, runQueue } from "../../runs";
import type { Action, AppState, PanelState, View } from "../../state";
import UpdateNotice from "../../updates/UpdateNotice";
import QueueList from "../queue/QueueList";
import ScheduleNotice from "../schedules/ScheduleNotice";
import WhenDialog from "../schedules/WhenDialog";
import FolderChooser from "./FolderChooser";
import FolderPanel from "./FolderPanel";
import RecentList from "./RecentList";
import "./start.css";
import { useFolderChecks } from "./useFolderChecks";
import { useFolderDrop } from "./useFolderDrop";

const MODES = (["mirror", "twoWay", "update"] as const).map((value) => ({
  value,
  label: modeLabel(value),
}));

const OLD_VERSIONS: { value: "keep" | "overwrite"; label: string }[] = [
  { value: "keep", label: "Keep 30 days" },
  { value: "overwrite", label: "Overwrite" },
];
const CHECKS: { value: "quick" | "full"; label: string }[] = [
  { value: "quick", label: "Quick check" },
  { value: "full", label: "Check every file" },
];

const PLACES: { name: "drives" | "schedules" | "history"; label: string; icon: IconName }[] = [
  { name: "drives", label: "Drives", icon: "drive" },
  { name: "schedules", label: "Schedules", icon: "calendar" },
  { name: "history", label: "History", icon: "history" },
];

export default function StartScreen(p: { state: AppState; dispatch: Dispatch<Action> }) {
  const { state, dispatch } = p;
  const { options } = state;
  const api = useApi();
  const picking = useRef(false);
  const [scheduling, setScheduling] = useState(false);
  const { refreshRecent } = useFolderChecks(state, dispatch);
  const { dropSide, fileNote, pendingPath } = useFolderDrop(state, dispatch);

  /** A side as shown: while a drop is inspected, the dropped path is being checked. */
  const shown = (side: Side): PanelState => {
    const path = pendingPath(side);
    return path === null
      ? state.panels[side]
      : { path, status: { type: "checking" }, memo: null, recentId: null, recentSide: null };
  };
  const left = shown("left");
  const right = shown("right");

  const checkAgain = (side: Side) => {
    const panel = state.panels[side];
    if (panel.path === null) refreshRecent();
    else dispatch({ type: "setPanel", side, panel: { ...panel, status: { type: "checking" } } });
  };

  const removeRecent = (id: string) => {
    api.recentRemove(id).then(
      ({ list, problem }) => {
        dispatch({ type: "loadRecent", recent: list });
        if (problem === null) return;
        console.error("FastFileSync: could not save Recent", problem);
        dispatch({ type: "setBanner", text: `Couldn't save the Recent list: ${problem}` });
      },
      (error) => console.error("FastFileSync: could not remove from Recent", error),
    );
  };

  const ready = left.status.type === "ready" && right.status.type === "ready";
  const compare = () => {
    if (left.status.type !== "ready" || right.status.type !== "ready") return;
    const sides = {
      left: { path: left.status.path, place: left.status.place, device: left.status.device },
      right: { path: right.status.path, place: right.status.place, device: right.status.device },
    };
    void runCompare(api, dispatch, sides, state.mode, options);
  };
  const go = state.compareWhenReady && ready;
  const compareNow = useRef(compare);
  compareNow.current = compare;
  useEffect(() => {
    if (go) compareNow.current();
  }, [go]);

  const removeQueued = (id: string) => {
    api.queueRemove(id).then(
      (queue) => dispatch({ type: "loadQueue", queue }),
      (error) => console.error("FastFileSync: could not remove from the queue", error),
    );
  };
  const goTo = (view: View) => dispatch({ type: "goTo", view });

  const setCheckCopies = (checkCopies: boolean) => {
    dispatch({ type: "setOptions", options: { checkCopies } });
    api.settingsSetCheckCopies(checkCopies).catch((error) => {
      console.error("FastFileSync: could not remember how to check copies", error);
    });
  };

  const folderPanel = (side: Side, caption: string) => (
    <FolderPanel
      side={side}
      caption={caption}
      panel={side === "left" ? left : right}
      dropActive={dropSide === side}
      fileRefused={fileNote?.side === side}
      onChooseFolder={() => dispatch({ type: "openChooser", side })}
      onCheckAgain={() => checkAgain(side)}
    />
  );

  return (
    <div className="start">
      <header className="start-head">
        <h1>New transfer</h1>
        <div className="start-tools">
          {PLACES.map(({ name, label, icon }) => (
            <button
              key={name}
              type="button"
              className="start-tool"
              aria-label={label}
              title={label}
              onClick={() => goTo({ name })}
            >
              <Icon name={icon} />
            </button>
          ))}
          <button
            type="button"
            className="start-tool"
            aria-label="Settings"
            title="Settings"
            onClick={() => dispatch({ type: "openSettings" })}
          >
            <Icon name="gear" />
          </button>
        </div>
      </header>

      <UpdateNotice />
      <ScheduleNotice
        schedules={state.schedules}
        problem={state.schedulesProblem}
        onShow={() => goTo({ name: "schedules" })}
      />
      {state.banner !== null && (
        <Banner text={state.banner} onClose={() => dispatch({ type: "setBanner", text: null })} />
      )}

      <div className="panels">
        {folderPanel("left", "From")}
        <button
          type="button"
          className="swap"
          aria-label="Swap From and To"
          onClick={() => dispatch({ type: "swapPanels" })}
        >
          <Icon name="swap" />
        </button>
        {folderPanel("right", "To")}
      </div>

      <div className="start-actions">
        <Segmented
          label="Mode"
          options={MODES}
          value={state.mode}
          onChange={(mode) => dispatch({ type: "setMode", mode })}
        />
        <p>{modeSentence(state.mode)}</p>
        <Button variant="secondary" disabled={!ready} onClick={() => setScheduling(true)}>
          Schedule
        </Button>
        <Button variant="primary" disabled={!ready} onClick={compare}>
          Compare
        </Button>
      </div>

      <div className="start-options">
        <div>
          <h2>Old versions</h2>
          <Segmented
            label="Old versions"
            options={OLD_VERSIONS}
            value={options.keepOld ? "keep" : "overwrite"}
            onChange={(v) => dispatch({ type: "setOptions", options: { keepOld: v === "keep" } })}
          />
          <p className={options.keepOld ? undefined : "start-risk"}>
            {oldVersionsSentence(options.keepOld, state.mode)}
          </p>
        </div>
        <div>
          <h2>After copying</h2>
          <Segmented
            label="After copying"
            options={CHECKS}
            value={options.checkCopies ? "full" : "quick"}
            onChange={(v) => setCheckCopies(v === "full")}
          />
          <p>{checkSentence(options.checkCopies)}</p>
        </div>
      </div>

      <QueueList
        queue={state.queue}
        onStart={() => void runQueue(api, dispatch)}
        onOpen={(queued) => void openQueued(api, dispatch, queued)}
        onRemove={removeQueued}
      />

      <RecentList
        recent={state.recent}
        onOpen={(entry) => dispatch({ type: "openRecent", entry, compare: false })}
        onCompare={(entry) => dispatch({ type: "openRecent", entry, compare: true })}
        onRemove={removeRecent}
      />

      {scheduling && left.status.type === "ready" && right.status.type === "ready" && (
        <WhenDialog
          title="Schedule this transfer"
          about={`${modeLabel(state.mode)}, from ${left.status.device.name} to ${right.status.device.name}. ${modeSentence(state.mode)}`}
          save={(when) =>
            api.scheduleAdd(left.path!, right.path!, state.mode, options.checkCopies, when)
          }
          onSaved={(schedules) => {
            dispatch({ type: "loadSchedules", schedules });
            goTo({ name: "schedules" });
          }}
          onClose={() => setScheduling(false)}
        />
      )}
      {state.chooser !== null && (
        <FolderChooser
          key={state.chooser}
          side={state.chooser}
          dispatch={dispatch}
          picking={picking}
        />
      )}
    </div>
  );
}
