import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { compareView } from "./states";
import Warnings from "./Warnings";

test("every Review opens its own list", async () => {
  const onReview = vi.fn();
  const view = compareView({
    warnings: [
      { type: "removes", side: "right", count: 1, folders: 0, first: ["a"] },
      { type: "replacesNewer", count: 1, first: ["b"] },
      { type: "conflicts", count: 1, first: ["c"] },
    ],
    deletedOnRight: 2,
    skipped: [{ path: "d", reason: { type: "link" } }],
  });
  render(<Warnings view={view} onReview={onReview} />);
  for (const b of screen.getAllByRole("button", { name: "Review" })) await userEvent.click(b);
  expect(onReview.mock.calls).toEqual([
    [["remove"], "Files to remove"],
    [["replacesNewer"], "Newer files to replace"],
    [["conflict"], "Conflicts"],
    [["deletedOnRight"], "Deleted on HOMENAS"],
    [["skipped"], "Skipped items"],
  ]);
});

test("a removal of folders only opens a list of folders", async () => {
  const onReview = vi.fn();
  const warnings = [
    { type: "removes" as const, side: "right" as const, count: 0, folders: 2, first: ["a", "b"] },
  ];
  render(<Warnings view={compareView({ warnings })} onReview={onReview} />);
  await userEvent.click(screen.getByRole("button", { name: "Review" }));
  expect(onReview).toHaveBeenCalledWith(["remove"], "Folders to remove");
});

test("nothing risky shows nothing", () => {
  const { container } = render(<Warnings view={compareView({ warnings: [] })} onReview={() => {}} />);
  expect(container).toBeEmptyDOMElement();
});

test("missing leave-out names are a warning, even with nothing else risky", () => {
  const view = { ...compareView({ warnings: [] }), settingsProblem: "unreadable" as const };
  render(<Warnings view={view} onReview={() => {}} />);
  expect(
    screen.getByText('Your "Always leave out" names couldn\'t be read', { exact: false }),
  ).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Review" })).toBeNull();
});
