import { type PointerEvent, useEffect, useState } from "react";
import { useApi } from "../../api";
import type { SpeedView } from "../../bindings/SpeedView";
import { fmtBytes, fmtSpan } from "../../lib/format";

const EVERY_MS = 1000;
/** Fewer points than this are no curve. */
const LEAST = 2;

/** The speed since the start, kept fresh while `live`. */
export function useSpeedHistory(live: boolean): SpeedView | null {
  const api = useApi();
  const [speed, setSpeed] = useState<SpeedView | null>(null);
  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const ask = async () => {
      try {
        const fresh = await api.syncSpeed();
        if (!stopped) setSpeed(fresh);
      } catch (error) {
        // The graph can wait for the next answer; the numbers above go on.
        console.error("FastFileSync: could not load the speed", error);
      }
      if (live && !stopped) timer = setTimeout(ask, EVERY_MS);
    };
    void ask();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [api, live]);
  return speed;
}

/** The round number the scale ends at, for this fastest speed. */
export function ceiling(max: number): number {
  if (max <= 0) return 1;
  const unit = 10 ** Math.floor(Math.log10(max));
  const step = [1, 1.2, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10].find((s) => max <= s * unit * (1 + 1e-9));
  return Math.round((step ?? 10) * unit);
}

const perSecond = (n: number) => `${fmtBytes(n)}/s`;

export default function SpeedGraph({ speed }: { speed: SpeedView | null }) {
  const [at, setAt] = useState<number | null>(null);
  const rates = speed?.bytes.map((n) => n / speed.bucketSeconds) ?? [];
  if (speed === null || rates.length < LEAST) {
    return (
      <section className="live-card">
        <h2>Speed</h2>
        <p className="live-card-none">Shows after a few seconds.</p>
      </section>
    );
  }

  const max = Math.max(...rates);
  const top = ceiling(max);
  const last = rates.length - 1;
  const span = fmtSpan(rates.length * speed.bucketSeconds);
  const line = rates.map((r, i) => `${(i / last) * 100},${100 - (r / top) * 100}`).join(" L");
  const point = at === null ? null : Math.min(at, last);
  const onMove = (e: PointerEvent<HTMLDivElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    const x = box.width > 0 ? (e.clientX - box.left) / box.width : 0;
    setAt(Math.round(Math.min(1, Math.max(0, x)) * last));
  };

  return (
    <section className="live-card">
      <h2>Speed</h2>
      <div className="plot" onPointerMove={onMove} onPointerLeave={() => setAt(null)}>
        <svg
          role="img"
          aria-label={`Speed over ${span}: between ${perSecond(Math.min(...rates))} and ${perSecond(max)}`}
          viewBox="0 0 100 100"
          preserveAspectRatio="none"
        >
          <path className="plot-area" d={`M0,100 L${line} L100,100 Z`} />
          <path className="plot-line" d={`M${line}`} vectorEffect="non-scaling-stroke" />
        </svg>
        <span className="plot-scale" style={{ top: 0 }}>
          {perSecond(top)}
        </span>
        <span className="plot-scale" style={{ top: "50%" }}>
          {perSecond(top / 2)}
        </span>
        {point !== null && (
          <>
            <i className="plot-cross" style={{ left: `${(point / last) * 100}%` }} />
            <i
              className="plot-dot"
              style={{
                left: `${(point / last) * 100}%`,
                top: `${100 - (rates[point] / top) * 100}%`,
              }}
            />
            <div
              className="plot-tip"
              role="status"
              // Moves from its left edge to its right one, so it never leaves the graph.
              style={{
                left: `${(point / last) * 100}%`,
                transform: `translateX(${(point / last) * -100}%)`,
              }}
            >
              <b>{perSecond(rates[point])}</b> after {fmtSpan(point * speed.bucketSeconds)}
            </div>
          </>
        )}
      </div>
      <div className="plot-times">
        <span>Start</span>
        <span>{span}</span>
      </div>
    </section>
  );
}
