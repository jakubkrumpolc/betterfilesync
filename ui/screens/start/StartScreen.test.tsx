import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import App from "../../App";
import { type Api, ApiContext } from "../../api";
import type { FolderStatus } from "../../bindings/FolderStatus";
import type { RecentView } from "../../bindings/RecentView";
import {
  fixtureLeftStatus,
  fixtureRecent,
  fixtureRightStatus,
  fixtureSettings,
  homenas,
  samsung,
  thisPc,
} from "../../demo/fixtures";
import { type AppState, type PanelState, initialState } from "../../state";
import { makeFakeApi } from "../../test/fakeApi";
import StartScreen from "./StartScreen";

beforeEach(() => {
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

const readyPanel = (status: FolderStatus): PanelState => ({
  path: status.path,
  status,
  memo: status.type === "ready" ? status.device : null,
  recentId: null,
  recentSide: null,
});
const bothReady: AppState = {
  ...initialState,
  panels: { left: readyPanel(fixtureLeftStatus), right: readyPanel(fixtureRightStatus) },
};

function start(api: Api, initial: AppState = initialState) {
  return render(<App api={api} initial={initial} />);
}
/** The screen alone, with a spy for dispatch. */
function renderScreen(state: AppState, dispatch: () => void | unknown, api: Api = makeFakeApi()) {
  return render(
    <ApiContext.Provider value={api}>
      <StartScreen state={state} dispatch={dispatch as never} />
    </ApiContext.Provider>,
  );
}
const compareButton = () => screen.getByRole("button", { name: "Compare" });
/** Lets the subscriptions made in effects arrive. */
const settle = () => act(async () => {});
const panel = (name: "From" | "To") => within(screen.getByRole("group", { name }));

test("shows panels from inspected folders", async () => {
  start(makeFakeApi(), bothReady);
  await settle();
  expect(panel("From").getByText("Samsung T7")).toBeInTheDocument();
  expect(panel("From").getByText("412 GB free of 1 TB")).toBeInTheDocument();
  expect(panel("To").getByText("HOMENAS")).toBeInTheDocument();
  expect(panel("To").getByText("2.1 TB free of 4 TB")).toBeInTheDocument();
  expect(screen.getAllByRole("button", { name: "Change folder" })).toHaveLength(2);
});

test("an empty panel offers Choose folder, which asks for the chooser", async () => {
  const dispatch = vi.fn();
  renderScreen(initialState, dispatch);
  const links = screen.getAllByRole("button", { name: "Choose folder" });
  expect(links).toHaveLength(2);
  expect(screen.getAllByText("Choose a folder")).toHaveLength(2);
  await userEvent.click(links[1]);
  expect(dispatch).toHaveBeenCalledWith({ type: "openChooser", side: "right" });
});

test("Change folder asks for the chooser for its own side", async () => {
  const dispatch = vi.fn();
  renderScreen(bothReady, dispatch);
  await userEvent.click(screen.getAllByRole("button", { name: "Change folder" })[0]);
  expect(dispatch).toHaveBeenCalledWith({ type: "openChooser", side: "left" });
});

test("compare is disabled until both panels are ready", () => {
  const { unmount } = start(makeFakeApi());
  expect(compareButton()).toBeDisabled();
  unmount();
  start(makeFakeApi(), {
    ...bothReady,
    panels: { ...bothReady.panels, right: { ...bothReady.panels.right, status: { type: "checking" } } },
  });
  expect(compareButton()).toBeDisabled();
});

test("compare starts the comparison and shows the comparing view", async () => {
  const api = makeFakeApi({ startCompare: vi.fn(() => new Promise<never>(() => {})) });
  start(api, { ...bothReady, mode: "mirror" });
  await userEvent.click(compareButton());
  expect(api.startCompare).toHaveBeenCalledWith(
    "E:\\Projects\\Website",
    "\\\\HOMENAS\\Backup\\Website",
    "mirror",
    { keepOld: true, checkCopies: false },
    { left: "samsung/Website", right: "homenas/Website" },
  );
  expect(screen.getByRole("main")).toHaveAttribute("data-view", "comparing");
});

test("a rejected startCompare is not an unhandled rejection and returns to Start", async () => {
  const api = makeFakeApi({ startCompare: vi.fn().mockRejectedValue(new Error("boom")) });
  const log = vi.spyOn(console, "error").mockImplementation(() => {});
  start(api, bothReady);
  await userEvent.click(compareButton());
  await waitFor(() => expect(screen.getByRole("main")).toHaveAttribute("data-view", "start"));
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't start the comparison.");
  log.mockRestore();
});

test("mode switch changes the sentence", async () => {
  start(makeFakeApi(), { ...bothReady, mode: "mirror" });
  expect(screen.getByText("The right side becomes an exact copy of the left.")).toBeInTheDocument();
  await userEvent.click(screen.getByRole("radio", { name: "Two-way" }));
  expect(screen.getByText("Changes on either side are copied to the other.")).toBeInTheDocument();
  await userEvent.click(screen.getByRole("radio", { name: "Update" }));
  expect(
    screen.getByText("New and newer files are copied to the right. No files are removed."),
  ).toBeInTheDocument();
});

test("a fresh start is in Update mode", () => {
  start(makeFakeApi());
  expect(screen.getByRole("radio", { name: "Update" })).toBeChecked();
});

test("swap exchanges the panels", async () => {
  start(makeFakeApi(), bothReady);
  const panels = () => screen.getAllByRole("group");
  expect(within(panels()[0]).getByText("Samsung T7")).toBeInTheDocument();
  await userEvent.click(screen.getByRole("button", { name: "Swap From and To" }));
  expect(within(panels()[0]).getByText("HOMENAS")).toBeInTheDocument();
  expect(within(panels()[1]).getByText("Samsung T7")).toBeInTheDocument();
});

test("recent click fills panels and mode but never compares", async () => {
  const website: RecentView = {
    id: "w1",
    left: { device: samsung, place: "samsung/Website", path: "E:\\Projects\\Website", shortPath: "Website" },
    right: { device: homenas, place: "homenas/Website", path: "\\\\HOMENAS\\Backup\\Website", shortPath: "Website" },
    mode: "mirror",
    options: { keepOld: true, checkCopies: false },
    usedAtMs: Date.now(),
  };
  const api = makeFakeApi({
    recentList: vi.fn(async () => [website]),
    inspectFolder: vi.fn(async (p: string) => (p.startsWith("\\\\") ? fixtureRightStatus : fixtureLeftStatus)),
  });
  start(api);
  const row = await screen.findByRole("button", { name: /Samsung T7.*Website.*HOMENAS/ });
  await userEvent.click(row);
  await waitFor(() => expect(compareButton()).toBeEnabled());
  expect(api.inspectFolder).toHaveBeenCalledWith("E:\\Projects\\Website");
  expect(api.inspectFolder).toHaveBeenCalledWith("\\\\HOMENAS\\Backup\\Website");
  expect(screen.getByRole("radio", { name: "Mirror" })).toBeChecked();
  expect(api.startCompare).not.toHaveBeenCalled();
});

test("recent entry for an unplugged drive shows not connected", async () => {
  const recent: RecentView[] = [
    {
      id: "u1",
      left: { device: samsung, place: "samsung/Projects", path: null, shortPath: "Projects" },
      right: { device: thisPc, place: "thisPc/Projects", path: "D:\\Projects", shortPath: "Projects" },
      mode: "update",
      options: { keepOld: true, checkCopies: false },
      usedAtMs: Date.now() - 3 * 86_400_000,
    },
  ];
  const api = makeFakeApi({
    recentList: vi.fn(async () => recent),
    inspectFolder: vi.fn(async () => ({ ...fixtureLeftStatus, path: "D:\\Projects", device: thisPc })),
  });
  start(api);
  await userEvent.click(await screen.findByRole("button", { name: /Samsung T7.*Projects/ }));
  expect(await screen.findByText("Samsung T7 isn't connected.")).toBeInTheDocument();
  await waitFor(() => expect(panel("To").getByText("This PC")).toBeInTheDocument());
  expect(compareButton()).toBeDisabled();
  // Only the side with a path is inspected.
  expect(api.inspectFolder).toHaveBeenCalledTimes(1);
  expect(api.inspectFolder).toHaveBeenCalledWith("D:\\Projects");
});

test("recent shows the empty text when there are no entries", async () => {
  start(makeFakeApi({ recentList: vi.fn(async () => []) }));
  expect(await screen.findByText("Folders you compare show up here.")).toBeInTheDocument();
});

test("remove from recent", async () => {
  const api = makeFakeApi();
  start(api);
  const buttons = await screen.findAllByRole("button", { name: "Remove from Recent" });
  expect(buttons).toHaveLength(fixtureRecent.length);
  await userEvent.click(buttons[0]);
  expect(api.recentRemove).toHaveBeenCalledWith(fixtureRecent[0].id);
  await waitFor(() =>
    expect(screen.getAllByRole("button", { name: "Remove from Recent" })).toHaveLength(
      fixtureRecent.length - 1,
    ),
  );
});

test("a Recent list that can't be saved says so", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const recentRemove = vi.fn(async () => ({ list: fixtureRecent, problem: "Access is denied." }));
  start(makeFakeApi({ recentRemove }));
  await userEvent.click((await screen.findAllByRole("button", { name: "Remove from Recent" }))[0]);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Couldn't save the Recent list: Access is denied.",
  );
});

