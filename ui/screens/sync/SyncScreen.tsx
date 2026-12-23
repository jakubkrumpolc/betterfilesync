import { type Dispatch, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { CompareView } from "../../bindings/CompareView";
import type { ProgressView } from "../../bindings/ProgressView";
import { Bar, Button, Dialog } from "../../components/controls";
import { fmtBytes, fmtDuration } from "../../lib/format";
import { RateMeter } from "../../lib/rate";
import { CLOSE_WHILE_SYNCING, lostConnectionText, syncHeading } from "../../lib/text";
import { type Action, type AppState, sideNames } from "../../state";
import "./sync.css";

/** How long a button that just took another's place ignores presses. */
const SWAP_GUARD_MS = 400;

/** By bytes, or by ops when there are no bytes to copy. */
function fractionDone(p: ProgressView | null): number {
  if (p === null) return 0;
  if (p.bytesTotal > 0) return p.bytesDone / p.bytesTotal;
  return p.opsTotal > 0 ? p.opsDone / p.opsTotal : 0;
}

/** The speed and time left as of `progress`. Only time spent copying counts. */
function useSpeed(progress: ProgressView | null) {
  const meter = useRef(new RateMeter());
  const [speed, setSpeed] = useState({ rate: 0, secondsLeft: Infinity });
  useEffect(() => {
    if (progress === null) return;
    if (progress.state.type === "running") {
      meter.current.add(progress.bytesDone, performance.now());
    } else {
      meter.current.reset();
    }
    const remaining = Math.max(0, progress.bytesTotal - progress.bytesDone);
    setSpeed({
      rate: meter.current.rate(),
      secondsLeft: meter.current.secondsLeft(remaining),
    });
  }, [progress]);
  return speed;
}

export default function SyncScreen(p: {
  state: AppState;
  view: CompareView;
  dispatch: Dispatch<Action>;
}) {
  const { state, view, dispatch } = p;
  const { progress, stopping, closeAsk } = state;
  const api = useApi();
  const names = sideNames(view);
  const run = progress?.state ?? { type: "connecting" as const };
  const speed = useSpeed(progress);
  const [error, setError] = useState<string | null>(null);
  /** The state a pause or resume was asked in; it is answered when that changes. */
  const [asked, setAsked] = useState<string | null>(null);
  useEffect(() => setAsked(null), [run.type]);

  const failed = (text: string) => (reason: unknown) => {
    console.error(`FileSync: ${text}`, reason);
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
    dispatch({ type: "stopSync" });
    void sendCancel();
  };
  const heard = progress !== null;
  useEffect(() => {
    if (!heard || !early.current) return;
    early.current = false;
    void sendCancel();
  }, [heard]);

  const total = progress?.bytesTotal ?? 0;
  const paused = run.type === "paused";

  return (
    <div className="sync">
      <h1>{syncHeading(view.mode, run, names)}</h1>
      <Bar height={8} fraction={fractionDone(progress)} />
      {run.type === "waiting" ? (
        <p className="sync-lost" role="status">
          {lostConnectionText(names[run.side])}
        </p>
      ) : (
        <>
          <div className="pstats">
            {progress !== null && total > 0 && (
              <>
                <span>
                  <b>{fmtBytes(progress.bytesDone)}</b> of {fmtBytes(total)}
                </span>
                <span>
                  <b>{fmtBytes(speed.rate)}/s</b>
                </span>
                <span>{paused ? "Paused" : fmtDuration(speed.secondsLeft)}</span>
              </>
            )}
          </div>
          <div className="pnow path" title={progress?.current ?? undefined}>
            {progress?.current}
          </div>
        </>
      )}
      {error !== null && (
        <p className="sync-error" role="alert">
          {error}
        </p>
      )}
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
          {stopping ? "Stopping…" : "Cancel"}
        </Button>
      </div>

      {closeAsk && (
        <Dialog
          title={CLOSE_WHILE_SYNCING.title}
          onClose={() => dispatch({ type: "keepSyncing" })}
        >
          <p>{CLOSE_WHILE_SYNCING.body}</p>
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
