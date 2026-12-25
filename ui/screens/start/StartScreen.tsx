import { type Dispatch, useRef } from "react";
import { useApi } from "../../api";
import type { RecentView } from "../../bindings/RecentView";
import type { Side } from "../../bindings/Side";
import { Banner, Button, Segmented } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { modeLabel, modeSentence } from "../../lib/text";
import { runCompare } from "../../runs";
import type { Action, AppState, PanelState } from "../../state";
import UpdateNotice from "../../updates/UpdateNotice";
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
      left: { path: left.status.path, device: left.status.device },
      right: { path: right.status.path, device: right.status.device },
    };
    runCompare(api, dispatch, sides, state.mode);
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
          <button
            type="button"
            className="start-tool"
            aria-label="History"
            title="History"
            onClick={() => dispatch({ type: "goTo", view: { name: "history" } })}
          >
            <Icon name="history" />
          </button>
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