test("focus re-inspects both panels", async () => {
  const api = makeFakeApi();
  start(api, bothReady);
  await settle();
  act(() => api.emit.focus());
  expect(api.inspectFolder).toHaveBeenCalledTimes(2);
  expect(api.inspectFolder).toHaveBeenCalledWith(fixtureLeftStatus.path);
  expect(api.inspectFolder).toHaveBeenCalledWith(fixtureRightStatus.path);
  await settle();
});

test("focus skips a panel that is checking and one without a path", async () => {
  // The check never answers, so the panel stays at "checking".
  const api = makeFakeApi({ inspectFolder: vi.fn(() => new Promise<FolderStatus>(() => {})) });
  start(api, {
    ...bothReady,
    panels: {
      left: { ...readyPanel(fixtureLeftStatus), status: { type: "checking" } },
      right: { ...initialState.panels.right },
    },
  });
  // The checking panel starts its own inspection on mount.
  await settle();
  const before = vi.mocked(api.inspectFolder).mock.calls.length;
  act(() => api.emit.focus());
  expect(vi.mocked(api.inspectFolder).mock.calls.length).toBe(before);
});

test("drives-changed re-inspects only local panels and refreshes Recent", async () => {
  const api = makeFakeApi();
  start(api, bothReady);
  await settle();
  const recentCalls = vi.mocked(api.recentList).mock.calls.length;
  act(() => api.emit.drivesChanged());
  expect(api.inspectFolder).toHaveBeenCalledTimes(1);
  expect(api.inspectFolder).toHaveBeenCalledWith(fixtureLeftStatus.path);
  await waitFor(() => expect(vi.mocked(api.recentList).mock.calls.length).toBe(recentCalls + 1));
});

