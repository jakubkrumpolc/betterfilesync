// The screens for drives, the queue and schedules, in the whole app.
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import App from "./App";
import type { ScheduleView } from "./bindings/ScheduleView";
import type { SpeedTestOutcome } from "./bindings/SpeedTestOutcome";
import { demoState } from "./demo/demoApi";
import { fixtureCompare, fixtureQueue, fixtureSchedules } from "./demo/fixtures";
import { makeFakeApi } from "./test/fakeApi";

beforeEach(() => {
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
});
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const view = () => screen.getByRole("main").getAttribute("data-view");

test("Drives shows each drive's health and tests one at a time", async () => {
  let answer!: (o: SpeedTestOutcome) => void;
  const testSpeed = vi.fn(() => new Promise<SpeedTestOutcome>((r) => (answer = r)));
  const api = makeFakeApi({ testSpeed });
  render(<App api={api} />);
  await userEvent.click(button("Drives"));
  const ssd = await screen.findByRole("listitem", { name: "Samsung T7" });
  await waitFor(() => expect(ssd).toHaveTextContent("Healthy"));
  // A NAS has no health to ask for.
  expect(api.driveHealth).toHaveBeenCalledTimes(2);
  expect(api.testSpeed).not.toHaveBeenCalled();

  await userEvent.click(within(ssd).getByRole("button", { name: "Test speed" }));
  expect(testSpeed).toHaveBeenCalledExactlyOnceWith("E:\\");
  for (const other of screen.getAllByRole("button", { name: "Test speed" })) {
    expect(other).toBeDisabled();
  }
  await userEvent.click(within(ssd).getByRole("button", { name: "Stop" }));
  expect(api.stopSpeedTest).toHaveBeenCalledTimes(1);
  await act(async () => answer({ type: "done", write: 480e6, read: 520e6, smallFiles: 1240 }));
  expect(ssd).toHaveTextContent("480 MB/s");
});

test("leaving Drives stops a running test", async () => {
  const api = makeFakeApi({ testSpeed: vi.fn(() => new Promise<never>(() => {})) });
  render(<App api={api} />);
  await userEvent.click(button("Drives"));
  await userEvent.click((await screen.findAllByRole("button", { name: "Test speed" }))[0]);
  await userEvent.click(button("Back"));
  expect(view()).toBe("start");
  expect(api.stopSpeedTest).toHaveBeenCalledTimes(1);
});

test("the estimate comes from a test while the compare is on screen", async () => {
  const review = { ...fixtureCompare.review, estimate: null };
  let answer!: (r: typeof fixtureCompare.review) => void;
  const api = makeFakeApi({
    startCompare: vi.fn(async () => ({
      type: "compared" as const,
      view: { ...fixtureCompare, review, measure: true },
    })),
    measureSpeed: vi.fn(() => new Promise<typeof fixtureCompare.review>((r) => (answer = r))),
  });
  render(<App api={api} initial={demoState("compare")} />);
  await userEvent.click(button("Compare again"));
  expect(await screen.findByText("Testing the speed…")).toBeVisible();
  await act(async () => answer({ ...review, estimate: { seconds: 720, tested: true } }));
  expect(screen.getByText("About 12 min")).toBeVisible();
  expect(api.stopSpeedTest).not.toHaveBeenCalled();
});

test("going back stops the test for the estimate", async () => {
  const api = makeFakeApi({
    startCompare: vi.fn(async () => ({
      type: "compared" as const,
      view: { ...fixtureCompare, review: { ...fixtureCompare.review, estimate: null }, measure: true },
    })),
    measureSpeed: vi.fn(() => new Promise<never>(() => {})),
  });
  render(<App api={api} initial={demoState("compare")} />);
  await userEvent.click(button("Compare again"));
  await screen.findByText("Testing the speed…");
  await userEvent.click(button("Back"));
  await waitFor(() => expect(api.stopSpeedTest).toHaveBeenCalledTimes(1));
});

test("a transfer goes from the compare screen into the queue, and out again", async () => {
  const api = makeFakeApi();
  render(<App api={api} initial={demoState("compare")} />);
  await userEvent.click(button("Add to queue"));
  const list = await screen.findByRole("list", { name: "Queue" });
  expect(within(list).getAllByRole("listitem")).toHaveLength(2);
  await userEvent.click(button("Remove Samsung T7 to HOMENAS from the queue"));
  expect(api.queueRemove).toHaveBeenCalledWith("q1");
  await waitFor(() => expect(within(list).getAllByRole("listitem")).toHaveLength(1));
  await userEvent.click(button("Open This PC to Samsung T7"));
  expect(api.queueTake).toHaveBeenCalledWith("q2", false);
  await waitFor(() => expect(view()).toBe("compare"));
});

test("a queue is not closed away without a question", async () => {
  const api = makeFakeApi({ queueList: vi.fn(async () => fixtureQueue) });
  render(<App api={api} />);
  await screen.findByRole("list", { name: "Queue" });
  let allowed = true;
  act(() => void (allowed = api.emit.closeRequested()));
  expect(allowed).toBe(false);
  await userEvent.click(button("Keep open"));
  expect(api.closeWindow).not.toHaveBeenCalled();
  act(() => void api.emit.closeRequested());
  await userEvent.click(button("Close anyway"));
  await waitFor(() => expect(api.closeWindow).toHaveBeenCalledTimes(1));
});

