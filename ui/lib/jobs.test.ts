import { expect, test } from "vitest";
import type { HealthView } from "../bindings/HealthView";
import type { ScheduledEnd } from "../bindings/ScheduledEnd";
import type { SyncOutcome } from "../bindings/SyncOutcome";
import { fixtureCompare, fixtureHealth, fixtureQueue, fixtureReport } from "../demo/fixtures";
import {
  dayAndTime,
  endText,
  estimateText,
  healthText,
  queueDoneText,
  queuedWork,
  queueProblem,
  queueResult,
  speedProblem,
  speedText,
  whenText,
} from "./jobs";

const names = { left: "Samsung T7", right: "HOMENAS" };
const quiet: HealthView = {
  level: "unknown",
  model: null,
  celsius: null,
  usedPercent: null,
  sparePercent: null,
  bytesWritten: null,
  hoursOn: null,
  mediaErrors: null,
};

test("a drive that says nothing is not called healthy", () => {
  for (const health of [null, quiet]) {
    const { level, title, detail } = healthText(health, "external");
    expect(level).toBe("none");
    expect(title).toBe("Doesn't say how healthy it is");
    expect(detail).toBe("Many USB drives don't pass that on.");
  }
  expect(healthText(null, "network").title).toBe("Checked by the NAS");
});

test("a drive's own numbers are told, and those it doesn't have are not", () => {
  expect(healthText(fixtureHealth, "internal")).toEqual({
    level: "good",
    title: "Healthy",
    detail: "3% worn, 41 °C, 28.4 TB written, on for 5,210 hours",
  });
  expect(healthText({ ...quiet, level: "healthy" }, "external").title).toBe("No problems reported");
  const failing = healthText({ ...fixtureHealth, level: "failing", mediaErrors: 2 }, "internal");
  expect(failing.level).toBe("bad");
  expect(failing.detail).toContain("2 read errors");
});

test("a speed test's outcome", () => {
  const speed = { type: "done" as const, write: 480e6, read: 3.1e9, smallFiles: 1240.4 };
  expect(speedText(speed).map((s) => s.value)).toEqual(["480 MB/s", "3.1 GB/s", "1,240 a second"]);
  expect(speedProblem(speed, "E")).toBeNull();
  expect(speedProblem({ type: "stopped" }, "E")).toBeNull();
  expect(speedProblem({ type: "noRoom" }, "E")).toMatch(/too little free space/);
});

test.each([
  [4, "A few seconds"],
  [44, "About 40 s"],
  [171, "About 3 min"],
  [1500, "About 25 min"],
  [3595, "About 1 h"],
  [8000, "About 2 h 15 min"],
])("an estimate of %d s is %s", (seconds, text) => {
  expect(estimateText({ seconds, tested: false })).toBe(text);
});

test("what a transfer in the queue will do", () => {
  expect(queuedWork(fixtureQueue[0])).toBe("18.3 GB, 1,185 files, 6 removed");
  const none = { files: 0, bytes: 0 };
  expect(queuedWork({ ...fixtureQueue[0], copy: none })).toBe("6 files removed");
  expect(queuedWork({ ...fixtureQueue[0], copy: none, removeFiles: 0 })).toBe("Only small changes");
});

test("why a transfer can't be added to the queue", () => {
  expect(queueProblem({ type: "clash", side: "right" }, names)).toContain("HOMENAS");
  expect(queueProblem({ type: "noRoom", side: "right", need: 9e9, free: 1e9 }, names)).toBe(
    "Together with the queue this needs 9 GB on HOMENAS, which has only 1 GB free.",
  );
  expect(queueProblem({ type: "blocked", guards: [] }, names)).toBeNull();
});

test("only a transfer that did not start stays in the queue", () => {
  const result = (outcome: SyncOutcome | null) => queueResult(fixtureCompare, outcome);
  expect(result({ type: "done", report: fixtureReport })).toMatchObject({
    text: "Done. 1,185 files copied, 6 removed (restorable for 30 days).",
    problem: false,
    kept: false,
  });
  expect(result(null)).toMatchObject({ problem: true, kept: false });
  expect(result({ type: "folderGone", side: "left" })).toMatchObject({
    text: "Didn't run. The folder on Samsung T7 can't be reached.",
    problem: true,
    kept: true,
  });
  const problems = [{ path: "a", kind: "inUse" as const, detail: "" }];
  const skipped = result({ type: "done", report: { ...fixtureReport, problems } });
  expect(skipped.problem).toBe(true);
  expect(skipped.text).toMatch(/1 problem\.$/);
});

test("the end of a queue counts the ones to look at", () => {
  const good = queueResult(fixtureCompare, { type: "done", report: fixtureReport });
  const bad = queueResult(fixtureCompare, null);
  expect(queueDoneText([good, good], false)).toBe("Queue done: 2 transfers.");
  expect(queueDoneText([good, bad], false)).toBe("Queue done: 1 of 2 transfers needs a look.");
  expect(queueDoneText([bad, bad, good], false)).toBe("Queue done: 2 of 3 transfers need a look.");
});

test.each([
  [[0, 1, 2, 3, 4, 5, 6], "Every day at 6:05 PM"],
  [[0, 1, 2, 3, 4], "Weekdays at 6:05 PM"],
  [[5, 6], "Weekends at 6:05 PM"],
  [[0, 4], "Mon, Fri at 6:05 PM"],
])("%j is %s", (days, text) => {
  expect(whenText({ days, hour: 18, minute: 5 }, "en-US")).toBe(text);
});

test("a day near today is named, across a clock change too", () => {
  // The clocks go back in Europe on this Sunday.
  const now = new Date(2026, 9, 24, 12).getTime();
  const at = (day: number) => dayAndTime(new Date(2026, 9, day, 18).getTime(), now, "en-US");
  expect(at(24)).toBe("today at 6:00 PM");
  expect(at(25)).toBe("tomorrow at 6:00 PM");
  expect(at(23)).toBe("yesterday at 6:00 PM");
  expect(at(26)).toBe("Monday at 6:00 PM");
  expect(at(2)).toBe("Oct 2 at 6:00 PM");
});

const done = { type: "done", copied: 0, moved: 0, removed: 0, problems: 0, conflicts: 0, unread: 0 } as const;
test.each<[ScheduledEnd, string, boolean]>([
  [{ ...done, copied: 48, removed: 2 }, "48 files copied, 2 files removed.", false],
  [{ ...done, copied: 1, problems: 1 }, "1 file copied. 1 item was skipped.", true],
  [{ ...done, conflicts: 2 }, "Done. 2 conflicts were left for you to decide.", false],
  [{ type: "nothingToDo", conflicts: 0, unread: 0 }, "Nothing to sync.", false],
  [{ type: "nothingToDo", conflicts: 0, unread: 3 }, "Nothing to sync. 3 items couldn't be read.", true],
  [{ type: "diskFull", side: "right" }, "Stopped: HOMENAS is full.", true],
  [
    { type: "notRun", why: { type: "folderGone", side: "left" } },
    "Didn't run. The folder on Samsung T7 couldn't be reached.",
    true,
  ],
  [
    { type: "notRun", why: { type: "manyRemovals", side: "right", count: 900, of: 1000 } },
    "Didn't run. It would have removed 900 of 1,000 files from HOMENAS. Compare the folders to check that this is right.",
    true,
  ],
])("a schedule that ended with %j", (end, text, problem) => {
  expect(endText(end, names)).toEqual({ text, problem });
});
