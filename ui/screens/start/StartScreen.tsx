import { type Dispatch, useCallback, useEffect, useRef, useState } from "react";
import { type Api, type DropEvent, useApi } from "../../api";
import type { FolderStatus } from "../../bindings/FolderStatus";
import type { RecentView } from "../../bindings/RecentView";
import type { Side } from "../../bindings/Side";
import { Button, Segmented } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { subscription } from "../../lib/subscribe";
import { isUncPath, modeLabel, modeSentence } from "../../lib/text";
import type { Action, AppState, PanelState } from "../../state";
import FolderPanel from "./FolderPanel";
import RecentList from "./RecentList";
import "./start.css";

const SIDES: Side[] = ["left", "right"];
const MODES = (["mirror", "twoWay", "update"] as const).map((value) => ({
  value,
  label: modeLabel(value),
}));
const DROP_NOTE_MS = 4000;

/** `inspectFolder` that always answers, so no panel stays at "Checking…". */
function inspect(api: Api, path: string): Promise<FolderStatus> {
  return api.inspectFolder(path).catch((error: unknown) => ({
    type: "unreachable",
    path,
    reason: { type: "other", detail: error instanceof Error ? error.message : String(error) },
    server: null,
  }));
}

function isNetwork(panel: PanelState): boolean {
  const device = panel.status.type === "ready" ? panel.status.device : panel.memo;
  return isUncPath(panel.path) || device?.kind === "network";
}

/** The panel side under a point, for drag and drop. */
function sideAt(x: number, y: number): Side | null {
  const panel = document.elementFromPoint(x, y)?.closest("[data-drop-side]");
  return (panel?.getAttribute("data-drop-side") as Side | undefined) ?? null;
}

export default function StartScreen(p: { state: AppState; dispatch: Dispatch<Action> }) {
  const { state, dispatch } = p;
  const { left, right } = state.panels;
  const api = useApi();
  const latest = useRef(state);
  latest.current = state;

  /** Paths being inspected now; a sleeping server is not asked twice. */
  const inFlight = useRef(new Set<string>());
  const check = useCallback(
    (path: string) => {
      if (inFlight.current.has(path)) return;
      inFlight.current.add(path);
      void inspect(api, path).then((status) => {
        inFlight.current.delete(path);
        dispatch({ type: "folderChecked", path, status });
      });
    },
    [api, dispatch],
  );

  // A panel that is set to "checking" gets inspected, whoever set it.
  useEffect(() => {
    for (const panel of [left, right]) {
      if (panel.status.type === "checking" && panel.path !== null) check(panel.path);
    }
  }, [left, right, check]);

  /** Fetches Recent, and finds the drives its unplugged panels were waiting for. */
  const refreshRecent = useCallback(() => {
    api.recentList().then(
      (recent) => {
        dispatch({ type: "loadRecent", recent });
        for (const side of SIDES) {
          const panel = latest.current.panels[side];
          if (panel.recentId === null || panel.path !== null) continue;
          const path = recent.find((r) => r.id === panel.recentId)?.[side].path;
          if (path) {
            dispatch({
              type: "setPanel",
              side,
              panel: { ...panel, path, status: { type: "checking" } },
            });
          }
        }
      },
      (error) => console.error("FileSync: could not read Recent", error),
    );
  }, [api, dispatch]);

  useEffect(refreshRecent, [refreshRecent]);

  useEffect(
    () =>
      subscription(
        api.onFocus(() => {
          for (const side of SIDES) {
            const panel = latest.current.panels[side];
            if (panel.path !== null && panel.status.type !== "checking") check(panel.path);
          }
        }),
      ),
    [api, check],
  );

  useEffect(
    () =>
      subscription(
        api.onDrivesChanged(() => {
          for (const side of SIDES) {
            const panel = latest.current.panels[side];
            if (panel.path !== null && !isNetwork(panel)) check(panel.path);
          }
          refreshRecent();
        }),
      ),
    [api, check, refreshRecent],
  );

  const [dropSide, setDropSide] = useState<Side | null>(null);
  // A new object for every refused drop, so the 4 s start again.
  const [fileNote, setFileNote] = useState<{ side: Side } | null>(null);
  const drops = useRef({ left: 0, right: 0 });

  useEffect(() => {
    if (!fileNote) return;
    const timer = setTimeout(() => setFileNote(null), DROP_NOTE_MS);
    return () => clearTimeout(timer);
  }, [fileNote]);

  const dropFolder = useCallback(
    (side: Side, path: string) => {
      const drop = ++drops.current[side];
      const before = latest.current.panels[side].path;
      void inspect(api, path).then((status) => {
        // Stale: a later drop, another folder or a swap got there first.
        if (drop !== drops.current[side] || latest.current.panels[side].path !== before) return;
        if (status.type === "unreachable" && status.reason.type === "notAFolder") {
          setFileNote({ side });
          return;
        }
        setFileNote(null);
        const memo = status.type === "ready" ? status.device : null;
        dispatch({ type: "setPanel", side, panel: { path, status, memo, recentId: null } });
      });
    },
    [api, dispatch],
  );

  useEffect(
    () =>
      subscription(
        api.onDragDrop((e: DropEvent) => {
          if (e.type === "over") {
            setDropSide(sideAt(e.x, e.y));
            return;
          }
          setDropSide(null);
          if (e.type !== "drop") return;
          const side = sideAt(e.x, e.y);
          if (side && e.paths.length > 0) dropFolder(side, e.paths[0]);
        }),
      ),
    [api, dropFolder],
  );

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
      dispatch({ type: "setPanel", side, panel: { path, status, memo: device, recentId: entry.id } });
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
      panel={state.panels[side]}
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
    </div>
  );
}
