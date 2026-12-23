import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import App from "../../App";
import type { Api } from "../../api";
import type { ProgressView } from "../../bindings/ProgressView";
import type { SyncOutcome } from "../../bindings/SyncOutcome";
import { fixtureReport } from "../../demo/fixtures";
import { makeFakeApi } from "../../test/fakeApi";
import { stubMatchMedia } from "../../test/stubs";
import { compared } from "../compare/states";

let now = 0;
beforeEach(() => {
  stubMatchMedia();
  now = 1000;
  vi.spyOn(performance, "now").mockImplementation(() => now);
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const GB = 1e9;
const progress = (p: Partial<ProgressView> = {}): ProgressView => ({
  state: { type: "running" },
  bytesDone: 8.8 * GB,
  bytesTotal: 18.3 * GB,
  opsDone: 1,
  opsTotal: 10,
  current: "assets\\video\\intro-4k.mp4",
  ...p,
});

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const done: SyncOutcome = { type: "done", report: fixtureReport };

/** Presses Sync; the sync runs until `sync` is settled. */
async function start(overrides: Partial<Api> = {}) {
  const sync = deferred<SyncOutcome>();
  const api = makeFakeApi({ startSync: vi.fn(() => sync.promise), ...overrides });
  render(
    <StrictMode>
      <App api={api} initial={compared()} />
    </StrictMode>,
  );
  await act(async () => {});
  await userEvent.click(button("Sync"));
  return { api, sync };
}

const main = () => screen.getByRole("main");
const button = (name: string) => screen.getByRole("button", { name });
const queryButton = (name: string) => screen.queryByRole("button", { name });
const heading = () => screen.getByRole("heading", { level: 1 }).textContent;
const bar = () => screen.getByRole("progressbar").getAttribute("aria-valuenow");
const stats = () => document.querySelector(".pstats")?.textContent;
const emit = async (api: ReturnType<typeof makeFakeApi>, p: ProgressView) =>
  act(async () => api.emit.syncProgress(p));
const close = async (api: ReturnType<typeof makeFakeApi>) => {
  let allowed = true;
  await act(async () => {
    allowed = api.emit.closeRequested();
  });
  return allowed;
};
const settle = async (f: () => void) => act(async () => f());

test("shows progress stats", async () => {
  const { api } = await start();
  expect(heading()).toBe("Connecting to HOMENAS…");
  expect(bar()).toBe("0");

  const step = 11.2e6;
  for (let i = 0; i <= 25; i++) {
    await emit(api, progress({ bytesDone: 8.8 * GB - (25 - i) * step }));
    now += 100;
  }
  expect(heading()).toBe("Copying to HOMENAS");
  expect(bar()).toBe("48");
  expect(stats()).toBe("8.8 GB of 18.3 GB112 MB/sAbout 1 min 25 s left");
  expect(screen.getByText("assets\\video\\intro-4k.mp4")).toHaveClass("pnow");
});

test("the bar goes by ops when there are no bytes, and never shows NaN", async () => {
  const { api } = await start();
  await emit(api, progress({ bytesDone: 0, bytesTotal: 0, opsDone: 1, opsTotal: 4 }));
  expect(bar()).toBe("25");
  await emit(api, progress({ bytesDone: 0, bytesTotal: 0, opsDone: 0, opsTotal: 0 }));
  expect(bar()).toBe("0");
  expect(main()).not.toHaveTextContent("NaN");
});

test("pause toggles to resume", async () => {
  const { api } = await start();
  await emit(api, progress());
  await userEvent.click(button("Pause"));
  expect(api.pauseSync).toHaveBeenCalledTimes(1);
  // Until the backend says so, the button stays as it was and can't be pressed again.
  expect(button("Pause")).toBeDisabled();
  await emit(api, progress({ bytesDone: 8.9 * GB }));
  expect(button("Pause")).toBeDisabled();

  await emit(api, progress({ state: { type: "paused" } }));
  expect(heading()).toBe("Paused");
  expect(stats()).toBe("8.8 GB of 18.3 GB0 B/sPaused");
  await userEvent.click(button("Resume"));
  expect(api.resumeSync).toHaveBeenCalledTimes(1);
  expect(button("Resume")).toBeDisabled();

  // A resume checks the folders again and can end up waiting.
  await emit(api, progress({ state: { type: "waiting", side: "right" } }));
  expect(heading()).toBe("Lost connection to HOMENAS");
  expect(button("Retry")).toBeEnabled();
  await emit(api, progress());
  expect(button("Pause")).toBeEnabled();
});

test("the speed starts again after a pause", async () => {
  const { api } = await start();
  const feed = async (from: number) => {
    for (let i = 0; i <= 20; i++) {
      await emit(api, progress({ bytesDone: from + i * 1e6 }));
      now += 100;
    }
  };
  await feed(1e9);
  expect(stats()).toContain("10 MB/s");
  await emit(api, progress({ state: { type: "paused" }, bytesDone: 1.02e9 }));
  now += 1000;
  await emit(api, progress({ bytesDone: 1.02e9 }));
  expect(stats()).toContain("0 B/s");
  await feed(1.02e9);
  expect(stats()).toContain("10 MB/s");
});

test("a rejected pause frees the button and says so", async () => {
  const log = vi.spyOn(console, "error").mockImplementation(() => {});
  const { api } = await start({ pauseSync: vi.fn(async () => Promise.reject(new Error("no"))) });
  await emit(api, progress());
  await userEvent.click(button("Pause"));
  expect(button("Pause")).toBeEnabled();
  expect(screen.getByText("Couldn't pause the sync.")).toBeInTheDocument();
  expect(log).toHaveBeenCalled();
});

test("lost connection shows retry", async () => {
  const { api } = await start();
  await emit(api, progress({ state: { type: "waiting", side: "right" } }));
  expect(heading()).toBe("Lost connection to HOMENAS");
  expect(
    screen.getByText("Lost connection to HOMENAS. Waiting for it to come back…"),
  ).toBeInTheDocument();
  expect(queryButton("Pause")).not.toBeInTheDocument();
  expect(button("Cancel")).toBeEnabled();
  now += 500;
  await userEvent.click(button("Retry"));
  expect(api.retrySyncNow).toHaveBeenCalledTimes(1);
});

test("a press meant for Retry or Pause doesn't reach the button that replaced it", async () => {
  const { api } = await start();
  await emit(api, progress());
  const pause = button("Pause");
  pause.focus();
  await emit(api, progress({ state: { type: "waiting", side: "right" } }));
  const retry = button("Retry");
  expect(retry).not.toBe(pause);
  expect(retry).toHaveFocus();
  now += 300;
  await userEvent.click(retry);
  expect(api.retrySyncNow).not.toHaveBeenCalled();

  now += 1000;
  await emit(api, progress());
  now += 300;
  await userEvent.click(button("Pause"));
  expect(api.pauseSync).not.toHaveBeenCalled();
  expect(button("Pause")).toBeEnabled();
  now += 101;
  await userEvent.click(button("Pause"));
  expect(api.pauseSync).toHaveBeenCalledTimes(1);
});

test("cancel shows stopping", async () => {
  const { api, sync } = await start();
  await emit(api, progress());
  await userEvent.click(button("Cancel"));
  expect(api.cancelSync).toHaveBeenCalledTimes(1);
  expect(button("Stopping…")).toBeDisabled();
  expect(button("Pause")).toBeDisabled();
  await settle(() => sync.resolve({ type: "done", report: fixtureReport }));
  expect(main()).toHaveAttribute("data-view", "done");
});

test("a sync waiting to connect can be cancelled", async () => {
  const { api, sync } = await start();
  await emit(api, progress({ state: { type: "connecting" }, bytesDone: 0, bytesTotal: 0 }));
  expect(button("Pause")).toBeDisabled();
  await userEvent.click(button("Cancel"));
  expect(api.cancelSync).toHaveBeenCalledTimes(1);
  await settle(() => sync.resolve({ type: "cancelledBeforeStart" }));
  expect(main()).toHaveAttribute("data-view", "compare");
});

test("a cancel pressed before the backend answered is sent again", async () => {
  const { api } = await start();
  await userEvent.click(button("Cancel"));
  expect(api.cancelSync).toHaveBeenCalledTimes(1);
  await emit(api, progress({ state: { type: "connecting" } }));
  expect(api.cancelSync).toHaveBeenCalledTimes(2);
  await emit(api, progress());
  expect(api.cancelSync).toHaveBeenCalledTimes(2);
});

test("a rejected cancel does not leave Stopping", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const { api } = await start({ cancelSync: vi.fn(async () => Promise.reject(new Error("no"))) });
  await emit(api, progress());
  await userEvent.click(button("Cancel"));
  expect(button("Cancel")).toBeEnabled();
  expect(screen.getByText("Couldn't stop the sync.")).toBeInTheDocument();
});

test("progress of an earlier sync does not show in the next one", async () => {
  const first = deferred<SyncOutcome>();
  const next = deferred<SyncOutcome>();
  const startSync = vi.fn<Api["startSync"]>();
  startSync.mockReturnValueOnce(first.promise).mockReturnValueOnce(next.promise);
  const { api } = await start({ startSync });
  await emit(api, progress());
  await settle(() => first.resolve({ type: "cancelledBeforeStart" }));
  await emit(api, progress({ current: "late.txt" }));
  await userEvent.click(button("Sync"));
  expect(main()).not.toHaveTextContent("late.txt");
  expect(bar()).toBe("0");
});

test("close while syncing asks first", async () => {
  const { api, sync } = await start();
  await emit(api, progress());
  expect(await close(api)).toBe(false);
  const dialog = screen.getByRole("dialog", { name: "Stop the sync and close?" });
  expect(dialog).toHaveTextContent(
    "Files already copied stay. The file being copied now is left as it was.",
  );
  await userEvent.click(button("Stop and close"));
  expect(api.cancelSync).toHaveBeenCalledTimes(1);
  expect(button("Stopping…")).toBeDisabled();
  expect(api.closeWindow).not.toHaveBeenCalled();
  // Asked again while stopping: still not closed, and no second question.
  expect(await close(api)).toBe(false);
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

  await settle(() => sync.resolve(done));
  expect(api.closeWindow).toHaveBeenCalledTimes(1);
  expect(api.notify).not.toHaveBeenCalled();
});

test.each<[string, SyncOutcome | null]>([
  ["a cancel before the start", { type: "cancelledBeforeStart" }],
  ["a blocked outcome", { type: "blocked", guards: [] }],
  ["a missing folder", { type: "folderGone", side: "right" }],
  ["a rejection", null],
])("Stop and close closes after %s", async (_, outcome) => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const { api, sync } = await start();
  await close(api);
  await userEvent.click(button("Stop and close"));
  await settle(() => (outcome ? sync.resolve(outcome) : sync.reject(new Error("broke"))));
  expect(api.closeWindow).toHaveBeenCalledTimes(1);
});

