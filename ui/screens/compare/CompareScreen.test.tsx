import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import App from "../../App";
import type { Api } from "../../api";
import type { GuardView } from "../../bindings/GuardView";
import type { SyncOutcome } from "../../bindings/SyncOutcome";
import type { AppState } from "../../state";
import { makeFakeApi } from "../../test/fakeApi";
import { stubMatchMedia } from "../../test/stubs";
import { compared } from "./states";

beforeEach(stubMatchMedia);
afterEach(() => vi.unstubAllGlobals());

async function show(api: Api, initial: AppState = compared()) {
  const view = render(
    <StrictMode>
      <App api={api} initial={initial} />
    </StrictMode>,
  );
  await act(async () => {});
  return view;
}
const main = () => screen.getByRole("main");
const button = (name: string) => screen.getByRole("button", { name });
const syncButton = () => button("Sync");
const large = (count: number, of = 100): Extract<GuardView, { type: "largeRemoval" }> => ({
  type: "largeRemoval",
  side: "right",
  count,
  of,
});
const sync = (...outcomes: SyncOutcome[]) => {
  const fn = vi.fn<Api["startSync"]>();
  for (const o of outcomes) fn.mockResolvedValueOnce(o);
  return fn;
};

const removes = {
  type: "removes" as const,
  side: "right" as const,
  count: 6,
  folders: 0,
  first: ["docs\\old-brief.pdf", "docs\\draft-v1.docx", "assets\\logo-old.svg"],
};

test("renders mockup totals", async () => {
  await show(makeFakeApi(), compared({ warnings: [removes] }));
  for (const n of ["1,148", "37", "6", "8,912"]) expect(screen.getByText(n)).toBeInTheDocument();
  expect(screen.getByText("Changed files to replace")).toBeInTheDocument();
  expect(screen.getByText("6 files will be removed from HOMENAS")).toBeInTheDocument();
  expect(
    screen.getByText("docs\\old-brief.pdf, docs\\draft-v1.docx, assets\\logo-old.svg and 3 more"),
  ).toBeInTheDocument();
  expect(screen.getByText("Mirror")).toBeInTheDocument();
  expect(screen.getByText("E:\\Projects\\Website")).toBeInTheDocument();
  expect(screen.getByText("Will copy 18.3 GB to HOMENAS, which has 2.1 TB free.")).toBeInTheDocument();
});

test("the size to copy leads the screen", async () => {
  await show(makeFakeApi());
  expect(screen.getByRole("heading", { name: "18.3 GB to copy" })).toBeVisible();
  expect(screen.getByText("1,185 files to HOMENAS")).toBeVisible();
});

test("the size is gone once it no longer holds", async () => {
  await show(makeFakeApi(), { ...compared(), outOfDate: true });
  expect(screen.queryByText("18.3 GB to copy")).toBeNull();
});

test("two-way shows five tiles with across labels", async () => {
  const totals = compared().compare!.review.totals;
  await show(makeFakeApi(), compared({ totals: { ...totals, conflicts: 2 } }, "twoWay"));
  const tiles = within(screen.getByRole("list", { name: "Totals" })).getAllByRole("listitem");
  expect(tiles).toHaveLength(5);
  expect(screen.getByText("New files to copy across")).toBeInTheDocument();
  expect(screen.getByText("Changed files to copy across")).toBeInTheDocument();
  expect(tiles[4]).toHaveTextContent("2Conflicts to choose");
});

test("review opens the file list filtered", async () => {
  await show(makeFakeApi(), compared({ warnings: [removes] }));
  await userEvent.click(button("Review"));
  expect(main()).toHaveAttribute("data-view", "files");
});

test("back goes to Start", async () => {
  await show(makeFakeApi());
  await userEvent.click(button("Back"));
  expect(main()).toHaveAttribute("data-view", "start");
});

test("sync without a large removal starts unconfirmed and shows the done view", async () => {
  const api = makeFakeApi();
  await show(api);
  await userEvent.click(syncButton());
  expect(api.startSync).toHaveBeenCalledTimes(1);
  expect(api.startSync).toHaveBeenCalledWith(false);
  await waitFor(() => expect(main()).toHaveAttribute("data-view", "done"));
});