test("drives-changed locates a remembered drive that is now plugged in", async () => {
  const unplugged: RecentView = {
    id: "u1",
    left: { device: samsung, place: "samsung/Projects", path: null, shortPath: "Projects" },
    right: { device: thisPc, place: "thisPc/Projects", path: "D:\\Projects", shortPath: "Projects" },
    mode: "update",
    options: { keepOld: true, checkCopies: false },
    usedAtMs: Date.now(),
  };
  const plugged: RecentView = { ...unplugged, left: { ...unplugged.left, path: "F:\\Projects" } };
  const recentList = vi.fn<Api["recentList"]>().mockResolvedValueOnce([unplugged]).mockResolvedValue([plugged]);
  const api = makeFakeApi({ recentList });
  start(api);
  await userEvent.click(await screen.findByRole("button", { name: /Samsung T7.*Projects/ }));
  await screen.findByText("Samsung T7 isn't connected.");
  vi.mocked(api.inspectFolder).mockClear();
  act(() => api.emit.drivesChanged());
  await waitFor(() => expect(api.inspectFolder).toHaveBeenCalledWith("F:\\Projects"));
});

/** A Recent entry on E:, and the same drive plugged in again as F:. */
const onDrive = (letter: string): RecentView => ({
  id: "u1",
  left: { device: samsung, place: "samsung/Projects", path: `${letter}:\\Projects`, shortPath: "Projects" },
  right: { device: thisPc, place: "thisPc/Projects", path: "D:\\Projects", shortPath: "Projects" },
  mode: "update",
  options: { keepOld: true, checkCopies: false },
  usedAtMs: Date.now(),
});
const goneFrom = (path: string) => ({
  type: "unreachable" as const,
  path,
  reason: { type: "notConnected" as const },
  server: null,
});

