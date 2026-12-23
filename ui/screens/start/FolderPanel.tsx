import type { DeviceKind } from "../../bindings/DeviceKind";
import type { Side } from "../../bindings/Side";
import { Bar, Button } from "../../components/controls";
import { Icon, type IconName } from "../../components/Icon";
import { fmtBytes, middleTruncate } from "../../lib/format";
import { isUncPath, panelStatusText } from "../../lib/text";
import type { PanelState } from "../../state";

export const DEVICE_ICONS: Record<DeviceKind, IconName> = {
  internal: "pc",
  external: "drive",
  network: "server",
};

function iconOf(panel: PanelState): IconName {
  if (panel.status.type === "ready") return DEVICE_ICONS[panel.status.device.kind];
  if (panel.memo) return DEVICE_ICONS[panel.memo.kind];
  if (panel.path === null) return "folder";
  return isUncPath(panel.path) ? "server" : "drive";
}

function PathLine({ path }: { path: string }) {
  return (
    <div className="path panel-path" title={path}>
      {middleTruncate(path, 48)}
    </div>
  );
}

export default function FolderPanel(p: {
  side: Side;
  caption: string;
  panel: PanelState;
  dropActive: boolean;
  /** A file was just dropped here. */
  fileRefused: boolean;
  onChooseFolder(): void;
  onCheckAgain(): void;
}) {
  const { status, path } = p.panel;
  const ready = status.type === "ready" ? status : null;
  const space = ready?.space ?? null;
  const text = ready ? null : panelStatusText(p.panel);
  return (
    <div
      className={p.dropActive ? "panel drop" : "panel"}
      role="group"
      aria-label={p.caption}
      data-drop-side={p.side}
    >
      <div className="panel-cap">{p.caption}</div>
      <div className="panel-dev">
        <div className="panel-ico">
          <Icon name={iconOf(p.panel)} />
        </div>
        <div className="panel-text">
          {ready ? (
            <>
              <div className="panel-name">{ready.device.name}</div>
              <PathLine path={ready.path} />
            </>
          ) : (
            <>
              <div className="panel-title">{text!.title}</div>
              {path !== null && <PathLine path={path} />}
              {text!.hint && <div className="panel-hint">{text!.hint}</div>}
            </>
          )}
        </div>
      </div>
      <div className="panel-space">
        {space && <Bar height={4} fraction={(space.total - space.free) / space.total} />}
      </div>
      <div className="panel-meta">
        <span>{space && `${fmtBytes(space.free)} free of ${fmtBytes(space.total)}`}</span>
        <span className="panel-links">
          {status.type === "unreachable" && (
            <Button variant="link" onClick={p.onCheckAgain}>
              Check again
            </Button>
          )}
          <Button variant="link" onClick={p.onChooseFolder}>
            {status.type === "empty" ? "Choose folder" : "Change folder"}
          </Button>
        </span>
      </div>
      {p.fileRefused && (
        <div className="panel-note" role="status">
          Drop a folder, not a file.
        </div>
      )}
    </div>
  );
}
