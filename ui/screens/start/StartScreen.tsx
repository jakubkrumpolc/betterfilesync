import { type Dispatch, useRef } from "react";
import { useApi } from "../../api";
import type { RecentView } from "../../bindings/RecentView";
import type { Side } from "../../bindings/Side";
import { Button, Segmented } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { modeLabel, modeSentence } from "../../lib/text";
import type { Action, AppState, PanelState } from "../../state";
import FolderChooser from "./FolderChooser";
import FolderPanel from "./FolderPanel";
import RecentList from "./RecentList";
import "./start.css";
import { useFolderChecks } from "./useFolderChecks";
import { useFolderDrop } from "./useFolderDrop";

const SIDES: Side[] = ["left", "right"];
const MODES = (["mirror", "twoWay", "update"] as const).map((value) => ({
  value,
  label: modeLabel(value),
}));

export default function StartScreen(p: { state: AppState; dispatch: Dispatch<Action> }) {
  const { state, dispatch } = p;
  const api = useApi();
  const picking = useRef(false);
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

  const openRecent = (entry: RecentView) => {
    for (const side of SIDES) {
      const { path, device } = entry[side];
      const status: PanelState["status"] =
        path === null
          ? { type: "unreachable", path: "", reason: { type: "notConnected" }, server: null }
          : { type: "checking" };
      const panel = { path, status, memo: device, recentId: entry.id, recentSide: side };
      dispatch({ type: "setPanel", side, panel });
    }
    dispatch({ type: "setMode", mode: entry.mode });
  };

  const removeRecent = (id: string) => {
    api.recentRemove(id).then(
      (recent) => dispatch({ type: "loadRecent", recent }),
      (error) => console.error("FileSync: could not remove from Recent", error),
    );
  };

  const ready = left.status.type === "ready" && right.status.type === "ready";
  const compare = () => {
    if (left.status.type !== "ready" || right.status.type !== "ready") return;
    dispatch({ type: "compareStarted" });
    // Task 14 handles the outcome.
    api.startCompare(left.status.path, right.status.path, state.mode).catch((error) => {
      console.error("FileSync: could not compare", error);
      dispatch({ type: "setBanner", text: "Couldn't start the comparison." });
      dispatch({ type: "goTo", view: { name: "start" } });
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
        <button
          type="button"
          className="start-gear"
          aria-label="Settings"
          onClick={() => dispatch({ type: "openSettings" })}
        >
          <Icon name="gear" />
        </button>
      </header>

      {state.banner !== null && (
        <div className="banner" role="alert">
          <Icon name="warning" />
          <span>{state.banner}</span>
          <button
            type="button"
            aria-label="Close"
            onClick={() => dispatch({ type: "setBanner", text: null })}
          >
            <Icon name="close" />
          </button>
        </div>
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
        <Button variant="primary" disabled={!ready} onClick={compare}>
          Compare
        </Button>
      </div>

      <RecentList recent={state.recent} onOpen={openRecent} onRemove={removeRecent} />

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