test("an unplugged Recent drive is named, and followed to its new letter", async () => {
  let letter = "E";
  const api = makeFakeApi({
    recentList: vi.fn(async () => [onDrive(letter)]),
    inspectFolder: vi.fn(async (path: string) =>
      path === `${letter}:\\Projects` || path.startsWith("D:")
        ? { ...fixtureLeftStatus, path }
        : goneFrom(path),
    ),
  });
  start(api);
  await userEvent.click(await screen.findByRole("button", { name: /Samsung T7.*Projects/ }));
  await waitFor(() => expect(compareButton()).toBeEnabled());

  letter = "?";
  act(() => api.emit.drivesChanged());
  expect(await screen.findByText("Samsung T7 isn't connected.")).toBeInTheDocument();

  letter = "F";
  act(() => api.emit.drivesChanged());
  await waitFor(() => expect(api.inspectFolder).toHaveBeenCalledWith("F:\\Projects"));
  await waitFor(() => expect(compareButton()).toBeEnabled());
});

test("a letter that changed at once is followed when the old one turns out gone", async () => {
  let letter = "E";
  const api = makeFakeApi({
    recentList: vi.fn(async () => [onDrive(letter)]),
    inspectFolder: vi.fn(async (path: string) => {
      // Recent answers first, while the panel still looks fine.
      await new Promise((r) => setTimeout(r, 20));
      return path === `${letter}:\\Projects` || path.startsWith("D:")
        ? { ...fixtureLeftStatus, path }
        : goneFrom(path);
    }),
  });
  start(api);
  await userEvent.click(await screen.findByRole("button", { name: /Samsung T7.*Projects/ }));
  await waitFor(() => expect(compareButton()).toBeEnabled());
  letter = "F";
  act(() => api.emit.drivesChanged());
  await waitFor(() => expect(api.inspectFolder).toHaveBeenCalledWith("F:\\Projects"));
  await waitFor(() => expect(compareButton()).toBeEnabled());
});

test("a Recent folder that stays gone is not asked about over and over", async () => {
  const api = makeFakeApi({
    recentList: vi.fn(async () => [onDrive("E")]),
    inspectFolder: vi.fn(async (path: string) => goneFrom(path)),
  });
  start(api);
  await userEvent.click(await screen.findByRole("button", { name: /Samsung T7.*Projects/ }));
  await screen.findByText("Samsung T7 isn't connected.");
  await settle();
  await settle();
  expect(api.inspectFolder).toHaveBeenCalledTimes(2);
  expect(vi.mocked(api.recentList).mock.calls.length).toBeLessThan(5);
});

test("waking text for a network check", async () => {
  const api = makeFakeApi({ inspectFolder: vi.fn(() => new Promise<FolderStatus>(() => {})) });
  start(api, {
    ...initialState,
    panels: {
      ...initialState.panels,
      right: { path: "\\\\HOMENAS\\Backup", status: { type: "checking" }, memo: null, recentId: null, recentSide: null },
    },
  });
  expect(await screen.findByText("Waking HOMENAS…")).toBeInTheDocument();
});

test("a rejected inspectFolder does not leave the panel at Checking", async () => {
  const api = makeFakeApi({ inspectFolder: vi.fn().mockRejectedValue(new Error("pipe closed")) });
  start(api, {
    ...initialState,
    panels: { ...initialState.panels, left: { path: "E:\\x", status: { type: "checking" }, memo: null, recentId: null, recentSide: null } },
  });
  expect(await screen.findByText("Can't open this folder: pipe closed")).toBeInTheDocument();
  expect(screen.queryByText("Checking…")).not.toBeInTheDocument();
});

test("a late reply for an old path does not overwrite the new one", async () => {
  let old!: (s: FolderStatus) => void;
  const api = makeFakeApi({
    inspectFolder: vi.fn((p: string) =>
      p === "E:\\old"
        ? new Promise<FolderStatus>((r) => (old = r))
        : Promise.resolve({ ...fixtureRightStatus, path: p }),
    ),
  });
  start(api, {
    ...initialState,
    panels: { ...initialState.panels, left: { path: "E:\\old", status: { type: "checking" }, memo: null, recentId: null, recentSide: null } },
  });
  await settle();
  // The panel is given a new folder while the first check is still running.
  await dropOn(api, "left", ["E:\\new"]);
  expect(panel("From").getByText("HOMENAS")).toBeInTheDocument();
  await act(async () => old(fixtureLeftStatus));
  expect(panel("From").getByText("HOMENAS")).toBeInTheDocument();
  expect(panel("From").queryByText("Samsung T7")).not.toBeInTheDocument();
});

