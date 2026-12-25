import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { type Api, ApiContext } from "../../api";
import type { LiveFolderView } from "../../bindings/LiveFolderView";
import type { LogPage } from "../../bindings/LogPage";
import type { LogQuery } from "../../bindings/LogQuery";
import type { LogRowView } from "../../bindings/LogRowView";
import { makeFakeApi } from "../../test/fakeApi";
import { compareView } from "../compare/states";
import TransferDetails from "./TransferDetails";

beforeEach(() => {
  // Not setImmediate: React's act waits with it.
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
  // jsdom lays nothing out: gives the lists a height, and what is in them theirs.
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(300);
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1000);
  vi.spyOn(Element.prototype, "scrollHeight", "get").mockImplementation(function (this: Element) {
    return parseFloat((this.firstElementChild as HTMLElement | null)?.style.height ?? "") || 0;
  });
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const GB = 1e9;
const folder = (path: string, f: Partial<LiveFolderView> = {}): LiveFolderView => ({
  path,
  name: path.slice(path.lastIndexOf("\\") + 1),
  level: path.split("\\").length,
  looseFiles: false,
  hasSubfolders: false,
  open: false,
  files: 10,
  filesDone: 0,
  bytes: 2 * GB,
  bytesDone: 0,
  problems: 0,
  state: "waiting",
  ...f,
});
const entry = (path: string, e: Partial<LogRowView> = {}): LogRowView => ({
  path,
  movedFrom: null,
  action: "copy",
  to: "right",
  size: 1000,
  result: { type: "done" },
  ...e,
});

/** Answers like the backend, from `entries`, which may grow. */
function logOf(entries: LogRowView[]) {
  return vi.fn(async (q: LogQuery): Promise<LogPage> => {
    const is = (r: LogRowView, f: LogQuery["filter"]) =>
      f === "all" || r.result.type === (f === "problems" ? "skipped" : "notDone");
    const found = entries.filter((r) => is(r, q.filter) && r.path.includes(q.search));
    const offset = q.offset ?? Math.max(0, found.length - q.limit);
    return {
      offset,
      rows: found.slice(offset, offset + q.limit),
      total: found.length,
      problems: entries.filter((r) => is(r, "problems")).length,
      notDone: entries.filter((r) => is(r, "notDone")).length,
    };
  });
}

const view = compareView();
async function show(overrides: Partial<Api> = {}, live = true) {
  const api = makeFakeApi(overrides);
  const ui = (on: boolean) => (
    <StrictMode>
      <ApiContext.Provider value={api}>
        <TransferDetails view={view} live={on} />
      </ApiContext.Provider>
    </StrictMode>
  );
  const { rerender } = render(ui(live));
  await act(async () => {});
  return { api, setLive: async (on: boolean) => act(async () => rerender(ui(on))) };
}

const user = () => userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
/** Clicks, and lets the answer to what that asked for come in. */
const click = async (el: HTMLElement) => {
  await user().click(el);
  await act(async () => {});
};
const press = async (name: string | RegExp) => click(screen.getByRole("button", { name }));
const files = async () => click(screen.getByRole("radio", { name: "Files" }));
/** The rows on screen, without the header, each as its cells' texts. */
const rows = () =>
  screen
    .getAllByRole("row")
    .slice(1)
    .map((row) => within(row).getAllByRole("cell").map((c) => c.textContent?.trim()));
const wait = async (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));