test("Keep syncing leaves the sync alone", async () => {
  const { api, sync } = await start();
  await close(api);
  await userEvent.click(button("Keep syncing"));
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(api.cancelSync).not.toHaveBeenCalled();
  await settle(() => sync.resolve(done));
  expect(api.closeWindow).not.toHaveBeenCalled();
});

test("a sync that finishes while the question is open closes the question", async () => {
  const { api, sync } = await start();
  await close(api);
  await settle(() => sync.resolve(done));
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(main()).toHaveAttribute("data-view", "done");
  expect(api.closeWindow).not.toHaveBeenCalled();
  expect(await close(api)).toBe(true);
});

test("a rejected cancel keeps the window open after all", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const { api, sync } = await start({
    cancelSync: vi.fn(async () => Promise.reject(new Error("no"))),
  });
  await close(api);
  await userEvent.click(button("Stop and close"));
  expect(screen.getByText("Couldn't stop the sync.")).toBeInTheDocument();
  await settle(() => sync.resolve(done));
  expect(api.closeWindow).not.toHaveBeenCalled();
  expect(main()).toHaveAttribute("data-view", "done");
});

test("the window closes normally when no sync runs", async () => {
  const api = makeFakeApi();
  render(<App api={api} initial={compared()} />);
  await act(async () => {});
  expect(await close(api)).toBe(true);
});