test("swapping while a check runs ends with the right status on the right side", async () => {
  const replies = new Map<string, (s: FolderStatus) => void>();
  const api = makeFakeApi({
    inspectFolder: vi.fn((p: string) => new Promise<FolderStatus>((r) => replies.set(p, r))),
  });
  start(api, {
    ...initialState,
    panels: {
      left: { path: "E:\\Projects\\Website", status: { type: "checking" }, memo: null, recentId: null, recentSide: null },
      right: { path: "\\\\HOMENAS\\Backup\\Website", status: { type: "checking" }, memo: null, recentId: null, recentSide: null },
    },
  });
  await settle();
  await userEvent.click(screen.getByRole("button", { name: "Swap From and To" }));
  await act(async () => {
    replies.get("E:\\Projects\\Website")!(fixtureLeftStatus);
    replies.get("\\\\HOMENAS\\Backup\\Website")!(fixtureRightStatus);
  });
  const panels = screen.getAllByRole("group");
  expect(within(panels[0]).getByText("HOMENAS")).toBeInTheDocument();
  expect(within(panels[1]).getByText("Samsung T7")).toBeInTheDocument();
  // Each path was inspected once, not again after the swap.
  expect(api.inspectFolder).toHaveBeenCalledTimes(2);
});

function dropOn(api: ReturnType<typeof makeFakeApi>, side: "left" | "right", paths: string[]) {
  const target = document.querySelector(`[data-drop-side="${side}"]`)!;
  document.elementFromPoint = vi.fn(() => target.firstElementChild ?? target);
  return act(async () => api.emit.dragDrop({ type: "drop", x: 5, y: 5, paths }));
}

test("dropping a folder sets that panel", async () => {
  const api = makeFakeApi({
    inspectFolder: vi.fn(async () => ({ ...fixtureRightStatus, path: "D:\\Dropped" })),
  });
  start(api, bothReady);
  await settle();
  await dropOn(api, "right", ["D:\\Dropped"]);
  expect(api.inspectFolder).toHaveBeenCalledWith("D:\\Dropped");
  expect(await screen.findByText("D:\\Dropped")).toBeInTheDocument();
});

/** An api whose inspections of `slow` stay open until answered. */
function slowApi(slow: string, overrides: Partial<Api> = {}) {
  let reply!: (s: FolderStatus) => void;
  const api = makeFakeApi({
    inspectFolder: vi.fn((p: string) =>
      p === slow
        ? new Promise<FolderStatus>((r) => (reply = r))
        : Promise.resolve(p.startsWith("\\\\") ? fixtureRightStatus : fixtureLeftStatus),
    ),
    ...overrides,
  });
  return { api, reply: (status: FolderStatus) => act(async () => reply(status)) };
}
const stale: FolderStatus = {
  type: "ready",
  path: "D:\\Slow",
  place: "stale/Slow",
  device: { kind: "external", name: "STALE" },
  space: null,
};
const recentOf = (leftPath: string | null): RecentView => ({
  id: "w1",
  left: { device: samsung, place: "samsung/Website", path: leftPath, shortPath: "Website" },
  right: { device: homenas, place: "homenas/Website", path: "\\\\HOMENAS\\Backup\\Website", shortPath: "Website" },
  mode: "mirror",
  options: { keepOld: true, checkCopies: false },
  usedAtMs: Date.now(),
});

test("drop pending disables Compare", async () => {
  const { api, reply } = slowApi("D:\\Slow");
  start(api, bothReady);
  await settle();
  await dropOn(api, "left", ["D:\\Slow"]);
  expect(panel("From").getByText("Checking…")).toBeInTheDocument();
  expect(panel("From").getByText("D:\\Slow")).toBeInTheDocument();
  expect(compareButton()).toBeDisabled();
  await reply(stale);
  expect(panel("From").getByText("STALE")).toBeInTheDocument();
  expect(compareButton()).toBeEnabled();
});

