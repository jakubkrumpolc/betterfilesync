// Test states only.
import type { CompareView } from "../../bindings/CompareView";
import type { Mode } from "../../bindings/Mode";
import type { ReviewView } from "../../bindings/ReviewView";
import {
  fixtureCompare,
  fixtureLeftStatus,
  fixtureRows,
  fixtureRightStatus,
  homenas,
  samsung,
} from "../../demo/fixtures";
import { type AppState, initialState, type PanelState } from "../../state";

const panel = (status: typeof fixtureLeftStatus): PanelState => ({
  path: status.type === "ready" ? status.path : null,
  status,
  memo: status.type === "ready" ? status.device : null,
  recentId: null,
  recentSide: null,
});

export const panels = { left: panel(fixtureLeftStatus), right: panel(fixtureRightStatus) };

export function compareView(review: Partial<ReviewView> = {}, mode: Mode = "mirror"): CompareView {
  return { ...fixtureCompare, mode, review: { ...fixtureCompare.review, ...review } };
}

/** The app on the Compare view. */
export function compared(review: Partial<ReviewView> = {}, mode: Mode = "mirror"): AppState {
  return {
    ...initialState,
    panels,
    mode,
    view: { name: "compare" },
    compare: compareView(review, mode),
    rowsByParent: { "": fixtureRows },
  };
}

/** The app on the Comparing view, waiting for compare number 0. */
export const comparing: AppState = {
  ...initialState,
  panels,
  view: { name: "comparing" },
  comparing: {
    run: 0,
    sides: {
      left: { path: "E:\\Projects\\Website", place: "samsung", device: samsung },
      right: { path: "\\\\HOMENAS\\Backup\\Website", place: "homenas", device: homenas },
    },
  },
};
