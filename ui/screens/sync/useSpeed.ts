import { useEffect, useRef, useState } from "react";
import type { ProgressView } from "../../bindings/ProgressView";
import { RateMeter, workOf } from "../../lib/rate";

const TICK_MS = 1000;
/** Longer than the speed's: a mix of large and small files must even out. */
const WORK_WINDOW_MS = 20_000;

/**
 * Speed, time left and time so far as of `progress`. Only time spent working
 * counts. Checking copies is work, but no speed. They are looked at again every second, so that a transfer that
 * stands still doesn't go on showing its last speed.
 */
export function useSpeed(progress: ProgressView | null) {
  const bytes = useRef(new RateMeter());
  const work = useRef(new RateMeter(WORK_WINDOW_MS));
  const [speed, setSpeed] = useState({ rate: 0, secondsLeft: Infinity, seconds: 0 });
  useEffect(() => {
    if (progress === null) return;
    const running = progress.state.type === "running";
    if (!running) {
      bytes.current.reset();
      work.current.reset();
    }
    const heardAt = performance.now();
    const look = () => {
      const now = performance.now();
      if (running) {
        bytes.current.add(progress.bytesDone, now);
        const done = progress.bytesDone + progress.checkDone;
        work.current.add(workOf({ bytes: done, ops: progress.opsDone }), now);
      }
      const left = workOf({
        bytes: progress.bytesLeft + progress.checkLeft,
        ops: Math.max(0, progress.opsTotal - progress.opsDone),
      });
      setSpeed({
        rate: bytes.current.rate(),
        secondsLeft: work.current.secondsLeft(left),
        seconds: progress.seconds + (running ? (now - heardAt) / 1000 : 0),
      });
    };
    look();
    if (!running) return;
    const timer = setInterval(look, TICK_MS);
    return () => clearInterval(timer);
  }, [progress]);
  return speed;
}
