import { beforeEach, expect, test, vi } from "vitest";
import type { Api } from "./api";
import type { QueueView } from "./bindings/QueueView";
import type { SyncOutcome } from "./bindings/SyncOutcome";
import { fixtureCompare, fixtureQueue, fixtureReport, fixtureSchedules } from "./demo/fixtures";
import {
  addToQueue,
  isRunning,
  mayStartSchedule,
  runQueue,
  runSchedule,
  stopQueue,
  UNTOUCHED_MS,
} from "./runs";
import { type Action, type AppState, initialState, reducer } from "./state";
import { makeFakeApi } from "./test/fakeApi";

beforeEach(() => void vi.spyOn(document, "hasFocus").mockReturnValue(false));

const done = (): SyncOutcome => ({ type: "done", report: { ...fixtureReport } });

/** A queue like the core's: a taken one is gone, and comes back with a new id. */
function withQueue(ids: string[], outcomes: SyncOutcome[], more: Partial<Api> = {}) {
  let queue: QueueView[] = ids.map((id) => ({ ...fixtureQueue[0], id }));
  let taken: QueueView | null = null;
  let back = 0;
  const ran: string[] = [];
  const api = makeFakeApi({
    queueList: vi.fn(async () => queue),
    queueTake: vi.fn(async (id: string) => {
      taken = queue.find((q) => q.id === id)!;
      queue = queue.filter((q) => q.id !== id);
      return fixtureCompare;
    }),
    queuePutBack: vi.fn(async () => {
      queue = [{ ...taken!, id: `back${++back}` }, ...queue];
      return queue;
    }),
    startSync: vi.fn(async () => {
      ran.push(taken!.id);
      return outcomes.shift()!;
    }),
    ...more,
  });
  return { api, ran, left: () => queue.map((q) => q.id) };
}

/** Runs the real reducer, as the app does. */
function store(start: AppState = initialState) {
  let state = start;
  return {
    dispatch: (a: Action) => {
      state = reducer(state, a);
    },
    get: () => state,
  };
}

test("a queue runs from the front, and ends with how each went", async () => {
  const { api, ran, left } = withQueue(["a", "b", "c"], [done(), done(), done()]);
  const s = store();
  await runQueue(api, s.dispatch);
  expect(ran).toEqual(["a", "b", "c"]);
  expect(left()).toEqual([]);
  const { view, queue } = s.get();
  expect(view).toMatchObject({ name: "queueDone", results: [{ kept: false }, {}, {}] });
  expect(queue).toEqual([]);
  expect(api.notify).toHaveBeenCalledExactlyOnceWith("Queue done: 3 transfers.");
  expect(isRunning(api)).toBe(false);
});

test("a queue of one ends with its own summary", async () => {
  const { api } = withQueue(["a"], [done()]);
  const s = store();
  await runQueue(api, s.dispatch);
  expect(s.get().view.name).toBe("done");
  expect(s.get().report).not.toBeNull();
});

test("one that can't run stays in the queue, is tried once, and the next one runs", async () => {
  const gone: SyncOutcome = { type: "folderGone", side: "left" };
  const { api, ran, left } = withQueue(["a", "b"], [gone, done()]);
  const s = store();
  await runQueue(api, s.dispatch);
  expect(ran).toEqual(["a", "b"]);
  expect(left()).toEqual(["back1"]);
  expect(s.get().view).toMatchObject({
    name: "queueDone",
    results: [
      { kept: true, problem: true },
      { kept: false, problem: false },
    ],
  });
  expect(s.get().queue).toHaveLength(1);
});

test("a sync that breaks off does not end the queue", async () => {
  vi.spyOn(console, "error").mockImplementationOnce(() => {});
  let first = true;
  const startSync = vi.fn(async () => {
    if (!first) return done();
    first = false;
    throw new Error("panicked");
  });
  const { api, left } = withQueue(["a", "b"], [], { startSync });
  const s = store();
  await runQueue(api, s.dispatch);
  expect(startSync).toHaveBeenCalledTimes(2);
  expect(left()).toEqual([]);
  expect(s.get().view).toMatchObject({ results: [{ problem: true, kept: false }, {}] });
});

test("cancelling a transfer ends the queue, and the rest stays", async () => {
  const cancelled = { ...fixtureReport, end: { type: "cancelled" as const } };
  const { api, ran, left } = withQueue(["a", "b"], [{ type: "done", report: cancelled }]);
  const s = store();
  await runQueue(api, s.dispatch);
  expect(ran).toEqual(["a"]);
  expect(left()).toEqual(["b"]);
  expect(s.get().view.name).toBe("done");
  expect(s.get().queue.map((q) => q.id)).toEqual(["b"]);
});

test("cancelled before it starts, a transfer is not lost", async () => {
  const { api, left } = withQueue(["a", "b"], [{ type: "cancelledBeforeStart" }]);
  const s = store();
  await runQueue(api, s.dispatch);
  expect(left()).toEqual(["back1", "b"]);
  expect(s.get().view.name).toBe("start");
  expect(api.notify).not.toHaveBeenCalled();
});

test("a cancel between two transfers keeps the next one from starting", async () => {
  const setup = withQueue(["a", "b"], [done(), done()]);
  const { api, ran, left } = setup;
  const take = vi.mocked(api.queueTake).getMockImplementation()!;
  vi.mocked(api.queueTake).mockImplementation(async (id, run) => {
    if (id === "b") stopQueue(api);
    return take(id, run);
  });
  const s = store();
  await runQueue(api, s.dispatch);
  expect(ran).toEqual(["a"]);
  expect(left()).toEqual(["back1"]);
  expect(s.get().view).toMatchObject({ name: "queueDone", results: [{ kept: false }] });
  // It is over; the queue can be started again.
  await runQueue(api, s.dispatch);
  expect(ran).toEqual(["a", "back1"]);
});