test("folders show how far they are", async () => {
  await show({
    syncFolders: vi.fn(async () => ({
      total: 7,
      rows: [
        folder("assets", { state: "running", bytesDone: 0.5 * GB, filesDone: 4 }),
        folder("docs", { state: "done", bytesDone: 2 * GB, filesDone: 10 }),
        folder("raw", { state: "done", bytesDone: 1 * GB, filesDone: 10, problems: 2 }),
        folder("tiny", { state: "done", bytesDone: 2 * GB - 500, filesDone: 10, problems: 1 }),
        folder("src"),
        folder("old", { state: "notDone", bytes: 0, files: 4, filesDone: 1 }),
        folder("", { looseFiles: true, name: "", files: 1, filesDone: 1, bytes: 9, state: "done" }),
      ],
    })),
  });
  expect(rows()).toEqual([
    ["assets", "", "500 MB of 2 GB", "4 of 10", "25%"],
    ["docs", "", "2 GB", "10", "Done"],
    ["raw", "", "1 GB of 2 GB", "10", "2 problems"],
    // Not "2 GB of 2 GB".
    ["tiny", "", "2 GB", "10", "1 problem"],
    ["src", "", "2 GB", "10", "Waiting"],
    ["old", "", "", "1 of 4", "Not finished"],
    ["Loose files", "", "0 B of 9 B", "1", "Done"],
  ]);
  const bar = (name: string) => screen.getByRole("progressbar", { name });
  expect(bar("assets")).toHaveAttribute("aria-valuenow", "25");
  // What was skipped will not come: the folder is through.
  expect(bar("raw")).toHaveAttribute("aria-valuenow", "100");
  expect(bar("old")).toHaveAttribute("aria-valuenow", "25");
});

test("folders open and close", async () => {
  const syncFolders = vi.fn(async (expanded: string[]) => {
    const open = expanded.includes("assets");
    const top = [folder("assets", { hasSubfolders: true, open }), folder("docs")];
    const all = open ? [top[0], folder("assets\\img"), top[1]] : top;
    return { rows: all, total: all.length };
  });
  await show({ syncFolders });
  const names = () => rows().map((r) => r[0]);
  expect(names()).toEqual(["assets", "docs"]);
  await press("Expand assets");
  expect(names()).toEqual(["assets", "img", "docs"]);
  await press("Collapse assets");
  expect(names()).toEqual(["assets", "docs"]);
});

test("closing a folder forgets the open ones inside it", async () => {
  const syncFolders = vi.fn(async (expanded: string[]) => {
    const all = [folder("a", { hasSubfolders: true, open: expanded.includes("a") })];
    if (expanded.includes("a")) {
      all.push(folder("a\\b", { hasSubfolders: true, open: expanded.includes("a\\b") }));
    }
    return { rows: all, total: all.length };
  });
  await show({ syncFolders });
  await press("Expand a");
  await press("Expand b");
  await press("Collapse a");
  await press("Expand a");
  expect(syncFolders.mock.lastCall?.[0]).toEqual(["a"]);
});

test("the log says what happened to each file", async () => {
  const entries = [
    entry("docs", { action: "createFolder", size: null }),
    entry("docs\\new.txt"),
    entry("docs\\changed.txt", { action: "replace" }),
    entry("docs\\old.txt", { action: "remove", size: null }),
    entry("Readme.md", { action: "rename", size: null }),
    entry("busy.db", { result: { type: "skipped", kind: "inUse", detail: "os error 32" } }),
    entry("tmp", { action: "removeFolder", size: null, result: { type: "kept" } }),
    entry("late.bin", { result: { type: "notDone" } }),
  ];
  await show({ syncLog: logOf(entries) }, false);
  await files();
  expect(rows().map(([name, dir, what, size]) => [name, dir, what, size])).toEqual([
    ["docs", "", "Folder created on HOMENAS", ""],
    ["new.txt", "docs", "Copied to HOMENAS", "1 KB"],
    ["changed.txt", "docs", "Replaced on HOMENAS", "1 KB"],
    ["old.txt", "docs", "Removed from HOMENAS", ""],
    ["Readme.md", "", "Renamed on HOMENAS", ""],
    ["busy.db", "", "Skipped: another program is using it", "1 KB"],
    ["tmp", "", "Folder kept: it still holds something", ""],
    ["late.bin", "", "Not copied", "1 KB"],
  ]);
  expect(screen.getByTitle("os error 32")).toBeInTheDocument();
});