test("an update waits for the queue", async () => {
  const api = makeFakeApi({
    queueList: vi.fn(async () => fixtureQueue),
    updateCheck: vi.fn(async () => ({
      type: "available" as const,
      update: { version: "9.0.0", notes: [] },
    })),
  });
  render(<App api={api} />);
  await screen.findByRole("list", { name: "Queue" });
  await userEvent.click(await screen.findByRole("button", { name: "Update and restart" }));
  expect(screen.getByRole("dialog")).toHaveTextContent("empties the queue");
  expect(api.updateInstall).not.toHaveBeenCalled();
});

test("the pair on the start screen can be scheduled", async () => {
  const api = makeFakeApi({ scheduleList: vi.fn(async () => fixtureSchedules) });
  render(<App api={api} initial={demoState("start")} />);
  await userEvent.click(button("Schedule"));
  const dialog = screen.getByRole("dialog");
  expect(dialog).toHaveTextContent("Old versions are always kept");
  for (const day of ["Sat", "Sun"]) {
    await userEvent.click(within(dialog).getByRole("button", { name: day }));
  }
  await userEvent.click(within(dialog).getByRole("button", { name: "Schedule" }));
  const days = [0, 1, 2, 3, 4];
  expect(vi.mocked(api.scheduleAdd).mock.calls[0].slice(2)).toEqual([
    "mirror",
    false,
    { days, hour: 18, minute: 0 },
  ]);
  await waitFor(() => expect(view()).toBe("schedules"));
});

test("a schedule needs a day", async () => {
  const api = makeFakeApi();
  render(<App api={api} initial={demoState("start")} />);
  await userEvent.click(button("Schedule"));
  const dialog = screen.getByRole("dialog");
  for (const day of ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]) {
    await userEvent.click(within(dialog).getByRole("button", { name: day }));
  }
  await userEvent.click(within(dialog).getByRole("button", { name: "Schedule" }));
  expect(within(dialog).getByRole("alert")).toHaveTextContent("Choose at least one day");
  expect(api.scheduleAdd).not.toHaveBeenCalled();
});

test("a schedule that didn't run is on the start screen until it is seen", async () => {
  let schedules: ScheduleView[] = fixtureSchedules;
  const api = makeFakeApi({
    scheduleList: vi.fn(async () => schedules),
    schedulesSeen: vi.fn(async () => {
      schedules = schedules.map((s) => ({ ...s, last: s.last && { ...s.last, seen: true } }));
    }),
  });
  render(<App api={api} />);
  await screen.findByText(/Samsung T7 to This PC: Didn't run/);
  await userEvent.click(button("Show schedules"));
  await waitFor(() => expect(api.schedulesSeen).toHaveBeenCalled());
  await userEvent.click(button("Back"));
  await waitFor(() => expect(screen.queryByText(/Didn't run/)).toBeNull());
});

test("a schedule is switched off, changed and removed", async () => {
  const api = makeFakeApi({ scheduleList: vi.fn(async () => fixtureSchedules) });
  render(<App api={api} initial={demoState("schedules")} />);
  const row = await screen.findByRole("listitem", { name: "This PC to HOMENAS" });
  await userEvent.click(within(row).getByRole("switch"));
  expect(api.scheduleSetOn).toHaveBeenCalledWith("s1", false);
  await userEvent.click(within(row).getByRole("button", { name: "Change time" }));
  await userEvent.click(button("Mon"));
  await userEvent.click(button("Save"));
  expect(api.scheduleSetWhen).toHaveBeenCalledWith("s1", {
    days: [1, 2, 3, 4, 5, 6],
    hour: 18,
    minute: 0,
  });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await userEvent.click(within(row).getByRole("button", { name: "Remove This PC to HOMENAS" }));
  expect(api.scheduleRemove).not.toHaveBeenCalled();
  await userEvent.click(button("Remove"));
  expect(api.scheduleRemove).toHaveBeenCalledWith("s1");
});

test("an app that a schedule started runs it at once, and closes if nobody looked", async () => {
  const api = makeFakeApi({
    scheduleList: vi.fn(async () => fixtureSchedules),
    takeDue: vi.fn().mockResolvedValueOnce(["s1", "s2"]).mockResolvedValue([]),
  });
  render(<App api={api} />);
  await waitFor(() => expect(api.scheduleStart).toHaveBeenCalledWith("s1"));
  // The other one follows; only then is there nothing left to stay open for.
  expect(api.closeIfUnseen).not.toHaveBeenCalled();
  await waitFor(() => expect(api.scheduleStart).toHaveBeenCalledWith("s2"), { timeout: 7000 });
  await waitFor(() => expect(api.closeIfUnseen).toHaveBeenCalledTimes(1));
}, 10_000);

test("a schedule that comes while a compare is read waits", async () => {
  const api = makeFakeApi({ scheduleList: vi.fn(async () => fixtureSchedules) });
  render(<App api={api} initial={demoState("compare")} />);
  await userEvent.click(screen.getByText("18.3 GB to copy"));
  vi.mocked(api.takeDue).mockResolvedValueOnce(["s1"]);
  await act(async () => api.emit.scheduleDue());
  expect(api.scheduleStart).not.toHaveBeenCalled();
  expect(view()).toBe("compare");
});
