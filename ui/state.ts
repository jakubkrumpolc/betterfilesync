import type { Category } from "./bindings/Category";
import type { CompareView } from "./bindings/CompareView";
import type { DeviceView } from "./bindings/DeviceView";
import type { FolderRowView } from "./bindings/FolderRowView";
import type { FolderStatus } from "./bindings/FolderStatus";
import type { Mode } from "./bindings/Mode";
import type { ProgressView } from "./bindings/ProgressView";
import type { RecentView } from "./bindings/RecentView";
import type { ReportView } from "./bindings/ReportView";
import type { Side } from "./bindings/Side";
import type { Sides } from "./bindings/Sides";

export type View =
  | { name: "start" }
  | { name: "comparing" }
  | { name: "compare" }
  | { name: "files"; categories: Category[]; title: string }
  | { name: "syncing" }
  | { name: "done" };

export type PanelState = {
  path: string | null;
  status: { type: "empty" } | { type: "checking" } | FolderStatus;
  memo: DeviceView | null;
  recentId: string | null;
  /** Which side of the Recent entry this panel came from; a swap takes it along. */
  recentSide: Side | null;
};

export interface AppState {
  view: View;
  panels: Sides<PanelState>;
  mode: Mode;
  compare: CompareView | null;
  rowsByParent: Record<string, FolderRowView[]>;
  expanded: string[];
  progress: ProgressView | null;
  report: ReportView | null;
  banner: string | null;
  settingsOpen: boolean;
  chooser: Side | null;
  scan: Partial<Record<Side, number>>;
  recent: RecentView[];
  /** How often each side was given a folder or swapped; a pending drop watches it. */
  picks: Sides<number>;
}

export type Action =
  | { type: "goTo"; view: View }
  | { type: "setBanner"; text: string | null }
  | { type: "openSettings" }
  | { type: "closeSettings" }
  | { type: "openChooser"; side: Side }
  | { type: "closeChooser" }
  | { type: "setPanel"; side: Side; panel: PanelState }
  /** The answer to `inspectFolder(path)`; `path` is the path that was asked about. */
  | { type: "folderChecked"; path: string; status: FolderStatus }
  /** Recent found the drive a panel was waiting for. Not a pick. */
  | { type: "locatePanel"; side: Side; path: string }
  | { type: "swapPanels" }
  | { type: "setMode"; mode: Mode }
  | { type: "loadRecent"; recent: RecentView[] }
  | { type: "compareStarted" };
// Later tasks add their own variants to this union.

const emptyPanel: PanelState = {
  path: null,
  status: { type: "empty" },
  memo: null,
  recentId: null,
  recentSide: null,
};

export const initialState: AppState = {
  view: { name: "start" },
  panels: { left: emptyPanel, right: emptyPanel },
  mode: "update",
  compare: null,
  rowsByParent: {},
  expanded: [""],
  progress: null,
  report: null,
  banner: null,
  settingsOpen: false,
  chooser: null,
  scan: {},
  recent: [],
  picks: { left: 0, right: 0 },
};

export function reducer(s: AppState, a: Action): AppState {
  switch (a.type) {
    case "goTo":
      return { ...s, view: a.view };
    case "setBanner":
      return { ...s, banner: a.text };
    case "openSettings":
      return { ...s, settingsOpen: true };
    case "closeSettings":
      return { ...s, settingsOpen: false };
    case "openChooser":
      return { ...s, chooser: a.side };
    case "closeChooser":
      return { ...s, chooser: null };
    case "setPanel":
      return {
        ...s,
        panels: { ...s.panels, [a.side]: a.panel },
        picks: { ...s.picks, [a.side]: s.picks[a.side] + 1 },
      };
    case "folderChecked":
      return applyFolderChecked(s, a.path, a.status);
    case "swapPanels":
      return {
        ...s,
        panels: { left: s.panels.right, right: s.panels.left },
        picks: { left: s.picks.left + 1, right: s.picks.right + 1 },
      };
    case "locatePanel": {
      const panel: PanelState = {
        ...s.panels[a.side],
        path: a.path,
        status: { type: "checking" },
      };
      return { ...s, panels: { ...s.panels, [a.side]: panel } };
    }
    case "setMode":
      return { ...s, mode: a.mode };
    case "loadRecent":
      return { ...s, recent: a.recent };
    case "compareStarted":
      return { ...s, view: { name: "comparing" }, banner: null, compare: null, scan: {} };
  }
}

/**
 * An inspection can take a minute, so by the time it answers the panel may
 * hold another path, or sit on the other side after a swap. The answer goes
 * to whichever panel still has the path it was asked about, and is dropped
 * when there is none.
 */
function applyFolderChecked(s: AppState, path: string, status: FolderStatus): AppState {
  const fill = (p: PanelState): PanelState =>
    p.path === path ? { ...p, status, memo: status.type === "ready" ? status.device : p.memo } : p;
  const left = fill(s.panels.left);
  const right = fill(s.panels.right);
  if (left === s.panels.left && right === s.panels.right) return s;
  return { ...s, panels: { left, right } };
}

/** Device names, for every sentence that names a side. */
export function sideNames(c: CompareView): Sides<string> {
  return { left: c.sides.left.device.name, right: c.sides.right.device.name };
}