test("a pending network drop says it is waking the server", async () => {
  const { api } = slowApi("\\\\NAS\\share");
  start(api, bothReady);
  await settle();
  await dropOn(api, "right", ["\\\\NAS\\share"]);
  expect(panel("To").getByText("Waking NAS…")).toBeInTheDocument();
});

test("a pending drop that turns out to be a file restores the old folder", async () => {
  const { api, reply } = slowApi("D:\\Slow");
  start(api, bothReady);
  await settle();
  await dropOn(api, "left", ["D:\\Slow"]);
  expect(compareButton()).toBeDisabled();
  await reply({ type: "unreachable", path: "D:\\Slow", reason: { type: "notAFolder" }, server: null });
  expect(panel("From").getByText("Samsung T7")).toBeInTheDocument();
  expect(panel("From").getByText("E:\\Projects\\Website")).toBeInTheDocument();
  expect(panel("From").getByText("412 GB free of 1 TB")).toBeInTheDocument();
  expect(panel("From").getByText("Drop a folder, not a file.")).toBeInTheDocument();
  expect(compareButton()).toBeEnabled();
});

test("drop, then leave Start, then reply changes nothing", async () => {
  const { api, reply } = slowApi("D:\\Slow");
  const dispatch = vi.fn();
  const { unmount } = renderScreen(bothReady, dispatch, api);
  await settle();
  await dropOn(api, "left", ["D:\\Slow"]);
  unmount();
  dispatch.mockClear();
  await reply(stale);
  expect(dispatch).not.toHaveBeenCalled();
});

test("drop, then Recent click with the same path, then reply keeps the Recent entry", async () => {
  const { api, reply } = slowApi("D:\\Slow", {
    recentList: vi.fn(async () => [recentOf("E:\\Projects\\Website")]),
  });
  start(api, bothReady);
  await settle();
  await dropOn(api, "left", ["D:\\Slow"]);
  await userEvent.click(screen.getByRole("button", { name: /Samsung T7.*Website.*HOMENAS/ }));
  expect(compareButton()).toBeEnabled();
  await reply(stale);
  expect(panel("From").getByText("Samsung T7")).toBeInTheDocument();
  expect(screen.queryByText("STALE")).not.toBeInTheDocument();
});

test("a later drop on the same side wins, even with the same path", async () => {
  const replies: ((s: FolderStatus) => void)[] = [];
  const api = makeFakeApi({
    inspectFolder: vi.fn(() => new Promise<FolderStatus>((r) => replies.push(r))),
  });
  start(api, bothReady);
  await settle();
  await dropOn(api, "left", ["D:\\Slow"]);
  await dropOn(api, "left", ["D:\\Slow"]);
  await act(async () => replies[0](stale));
  expect(screen.queryByText("STALE")).not.toBeInTheDocument();
  expect(compareButton()).toBeDisabled();
});

test("drop, then swap, then reply: the drop is cancelled", async () => {
  const { api, reply } = slowApi("D:\\Slow");
  start(api, bothReady);
  await settle();
  await dropOn(api, "left", ["D:\\Slow"]);
  await userEvent.click(screen.getByRole("button", { name: "Swap From and To" }));
  expect(screen.queryByText("D:\\Slow")).not.toBeInTheDocument();
  expect(compareButton()).toBeEnabled();
  await reply(stale);
  expect(screen.queryByText("STALE")).not.toBeInTheDocument();
  expect(panel("From").getByText("HOMENAS")).toBeInTheDocument();
  expect(panel("To").getByText("Samsung T7")).toBeInTheDocument();
});

/** A Recent click on an unplugged drive, swapped to the "To" side. */
async function swappedUnplugged() {
  const recentList = vi
    .fn<Api["recentList"]>()
    .mockResolvedValueOnce([recentOf(null)])
    .mockResolvedValue([recentOf("F:\\Projects")]);
  const api = makeFakeApi({ recentList });
  start(api);
  await userEvent.click(await screen.findByRole("button", { name: /Samsung T7.*Website.*HOMENAS/ }));
  await userEvent.click(screen.getByRole("button", { name: "Swap From and To" }));
  expect(panel("To").getByText("Samsung T7 isn't connected.")).toBeInTheDocument();
  vi.mocked(api.inspectFolder).mockClear();
  return api;
}

