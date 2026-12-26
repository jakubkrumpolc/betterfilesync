import { type Dispatch } from "react";
import { Button } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { queueDoneText, type QueueResult } from "../../lib/jobs";
import type { Action } from "../../state";
import "../compare/compare.css";
import { End } from "../start/RecentList";
import "../start/start.css";
import { endOf } from "./QueueList";
import "./queue.css";

/** How each transfer of a queue went. */
export default function QueueDone(p: { results: QueueResult[]; dispatch: Dispatch<Action> }) {
  const { results, dispatch } = p;
  const kept = results.some((r) => r.kept);
  return (
    <div className="compare">
      <div className="compare-body queue-done">
        <h1>{queueDoneText(results)}</h1>
        <p>
          {kept
            ? "Those that didn't run are still in the queue. "
            : ""}
          The files of each one, and its old versions, are in History.
        </p>
        <ol className="recent" aria-label="Transfers">
          {results.map((r, i) => (
            <li key={i}>
              <div className="queue-row">
                <End side={endOf(r.sides.left)} />
                <span className="recent-arrow">
                  <Icon name={r.mode === "twoWay" ? "arrowBoth" : "arrowRight"} />
                </span>
                <End side={endOf(r.sides.right)} />
                <p className={r.problem ? "queue-how bad" : "queue-how"}>
                  <Icon name={r.problem ? "warning" : "check"} />
                  <span>{r.text}</span>
                </p>
              </div>
            </li>
          ))}
        </ol>
      </div>
      <footer className="foot">
        <Button
          variant="secondary"
          onClick={() => dispatch({ type: "goTo", view: { name: "history" } })}
        >
          Open History
        </Button>
        <Button variant="primary" onClick={() => dispatch({ type: "newTransfer" })}>
          New transfer
        </Button>
      </footer>
    </div>
  );
}
