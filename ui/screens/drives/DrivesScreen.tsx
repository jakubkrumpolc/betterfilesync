import { type Dispatch, useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { DeviceTile } from "../../bindings/DeviceTile";
import type { HealthView } from "../../bindings/HealthView";
import type { SpeedTestOutcome } from "../../bindings/SpeedTestOutcome";
import BackHead from "../../components/BackHead";
import { Bar, Button } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { fmtBytes } from "../../lib/format";
import { SWAP_GUARD_MS } from "../../lib/idle";
import { healthText, speedProblem, speedText } from "../../lib/jobs";
import { subscription } from "../../lib/subscribe";
import type { Action } from "../../state";
import "../compare/compare.css";
import "../history/history.css";
import { DEVICE_ICONS } from "../start/FolderPanel";
import "../start/start.css";
import "./drives.css";

const HEALTH_ICONS = { good: "check", warn: "warning", bad: "warning", none: "info" } as const;

function DriveRow(p: {
  tile: DeviceTile;
  /** Undefined until it has answered. */
  health: HealthView | null | undefined;
  speed: SpeedTestOutcome | undefined;
  testing: boolean;
  /** Another drive is being tested. */
  busy: boolean;
  onTest(): void;
  onStop(): void;
}) {
  const { device, root, space } = p.tile;
  const asked = device.kind !== "network" && p.health === undefined;
  const health = healthText(p.health ?? null, device.kind);
  const problem = p.speed && speedProblem(p.speed, device.name);
  return (
    <li className="drive" aria-label={device.name}>
      <div className="panel-ico">
        <Icon name={DEVICE_ICONS[device.kind]} />
      </div>
      <div className="drive-main">
        <h2>
          {device.name} <span className="path">{root}</span>
        </h2>
        {space && (
          <div className="drive-space">
            <Bar height={4} fraction={(space.total - space.free) / space.total} label="Space used" />
            <span>
              {fmtBytes(space.free)} free of {fmtBytes(space.total)}
            </span>
          </div>
        )}
        {asked ? (
          <p className="drive-health">Asking the drive how it is…</p>
        ) : (
          <p className={`drive-health ${health.level}`}>
            <Icon name={HEALTH_ICONS[health.level]} />
            <span>
              <b>{health.title}</b>
              {health.detail !== null && <span>{health.detail}</span>}
            </span>
          </p>
        )}
        <div role="status">
          {p.testing && <p className="drive-speed">Testing. This takes a few seconds.</p>}
          {!p.testing && p.speed?.type === "done" && (
            <dl className="drive-speed">
              {speedText(p.speed).map(({ label, value }) => (
                <div key={label}>
                  <dt>{label}</dt>
                  <dd>{value}</dd>
                </div>
              ))}
            </dl>
          )}
          {!p.testing && problem && <p className="drive-problem">{problem}</p>}
        </div>
      </div>
      {p.testing ? (
        <Button variant="secondary" onClick={p.onStop}>
          Stop
        </Button>
      ) : (
        <Button variant="secondary" disabled={p.busy} onClick={p.onTest}>
          Test speed
        </Button>
      )}
    </li>
  );
}

/** Every drive: how full, how healthy and, when asked, how fast. */
export default function DrivesScreen(p: { dispatch: Dispatch<Action> }) {
  const { dispatch } = p;
  const api = useApi();
  const [tiles, setTiles] = useState<DeviceTile[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [health, setHealth] = useState<Record<string, HealthView | null>>({});
  const [speeds, setSpeeds] = useState<Record<string, SpeedTestOutcome>>({});
  const [testing, setTesting] = useState<string | null>(null);

  const live = useRef(true);
  /** Only the last request counts; another drive may have come since. */
  const asked = useRef(0);
  const load = useCallback(() => {
    const request = ++asked.current;
    const current = () => live.current && request === asked.current;
    setFailed(false);
    api.listDevices().then(
      (all) => {
        if (!current()) return;
        setTiles(all);
        // A letter may stand for another drive by now.
        setSpeeds((old) => keepFor(old, all));
        for (const { root, device } of all) {
          if (device.kind === "network") continue;
          api
            .driveHealth(root)
            .catch((error) => {
              console.error("FastFileSync: could not read a drive's health", error);
              return null;
            })
            .then((view) => current() && setHealth((old) => ({ ...old, [root]: view })));
        }
      },
      (error) => {
        console.error("FastFileSync: could not list the drives", error);
        if (current()) setFailed(true);
      },
    );
  }, [api]);
  useEffect(() => {
    live.current = true;
    load();
    const stop = subscription(api.onDrivesChanged(load));
    return () => {
      live.current = false;
      stop();
    };
  }, [api, load]);

  const running = useRef(false);
  const startedAt = useRef(-Infinity);
  const stop = useCallback(() => {
    if (!running.current) return;
    api.stopSpeedTest().catch((error) => {
      console.error("FastFileSync: could not stop the speed test", error);
    });
  }, [api]);
  // Nobody would see the answer.
  useEffect(() => stop, [stop]);

  /** "Stop" takes the place of "Test speed": the second press of two isn't for it. */
  const pressStop = () => {
    if (performance.now() - startedAt.current >= SWAP_GUARD_MS) stop();
  };

  const test = (root: string) => {
    if (running.current) return;
    running.current = true;
    startedAt.current = performance.now();
    setTesting(root);
    setSpeeds(({ [root]: _, ...rest }) => rest);
    api
      .testSpeed(root)
      .catch((error): SpeedTestOutcome => {
        console.error("FastFileSync: could not test a drive", error);
        return { type: "failed", detail: "FastFileSync had a problem." };
      })
      .then((outcome) => {
        running.current = false;
        setTesting(null);
        setSpeeds((old) => ({ ...old, [root]: outcome }));
      });
  };

  return (
    <div className="start">
      <BackHead
        title="Drives"
        onBack={() => dispatch({ type: "goTo", view: { name: "start" } })}
      />
      {failed && (
        <div className="history-failed" role="alert">
          <span>Couldn't list your drives.</span>
          <Button variant="secondary" onClick={load}>
            Try again
          </Button>
        </div>
      )}
      {tiles === null && !failed && <p className="recent-empty">Loading…</p>}
      {tiles !== null && (
        <>
          <ul className="recent" aria-label="Drives">
            {tiles.map((tile) => (
              <DriveRow
                key={tile.root}
                tile={tile}
                health={health[tile.root]}
                speed={speeds[tile.root]}
                testing={testing === tile.root}
                busy={testing !== null}
                onTest={() => test(tile.root)}
                onStop={pressStop}
              />
            ))}
          </ul>
          <p className="drives-note">
            A speed test writes up to 1 GB of its own files to the drive, reads them back and
            deletes them. Your files are not touched.
          </p>
        </>
      )}
    </div>
  );
}

/** The results of the drives that are still there. */
function keepFor(old: Record<string, SpeedTestOutcome>, tiles: DeviceTile[]) {
  const roots = new Set(tiles.map((t) => t.root));
  return Object.fromEntries(Object.entries(old).filter(([root]) => roots.has(root)));
}
