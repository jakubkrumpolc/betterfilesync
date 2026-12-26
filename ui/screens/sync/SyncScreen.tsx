import { type Dispatch, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { CompareView } from "../../bindings/CompareView";
import type { ProgressView } from "../../bindings/ProgressView";
import type { SpeedView } from "../../bindings/SpeedView";
import { Bar, Button, Dialog } from "../../components/controls";
import { fmtBytes, fmtCount, fmtSpan, fmtTimeLeft, plural } from "../../lib/format";
import { SWAP_GUARD_MS } from "../../lib/idle";
import { workFraction } from "../../lib/rate";
import { CLOSE_WHILE_SYNCING, lostConnectionText, syncHeading } from "../../lib/text";
import { stopQueue } from "../../runs";
import { type Action, type AppState, sideNames } from "../../state";
import CopyingNow from "./CopyingNow";
import SpeedGraph from "./SpeedGraph";
import Stats, { type Stat } from "./Stats";
import { useSpeed } from "./useSpeed";

/** By the same work as the time left, so that the two agree. */
function fractionDone(p: ProgressView | null): number {
  if (p === null) return 0;
  // What a skipped file didn't write won't come, so it counts as done.
  const checked = p.checkTotal - p.checkLeft;
  const done = { bytes: p.bytesTotal - p.bytesLeft + checked, ops: p.opsDone };
  return workFraction(done, { bytes: p.bytesTotal + p.checkTotal, ops: p.opsTotal });
}

/** The tile for files, or for whatever is done when no files are. */
function filesStat(p: ProgressView): Stat {
  const files = p.filesTotal > 0;
  const [done, total] = files ? [p.filesDone, p.filesTotal] : [p.opsDone, p.opsTotal];
  const problems = p.problems > 0 ? `, ${plural(p.problems, "problem", "problems")}` : "";
  return {
    label: files ? "Files" : "Changes",
    value: fmtCount(done),
    sub: `of ${fmtCount(total)}${problems}`,
  };
}

function statsOf(p: ProgressView, speed: ReturnType<typeof useSpeed>): Stat[] {
  const time: Stat = {
    label: "Time left",
    value: { paused: "Paused", waiting: "Waiting", finished: "Almost done" }[
      p.state.type as string
    ] ?? fmtTimeLeft(speed.secondsLeft) ?? "Working it out",
    sub: `${fmtSpan(speed.seconds)} so far`,
  };
  if (p.bytesTotal === 0) return [filesStat(p), time];
  // Nothing is copied meanwhile, so a speed of 0 would look like trouble.
  const checking = p.active.length > 0 && p.active.every((f) => f.checking);
  const average = speed.seconds >= 1 ? p.bytesDone / speed.seconds : 0;
  return [
    { label: "Copied", value: fmtBytes(p.bytesDone), sub: `of ${fmtBytes(p.bytesTotal)}` },
    filesStat(p),
    {
      label: "Speed",
      value: checking ? "Checking" : `${fmtBytes(speed.rate)}/s`,
      sub: `${fmtBytes(average)}/s on average`,
    },
    time,
  ];
}

export default function SyncScreen(p: {
  state: AppState;
  view: CompareView;
  speed: SpeedView | null;
  dispatch: Dispatch<Action>;
}) {
  const { state, view, dispatch } = p;
  const { progress, stopping, closeAsk, job } = state;
  const inQueue = job?.kind === "queue" && job.total > 1;
  // The list itself is only loaded again when a transfer has ended.
  const queueWaits = job?.kind === "queue" ? job.at < job.total : state.queue.length > 0;
  const api = useApi();
  const names = sideNames(view);
  const run = progress?.state ?? { type: "connecting" as const };
  const speed = useSpeed(progress);
  const [error, setError] = useState<string | null>(null);
  /** The state a pause or resume was asked in; it is answered when that changes. */
  const [asked, setAsked] = useState<string | null>(null);
  useEffect(() => setAsked(null), [run.type]);

  const failed = (text: string) => (reason: unknown) => {
    console.error(`FastFileSync: ${text}`, reason);
    setError(text);
  };
  const waiting = run.type === "waiting";
  /** Retry and Pause take each other's place; a press may be meant for the other. */
  const actions = useRef<HTMLDivElement>(null);
  const swap = useRef({ waiting, at: -Infinity, focused: false });
  useLayoutEffect(() => {
    const last = swap.current;
    if (last.waiting === waiting) return;
    last.waiting = waiting;
    last.at = performance.now();
    // The focus went away with the old button.
    if (last.focused && document.activeElement === document.body) {
      actions.current?.querySelector("button")?.focus();
    }
  }, [waiting]);
  const justSwapped = () => performance.now() - swap.current.at < SWAP_GUARD_MS;
  const swapProps = {
    onFocus: () => {
      swap.current.focused = true;
    },
    onBlur: () => {
      // While another window has the focus, the button still has it in this one.
      if (document.hasFocus()) swap.current.focused = false;
    },
  };

  const togglePause = () => {
    if (justSwapped()) return;
    setError(null);
    setAsked(run.type);
    const sent = run.type === "paused" ? api.resumeSync() : api.pauseSync();
    sent.catch((reason) => {
      setAsked(null);
      failed(`Couldn't ${run.type === "paused" ? "resume" : "pause"} the sync.`)(reason);
    });
  };
  const retry = () => {
    if (justSwapped()) return;
    setError(null);
    api.retrySyncNow().catch(failed("Couldn't retry."));
  };

  /**
   * A cancel sent before the backend's first event may have come before the
   * sync was there to hear it.
   */
  const early = useRef(false);
  const sendCancel = () =>
    api.cancelSync().catch((reason) => {
      early.current = false;
      dispatch({ type: "stopFailed" });
      failed("Couldn't stop the sync.")(reason);
    });
  const cancel = () => {
    setError(null);
    early.current = progress === null;
    stopQueue(api);
    dispatch({ type: "stopSync" });
    void sendCancel();
  };
  const heard = progress !== null;
  useEffect(() => {
    if (!heard || !early.current) return;
    early.current = false;
    void sendCancel();
  }, [heard]);

  const fraction = fractionDone(progress);
  // Before it runs, there is nothing to count yet.
  const under = progress !== null && run.type !== "connecting" ? progress : null;
  const paused = run.type === "paused";

  return (
    <div className="sync">
      {job?.kind === "schedule" && <p className="sync-part">Scheduled transfer</p>}
      {job?.kind === "queue" && inQueue && (
        <p className="sync-part">
          Transfer {job.at} of {job.total}
        </p>
      )}
      <header className="sync-head">
        <h1>{syncHeading(view.mode, run, names, progress === null || progress.bytesTotal > 0)}</h1>
        <div className="sync-actions" ref={actions}>
          {waiting ? (
            <Button
              key="retry"
              variant="secondary"
              disabled={stopping}
              onClick={retry}
              {...swapProps}
            >
              Retry
            </Button>
          ) : (
            <Button
              key="pause"
              variant="secondary"
              {...swapProps}
              disabled={
                stopping || asked !== null || run.type === "connecting" || run.type === "finished"
              }
              onClick={togglePause}
            >
              {paused ? "Resume" : "Pause"}
            </Button>
          )}
          <Button variant="secondary" disabled={stopping || run.type === "finished"} onClick={cancel}>
            {stopping ? "Stopping…" : inQueue ? "Cancel queue" : "Cancel"}
          </Button>
        </div>
      </header>
      <div className="sync-bar">
        <Bar label="Whole transfer" height={8} fraction={fraction} />
        <span>{Math.floor(fraction * 100)}%</span>
      </div>
      {error !== null && (
        <p className="sync-error" role="alert">
          {error}
        </p>
      )}
      {under !== null && (
        <>
          <Stats stats={statsOf(under, speed)} />
          <div className="live-cards">
            <CopyingNow
              title={under.bytesTotal > 0 ? "Copying now" : "Working on now"}
              active={under.active}
              note={run.type === "waiting" ? lostConnectionText(names[run.side]) : null}
            />
            {under.bytesTotal > 0 && <SpeedGraph speed={p.speed} />}
          </div>
        </>
      )}

      {closeAsk && (
        <Dialog
          title={CLOSE_WHILE_SYNCING.title}
          onClose={() => dispatch({ type: "keepSyncing" })}
        >
          <p>
            {CLOSE_WHILE_SYNCING.body}
            {queueWaits && " What is still in the queue won't run."}
          </p>
          <div className="sync-actions">
            <Button
              variant="secondary"
              onClick={() => {
                dispatch({ type: "stopAndClose" });
                if (!stopping) cancel();
              }}
            >
              Stop and close
            </Button>
            <Button variant="primary" onClick={() => dispatch({ type: "keepSyncing" })}>
              Keep syncing
            </Button>
          </div>
        </Dialog>
      )}
    </div>
  );
}
