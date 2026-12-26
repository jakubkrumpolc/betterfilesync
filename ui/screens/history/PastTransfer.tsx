import { type Dispatch, useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { HistoryView } from "../../bindings/HistoryView";
import type { LogQuery } from "../../bindings/LogQuery";
import type { Side } from "../../bindings/Side";
import { Button } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { fmtCount, fmtTime } from "../../lib/format";
import { doneLine, modeLabel } from "../../lib/text";
import type { Action } from "../../state";
import "../files/files.css";
import "../sync/details.css";
import { statsOf } from "../sync/DoneScreen";
import Stats from "../sync/Stats";
import "../sync/sync.css";
import TransferLog, { type LogView } from "../sync/TransferLog";

const SIDES: Side[] = ["left", "right"];

/** What one past transfer did, file by file. */
export default function PastTransfer(p: {
  past: HistoryView;
  onBack(): void;
  dispatch: Dispatch<Action>;
}) {
  const { past, dispatch } = p;
  const { id } = past;
  const api = useApi();
  const names = { left: past.left.device.name, right: past.right.device.name };
  const [log, setLog] = useState<LogView>({ search: "", filter: "all" });
  const changeLog = useCallback(
    (change: Partial<LogView>) => setLog((v) => ({ ...v, ...change })),
    [],
  );
  const ask = useCallback((query: LogQuery) => api.historyLog(id, query), [api, id]);
  const [error, setError] = useState<string | null>(null);
  /** The row that opened this is gone, and the focus with it. */
  const back = useRef<HTMLButtonElement>(null);
  useEffect(() => back.current?.focus(), []);
  /** The folders are being looked for. */
  const [finding, setFinding] = useState(false);
  const here = useRef(true);
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
    };
  }, []);
  const isInternal = (side: Side) => past[side].device.kind === "internal";

  const open = (sent: () => Promise<void>, failure: string) => {
    setError(null);
    sent().catch((reason) => {
      console.error(`FastFileSync: ${failure}`, reason);
      setError(failure);
    });
  };
  const again = async () => {
    setFinding(true);
    const paths = await api.historyFolders(id).finally(() => setFinding(false));
    // By now something else may be on screen.
    if (!here.current) return;
    const missing = SIDES.find((side) => paths[side] === null);
    if (missing !== undefined) {
      setError(
        isInternal(missing)
          ? `Couldn't find the folder on ${names[missing]}.`
          : `${names[missing]} isn't connected. Connect it, then try again.`,
      );
      return;
    }
    for (const side of SIDES) {
      const panel = {
        path: paths[side],
        status: { type: "checking" as const },
        memo: past[side].device,
        recentId: null,
        recentSide: null,
      };
      dispatch({ type: "setPanel", side, panel });
    }
    dispatch({ type: "setMode", mode: past.mode });
    dispatch({ type: "setOptions", options: { keepOld: true } });
    dispatch({ type: "goTo", view: { name: "start" } });
  };
  const stats = statsOf({ ...past, activeSeconds: past.seconds });
  if (past.counts.skipped > 0) {
    stats.push({ label: "Problems", value: fmtCount(past.counts.skipped) });
  }
  const end = (side: Side) => (
    <div className="end">
      <h2>{names[side]}</h2>
      <span className="path" title={past[side].shortPath}>
        {past[side].shortPath}
      </span>
    </div>
  );

  return (
    <div className="transfer">
      <div className="transfer-body">
        <div className="sync">
          <header className="route">
            <button
              ref={back}
              type="button"
              className="back"
              aria-label="Back to History"
              onClick={p.onBack}
            >
              <Icon name="back" />
            </button>
            {end("left")}
            <Icon name={past.mode === "twoWay" ? "arrowBoth" : "arrowRight"} />
            {end("right")}
            <span className="modechip">{modeLabel(past.mode)}</span>
          </header>
          <p className="history-when">{past.scheduled && "Scheduled, "}{fmtTime(past.startedMs)}</p>
          <h1>{doneLine(past, names, { past: true })}</h1>
          {stats.length > 0 && <Stats stats={stats} />}
        </div>
        <section className="details">
          <h2 className="history-files">Files</h2>
          {past.hasLog ? (
            <TransferLog live={false} ask={ask} names={names} view={log} onView={changeLog} />
          ) : (
            <p className="recent-empty">The log of this transfer couldn't be written.</p>
          )}
        </section>
      </div>
      <div className="foot">
        <p>
          {error !== null && (
            <span className="sync-error" role="alert">
              {error}
            </span>
          )}
        </p>
        {past.hasLog && (
          <Button
            variant="secondary"
            onClick={() => open(() => api.openHistoryLog(id), "Couldn't open the log.")}
          >
            Open log
          </Button>
        )}
        {past.restoreSides.map((side) => (
          <Button
            key={side}
            variant="secondary"
            onClick={() =>
              open(
                () => api.openHistoryRestoreFolder(id, side),
                `Couldn't open the restore folder. It may be gone${
                  isInternal(side) ? "" : `, or ${names[side]} isn't connected`
                }.`,
              )
            }
          >
            {past.restoreSides.length > 1
              ? `Open restore folder on ${names[side]}`
              : "Open restore folder"}
          </Button>
        ))}
        <Button
          variant="primary"
          disabled={finding}
          onClick={() => open(again, "Couldn't find the folders.")}
        >
          Use these folders
        </Button>
      </div>
    </div>
  );
}
