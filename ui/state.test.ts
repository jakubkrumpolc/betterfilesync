import { describe, expect, test } from "vitest";
import type { FolderStatus } from "./bindings/FolderStatus";
import { fixtureCompare, fixtureLeftStatus, fixtureRecent, fixtureRightStatus, samsung } from "./demo/fixtures";
import { type AppState, type PanelState, initialState, reducer, sideNames } from "./state";

test("goTo switches the view", () => {
  expect(initialState.view).toEqual({ name: "start" });
  const s = reducer(initialState, { type: "goTo", view: { name: "comparing" } });
  expect(s.view).toEqual({ name: "comparing" });
});

test("openChooser sets the chooser and closeChooser clears it", () => {
  const open = reducer(initialState, { type: "openChooser", side: "right" });
  expect(open.chooser).toBe("right");
  expect(reducer(open, { type: "closeChooser" }).chooser).toBeNull();
});

test("setBanner(null) clears the banner", () => {
  const s = reducer(initialState, { type: "setBanner", text: "Something happened." });
  expect(s.banner).toBe("Something happened.");
  expect(reducer(s, { type: "setBanner", text: null }).banner).toBeNull();
});

test("settings open and close", () => {
  const s = reducer(initialState, { type: "openSettings" });
  expect(s.settingsOpen).toBe(true);
  expect(reducer(s, { type: "closeSettings" }).settingsOpen).toBe(false);
});

test("sideNames are the device names", () => {
  expect(sideNames(fixtureCompare)).toEqual({ left: "Samsung T7", right: "HOMENAS" });
});

const checking = (path: string): PanelState => ({
  path,
  status: { type: "checking" },
  memo: null,
  recentId: null,
  recentSide: null,
});
const withPanels = (left: PanelState, right: PanelState): AppState => ({
  ...initialState,
  panels: { left, right },
});
const unreachable = (path: string) => ({
  type: "unreachable" as const,
  path,
  reason: { type: "timedOut" as const },
  server: null,
});

test("folderChecked fills the panel that still has that path, and remembers the device", () => {
  const s = reducer(withPanels(checking("E:\\Projects\\Website"), checking("D:\\x")), {
    type: "folderChecked",
    path: "E:\\Projects\\Website",
    status: fixtureLeftStatus,
  });
  expect(s.panels.left.status).toEqual(fixtureLeftStatus);
  expect(s.panels.left.memo).toEqual({ kind: "external", name: "Samsung T7" });
  expect(s.panels.right.status).toEqual({ type: "checking" });
});

test("a late reply for an old path does not overwrite the new one", () => {
  const before = withPanels(checking("D:\\new"), checking("D:\\x"));
  const after = reducer(before, {
    type: "folderChecked",
    path: "E:\\old",
    status: fixtureLeftStatus,
  });
  expect(after).toBe(before);
});

test("a reply that arrives after a swap lands on the side the path moved to", () => {
  let s = withPanels(checking("E:\\a"), checking("\\\\HOMENAS\\b"));
  s = reducer(s, { type: "swapPanels" });
  s = reducer(s, { type: "folderChecked", path: "E:\\a", status: fixtureLeftStatus });
  s = reducer(s, { type: "folderChecked", path: "\\\\HOMENAS\\b", status: fixtureRightStatus });
  expect(s.panels.right.status).toEqual(fixtureLeftStatus);
  expect(s.panels.left.status).toEqual(fixtureRightStatus);
});

test("swapPanels exchanges the panels, each keeping its link to Recent", () => {
  const a: PanelState = { ...checking("A"), recentId: "r1", recentSide: "left" };
  const s = reducer(withPanels(a, checking("B")), { type: "swapPanels" });
  expect(s.panels.left.path).toBe("B");
  expect(s.panels.right).toEqual(a);
});

test("a chosen folder and a swap count as picks; answers and relocation don't", () => {
  let s = withPanels(checking("A"), checking("B"));
  s = reducer(s, { type: "setPanel", side: "left", panel: checking("A") });
  expect(s.picks).toEqual({ left: 1, right: 0 });
  s = reducer(s, { type: "swapPanels" });
  expect(s.picks).toEqual({ left: 2, right: 1 });
  s = reducer(s, { type: "folderChecked", path: "A", status: unreachable("A") });
  s = reducer(s, { type: "locatePanel", side: "left", path: "F:" });
  expect(s.picks).toEqual({ left: 2, right: 1 });
  expect(s.panels.left).toMatchObject({ path: "F:", status: { type: "checking" } });
});

