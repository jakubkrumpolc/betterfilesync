import type { Dispatch } from "react";
import type { Api } from "../../api";
import type { ItemRowView } from "../../bindings/ItemRowView";
import type { Resolution } from "../../bindings/Resolution";
import { changeSelection } from "../../runs";
import { type Action, type AppState, compareRun } from "../../state";

/** Includes or leaves out one row of the file list. */
export function tickRow(
  api: Api,
  dispatch: Dispatch<Action>,
  state: AppState,
  row: ItemRowView,
  checked: boolean,
) {
  const run = compareRun(state);
  const { expanded, optedInFolders } = state;
  const leaveOut = (leftOut: boolean) =>
    changeSelection(api, dispatch, run, () => api.setLeftOut(row.key, leftOut, expanded));
  if (row.note?.type !== "deletedOnRight") return leaveOut(!checked);

  // It may also have been left out on its own, which opting in does not undo.
  if (checked) leaveOut(false);
  if (optedInFolders.some((folder) => row.key.startsWith(`${folder}/`))) {
    // Copied with its folder, so only leaving it out stops that.
    if (!checked) leaveOut(true);
    return;
  }
  changeSelection(api, dispatch, run, async () => {
    const result = await api.setOptedIn(row.key, checked, expanded);
    if (row.kind === "dir") {
      dispatch({ type: "folderOptedIn", run, key: row.key, optedIn: checked });
    }
    return result;
  });
}

export function resolveRow(
  api: Api,
  dispatch: Dispatch<Action>,
  state: AppState,
  row: ItemRowView,
  resolution: Resolution | null,
) {
  changeSelection(api, dispatch, compareRun(state), () =>
    api.setResolution(row.key, resolution, state.expanded),
  );
}