test("adding to the queue leaves the compare and frees the panels", async () => {
  const api = makeFakeApi();
  const s = store({ ...initialState, view: { name: "compare" }, compare: fixtureCompare });
  addToQueue(api, s.dispatch, fixtureCompare, false);
  await vi.waitFor(() => expect(s.get().view.name).toBe("start"));
  expect(api.queueAdd).toHaveBeenCalledWith(false);
  expect(s.get()).toMatchObject({ compare: null, queue: fixtureQueue });
  expect(s.get().panels.left.path).toBeNull();
});

test("a large removal is asked about before it is queued", async () => {
  const guard = { type: "largeRemoval" as const, side: "right" as const, count: 900, of: 1000 };
  const queueAdd = vi.fn(async () => ({ type: "needsConfirmation" as const, guards: [guard] }));
  const api = makeFakeApi({ queueAdd });
  const s = store({ ...initialState, view: { name: "compare" }, compare: fixtureCompare });
  addToQueue(api, s.dispatch, fixtureCompare, false);
  await vi.waitFor(() => expect(s.get().confirming).toBe(true));
  expect(s.get().confirmingFor).toBe("queue");
  expect(s.get().compare!.review.guards).toEqual([guard]);
});

test("a transfer that clashes with the queue says so", async () => {
  const api = makeFakeApi({ queueAdd: vi.fn(async () => ({ type: "clash" as const, side: "right" as const })) });
  const s = store({ ...initialState, view: { name: "compare" }, compare: fixtureCompare });
  addToQueue(api, s.dispatch, fixtureCompare, false);
  await vi.waitFor(() => expect(s.get().banner).toMatch(/uses the same folder on HOMENAS/));
  expect(s.get().view.name).toBe("compare");
});

const scheduled = (more: Partial<Api> = {}) =>
  makeFakeApi({ scheduleList: vi.fn(async () => fixtureSchedules), ...more });

test("a schedule compares, syncs without a question and notifies once", async () => {
  const api = scheduled();
  const s = store();
  await runSchedule(api, s.dispatch, "s1");
  expect(api.scheduleStart).toHaveBeenCalledWith("s1");
  // Never "confirmed": what would need a yes must not run.
  expect(api.startSync).toHaveBeenCalledExactlyOnceWith(false);
  expect(s.get().view.name).toBe("done");
  expect(api.notify).toHaveBeenCalledTimes(1);
  expect(vi.mocked(api.notify).mock.calls[0][0]).toMatch(/^Scheduled transfer, This PC to HOMENAS: /);
});

test("a schedule with nothing to do goes back without a word", async () => {
  const end = { type: "nothingToDo" as const, conflicts: 0, unread: 0 };
  const api = scheduled({ scheduleStart: vi.fn(async () => ({ type: "ended" as const, end })) });
  const s = store();
  await runSchedule(api, s.dispatch, "s1", { name: "schedules" });
  expect(s.get().view.name).toBe("schedules");
  expect(api.startSync).not.toHaveBeenCalled();
  expect(api.notify).not.toHaveBeenCalled();
});

test("a schedule that must not run says why", async () => {
  const end = { type: "notRun" as const, why: { type: "folderGone" as const, side: "right" as const } };
  const api = scheduled({ scheduleStart: vi.fn(async () => ({ type: "ended" as const, end })) });
  const s = store();
  await runSchedule(api, s.dispatch, "s1");
  expect(s.get().view.name).toBe("start");
  expect(api.notify).toHaveBeenCalledWith(
    "Scheduled transfer, This PC to HOMENAS: Didn't run. The folder on HOMENAS couldn't be reached.",
  );
});

test("nothing starts over a schedule that is running", async () => {
  let ready!: (o: SyncOutcome) => void;
  const startSync = vi.fn(() => new Promise<SyncOutcome>((r) => (ready = r)));
  const api = scheduled({ startSync });
  const s = store();
  const run = runSchedule(api, s.dispatch, "s1");
  await vi.waitFor(() => expect(startSync).toHaveBeenCalled());
  expect(s.get().job).toEqual({ kind: "schedule" });
  await runQueue(api, s.dispatch);
  await runSchedule(api, s.dispatch, "s2");
  expect(api.queueTake).not.toHaveBeenCalled();
  expect(api.scheduleStart).toHaveBeenCalledTimes(1);
  ready(done());
  await run;
  expect(isRunning(api)).toBe(false);
});

test("a schedule waits for whoever is using the app", () => {
  const on = (name: "start" | "syncing" | "comparing" | "compare") => ({ ...initialState, view: { name } });
  expect(mayStartSchedule(on("start"), Infinity, false)).toBe(true);
  expect(mayStartSchedule(on("start"), 1000, false)).toBe(false);
  expect(mayStartSchedule(on("start"), 60_000, true)).toBe(false);
  expect(mayStartSchedule(on("compare"), 60_000, false)).toBe(false);
  expect(mayStartSchedule(on("compare"), UNTOUCHED_MS, false)).toBe(true);
  expect(mayStartSchedule(on("syncing"), Infinity, false)).toBe(false);
  expect(mayStartSchedule(on("comparing"), Infinity, false)).toBe(false);
});