test("setPanel, setMode and loadRecent", () => {
  let s = reducer(initialState, { type: "setPanel", side: "right", panel: checking("Z:\\") });
  expect(s.panels.right.path).toBe("Z:\\");
  s = reducer(s, { type: "setMode", mode: "twoWay" });
  expect(s.mode).toBe("twoWay");
  s = reducer(s, { type: "loadRecent", recent: fixtureRecent });
  expect(s.recent).toBe(fixtureRecent);
});

test("compareStarted switches to the comparing view and clears the old result", () => {
  const s = reducer(
    { ...initialState, banner: "old", compare: fixtureCompare, scan: { left: 5 } },
    { type: "compareStarted", run: 1, sides: fixtureCompare.sides },
  );
  expect(s.view).toEqual({ name: "comparing" });
  expect(s.comparing).toEqual({ run: 1, sides: fixtureCompare.sides });
  expect(s.banner).toBeNull();
  expect(s.compare).toBeNull();
  expect(s.scan).toEqual({});
});

test("an unreachable reply keeps the remembered device", () => {
  const left = { ...checking("E:\\x"), memo: fixtureLeftStatus.type === "ready" ? fixtureLeftStatus.device : null };
  const s = reducer(withPanels(left, checking("D:")), {
    type: "folderChecked",
    path: "E:\\x",
    status: unreachable("E:\\x"),
  });
  expect(s.panels.left.memo?.name).toBe("Samsung T7");
});

const onScreen = {
  ...initialState,
  view: { name: "compare" as const },
  compare: fixtureCompare,
  comparing: { run: 2, sides: fixtureCompare.sides },
  rowsByParent: { "": fixtureCompare.rows },
  expanded: ["", "assets"],
};

test("a new review closes the removal question, which was about the old numbers", () => {
  const review = { ...fixtureCompare.review, deletedOnRight: 1 };
  const s = reducer(
    { ...onScreen, confirming: true },
    { type: "reviewUpdated", run: 2, result: { review, rows: [], recentProblem: null } },
  );
  expect(s.compare?.review).toBe(review);
  expect(s.confirming).toBe(false);
});

test("a new review replaces the rows of every folder it returns, if still expanded", () => {
  const rows = [fixtureCompare.rows[0]];
  const s = reducer(onScreen, {
    type: "reviewUpdated",
    run: 2,
    result: {
      review: fixtureCompare.review,
      rows: [
        { parent: "", rows },
        { parent: "assets", rows },
        { parent: "collapsed", rows },
      ],
      recentProblem: null,
    },
  });
  expect(s.rowsByParent).toEqual({ "": rows, assets: rows });
});

test("answers about an earlier compare are dropped", () => {
  const result = { review: { ...fixtureCompare.review, deletedOnRight: 1 }, rows: [], recentProblem: null };
  expect(reducer(onScreen, { type: "reviewUpdated", run: 1, result })).toBe(onScreen);
  expect(reducer(onScreen, { type: "rowsLoaded", run: 1, parent: "assets", rows: [] })).toBe(
    onScreen,
  );
  expect(reducer(onScreen, { type: "rowsFailed", run: 1, parent: "assets" })).toBe(onScreen);
  expect(reducer(onScreen, { type: "alwaysLeftOut", run: 1, key: "assets" })).toBe(onScreen);
});

test("a sync outcome only counts while syncing", () => {
  const before = { ...initialState, compare: fixtureCompare };
  const after = reducer(before, {
    type: "syncOutcome",
    outcome: { type: "folderGone", side: "left" },
  });
  expect(after).toBe(before);
});

test("a problem with Recent stays until the next compare", () => {
  const change = (s: AppState, recentProblem: string | null) => {
    const result = { review: fixtureCompare.review, rows: [], recentProblem };
    return reducer(s, { type: "reviewUpdated", run: 2, result });
  };
  const s = change(onScreen, "disk full");
  expect(s.compare?.recentProblem).toBe("disk full");
  // A change that isn't saved says nothing about it.
  expect(change(s, null).compare?.recentProblem).toBe("disk full");
});

