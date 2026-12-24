import type { Dispatch } from "react";
import type { CompareView } from "../../bindings/CompareView";
import type { Action, AppState } from "../../state";
import { DoneBar, DoneSummary } from "./DoneScreen";
import { useSpeedHistory } from "./SpeedGraph";
import SyncScreen from "./SyncScreen";
import TransferDetails from "./TransferDetails";
import "./sync.css";

/** A sync from its start to its summary. Only the top changes when it ends. */
export default function TransferScreen(p: {
  state: AppState;
  view: CompareView;
  dispatch: Dispatch<Action>;
}) {
  const { state, view, dispatch } = p;
  const live = state.view.name === "syncing";
  const speed = useSpeedHistory(live);
  const report = live ? null : state.report;
  return (
    <div className="transfer">
      <div className="transfer-body">
        {report === null ? (
          <SyncScreen state={state} view={view} speed={speed} dispatch={dispatch} />
        ) : (
          <DoneSummary view={view} report={report} speed={speed} />
        )}
        <TransferDetails view={view} live={live} />
      </div>
      {report !== null && <DoneBar view={view} report={report} dispatch={dispatch} />}
    </div>
  );
}
