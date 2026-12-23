import type { Mode } from "../bindings/Mode";
import type { SpaceView } from "../bindings/SpaceView";
import type { PanelState } from "../state";
import { fmtBytes } from "./format";

export function modeLabel(m: Mode): string {
  switch (m) {
    case "mirror":
      return "Mirror";
    case "twoWay":
      return "Two-way";
    case "update":
      return "Update";
  }
}

export function modeSentence(m: Mode): string {
  switch (m) {
    case "mirror":
      return "The right side becomes an exact copy of the left.";
    case "update":
      return "New and newer files are copied to the right. Nothing is removed.";
    case "twoWay":
      return "Changes on either side are copied to the other.";
  }
}

/** `\\server\share` and anything below it. */
export const isUncPath = (s: string | null): boolean => /^\\\\[^\\]+\\[^\\]+/.test(s ?? "");

/** `\\HOMENAS\Backup` is on the server HOMENAS. */
function serverOfPath(path: string): string {
  return path.slice(2).split("\\")[0];
}

export const NETWORK_PATH_HINT =
  "Type a path that starts with \\\\, such as \\\\HOMENAS\\Backup.";

/** The second line of a drive in the folder chooser. */
export const tileSpaceText = (space: SpaceView | null): string =>
  space ? `${fmtBytes(space.free)} free` : "Network";

const PASSWORD_HINT =
  "If it needs a password, open it in File Explorer once, then click Check again.";

/** What a folder panel says about its folder when it is not showing one. */
export function panelStatusText(panel: PanelState): { title: string; hint: string | null } {
  const status = panel.status;
  const plain = (title: string) => ({ title, hint: null });
  if (status.type === "empty") return plain("Choose a folder");
  if (status.type === "checking") {
    if (panel.path !== null && isUncPath(panel.path)) return plain(`Waking ${serverOfPath(panel.path)}…`);
    if (panel.memo && panel.memo.kind !== "internal") return plain(`Waking ${panel.memo.name}…`);
    return plain("Checking…");
  }
  if (status.type === "ready") return plain(status.path);
  const uncHint = isUncPath(status.path) ? PASSWORD_HINT : null;
  switch (status.reason.type) {
    case "notConnected":
      return plain(`${panel.memo?.name ?? "This drive"} isn't connected.`);
    case "notFound":
      return plain("This folder can't be found.");
    case "notAFolder":
      return plain("That's a file, not a folder.");
    case "noAccess":
      return { title: "FileSync isn't allowed to open this folder.", hint: uncHint };
    case "cantReach":
      return { title: `Can't reach ${status.server ?? status.path}.`, hint: uncHint };
    case "timedOut":
      return plain(`${status.server ?? status.path} didn't answer within 60 seconds.`);
    case "other":
      return plain(`Can't open this folder: ${status.reason.detail}`);
  }
}