test("swap, then plug in fills the path", async () => {
  const api = await swappedUnplugged();
  await act(async () => api.emit.drivesChanged());
  expect(api.inspectFolder).toHaveBeenCalledWith("F:\\Projects");
});

test("Check again on a swapped unplugged panel locates it through Recent", async () => {
  const api = await swappedUnplugged();
  await userEvent.click(panel("To").getByRole("button", { name: "Check again" }));
  expect(api.inspectFolder).toHaveBeenCalledWith("F:\\Projects");
});

test("dragging over a panel highlights it", async () => {
  const api = makeFakeApi();
  start(api, bothReady);
  await settle();
  const target = screen.getByRole("group", { name: "To" });
  document.elementFromPoint = vi.fn(() => target);
  act(() => api.emit.dragDrop({ type: "over", x: 1, y: 1 }));
  expect(target).toHaveClass("drop");
  act(() => api.emit.dragDrop({ type: "leave" }));
  expect(target).not.toHaveClass("drop");
});

test("Check again inspects the folder anew", async () => {
  const api = makeFakeApi();
  start(api, {
    ...bothReady,
    panels: {
      ...bothReady.panels,
      left: {
        ...bothReady.panels.left,
        status: { type: "unreachable", path: "E:\\Projects\\Website", reason: { type: "notFound" }, server: null },
      },
    },
  });
  await settle();
  await userEvent.click(screen.getByRole("button", { name: "Check again" }));
  expect(api.inspectFolder).toHaveBeenCalledWith("E:\\Projects\\Website");
  await waitFor(() => expect(compareButton()).toBeEnabled());
});

test("dropping a file keeps the folder", async () => {
  const notAFolder: FolderStatus = {
    type: "unreachable",
    path: "D:\\a.txt",
    reason: { type: "notAFolder" },
    server: null,
  };
  const api = makeFakeApi({ inspectFolder: vi.fn(async () => notAFolder) });
  start(api, bothReady);
  await settle();
  await dropOn(api, "left", ["D:\\a.txt"]);
  expect(await screen.findByText("Drop a folder, not a file.")).toBeInTheDocument();
  expect(panel("From").getByText("Samsung T7")).toBeInTheDocument();
  expect(compareButton()).toBeEnabled();
});

test("the dropped-file note goes away after 4 seconds", async () => {
  const notAFolder: FolderStatus = {
    type: "unreachable",
    path: "D:\\a.txt",
    reason: { type: "notAFolder" },
    server: null,
  };
  const api = makeFakeApi({ inspectFolder: vi.fn(async () => notAFolder) });
  start(api, bothReady);
  await settle();
  vi.useFakeTimers();
  await dropOn(api, "left", ["D:\\a.txt"]);
  expect(screen.getByText("Drop a folder, not a file.")).toBeInTheDocument();
  await act(async () => void vi.advanceTimersByTime(4000));
  expect(screen.queryByText("Drop a folder, not a file.")).not.toBeInTheDocument();
});

test("the banner shows as an error line and can be closed", async () => {
  start(makeFakeApi(), { ...bothReady, banner: "Samsung T7 was unplugged." });
  expect(screen.getByRole("alert")).toHaveTextContent("Samsung T7 was unplugged.");
  await userEvent.click(screen.getByRole("button", { name: "Close" }));
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
});

test("the gear opens Settings", async () => {
  const dispatch = vi.fn();
  renderScreen(initialState, dispatch);
  await userEvent.click(screen.getByRole("button", { name: "Settings" }));
  expect(dispatch).toHaveBeenCalledWith({ type: "openSettings" });
});

test("subscriptions are removed when the screen goes away", async () => {
  const api = makeFakeApi();
  const { unmount } = start(api, bothReady);
  await settle();
  unmount();
  vi.mocked(api.inspectFolder).mockClear();
  act(() => api.emit.focus());
  expect(api.inspectFolder).not.toHaveBeenCalled();
});

const recentPair: RecentView = {
  id: "p1",
  left: { device: samsung, place: "samsung/Website", path: "E:\\Projects\\Website", shortPath: "Website" },
  right: { device: homenas, place: "homenas/Website", path: "\\\\HOMENAS\\Backup\\Website", shortPath: "Website" },
  mode: "mirror",
  options: { keepOld: false, checkCopies: true },
  usedAtMs: Date.now(),
};
const inspectPair = (p: string): FolderStatus =>
  p.startsWith("\\\\") ? fixtureRightStatus : fixtureLeftStatus;

