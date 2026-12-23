import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import App from "../../App";
import type { Api } from "../../api";
import type { ProblemView } from "../../bindings/ProblemView";
import type { ReportView } from "../../bindings/ReportView";
import { fixtureReport } from "../../demo/fixtures";
import type { AppState } from "../../state";
import { makeFakeApi } from "../../test/fakeApi";
import { stubMatchMedia } from "../../test/stubs";
import { compared, panels } from "../compare/states";

beforeEach(() => {
  stubMatchMedia();
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const inUse = (n: number): ProblemView[] =>
  Array.from({ length: n }, (_, i) => ({
    path: `docs\\file-${i + 1}.txt`,
    kind: "inUse",
    detail: `detail ${i + 1}`,
  }));

const finished = (report: Partial<ReportView> = {}): AppState => ({
  ...compared(),
  view: { name: "done" },
  report: { ...fixtureReport, problems: [], restoreSides: ["right"], ...report },
});

async function show(initial: AppState, overrides: Partial<Api> = {}) {
  const api = makeFakeApi(overrides);
  render(
    <StrictMode>
      <App api={api} initial={initial} />
    </StrictMode>,
  );
  await act(async () => {});
  return api;
}

const main = () => screen.getByRole("main");
const button = (name: string) => screen.getByRole("button", { name });
const queryButton = (name: string) => screen.queryByRole("button", { name });
const LINE = "Done. 1,185 files copied, 6 removed (restorable for 30 days).";

test("shows line, problems and buttons", async () => {
  const api = await show(finished({ problems: inUse(7), stateError: "disk error" }));
  expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(LINE);
  expect(
    screen.getByText("7 files were skipped because another program is using them"),
  ).toBeInTheDocument();
  expect(screen.getByText("docs\\file-5.txt")).toHaveAttribute("title", "detail 5");
  expect(screen.queryByText("docs\\file-6.txt")).not.toBeInTheDocument();
  await userEvent.click(button("Show all"));
  expect(screen.getByText("docs\\file-7.txt")).toBeInTheDocument();
  await userEvent.click(button("Show fewer"));
  expect(screen.queryByText("docs\\file-6.txt")).not.toBeInTheDocument();
  expect(
    screen.getByText(
      "FileSync couldn't save what was synced, so the next compare may show some of these changes again.",
    ),
  ).toBeInTheDocument();

  await userEvent.click(button("Open log"));
  expect(api.openLog).toHaveBeenCalledTimes(1);
  await userEvent.click(button("Open restore folder"));
  expect(api.openRestoreFolder).toHaveBeenCalledWith("right");
  expect(button("New transfer")).toHaveClass("btn-primary");
});

test("no log and nothing restorable: only New transfer", async () => {
  await show(finished({ hasLog: false, restoreSides: [] }));
  expect(queryButton("Open log")).not.toBeInTheDocument();
  expect(queryButton("Open restore folder")).not.toBeInTheDocument();
  expect(queryButton("Show all")).not.toBeInTheDocument();
  expect(button("New transfer")).toBeInTheDocument();
});

test("thousands of skipped files are capped", async () => {
  await show(finished({ problems: inUse(5000) }));
  await userEvent.click(button("Show all"));
  expect(screen.getAllByRole("listitem")).toHaveLength(500);
  expect(screen.getByText("And 4,500 more, listed in the log.")).toBeInTheDocument();
});

test("two restore sides name their devices", async () => {
  const api = await show(finished({ restoreSides: ["left", "right"] }));
  await userEvent.click(button("Open restore folder on Samsung T7"));
  await userEvent.click(button("Open restore folder on HOMENAS"));
  expect(vi.mocked(api.openRestoreFolder).mock.calls).toEqual([["left"], ["right"]]);
});

test("a folder or log that can't be opened says so", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const fail = () => Promise.reject(new Error("no"));
  await show(finished(), { openLog: vi.fn(fail), openRestoreFolder: vi.fn(fail) });
  await userEvent.click(button("Open log"));
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't open the log.");
  await userEvent.click(button("Open restore folder"));
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't open the restore folder.");
});

test("notifies when unfocused", async () => {
  vi.mocked(document.hasFocus).mockReturnValue(false);
  const api = await show(finished());
  expect(api.notify).toHaveBeenCalledTimes(1);
  expect(api.notify).toHaveBeenCalledWith(LINE);
});

test("does not notify when focused", async () => {
  const api = await show(finished());
  expect(api.notify).not.toHaveBeenCalled();
});

test("new transfer goes to start keeping panels", async () => {
  const api = await show(finished());
  expect(api.inspectFolder).not.toHaveBeenCalled();
  await userEvent.click(button("New transfer"));
  expect(main()).toHaveAttribute("data-view", "start");
  expect(api.inspectFolder).toHaveBeenCalledWith(panels.left.path);
  expect(api.inspectFolder).toHaveBeenCalledWith(panels.right.path);
  expect(screen.getByRole("group", { name: "From" })).toHaveTextContent(panels.left.path!);
});