test("a double click on Sync starts one sync", async () => {
  const api = makeFakeApi({ startSync: vi.fn(() => new Promise<SyncOutcome>(() => {})) });
  await show(api);
  const b = syncButton();
  act(() => {
    b.click();
    b.click();
  });
  expect(api.startSync).toHaveBeenCalledTimes(1);
  expect(main()).toHaveAttribute("data-view", "syncing");
});

test("large removal asks before syncing", async () => {
  const api = makeFakeApi();
  await show(api, compared({ guards: [large(30)] }));
  await userEvent.click(syncButton());
  const dialog = screen.getByRole("dialog", { name: "Remove 30 files from HOMENAS?" });
  expect(dialog).toHaveTextContent(
    "That's 30% of the files there. They go to the restore folder and can be restored for 30 days.",
  );
  expect(api.startSync).not.toHaveBeenCalled();
  await userEvent.dblClick(within(dialog).getByRole("button", { name: "Remove and sync" }));
  expect(api.startSync).toHaveBeenCalledTimes(1);
  expect(api.startSync).toHaveBeenCalledWith(true);
});

test("cancelling the removal dialog starts nothing", async () => {
  const api = makeFakeApi();
  await show(api, compared({ guards: [large(30)] }));
  await userEvent.click(syncButton());
  await userEvent.click(button("Cancel"));
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  await userEvent.click(syncButton());
  await userEvent.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(api.startSync).not.toHaveBeenCalled();
});

test("both sides' large removals are shown before confirming", async () => {
  await show(
    makeFakeApi(),
    compared({ guards: [{ ...large(30), side: "left" }, large(40)] }, "twoWay"),
  );
  await userEvent.click(syncButton());
  const dialog = screen.getByRole("dialog", { name: "Remove files from both folders?" });
  expect(dialog).toHaveTextContent("Remove 30 files from Samsung T7?");
  expect(dialog).toHaveTextContent("Remove 40 files from HOMENAS?");
});

test("needsConfirmation reopens the dialog with the new numbers", async () => {
  const startSync = sync(
    { type: "needsConfirmation", guards: [large(50)] },
    { type: "needsConfirmation", guards: [large(60)] },
  );
  await show(makeFakeApi({ startSync }), compared({ guards: [large(30)] }));
  await userEvent.click(syncButton());
  await userEvent.click(button("Remove and sync"));
  expect(main()).toHaveAttribute("data-view", "compare");
  expect(screen.getByRole("dialog", { name: "Remove 50 files from HOMENAS?" })).toBeInTheDocument();
  expect(startSync).toHaveBeenCalledTimes(1);
  await userEvent.click(button("Remove and sync"));
  expect(screen.getByRole("dialog", { name: "Remove 60 files from HOMENAS?" })).toBeInTheDocument();
  expect(startSync.mock.calls).toEqual([[true], [true]]);
});

test("a removal that only the sync found asks before confirming", async () => {
  const startSync = sync({ type: "needsConfirmation", guards: [large(50)] });
  await show(makeFakeApi({ startSync }));
  await userEvent.click(syncButton());
  expect(screen.getByRole("dialog", { name: "Remove 50 files from HOMENAS?" })).toBeInTheDocument();
  expect(startSync.mock.calls).toEqual([[false]]);
});

test("not enough space disables sync", async () => {
  await show(
    makeFakeApi(),
    compared({ guards: [{ type: "notEnoughSpace", side: "right", need: 5e9, free: 1e9 }] }),
  );
  expect(syncButton()).toBeDisabled();
  expect(screen.getByText(/^Needs 5 GB on HOMENAS/)).toBeInTheDocument();
});

test("nothing to do disables sync", async () => {
  const zero = { files: 0, bytes: 0 };
  await show(
    makeFakeApi(),
    compared({
      totals: {
        new: zero,
        moved: zero,
        changed: zero,
        remove: zero,
        same: { files: 9, bytes: 1 },
        conflicts: 0,
      },
      writeBytes: { left: 0, right: 0 },
      writeFiles: { left: 0, right: 0 },
      removeFiles: { left: 0, right: 0 },
      differs: false,
    }),
  );
  expect(syncButton()).toBeDisabled();
  expect(screen.getByText("Everything is already the same.")).toBeInTheDocument();
});