test("Compare again in Recent compares at once, as last time, and never syncs", async () => {
  const api = makeFakeApi({
    recentList: vi.fn(async () => [recentPair]),
    inspectFolder: vi.fn(async (p: string) => inspectPair(p)),
  });
  start(api);
  await userEvent.click(await screen.findByRole("button", { name: "Compare again" }));
  await waitFor(() => expect(screen.getByRole("main")).toHaveAttribute("data-view", "compare"));
  expect(api.startCompare).toHaveBeenCalledExactlyOnceWith(
    "E:\\Projects\\Website",
    "\\\\HOMENAS\\Backup\\Website",
    "mirror",
    { keepOld: false, checkCopies: true },
    { left: "samsung/Website", right: "homenas/Website" },
  );
  expect(api.startSync).not.toHaveBeenCalled();
});

test("Compare again waits for both folders, unless something else is chosen", async () => {
  let wake = (_: FolderStatus) => {};
  const api = makeFakeApi({
    recentList: vi.fn(async () => [recentPair]),
    inspectFolder: vi.fn((p: string) =>
      p.startsWith("\\\\")
        ? new Promise<FolderStatus>((resolve) => (wake = resolve))
        : Promise.resolve(inspectPair(p)),
    ),
  });
  start(api);
  await userEvent.click(await screen.findByRole("button", { name: "Compare again" }));
  await settle();
  expect(api.startCompare).not.toHaveBeenCalled();
  await userEvent.click(screen.getByRole("radio", { name: "Update" }));
  await act(async () => wake(fixtureRightStatus));
  expect(compareButton()).toBeEnabled();
  expect(api.startCompare).not.toHaveBeenCalled();
});

test("Compare again on a drive that isn't there says so and doesn't start later", async () => {
  const gone: RecentView = { ...recentPair, left: { ...recentPair.left, path: null } };
  const recentList = vi.fn(async () => [gone]);
  const api = makeFakeApi({ recentList, inspectFolder: vi.fn(async (p: string) => inspectPair(p)) });
  start(api);
  await userEvent.click(await screen.findByRole("button", { name: "Compare again" }));
  expect(await screen.findByText("Samsung T7 isn't connected.")).toBeInTheDocument();
  recentList.mockResolvedValue([recentPair]);
  act(() => api.emit.drivesChanged());
  await waitFor(() => expect(compareButton()).toBeEnabled());
  expect(api.startCompare).not.toHaveBeenCalled();
});

test("old versions and checks are chosen on the start screen", async () => {
  const api = makeFakeApi({ startCompare: vi.fn(() => new Promise<never>(() => {})) });
  start(api, { ...bothReady, mode: "mirror" });
  expect(screen.getByRole("radio", { name: "Keep 30 days" })).toBeChecked();
  expect(screen.getByRole("radio", { name: "Quick check" })).toBeChecked();
  await userEvent.click(screen.getByRole("radio", { name: "Overwrite" }));
  expect(screen.getByText(/^Replaced and removed files are deleted for good\./)).toBeInTheDocument();
  await userEvent.click(screen.getByRole("radio", { name: "Check every file" }));
  // The next new pair starts with the same check.
  expect(api.settingsSetCheckCopies).toHaveBeenCalledExactlyOnceWith(true);
  await userEvent.click(compareButton());
  expect(vi.mocked(api.startCompare).mock.calls[0][3]).toEqual({ keepOld: false, checkCopies: true });
});

test("copies are checked as they were last time", async () => {
  const settingsGet = vi.fn(async () => ({ ...fixtureSettings, checkCopies: true }));
  start(makeFakeApi({ settingsGet }));
  await waitFor(() => expect(screen.getByRole("radio", { name: "Check every file" })).toBeChecked());
  expect(screen.getByRole("radio", { name: "Keep 30 days" })).toBeChecked();
});

test("Recent says which pairs overwrite", async () => {
  start(makeFakeApi({ recentList: vi.fn(async () => [recentPair]) }));
  expect(await screen.findByText("Mirror, overwrite, check files")).toBeInTheDocument();
});
