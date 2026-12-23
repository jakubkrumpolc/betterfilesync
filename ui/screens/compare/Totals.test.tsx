import { render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { fixtureCompare } from "../../demo/fixtures";
import Totals from "./Totals";

test("four tiles one-way, counts with separators", () => {
  render(<Totals mode="update" totals={fixtureCompare.review.totals} />);
  expect(screen.getAllByRole("listitem").map((li) => li.textContent)).toEqual([
    "1,148New files to copy",
    "37Changed files to replace",
    "6Files to remove",
    "8,912Already the same",
  ]);
});