test("search and filters", async () => {
  const entries = [
    entry("docs\\a.txt"),
    entry("docs\\b.txt", { result: { type: "skipped", kind: "accessDenied", detail: "" } }),
    entry("c.txt"),
  ];
  const syncLog = logOf(entries);
  const { setLive } = await show({ syncLog });
  await files();
  const names = () => rows().map((r) => r[0]);
  expect(names()).toEqual(["a.txt", "b.txt", "c.txt"]);
  expect(screen.queryByRole("button", { name: /Not done/ })).not.toBeInTheDocument();

  await press("Problems (1)");
  expect(names()).toEqual(["b.txt"]);
  await press("All");
  await user().type(screen.getByRole("searchbox"), "docs");
  await wait(250);
  expect(names()).toEqual(["a.txt", "b.txt"]);
  // One request for the word, not one for each letter.
  expect(new Set(syncLog.mock.calls.map(([q]) => q.search))).toEqual(new Set(["", "docs"]));

  await user().clear(screen.getByRole("searchbox"));
  await wait(250);
  entries.push(entry("d.txt", { result: { type: "notDone" } }));
  await setLive(false);
  await press("Not done (1)");
  expect(names()).toEqual(["d.txt"]);
});

test("nothing found, and nothing yet", async () => {
  await show({ syncLog: logOf([]), syncFolders: vi.fn(async () => ({ rows: [], total: 0 })) });
  expect(screen.getByText("Nothing yet.")).toBeInTheDocument();
  await files();
  expect(screen.getByText("Nothing yet.")).toBeInTheDocument();
  await user().type(screen.getByRole("searchbox"), "zzz");
  await wait(250);
  expect(screen.getByText("No files match.")).toBeInTheDocument();
});

const scroller = () => document.querySelector<HTMLElement>(".live-scroll")!;
const scrollTo = async (top: number) =>
  act(async () => {
    scroller().scrollTop = top;
    fireEvent.scroll(scroller());
  });

test("the log follows its end until it is scrolled away", async () => {
  const entries = Array.from({ length: 1000 }, (_, i) => entry(`f${i}.txt`));
  await show({ syncLog: logOf(entries) });
  await files();
  const row = 30;
  expect(scroller().scrollTop).toBe(1000 * row);
  await scrollTo(1000 * row - 300);
  expect(screen.getByText("f999.txt")).toBeInTheDocument();

  entries.push(entry("f1000.txt"));
  await wait(600);
  expect(scroller().scrollTop).toBe(1001 * row);
  await scrollTo(1001 * row - 300);
  expect(screen.getByText("f1000.txt")).toBeInTheDocument();

  await scrollTo(3000);
  await wait(100);
  expect(screen.getByText("f100.txt")).toBeInTheDocument();
  entries.push(entry("f1001.txt"));
  await wait(600);
  expect(scroller().scrollTop).toBe(3000);

  // Back at the end, it follows again.
  await scrollTo(1002 * row - 300);
  entries.push(entry("f1002.txt"));
  await wait(600);
  expect(scroller().scrollTop).toBe(1003 * row);
});

test("a finished log starts at its top, and a running one stays put when it ends", async () => {
  const entries = Array.from({ length: 1000 }, (_, i) => entry(`f${i}.txt`));
  const { setLive } = await show({ syncLog: logOf(entries) }, true);
  await files();
  await scrollTo(1000 * 30 - 300);
  for (let i = 0; i < 50; i++) entries.push(entry(`x${i}`, { result: { type: "notDone" } }));
  await setLive(false);
  await wait(100);
  // The list of what was not done must not push away what the user looks at.
  expect(scroller().scrollTop).toBe(1000 * 30 - 300);
  await click(screen.getByRole("radio", { name: "Folders" }));
  await files();
  expect(scroller().scrollTop).toBe(0);
  expect(screen.getByText("f0.txt")).toBeInTheDocument();
});

test("a log too long for the browser lists its end", async () => {
  // Made when asked for: a million of them take a while.
  let total = 1_000_000;
  const syncLog = vi.fn(async (q: LogQuery): Promise<LogPage> => {
    const offset = q.offset ?? total - q.limit;
    const count = Math.min(q.limit, total - offset);
    const rows = Array.from({ length: count }, (_, i) => entry(`f${offset + i}.txt`));
    return { offset, rows, total, problems: 0, notDone: 0 };
  });
  await show({ syncLog });
  await files();
  const height = () => scroller().scrollHeight;
  // Browsers end a box at 33 million pixels of the display, which may have
  // three for each of ours.
  expect(height()).toBeLessThan(33e6 / 3);
  await scrollTo(height() - 300);
  const last = screen.getByText("f999999.txt").closest("[role=row]");
  expect(last).toHaveAttribute("aria-rowindex", "1000001");
  expect(screen.getByText(/^Only the last [\d,]+ of 1,000,000 are listed/)).toBeInTheDocument();

  // Scrolled away, what is in view stays there however much is added.
  await scrollTo(height() - 3_000_000);
  await wait(100);
  expect(screen.getByText("f900000.txt")).toBeInTheDocument();
  for (let i = 0; i < 4; i++) {
    total += 20_000;
    await wait(600);
    await scrollTo(scroller().scrollTop);
    await wait(100);
    expect(scroller().scrollTop).toBe(height() - (total - 900_000) * 30);
    expect(screen.getByText("f900000.txt")).toBeInTheDocument();
  }
  await scrollTo(0);
  await wait(100);
  expect(screen.getAllByRole("row").length).toBeGreaterThan(5);
  expect(rows()[0][0]).toMatch(/^f\d+\.txt$/);
});

