import { type Dispatch, useCallback, useEffect, useRef } from "react";
import { type Api, useApi } from "../../api";
import type { FolderStatus } from "../../bindings/FolderStatus";
import type { Side } from "../../bindings/Side";
import { subscription } from "../../lib/subscribe";
import { isUncPath } from "../../lib/text";
import type { Action, AppState, PanelState } from "../../state";

const SIDES: Side[] = ["left", "right"];

/** `inspectFolder` that always answers, so no panel stays at "Checking…". */
export function inspect(api: Api, path: string): Promise<FolderStatus> {
  return api.inspectFolder(path).catch((error: unknown) => ({
    type: "unreachable",
    path,
    reason: { type: "other", detail: error instanceof Error ? error.message : String(error) },
    server: null,
  }));
}

/** Whether the panel's drive is not there under the letter it had. */
const isUnplugged = ({ path, status }: PanelState): boolean =>
  path === null || (status.type === "unreachable" && status.reason.type === "notConnected");

function isNetwork(panel: PanelState): boolean {
  const device = panel.status.type === "ready" ? panel.status.device : panel.memo;
  return isUncPath(panel.path) || device?.kind === "network";
}

/**
 * Everything that gets a panel's folder looked at: a panel set to "checking",
 * the window regaining focus, a drive change, and Recent finding a drive.
 */
export function useFolderChecks(state: AppState, dispatch: Dispatch<Action>) {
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
          const { path, recentId, recentSide } = panel;
          if (!isUnplugged(panel) || recentId === null || recentSide === null) continue;
          const found = recent.find((r) => r.id === recentId)?.[recentSide].path;
          if (found && found !== path) dispatch({ type: "locatePanel", side, path: found });
        }
      },
      (error) => console.error("FastFileSync: could not read Recent", error),
    );
  }, [api, dispatch]);

  useEffect(refreshRecent, [refreshRecent]);

  // A drive can come back under another letter before its panel is seen to
  // have lost it, so Recent is asked then as well.
  const isLost = (panel: PanelState) =>
    panel.path !== null && panel.recentId !== null && isUnplugged(panel);
  const leftLost = isLost(left);
  const rightLost = isLost(right);
  useEffect(() => {
    if (leftLost || rightLost) refreshRecent();
  }, [leftLost, rightLost, refreshRecent]);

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

  return { refreshRecent };
}
