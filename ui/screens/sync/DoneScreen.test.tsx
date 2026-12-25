import { act, cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import App from "../../App";
import type { Api } from "../../api";
import type { EjectOutcome } from "../../bindings/EjectOutcome";
import type { LiveFolderView } from "../../bindings/LiveFolderView";
import type { ProblemView } from "../../bindings/ProblemView";
import type { ReportView } from "../../bindings/ReportView";
import type { SyncOutcome } from "../../bindings/SyncOutcome";
import { fixtureLeftStatus, fixtureReport } from "../../demo/fixtures";
import type { AppState } from "../../state";
import { makeFakeApi } from "../../test/fakeApi";
import { stubMatchMedia } from "../../test/stubs";
import { compared, panels } from "../compare/states";

beforeEach(() => {
  stubMatchMedia();
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const inUse = (n: number): ProblemView[] =>
  Array.from({ length: n }, (_, i) => ({
    path: `docs\\file-${i + 1}.txt`,
    kind: "inUse",
    detail: `detail ${i + 1}`,
  }));

const finished = (report: Partial<ReportView> = {}): AppState => ({
  ...compared(),
  view: { name: "done" },
  report: { ...fixtureReport, problems: [], restoreSides: ["right"], externalSides: [], ...report },
});

async function show(initial: AppState, overrides: Partial<Api> = {}) {
  const api = makeFakeApi(overrides);
  render(
    <StrictMode>
      <App api={api} initial={initial} />
    </StrictMode>,
  );
  await act(async () => {});
  return api;
}

const main = () => screen.getByRole("main");
const button = (name: string) => screen.getByRole("button", { name });
const queryButton = (name: string) => screen.queryByRole("button", { name });
const LINE = "Done. 1,185 files copied, 6 removed (restorable for 30 days).";

test("shows line, problems and buttons", async () => {
  const api = await show(finished({ problems: inUse(7), stateError: "disk error" }));
  expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(LINE);
  expect(
    screen.getByText("7 files were skipped because another program is using them"),
  ).toBeInTheDocument();
  expect(screen.getByText("docs\\file-5.txt")).toHaveAttribute("title", "detail 5");
  expect(screen.queryByText("docs\\file-6.txt")).not.toBeInTheDocument();
  await userEvent.click(button("Show all"));
  expect(screen.getByText("docs\\file-7.txt")).toBeInTheDocument();
  await userEvent.click(button("Show fewer"));
  expect(screen.queryByText("docs\\file-6.txt")).not.toBeInTheDocument();
  expect(
    screen.getByText(
      "FastFileSync couldn't save what was synced, so the next compare may show some of these changes again.",
    ),
  ).toBeInTheDocument();

  await userEvent.click(button("Open log"));
  expect(api.openLog).toHaveBeenCalledTimes(1);
  await userEvent.click(button("Open restore folder"));
  expect(api.openRestoreFolder).toHaveBeenCalledWith("right");
  expect(button("New transfer")).toHaveClass("btn-primary");
});

/** The number tiles, as "label: value, the line below it". */
const tiles = () =>
  [...document.querySelectorAll(".stat")].map((el) => {
    const [label, ...rest] = [...el.children].map((c) => c.textContent);
    return `${label}: ${rest.join(", ")}`;
  });

test("sums up size, files, time and speed", async () => {
  await show(finished({ bytesCopied: 18.3e9, seconds: 164.2, activeSeconds: 164 }));
  expect(tiles()).toEqual([
    "Copied: 18.3 GB",
    "Files copied: 1,185",
    "Time taken: 2 min 44 s",
    "Average speed: 112 MB/s",
  ]);
});

test("a time that leaves out pauses says so", async () => {
  await show(finished({ bytesCopied: 1e9, seconds: 600, activeSeconds: 100 }));
  expect(tiles()).toContain("Time taken: 1 min 40 s, without pauses");
  expect(tiles()).toContain("Average speed: 10 MB/s");
});

test("a sync that copied nothing shows no size or speed", async () => {
  const counts = { ...fixtureReport.counts, copied: 0, removed: 3 };
  await show(finished({ counts, bytesCopied: 0, seconds: 0.2, activeSeconds: 0.2 }));
  expect(tiles()).toEqual(["Time taken: Under 1 s"]);
});

test("the graph shows once there is a curve", async () => {
  const speed = (bytes: number[]) => ({
    syncSpeed: vi.fn(async () => ({ bucketSeconds: 1, bytes })),
  });
  await show(finished(), speed([1e6, 2e6]));
  expect(screen.queryByRole("img", { name: /^Speed over/ })).not.toBeInTheDocument();
  cleanup();
  await show(finished(), speed([1e6, 2e6, 3e6]));
  expect(screen.getByRole("img", { name: /^Speed over 3 s/ })).toBeInTheDocument();
});

test("the tab and the open folders stay when the sync ends", async () => {
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(300);
  let end!: (o: SyncOutcome) => void;
  const row = (path: string, level: number, open: boolean): LiveFolderView => ({
    path,
    name: path.slice(path.lastIndexOf("\\") + 1),
    level,
    looseFiles: false,
    hasSubfolders: level === 1,
    open,
    files: 1,
    filesDone: 1,
    bytes: 1,
    bytesDone: 1,
    problems: 0,
    state: "done",
  });
  const syncFolders = vi.fn(async (expanded: string[]) => {
    const open = expanded.includes("assets");
    const rows = [row("assets", 1, open), ...(open ? [row("assets\\img", 2, false)] : [])];
    return { rows, total: rows.length };
  });
  await show(compared(), {
    syncFolders,
    startSync: vi.fn(() => new Promise<SyncOutcome>((resolve) => (end = resolve))),
  });
  await userEvent.click(button("Sync"));
  await act(async () => {});
  await userEvent.click(button("Expand assets"));
  await act(async () => {});
  const folders = screen.getByRole("table", { name: "Folders" });
  expect(within(folders).getByText("img")).toBeInTheDocument();
  await act(async () => end({ type: "done", report: { ...fixtureReport } }));
  expect(main()).toHaveAttribute("data-view", "done");
  // The same list, not one that starts over.
  expect(screen.getByRole("table", { name: "Folders" })).toBe(folders);
  expect(within(folders).getByText("img")).toBeInTheDocument();
});

test("no log and nothing restorable: only New transfer", async () => {
  await show(finished({ hasLog: false, restoreSides: [] }));
  expect(queryButton("Open log")).not.toBeInTheDocument();
  expect(queryButton("Open restore folder")).not.toBeInTheDocument();
  expect(queryButton("Show all")).not.toBeInTheDocument();
  expect(button("New transfer")).toBeInTheDocument();
});

test("thousands of skipped files are capped", async () => {
  await show(finished({ problems: inUse(5000) }));
  await userEvent.click(button("Show all"));
  expect(screen.getAllByRole("listitem")).toHaveLength(500);
  expect(screen.getByText("And 4,500 more, listed in the log.")).toBeInTheDocument();
});

test("two restore sides name their devices", async () => {
  const api = await show(finished({ restoreSides: ["left", "right"] }));
  await userEvent.click(button("Open restore folder on Samsung T7"));
  await userEvent.click(button("Open restore folder on HOMENAS"));
  expect(vi.mocked(api.openRestoreFolder).mock.calls).toEqual([["left"], ["right"]]);
});

test("a folder or log that can't be opened says so", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const fail = () => Promise.reject(new Error("no"));
  await show(finished(), { openLog: vi.fn(fail), openRestoreFolder: vi.fn(fail) });
  await userEvent.click(button("Open log"));
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't open the log.");
  await userEvent.click(button("Open restore folder"));
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't open the restore folder.");
});

test("notifies when unfocused", async () => {
  vi.mocked(document.hasFocus).mockReturnValue(false);
  const api = await show(finished());
  expect(api.notify).toHaveBeenCalledTimes(1);
  expect(api.notify).toHaveBeenCalledWith(LINE);
});

test("does not notify when focused", async () => {
  const api = await show(finished());
  expect(api.notify).not.toHaveBeenCalled();
});

test("new transfer goes to start keeping panels", async () => {
  const api = await show(finished());
  expect(api.inspectFolder).not.toHaveBeenCalled();
  await userEvent.click(button("New transfer"));
  expect(main()).toHaveAttribute("data-view", "start");
  expect(api.inspectFolder).toHaveBeenCalledWith(panels.left.path);
  expect(api.inspectFolder).toHaveBeenCalledWith(panels.right.path);
  expect(screen.getByRole("group", { name: "From" })).toHaveTextContent(panels.left.path!);
});

test("moved and checked files have their numbers", async () => {
  const counts = { ...fixtureReport.counts, copied: 3, replaced: 1, moved: 240 };
  await show(finished({ counts, checked: 4 }));
  expect(tiles()).toContain("Files copied: 4, all checked");
  expect(tiles()).toContain("Files moved: 240");
  cleanup();
  await show(finished({ counts, checked: 3 }));
  expect(tiles()).toContain("Files copied: 4, 3 checked");
  cleanup();
  await show(finished({ counts, checked: 244 }));
  expect(tiles()).toContain("Files copied: 4, all checked");
  expect(tiles()).toContain("Files moved: 240, all checked");
});

test("a few bytes in no time have no average speed", async () => {
  await show(finished({ bytesCopied: 3, seconds: 0.4, activeSeconds: 0.4 }));
  expect(tiles()).toContain("Time taken: Under 1 s");
  expect(tiles().join()).not.toContain("Average speed");
});

test("an external drive can be removed safely", async () => {
  let answer!: (o: EjectOutcome) => void;
  const ejectDrive = vi.fn(() => new Promise<EjectOutcome>((r) => (answer = r)));
  await show(finished({ externalSides: ["left"] }), { ejectDrive });
  await userEvent.click(button("Safely remove Samsung T7"));
  expect(ejectDrive).toHaveBeenCalledExactlyOnceWith("left");
  expect(button("Removing Samsung T7…")).toBeDisabled();

  await act(async () => answer({ type: "inUse" }));
  expect(screen.getByRole("alert")).toHaveTextContent("Another program is still using Samsung T7.");
  await userEvent.click(button("Safely remove Samsung T7"));
  expect(screen.queryByRole("alert")).toBeNull();
  await act(async () => answer({ type: "removed" }));
  expect(screen.getByRole("status")).toHaveTextContent("You can unplug Samsung T7 now.");
  expect(queryButton("Safely remove Samsung T7")).toBeNull();
  // The old files are on the other side.
  expect(button("Open restore folder")).toBeInTheDocument();
});

test("New transfer waits for the answer about the drive", async () => {
  await show(finished({ externalSides: ["left"] }), { ejectDrive: vi.fn(() => new Promise<EjectOutcome>(() => {})) });
  await userEvent.click(button("Safely remove Samsung T7"));
  expect(button("New transfer")).toBeDisabled();
});

test("a drive that is back can be removed again", async () => {
  const inspectFolder = vi.fn<Api["inspectFolder"]>();
  const api = await show(finished({ externalSides: ["left"] }), { inspectFolder });
  await userEvent.click(button("Safely remove Samsung T7"));
  const path = panels.left.path!;
  inspectFolder.mockResolvedValue({ type: "unreachable", path, reason: { type: "notConnected" }, server: null });
  await act(async () => api.emit.drivesChanged());
  expect(screen.getByRole("status")).toHaveTextContent("You can unplug Samsung T7 now.");
  inspectFolder.mockResolvedValue(fixtureLeftStatus);
  await act(async () => api.emit.drivesChanged());
  expect(screen.getByRole("status")).toBeEmptyDOMElement();
  expect(button("Safely remove Samsung T7")).toBeEnabled();
});

test("removing one drive can take the other with it", async () => {
  // Two partitions of one disk.
  const path = panels.right.path!;
  const gone = { type: "unreachable" as const, path, reason: { type: "notConnected" as const }, server: null };
  await show(finished({ externalSides: ["left", "right"] }), { inspectFolder: vi.fn(async () => gone) });
  await userEvent.click(button("Safely remove Samsung T7"));
  await act(async () => {});
  expect(screen.getByRole("status")).toHaveTextContent("You can unplug Samsung T7 and HOMENAS now.");
  expect(queryButton("Safely remove HOMENAS")).toBeNull();
});

test("a later problem doesn't hide that a drive can be unplugged", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  await show(finished({ externalSides: ["left"] }), { openLog: vi.fn(() => Promise.reject("no")) });
  await userEvent.click(button("Safely remove Samsung T7"));
  await userEvent.click(button("Open log"));
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't open the log.");
  expect(screen.getByRole("status")).toHaveTextContent("You can unplug Samsung T7 now.");
});

test("a removed drive's restore folder can't be opened", async () => {
  const state = finished({ externalSides: ["left"], restoreSides: ["right"] });
  const { sides } = state.compare!;
  // Both folders are on the same drive.
  state.compare!.sides = { ...sides, right: { ...sides.right, device: sides.left.device } };
  await show(state);
  await userEvent.click(button("Safely remove Samsung T7"));
  expect(queryButton("Open restore folder")).toBeNull();
});