describe("old versions", () => {
  const panel = (path: string | null): PanelState => ({
    path,
    status: path === null ? { type: "empty" } : { type: "checking" },
    memo: null,
    recentId: null,
    recentSide: null,
  });
  const overwriting = (left: string | null, right: string | null): AppState => ({
    ...initialState,
    panels: { left: panel(left), right: panel(right) },
    options: { keepOld: false, checkCopies: true },
  });

  test("are kept again once a folder of the pair is another one", () => {
    const pick = (s: AppState, path: string) =>
      reducer(s, { type: "setPanel", side: "right", panel: panel(path) }).options;
    expect(pick(overwriting("E:\\a", "F:\\a"), "G:\\a")).toEqual({ keepOld: true, checkCopies: true });
    // The same folder looked at again, or the pair's first two folders.
    expect(pick(overwriting("E:\\a", "F:\\a"), "F:\\a").keepOld).toBe(false);
    expect(pick(overwriting("E:\\a", null), "F:\\a").keepOld).toBe(false);
  });

  test("are kept again after a swap, which overwrites the other folder", () => {
    const swapped = reducer(overwriting("E:\\a", "F:\\a"), { type: "swapPanels" });
    expect(swapped.options.keepOld).toBe(true);
  });

  test("a Recent pair from an earlier version keeps them", () => {
    const [entry] = fixtureRecent;
    const s = reducer(overwriting(null, null), {
      type: "openRecent",
      entry: { ...entry, options: null },
      compare: false,
    });
    expect(s.options).toEqual({ keepOld: true, checkCopies: true });
    const again = reducer(s, {
      type: "openRecent",
      entry: { ...entry, options: { keepOld: false, checkCopies: false } },
      compare: false,
    });
    expect(again.options).toEqual({ keepOld: false, checkCopies: false });
  });

  test("the saved check doesn't undo a choice", () => {
    const s = reducer(overwriting(null, null), { type: "settingsLoaded", checkCopies: false });
    expect(s.options).toEqual({ keepOld: false, checkCopies: true });
  });

  const ready = (path: string, place: string): FolderStatus => ({
    type: "ready",
    path,
    place,
    device: samsung,
    space: null,
  });
  const check = (s: AppState, place: string) =>
    reducer(s, { type: "folderChecked", path: "F:\\a", status: ready("F:\\a", place) });

  test("are kept again when another drive has got the letter", () => {
    const first = check(overwriting("E:\\a", "F:\\a"), "disk 1");
    expect(first.options.keepOld).toBe(false);
    // Looked at again after a transfer: still the same one.
    const same = check(reducer(first, { type: "newTransfer" }), "disk 1");
    expect(same.options.keepOld).toBe(false);
    expect(same.banner).toBeNull();
    const other = check(reducer(same, { type: "newTransfer" }), "disk 2");
    expect(other.options.keepOld).toBe(true);
    expect(other.banner).toBe(
      "The To folder is on a different drive now. Old versions will be kept unless you choose Overwrite again.",
    );
    // Chosen again, it holds for the new one.
    const again = reducer(other, { type: "setOptions", options: { keepOld: false } });
    expect(check(again, "disk 2").options.keepOld).toBe(false);
    // Picked again under the same path.
    const picked = { ...panel("F:\\a"), status: ready("F:\\a", "disk 3") };
    const s = reducer(again, { type: "setPanel", side: "right", panel: picked });
    expect(s.options.keepOld).toBe(true);
  });

  test("Compare again doesn't start on another drive", () => {
    const [pair] = fixtureRecent;
    const path = "F:\\a";
    const entry = {
      ...pair,
      right: { ...pair.right, path, place: "disk 1" },
      options: { keepOld: false, checkCopies: false },
    };
    const s = reducer(initialState, { type: "openRecent", entry, compare: true });
    expect(check(s, "disk 1").compareWhenReady).toBe(true);
    const other = check(s, "disk 2");
    expect(other.compareWhenReady).toBe(false);
    expect(other.options.keepOld).toBe(true);
  });

  test("a drive swapped just before the compare is found by the compare", () => {
    const sides = fixtureCompare.sides;
    const s = reducer(overwriting("E:\\a", "F:\\a"), { type: "compareStarted", run: 7, sides });
    const back = reducer(s, {
      type: "compared",
      run: 7,
      outcome: { type: "otherDrive", side: "right" },
    });
    expect(back.view).toEqual({ name: "start" });
    expect(back.options.keepOld).toBe(true);
    expect(back.panels.right.status).toEqual({ type: "checking" });
    expect(back.banner).toMatch(/^The To folder is on a different drive now\./);
  });
});
