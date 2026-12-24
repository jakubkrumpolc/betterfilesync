import { fireEvent, render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import SpeedGraph, { ceiling } from "./SpeedGraph";

const MB = 1e6;

test("sums itself up in words", () => {
  render(<SpeedGraph speed={{ bucketSeconds: 2, bytes: [100 * MB, 240 * MB, 200 * MB] }} />);
  expect(screen.getByRole("img")).toHaveAccessibleName(
    "Speed over 6 s: between 50 MB/s and 120 MB/s",
  );
});

test("says the speed at the pointer", () => {
  render(<SpeedGraph speed={{ bucketSeconds: 2, bytes: [100 * MB, 240 * MB, 200 * MB] }} />);
  const plot = screen.getByRole("img").parentElement!;
  vi.spyOn(plot, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 200, 80));
  fireEvent.pointerMove(plot, { clientX: 110 });
  expect(screen.getByRole("status")).toHaveTextContent("120 MB/s after 2 s");
  fireEvent.pointerMove(plot, { clientX: 500 });
  expect(screen.getByRole("status")).toHaveTextContent("100 MB/s after 4 s");
  fireEvent.pointerLeave(plot);
  expect(screen.queryByRole("status")).not.toBeInTheDocument();
});

test("waits until there is something to draw", () => {
  const { rerender } = render(<SpeedGraph speed={null} />);
  expect(screen.getByText("Shows after a few seconds.")).toBeInTheDocument();
  rerender(<SpeedGraph speed={{ bucketSeconds: 1, bytes: [5] }} />);
  expect(screen.queryByRole("img")).not.toBeInTheDocument();
});

test("a standstill draws a line at the bottom, not NaN", () => {
  render(<SpeedGraph speed={{ bucketSeconds: 1, bytes: [0, 0, 0] }} />);
  expect(screen.getByRole("img").innerHTML).not.toContain("NaN");
});

test("the scale ends at a round number above the fastest", () => {
  expect([0, 7, 118 * MB, 120 * MB, 201 * MB, 1.1e9].map(ceiling)).toEqual([
    1,
    8,
    120 * MB,
    120 * MB,
    250 * MB,
    1.2e9,
  ]);
});