test("asks again while live, one request at a time", async () => {
  let answer: ((n: number) => void) | null = null;
  const syncFolders = vi.fn(
    () =>
      new Promise<{ rows: LiveFolderView[]; total: number }>((resolve) => {
        answer = (n) =>
          resolve({ rows: [folder("a", { filesDone: n, state: "running" })], total: 1 });
      }),
  );
  const { setLive } = await show({ syncFolders });
  const before = syncFolders.mock.calls.length;
  await wait(3000);
  expect(syncFolders).toHaveBeenCalledTimes(before);
  await act(async () => answer!(1));
  expect(rows()[0][3]).toBe("1 of 10");
  await wait(600);
  expect(syncFolders).toHaveBeenCalledTimes(before + 1);

  // It ends while a request is out: the end is asked for as well, and once.
  await setLive(false);
  await act(async () => answer!(2));
  expect(syncFolders).toHaveBeenCalledTimes(before + 2);
  await act(async () => answer!(10));
  expect(rows()[0][3]).toBe("10");
  await wait(3000);
  expect(syncFolders).toHaveBeenCalledTimes(before + 2);
});

test("a late answer for another search is dropped", async () => {
  const answers = new Map<string, (p: LogPage) => void>();
  const syncLog = vi.fn(
    (q: LogQuery) => new Promise<LogPage>((resolve) => answers.set(q.search, resolve)),
  );
  const page = (path: string): LogPage => ({
    offset: 0,
    rows: [entry(path)],
    total: 1,
    problems: 0,
    notDone: 0,
  });
  await show({ syncLog }, false);
  await files();
  await user().type(screen.getByRole("searchbox"), "b");
  await wait(250);
  await act(async () => answers.get("")!(page("a.txt")));
  expect(screen.queryByText("a.txt")).not.toBeInTheDocument();
  await act(async () => answers.get("b")!(page("b.txt")));
  expect(screen.getByText("b.txt")).toBeInTheDocument();
});

test("a failed request says so and recovers", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  let broken = true;
  const syncFolders = vi.fn(async () => {
    if (broken) throw new Error("no");
    return { rows: [folder("docs")], total: 1 };
  });
  const { setLive } = await show({ syncFolders });
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't load the list.");
  broken = false;
  await wait(600);
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  expect(screen.getByText("docs")).toBeInTheDocument();

  broken = true;
  await setLive(false);
  expect(screen.getByRole("alert")).toBeInTheDocument();
  // What was there stays.
  expect(screen.getByText("docs")).toBeInTheDocument();
  broken = false;
  await press("Try again");
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
});

test("the open folders, the search and the filter outlast a look at the other tab", async () => {
  const syncFolders = vi.fn(async (expanded: string[]) => ({
    rows: [folder("a", { hasSubfolders: true, open: expanded.includes("a") })],
    total: 1,
  }));
  await show({ syncFolders, syncLog: logOf([entry("x.txt"), entry("y.txt")]) });
  await press("Expand a");
  await files();
  await user().type(screen.getByRole("searchbox"), "y");
  await wait(250);
  await click(screen.getByRole("radio", { name: "Folders" }));
  expect(screen.getByRole("button", { name: "Collapse a" })).toBeInTheDocument();
  await files();
  expect(screen.getByRole("searchbox")).toHaveValue("y");
  expect(rows().map((r) => r[0])).toEqual(["y.txt"]);
});
