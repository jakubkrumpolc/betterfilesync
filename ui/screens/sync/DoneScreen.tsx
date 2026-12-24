import { type Dispatch, useEffect, useMemo, useState } from "react";
import { useApi } from "../../api";
import type { CompareView } from "../../bindings/CompareView";
import type { ReportView } from "../../bindings/ReportView";
import type { SpeedView } from "../../bindings/SpeedView";
import { Button } from "../../components/controls";
import { fmtBytes, fmtCount, fmtSpan } from "../../lib/format";
import { doneLine, problemLines, STATE_ERROR } from "../../lib/text";
import { type Action, sideNames } from "../../state";
import "../compare/compare.css";
import SpeedGraph from "./SpeedGraph";
import Stats, { type Stat } from "./Stats";

/** How many paths a group shows at first, and after "Show all". */
const FIRST = 5;
const MOST = 500;
/** How many points a graph of the whole transfer needs to say anything. */
const GRAPH_FROM = 3;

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

/** The numbers of the whole transfer. */
function statsOf(report: ReportView): Stat[] {
  const { counts, bytesCopied, activeSeconds } = report;
  const files = counts.copied + counts.replaced;
  // Rounding makes the two differ by nothing; a pause is longer.
  const paused = report.seconds - activeSeconds >= 1;
  const time: Stat = {
    label: "Time taken",
    value: activeSeconds < 0.5 ? "Under 1 s" : fmtSpan(activeSeconds),
    sub: paused ? "without pauses" : undefined,
  };
  const stats: Stat[] = [];
  if (bytesCopied > 0) stats.push({ label: "Copied", value: fmtBytes(bytesCopied) });
  if (files > 0) stats.push({ label: "Files copied", value: fmtCount(files) });
  stats.push(time);
  if (bytesCopied > 0 && activeSeconds > 0) {
    stats.push({ label: "Average speed", value: `${fmtBytes(bytesCopied / activeSeconds)}/s` });
  }
  return stats;
}

/** What the sync did: the top of the summary. */
export function DoneSummary(p: {
  view: CompareView;
  report: ReportView;
  speed: SpeedView | null;
}) {
  const { view, report, speed } = p;
  const api = useApi();
  const line = doneLine(report, sideNames(view));
  const problems = useMemo(() => problemLines(report.problems), [report]);

  useEffect(() => {
    if (notified.has(report)) return;
    notified.add(report);
    if (document.hasFocus()) return;
    api.notify(line).catch((reason) => console.error("FileSync: could not notify", reason));
  }, [api, report, line]);

  return (
    <div className="sync done">
      <h1>{line}</h1>
      {report.stateError !== null && (
        <p className="sync-error" title={report.stateError}>
          {STATE_ERROR}
        </p>
      )}
      <Stats stats={statsOf(report)} />
      {speed !== null && speed.bytes.length >= GRAPH_FROM && <SpeedGraph speed={speed} />}
      {problems.map((group) => (
        <ProblemGroup key={group.text} line={group} hasLog={report.hasLog} />
      ))}
    </div>
  );
}

/** What to do next. Always in view, however long the summary is. */
export function DoneBar(p: {
  view: CompareView;
  report: ReportView;
  dispatch: Dispatch<Action>;
}) {
  const { report, dispatch } = p;
  const api = useApi();
  const names = sideNames(p.view);
  const [error, setError] = useState<string | null>(null);
  const open = (sent: () => Promise<void>, failure: string) => {
    setError(null);
    sent().catch((reason) => {
      console.error(`FileSync: ${failure}`, reason);
      setError(failure);
    });
  };

  return (
    <div className="foot">
      <p>
        {error !== null && (
          <span className="sync-error" role="alert">
            {error}
          </span>
        )}
      </p>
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
  );
}
