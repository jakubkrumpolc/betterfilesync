import { render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { fixtureCompare } from "../../demo/fixtures";
import Totals from "./Totals";

test("four tiles one-way, counts with separators", () => {
  render(<Totals mode="update" totals={fixtureCompare.review.totals} />);
  expect(screen.getAllByRole("listitem").map((li) => li.textContent)).toEqual([
    "1,148New files to copy17.9 GB",
    "37Changed files to replace410 MB",
    "6Files to remove85 MB",
    "8,912Already the same96 GB",
  ]);
});

test("a tile with no files has no size", () => {
  const none = { files: 0, bytes: 0 };
  render(<Totals mode="update" totals={{ ...fixtureCompare.review.totals, remove: none }} />);
  expect(screen.getAllByRole("listitem")[2]).toHaveTextContent(/^0Files to remove$/);
});
