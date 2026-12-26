import type { Dispatch } from "react";
import { useApi } from "../../api";
import type { CompareView } from "../../bindings/CompareView";
import type { Side } from "../../bindings/Side";
import { Banner } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { modeLabel, type LargeRemoval } from "../../lib/text";
import { addToQueue, backToQueue, runCompare, runSync } from "../../runs";
import { type Action, type AppState, sideNames } from "../../state";
import BottomBar from "./BottomBar";
import FolderTree from "./FolderTree";
import "./compare.css";
import RemovalDialog from "./RemovalDialog";
import Totals from "./Totals";
import TransferSize from "./TransferSize";
import Warnings from "./Warnings";

export default function CompareScreen(p: {
  state: AppState;
  view: CompareView;
  dispatch: Dispatch<Action>;
}) {
  const { state, view, dispatch } = p;
  const api = useApi();
  const names = sideNames(view);
  const removals = view.review.guards.filter(
    (g): g is LargeRemoval => g.type === "largeRemoval",
  );

  const back = () => {
    if (state.fromQueue && !state.outOfDate) {
      void backToQueue(api, dispatch, view);
      return;
    }
    dispatch({ type: "setBanner", text: null });
    dispatch({ type: "goTo", view: { name: "start" } });
  };
  const sync = () => {
    if (removals.length > 0) dispatch({ type: "askConfirmation", for: "sync" });
    else runSync(api, dispatch, false);
  };
  const queue = () => {
    if (removals.length > 0) dispatch({ type: "askConfirmation", for: "queue" });
    else addToQueue(api, dispatch, view, false);
  };
  const end = (side: Side) => (
    <div className="end">
      <h1>{names[side]}</h1>
      <span className="path" title={view.sides[side].path}>
        {view.sides[side].path}
      </span>
    </div>
  );

  return (
    <div className="compare">
      <div className="compare-body">
        <header className="route">
          <button type="button" className="back" aria-label="Back" onClick={back}>
            <Icon name="back" />
          </button>
          {end("left")}
          <Icon name="arrowRight" />
          {end("right")}
          <span className="chips">
            <span className="modechip">{modeLabel(view.mode)}</span>
            {!view.options.keepOld && <span className="modechip overwrites">Overwrite</span>}
            {view.options.checkCopies && <span className="modechip">Check every file</span>}
          </span>
        </header>

        {state.banner !== null && (
          <Banner text={state.banner} onClose={() => dispatch({ type: "setBanner", text: null })} />
        )}
        <section className="overview" aria-label="What will be transferred">
          {/* After a sync that broke off, the size left is not known. */}
          {!state.outOfDate && <TransferSize view={view} measuring={state.measuring} />}
          <Totals mode={view.mode} totals={view.review.totals} />
        </section>
        <Warnings
          view={view}
          onReview={(categories, title) =>
            dispatch({ type: "goTo", view: { name: "files", categories, title } })
          }
        />
        <FolderTree state={state} dispatch={dispatch} />
      </div>

      <BottomBar
        view={view}
        busy={state.changing > 0}
        outOfDate={state.outOfDate}
        onCompare={() => void runCompare(api, dispatch, view.sides, view.mode, view.options)}
        onQueue={queue}
        onSync={sync}
      />

      {state.confirming && removals.length > 0 && (
        <RemovalDialog
          removals={removals}
          names={names}
          keepOld={view.options.keepOld}
          busy={state.changing > 0}
          queue={state.confirmingFor === "queue"}
          onConfirm={() =>
            state.confirmingFor === "queue"
              ? addToQueue(api, dispatch, view, true)
              : runSync(api, dispatch, true)
          }
          onClose={() => dispatch({ type: "closeConfirmation" })}
        />
      )}
    </div>
  );
}
