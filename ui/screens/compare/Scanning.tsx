import type { Dispatch } from "react";
import { useApi } from "../../api";
import type { Side } from "../../bindings/Side";
import { Button } from "../../components/controls";
import { isUncPath, scanLine } from "../../lib/text";
import { cancelCompare } from "../../runs";
import type { Action, AppState } from "../../state";
import "./compare.css";

const SIDES: Side[] = ["left", "right"];

export default function Scanning(p: { state: AppState; dispatch: Dispatch<Action> }) {
  const api = useApi();
  const { comparing, scan } = p.state;
  if (comparing === null) return null;
  const { sides } = comparing;
  return (
    <div className="scanning">
      <h1>
        {sides.left.device.name} → {sides.right.device.name}
      </h1>
      {SIDES.map((side) => {
        const { device, path } = sides[side];
        const network = device.kind === "network" || isUncPath(path);
        return <p key={side}>{scanLine(device.name, scan[side], network)}</p>;
      })}
      <div className="scanning-actions">
        <Button variant="secondary" onClick={() => cancelCompare(api, p.dispatch)}>
          Cancel
        </Button>
      </div>
    </div>
  );
}
