import { type Dispatch, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useApi } from "../../api";
import type { CompareView } from "../../bindings/CompareView";
import type { DoneCountsView } from "../../bindings/DoneCountsView";
import type { EjectOutcome } from "../../bindings/EjectOutcome";
import type { ReportView } from "../../bindings/ReportView";
import type { Side } from "../../bindings/Side";
import type { SpeedView } from "../../bindings/SpeedView";
import { Button } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { fmtBytes, fmtCount, fmtSpan } from "../../lib/format";
import { doneLine, ejectProblem, keptAnywayText, problemLines, STATE_ERROR } from "../../lib/text";
import { subscription } from "../../lib/subscribe";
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

/** The numbers of a whole transfer; null for what isn't known. */
export function statsOf(t: {
  counts: DoneCountsView;
  bytesCopied: number | null;
  /** Without pauses and lost connections. */
  activeSeconds: number | null;
  paused?: boolean;
  checked: number;
}): Stat[] {
  const { counts, activeSeconds } = t;
  const bytes = t.bytesCopied ?? 0;
  const files = counts.copied + counts.replaced;
  const stats: Stat[] = [];
  // With checking on, a file is also checked before it is moved.
  const movesChecked = t.checked > 0 && t.checked === files + counts.moved;
  if (bytes > 0) stats.push({ label: "Copied", value: fmtBytes(bytes) });
  if (files > 0) {
    const all = movesChecked || t.checked === files;
    const checked = all ? "all checked" : `${fmtCount(t.checked)} checked`;
    stats.push({
      label: "Files copied",
      value: fmtCount(files),
      sub: t.checked > 0 ? checked : undefined,
    });
  }
  if (counts.moved > 0) {
    stats.push({
      label: "Files moved",
      value: fmtCount(counts.moved),
      sub: movesChecked ? "all checked" : undefined,
    });
  }
  if (activeSeconds === null) return stats;
  stats.push({
    label: "Time taken",
    value: activeSeconds < 0.5 ? "Under 1 s" : fmtSpan(activeSeconds),
    sub: t.paused ? "without pauses" : undefined,
  });
  // A few bytes in no time are no measure of speed.
  if (bytes > 0 && activeSeconds >= 0.5) {
    stats.push({ label: "Average speed", value: `${fmtBytes(bytes / activeSeconds)}/s` });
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
  const line = doneLine(report, sideNames(view), { keepOld: view.options.keepOld });
  const kept = keptAnywayText(report.keptAnyway);
  const problems = useMemo(() => problemLines(report.problems), [report]);

  useEffect(() => {
    if (notified.has(report)) return;
    notified.add(report);
    if (document.hasFocus()) return;
    api.notify(line).catch((reason) => console.error("FastFileSync: could not notify", reason));
  }, [api, report, line]);

  return (
    <div className="sync done">
      <h1>{line}</h1>
      {kept !== null && <p className="done-kept">{kept}</p>}
      {report.stateError !== null && (
        <p className="sync-error" title={report.stateError}>
          {STATE_ERROR}
        </p>
      )}
      {/* Rounding makes the two differ by nothing; a pause is longer. */}
      <Stats
        stats={statsOf({ ...report, paused: report.seconds - report.activeSeconds >= 1 })}
      />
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
  /** How "Safely remove" stands for each drive it was asked for. */
  const [ejected, setEjected] = useState<Partial<Record<Side, "asked" | "done">>>({});
  const busy = Object.values(ejected).includes("asked");
  const { externalSides } = report;
  const isExternal = (side: Side) => p.view.sides[side].device.kind === "external";
  /** Both folders can be on one drive, which `externalSides` has once. */
  const oneDrive = externalSides.length === 1 && isExternal("left") && isExternal("right");
  const isGone = (side: Side) =>
    ejected[side] === "done" || (oneDrive && ejected[externalSides[0]] === "done");
  /** Whether the drive is there; its folder answers. */
  const isThere = useCallback(
    async (side: Side) => {
      const status = await api.inspectFolder(p.view.sides[side].path).catch(() => null);
      return status?.type !== "unreachable" || status.reason.type !== "notConnected";
    },
    [api, p.view],
  );
  const eject = async (side: Side) => {
    setError(null);
    setEjected((all) => ({ ...all, [side]: "asked" }));
    const outcome = await api.ejectDrive(side).catch((reason): EjectOutcome => {
      console.error("FastFileSync: could not remove the drive", reason);
      return { type: "failed", detail: "FastFileSync had a problem." };
    });
    const problem = ejectProblem(outcome, names[side]);
    setError(problem);
    setEjected((all) => ({ ...all, [side]: problem === null ? "done" : undefined }));
    if (problem !== null) return;
    // The other folder can be on another partition of the same drive.
    for (const other of externalSides.filter((s) => s !== side)) {
      if (!(await isThere(other))) setEjected((all) => ({ ...all, [other]: "done" }));
    }
  };
  // Plugged in again, a drive is not free any more.
  const latest = useRef(ejected);
  latest.current = ejected;
  useEffect(
    () =>
      subscription(
        api.onDrivesChanged(() => {
          for (const side of ["left", "right"] as const) {
            if (latest.current[side] !== "done") continue;
            void isThere(side).then((there) => {
              if (there) setEjected((all) => ({ ...all, [side]: undefined }));
            });
          }
        }),
      ),
    [api, isThere],
  );
  const free = externalSides.filter((side) => ejected[side] === "done");
  const open = (sent: () => Promise<void>, failure: string) => {
    setError(null);
    sent().catch((reason) => {
      console.error(`FastFileSync: ${failure}`, reason);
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
        {/* Always there, so that a screen reader hears its text come. */}
        <span className="unplug" role="status">
          {free.length > 0 && (
            <>
              <Icon name="check" />
              You can unplug {free.map((side) => names[side]).join(" and ")} now.
            </>
          )}
        </span>
      </p>
      {externalSides
        .filter((side) => ejected[side] !== "done")
        .map((side) => (
          <Button
            key={`eject-${side}`}
            variant="secondary"
            disabled={busy}
            onClick={() => void eject(side)}
          >
            {ejected[side] === "asked" ? `Removing ${names[side]}…` : `Safely remove ${names[side]}`}
          </Button>
        ))}
      {report.hasLog && (
        <Button variant="secondary" onClick={() => open(api.openLog, "Couldn't open the log.")}>
          Open log
        </Button>
      )}
      {report.restoreSides.filter((side) => !isGone(side)).map((side) => (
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
      {/* The start screen looks at both folders, which would keep the drive in use. */}
      <Button
        variant="primary"
        disabled={busy}
        onClick={() => dispatch({ type: "newTransfer" })}
      >
        New transfer
      </Button>
    </div>
  );
}
