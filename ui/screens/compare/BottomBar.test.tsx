import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import BottomBar from "./BottomBar";
import { compareView } from "./states";

test("shows the sentence and runs the buttons", async () => {
  const onCompare = vi.fn();
  const onSync = vi.fn();
  const onQueue = vi.fn();
  render(<BottomBar view={compareView()} onCompare={onCompare} onQueue={onQueue} onSync={onSync} />);
  expect(screen.getByText("Will copy 18.3 GB to HOMENAS, which has 2.1 TB free.")).toBeVisible();
  await userEvent.click(screen.getByRole("button", { name: "Compare again" }));
  await userEvent.click(screen.getByRole("button", { name: "Add to queue" }));
  await userEvent.click(screen.getByRole("button", { name: "Sync" }));
  expect(onCompare).toHaveBeenCalledTimes(1);
  expect(onSync).toHaveBeenCalledTimes(1);
  expect(onQueue).toHaveBeenCalledTimes(1);
});

test("a guard turns Sync off", () => {
  const view = compareView({ guards: [{ type: "emptySourceMirror" }] });
  render(<BottomBar view={view} onCompare={() => {}} onQueue={() => {}} onSync={() => {}} />);
  expect(screen.getByRole("button", { name: "Sync" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "Add to queue" })).toBeDisabled();
});
