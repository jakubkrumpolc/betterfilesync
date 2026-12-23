import type { Category } from "./bindings/Category";
import type { CompareView } from "./bindings/CompareView";
import type { DeviceView } from "./bindings/DeviceView";
import type { FolderRowView } from "./bindings/FolderRowView";
import type { FolderStatus } from "./bindings/FolderStatus";
import type { Mode } from "./bindings/Mode";
import type { ProgressView } from "./bindings/ProgressView";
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
}

export type Action =
  | { type: "goTo"; view: View }
  | { type: "setBanner"; text: string | null }
  | { type: "openSettings" }
  | { type: "closeSettings" }
  | { type: "openChooser"; side: Side }
  | { type: "closeChooser" };
// Later tasks add their own variants to this union.

const emptyPanel: PanelState = { path: null, status: { type: "empty" }, memo: null, recentId: null };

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
  }
}

/** Device names, for every sentence that names a side. */
export function sideNames(c: CompareView): Sides<string> {
  return { left: c.sides.left.device.name, right: c.sides.right.device.name };
}
