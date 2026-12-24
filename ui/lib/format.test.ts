import { describe, expect, test } from "vitest";
import {
  fmtBytes,
  fmtCount,
  fmtDay,
  fmtSpan,
  fmtTimeLeft,
  fmtTime,
  middleTruncate,
  plural,
  relativeTime,
} from "./format";

describe("fmtBytes", () => {
  test.each([
    [0, "0 B"],
    [999, "999 B"],
    [1000, "1 KB"],
    [1500, "1.5 KB"],
    [4_000_000, "4 MB"],
    [210_000_000, "210 MB"],
    [18_300_000_000, "18.3 GB"],
    [412_300_000_000, "412 GB"],
    [1e12, "1 TB"],
    [2.1e12, "2.1 TB"],
    [99_960, "100 KB"],
    [999_600, "1 MB"],
  ])("%d -> %s", (n, out) => {
    expect(fmtBytes(n)).toBe(out);
  });
});

test("fmtCount groups thousands", () => {
  expect(fmtCount(1148)).toBe("1,148");
});

test("plural", () => {
  expect(plural(1, "file", "files")).toBe("1 file");
  expect(plural(1148, "file", "files")).toBe("1,148 files");
  expect(plural(0, "file", "files")).toBe("0 files");
});

describe("relativeTime", () => {
  const now = new Date(2026, 11, 16, 12, 0).getTime();
  const at = (y: number, mo: number, d: number, h = 12, mi = 0) =>
    new Date(y, mo, d, h, mi).getTime();
  test.each([
    ["30 s ago", now - 30_000, "Just now"],
    ["5 min ago", now - 5 * 60_000, "5 min ago"],
    ["3 h ago", at(2026, 11, 16, 9), "Today"],
    ["yesterday 18:00", at(2026, 11, 15, 18), "Yesterday"],
    ["2 days ago", at(2026, 11, 14, 12), "2 days ago"],
    ["9 days ago", at(2026, 11, 7, 12), "Last week"],
    ["2026-12-01", at(2026, 11, 1, 9), "Dec 1"],
    ["2025-11-20", at(2025, 10, 20, 9), "Nov 20, 2025"],
  ])("%s", (_name, then, out) => {
    expect(relativeTime(then, now)).toBe(out);
  });
});

describe("fmtSpan", () => {
  test.each([
    [0, "0 s"],
    [45.4, "45 s"],
    [59.6, "1 min"],
    [83, "1 min 23 s"],
    [120, "2 min"],
    [3599, "59 min 59 s"],
    [3600, "1 h"],
    [7199, "2 h"],
    [7500, "2 h 5 min"],
    [-1, "0 s"],
    [NaN, "0 s"],
  ])("%d -> %s", (s, out) => {
    expect(fmtSpan(s)).toBe(out);
  });
});

describe("fmtTimeLeft", () => {
  test.each([
    [45, "45 s"],
    [83, "1 min 25 s"],
    [3725, "1 h 2 min"],
    [59.6, "1 min"],
    [597, "9 min 55 s"],
    [599, "10 min"],
    [845, "14 min"],
    [3598, "1 h"],
  ])("%d -> %s", (s, out) => {
    expect(fmtTimeLeft(s)).toBe(out);
  });
  test("is null while it isn't known", () => {
    expect(fmtTimeLeft(Infinity)).toBeNull();
  });
});

describe("middleTruncate", () => {
  test("shortens in the middle", () => {
    expect(middleTruncate("C:\\Users\\jakub\\Documents\\Projects", 20)).toBe(
      "C:\\Users\\…\\Projects",
    );
  });
  test("leaves short strings alone", () => {
    expect(middleTruncate("C:\\Users", 20)).toBe("C:\\Users");
  });
});

test("fmtTime gives a medium date", () => {
  expect(fmtTime(Date.UTC(2026, 11, 9, 13, 5), "en-US")).toContain("Dec 9, 2026");
});

test("fmtDay is the same day in every time zone", () => {
  expect(fmtDay("2026-12-24")).toBe("December 24, 2026");
});
