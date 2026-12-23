import { type Dispatch, useEffect, useMemo, useState } from "react";
import { useApi } from "../../api";
import type { CompareView } from "../../bindings/CompareView";
import type { ReportView } from "../../bindings/ReportView";
import { Button } from "../../components/controls";
import { fmtCount } from "../../lib/format";
import { doneLine, problemLines, STATE_ERROR } from "../../lib/text";
import { type Action, sideNames } from "../../state";
import "./sync.css";

/** How many paths a group shows at first, and after "Show all". */
const FIRST = 5;
const MOST = 500;

/** The reports already notified about, so each sync notifies once. */
const notified = new WeakSet<ReportView>();

function ProblemGroup(p: {
  line: ReturnType<typeof problemLines>[number];
  hasLog: boolean;
}) {
  const [all, setAll] = useState(false);
  const { text, paths, details } = p.line;
  const shown = paths.slice(0, all ? MOST : FIRST);
  const more = paths.length - shown.length;
  return (
    <section className="problem">
      <h2>{text}</h2>
      <ul>
        {shown.map((path, i) => (
          <li key={i} className="path" title={details[i]}>
            {path}
          </li>
        ))}
      </ul>
      {all && more > 0 && (
        <p>
          And {fmtCount(more)} more{p.hasLog ? ", listed in the log" : ""}.
        </p>
      )}
      {paths.length > FIRST && (
        <Button variant="link" aria-expanded={all} onClick={() => setAll(!all)}>
          {all ? "Show fewer" : "Show all"}
        </Button>
      )}
    </section>
  );
}

export default function DoneScreen(p: {
  view: CompareView;
  report: ReportView;
  dispatch: Dispatch<Action>;
}) {
  const { view, report, dispatch } = p;
  const api = useApi();
  const names = sideNames(view);
  const line = doneLine(report, names);
  const problems = useMemo(() => problemLines(report.problems), [report]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (notified.has(report)) return;
    notified.add(report);
    if (document.hasFocus()) return;
    api.notify(line).catch((reason) => console.error("FileSync: could not notify", reason));
  }, [api, report, line]);

  const open = (sent: () => Promise<void>, failure: string) => {
    setError(null);
    sent().catch((reason) => {
      console.error(`FileSync: ${failure}`, reason);
      setError(failure);
    });
  };

  return (
    <div className="sync done">
      <h1>{line}</h1>
      {report.stateError !== null && (
        <p className="sync-error" title={report.stateError}>
          {STATE_ERROR}
        </p>
      )}
      {problems.map((group) => (
        <ProblemGroup key={group.text} line={group} hasLog={report.hasLog} />
      ))}
      {error !== null && (
        <p className="sync-error" role="alert">
          {error}
        </p>
      )}
      <div className="sync-actions">
        {report.hasLog && (
          <Button variant="secondary" onClick={() => open(api.openLog, "Couldn't open the log.")}>
            Open log
          </Button>
        )}
        {report.restoreSides.map((side) => (
          <Button
            key={side}
            variant="secondary"
            onClick={() =>
              open(() => api.openRestoreFolder(side), "Couldn't open the restore folder.")
            }
          >
            {report.restoreSides.length > 1
              ? `Open restore folder on ${names[side]}`
              : "Open restore folder"}
          </Button>
        ))}
        <Button variant="primary" onClick={() => dispatch({ type: "newTransfer" })}>
          New transfer
        </Button>
      </div>
    </div>
  );
}
