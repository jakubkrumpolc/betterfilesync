import { expect, test } from "vitest";
import { RateMeter } from "./rate";

/** Feeds `bytesPerStep` every 100 ms from `from` for `ms`, both ends included. */
function feed(meter: RateMeter, from: number, ms: number, bytesPerStep: number, base = 0) {
  for (let t = 0; t <= ms; t += 100) meter.add(base + (t / 100) * bytesPerStep, from + t);
}

test("rate is 0 until 2 s of samples", () => {
  const meter = new RateMeter();
  expect(meter.rate()).toBe(0);
  feed(meter, 0, 1900, 1000);
  expect(meter.rate()).toBe(0);
  meter.add(20_000, 2000);
  expect(meter.rate()).toBe(10_000);
});

test("steady 112 MB/s", () => {
  const meter = new RateMeter();
  feed(meter, 1000, 8000, 11_200_000);
  expect(Math.abs(meter.rate() - 112_000_000)).toBeLessThan(1_120_000);
});

test("secondsLeft uses the rate", () => {
  const meter = new RateMeter();
  expect(meter.secondsLeft(1000)).toBe(Infinity);
  feed(meter, 0, 2000, 100);
  expect(meter.secondsLeft(5000)).toBe(5);
  expect(meter.secondsLeft(0)).toBe(0);
});

test("only the last window counts", () => {
  const meter = new RateMeter();
  feed(meter, 0, 5000, 1_000_000);
  feed(meter, 5000, 6000, 10, 50_000_000);
  expect(meter.rate()).toBe(100);
});

test("a gap longer than the window is not averaged in", () => {
  const meter = new RateMeter();
  feed(meter, 0, 3000, 1000);
  meter.add(31_000, 60_000);
  expect(meter.rate()).toBe(0);
  feed(meter, 60_000, 2000, 1000, 31_000);
  expect(meter.rate()).toBe(10_000);
});

test("reset forgets the samples before a pause", () => {
  const meter = new RateMeter();
  feed(meter, 0, 3000, 1000);
  meter.reset();
  feed(meter, 4000, 2000, 500, 30_000);
  expect(meter.rate()).toBe(5000);
});

test("times that stand still or go back don't break the rate", () => {
  const meter = new RateMeter();
  feed(meter, 1000, 2000, 1000);
  meter.add(20_500, 3000);
  meter.add(99_999, 500);
  expect(meter.rate()).toBe(10_250);
});

test("fewer bytes than before starts again, as a new run", () => {
  const meter = new RateMeter();
  feed(meter, 0, 3000, 1000);
  meter.add(5, 3100);
  expect(meter.rate()).toBe(0);
});