test("blocked returns to compare and the bottom bar shows the guard", async () => {
  const startSync = sync({
    type: "blocked",
    guards: [{ type: "notEnoughSpace", side: "right", need: 5e9, free: 1e9 }],
  });
  await show(makeFakeApi({ startSync }));
  await userEvent.click(syncButton());
  expect(main()).toHaveAttribute("data-view", "compare");
  expect(screen.getByText(/^Needs 5 GB on HOMENAS/)).toBeInTheDocument();
  expect(syncButton()).toBeDisabled();
});

test("folder gone returns to compare with message", async () => {
  const startSync = sync({ type: "folderGone", side: "right" });
  await show(makeFakeApi({ startSync }));
  await userEvent.click(syncButton());
  expect(main()).toHaveAttribute("data-view", "compare");
  expect(screen.getByRole("alert")).toHaveTextContent(
    "HOMENAS can't be found any more. Reconnect it, then compare again.",
  );
  await userEvent.click(button("Close"));
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
});

test.each([
  ["left", "From"],
  ["right", "To"],
] as const)("folder changed on the %s names the %s folder", async (side, name) => {
  const startSync = sync({ type: "folderChanged", side });
  await show(makeFakeApi({ startSync }));
  await userEvent.click(syncButton());
  expect(screen.getByRole("alert")).toHaveTextContent(
    `The ${name} folder is now on a different drive. Reconnect the right drive, or go back and choose the folder again.`,
  );
  // The numbers are about the other drive.
  expect(syncButton()).toBeDisabled();
  await userEvent.click(button("Close"));
  expect(syncButton()).toBeDisabled();
});

test("cancelled before start returns to compare", async () => {
  const startSync = sync({ type: "cancelledBeforeStart" });
  await show(makeFakeApi({ startSync }));
  await userEvent.click(syncButton());
  expect(main()).toHaveAttribute("data-view", "compare");
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
});

test("a rejected sync returns to compare, where only a new compare turns Sync on", async () => {
  const startSync = vi
    .fn<Api["startSync"]>()
    .mockRejectedValueOnce({ type: "busy" })
    .mockReturnValue(new Promise(() => {}));
  const log = vi.spyOn(console, "error").mockImplementation(() => {});
  await show(makeFakeApi({ startSync }));
  await userEvent.click(syncButton());
  expect(main()).toHaveAttribute("data-view", "compare");
  expect(screen.getByRole("alert")).toHaveTextContent(
    "The sync didn't finish. Compare again to see where things stand.",
  );
  expect(syncButton()).toBeDisabled();
  expect(screen.getByText("Compare again to see what is left to sync.")).toBeInTheDocument();
  await userEvent.click(button("Compare again"));
  await waitFor(() => expect(syncButton()).toBeEnabled());
  await userEvent.click(syncButton());
  expect(startSync).toHaveBeenCalledTimes(2);
  log.mockRestore();
});

test("compare again reruns the compare", async () => {
  const api = makeFakeApi();
  await show(api, { ...compared({}, "update"), mode: "mirror" });
  await userEvent.click(button("Compare again"));
  expect(api.startCompare).toHaveBeenCalledWith(
    "E:\\Projects\\Website",
    "\\\\HOMENAS\\Backup\\Website",
    "update",
    { keepOld: true, checkCopies: false },
    { left: "samsung/Website", right: "homenas/Website" },
  );
  await waitFor(() => expect(main()).toHaveAttribute("data-view", "compare"));
});

test("without old versions, the loss is said before syncing and asked about", async () => {
  const state = compared({ warnings: [removes], guards: [large(60)] });
  const options = { keepOld: false, checkCopies: true };
  const api = makeFakeApi();
  await show(api, { ...state, compare: { ...state.compare!, options } });
  expect(screen.getByText("43 files on HOMENAS will be deleted for good")).toBeInTheDocument();
  expect(screen.queryByText(/restore them for 30 days/)).toBeNull();
  expect(screen.getByText("Overwrite")).toBeInTheDocument();
  expect(screen.getByText("Check every file")).toBeInTheDocument();
  await userEvent.click(syncButton());
  const dialog = within(screen.getByRole("dialog"));
  expect(dialog.getByText("Delete 60 files from HOMENAS for good?")).toBeInTheDocument();
  expect(api.startSync).not.toHaveBeenCalled();
  await userEvent.click(dialog.getByRole("button", { name: "Delete and sync" }));
  expect(api.startSync).toHaveBeenCalledExactlyOnceWith(true);
});
